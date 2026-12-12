#!/bin/sh
set -o errexit
set -o nounset

# dotfiles.sh — Thin entry point for the dotfiles management engine.
#
# Default: downloads the latest published binary from GitHub Releases if no
# binary is present, then runs it. The binary handles its own updates.
# --build: builds the Rust binary from source (requires cargo).
#
# The wrapper only handles bootstrap/build concerns and otherwise forwards
# arguments to the Rust binary unchanged.

wrapper_path=$(readlink -f -- "$0")
DOTFILES_ROOT=${wrapper_path%/*}
DOTFILES_ROOT=${DOTFILES_ROOT:-/}
export DOTFILES_ROOT
DOTFILES_WRAPPER="sh"
export DOTFILES_WRAPPER

BIN_DIR="$DOTFILES_ROOT/bin"
BINARY="$BIN_DIR/dotfiles"
CONNECT_TIMEOUT=10   # seconds — TCP connect timeout
TRANSFER_TIMEOUT=120 # seconds — total transfer timeout
RECOVERY_TIMEOUT=30  # seconds per --version probe

BUILD_MODE=false
END_OF_OPTIONS=false
argc=$#
i=0
while [ "$i" -lt "$argc" ]; do
  arg=$1
  shift
  i=$((i + 1))
  if [ "$END_OF_OPTIONS" = false ] && [ "$arg" = "--build" ]; then
    BUILD_MODE=true
  else
    if [ "$arg" = "--" ]; then
      END_OF_OPTIONS=true
    fi
    set -- "$@" "$arg"
  fi
done

# --------------------------------------------------------------------------- #
# Build mode: build from source and run
# --------------------------------------------------------------------------- #
if [ "$BUILD_MODE" = true ]; then
  if ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: cargo not found. Install Rust to use --build mode." >&2
    exit 1
  fi
  build_output=$(cd "$DOTFILES_ROOT/cli" &&
    cargo build --profile dev-opt --bin dotfiles --message-format=json-render-diagnostics)
  # Cargo reports the actual executable, including configured target directories
  # and target triples. Decode its JSON string without adding a build dependency.
  if ! build_binary=$(printf '%s\n' "$build_output" | awk '
    function decode(value, result, i, c, hex, j, n, digit) {
      result = ""
      for (i = 2; i < length(value); i++) {
        c = substr(value, i, 1)
        if (c == "\\") {
          c = substr(value, ++i, 1)
          if (c == "n") c = "\n"
          else if (c == "r") c = "\r"
          else if (c == "t") c = "\t"
          else if (c == "b") c = sprintf("%c", 8)
          else if (c == "f") c = sprintf("%c", 12)
          else if (c == "u") {
            hex = tolower(substr(value, i + 1, 4))
            n = 0
            for (j = 1; j <= 4; j++) {
              digit = substr(hex, j, 1)
              if (digit ~ /^[a-f]$/) digit = index("abcdef", digit) + 9
              else if (digit !~ /^[0-9]$/) exit 1
              n = n * 16 + digit
            }
            # serde_json emits non-ASCII paths as UTF-8, not Unicode escapes.
            if (n == 0 || n > 127) exit 1
            c = sprintf("%c", n)
            i += 4
          } else if (c != "\\" && c != "\"" && c != "/") exit 1
        }
        result = result c
      }
      return result
    }
    /"reason"[[:space:]]*:[[:space:]]*"compiler-artifact"/ &&
    /"name"[[:space:]]*:[[:space:]]*"dotfiles"/ {
      if (match($0, /"executable"[[:space:]]*:[[:space:]]*"([^"\\]|\\.)*"/)) {
        value = substr($0, RSTART, RLENGTH)
        sub(/^"executable"[[:space:]]*:[[:space:]]*/, "", value)
        executable = decode(value)
        count++
      }
    }
    END {
      if (count != 1 || executable == "") exit 1
      print executable
    }
  '); then
    echo "ERROR: Cargo did not report a unique dotfiles executable." >&2
    exit 1
  fi
  exec "$build_binary" "$@"
fi

# --------------------------------------------------------------------------- #
# Production mode: ensure binary is present
# --------------------------------------------------------------------------- #

# Resolve only for bootstrap; cached binaries and --build need no remote.
resolve_release_repo() {
  _rr_repo=${DOTFILES_RELEASE_REPO-}
  if [ "${DOTFILES_RELEASE_REPO+x}" != x ]; then
    _rr_url=$(git -C "$DOTFILES_ROOT" remote get-url origin 2>/dev/null) || _rr_url=""
    case "$_rr_url" in
      https://github.com/*) _rr_repo=${_rr_url#https://github.com/} ;;
      git@github.com:*) _rr_repo=${_rr_url#git@github.com:} ;;
      ssh://git@github.com/*) _rr_repo=${_rr_url#ssh://git@github.com/} ;;
    esac
    _rr_repo=${_rr_repo%.git}
  fi
  case "$_rr_repo" in
    *[!A-Za-z0-9_./-]*) _rr_repo="" ;;
  esac
  if ! printf '%s\n' "$_rr_repo" | LC_ALL=C grep -Eq '^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+$' ||
    [ "${_rr_repo#*/}" = "." ] || [ "${_rr_repo#*/}" = ".." ]; then
    echo "ERROR: Cannot resolve a GitHub release repository. Set DOTFILES_RELEASE_REPO=owner/repo or use --build." >&2
    return 1
  fi
  printf '%s\n' "$_rr_repo"
}

# Download a URL to a file.
# Usage: download_file <url> <output_file>
download_file() {
  _df_url="$1"
  _df_out="$2"
  _df_err=$(mktemp) || return 1
  _df_rc=0
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --connect-timeout "$CONNECT_TIMEOUT" --max-time "$TRANSFER_TIMEOUT" \
         -o "$_df_out" "$_df_url" 2>"$_df_err" || _df_rc=$?
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$_df_out" --connect-timeout="$CONNECT_TIMEOUT" --timeout="$TRANSFER_TIMEOUT" \
         "$_df_url" 2>"$_df_err" || _df_rc=$?
  else
    rm -f "$_df_err"
    echo "ERROR: curl or wget required to download binary." >&2
    exit 1
  fi
  if [ "$_df_rc" -ne 0 ] && [ -s "$_df_err" ]; then
    cat "$_df_err" >&2
  fi
  rm -f "$_df_err"
  return "$_df_rc"
}

# Resolve the latest release tag from the GitHub API.
# Prints the tag (e.g. "v0.2.0") on success, or an empty string on failure.
resolve_release_tag() {(
  _api_url="https://api.github.com/repos/$REPO/releases/latest"
  _token="${GH_TOKEN:-${GITHUB_TOKEN:-}}"
  case "$_token" in
    *[!A-Za-z0-9_+/=.-]*) _token="" ;;
  esac
  _rt_err=$(mktemp) || exit 1
  _rt_cfg=""
  trap 'rm -f "$_rt_err" ${_rt_cfg:+"$_rt_cfg"}' EXIT
  _rt_rc=0
  if command -v curl >/dev/null 2>&1; then
    if [ -n "$_token" ]; then
      # Pass Authorization via stdin config so the token does not appear in argv.
      _release_json=$(printf 'header = "Authorization: Bearer %s"\n' "$_token" | \
        curl -fsSL --connect-timeout "$CONNECT_TIMEOUT" --max-time "$TRANSFER_TIMEOUT" \
             -H "Accept: application/vnd.github+json" -K - "$_api_url" 2>"$_rt_err") || _rt_rc=$?
    else
      _release_json=$(curl -fsSL --connect-timeout "$CONNECT_TIMEOUT" --max-time "$TRANSFER_TIMEOUT" \
           -H "Accept: application/vnd.github+json" "$_api_url" 2>"$_rt_err") || _rt_rc=$?
    fi
  elif command -v wget >/dev/null 2>&1; then
    if [ -n "$_token" ]; then
      # Pass Authorization via a 0600 config file so the token does not appear in argv.
      _rt_cfg=$(umask 077 && mktemp) || exit 1
      printf 'header = Authorization: Bearer %s\n' "$_token" > "$_rt_cfg"
      _release_json=$(wget -qO- --config="$_rt_cfg" \
           --connect-timeout="$CONNECT_TIMEOUT" --timeout="$TRANSFER_TIMEOUT" \
           --header="Accept: application/vnd.github+json" \
           "$_api_url" 2>"$_rt_err") || _rt_rc=$?
    else
      _release_json=$(wget -qO- --connect-timeout="$CONNECT_TIMEOUT" --timeout="$TRANSFER_TIMEOUT" \
           --header="Accept: application/vnd.github+json" \
           "$_api_url" 2>"$_rt_err") || _rt_rc=$?
    fi
  else
    exit 1
  fi
  if [ "$_rt_rc" -ne 0 ]; then
    if [ -s "$_rt_err" ]; then
      cat "$_rt_err" >&2
    fi
    exit 1
  fi
  printf '%s\n' "$_release_json" | awk '
    match($0, /"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"/) {
      tag = substr($0, RSTART, RLENGTH)
      sub(/^"tag_name"[[:space:]]*:[[:space:]]*"/, "", tag)
      sub(/"$/, "", tag)
      print tag
      exit
    }
  '
)}

# Verify checksum in a subshell to scope the trap safely.
_verify_checksum() {
  _vc_tag="$1"
  _vc_asset="$2"
  _vc_binary="$3"
  tmpfile="$_vc_binary.sha256"
  trap 'rm -f "$tmpfile"' EXIT
  if ! download_file \
    "https://github.com/$REPO/releases/download/$_vc_tag/checksums.sha256" \
    "$tmpfile"; then
    echo "ERROR: Failed to download checksum file." >&2
    return 1
  fi
  expected=$(awk -v fname="$_vc_asset" '
    {
      sub(/\r$/, "")
      if (NF < 2) next
      name = $2
      sub(/^\*/, "", name)
      if (name == fname) {
        print tolower($1)
        exit
      }
    }
  ' "$tmpfile")
  if [ -z "$expected" ]; then
    echo "ERROR: Checksum not found in checksum file for $_vc_asset." >&2
    return 1
  fi
  case "$expected" in
    *[!0-9a-f]*)
      echo "ERROR: Invalid checksum format for $_vc_asset." >&2
      return 1
      ;;
  esac
  if [ "${#expected}" -ne 64 ]; then
    echo "ERROR: Invalid checksum format for $_vc_asset." >&2
    return 1
  fi
  actual=$(sha256sum < "$_vc_binary" | awk '{print tolower($1)}')
  if [ "$expected" != "$actual" ]; then
    echo "ERROR: Checksum verification failed!" >&2
    return 1
  fi
}

# Verify GitHub build provenance for a downloaded asset.
#
# Verification requires gh by default. Set
# DOTFILES_SKIP_ATTESTATION=1 to skip the check explicitly.
_verify_attestation() {
  _va_binary="$1"

  if [ "${DOTFILES_SKIP_ATTESTATION:-0}" = "1" ]; then
    return 0
  fi

  if ! command -v gh >/dev/null 2>&1; then
    echo "ERROR: gh not found. Install GitHub CLI or use --build; DOTFILES_SKIP_ATTESTATION=1 explicitly bypasses provenance, not checksums." >&2
    return 1
  fi

  # GH_PROMPT_DISABLED does not suppress the Linux keyring's GUI prompts.
  if GH_PROMPT_DISABLED=1 DBUS_SESSION_BUS_ADDRESS=disabled: \
    gh attestation verify "$_va_binary" --repo "$REPO" >/dev/null 2>&1; then
    return 0
  fi

  echo "ERROR: Build provenance verification failed for $_va_binary." >&2
  echo "Check GitHub access and GH_TOKEN/GITHUB_TOKEN; automatic verification disables desktop keyring access to prevent hidden credential prompts." >&2
  return 1
}

has_usable_cache_entry() {
  [ -f "$BINARY" ] && [ -x "$BINARY" ] && [ -s "$BINARY" ]
}

# Download the bootstrap binary if needed.
download_binary() {(
  if ! command -v flock >/dev/null 2>&1; then
    echo "ERROR: flock is required to publish the downloaded CLI." >&2
    exit 1
  fi
  REPO=$(resolve_release_repo) || exit 1
  _arch="$(uname -m)"
  case "$_arch" in
    x86_64|amd64)  asset="dotfiles-linux-x86_64" ;;
    aarch64|arm64) asset="dotfiles-linux-aarch64" ;;
    *)
      echo "ERROR: Unsupported architecture: $_arch" >&2
      echo "Supported architectures: x86_64, amd64, aarch64, arm64" >&2
      exit 1
      ;;
  esac

  if ! tag=$(resolve_release_tag) || [ -z "$tag" ]; then
    echo "ERROR: Failed to resolve latest release tag." >&2
    echo "Check your internet connection or use --build to build from source." >&2
    exit 1
  fi

  url="https://github.com/$REPO/releases/download/$tag/$asset"

  mkdir -p "$BIN_DIR"
  bootstrap_dir=$(mktemp -d "$BIN_DIR/.bootstrap.XXXXXX")
  staged_binary="$bootstrap_dir/binary"
  trap 'rm -f "$staged_binary" "$staged_binary.sha256"; rmdir "$bootstrap_dir"' EXIT
  trap 'exit 1' HUP INT TERM

  echo "Bootstrap · dotfiles $tag · ${asset#dotfiles-}" >&2
  if ! download_file "$url" "$staged_binary"; then
    echo "ERROR: Failed to download dotfiles binary." >&2
    echo "Check your internet connection or use --build to build from source." >&2
    exit 1
  fi

  if ! command -v sha256sum >/dev/null 2>&1; then
    echo "ERROR: sha256sum not found. Cannot verify download integrity." >&2
    exit 1
  fi
  if ! ( _verify_checksum "$tag" "$asset" "$staged_binary" ); then
    exit 1
  fi

  if ! _verify_attestation "$staged_binary"; then
    exit 1
  fi

  chmod +x "$staged_binary"
  if ! staged_version=$(unset DOTFILES_COMPLETE; "$staged_binary" --version) ||
    [ "$staged_version" != "dotfiles $tag" ]; then
    echo "ERROR: Downloaded CLI did not start as dotfiles $tag; it was not installed." >&2
    exit 1
  fi
  (
    flock -xn 9 || { echo "ERROR: CLI update in progress; retry shortly." >&2; exit 1; }
    if [ -s "$state" ]; then
      echo "ERROR: CLI update recovery is pending; retry." >&2
      exit 1
    fi
    if [ "$repair_cached" = true ]; then
      if has_usable_cache_entry; then
        echo "ERROR: CLI cache changed during bootstrap; retry." >&2
        exit 1
      fi
      mv -fT -- "$staged_binary" "$BINARY"
    else
      # GNU coreutils >= 9.3 exits non-zero when mv -n declines to overwrite.
      mv -nT -- "$staged_binary" "$BINARY" || true
      if [ -e "$staged_binary" ]; then
        echo "ERROR: CLI cache changed during bootstrap; retry." >&2
        exit 1
      fi
    fi
  ) 9<>"$state"

  echo "Downloaded · checksum verified · $BINARY" >&2
)}

cli_starts() {(
  [ -f "$1" ] || exit 1
  # Preserve blank lines and avoid waiting on pipes inherited by descendants.
  output=$(mktemp) || exit 1
  trap 'rm -f -- "$output"' EXIT
  unset DOTFILES_COMPLETE
  timeout -k 2 "$RECOVERY_TIMEOUT" "$1" --version 9>&- >"$output" 2>/dev/null || exit 1
  LC_ALL=C awk 'NR == 1 { valid = /^dotfiles [!-~]+\r?$/ }
                END { exit !(NR == 1 && valid) }' "$output"
)}

state="$BIN_DIR/.dotfiles.update-state"
backup="$BIN_DIR/.dotfiles.old"
if [ -s "$state" ]; then
  (
    flock -xn 9 || { echo "ERROR: CLI update in progress; retry shortly." >&2; exit 1; }
    if [ -s "$state" ]; then
      if ! cli_starts "$BINARY"; then
        if ! cli_starts "$backup"; then
          echo "ERROR: Neither the installed CLI nor its backup starts; inspect $BIN_DIR before retrying." >&2
          exit 1
        fi
        mv -fT -- "$backup" "$BINARY"
        echo "Restored previous CLI after interrupted update." >&2
      fi
      : > "$state"
    fi
  ) 9<>"$state"
elif [ ! -e "$BINARY" ] && [ ! -L "$BINARY" ] && [ -f "$backup" ]; then
  # Older updaters have no journal lock. Do not move their running image.
  if ! cli_starts "$backup"; then
    echo "ERROR: Previous CLI failed its startup check: $backup" >&2
    exit 1
  fi
  echo "Using previous CLI; restore $backup to $BINARY when no update is running." >&2
  exec "$backup" "$@"
fi

# Bootstrap when no usable binary is cached.
# Subsequent updates are handled by the binary itself.
if { [ -e "$BINARY" ] || [ -L "$BINARY" ]; } && [ ! -f "$BINARY" ]; then
  echo "ERROR: CLI cache path is not a regular file: $BINARY" >&2
  exit 1
fi
repair_cached=false
if [ -f "$BINARY" ]; then repair_cached=true; fi
if ! has_usable_cache_entry; then
  download_binary
fi

exec "$BINARY" "$@"
