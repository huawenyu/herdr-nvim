#!/usr/bin/env bash
# Behavioural tests for scripts/herdr-nvim-path-popup.sh.
#
# Run by `make scripts`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="$ROOT/scripts/herdr-nvim-path-popup.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir -p "$WORK/bin"
cat > "$WORK/bin/fzf" <<'SH'
#!/bin/sh
# Fake fzf: record args, emit the 1-based lines named by FAKE_FZF_SELECT.
printf '%s\n' "$@" > "$FZF_ARGS"
if [ -n "${FAKE_FZF_SELECT:-}" ]; then
  i=0
  while IFS= read -r line; do
    i=$((i + 1))
    case " $FAKE_FZF_SELECT " in
      *" $i "*) printf '%s\n' "$line" ;;
    esac
  done
fi
SH
chmod +x "$WORK/bin/fzf"
export FZF_ARGS="$WORK/fzf.args"
export PATH="$WORK/bin:/usr/bin:/bin"

fail() { echo "FAIL: $*" >&2; exit 1; }

out=$(printf '/tmp/a.rs\n/tmp/b.rs\n' | FAKE_FZF_SELECT="1 2" sh "$SCRIPT")
[ "$out" = "/tmp/a.rs
/tmp/b.rs" ] || fail "multi-select passthrough: $out"
grep -q -- '--multi' "$FZF_ARGS" || fail "fzf not called with --multi"

# Missing fzf fails with stderr.
mkdir -p "$WORK/empty"
err=$(printf '/tmp/a.rs\n' | PATH="$WORK/empty" /bin/sh "$SCRIPT" 2>&1 >/dev/null) && status=0 || status=$?
[ "$status" -ne 0 ] || fail "missing fzf should fail"
printf '%s' "$err" | grep -q 'fzf not found' || fail "missing-fzf stderr: $err"

echo "path-popup checks passed"