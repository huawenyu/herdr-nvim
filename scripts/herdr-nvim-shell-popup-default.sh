#!/bin/sh
# Herdr shell-popup: recent pane text -> navi tag/query
# stdin: captured pane text
# stdout: selected Navi command

input=$(cat)
tag=
query=

# Claude Code draws its input box between two horizontal rules. Use that text
# directly: a leading `/skill` becomes the tag, the rest is the query.
case "${HERDR_NVIM_PANE_AGENT:-}" in
  claude*|Claude*)
    text=$(printf '%s\n' "$input" | awk '
      { lines[NR] = $0 }
      length($0) >= 40 && $0 ~ /^[─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-]/ && $0 ~ /[─━—–-]$/ { rules[++count] = NR }
      END {
        if (count < 2) exit 1
        start = rules[count - 1] + 1
        finish = rules[count] - 1
        out = ""
        for (i = start; i <= finish; i++) {
          line = lines[i]
          # Claude Code pads the prompt arrow with U+00A0, which POSIX
          # [[:space:]] does not match. Normalize it before trimming so the
          # leading `/` of a skill invocation is actually the first byte.
          gsub(/\302\240/, " ", line)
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
    text=$(printf '%s' "$text" | awk '{$1=$1; print}')
    if [ -n "$text" ]; then
      case "$text" in
        /*)
          # A Claude Code skill invocation: the popup is an argument picker,
          # so pass only the skill name. The rest is argument-hint ghost text
          # or typed args; Navi owns the tail.
          text=${text#/}
          tag=$(printf '%s\n' "$text" | awk '{print $1; exit}')
          query=
          ;;
        *)
          tag=$(printf '%s\n' "$text" | awk '{print $1; exit}')
          query=$(printf '%s\n' "$text" | awk '{$1=""; sub(/^[[:space:]]+/, ""); print; exit}')
          ;;
      esac
    fi
    ;;
esac

# A plain shell prompt: the last two words of the last non-empty line.
if [ -z "$tag" ]; then
  case "${HERDR_NVIM_PANE_PROCESS:-}" in
    sh|bash|zsh|fish|dash|ksh|ash)
      last=$(printf '%s\n' "$input" | awk 'NF { line = $0 } END { print line }')
      if [ "$(printf '%s\n' "$last" | awk '{print NF}')" -ge 2 ]; then
        tag=$(printf '%s\n' "$last" | awk '{print $(NF-1)}')
        query=$(printf '%s\n' "$last" | awk '{print $NF}')
      fi
      ;;
  esac
fi

# Otherwise let the user pick one of the captured lines.
if [ -z "$tag" ]; then
  if command -v fzf >/dev/null 2>&1; then
    text=$(printf '%s\n' "$input" | awk 'NF' | fzf --tac \
      --prompt='Recent > ' \
      --header='Select a line to search Navi' \
      --no-multi) || exit 0
  else
    text=$(printf '%s\n' "$input" | awk 'NF { line = $0 } END { print line }')
  fi
  tag=$(printf '%s\n' "$text" | awk '{print $1; exit}')
  query=$(printf '%s\n' "$text" | awk '{$1=""; sub(/^[[:space:]]+/, ""); print; exit}')
fi

[ -n "$tag" ] || exit 0

# Launch Navi with the tag/query. Do not `exec`: the wrapper's EXIT trap must
# run so the action sees the exit status.
if command -v nk >/dev/null 2>&1; then
  if [ -n "$query" ]; then
    nk --print --tag-rules="$tag" --query "$query"
  else
    nk --print --tag-rules="$tag"
  fi
elif command -v navi >/dev/null 2>&1; then
  if [ -n "$query" ]; then
    navi --print --tag-rules="$tag" --query "$query"
  else
    navi --print --tag-rules="$tag"
  fi
else
  if [ -n "$query" ]; then
    printf '%s %s\n' "$tag" "$query"
  else
    printf '%s\n' "$tag"
  fi
fi
