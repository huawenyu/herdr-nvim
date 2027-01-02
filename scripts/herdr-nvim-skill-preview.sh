#!/bin/sh
# fzf preview for the Claude skill picker.
# usage: herdr-nvim-skill-preview.sh AUTHOR SKILL_MD

author=${1:-}
file=${2:-}

printf 'Author: %s\n\n' "${author:-unknown}"
if [ -z "$file" ] || [ ! -r "$file" ]; then
  printf '%s\n' 'SKILL.md is not readable.'
  exit 0
fi

awk '
  NR == 1 { sub(/^\357\273\277/, "", $0) }
  NR == 1 && $0 ~ /^---[ \t]*\r?$/ { in_frontmatter = 1; next }
  in_frontmatter {
    if ($0 ~ /^(---|\.\.\.)[ \t]*\r?$/) in_frontmatter = 0
    next
  }
  { print }
' "$file"