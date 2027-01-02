# herdr-nvim Design

> Scope: repository root | Last verified: 2027-01-01 (working tree)

## Purpose & Boundaries

- **Owns:** Herdr actions/CLI, one headless Neovim daemon per tab, sidebar layout, agent/pane file discovery, popup shell scripts, and the Lua UI that talks to the Rust binary.
- **Does not own:** Herdr server/CLI, Neovim configuration, agent CLIs, or user files/sessions. The binary never executes captured content; shell-popup runs a configured or bundled script with that text on stdin.

## Entry Points & Flow

- `herdr-plugin.toml` -> `src/main.rs:run` -> command modules (`toggle`, `edit`, `pick-file`, `pick-path`, `capture`, `shell-popup`, `ask`, `send`, `event`, `startup`, `gc`).
- `src/context.rs:from_env` reads `HERDR_PLUGIN_CONTEXT_JSON` and `HERDR_*`; `src/sidebar.rs:Host` binds config, Herdr, context, tab, and session key.
- `src/herdr.rs:rpc` speaks NDJSON over the Herdr socket; `pane_read` uses `pane.read`, while `pane_send_input` uses `pane.send_input`.
- `src/sidebar.rs:toggle` -> `has_file_backed_instance` -> existing toggle path or `capture_agent_to_temp` -> `src/edit.rs:edit` -> daemon `hide drop`.
- `src/pick.rs:pick_inner` -> `choose_target` -> `gather_with_scrapes` -> handoff JSON -> `lua/herdr-nvim/picker.lua:P.open_file`. With `--popup`, a closed sidebar attaches to the daemon; an open sidebar gets a short-lived standalone Nvim so its window is untouched.
- `src/sidebar.rs:popup` / `open_popup` -> `plugin_popup_open` for the `popup` pane (Neovim in a modal popup, same per-tab daemon).
- `src/shell.rs:shell_popup` -> capture `pane.read` -> resolve shell/script and cwd -> `skills::discover(cwd)` -> private temp dir -> `run_popup_with_env(..., HERDR_NVIM_SKILLS + HERDR_NVIM_SKILL_RECORDS)` -> `plugin_popup_open(..., cwd)` -> wait for the script status file -> `popup_close` -> `pane_send_input`.
- `src/shell.rs:shell_popup_pane` -> `exec` the resolved shell with `-c` and a wrapper that redirects the script's stdin/stdout/stderr and records its exit status.
- `src/capture.rs:capture_to_temp` -> `src/edit.rs:edit`; `capture_agent_to_temp` supplies the tab's agent for `prefix+e`.
- `plugin/herdr-nvim.lua` defines user commands; `lua/herdr-nvim/bridge.lua:M.run` invokes the binary asynchronously and decodes JSON; `lua/herdr-nvim/init.lua:M.setup` installs keymaps/autocmds.

## Key Files

- `src/main.rs` — CLI dispatch; `UI_COMMANDS` failures become Herdr toasts when `HERDR_ENV` is set.
- `src/herdr.rs` — Herdr RPC/CLI wrapper, pane/agent types, popup open/close, pane shell/process lookup.
- `src/context.rs` — invocation context and cwd resolution.
- `src/sidebar.rs` — `Host`, sidebar open/focus/hide, layout recovery, toggle decision, `open_popup`.
- `src/shell.rs` — shell-popup action and pane entrypoint, shared `run_popup`/`run_popup_with_env` handoff, shell/script resolution, temp handoff, result/status protocol.
- `src/skills.rs` — read-only Claude skill discovery: profile config roots, project `.claude/skills`, enabled plugin installs, frontmatter filters, name dedupe/source tags, canonical SKILL.md paths for the bundled picker.
- `src/pathpick.rs` + `scripts/herdr-nvim-path-popup.sh` — tab-wide path picker; reuses the shell-popup popup and fzf multi-select.
- `scripts/herdr-nvim-shell-popup-default.sh` + `scripts/herdr-nvim-skill-preview.sh` — default Claude skill/fzf/navi script with Claude/shell heuristics and author/SKILL.md preview.
- `src/daemon.rs` — daemon spawn/stop/liveness, socket paths, file-buffer detection, `gc`.
- `src/state.rs` — `State`/`DaemonRecord`, `StateFile` flock, atomic JSON persistence, state-dir resolution.
- `src/pick.rs` — tab-local target selection, focused/agent scrapes, candidate handoff.
- `src/candidates.rs`, `src/extract.rs`, `src/gitscan.rs`, `src/sessions.rs` — candidate merge/dedupe, path extraction, Git scans, transcript mining.
- `src/capture.rs` — scroll-aware line budgeting and temp Markdown capture.
- `src/edit.rs` — file/line parsing and `hide drop` into the sidebar daemon.
- `src/send.rs`, `src/ask.rs` — agent target resolution, annotation delivery, prompt construction.
- `src/layout.rs` — pure sidebar layout planning.
- `src/config.rs`, `src/setup.rs` — config parsing, config-dir resolution, one-time config/key setup.
- `lua/herdr-nvim/*.lua`, `plugin/herdr-nvim.lua` — picker, annotations, ask/reply UI, reload/review, binary bridge.

## Invariants & Failure Modes

- **State identity:** state is keyed by Herdr session socket + tab ID; each tab has at most one daemon and one sidebar pane.
- **Locking:** `StateFile` holds the global `daemons.lock`; `tab_lock` serializes per-tab daemon/layout work. Never hold the state lock across spawn, stop, or socket waits.
- **Daemon identity:** signal a PID only after `ps` start-time and socket checks. `daemon::stop` saves modified buffers when `HERDR_NVIM_SAVE_ON_CLOSE=1`, then escalates `qall` → `qall!` → SIGTERM → SIGKILL.
- **Recovery:** `recover_all` finishes interrupted layout maneuvers before commands. `existing_sidebar` adopts or clears records using terminal identity and process ownership.
- **Toggle safety:** `has_file_backed_instance` counts normal file buffers, listed or not. Unknown state preserves old behavior; a missing/dead daemon counts as no file-backed instance.
- **Capture:** `read_plan` avoids TUI-driven history scrolling by default, clamping to `PaneInfo.scroll` host scrollback. `HERDR_NVIM_CAPTURE_APP_HISTORY=1` or `--app-history` opts into application-owned history; unknown scroll geometry falls back to `visible`.
- **Capture files:** `capture_to_temp` writes unique `0600` files under `std::env::temp_dir()` and never executes them.
- **Picker scope:** automatic agent selection is tab-local; explicit `--target` may cross tabs. Focused-pane content is scraped in addition to the agent pane. Repo-wide files come only from the agent cwd and only when an agent exists.
- **Candidate visibility:** session/git/pane-mentioned entries are `session: true`; repo-only entries are `session: false`. Empty-query picker shows only `session: true`; typing searches all.
- **Extraction:** `extract::parse_token` requires path-shaped tokens containing `/`; bare filenames are not special-cased. Existence uses `is_file()`, so directories are excluded.
- **Popups:** Herdr popups have no pane id and reject `target_pane_id`. `plugin_popup_open` therefore never sends a target and never requires `plugin_pane/pane`; popup commands are never recorded as the sidebar.
- **Picker popup:** `pick-file --popup` attaches to the per-tab daemon when the sidebar is closed. When the sidebar is open it uses a short-lived standalone Nvim, because two `--remote-ui` clients of one daemon share a window layout and would move the sidebar together.
- **Shell popup:** `shell-popup` captures visible text, runs a configured or bundled executable in a popup shell with that text on stdin, and pastes stdout at the original pane's cursor. The script contract is stdin → stdout, non-zero/empty output pastes nothing.
- **Shell popup handoff:** the action creates a `0700` temp dir under `state_dir/shell-popup`, passes script/input/result/status/stderr paths plus `HERDR_NVIM_PANE_*` metadata, the custom-script `HERDR_NVIM_SKILLS` list, and the bundled-only `HERDR_NVIM_SKILL_RECORDS` path list through the popup env, waits up to 5 minutes for the status file, closes the popup, and removes the temp dir on every exit path.
- **Skill discovery:** `src/skills.rs` only reads files. Config roots are `$CLAUDE_CONFIG_DIR`, `~/.claude`, `~/.claude-*`, and hidden home dirs containing a `claude` child. Project skills are scanned from the pane cwd upward only as far as the repository root (cwd only outside a repo); plugin skills recurse enabled installs from `plugins/installed_plugins.json`, filtered by `settings.json` `enabledPlugins` when present. User/project names use frontmatter `name:`, skip `user-invocable: false` and `skillOverrides: off`, and are deduped by invocable name with project > user/profile precedence. Plugin names are `<plugin>:<skill>` with `[plugin]` source; user/profile and project rows use `[user]`/`[project]`. `HERDR_NVIM_SKILL_RECORDS` adds the canonical SKILL.md path; author metadata is resolved by the popup script from the me-env index, not by discovery.
- **Shell popup process:** `shell-popup-pane` execs the resolved shell with `-c` (no startup files by default). `HERDR_NVIM_SHELL=zsh -i` opts into `.zshrc` for aliases/functions; `HERDR_NVIM_SHELL=env ZDOTDIR=/abs/path zsh -i` keeps that environment from a minimal rc instead of a full `.zshrc`. The wrapper traps EXIT so a cancelled picker still writes its status; `exec` would skip the trap.
- **Path picker:** `pick-path` reads visible text from every pane in the invoking tab and extracts path-shaped tokens (URLs, files/dirs, bare filenames, `:line[:col]` suffixes) with no existence checks, then inserts the fzf multi-selection space-separated into the invoking pane. It reuses the shell-popup popup and `run_popup` handoff. `extract_tokens` is pure: it trims trailing sentence punctuation, keeps URLs/absolute/home/multi-segment paths, accepts one-slash paths only with a path-word or non-alpha segment, accepts bare names only with a 1–5 char alphanumeric extension or dotfile form, rejects other colon forms, and dedupes in document order.
- **Default script heuristics:** Claude panes use text between the last two long rule lines, normalize Claude Code's U+00A0 prompt padding (which POSIX `[[:space:]]` does not match), and remember whether the original input ended in whitespace. Exact `/` with no trailing whitespace runs fzf over `HERDR_NVIM_SKILL_RECORDS` with `name [source] author` rows (the SKILL.md path stays hidden) and prints `<skill> ` so the existing slash becomes `/<skill> `. The preview shows `Author: <name|unknown>` plus the SKILL.md body. Author data comes only from the me-env-maintained `~/.claude/skill-knowledge.json` symlink; jq/index absence drops the author column but keeps the preview. Missing fzf/skills, cancellation, and empty selection are silent no-ops. Other non-empty Claude input strips a skill's leading `/` and maps first word → `navi --tag-rules`, rest → `--query`; Navi stdout gets one leading space when the captured input did not end in whitespace. Shell panes use the last two words of the last non-empty line. Other panes use fzf. Empty/ambiguous guesses fall back to fzf; missing fzf/navi falls back to plain text.
- **Build trap:** `scripts/build.sh` source builds must pass `--target-dir "$root/target"`; otherwise `CARGO_TARGET_DIR` can put the binary where `herdr-plugin.toml` cannot find it.
- **Daemon environment:** `spawn` scrubs caller pane/action env, including picker handoff/standalone markers, then sets `HERDR_NVIM_DAEMON`, `HERDR_NVIM_TAB_ID`, `HERDR_NVIM_SOCKET`, `HERDR_TAB_ID`, `HERDR_NVIM_STATE_DIR`, and optional workspace/config/plugin-root values.
- **State writes:** `StateFile::save` writes `daemons.json.tmp`, fsyncs, then renames. Corrupt JSON is quarantined rather than trusted.

## Configuration & State

- `src/config.rs:load` reads `config.env`, then lets `HERDR_NVIM_*` environment variables override it.
- `src/config.rs:config_dir` resolves `HERDR_PLUGIN_CONFIG_DIR` → `HERDR_NVIM_CONFIG_DIR` → derived XDG path (if present) → `herdr plugin config-dir`.
- `src/state.rs:state_dir` resolves `HERDR_PLUGIN_STATE_DIR` → `HERDR_NVIM_STATE_DIR` → `$XDG_STATE_HOME/herdr/plugins/<id>` (or `~/.local/state`).
- `src/setup.rs:ensure_config_env` seeds `config.env` once; `setup_keys` appends `prefix+e`/`prefix+f`/`prefix+shift+f` only when those keys and actions are free. Popup keys are documented for manual binding.
- Shell popup knobs: `HERDR_NVIM_SHELL` (empty = auto-detect), `HERDR_NVIM_SHELL_SCRIPT` (empty = bundled skill/fzf/navi script), `HERDR_NVIM_SHELL_CAPTURE_LINES` (default 20). Custom scripts also receive `HERDR_NVIM_SKILLS` (newline-separated `name<TAB>source`, sorted by name); the bundled script additionally receives `HERDR_NVIM_SKILL_RECORDS` (`name<TAB>source<TAB>skill_md`).

## Test & Verify

- `make test` — format check, clippy, Rust tests, Lua tests, install-script checks.
- `make lua T=picker` — one Lua suite (`scripts/lua-tests.sh picker`).
- `sh -n scripts/herdr-nvim-shell-popup-default.sh scripts/herdr-nvim-skill-preview.sh` — bundled shell script syntax.
- `scripts/shell-popup-tests.sh` — default script heuristics with fake `navi`/`fzf`, including Claude Code's U+00A0 prompt padding, exact-`/` skill selection/source/author columns, preview fallback/body stripping, no-op paths, and Navi separator spacing (run by `make scripts`).
- `scripts/path-popup-tests.sh` — pick-path fzf contract with a fake `fzf` (run by `make scripts`).
- `scripts/build-tests.sh` — offline install/build refusal paths.
- `make e2e` — real throwaway Herdr session; mutates plugin state, not CI.
- `cargo test --locked --target-dir "$PWD/target"` — use when `CARGO_TARGET_DIR` is set globally.