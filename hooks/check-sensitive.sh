#!/bin/sh
#
# Scans staged files for sensitive information like credentials, API keys,
# private keys, secrets, PII, and other data that should not be committed.
#
# Can be run standalone, from the pre-commit hook, or over a commit range in CI.
# Usage: sh check-sensitive.sh [--range <base> <head>]

set -o errexit
set -o nounset

mode=staged
range_base=""
range_head=""
if [ "$#" -gt 0 ]; then
  if [ "$#" -eq 3 ] && [ "$1" = "--range" ] && [ -n "$2" ] && [ -n "$3" ]; then
    mode=range
    range_base="$2"
    range_head="$3"
    case "$range_base" in
      -*)
        printf 'ERROR: Invalid commit range for sensitive-data scan: %s..%s\n' "$range_base" "$range_head" >&2
        exit 1
        ;;
    esac
    case "$range_head" in
      -*)
        printf 'ERROR: Invalid commit range for sensitive-data scan: %s..%s\n' "$range_base" "$range_head" >&2
        exit 1
        ;;
    esac
  else
    printf 'Usage: sh check-sensitive.sh [--range <base> <head>]\n' >&2
    exit 2
  fi
fi

RED=$(printf '\033[0;31m')
YELLOW=$(printf '\033[1;33m')
NC=$(printf '\033[0m')

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
FALLBACK_PATTERNS_FILE="$SCRIPT_DIR/sensitive-patterns.ini"
FALLBACK_ALLOWLIST_FILE="$SCRIPT_DIR/sensitive-allowlist.ini"

tmpdir=$(mktemp -d)
trap 'rm -rf "$tmpdir"' EXIT
trap 'exit 1' HUP INT TERM

load_hook_config() {
  rel_path="$1"
  fallback="$2"
  dest="$3"
  if [ "$mode" = "range" ]; then
    if git cat-file -e "$range_head:$rel_path" 2>/dev/null; then
      git show "$range_head:$rel_path" > "$dest"
      return 0
    fi
    if git cat-file -e "$range_base:$rel_path" 2>/dev/null; then
      # Tracked in base and removed in head: honor the deletion.
      return 1
    fi
  else
    if git cat-file -e ":$rel_path" 2>/dev/null; then
      git show ":$rel_path" > "$dest"
      return 0
    fi
    if git cat-file -e "HEAD:$rel_path" 2>/dev/null; then
      # Tracked in HEAD and removed from the index: honor the staged deletion.
      return 1
    fi
  fi
  if [ -f "$fallback" ]; then
    cp "$fallback" "$dest"
    return 0
  fi
  return 1
}

PATTERNS_FILE="$tmpdir/sensitive-patterns.ini"
ALLOWLIST_FILE="$tmpdir/sensitive-allowlist.ini"

printf "Running sensitive content scan...\n"

if ! load_hook_config "hooks/sensitive-patterns.ini" "$FALLBACK_PATTERNS_FILE" "$PATTERNS_FILE"; then
  printf '%sERROR: Patterns file not found: %s%s\n' "$RED" "$FALLBACK_PATTERNS_FILE" "$NC"
  printf '%sCannot perform credential scanning without patterns file.%s\n' "$YELLOW" "$NC"
  exit 1
fi

COMPILED_PATTERNS="$tmpdir/patterns.ere"
LC_ALL=C awk '/^$/ || /^#/ || /^\[.*\]$/ { next } { print }' "$PATTERNS_FILE" > "$COMPILED_PATTERNS"

if [ ! -s "$COMPILED_PATTERNS" ]; then
  printf '%sERROR: Patterns file contains no active detection rules.%s\n' "$RED" "$NC" >&2
  exit 1
fi

# Combine allowlist entries into a single alternation. Matching spans are
# structurally safe (see sensitive-allowlist.ini) and are redacted before
# scanning, so contributors are not pushed toward --no-verify. Redacting the
# span rather than dropping the line keeps the rest of the line scanned.
ALLOWLIST_RE=""
if load_hook_config "hooks/sensitive-allowlist.ini" "$FALLBACK_ALLOWLIST_FILE" "$ALLOWLIST_FILE"; then
  ALLOWLIST_RE=$(LC_ALL=C awk '
    /^$/ || /^#/ || /^\[.*\]$/ { next }
    {
      if (entries++) {
        printf "|"
      }
      printf "%s", $0
    }
    END {
      if (entries) {
        printf "\n"
      }
    }
  ' "$ALLOWLIST_FILE")
fi

# Validate every detection rule in one pass even when the staged diff is empty.
# grep's status 1 means no match; any other failure means the scan cannot be trusted.
if LC_ALL=C grep -iE -f "$COMPILED_PATTERNS" /dev/null >/dev/null 2>&1; then
  :
else
  status=$?
  if [ "$status" -ne 1 ]; then
    printf 'ERROR: Cannot validate sensitive-data detection rules (grep status %s).\n' "$status" >&2
    exit 1
  fi
fi

if [ "$mode" = "range" ]; then
  if ! git rev-parse --verify "${range_base}^{tree}" >/dev/null 2>&1 \
    || ! git rev-parse --verify "${range_head}^{tree}" >/dev/null 2>&1; then
    printf 'ERROR: Invalid commit range for sensitive-data scan: %s..%s\n' "$range_base" "$range_head" >&2
    exit 1
  fi
else
  if git rev-parse --verify HEAD >/dev/null 2>&1; then
    against=HEAD
  else
    against=$(git hash-object -t tree /dev/null)
  fi
fi

found_secrets=0

diff_raw="$tmpdir/diff.raw"
diff_file="$tmpdir/diff"
content="$tmpdir/content"
linenos="$tmpdir/linenos"
filenames="$tmpdir/filenames"
matches_file="$tmpdir/matches"
: > "$diff_raw"
: > "$content"
: > "$linenos"
: > "$filenames"

# Scan patches rather than splitting filenames into shell records.
# Git quotes tabs/newlines in patch headers; keep those escaped names for
# diagnostics only. No pathname is decoded or passed back to Git. Taking the
# complete diff also preserves rename detection and exact target content.
# Pass --text and replace NUL bytes with spaces (after git exits cleanly so
# errexit is never masked by a pipeline) so binary blobs carrying secrets are
# scanned instead of collapsed into "Binary files ... differ".
if [ "$mode" = "range" ]; then
  if git rev-parse --verify "${range_head}^{commit}" >/dev/null 2>&1; then
    if git rev-parse --verify "${range_base}^{commit}" >/dev/null 2>&1; then
      # Scan every commit in the range individually so a secret added in one
      # commit and removed in a later commit in the same range is still caught.
      git log --reverse --format= --diff-merges=first-parent -p --text \
        --unified=0 --inter-hunk-context=0 --no-color --no-ext-diff --no-textconv \
        --src-prefix=a/ --dst-prefix=b/ "$range_base..$range_head" -- > "$diff_raw"
    else
      git log --reverse --format= --diff-merges=first-parent -p --text \
        --unified=0 --inter-hunk-context=0 --no-color --no-ext-diff --no-textconv \
        --src-prefix=a/ --dst-prefix=b/ "$range_head" -- > "$diff_raw"
    fi
  else
    git diff --text --unified=0 --inter-hunk-context=0 --no-color --no-ext-diff --no-textconv \
      --src-prefix=a/ --dst-prefix=b/ "$range_base" "$range_head" -- > "$diff_raw"
  fi
else
  git diff --cached --text --unified=0 --inter-hunk-context=0 --no-color --no-ext-diff --no-textconv \
    --src-prefix=a/ --dst-prefix=b/ "$against" -- > "$diff_raw"
fi
LC_ALL=C tr '\000' ' ' < "$diff_raw" > "$diff_file"

# Keep content, source line numbers and display filenames in aligned files.
# Anchored detection rules bind to the added content itself, not metadata.
LC_ALL=C awk -v content="$content" -v linenos="$linenos" -v filenames="$filenames" '
  /^diff --git / { in_hunk = 0; next }
  !in_hunk && /^\+\+\+ / {
    file = substr($0, 5)
    sub(/\t$/, "", file)
    sub(/^b\//, "", file)
    sub(/^"b\//, "\"", file)
    next
  }
  /^@@ / {
    s = $3
    sub(/^\+/, "", s)
    sub(/,.*/, "", s)
    lineno = s + 0
    in_hunk = 1
    next
  }
  # The +++ header precedes the first hunk. Added content beginning with ++
  # still belongs to the scan once inside a hunk.
  in_hunk && /^\+/ {
    print substr($0, 2) > content
    print lineno > linenos
    print file > filenames
    lineno++
  }
' "$diff_file"

if [ -n "$ALLOWLIST_RE" ]; then
  # Detection is case-insensitive too, so lowercasing both sides preserves
  # matching without relying on sed's non-POSIX case-insensitive flag.
  if ! LC_ALL=C DOTFILES_ALLOWLIST_RE="$ALLOWLIST_RE" awk '
    BEGIN {
      pattern = tolower(ENVIRON["DOTFILES_ALLOWLIST_RE"])
      if (match("", pattern)) exit 1
    }
    {
      line = tolower($0)
      gsub(pattern, "<allowlisted>", line)
      print line
    }
  ' "$content" > "$content.redacted"; then
    printf 'ERROR: Cannot apply sensitive-data allowlist.\n' >&2
    exit 1
  fi
  mv "$content.redacted" "$content"
fi

if LC_ALL=C grep -inE -f "$COMPILED_PATTERNS" "$content" > "$matches_file" 2>/dev/null; then
  found_secrets=1
  printf '%sERROR: Potential sensitive information detected!%s\n' "$RED" "$NC"
  printf '%s======================================================%s\n\n' "$RED" "$NC"
  LC_ALL=C awk -v yellow="$YELLOW" -v nc="$NC" -v fn="$filenames" -v ln="$linenos" '
    FILENAME == fn { files[FNR] = $0; next }
    FILENAME == ln { lines[FNR] = $0; next }
    {
      idx = $0
      sub(/:.*/, "", idx)
      idx += 0
      printf "%sIn file: %s%s\n", yellow, files[idx], nc
      printf "%s  Line %s: <redacted>%s\n", yellow, lines[idx], nc
    }
  ' "$filenames" "$linenos" "$matches_file"
  printf '\n'
else
  status=$?
  if [ "$status" -ne 1 ]; then
    printf 'ERROR: Sensitive-data scan failed (grep status %s).\n' "$status" >&2
    exit 1
  fi
fi

if [ "$found_secrets" -eq 1 ]; then
  printf '%s======================================================%s\n' "$RED" "$NC"
  if [ "$mode" = "range" ]; then
    printf '%sSensitive information detected in commit range %s..%s.%s\n' "$RED" "$range_base" "$range_head" "$NC"
    printf '%sPlease remove or rotate exposed credentials, or allowlist verified safe patterns.%s\n\n' "$YELLOW" "$NC"
  else
    printf '%sCommit aborted to prevent leaking sensitive data.%s\n' "$RED" "$NC"
    printf '%sPlease review and remove any sensitive information.%s\n' "$YELLOW" "$NC"
    printf '%sIf this is a false positive, use:%s\n' "$YELLOW" "$NC"
    printf "  git commit --no-verify\n\n"
  fi
  exit 1
fi

exit 0
