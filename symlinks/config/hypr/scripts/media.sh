#!/bin/sh
set -eu

case "${1:-}" in
  play-pause|next|previous) ;;
  *) exit 2 ;;
esac

# A running shell owns player selection, even when the action is unsupported.
if quickshell ipc call media control "$1" >/dev/null 2>&1; then
  exit 0
fi
exec playerctl "$1"
