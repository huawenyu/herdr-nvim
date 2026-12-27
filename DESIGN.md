# herdr-nvim Design

> Scope: repository root | Last verified: 2026-12-26 (`1bb445f`)

## Purpose & Boundaries

- **Owns:** Herdr actions/CLI, one headless Neovim daemon per tab, sidebar layout, agent/pane file discovery, and the Lua UI that talks to the Rust binary.
- **Does not own:** Herdr server/CLI, Neovim configuration, agent CLIs, or user files/sessions. The binary never executes captured content.

## Entry Points & Flow

- `herdr-plugin.toml` -> `src/main.rs:run` -> command modules (`toggle`, `edit`, `pick-file`, `capture`, `ask`, `send`, `event`, `startup`, `gc`).
- `src/context.rs:from_env` reads `HERDR_PLUGIN_CONTEXT_JSON` and `HERDR_*`; `src/sidebar.rs:Host` binds config, Herdr, context, tab, and session key.
- `src/herdr.rs:rpc` speaks NDJSON over the Herdr socket; `pane_read` uses `pane.read`, while `pane_send_input` uses `pane.send_input`.
- `src/sidebar.rs:toggle` -> `has_file_backed_instance` -> existing toggle path or `capture_agent_to_temp` -> `src/edit.rs:edit` -> daemon `drop`.
- `src/pick.rs:pick_inner` -> `choose_target` -> `gather_with_scrapes` -> handoff JSON -> `lua/herdr-nvim/picker.lua:P.open_file`.
- `src/capture.rs:capture_to_temp` -> `src/edit.rs:edit`; `capture_agent_to_temp` supplies the tab's agent for `prefix+e`.
- `plugin/herdr-nvim.lua` defines user commands; `lua/herdr-nvim/bridge.lua:M.run` invokes the binary asynchronously and decodes JSON; `lua/herdr-nvim/init.lua:M.setup` installs keymaps/autocmds.

## Key Files

- `src/main.rs` — CLI dispatch; `UI_COMMANDS` failures become Herdr toasts when `HERDR_ENV` is set.
- `src/herdr.rs` — Herdr RPC/CLI wrapper, pane/agent types, `PaneScroll` geometry.
- `src/context.rs` — invocation context and cwd resolution.
- `src/sidebar.rs` — `Host`, sidebar open/focus/hide, layout recovery, toggle decision.
- `src/daemon.rs` — daemon spawn/stop/liveness, socket paths, file-buffer detection, `gc`.
- `src/state.rs` — `State`/`DaemonRecord`, `StateFile` flock, atomic JSON persistence, state-dir resolution.
- `src/pick.rs` — tab-local target selection, focused/agent scrapes, candidate handoff.
- `src/candidates.rs`, `src/extract.rs`, `src/gitscan.rs`, `src/sessions.rs` — candidate merge/dedupe, path extraction, Git scans, transcript mining.
- `src/capture.rs` — scroll-aware line budgeting and temp Markdown capture.
- `src/edit.rs` — file/line parsing and `drop` into the sidebar daemon.
- `src/send.rs`, `src/ask.rs` — agent target resolution, annotation delivery, prompt construction.
- `src/layout.rs` — pure sidebar layout planning.
- `src/config.rs`, `src/setup.rs` — config parsing, config-dir resolution, one-time config/key setup.
- `lua/herdr-nvim/*.lua`, `plugin/herdr-nvim.lua` — picker, annotations, ask/reply UI, reload/review, binary bridge.

## Invariants & Failure Modes

- **State identity:** state is keyed by Herdr session socket + tab ID; each tab has at most one daemon and one sidebar pane.
- **Locking:** `StateFile` holds the global `daemons.lock`; `tab_lock` serializes per-tab daemon/layout work. Never hold the state lock across spawn, stop, or socket waits.
- **Daemon identity:** signal a PID only after `ps` start-time and socket checks. `daemon::stop` saves modified buffers when `HERDR_NVIM_SAVE_ON_CLOSE=1`, then escalates `qall` → `qall!` → SIGTERM → SIGKILL.
- **Recovery:** `recover_all` finishes interrupted layout maneuvers before commands. `existing_sidebar` adopts or clears records using terminal identity and process ownership.
- **Toggle safety:** `has_file_buffers` counts normal file buffers, listed or not. Unknown state preserves old behavior; a missing/dead daemon counts as no file-backed instance.
- **Capture:** `read_plan` avoids TUI-driven history scrolling by default, clamping to `PaneInfo.scroll` host scrollback. `HERDR_NVIM_CAPTURE_APP_HISTORY=1` or `--app-history` opts into application-owned history; unknown scroll geometry falls back to `visible`.
- **Capture files:** `capture_to_temp` writes unique `0600` files under `std::env::temp_dir()` and never executes them.
- **Picker scope:** automatic agent selection is tab-local; explicit `--target` may cross tabs. Focused-pane content is scraped in addition to the agent pane. Repo-wide files come only from the agent cwd and only when an agent exists.
- **Candidate visibility:** session/git/pane-mentioned entries are `session: true`; repo-only entries are `session: false`. Empty-query picker shows only `session: true`; typing searches all.
- **Extraction:** `extract::parse_token` requires path-shaped tokens containing `/`; bare filenames are not special-cased. Existence uses `is_file()`, so directories are excluded.
- **Build trap:** `scripts/build.sh` source builds must pass `--target-dir "$root/target"`; otherwise `CARGO_TARGET_DIR` can put the binary where `herdr-plugin.toml` cannot find it.
- **Daemon environment:** `spawn` scrubs caller pane/action env, then sets `HERDR_NVIM_DAEMON`, `HERDR_NVIM_TAB_ID`, `HERDR_NVIM_SOCKET`, `HERDR_TAB_ID`, `HERDR_NVIM_STATE_DIR`, and optional workspace/config/plugin-root values.
- **State writes:** `StateFile::save` writes `daemons.json.tmp`, fsyncs, then renames. Corrupt JSON is quarantined rather than trusted.

## Configuration & State

- `src/config.rs:load` reads `config.env`, then lets `HERDR_NVIM_*` environment variables override it.
- `src/config.rs:config_dir` resolves `HERDR_PLUGIN_CONFIG_DIR` → `HERDR_NVIM_CONFIG_DIR` → derived XDG path (if present) → `herdr plugin config-dir`.
- `src/state.rs:state_dir` resolves `HERDR_PLUGIN_STATE_DIR` → `HERDR_NVIM_STATE_DIR` → `$XDG_STATE_HOME/herdr/plugins/<id>` (or `~/.local/state`).
- `src/setup.rs:ensure_config_env` seeds `config.env` once; `setup_keys` appends `prefix+e`/`prefix+f` only when those keys and actions are free.

## Test & Verify

- `make test` — format check, clippy, Rust tests, Lua tests, install-script checks.
- `make lua T=picker` — one Lua suite (`scripts/lua-tests.sh picker`).
- `scripts/build-tests.sh` — offline install/build refusal paths.
- `make e2e` — real throwaway Herdr session; mutates plugin state, not CI.
- `cargo test --locked --target-dir "$PWD/target"` — use when `CARGO_TARGET_DIR` is set globally.