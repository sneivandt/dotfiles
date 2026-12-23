#!/bin/sh
set -eu

# Skip peripheral batteries and hide the label on external power.
for supply in "${POWER_SUPPLY_DIR:-/sys/class/power_supply}"/*; do
  [ -r "$supply/type" ] && [ -r "$supply/status" ] && [ -r "$supply/capacity" ] || continue
  [ "$(cat "$supply/type")" = Battery ] || continue
  if [ -r "$supply/scope" ] && [ "$(cat "$supply/scope")" = Device ]; then
    continue
  fi
  [ "$(cat "$supply/status")" = Discharging ] || continue
  printf 'Battery %s%%\n' "$(cat "$supply/capacity")"
done
