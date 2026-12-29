#!/bin/sh
# Herdr shell-popup: recent pane text -> fzf -> navi
# stdin: captured pane text
# stdout: selected Navi command

input=$(cat)
query=

# Claude Code draws its input box between two horizontal rules. If we can find
# that box, its contents are a better query than whatever else is on screen.
case "${HERDR_NVIM_PANE_AGENT:-}" in
  claude*|Claude*)
    query=$(printf '%s\n' "$input" | awk '
      { lines[NR] = $0 }
      /^[[:space:]]*[─━—–-]+[[:space:]]*$/ { rules[++count] = NR }
      END {
        if (count < 2) exit 1
        start = rules[count - 1] + 1
        finish = rules[count] - 1
        out = ""
        for (i = start; i <= finish; i++) {
          line = lines[i]
          gsub(/^[[:space:]>❯›│|]+/, "", line)
          gsub(/[[:space:]]+$/, "", line)
          if (line != "") {
            if (out != "") out = out " "
            out = out line
          }
        }
        if (out == "") exit 1
        printf "%s", out
      }
    ')
    ;;
esac

# Otherwise let the user pick one of the captured lines.
if [ -z "$query" ]; then
  if command -v fzf >/dev/null 2>&1; then
    query=$(printf '%s\n' "$input" | awk 'NF' | fzf --tac \
      --prompt='Recent > ' \
      --header='Select a line to search Navi' \
      --no-multi) || exit 0
  else
    # Fallback: last non-empty line.
    query=$(printf '%s\n' "$input" | awk 'NF { line = $0 } END { print line }')
  fi
fi

# Nothing selected.
[ -n "$query" ] || exit 0

# Launch Navi with the selected line as its initial query. Do not `exec`:
# the wrapper's EXIT trap must run so the action sees the exit status.
if command -v navi >/dev/null 2>&1; then
  navi --print --query "$query"
else
  # Fallback if Navi is unavailable.
  printf '%s\n' "$query"
fi
