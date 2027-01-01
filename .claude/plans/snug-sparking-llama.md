# TASK-7: Claude Code skill fzf-select in `shell-popup`

## Context

TASK-7 has only its title and no acceptance criteria. The requested behavior is
an fzf skill selector inside the existing `shell-popup` action:

- Trigger only when the Claude Code input is exactly `/`. Empty input, `/ `,
  partial skill names, and complete `/skill` input keep their existing paths.
- Selection completes the slash to `/<skill> ` and closes the popup. The user
  can type arguments directly or invoke `shell-popup` again for Navi.
- Rows show the invocable name plus a `[user]`, `[project]`, or `[plugin]`
  source tag.
- Sources are user/profile skills, project skills, and enabled plugin skills.
- Missing fzf, an empty skill list, cancellation, and empty selection are
  silent no-ops.
- Fix the existing Navi path too: when captured Claude input does not end in
  whitespace, prefix one space to Navi's output so `/skill` + `args` becomes
  `/skill args`, not `/skillargs`.

Current code: `scripts/herdr-nvim-shell-popup-default.sh` extracts Claude input
between the last two rules and maps `/skill ...` to `navi --tag-rules`. Empty
input currently falls through to the generic line picker. `src/shell.rs:run_popup`
owns the popup/env handoff and is shared with `pick-path`.

## Approach

### 1. Add skill discovery (`src/skills.rs`, `src/main.rs`)

Add a read-only discovery module and register it in `src/main.rs`. Return
`name<TAB>source` records, sorted by name and deduplicated by invocable name
with project > user/profile precedence (plugin names are namespaced).

- **Config roots:** `$CLAUDE_CONFIG_DIR`, `~/.claude`, `~/.claude-*`, and hidden
  home directories containing a `claude` child (covers this machine's
  `~/.fos-exp-ai/claude`). Herdr actions do not inherit the Claude pane's
  `CLAUDE_CONFIG_DIR`, so profile discovery is required for plugin skills here.
- **User skills:** immediate `skills/<name>/SKILL.md` entries under each config
  root.
- **Project skills:** `.claude/skills/<name>/SKILL.md` from the pane cwd and
  each parent up to the repository root (stop at `.git`; without a repository,
  use the cwd only). Do not scan above the repo root.
- **Plugin skills:** read `plugins/installed_plugins.json` in each config root;
  filter with `settings.json` `enabledPlugins` when that map exists; recurse
  each enabled install's `skills/` tree for `SKILL.md`. Include user-scoped
  installs everywhere, and project-scoped installs only when their recorded
  project path matches the pane cwd. Namespace as `<plugin>:<skill>`.
- **Frontmatter:** use `name:` when present (falling back to the directory
  name), and skip `user-invocable: false`. Do not double-prefix a plugin
  `name:` that already starts with `<plugin>:`. Honor `skillOverrides` entries
  whose value is `off`. Skip reserved non-plugin names `synced` and
  `anthropic-skills` / `anthropic-skills:*`.
- Tolerate missing, unreadable, or malformed files without failing the popup.

Unit tests use temp dirs and cover user/project/plugin discovery, repo-root
boundaries, nested plugin skill directories, frontmatter name overrides,
disabled plugins, `user-invocable: false`, `skillOverrides: off`, reserved
names, project-scoped plugin filtering, and deduplication precedence.

### 2. Pass the skill list through the popup handoff (`src/shell.rs`)

- Keep `run_popup` unchanged for `pathpick.rs`; add a `run_popup_with_env`
  wrapper that accepts extra environment entries.
- In `shell_popup`, resolve the pane cwd, call `skills::discover(&cwd)`, and
  pass `HERDR_NVIM_SKILLS` as newline-separated `name<TAB>source` records.
  Document this variable for custom popup scripts.
- No new Herdr action, keybinding, or manifest entry.

### 3. Extend the default popup script

Update `scripts/herdr-nvim-shell-popup-default.sh`:

- Keep the Claude branch keyed on `HERDR_NVIM_PANE_AGENT` as today; do not add
  a foreground-process fallback.
- Make the Claude extractor report both the normalized input and whether the
  original input ended in whitespace. Empty input remains a valid extraction
  but does not open the skill picker.
- Only when the normalized input is exactly `/` and there was no trailing
  whitespace, run fzf over `HERDR_NVIM_SKILLS` (single-select,
  `--prompt='Skills > '`, name and source columns). Print `<skill> ` so the
  existing slash becomes `/<skill> `; then exit.
- Missing fzf or an empty skill list exits successfully with no output.
- For the existing Navi path, prefix one space to the script's stdout when
  the captured Claude input is non-empty and did not end in whitespace. This
  applies to exact `/skill` and to inputs with typed text; an existing
  trailing space is not duplicated. Empty input keeps the old generic path
  without a prefix.
- Complete `/skill` still uses Navi, and all non-Claude behavior is unchanged.

### 4. Regression tests

- Extend `scripts/shell-popup-tests.sh` with a fake fzf and cases for:
  exact `/` selection, empty input not opening the picker, `/ ` not opening
  the picker, cancellation, missing fzf/empty skill list as silent no-ops,
  and source-column passthrough.
- Add Navi-output spacing cases for `/skill`, `/skill ` (already spaced), and
  `/skill arg`; keep the existing navi-argument assertions.
- Add Rust tests in `src/skills.rs` as listed above.

### 5. Documentation

Update `README.md`, `doc/herdr-nvim.txt`, `DESIGN.md`, `config.env.example`,
and `CHANGELOG.md` with the exact `/` trigger, insertion behavior, source
tags, profile/project/plugin discovery, `HERDR_NVIM_SKILLS`, the fzf
requirement, and the Navi separator fix.

## Verification

1. `sh -n scripts/herdr-nvim-shell-popup-default.sh`
2. `scripts/shell-popup-tests.sh`
3. `cargo test --locked --target-dir "$PWD/target" skills`
4. `env -u CARGO_TARGET_DIR make test` (fmt, clippy, Rust, Lua, script checks)
5. Manual Herdr check: in a Claude pane, type `/`, invoke `shell-popup`, and
   confirm `/<skill> ` appears. Invoke it again on a complete `/skill` and
   confirm Navi output is separated by exactly one space. Confirm empty input
   still follows the old generic path.

## Acceptance mapping

- Exact `/` opens fzf and inserts the selected skill with one trailing space.
- User/profile, project, and enabled plugin skills appear with source tags;
  non-user-invocable, disabled, and reserved skills are excluded.
- Empty input and complete `/skill` behavior remain intact, except the Navi
  separator fix.
- Missing fzf/skills and cancellation paste nothing and show no error.
- Automated checks above pass.