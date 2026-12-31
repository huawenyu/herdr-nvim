//! Adapted from ChmaraX/herdr-nvim (MIT); see THIRD_PARTY.md.
//! Pure path extraction from agent-pane output.
//!
//! Reads a raw terminal pane capture (newest lines last), strips TUI chrome,
//! and returns the file paths mentioned in it as [`ScrapedPath`]s ordered
//! newest-first. This module performs no I/O of its own: existence is checked
//! through an injected closure so it stays deterministic and testable.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A file path discovered in agent output, with an optional 1-based line
/// number. Used for the pane-mentioned candidate layer (see
/// candidates::build_candidates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ScrapedPath {
    pub path: String,
    pub line: Option<u32>,
}

/// Extract file-path candidates from `text`.
///
/// * `text` — raw pane read, newest lines last.
/// * `cwd` — pane foreground cwd, used to resolve relative paths.
/// * `exists` — injectable existence check; only paths for which it returns
///   `true` are kept (callers should return `true` only for real files).
///
/// Returns candidates deduped by resolved path (keeping the newest occurrence's
/// line number), ordered newest-first (reverse document order).
pub(crate) fn extract(text: &str, cwd: &Path, exists: &dyn Fn(&Path) -> bool) -> Vec<ScrapedPath> {
    // TUI chrome characters that never belong to a path.
    const CHROME: [char; 13] = [
        '│', '┃', '╭', '╮', '╰', '╯', '─', '━', '═', '├', '┤', '●', '∴',
    ];

    let mut all: Vec<ScrapedPath> = Vec::new();
    for line in text.lines() {
        let cleaned = line.replace(CHROME, " ");
        for raw in cleaned.split_whitespace() {
            let tok = trim_edges(raw);
            if tok.is_empty() {
                continue;
            }
            if let Some((path, lineno)) = parse_token(tok) {
                let resolved = resolve(path, cwd);
                if exists(&resolved) {
                    all.push(ScrapedPath {
                        path: resolved.to_string_lossy().into_owned(),
                        line: lineno,
                    });
                }
            }
        }
    }

    // Dedupe keeping the last (newest) occurrence, and return newest-first by
    // walking document order in reverse.
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for cand in all.into_iter().rev() {
        if seen.insert(cand.path.clone()) {
            out.push(cand);
        }
    }
    out
}

/// True for characters that may appear inside a path token (including the `:`
/// used by the trailing `:line[:col]` suffix).
fn is_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/' | '~' | '@' | ':')
}

/// Trim surrounding punctuation (quotes, brackets, commas, …) from a token.
fn trim_edges(s: &str) -> &str {
    s.trim_matches(|c: char| !is_path_char(c))
}

/// Decide whether `tok` is path-shaped and split off any trailing line number.
///
/// Returns `(path, line)` on success. Applies an extension-or-slash heuristic so
/// prose like `and/or` is ignored while `src/main.rs` is kept.
pub(crate) fn parse_token(tok: &str) -> Option<(&str, Option<u32>)> {
    let mut parts = tok.split(':');
    let path = parts.next()?;

    // Must look like a path: contain a separator and either be absolute /
    // home-relative, an explicit `./`|`../` reference, or carry a file
    // extension in its final segment.
    if !path.contains('/') {
        return None;
    }
    let is_abs = path.starts_with('/') || path.starts_with('~');
    let is_dotslash = path.starts_with("./") || path.starts_with("../");
    let last = path.rsplit('/').next().unwrap_or("");
    let has_ext = last.contains('.');
    if !(is_abs || is_dotslash || has_ext) {
        return None;
    }

    let line = parts.next().and_then(|s| {
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<u32>().ok()
        } else {
            None
        }
    });

    Some((path, line))
}

/// Directory names that make a one-slash relative path plausible.
const PATH_WORDS: &[&str] = &[
    "src",
    "lib",
    "bin",
    "include",
    "app",
    "apps",
    "pkg",
    "cmd",
    "internal",
    "api",
    "ui",
    "test",
    "tests",
    "spec",
    "docs",
    "doc",
    "scripts",
    "tools",
    "build",
    "dist",
    "vendor",
    "node_modules",
    "third_party",
    "packages",
    "modules",
    "components",
    "pages",
    "public",
    "static",
    "assets",
    "config",
    "configs",
    "conf",
    "etc",
    "var",
    "tmp",
    "home",
    "usr",
    "opt",
    "mnt",
    "media",
    "root",
    "Users",
    "Volumes",
    "Applications",
    "Desktop",
    "Documents",
    "Downloads",
    "projects",
    "repo",
    "repos",
    "hooks",
    "lua",
    "plugin",
    "autoload",
    "colors",
    "syntax",
    "ftplugin",
    "after",
    "queries",
    "parser",
    "nvim",
    "vim",
    "tmux",
    "zsh",
    "bash",
    "fish",
    "nix",
    "systemd",
    "docker",
    "k8s",
    "helm",
    "examples",
    "example",
    "fixtures",
    "testdata",
];

/// Trim sentence punctuation that `trim_edges` leaves because `.` is a path
/// character, then re-trim any punctuation exposed by the dot.
fn trim_token(raw: &str) -> &str {
    trim_edges(trim_edges(raw).trim_end_matches('.'))
}

fn is_url(tok: &str) -> bool {
    (tok.starts_with("http://") && tok.len() > "http://".len())
        || (tok.starts_with("https://") && tok.len() > "https://".len())
}

/// Split a `path[:line[:col]]` token. Returns `None` for any other colon form.
fn split_suffix(tok: &str) -> Option<(&str, &str)> {
    let mut parts = tok.splitn(2, ':');
    let path = parts.next()?;
    let Some(rest) = parts.next() else {
        return Some((path, ""));
    };
    let mut suffix = rest.split(':');
    let first = suffix.next()?;
    let second = suffix.next();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let valid = digits(first)
        && match second {
            None => true,
            Some(s) => digits(s) && suffix.next().is_none(),
        };
    valid.then_some((path, &tok[path.len()..]))
}

fn is_path_word(segment: &str) -> bool {
    PATH_WORDS
        .iter()
        .any(|word| word.eq_ignore_ascii_case(segment))
}

fn bare_file(path: &str) -> bool {
    if path == "." || path == ".." {
        return false;
    }
    if path.starts_with('.') {
        return !path.chars().all(|c| c == '.');
    }
    let Some((stem, ext)) = path.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && !ext.is_empty()
        && ext.len() <= 5
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && !ext.chars().all(|c| c.is_ascii_digit())
}

fn is_path_shaped(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    if path.starts_with('/')
        || path.starts_with('~')
        || path.starts_with("./")
        || path.starts_with("../")
    {
        return true;
    }
    let slashes = path.matches('/').count();
    if slashes >= 2 {
        return true;
    }
    if slashes == 1 {
        let mut segments = path.split('/');
        let a = segments.next().unwrap_or("");
        let b = segments.next().unwrap_or("");
        let non_alpha = |s: &str| s.chars().any(|c| !c.is_ascii_alphabetic());
        return non_alpha(a) || non_alpha(b) || is_path_word(a) || is_path_word(b);
    }
    bare_file(path)
}

/// Extract path-like tokens without touching the filesystem.
///
/// Unlike [`extract`], this keeps directories, nonexistent paths, and bare
/// filenames, and preserves any `:line[:col]` suffix exactly as displayed.
/// Prose, version numbers, and word pairs are filtered out. Tokens are deduped
/// in document order.
pub(crate) fn extract_tokens(text: &str) -> Vec<String> {
    const CHROME: [char; 13] = [
        '│', '┃', '╭', '╮', '╰', '╯', '─', '━', '═', '├', '┤', '●', '∴',
    ];

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let cleaned = line.replace(CHROME, " ");
        for raw in cleaned.split_whitespace() {
            let tok = trim_token(raw);
            if tok.is_empty() {
                continue;
            }
            if is_url(tok) {
                if seen.insert(tok.to_string()) {
                    out.push(tok.to_string());
                }
                continue;
            }
            let Some((path, _suffix)) = split_suffix(tok) else {
                continue;
            };
            if is_path_shaped(path) && seen.insert(tok.to_string()) {
                out.push(tok.to_string());
            }
        }
    }
    out
}

/// Resolve a path token to an absolute, lexically-normalized [`PathBuf`].
pub(crate) fn resolve(path: &str, cwd: &Path) -> PathBuf {
    let expanded = if let Some(rest) = path.strip_prefix('~') {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(format!("{home}{rest}"))
    } else if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        cwd.join(path)
    };
    normalize(&expanded)
}

/// Lexically normalize a path (resolve `.` and `..` without touching the fs).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::Prefix(_) => out.push(comp.as_os_str()),
            Component::Normal(s) => out.push(s),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    fn always(_: &Path) -> bool {
        true
    }

    #[test]
    fn extracts_absolute_with_line() {
        let c = extract(
            "error at /tmp/a/b.rs:42:7 in build",
            Path::new("/x"),
            &always,
        );
        assert_eq!(
            c,
            vec![ScrapedPath {
                path: "/tmp/a/b.rs".into(),
                line: Some(42)
            }]
        );
    }

    #[test]
    fn resolves_relative_against_cwd() {
        let c = extract("modified src/main.rs", Path::new("/repo"), &always);
        assert_eq!(c[0].path, "/repo/src/main.rs");
    }

    #[test]
    fn strips_box_chrome() {
        let c = extract("│ ● /tmp/x.py │", Path::new("/"), &always);
        assert_eq!(c[0].path, "/tmp/x.py");
    }

    #[test]
    fn dedupes_keeping_newest_and_orders_newest_first() {
        let text = "/tmp/old.rs\n/tmp/a.rs\n/tmp/old.rs:9";
        let c = extract(text, Path::new("/"), &always);
        assert_eq!(
            c[0],
            ScrapedPath {
                path: "/tmp/old.rs".into(),
                line: Some(9)
            }
        );
        assert_eq!(c[1].path, "/tmp/a.rs");
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn drops_nonexistent() {
        let c = extract("/tmp/ghost.rs", Path::new("/"), &|_| false);
        assert!(c.is_empty());
    }

    #[test]
    fn tilde_expands() {
        let _guard = crate::state::ENV_LOCK.lock().unwrap();
        let old = std::env::var_os("HOME");
        std::env::set_var("HOME", "/home/u");
        let c = extract("see ~/notes.md", Path::new("/"), &always);
        match old {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
        assert_eq!(c[0].path, "/home/u/notes.md");
    }

    #[test]
    fn tokens_keep_dirs_bare_names_and_suffixes() {
        let c = extract_tokens("see src/components /tmp/ghost.rs README.md:12 src/main.rs:10:2");
        assert_eq!(
            c,
            vec![
                "src/components",
                "/tmp/ghost.rs",
                "README.md:12",
                "src/main.rs:10:2"
            ]
        );
    }

    #[test]
    fn tokens_dedupe_in_document_order() {
        let c = extract_tokens("/tmp/a.rs\n/tmp/b.rs /tmp/a.rs");
        assert_eq!(c, vec!["/tmp/a.rs", "/tmp/b.rs"]);
    }

    #[test]
    fn tokens_strip_chrome() {
        let c = extract_tokens("│ ● /tmp/x.py │");
        assert_eq!(c, vec!["/tmp/x.py"]);
    }

    #[test]
    fn tokens_keep_urls_home_and_relative_files() {
        let c = extract_tokens(
            "see https://mantis.fortinet.com/bug_view_page.php?bug_id=1364479 and \
             ~/mantis-auth.json and ~/.config/herdr/config.toml and config.toml and \
             .claude/plans/don-t-really-do-plan-jolly-flask.md and target/release/herdr-nvim",
        );
        assert_eq!(
            c,
            vec![
                "https://mantis.fortinet.com/bug_view_page.php?bug_id=1364479",
                "~/mantis-auth.json",
                "~/.config/herdr/config.toml",
                "config.toml",
                ".claude/plans/don-t-really-do-plan-jolly-flask.md",
                "target/release/herdr-nvim",
            ]
        );
    }

    #[test]
    fn tokens_drop_prose_and_word_pairs() {
        let c = extract_tokens(
            "address. import. cookies/tokens 3. 143:1/165 herdr-nvim.shell-popup \
             keys.command insertion. binding. cursor. pick-path. PWD/target binary. \
             [cite: 1]",
        );
        assert!(c.is_empty(), "{c:?}");
    }

    #[test]
    fn tokens_strip_trailing_punctuation() {
        let c = extract_tokens("config.toml. src/main.rs; [README.md] (src/components).");
        assert_eq!(
            c,
            vec!["config.toml", "src/main.rs", "README.md", "src/components"]
        );
    }

    #[test]
    fn real_pi_fixture_yields_candidates() {
        let text = include_str!("../tests/fixtures/agent_output_pi.txt");
        // existence check: only require extraction to find path-shaped tokens
        let c = extract(text, Path::new("/"), &always);
        assert!(
            !c.is_empty(),
            "no candidates extracted from real agent output"
        );
    }
}
