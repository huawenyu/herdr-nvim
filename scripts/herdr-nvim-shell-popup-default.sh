#!/bin/sh
# Herdr shell-popup: recent pane text -> Claude skill, navi tag/query, or a line
# stdin: captured pane text
# stdout: text to paste

input=$(cat)
tag=
query=
prefix_space=0

# Claude Code draws its input box between two horizontal rules. Use that text
# directly: exact `/` opens the skill picker, a leading `/skill` becomes the
# Navi tag, and the rest is the query.
case "${HERDR_NVIM_PANE_AGENT:-}" in
  claude*|Claude*)
    text=
    ended_ws=0
    if extracted=$(printf '%s\n' "$input" | awk '
      { lines[NR] = $0 }
      length($0) >= 40 && $0 ~ /^[─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-][─━—–-]/ && $0 ~ /[─━—–-]$/ { rules[++count] = NR }
      END {
        if (count < 2) exit 1
        start = rules[count - 1] + 1
        finish = rules[count] - 1
        out = ""
        trailing = 0
        for (i = start; i <= finish; i++) {
          line = lines[i]
          # Claude Code pads the prompt arrow with U+00A0, which POSIX
          # [[:space:]] does not match. Normalize it before trimming so the
          # leading `/` of a skill invocation is actually the first byte.
          gsub(/\302\240/, " ", line)
          # Remember whether the last non-blank input line ended in whitespace
          # before normalization collapsed it. `/` and `/ ` must take
          # different paths even though both normalize to `/`.
          if (line ~ /[^[:space:]]/) {
            trailing = (line ~ /[[:space:]]$/)
          }
          gsub(/^[[:space:]>❯›│|]+/, "", line)
          gsub(/[[:space:]]+$/, "", line)
          if (line != "") {
            if (out != "") out = out " "
            out = out line
          }
        }
        printf "%s\n%s", out, trailing
      }
    '); then
      ended_ws=${extracted##*
}
      text=${extracted%
*}
    fi
    text=$(printf '%s' "$text" | awk '{$1=$1; print}')
    if [ -n "$text" ] && [ "$ended_ws" -eq 0 ]; then
      prefix_space=1
    fi

    # Only a bare `/` with no trailing whitespace opens the skill picker.
    # `/ ` and complete/partial skill names keep their existing paths.
    if [ "$text" = "/" ] && [ "$ended_ws" -eq 0 ]; then
      command -v fzf >/dev/null 2>&1 || exit 0
      [ -n "${HERDR_NVIM_SKILL_RECORDS:-}${HERDR_NVIM_SKILLS:-}" ] || exit 0

      case $0 in
        */*) preview_dir=${0%/*} ;;
        *) preview_dir=. ;;
      esac
      preview_script=$(CDPATH= cd -P "$preview_dir" 2>/dev/null && pwd)/herdr-nvim-skill-preview.sh
      if [ -x "$preview_script" ]; then
        export HERDR_NVIM_SKILL_PREVIEW_SCRIPT="$preview_script"
      else
        preview_script=
      fi
      knowledge=${HOME:+$HOME/.claude/skill-knowledge.json}
      has_path=0
      has_author=0

      if [ -n "${HERDR_NVIM_SKILL_RECORDS:-}" ]; then
        has_path=1
        if [ -n "$knowledge" ] && [ -r "$knowledge" ] \
          && command -v jq >/dev/null 2>&1; then
          if skills=$(jq -r --arg records "$HERDR_NVIM_SKILL_RECORDS" '
            . as $root
            | def author_for($path):
                (first($root.skills[]? | select(.skill_md == $path)) // {}) as $entry
                | ($entry.author // "") as $author
                | if $author == "" then "unknown" else $author end;
            $records
            | split("\n")[]
            | select(length > 0)
            | split("\t") as $fields
            | select($fields | length >= 3)
            | [$fields[0], "[" + $fields[1] + "]", author_for($fields[2]), $fields[2]]
            | @tsv
          ' "$knowledge"); then
            has_author=1
          else
            skills=
          fi
        fi
        if [ "$has_author" -eq 0 ]; then
          skills=$(printf '%s\n' "$HERDR_NVIM_SKILL_RECORDS" | awk -F '\t' '
            NF >= 3 { printf "%s\t[%s]\t%s\n", $1, $2, $3 }
          ')
        fi
      else
        skills=$(printf '%s\n' "${HERDR_NVIM_SKILLS:-}" | awk -F '\t' '
          NF >= 2 { printf "%s\t[%s]\n", $1, $2 }
        ')
      fi

      [ -n "$skills" ] || exit 0
      if [ "$has_author" -eq 1 ]; then
        set -- --delimiter='	' --with-nth=1,2,3 --nth=1,2,3 \
          --prompt='Skills > ' --no-multi
      elif [ "$has_path" -eq 1 ]; then
        set -- --delimiter='	' --with-nth=1,2 --nth=1,2 \
          --prompt='Skills > ' --no-multi
      else
        set -- --delimiter='	' --with-nth=1,2 --prompt='Skills > ' --no-multi
      fi
      if [ "$has_path" -eq 1 ] && [ -n "$preview_script" ]; then
        if [ "$has_author" -eq 1 ]; then
          set -- "$@" --preview 'sh "$HERDR_NVIM_SKILL_PREVIEW_SCRIPT" {3} {4}'
        else
          set -- "$@" --preview 'sh "$HERDR_NVIM_SKILL_PREVIEW_SCRIPT" unknown {3}'
        fi
        set -- "$@" --preview-window=right,60%,wrap
      fi
      selection=$(printf '%s\n' "$skills" | fzf "$@") || exit 0
      [ -n "$selection" ] || exit 0
      name=${selection%%	*}
      [ -n "$name" ] || exit 0
      printf '%s \n' "$name"
      exit 0
    fi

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

# Navi's output follows the text already in Claude's input. When that text did
# not end in whitespace, add one separator: `/skill` + `args` becomes
# `/skill args`, while `/skill ` keeps its existing space.
emit() {
  emit_out=$("$@")
  emit_status=$?
  if [ "$emit_status" -ne 0 ]; then
    return "$emit_status"
  fi
  [ -n "$emit_out" ] || return 0
  if [ "$prefix_space" -eq 1 ]; then
    printf ' %s\n' "$emit_out"
  else
    printf '%s\n' "$emit_out"
  fi
}

# Launch Navi with the tag/query. Do not `exec`: the wrapper's EXIT trap must
# run so the action sees the exit status.
if command -v nk >/dev/null 2>&1; then
  if [ -n "$query" ]; then
    emit nk --print --tag-rules="$tag" --query "$query"
  else
    emit nk --print --tag-rules="$tag"
  fi
elif command -v navi >/dev/null 2>&1; then
  if [ -n "$query" ]; then
    emit navi --print --tag-rules="$tag" --query "$query"
  else
    emit navi --print --tag-rules="$tag"
  fi
else
  if [ -n "$query" ]; then
    emit printf '%s %s\n' "$tag" "$query"
  else
    emit printf '%s\n' "$tag"
  fi
fi
