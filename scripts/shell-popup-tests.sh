#!/usr/bin/env bash
# Behavioural tests for scripts/herdr-nvim-shell-popup-default.sh.
#
# The Claude Code cases are the reason this exists: Claude pads the prompt arrow
# with U+00A0, which POSIX [[:space:]] does not match, so a skill invocation
# used to reach navi with the padding and the leading `/` still attached. The
# exact `/` skill picker and the Navi separator have their own regressions.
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
printf '%s\n' "${NAVI_OUTPUT:-NAVI_RESULT}"
SH
chmod +x "$WORK/bin/navi"
cat > "$WORK/bin/fzf" <<'SH'
#!/bin/sh
printf '%s\n' "$@" > "$FZF_ARGS_LOG"
cat > "$FZF_INPUT_LOG"
[ "${FZF_FAIL:-0}" -eq 0 ] || exit "$FZF_FAIL"
[ "${FZF_EMPTY:-0}" -eq 0 ] || exit 0
if [ "${FZF_SELECT+set}" = set ]; then
  printf '%s\n' "$FZF_SELECT"
else
  sed -n '1p' "$FZF_INPUT_LOG"
fi
SH
chmod +x "$WORK/bin/fzf"
export NAVI_LOG="$WORK/navi.args"
export FZF_ARGS_LOG="$WORK/fzf.args"
export FZF_INPUT_LOG="$WORK/fzf.input"
export PATH="$WORK/bin:/usr/bin:/bin"
unset HERDR_NVIM_SKILLS NAVI_OUTPUT FZF_SELECT FZF_EMPTY FZF_FAIL

RULE='──────────────────────────────────────────────────────────────────────────────────────────────────────────────'
NBSP=$(printf '\302\240')

reset_picker() {
  : > "$NAVI_LOG"
  : > "$FZF_ARGS_LOG"
  : > "$FZF_INPUT_LOG"
}

run() { # agent process input
  reset_picker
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

# Exact `/`: fzf receives name/source rows and only the selected name is
# inserted, with one trailing space.
skills=$(printf 'alpha:one\tuser\nbeta:two\tplugin')
selected=$(printf 'beta:two\t[plugin]')
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS="$skills" FZF_SELECT="$selected" sh "$SCRIPT")
[ "$out" = "beta:two " ] || fail "exact / selection: [$out]"
[ ! -s "$NAVI_LOG" ] || fail "exact / should not invoke navi"
grep -F -- '--prompt=Skills > ' "$FZF_ARGS_LOG" >/dev/null \
  || fail "exact / did not use the skill prompt"
grep -F -- '--with-nth=1,2' "$FZF_ARGS_LOG" >/dev/null \
  || fail "skill rows do not show name and source columns"
grep -F "$(printf 'alpha:one\t[user]')" "$FZF_INPUT_LOG" >/dev/null \
  || fail "user source tag missing"
grep -F "$(printf 'beta:two\t[plugin]')" "$FZF_INPUT_LOG" >/dev/null \
  || fail "plugin source tag missing"

# Source columns are display-only; a project row inserts just its name.
skills=$(printf 'proj-skill\tproject')
selected=$(printf 'proj-skill\t[project]')
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS="$skills" FZF_SELECT="$selected" sh "$SCRIPT")
[ "$out" = "proj-skill " ] || fail "project source passthrough: [$out]"
grep -F "$(printf 'proj-skill\t[project]')" "$FZF_INPUT_LOG" >/dev/null \
  || fail "project source tag missing"

# Empty input keeps the old generic line-picker path, not the skill picker.
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS="$skills" FZF_SELECT='some line' NAVI_OUTPUT=NAVI_RESULT \
  sh "$SCRIPT")
[ "$out" = "NAVI_RESULT" ] || fail "empty input generic path/prefix: [$out]"
grep -F -- '--prompt=Recent > ' "$FZF_ARGS_LOG" >/dev/null \
  || fail "empty input did not use the generic line picker"
if grep -F -- '--prompt=Skills > ' "$FZF_ARGS_LOG" >/dev/null; then
  fail "empty input opened the skill picker"
fi

# `/ ` normalizes to `/` but had trailing whitespace, so it must not open the
# skill picker. It follows the pre-existing empty-tag generic path.
reset_picker
out=$(printf 'out\n%s\n❯%s/ \n%s\n' "$RULE" "$NBSP" "$RULE" \
  | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
    HERDR_NVIM_SKILLS="$skills" FZF_SELECT='some line' NAVI_OUTPUT=NAVI_RESULT \
    sh "$SCRIPT")
[ "$out" = "NAVI_RESULT" ] || fail "/ trailing-space generic path: [$out]"
grep -F -- '--prompt=Recent > ' "$FZF_ARGS_LOG" >/dev/null \
  || fail "/ with trailing space did not use the generic line picker"
if grep -F -- '--prompt=Skills > ' "$FZF_ARGS_LOG" >/dev/null; then
  fail "/ with trailing space opened the skill picker"
fi

# Cancellation and empty selection are silent, successful no-ops.
status=0
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS="$skills" FZF_FAIL=130 sh "$SCRIPT") || status=$?
[ "$status" -eq 0 ] || fail "fzf cancellation status: $status"
[ -z "$out" ] || fail "fzf cancellation output: [$out]"

status=0
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS="$skills" FZF_EMPTY=1 sh "$SCRIPT") || status=$?
[ "$status" -eq 0 ] || fail "empty fzf selection status: $status"
[ -z "$out" ] || fail "empty fzf selection output: [$out]"

# Empty skill list and missing fzf are also silent no-ops.
status=0
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  HERDR_NVIM_SKILLS= sh "$SCRIPT") || status=$?
[ "$status" -eq 0 ] || fail "empty skill list status: $status"
[ -z "$out" ] || fail "empty skill list output: [$out]"
[ ! -s "$FZF_ARGS_LOG" ] || fail "empty skill list invoked fzf"

mkdir -p "$WORK/no-fzf"
ln -sf "$(command -v awk)" "$WORK/no-fzf/awk"
ln -sf "$(command -v cat)" "$WORK/no-fzf/cat"
status=0
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/
$RULE
" | PATH="$WORK/no-fzf" HERDR_NVIM_PANE_AGENT=claude \
  HERDR_NVIM_PANE_PROCESS=claude HERDR_NVIM_SKILLS="$skills" \
  /bin/sh "$SCRIPT") || status=$?
[ "$status" -eq 0 ] || fail "missing fzf status: $status"
[ -z "$out" ] || fail "missing fzf output: [$out]"

# Navi output gets one separator only when the captured Claude input did not
# already end in whitespace.
reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/me-cmd-navi
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  NAVI_OUTPUT=NAVI_RESULT sh "$SCRIPT")
[ "$out" = " NAVI_RESULT" ] || fail "/skill Navi separator: [$out]"

reset_picker
out=$(printf 'out\n%s\n❯%s/me-cmd-navi \n%s\n' "$RULE" "$NBSP" "$RULE" \
  | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
    NAVI_OUTPUT=NAVI_RESULT sh "$SCRIPT")
[ "$out" = "NAVI_RESULT" ] || fail "/skill trailing space duplicated: [$out]"

reset_picker
out=$(printf '%s' "out
$RULE
❯$NBSP/me-cmd-navi arg
$RULE
" | HERDR_NVIM_PANE_AGENT=claude HERDR_NVIM_PANE_PROCESS=claude \
  NAVI_OUTPUT=NAVI_RESULT sh "$SCRIPT")
[ "$out" = " NAVI_RESULT" ] || fail "/skill arg Navi separator: [$out]"

echo "shell-popup heuristic checks passed"
