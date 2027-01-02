//! Read-only discovery of Claude Code skills for the shell popup.
//!
//! The popup runs outside the Claude pane's environment, so this module finds
//! profile config roots itself. It returns sorted `name<TAB>source` records for
//! custom scripts plus path-bearing records for the bundled picker; the script
//! decides how to present them.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Source {
    User,
    Project,
    Plugin,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::User => "user",
            Source::Project => "project",
            Source::Plugin => "plugin",
        }
    }

    /// Project skills override user/profile skills with the same name.
    /// Plugin skills are namespaced, so their rank only matters for unusual
    /// frontmatter collisions.
    fn precedence(self) -> u8 {
        match self {
            Source::Project => 3,
            Source::User => 2,
            Source::Plugin => 1,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Skill {
    name: String,
    source: Source,
    skill_md: String,
}

pub(crate) struct Discovery {
    pub(crate) list: String,
    pub(crate) records: String,
}

#[derive(Default)]
struct Frontmatter {
    name: Option<String>,
    user_invocable: Option<bool>,
}

/// Discover invocable skills for the pane cwd. `list` keeps the custom-script
/// `name<TAB>source` contract; `records` adds the canonical SKILL.md path for
/// the bundled picker's preview and author lookup.
pub(crate) fn discover(cwd: &Path) -> Discovery {
    let home = env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let config_dir = env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let skills = discover_with(home.as_deref(), config_dir.as_deref(), cwd);
    format_discovery(skills)
}

fn format_discovery(skills: Vec<Skill>) -> Discovery {
    let mut list = String::new();
    let mut records = String::new();
    for skill in skills {
        if !list.is_empty() {
            list.push('\n');
            records.push('\n');
        }
        list.push_str(&skill.name);
        list.push('\t');
        list.push_str(skill.source.as_str());

        records.push_str(&skill.name);
        records.push('\t');
        records.push_str(skill.source.as_str());
        records.push('\t');
        records.push_str(&skill.skill_md);
    }
    Discovery { list, records }
}

fn discover_with(home: Option<&Path>, config_dir: Option<&Path>, cwd: &Path) -> Vec<Skill> {
    let roots = config_roots(home, config_dir);
    let mut overrides = BTreeSet::new();
    let mut found: BTreeMap<String, Skill> = BTreeMap::new();

    for root in &roots {
        let settings = read_json(&root.join("settings.json"));
        if let Some(settings) = &settings {
            collect_overrides(settings, &mut overrides);
        }
        for skill in load_immediate(&root.join("skills"), Source::User) {
            insert(&mut found, skill);
        }
        for skill in plugin_skills(root, settings.as_ref(), cwd) {
            insert(&mut found, skill);
        }
    }

    // Walk cwd → repo root so the closest project skill wins a same-name
    // tie, then let the project source outrank user/profile sources.
    for dir in project_skill_dirs(cwd) {
        for skill in load_immediate(&dir, Source::Project) {
            insert(&mut found, skill);
        }
    }

    found
        .into_iter()
        .filter(|(name, _)| !overrides.contains(name))
        .map(|(_, skill)| skill)
        .collect()
}

/// `$CLAUDE_CONFIG_DIR`, `~/.claude`, `~/.claude-*`, and hidden home
/// directories that contain a `claude` child (for example
/// `~/.fos-exp-ai/claude`). Order is deterministic; exact/canonical duplicates
/// are removed.
fn config_roots(home: Option<&Path>, config_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = config_dir {
        roots.push(dir.to_path_buf());
    }
    let Some(home) = home else {
        return roots;
    };

    roots.push(home.join(".claude"));
    if let Ok(entries) = fs::read_dir(home) {
        let mut dashed = Vec::new();
        let mut nested = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".claude-") {
                dashed.push(path.clone());
            }
            if name.starts_with('.') {
                let child = path.join("claude");
                if child.is_dir() {
                    nested.push(child);
                }
            }
        }
        dashed.sort();
        nested.sort();
        roots.extend(dashed);
        roots.extend(nested);
    }

    let mut seen = HashSet::new();
    roots.retain(|path| {
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        seen.insert(key)
    });
    roots
}

/// Immediate `<dir>/<name>/SKILL.md` entries only.
fn load_immediate(dir: &Path, source: Source) -> Vec<Skill> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    let mut skills = Vec::new();
    for dir in dirs {
        let file = dir.join("SKILL.md");
        if !file.is_file() {
            continue;
        }
        let fallback = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(skill) = load_skill(&file, &fallback, source, None) {
            skills.push(skill);
        }
    }
    skills
}

fn load_skill(path: &Path, fallback: &str, source: Source, plugin: Option<&str>) -> Option<Skill> {
    let text = fs::read_to_string(path).ok()?;
    let frontmatter = parse_frontmatter(&text);
    if frontmatter.user_invocable == Some(false) {
        return None;
    }

    let mut name = frontmatter
        .name
        .unwrap_or_else(|| fallback.to_string())
        .trim()
        .to_string();
    if name.is_empty() || name.contains(['\t', '\n', '\r']) {
        return None;
    }
    if let Some(plugin) = plugin {
        let prefix = format!("{plugin}:");
        if !name.starts_with(&prefix) {
            name = format!("{prefix}{name}");
        }
    }
    if source != Source::Plugin && is_reserved(&name) {
        return None;
    }
    let skill_md = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let skill_md = skill_md.to_str()?;
    if skill_md.contains(['\t', '\n', '\r']) {
        return None;
    }
    Some(Skill {
        name,
        source,
        skill_md: skill_md.to_string(),
    })
}

fn parse_frontmatter(text: &str) -> Frontmatter {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Frontmatter::default();
    };
    if first.trim_start_matches('\u{feff}').trim() != "---" {
        return Frontmatter::default();
    }

    let mut frontmatter = Frontmatter::default();
    let mut closed = false;
    for line in lines {
        let line = line.trim();
        if line == "---" || line == "..." {
            closed = true;
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "name" => {
                let value = yaml_scalar(value);
                if !value.is_empty() {
                    frontmatter.name = Some(value);
                }
            }
            "user-invocable" => {
                let value = yaml_scalar(value);
                frontmatter.user_invocable = if value.eq_ignore_ascii_case("false") {
                    Some(false)
                } else if value.eq_ignore_ascii_case("true") {
                    Some(true)
                } else {
                    None
                };
            }
            _ => {}
        }
    }
    if closed {
        frontmatter
    } else {
        Frontmatter::default()
    }
}

fn yaml_scalar(value: &str) -> String {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('"') {
        return rest
            .split_once('"')
            .map(|(value, _)| value)
            .unwrap_or(rest)
            .to_string();
    }
    if let Some(rest) = value.strip_prefix('\'') {
        return rest
            .split_once('\'')
            .map(|(value, _)| value)
            .unwrap_or(rest)
            .to_string();
    }
    value.split(" #").next().unwrap_or(value).trim().to_string()
}

fn is_reserved(name: &str) -> bool {
    name == "synced" || name == "anthropic-skills" || name.starts_with("anthropic-skills:")
}

fn insert(found: &mut BTreeMap<String, Skill>, skill: Skill) {
    match found.get(&skill.name) {
        Some(existing) if existing.source.precedence() >= skill.source.precedence() => {}
        _ => {
            found.insert(skill.name.clone(), skill);
        }
    }
}

fn project_skill_dirs(cwd: &Path) -> Vec<PathBuf> {
    let cwd = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mut dirs = Vec::new();
    let mut current = cwd.clone();
    let mut in_repo = false;
    loop {
        dirs.push(current.join(".claude/skills"));
        if current.join(".git").exists() {
            in_repo = true;
            break;
        }
        if !current.pop() {
            break;
        }
    }
    if in_repo {
        dirs
    } else {
        vec![cwd.join(".claude/skills")]
    }
}

fn plugin_skills(root: &Path, settings: Option<&Value>, cwd: &Path) -> Vec<Skill> {
    let Some(manifest) = read_json(&root.join("plugins/installed_plugins.json")) else {
        return Vec::new();
    };
    let Some(plugins) = plugin_entries(&manifest) else {
        return Vec::new();
    };
    let enabled = settings
        .and_then(|settings| settings.get("enabledPlugins"))
        .and_then(Value::as_object);

    let mut skills = Vec::new();
    for (key, installs) in plugins {
        if let Some(enabled) = enabled {
            if enabled.get(key).and_then(Value::as_bool) != Some(true) {
                continue;
            }
        }
        let plugin = key.split('@').next().unwrap_or("").trim();
        if plugin.is_empty() {
            continue;
        }
        for install in install_entries(installs) {
            if !install_in_scope(install, cwd) {
                continue;
            }
            let Some(install_path) = install
                .get("installPath")
                .or_else(|| install.get("install_path"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let mut files = Vec::new();
            collect_skill_files(
                &PathBuf::from(install_path).join("skills"),
                &mut files,
                &mut HashSet::new(),
            );
            files.sort();
            for file in files {
                let fallback = file
                    .parent()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(skill) = load_skill(&file, &fallback, Source::Plugin, Some(plugin)) {
                    skills.push(skill);
                }
            }
        }
    }
    skills
}

fn plugin_entries(manifest: &Value) -> Option<&serde_json::Map<String, Value>> {
    if let Some(plugins) = manifest.get("plugins").and_then(Value::as_object) {
        return Some(plugins);
    }
    // Version 1 stored plugin keys at the top level.
    let object = manifest.as_object()?;
    object.keys().any(|key| key.contains('@')).then_some(object)
}

fn install_entries(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(entries) => entries.iter().flat_map(install_entries).collect(),
        Value::Object(object) => {
            if object.contains_key("installPath") || object.contains_key("install_path") {
                vec![value]
            } else {
                object.values().flat_map(install_entries).collect()
            }
        }
        _ => Vec::new(),
    }
}

fn install_in_scope(install: &Value, cwd: &Path) -> bool {
    let recorded_project = [
        "projectPath",
        "project_path",
        "projectRoot",
        "project_root",
        "path",
    ]
    .iter()
    .find_map(|key| install.get(*key).and_then(Value::as_str));
    let scope =
        install
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or(if recorded_project.is_some() {
                "project"
            } else {
                "user"
            });
    match scope {
        "user" => true,
        "project" | "local" => recorded_project
            .map(|project| paths_match(Path::new(project), cwd))
            .unwrap_or(false),
        _ => false,
    }
}

fn paths_match(recorded: &Path, cwd: &Path) -> bool {
    let cwd = if cwd.is_absolute() {
        cwd.to_path_buf()
    } else {
        env::current_dir()
            .map(|dir| dir.join(cwd))
            .unwrap_or_else(|_| cwd.to_path_buf())
    };
    let recorded = if recorded.is_absolute() {
        recorded.to_path_buf()
    } else {
        cwd.join(recorded)
    };
    let normalize = |path: PathBuf| fs::canonicalize(&path).unwrap_or(path);
    normalize(recorded) == normalize(cwd)
}

fn collect_skill_files(dir: &Path, files: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let key = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if !visited.insert(key) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() || (file_type.is_symlink() && path.is_dir()) {
            collect_skill_files(&path, files, visited);
        } else if entry.file_name() == "SKILL.md" && path.is_file() {
            files.push(path);
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn collect_overrides(settings: &Value, overrides: &mut BTreeSet<String>) {
    let Some(map) = settings.get("skillOverrides").and_then(Value::as_object) else {
        return;
    };
    for (name, value) in map {
        if value
            .as_str()
            .is_some_and(|value| value.eq_ignore_ascii_case("off"))
        {
            overrides.insert(name.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = env::temp_dir().join(format!(
                "herdr-nvim-skills-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_skill(dir: &Path, contents: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), contents).unwrap();
    }

    fn user_skill(root: &Path, dir: &str, contents: &str) {
        write_skill(&root.join("skills").join(dir), contents);
    }

    fn project_skill(cwd: &Path, dir: &str, contents: &str) {
        write_skill(&cwd.join(".claude/skills").join(dir), contents);
    }

    fn records(skills: Vec<Skill>) -> Vec<(String, String)> {
        skills
            .into_iter()
            .map(|skill| (skill.name, skill.source.as_str().to_string()))
            .collect()
    }

    fn discover_records(
        home: &Path,
        config_dir: Option<&Path>,
        cwd: &Path,
    ) -> Vec<(String, String)> {
        records(discover_with(Some(home), config_dir, cwd))
    }

    #[test]
    fn discovers_profiles_and_project_skills_with_source_tags() {
        let temp = TempDir::new("roots");
        let home = temp.path().join("home");
        let config = temp.path().join("profile");
        let repo = temp.path().join("repo");
        let cwd = repo.join("sub/deep");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();

        user_skill(&config, "profile-skill", "---\nname: profile-skill\n---\n");
        user_skill(&home.join(".claude"), "user-skill", "");
        user_skill(&home.join(".claude-work"), "work-skill", "");
        user_skill(&home.join(".fos-exp-ai/claude"), "fos-skill", "");
        project_skill(&cwd, "cwd-skill", "");
        project_skill(&repo, "root-skill", "");

        assert_eq!(
            discover_records(&home, Some(&config), &cwd),
            vec![
                ("cwd-skill".to_string(), "project".to_string()),
                ("fos-skill".to_string(), "user".to_string()),
                ("profile-skill".to_string(), "user".to_string()),
                ("root-skill".to_string(), "project".to_string()),
                ("user-skill".to_string(), "user".to_string()),
                ("work-skill".to_string(), "user".to_string()),
            ]
        );
    }

    #[test]
    fn discovery_formats_legacy_list_and_path_records() {
        let discovery = format_discovery(vec![
            Skill {
                name: "alpha".to_string(),
                source: Source::User,
                skill_md: "/tmp/alpha/SKILL.md".to_string(),
            },
            Skill {
                name: "beta".to_string(),
                source: Source::Plugin,
                skill_md: "/tmp/beta/SKILL.md".to_string(),
            },
        ]);
        assert_eq!(discovery.list, "alpha\tuser\nbeta\tplugin");
        assert_eq!(
            discovery.records,
            "alpha\tuser\t/tmp/alpha/SKILL.md\nbeta\tplugin\t/tmp/beta/SKILL.md"
        );
    }

    #[test]
    fn skill_records_use_canonical_skill_md_paths() {
        let temp = TempDir::new("canonical-path");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        user_skill(&root, "alpha", "---\nname: alpha\n---\n");
        let skills = discover_with(Some(&home), None, temp.path());
        let expected = fs::canonicalize(root.join("skills/alpha/SKILL.md")).unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].skill_md, expected.to_string_lossy());
    }

    #[test]
    fn project_discovery_stops_at_repo_root_or_cwd_without_a_repo() {
        let temp = TempDir::new("boundaries");
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let repo = temp.path().join("repo");
        let cwd = repo.join("a/b");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        project_skill(&repo, "root", "");
        project_skill(&repo.join("a"), "middle", "");
        project_skill(&cwd, "leaf", "");
        project_skill(temp.path(), "outside", "");

        let names: Vec<String> = discover_records(&home, None, &cwd)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["leaf", "middle", "root"]);

        let no_repo = temp.path().join("no-repo/sub");
        fs::create_dir_all(&no_repo).unwrap();
        project_skill(&no_repo, "child", "");
        project_skill(&temp.path().join("no-repo"), "parent", "");
        let names: Vec<String> = discover_records(&home, None, &no_repo)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["child"]);
    }

    #[test]
    fn frontmatter_name_overrides_and_user_invocable_false() {
        let temp = TempDir::new("frontmatter");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        user_skill(&root, "dir-name", "---\nname: custom-name\n---\n");
        user_skill(&root, "quoted", "---\nname: \"quoted-name\"\n---\n");
        user_skill(&root, "hidden", "---\nuser-invocable: false\n---\n");
        user_skill(&root, "hidden-caps", "---\nuser-invocable: False\n---\n");
        user_skill(&root, "plain", "No frontmatter.\n");
        user_skill(&root, "broken", "---\nname: broken\n");

        let names: Vec<String> = discover_records(&home, None, temp.path())
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["broken", "custom-name", "plain", "quoted-name"]);
    }

    #[test]
    fn enabled_plugins_recurse_nested_skills_and_namespace_names() {
        let temp = TempDir::new("plugins");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        let alpha = temp.path().join("alpha");
        let disabled = temp.path().join("disabled");
        let unlisted = temp.path().join("unlisted");
        write_skill(&alpha.join("skills/one"), "---\nname: one\n---\n");
        write_skill(
            &alpha.join("skills/category/deep/two"),
            "---\nname: alpha:already-namespaced\n---\n",
        );
        write_skill(&disabled.join("skills/no"), "");
        write_skill(&unlisted.join("skills/no"), "");
        fs::create_dir_all(root.join("plugins")).unwrap();
        fs::write(
            root.join("plugins/installed_plugins.json"),
            serde_json::to_vec(&json!({
                "version": 2,
                "plugins": {
                    "alpha@market": [
                        {"scope": "user", "installPath": alpha}
                    ],
                    "disabled@market": [
                        {"scope": "user", "installPath": disabled}
                    ],
                    "unlisted@market": [
                        {"scope": "user", "installPath": unlisted}
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("settings.json"),
            serde_json::to_vec(&json!({
                "enabledPlugins": {
                    "alpha@market": true,
                    "disabled@market": false
                }
            }))
            .unwrap(),
        )
        .unwrap();

        assert_eq!(
            discover_records(&home, None, temp.path()),
            vec![
                ("alpha:already-namespaced".to_string(), "plugin".to_string()),
                ("alpha:one".to_string(), "plugin".to_string()),
            ]
        );
    }

    #[test]
    fn project_scoped_plugins_require_the_recorded_project_path() {
        let temp = TempDir::new("project-scope");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        let cwd = temp.path().join("project");
        let other = temp.path().join("other");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&other).unwrap();

        let project_install = temp.path().join("project-install");
        let local_install = temp.path().join("local-install");
        let other_install = temp.path().join("other-install");
        let no_path_install = temp.path().join("no-path-install");
        write_skill(&project_install.join("skills/project-skill"), "");
        write_skill(&local_install.join("skills/local-skill"), "");
        write_skill(&other_install.join("skills/other-skill"), "");
        write_skill(&no_path_install.join("skills/no-path-skill"), "");
        fs::create_dir_all(root.join("plugins")).unwrap();
        fs::write(
            root.join("plugins/installed_plugins.json"),
            serde_json::to_vec(&json!({
                "version": 2,
                "plugins": {
                    "proj@market": [
                        {"scope": "project", "projectPath": cwd, "installPath": project_install}
                    ],
                    "local@market": [
                        {"scope": "local", "projectPath": cwd, "installPath": local_install}
                    ],
                    "other@market": [
                        {"scope": "project", "projectPath": other, "installPath": other_install}
                    ],
                    "nopath@market": [
                        {"scope": "project", "installPath": no_path_install}
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        assert_eq!(
            discover_records(&home, None, &cwd),
            vec![
                ("local:local-skill".to_string(), "plugin".to_string()),
                ("proj:project-skill".to_string(), "plugin".to_string()),
            ]
        );
    }

    #[test]
    fn skill_overrides_off_are_excluded() {
        let temp = TempDir::new("overrides");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        user_skill(&root, "one", "---\nname: custom\n---\n");
        user_skill(&root, "two", "---\nname: keep\n---\n");
        fs::write(
            root.join("settings.json"),
            serde_json::to_vec(&json!({
                "skillOverrides": {"custom": "off", "keep": "on"}
            }))
            .unwrap(),
        )
        .unwrap();

        let names: Vec<String> = discover_records(&home, None, temp.path())
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["keep"]);
    }

    #[test]
    fn reserved_non_plugin_names_are_excluded() {
        let temp = TempDir::new("reserved");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        user_skill(&root, "synced", "");
        user_skill(&root, "one", "---\nname: anthropic-skills\n---\n");
        user_skill(&root, "two", "---\nname: anthropic-skills:demo\n---\n");
        user_skill(&root, "three", "---\nname: synced:demo\n---\n");
        project_skill(temp.path(), "synced", "");

        assert_eq!(
            discover_records(&home, None, temp.path()),
            vec![("synced:demo".to_string(), "user".to_string())]
        );
    }

    #[test]
    fn project_skills_win_name_deduplication() {
        let temp = TempDir::new("dedupe");
        let home = temp.path().join("home");
        let config = temp.path().join("profile");
        let cwd = temp.path().join("repo");
        fs::create_dir_all(cwd.join(".git")).unwrap();
        user_skill(&home.join(".claude"), "shared", "---\nname: shared\n---\n");
        user_skill(&config, "shared", "---\nname: shared\n---\n");
        project_skill(&cwd, "shared", "---\nname: shared\n---\n");
        user_skill(&home.join(".claude"), "user-only", "");

        assert_eq!(
            discover_records(&home, Some(&config), &cwd),
            vec![
                ("shared".to_string(), "project".to_string()),
                ("user-only".to_string(), "user".to_string()),
            ]
        );
    }

    #[test]
    fn malformed_manifests_and_unreadable_skills_are_ignored() {
        let temp = TempDir::new("malformed");
        let home = temp.path().join("home");
        let root = home.join(".claude");
        fs::create_dir_all(root.join("plugins")).unwrap();
        fs::write(root.join("plugins/installed_plugins.json"), "{nope").unwrap();
        user_skill(&root, "valid", "---\nname: valid\n---\n");
        let bad = root.join("skills/bad");
        fs::create_dir_all(&bad).unwrap();
        fs::write(bad.join("SKILL.md"), [0xff, 0xfe, 0x00]).unwrap();

        assert_eq!(
            discover_records(&home, None, temp.path()),
            vec![("valid".to_string(), "user".to_string())]
        );
    }
}
