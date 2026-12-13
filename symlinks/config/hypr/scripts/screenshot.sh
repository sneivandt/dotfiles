#!/bin/sh
set -o errexit
set -o nounset

fail() {
  printf 'ERROR: %s\n' "$1" >&2
  notify-send --app-name=dotfiles "Screenshot unavailable" "$1" 2>/dev/null || true
  exit 1
}

command -v grim >/dev/null 2>&1 || fail "grim not found"

case "${1-region}" in
  region)
    command -v slurp >/dev/null 2>&1 || fail "slurp not found. Cannot select an area."
    region=$(slurp 2>/dev/null) || exit 0
    [ -n "$region" ] || fail "No area selected."
    set -- -g "$region"
    ;;
  monitor)
    monitors=$(hyprctl -j monitors) || fail "Cannot query monitors."
    monitor=$(printf '%s\n' "$monitors" | jq -er '
      [.[] | select(.focused == true) | .name]
      | select(length == 1) | .[0] | strings | select(length > 0)
    ') || fail "Cannot identify the focused monitor."
    set -- -o "$monitor"
    ;;
  desktop) set -- ;;
  *) fail "Expected region, monitor or desktop." ;;
esac

SCREENSHOT_DIR="$HOME/screenshots"
mkdir -p "$SCREENSHOT_DIR"
FILENAME="$SCREENSHOT_DIR/$(date +%Y%m%d-%H%M%S)-$$.png"
partial_file=""
cleanup() {
  if [ -n "$partial_file" ]; then
    rm -f -- "$partial_file"
  fi
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

# noclobber also protects an existing destination if a PID is ever reused.
(umask 077; set -C; : > "$FILENAME")
partial_file=$FILENAME
grim "$@" "$FILENAME"
partial_file=""
if wl-copy < "$FILENAME" 2>/dev/null; then
  summary="Screenshot saved and copied"
else
  summary="Screenshot saved; clipboard unavailable"
fi
if command -v notify-send >/dev/null 2>&1; then
  notify-send --app-name=dotfiles --expire-time=4000 \
    --icon=applets-screenshooter-symbolic "$summary" "$FILENAME" || true
fi
