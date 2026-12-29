#!/bin/sh
# Default shell-popup script: choose one of the captured lines with fzf.
# stdin is the captured pane text; stdout is the text to paste back.
if command -v fzf >/dev/null 2>&1; then
  fzf
else
  # No fzf: fall back to the last non-empty line.
  awk 'NF { line = $0 } END { print line }'
fi