#!/bin/sh
# Shared discovery and invocation for CI, tests/check.py, and staged-file hooks.
set -eu

inputs=$(mktemp)
trap 'rm -f "$inputs"' EXIT
trap 'exit 1' HUP INT TERM
if [ "${1:-}" = --root ]; then
  python=python3
  if ! command -v python3 >/dev/null 2>&1; then python=python; fi
  "$python" -B "$(dirname "$0")/ci_metadata.py" shell-inputs "$2" > "$inputs"
elif [ "$#" -gt 0 ]; then
  printf '%s\0' "$@" > "$inputs"
fi
[ -s "$inputs" ] || exit 0
xargs -0 shellcheck --severity=warning \
  --exclude=SC1090,SC1091,SC3043,SC2154 \
  --enable=avoid-nullary-conditions,deprecate-which,check-extra-masked-returns -- < "$inputs"
