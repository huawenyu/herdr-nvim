#!/bin/sh
# Herdr pick-path: candidate paths on stdin -> selected paths on stdout.
if ! command -v fzf >/dev/null 2>&1; then
  echo "fzf not found" >&2
  exit 1
fi
exec fzf --multi --tac --prompt='Paths > '