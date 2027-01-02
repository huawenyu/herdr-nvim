# herdr-nvim

Neovim integration for [Herdr](https://herdr.dev).

- **Full-height Neovim sidebar, one key to toggle.** Your panes move into
  the left half and nvim takes the right, full height; toggle it off and
  Herdr restores the original layout. Each tab gets its own Neovim, backed
  by a headless daemon that survives the toggle — buffers, cursor, undo, LSP
  and pending annotations are all still there when you reopen it. Herdr
  stops the daemons of closed tabs automatically (saving unsaved buffers
  first).
- **Fuzzy file picker.** `prefix+f` opens on the files your agent touched
  this session plus files mentioned in the pane's recent output (newest
  first, with diff stats); type to fuzzy-search the whole repo; `⏎` opens
  the file in the sidebar at the right line. `prefix+alt+f` runs the same
  picker in a modal popup instead.
- **Ask the agent about the code you are looking at.** Select lines (or just
  sit on one), `<leader>ac`, type a message, `⌃s` — it goes straight to any
  agent in the workspace (Claude Code, Codex, pi, OpenCode, …) with
  `file:line`, the code and git context attached. `@` in the composer attaches
  another file. `<leader>ar` keeps the conversation going.
- **Focus lands on the agent.** Asking takes you to the agent's own pane, where
  you were going to read the answer anyway; `prefix+e` brings you back. Prefer
  to stay in the code? `after_ask = "reply"` shows the answer in a float that
  does not take focus instead. Either way your statusline says what the agent is
  doing (`◑ working`, `⏸ waiting for you`, `✓ done`), so you know whether it is
  busy without looking away.
- **Step through what the agent changed.** Its edits are marked where they
  landed; `]r` / `[r` move between them, `<leader>au` puts one back the way it
  was, `<leader>ak` marks it reviewed. It refuses to revert a hunk you have
  since edited yourself.
- **Code annotations for a batch review.** When you want to mark up several
  places first and send them as one request, comment lines or selections and
  flush the queue with `<leader>aS`.
- **Files edited by agents reload in the sidebar** while your pending
  annotations stay attached.

![The sidebar showing review.lua, with the agent's answer in a float that does not take focus](doc/reply.svg)

*A real capture of `after_ask = "reply"`: `<leader>ac` on a file in the sidebar,
and the agent's answer arriving in Neovim without taking focus. The default is
`"focus"`, which takes you to the agent's own pane instead. Regenerate it with
`herdr pane read <pane> --source visible --format ansi | scripts/termshot.py >
doc/reply.svg`.*

The Herdr side is a single Rust binary that serves every manifest entrypoint;
the Neovim side is a small Lua plugin that shells out to that binary. Both
ship in this repository, so `herdr plugin install jtnovellis/herdr-nvim` is
the whole installation — the sidebar daemon loads the bundled Lua when your
own Neovim config does not already provide it.

Full reference: `:help herdr-nvim` (or [doc/herdr-nvim.txt](doc/herdr-nvim.txt)).

## Requirements

- Herdr 0.8.2 or newer, on Linux or macOS
- Neovim 0.11 or newer (`--remote-ui` and `:detach`)
- A Rust toolchain (`cargo`, 1.82+) **only** if there is no prebuilt binary
  for your platform — installing normally downloads one
- `git` for the branch/repo context in prompts (optional)
- `fzf` for the exact-`/` Claude skill picker and `pick-path`; `navi` or `nk`
  for the default shell-popup's tag/query handoff. The skill picker is a
  silent no-op without fzf; the other paths keep their existing fallbacks.
- `jq` (optional) for the skill picker's author column/search from the me-env
  index; without it, the name/source picker and SKILL.md preview still work.

## Install

### 1. The Herdr plugin

From GitHub:

```sh
herdr plugin install jtnovellis/herdr-nvim
```

Herdr runs `scripts/build.sh`, which downloads the prebuilt binary for your
platform, verifies its SHA-256 against the `SHA256SUMS` published with the same
release, and only falls back to `cargo build --release --locked` when there is
no matching asset. A checksum mismatch aborts the install rather than
falling back. Release binaries carry Sigstore build provenance:

```sh
gh attestation verify --repo jtnovellis/herdr-nvim \
  herdr-nvim-aarch64-apple-darwin.tar.gz
```

`HERDR_NVIM_NO_DOWNLOAD=1` always builds from source.
[SECURITY.md](SECURITY.md) is the full trust model.

Or from a local checkout while developing (`plugin link` does not build):

```sh
cargo build --release
herdr plugin link .
```

If `CARGO_TARGET_DIR` is set, build with `--target-dir "$PWD/target"` (or
`env -u CARGO_TARGET_DIR make`) so the binary lands in `target/release`, where
`herdr-plugin.toml` expects it.

Bind the keys. A plugin manifest cannot declare keybindings — those live in
your own `config.toml` — so run this once:

```sh
herdr plugin action invoke setup-keys --plugin herdr-nvim
```

It adds `prefix+e` (toggle), `prefix+f` (file picker), and `prefix+shift+f`
(path picker), backs the file up first, skips any key you already use, and
reloads the config so they work straight away. `:checkhealth herdr-nvim` tells
you when they are missing.

`prefix+e` hides the sidebar only when you are already in it; pressed from
anywhere else it takes you there. So it is one key for the whole round trip:
ask an agent, land in its pane, `prefix+e` back to the code. If the tab has no
file-backed Neovim instance, the first toggle captures the focused pane's
recent output to a temporary Markdown file and opens it; an existing file
buffer keeps the original toggle behavior. Invoked from the sidebar itself,
it captures the tab's agent instead, if one exists.

To do it yourself instead: Herdr's built-in `edit_scrollback` action uses
`prefix+e` by default (it opens the pane's scrollback in `$EDITOR`, which
looks like "nvim without my project"), so move it when you take that key:

```toml
[keys]
edit_scrollback = "prefix+shift+e"

[[keys.command]]
key = "prefix+e"
type = "plugin_action"
command = "herdr-nvim.toggle"
description = "toggle Neovim sidebar"
```

Then `herdr server reload-config`. The sidebar starts like `nvim` with no
arguments (your dashboard); set `HERDR_NVIM_ARGS=.` in `config.env` to start
on the project directory instead (oil/netrw/explorer, depending on your setup).

And the file picker:

```toml
[[keys.command]]
key = "prefix+f"
type = "plugin_action"
command = "herdr-nvim.pick-file"
description = "open file from agent output"
```

For a modal Neovim over the current pane instead of a tiled sidebar:

```toml
[[keys.command]]
key = "prefix+alt+e"
type = "plugin_action"
command = "herdr-nvim.popup"
description = "open Neovim popup"
```

`prefix+alt+e` opens this tab's Neovim in a modal popup (80% of the tab, no
tiled pane), attached to the same per-tab daemon as the sidebar, so its
buffers, LSP clients and undo history are the ones you already have. Closing
the popup leaves the daemon running.

The file picker has a popup variant too:

```toml
[[keys.command]]
key = "prefix+alt+f"
type = "plugin_action"
command = "herdr-nvim.pick-file-popup"
description = "open file from agent output in popup"
```

`prefix+alt+f` shows the same picker and opens the selection in the popup,
without opening or changing the sidebar. With the sidebar closed it attaches
to the same per-tab daemon; with the sidebar open it uses a short-lived Nvim
so the sidebar's window and unsaved buffer stay untouched.

For a shell-driven picker, `prefix+alt+i` (the `shell-popup` action) opens the
focused pane's shell in a modal popup. It passes the pane's recent visible
lines to a script on stdin and pastes the script's stdout back at the pane's
cursor. The default script turns the text into a navi tag and query: the
first word becomes `--tag-rules`, the rest becomes `--query`.

On a Claude Code pane the script reads the input between the last two
horizontal rules and normalizes the non-breaking space after the prompt arrow.
When that input is exactly `/` with no trailing whitespace, the popup becomes
an fzf skill selector. Rows show the invocable name and a `[user]`,
`[project]`, or `[plugin]` source tag. When the me-env skill-knowledge index is
available, rows also show an author column, and fzf searches name, source, and
author. The preview pane shows `Author: <name|unknown>` followed by the
SKILL.md body without its frontmatter. User/profile skills come from
`skills/<name>/SKILL.md` under `$CLAUDE_CONFIG_DIR`, `~/.claude`, `~/.claude-*`,
and hidden home directories that contain a `claude` child; project skills come
from `.claude/skills` in the pane cwd and each parent up to the repository
root; plugin skills come from enabled installs in each profile's
`plugins/installed_plugins.json`, filtered by `settings.json` `enabledPlugins`
when that map exists. Project-scoped plugin installs apply only to their
recorded project directory. Skills marked `user-invocable: false`, plugins
that are disabled, `skillOverrides` entries set to `off`, and reserved
non-plugin names are excluded.

Selecting a row completes the slash to `/<skill> ` and closes the popup: type
arguments directly, or invoke `shell-popup` again on the completed `/skill` to
use Navi. Empty input, `/ `, partial names, and complete `/skill` input keep
their existing paths. Missing fzf, an empty skill list, cancellation, and an
empty selection paste nothing and show no error. The skill picker requires
fzf; the generic line picker and Navi path keep their fallbacks.

Author metadata comes only from `~/.claude/skill-knowledge.json`, a symlink
that the `me-env` skill maintains to its generated
`catalog/skill-knowledge.json`. Build it with
`python3 -I ~/.claude-share/skills/me-env/catalog/skill_knowledge.py`; the
picker never runs Python. If jq or the index is unavailable, author search is
disabled but the SKILL.md preview still works from the discovered path.

For any other non-empty Claude input, the script strips a leading `/` from a
skill invocation and uses the first word as the Navi tag. When the captured
input does not end in whitespace, Navi's output gets one leading space, so
`/skill` + `args` becomes `/skill args`; an existing trailing space is not
duplicated. On a shell pane it uses the last two words of the last non-empty
line. Other panes pick a line in `fzf` (newest first); if fzf or navi is
unavailable it falls back to the last non-empty line or prints the text.

Custom scripts also get `HERDR_NVIM_PANE_ID`, `HERDR_NVIM_PANE_CWD`,
`HERDR_NVIM_PANE_TITLE`, `HERDR_NVIM_PANE_AGENT`, `HERDR_NVIM_PANE_PROCESS`,
and `HERDR_NVIM_SKILLS` in their environment. `HERDR_NVIM_SKILLS` is the
newline-separated `name<TAB>source` skill list described above, sorted by
name; `source` is `user`, `project`, or `plugin`. The bundled script also
receives `HERDR_NVIM_SKILL_RECORDS`, whose `name<TAB>source<TAB>skill_md`
records supply the preview path without changing the custom-script contract.

Set `HERDR_NVIM_SHELL_SCRIPT` to any executable to decide what runs instead:

```sh
#!/bin/sh
# ~/.local/bin/my-popup-picker
exec fzf --tac
```

`HERDR_NVIM_SHELL` overrides the shell (default: the focused pane's shell),
and `HERDR_NVIM_SHELL_CAPTURE_LINES` controls how many visible lines the
script receives (default 20). The popup runs the shell with `-c`, so startup
files are skipped for a fast popup. Set `HERDR_NVIM_SHELL=zsh -i` when the
script needs aliases or functions from `.zshrc`. If a full `.zshrc` makes the
popup slow, point `ZDOTDIR` at a directory whose `.zshrc` is a minimal one
(for example oh-my-zsh with only your essential plugins):
`HERDR_NVIM_SHELL=env ZDOTDIR=/home/you/.config/zsh-mini zsh -i`. Use an
absolute path; `~` is only expanded at the start of a word. `examples/zsh-mini/`
has a template for both files: copy `zshrc.mini` to `~/.zshrc.mini` and `zshrc`
to `~/.config/zsh-mini/.zshrc`. The latter falls back to `~/.zshrc` when the
mini file is absent. The script must be executable; a non-zero exit or empty
stdout pastes nothing.

`prefix+shift+f` (the `pick-path` action) collects path-shaped tokens from the
visible text of every pane in the current tab — URLs, files or directories
(existing or not), bare filenames, and `:line[:col]` suffixes — and opens them
in fzf. Prose, version numbers, and word pairs are filtered out. Tab marks
multiple selections; the selected paths are inserted space-separated at the
invoking pane's cursor. It reuses the shell-popup popup and requires fzf.
Bind it manually if you do not use `setup-keys`:

```toml
[[keys.command]]
key = "prefix+shift+f"
type = "plugin_action"
command = "herdr-nvim.pick-path"
description = "insert path from tab panes"
```

Actions are also available from the CLI and the pane menu:

```sh
herdr plugin action invoke toggle --plugin herdr-nvim   # show / hide
herdr plugin action invoke open   --plugin herdr-nvim   # open or focus
herdr plugin action invoke close  --plugin herdr-nvim   # hide, keep daemon
herdr plugin action invoke edit   --plugin herdr-nvim   # open the selected file:line
herdr plugin action invoke pick-file --plugin herdr-nvim # file picker
herdr plugin action invoke pick-file-popup --plugin herdr-nvim # file picker in a popup
herdr plugin action invoke shell-popup --plugin herdr-nvim # script in a popup shell
herdr plugin action invoke pick-path --plugin herdr-nvim # insert path from tab panes
herdr plugin action invoke popup --plugin herdr-nvim    # modal Neovim popup
herdr plugin action invoke capture --plugin herdr-nvim  # capture pane to temp Markdown
herdr plugin action invoke gc     --plugin herdr-nvim   # stop orphaned daemons
```

### 2. The Neovim plugin (optional)

**You can stop after step 1.** The same repository is the Neovim plugin, and
the sidebar daemon loads the copy that came with the Herdr plugin when your
Neovim config does not already provide one — so `herdr plugin install` alone
gives you the sidebar, `:HerdrAsk`, annotations, the file picker and the
reload watcher.

Install it in your own config when you want the commands in a Neovim you
start yourself (outside a sidebar), or when you want to pin a different
version. Your install always wins: the daemon only falls back to the bundled
copy when `require("herdr-nvim")` fails after your config has loaded, so the
two can never both end up on the runtimepath.

With lazy.nvim:

```lua
{
  "jtnovellis/herdr-nvim",
  build = "sh scripts/build.sh",
  opts = {},
}
```

Or point at the checkout that Herdr links, so both halves run the same binary:

```lua
{ dir = "~/developer/herdr-nvim", build = "sh scripts/build.sh", opts = {} }
```

Loading it eagerly is fine — it costs about a millisecond — but it does
register three global autocommands. To keep a plain Neovim untouched until you
use it, lazy-load on the commands and keys:

```lua
{
  "jtnovellis/herdr-nvim",
  build = "sh scripts/build.sh",
  -- The sidebar daemon needs it at startup for the reload watcher and the
  -- quit guard; everywhere else it can wait.
  lazy = vim.env.HERDR_NVIM_DAEMON ~= "1",
  cmd = { "HerdrAsk", "HerdrReply", "HerdrAskTarget", "HerdrAnnotate",
          "HerdrAnnotations", "HerdrSend", "HerdrPaste", "HerdrPreview",
          "HerdrPickFile", "HerdrAgents" },
  keys = { "<leader>ac", "<leader>ar", "<leader>aa", "<leader>al",
           "<leader>as", "<leader>aS", "<leader>af" },
  opts = {},
}
```

Inside the sidebar the UI is a remote client, so every animation frame is a
full grid redraw over the socket. Cursor and scroll animations are noticeably
smoother when disabled there — gate them on `vim.env.HERDR_NVIM_DAEMON == "1"`.

Inside a sidebar the daemon exports `HERDR_NVIM_BIN`, so the Lua plugin finds
the binary Herdr built. Elsewhere it looks for `target/release/herdr-nvim`
next to the plugin, then `herdr-nvim` on `$PATH`, or the `binary` option.
`:checkhealth herdr-nvim` shows what was found.

### Updating

```sh
herdr plugin install jtnovellis/herdr-nvim   # re-installs at the latest commit
```

Re-installing rebuilds the binary, so the Lua and the binary move together. If
you also installed the Neovim plugin yourself, update it the same way you
update your other plugins (`:Lazy update herdr-nvim`) — **yours wins over the
bundled copy**, so a stale one leaves you on the old Lua with a new binary.
`:checkhealth herdr-nvim` names that mismatch when it sees it.

A running sidebar keeps the Lua it loaded when its daemon started. Close the
tab (or toggle the sidebar off and quit the daemon with `:qa`) to pick up an
update; unsaved buffers are written first either way.

### Uninstalling

```sh
herdr plugin uninstall herdr-nvim
```

That removes the checkout Herdr manages and unregisters the plugin, including
its actions, events and the sidebar pane. Three things it deliberately leaves
behind, because they are yours:

- `~/.config/herdr/plugins/config/herdr-nvim/` — your `config.env`.
- `~/.local/state/herdr/plugins/herdr-nvim/` — daemon records and logs.
- The `[[keys.command]]` blocks in `~/.config/herdr/config.toml` that
  `setup-keys` added, and any Neovim-side install of your own.

Stop any daemons still running first, or they outlive the plugin that knows
how to reach them:

```sh
herdr plugin action invoke gc --plugin herdr-nvim   # before uninstalling
rm -rf ~/.local/state/herdr/plugins/herdr-nvim      # after, if you want it gone
```

## The sidebar

Press your toggle key in any tab:

- The first time, herdr-nvim starts `nvim --headless --listen <socket>` for
  that tab (cwd = the focused pane's directory). It then parks the tab's
  other panes in a temporary tab, splits the remaining pane so nvim gets the
  full-height right half (`HERDR_NVIM_SIDE=left` for the left), and rebuilds
  your original arrangement — same splits, same ratios — inside the other
  half. A layout that cannot be rebuilt (rare, non-rectangular nesting)
  falls back to a split beside the focused pane, with a toast.
- Toggling again closes the pane only; Herdr gives your panes the full
  width back with their ratios intact. The daemon, its buffers, jumplist,
  undo history, and LSP clients keep running. If a toggle is interrupted
  half-way (crash, kill), the next herdr-nvim command finishes moving the
  panes back before doing anything else.
- Hiding or closing the sidebar returns focus to the pane it was opened
  from, as long as that pane is still in the tab.
- Toggling once more attaches a fresh UI to the same daemon. Everything is
  where you left it.
- Every tab has its own daemon, so sidebars in different tabs are independent.
- Closing a tab or workspace stops its daemon (`tab.closed` /
  `workspace.closed` hooks). Modified buffers are written first (`:wall`);
  set `HERDR_NVIM_SAVE_ON_CLOSE=0` to discard them instead — either way a
  Herdr toast tells you what happened. `startup` reconciles after Herdr
  restarts, and `gc` does the same on demand.

Inside the sidebar, `:q` on the last window detaches the client instead of
quitting the daemon (`:detach` and `:HerdrDetach` do the same — `:HerdrDetach`
is only defined inside a sidebar daemon). To abandon the current Neovim
instance, use `:qa` (save or discard unsaved buffers first): it quits the
daemon, so the next toggle starts fresh and captures the focused pane's
output.

Daemons run in their own session (`setsid`), so they survive Herdr restarts.
Herdr restores the sidebar's slot as a plain shell after a restart; press the
toggle key to attach a sidebar to the still-running daemon again. The
plugin verifies a pane is really its own sidebar (by terminal identity and
the process running in it) before ever closing one.

### The file picker

`prefix+f` (or `:HerdrPickFile` / `<leader>af` inside the sidebar) pops a
fuzzy picker in the sidebar. The `pick-file-popup` action (`prefix+alt+f` in
the binding above) opens the same picker in a modal popup; the selection opens
there and the sidebar's buffer and window are left alone. When the sidebar is
open, the popup is a short-lived Nvim of its own, since two `--remote-ui`
clients of one daemon would share the same window layout:

- **No query:** files touched by the current tab's agent plus files mentioned
  in the agent pane and the focused pane's recent output, newest session
  touches first. It mines the agent's session log (Claude Code and pi are
  understood, including Claude subagent logs), adds uncommitted git changes,
  and merges path-shaped tokens from both panes (deduped). The cursor starts
  on the newest file, so `⏎` opens it with no typing.
- **Typing:** fuzzy matches across the whole repo (`git ls-files`, honouring
  `.gitignore`), ranked best first.

Rows show the path relative to the agent's directory, a `new` badge for files
created this session, `+N -M` diff stats for uncommitted edits, and how long
ago the file was touched. Files outside the repo (a plan file, say) are
listed after the in-repo ones. The agent is the focused pane if it is one,
else the single agent in this tab; agents in other tabs are not used unless
passed explicitly with `--target`. With no agent in the tab, the picker still
works from the focused pane's content; with several candidates
`:HerdrPickFile` asks which.

### Capture pane to Markdown

`herdr-nvim capture [--target <pane_id>] [--lines <N>] [--app-history|--no-app-history]`,
or the `capture` Herdr action, writes the target pane's recent output to a
unique `0600` temporary `.md` file, prints its path, and opens it in the tab's
Neovim sidebar with the cursor on the last line. The file is never executed and
remains after Neovim closes.

By default capture reads only Herdr's host scrollback, so it does not drive the
agent TUI to reveal older rows. `HERDR_NVIM_CAPTURE_LINES` is a maximum; the
actual capture can be shorter. Set `HERDR_NVIM_CAPTURE_APP_HISTORY=1`, or pass
`--app-history`, to let Herdr collect application-owned history. That can
scroll the agent pane while Herdr reads it, then restores the viewport.
`--no-app-history` overrides the config for one invocation.

`prefix+e` uses the same capture when the tab has no file-backed Neovim
instance: the focused pane's recent output opens in the new/empty Neovim. When
the sidebar itself is focused, it captures the tab's agent instead, if one
exists, so the sidebar never captures its own UI. Any normal file buffer,
listed or unlisted, counts as an existing instance and keeps the normal
toggle/focus/hide behavior. herdr-nvim's own capture files do not: they are
scratch output, so the next `prefix+e` captures again. The previous capture
buffer stays in the buffer list, saved or not.

### Ctrl-click a file link

`file://` links agents print (Claude Code does) open in the sidebar on
Ctrl-click instead of the browser. Plain `src/main.rs:42` text is handled by
the same action where Herdr linkifies it; the picker covers the rest.

### Open a file in the sidebar from anywhere

From a shell in any pane of the tab:

```sh
herdr-nvim edit src/main.rs:42        # opens/focuses the sidebar at line 42
herdr-nvim edit src/main.rs:42:7 --no-focus
```

(`herdr-nvim` is `target/release/herdr-nvim` in the plugin directory. To get it
on `$PATH`: `cargo install --path .`, or symlink it with
`ln -s "$PWD/target/release/herdr-nvim" ~/.local/bin/herdr-nvim`.) The `edit` action does the same for the text
selected in a pane, or for a Ctrl-clicked `file://` link.

### Configuration

Copy `config.env.example` to the plugin config directory and edit it:

```sh
cp config.env.example "$(herdr plugin config-dir herdr-nvim)/config.env"
```

| Key | Default | Meaning |
| --- | --- | --- |
| `HERDR_NVIM_NVIM` | `nvim` | Neovim executable |
| `HERDR_NVIM_SIDE` | `right` | `right` or `left` (which half the full-height sidebar takes) |
| `HERDR_NVIM_WIDTH` | `0.45` | Sidebar width as a fraction of the tab |
| `HERDR_NVIM_ARGS` | | Extra daemon arguments (e.g. `-u ~/.config/nvim-herdr/init.lua`) |
| `HERDR_NVIM_SAVE_ON_CLOSE` | `1` | Write modified buffers before a closed tab's daemon stops |
| `HERDR_NVIM_GRACE_MS` | `1500` | Wait between `:qall` → `:qall!` → SIGTERM → SIGKILL |
| `HERDR_NVIM_MAX_SNIPPET_LINES` | `80` | Code lines included per annotation |
| `HERDR_NVIM_LOCK_TIMEOUT_MS` | `3000` | How long commands wait for the state lock |
| `HERDR_NVIM_PICKER_SCAN_LINES` | `300` | Pane lines scanned for mentioned paths |
| `HERDR_NVIM_PICKER_MAX_FILES` | `20` | Session/pane-mentioned files shown before you type |
| `HERDR_NVIM_CAPTURE_LINES` | `1000` | Maximum recent pane lines requested for capture |
| `HERDR_NVIM_CAPTURE_APP_HISTORY` | `0` | Allow Herdr to scroll the agent TUI to collect application-owned history |

Environment variables with the same names override the file **when you run the
binary yourself**. They do not reach a Herdr keybinding: `plugin action invoke`
does not forward your shell environment, so `export HERDR_NVIM_SIDE=left` in
`.zshrc` has no effect on the sidebar. Put it in `config.env`.

## Ask

Select the lines you want to talk about (or just sit on one), press
`<leader>ac`, type your message, `⌃s`. That is the whole loop.

| Mapping | Action |
| --- | --- |
| `<leader>ac` | ask about the current line / visual selection |
| `<leader>ar` | follow up, with no code attached |
| `<leader>at` | choose which agent to ask |
| `<leader>ag` | list the agents visible from here |

Inside the composer:

| Key | |
| --- | --- |
| `⌃s` | send |
| `⏎` (normal mode) | send |
| `@` (insert mode) | attach another file, through the file picker |
| `⌃c`, or `⎋` from normal mode | cancel |

`⌃s` is XON/XOFF flow control on a terminal that has not run `stty -ixon`, so
it can be swallowed before Neovim sees it. `⏎` in normal mode always works,
and `ask_send_key` rebinds it.

The lines you are asking about stay highlighted while you type, and the box
keeps your text if it loses focus — it is only discarded when you cancel or
the message is sent.

This is what the agent receives:

````
From Neovim — src/send.rs:470-473 (herdr-nvim, main @ 917cd5b)

```rust
match herdr.agent_prompt(pane, prompt) {
    Ok(_) => Ok("agent.prompt"),
    Err(err) => match herdr::error_code(&err) {
        Some(
```

why does this fall back to raw input?
````

A follow-up (`<leader>ar`) sends your message on its own — the agent already
has the code from the turn before, and repeating the header only muddies it.

### Where the answer goes

To the agent's own pane: sending moves your focus there, which is where you were
going to read it anyway. `prefix+e` brings you back to the sidebar, cursor where
you left it. That is `after_ask = "focus"`, the default, and `after_send` does
the same for the annotation queue.

Two other modes:

| `after_ask` / `after_send` | what happens |
|---|---|
| `"focus"` | move to the agent's Herdr pane (default) |
| `"reply"` | stay here; the answer arrives in a float that does not take focus, `q` or `⎋` closes it, `:HerdrReplyView` moves into it to scroll or copy |
| `"stay"` | neither; just the confirmation |

`agent.focus` follows the agent wherever it lives, so if the remembered target
is in another tab or workspace, `"focus"` takes you there.

Reading the answer at all is roundabout, because `agent.prompt` types a string
into the agent's PTY and answers with lifecycle state, never text — the call
that sends cannot also return the answer. The answer is still readable: Herdr
reports the transcript file behind every agent pane, and that file is
append-only, so `ask` records its length at the moment it sends and everything
past that offset is the reply to that message. Herdr also pushes
`pane.agent_status_changed` as the agent picks the work up and puts it down,
which is what the status in the float and the statusline is.

Two caveats worth knowing. The transcript is written a message at a time, so a
`"reply"` float fills in one piece rather than streaming word by word. And it
only works for agents whose transcript format herdr-nvim can read — Claude Code
and pi today; for anything else `session` comes back null, no float opens, and
the agent's own pane is the place to read, exactly as before.

That same transcript is where the agent's *edits* come from, so herdr-nvim reads
it whenever `review` is on — including under `"focus"` and `"stay"`, where
nothing is displayed here. Reading the answer in the agent's pane does not cost
you the marks in your buffers.

### Reviewing what the agent changed

The same transcript records every edit, with the text before and after. Those
land as marks in the buffer where the change is:

| Mapping | Action |
| --- | --- |
| `]r` / `[r` | next / previous edit the agent made |
| `<leader>au` | undo the edit under the cursor |
| `<leader>ak` | keep it — clear the mark |

By the time a mark appears the edit is already on disk, so `<leader>au`
*reverts* rather than declines it. It refuses when the text under the mark is
no longer what the agent wrote, so it can never clobber an edit of your own.
A file the agent created has nothing to revert to and says so.

Set `review = { enabled = false }` to turn the marks off.

### Which agent

The first ask resolves a target the same way sending annotations does: the
lone agent in the workspace, or the single agent sharing this tab, otherwise a
`vim.ui.select` picker. That pane is then remembered, so follow-ups go to the
same agent without asking again.

If it disappears, the next ask notices, forgets it and resolves once more
rather than making you rediscover an agent you never chose. `:HerdrAskTarget`
picks a different one; `:HerdrAskTarget!` forgets the current one.

An agent sitting at an approval prompt is refused — Herdr will not send it any
bytes at all — with `agent_blocked`. Answer the prompt, or force it with
`:HerdrAsk!`.

Commands: `:HerdrAsk[!] [message]` (accepts a range; a message on the command
line skips the composer), `:HerdrReply[!] [message]`, `:HerdrAskTarget[!]`.

## Annotations (queued review)

The queue is the other half: mark up several places first, then send them as
one review request. For a single question about one spot, use `<leader>ac`
above.

| Mapping | Action |
| --- | --- |
| `<leader>aa` | comment the current line / visual selection (on an existing one: edit it) |
| `<leader>al` | list comments (float): hover to preview, `⏎` edit, `d` delete, `o` go there, `s` paste, `S` send, `q` back to where you were |
| `<leader>as` | paste all comments into the agent's input |
| `<leader>aS` | send all comments to the agent (auto-submits) |
| `]n` / `[n` | jump to the next / previous comment |
| `<leader>af` | file picker (session touches + pane-mentioned files, then the whole repo) |

Commands: `:HerdrAnnotate` (accepts a range), `:HerdrAnnotations`,
`:HerdrPaste[!]`, `:HerdrSend[!]`, `:HerdrPreview`, `:HerdrNext`, `:HerdrPrev`,
`:HerdrClear`, `:HerdrAgents`, `:HerdrPickFile`. The `!` forms send even to an agent that is
waiting at an approval prompt.

Asking and sending share one target resolution, one in-flight lock and one
delivery path, so an ask and a queue flush can never race into the same pane.

Sending skips the picker when the target is obvious: the lone agent in the
workspace, or the single agent sharing this tab (the sibling pane). The
picker (`vim.ui.select`) only appears when two or more agents could plausibly
be meant — or when the workspace has no agent at all, in which case agents
from other workspaces are offered.

Comments are ephemeral by design: in-memory only, extmark-tracked (they follow
your edits, survive reloads, and come back with undo), cleared after a
successful send. A comment whose lines were deleted or rewritten shows up
dimmed (`~`) in the list and is not sent; a pasted comment is kept and marked
`✓` until the next send or `:HerdrClear`.

`:HerdrPreview` shows exactly what the agent will receive:

````
Code annotations from Neovim (2 comments) — repo herdr-nvim, branch main @ 3f2a9c1
Root: /Users/me/developer/herdr-nvim

## 1. src/git.rs:12-14
Comment: should this also capture the upstream?
```rust
fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
```

## 2. lua/herdr-nvim/init.lua:3 (buffer has unsaved changes)
Comment: rename module
```lua
local M = {}
```

Please address each annotation above; refer to them by number.
````

Paths are relative to the repo root; when the chosen agent works outside that
repo (another worktree, say) they are sent absolute, with a note.

`<leader>aS` uses `herdr agent prompt`; `<leader>as` inserts the text as one
bracketed-paste block without submitting. Both refuse to type into an agent
that is blocked at an approval prompt (use `!` to force). When Herdr does not
consider the pane a promptable agent, sending falls back to raw input plus
Enter.

### Statusline

```lua
require("herdr-nvim").statusline()  -- "◑ claude ~2 ● 3", or "" when nothing is happening
```

Three parts, each shown only when it has something to say: what the agent is
doing (`◑` working, `⏸` blocked, `✓` done — an idle agent shows nothing), how
many of its edits you have not reviewed, and how many comments are queued.

Four `User` autocommands drive it. `HerdrNvimAnnotationsChanged` carries no
payload; the other three do, so a listener needs no follow-up call:

| Event | `ev.data` |
| --- | --- |
| `HerdrNvimAnnotationsChanged` | — |
| `HerdrNvimAgentStatus` | `{ pane_id, agent, status, at }` |
| `HerdrNvimAgentReply` | `{ pane_id, reply, edits }` |
| `HerdrNvimReviewChanged` | `{ count }` |

```lua
local events = {
  "User HerdrNvimAnnotationsChanged",
  "User HerdrNvimAgentStatus",
  "User HerdrNvimReviewChanged",
}
-- lualine
sections = { lualine_x = { require("herdr-nvim").statusline } },
options = { refresh = { events = events } },
-- heirline
{ provider = function() return require("herdr-nvim").statusline() end,
  update = { "User", pattern = { "HerdrNvimAnnotationsChanged",
                                "HerdrNvimAgentStatus", "HerdrNvimReviewChanged" } } },
```

### Setup options

```lua
require("herdr-nvim").setup({
  keymaps = true,            -- true | false | "force" (override existing mappings)
  binary = nil,              -- explicit path to the herdr-nvim binary
  prompt = "Comment: ",
  ask_height = 5,            -- initial composer height; it grows as you type
  ask_send_key = "<C-s>",    -- <CR> in normal mode always sends too
  after_ask = "focus",       -- where <leader>ac leaves you: "focus" | "reply" | "stay"
  after_send = "focus",      -- same, for <leader>aS / <leader>as
  review = { enabled = true },  -- mark the agent's edits; ]r / [r to step
  clear_on_send = true,      -- forget comments after <leader>aS
  clear_on_paste = false,    -- after <leader>as: keep them, marked delivered
  notify = true,
  signs = false,             -- use the sign column instead of the line number
  statusline_icon = "●",
  -- sidebar daemon only:
  quit_guard = true,         -- :q on the last window detaches instead of quitting
  reload = { enabled = true, debounce_ms = 200 },  -- reload files agents edit
  pane_title = true,         -- show the current file as the Herdr pane title
})
```

Default mappings never override an existing mapping on the same keys (use
`keymaps = "force"`), and `:checkhealth herdr-nvim` names every default that
lost its key and what holds it — a mapping that silently goes missing is worse
than one that is plainly absent.

That is also why the bracket pairs are `]n`/`[n` and `]r`/`[r` rather than the
obvious `]a`/`[a` and `]h`/`[h`: Neovim itself maps `]a`/`[a` to the argument
list, nvim-treesitter-textobjects rebinds them to parameter motions, and
gitsigns takes `]h`/`[h` buffer-locally. `:HerdrNext`, `:HerdrPrev`,
`:HerdrNextEdit` and `:HerdrPrevEdit` work whatever holds the brackets.

Set `vim.g.herdr_nvim_no_defaults = true` before the plugin loads to skip the
automatic `setup()`. Highlights: `HerdrNvimAskRange`,
`HerdrNvimAnnotation`, `HerdrNvimSign`, `HerdrNvimVirt`, `HerdrNvimListLoc`,
`HerdrNvimStale`, `HerdrNvimDelivered`, `HerdrNvimReview`,
`HerdrNvimReviewVirt`.

### Reloading agent edits

In the sidebar daemon the plugin watches the directories of your open files
(libuv `fs_event`) and runs `:checktime` shortly after anything changes, so a
file an agent edited reloads within a fraction of a second. Buffers you have
modified are never clobbered: they are flagged once with a message, and
`:e!` reloads them when you are ready. Reopening the sidebar also reloads.

## How it works

```
herdr action "toggle"                  herdr pane (split)
  herdr-nvim toggle ───spawns──▶ nvim --headless --listen <sock>   (per tab, setsid)
        │                              ▲
        └── plugin pane open ──▶ herdr-nvim sidebar ──▶ nvim --server <sock> --remote-ui
                                       │
                          <leader>ac ──┼──▶ herdr-nvim ask  ──▶ agent.prompt <pane>
                          <leader>aS ──┴──▶ herdr-nvim send ──▶ agent.prompt <pane>
```

- State lives in `~/.local/state/herdr/plugins/herdr-nvim/daemons.json` (pid,
  socket, cwd, sidebar pane + terminal id, per tab, scoped by Herdr session),
  guarded by `flock`. `herdr-nvim status` prints it with liveness from any
  Herdr pane.
- Sockets live in `$XDG_RUNTIME_DIR/herdr-nvim` or the system temp directory;
  daemon output goes to `…/herdr-nvim/logs/<session>-<tab>.log`.
- Before signalling a pid the plugin checks with `ps` that it still runs our
  daemon (socket path and start time), so a reused pid is never killed.
- The sidebar is placed with `plugin pane open --placement split` next to
  the lone anchor pane, swapped to the left when configured, and sized
  through `layout.set_split_ratio`; the other panes travel through a parking
  tab (`pane move`) and come back along a guillotine plan computed from
  their rectangles. The plan, the parked panes and the parking tab are
  recorded in `daemons.json` so an interrupted toggle is finished by the
  next command or by `gc`.
- The layout planner, session-log mining, git scanning and path extraction
  are adapted from [ChmaraX/herdr-nvim](https://github.com/ChmaraX/herdr-nvim)
  (MIT) — see `THIRD_PARTY.md`.
- The binary talks to Herdr through `HERDR_BIN_PATH` and, for the few methods
  the CLI does not expose, the session socket. Failures of actions and hooks
  are shown as Herdr toasts.

## Troubleshooting

- `:checkhealth herdr-nvim` — binary, Herdr connection, context, daemon,
  agents, annotations.
- `herdr plugin log list --plugin herdr-nvim` shows every action, hook, and
  their stdout/stderr.
- `herdr-nvim status` shows daemons and whether they are alive.
- "no agent is running in Herdr": `herdr agent list` must show a detected agent.
- The sidebar opens but is blank: check `~/.local/state/herdr/plugins/herdr-nvim/logs/`.

## Development

```sh
make test           # fmt, clippy, cargo test, headless Neovim checks — what CI runs
make lua T=picker   # a single Neovim check
make e2e            # full run against a throwaway headless Herdr session
herdr plugin link . # register this checkout with Herdr (build first)
```

`make e2e` writes to your real plugin state directory and briefly replaces your
plugin `config.env`; it is not run in CI. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT
