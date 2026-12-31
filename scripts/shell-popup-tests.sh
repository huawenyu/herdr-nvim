#!/usr/bin/env bash
# Behavioural tests for scripts/herdr-nvim-shell-popup-default.sh.
#
# The Claude Code case is the reason this exists: Claude pads the prompt arrow
# with U+00A0, which POSIX [[:space:]] does not match, so a skill invocation
# used to reach navi with the padding and the leading `/` still attached.
#
# Run by `make scripts`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="$ROOT/scripts/herdr-nvim-shell-popup-default.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir -p "$WORK/bin"
cat > "$WORK/bin/navi" <<'SH'
#!/bin/sh
printf '%s\n' "$*" > "$NAVI_LOG"
SH
chmod +x "$WORK/bin/navi"
export NAVI_LOG="$WORK/navi.args"
export PATH="$WORK/bin:/usr/bin:/bin"

RULE='──────────────────────────────────────────────────────────────────────────────────────────────────────────────'
NBSP=$(printf '\302\240')

run() { # agent process input
  : > "$NAVI_LOG"
  printf '%s' "$3" | HERDR_NVIM_PANE_AGENT="$1" HERDR_NVIM_PANE_PROCESS="$2" \
    sh "$SCRIPT" >/dev/null
  cat "$NAVI_LOG"
}

fail() { echo "FAIL: $*" >&2; exit 1; }

args=$(run claude claude "out
$RULE
❯$NBSP/me-cmd-navi --history tmux
$RULE
")
[ "$args" = "--print --tag-rules=me-cmd-navi" ] \
  || fail "Claude skill with args: $args"

args=$(run claude claude "out
$RULE
❯$NBSP/me-cmd-navi
$RULE
")
[ "$args" = "--print --tag-rules=me-cmd-navi" ] \
  || fail "Claude skill without args: $args"

args=$(run claude claude "out
$RULE
❯$NBSP/me-doc --option
$RULE
")
[ "$args" = "--print --tag-rules=me-doc" ] \
  || fail "Claude skill with option-like arg: $args"

args=$(run claude claude "out
$RULE
❯$NBSP/me-doc
$RULE
")
[ "$args" = "--print --tag-rules=me-doc" ] \
  || fail "Claude skill with empty query: $args"

args=$(run claude claude "out
$RULE
❯$NBSP/me-env [list|check|add|remove|install|update|uninstall|help] [group|item] [--all] [area-or-path]
$RULE
")
[ "$args" = "--print --tag-rules=me-env" ] \
  || fail "Claude skill with argument-hint: $args"

args=$(run claude claude "out
$RULE
❯$NBSP/me-env [list|check|add|remove|install|update|uninstall|help] [group|item] [--all] [area-or-path] check herdr
$RULE
")
[ "$args" = "--print --tag-rules=me-env" ] \
  || fail "Claude skill with argument-hint and typed args: $args"

args=$(run "" zsh "out
git commit -m msg
")
[ "$args" = "--print --tag-rules=-m --query msg" ] \
  || fail "shell last two words: $args"

echo "shell-popup heuristic checks passed"