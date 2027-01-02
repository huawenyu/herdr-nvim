# TASK-22 — author-aware skill picker with SKILL.md preview

Plan: `/mnt/ssd/proj/herdr-nvim/.claude/plans/frolicking-marinating-graham.md`

## Context

The exact-`/` Claude skill picker currently shows only `name` and `[source]`.
`src/skills.rs` discovers skills and passes `name<TAB>source` records through
`HERDR_NVIM_SKILLS`; `scripts/herdr-nvim-shell-popup-default.sh` renders them
with fzf. There is no author column, no author search, and no preview.

Add a visible, searchable author column and an fzf preview containing
`Author: <name|unknown>` followed by the skill's Markdown body (frontmatter
removed). Author metadata comes from a me-env-built knowledge file:

- canonical data: `~/.claude-share/skills/me-env/catalog/skill-knowledge.json`
- symlink maintained by me-env: `~/.claude/skill-knowledge.json`
- herdr-nvim reads only `~/.claude/skill-knowledge.json`; it never invokes the
  Python builder and never reads the canonical path directly.

Author resolution is `metadata.author` (also accept top-level `author`), then
the owner portion of `~/.agents/.skill-lock.json` `source`, then `unknown`.
The existing `HERDR_NVIM_SKILLS` two-field contract stays unchanged; a new
`HERDR_NVIM_SKILL_RECORDS` carries the SKILL.md path for the bundled script.

## Approach

### 1. Add the me-env skill-knowledge builder

Create `~/.claude-share/skills/me-env/catalog/skill_knowledge.py` (Python 3
stdlib only). Port the discovery semantics already implemented in
`src/skills.rs` rather than inventing a different scope:

- profile roots: `$CLAUDE_CONFIG_DIR`, `~/.claude`, `~/.claude-*`, and hidden
  home directories containing a `claude` child;
- shared roots: `~/.claude-share/skills` and `~/.agents/skills`;
- project `.claude/skills` directories from the `projects` keys in each
  profile's `.claude.json` (plus `~/.claude.json`), walking from each recorded
  project to its repository root like `project_skill_dirs`;
- enabled plugin installs from each profile's
  `plugins/installed_plugins.json`, filtered by `settings.json`
  `enabledPlugins` when present, recursing `installPath/skills`.

Parse `name`, `user-invocable`, `metadata.author`, and top-level `author` from
SKILL.md frontmatter. Skip `user-invocable: false`; namespace plugin skills as
`<plugin>:<skill>`. Resolve author as frontmatter author, then the owner from
`~/.agents/.skill-lock.json` (`firecrawl/anydoc` → `firecrawl`), else an empty
string. Deduplicate by canonical SKILL.md path and sort by name/path.

Write this schema atomically:

```json
{
  "schema_version": 1,
  "generated_at": "...",
  "roots": ["..."],
  "skills": [
    {
      "name": "convert-documents-to-markdown",
      "author": "firecrawl",
      "source": "user",
      "path": "/abs/skill/dir",
      "skill_md": "/abs/skill/dir/SKILL.md"
    }
  ]
}
```

Default output is
`~/.claude-share/skills/me-env/catalog/skill-knowledge.json`. After writing,
create/replace the `~/.claude/skill-knowledge.json` symlink to that file;
refuse to overwrite an existing non-symlink. Support repeatable `--root`,
`--output`, and `--no-link` for isolated tests. Document the build command,
JSON contract, author fallback, and symlink in
`~/.claude-share/skills/me-env/SKILL.md`.

### 2. Preserve the popup env contract and add paths

Update `src/skills.rs`:

- add the absolute SKILL.md path to `Skill` (set in `load_skill`);
- keep the existing `HERDR_NVIM_SKILLS` output exactly `name<TAB>source`;
- add a parallel `HERDR_NVIM_SKILL_RECORDS` value containing
  `name<TAB>source<TAB>skill_md`, in the same sorted order;
- format both from one discovery pass, and reject paths that cannot be
  represented safely as a UTF-8 tab-separated record.

Update `src/shell.rs:shell_popup` to pass both variables. Custom scripts keep
their current `HERDR_NVIM_SKILLS` behavior; only the bundled script consumes
the new records variable.

### 3. Add author search and preview to the bundled picker

Add executable `scripts/herdr-nvim-skill-preview.sh`:

- arguments: author and SKILL.md path;
- print `Author: <author>` (or `unknown`), a blank line, then the SKILL.md
  body with a leading YAML frontmatter block removed;
- use `awk` for frontmatter stripping and handle an unreadable file without
  failing the popup.

Update the exact-`/` branch of
`scripts/herdr-nvim-shell-popup-default.sh`:

- read `~/.claude/skill-knowledge.json` only (no fallback to the me-env
  canonical path);
- when `jq` and the JSON are available, join
  `HERDR_NVIM_SKILL_RECORDS` to the JSON by `skill_md` and emit
  `name<TAB>[source]<TAB>author<TAB>skill_md` rows, using `unknown` for
  missing authors;
- run fzf with `--with-nth=1,2,3 --nth=1,2,3` so name/source/author are
  displayed and searchable while the path stays hidden, and use
  `herdr-nvim-skill-preview.sh {3} {4}` as `--preview`;
- when jq or the JSON is unavailable, keep the current name/source picker but
  still preview the SKILL.md body from the records path with author `unknown`;
- preserve selection behavior: only the first field is inserted as
  `/<skill> `, and cancellation/empty selection remains a silent no-op.

### 4. Tests and documentation

- `src/skills.rs`: extend discovery tests to cover the new path records while
  asserting the legacy name/source list is unchanged.
- `scripts/shell-popup-tests.sh`: add fixtures for author joining, visible
  author columns, hidden path/search fields, preview command arguments, and
  jq/JSON-missing fallback with preview still present. Execute
  `herdr-nvim-skill-preview.sh` directly to verify frontmatter stripping.
- Add a stdlib `unittest` suite beside the me-env builder covering author
  precedence, lock-owner fallback, project/plugin discovery, JSON output, and
  symlink creation/refusal.
- Update `README.md`, `doc/herdr-nvim.txt`, `config.env.example`, `DESIGN.md`,
  and `CHANGELOG.md` with the author column, preview, new env var, me-env
  build/symlink contract, and jq-optional fallback.

## Verification

1. `sh -n scripts/herdr-nvim-shell-popup-default.sh scripts/herdr-nvim-skill-preview.sh`
2. `python3 -I ~/.claude-share/skills/me-env/catalog/skill_knowledge_test.py`
3. Build the real index with
   `python3 -I ~/.claude-share/skills/me-env/catalog/skill_knowledge.py`, then
   verify `readlink -f ~/.claude/skill-knowledge.json` and inspect authors with
   `jq '.skills[] | select(.author != "") | {name, author}'`.
4. `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
   `cargo test --locked --target-dir "$PWD/target"`, and `make scripts`
   (or `make test` for the full suite).
5. Manual: open the exact-`/` picker, confirm author is visible and searchable,
   confirm the preview shows author plus body without frontmatter, and confirm
   selecting a row still inserts only `/<skill> `.