#!/bin/sh
# Herdr shell-popup: recent pane text -> fzf -> navi
# stdin: captured pane text
# stdout: selected Navi command

# Select a useful line, newest first.
if command -v fzf >/dev/null 2>&1; then
    query=$(
        awk 'NF' | fzf --tac \
            --prompt='Recent > ' \
            --header='Select a line to search Navi' \
            --no-multi
    ) || exit 0
else
    # Fallback: last non-empty line.
    query=$(awk 'NF { line = $0 } END { print line }') || exit 0
fi

# Nothing selected.
[ -n "$query" ] || exit 0

# Launch Navi with the selected line as its initial query.
if command -v navi >/dev/null 2>&1; then
    exec navi --print --query "$query"
fi

# Fallback if Navi is unavailable.
printf '%s\n' "$query"

