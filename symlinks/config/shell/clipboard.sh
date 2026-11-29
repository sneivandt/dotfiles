#!/bin/sh

operation=${1:-}
case "$operation" in
  copy|paste) shift ;;
  *) printf 'Usage: %s copy|paste\n' "$0" >&2; exit 2 ;;
esac

case "$operation" in
  copy) wayland_tool=wl-copy; xclip_mode=-in ;;
  paste) wayland_tool=wl-paste; xclip_mode=-out ;;
esac

if [ -n "${WAYLAND_DISPLAY:-}" ] && command -v "$wayland_tool" >/dev/null 2>&1; then
  if [ "$operation" = paste ]; then
    set -- --no-newline "$@"
  fi
  exec "$wayland_tool" "$@"
fi
if [ -n "${DISPLAY:-}" ] && command -v xclip >/dev/null 2>&1; then
  exec xclip -selection clipboard "$xclip_mode" "$@"
fi

# The managed wsl.conf disables Windows PATH imports.
if [ -n "${WSL_DISTRO_NAME:-}${WSL_INTEROP:-}" ] || command -v wslpath >/dev/null 2>&1; then
  powershell=$(command -v powershell.exe) || powershell=$(wslpath -u 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' 2>/dev/null) || powershell=
  if [ -n "$powershell" ] && [ -x "$powershell" ]; then
    if [ "$#" -ne 0 ]; then
      printf 'The Windows clipboard backend accepts text on stdin for copy and no additional arguments.\n' >&2
      exit 2
    fi
    # Use UTF-8 streams explicitly to preserve Unicode and multiline text through WSL interop.
    # shellcheck disable=SC2016 # PowerShell expands these variables.
    case "$operation" in
      copy) script='$ErrorActionPreference = [System.Management.Automation.ActionPreference]::Stop
$reader = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8, $false)
Set-Clipboard -Value ($reader.ReadToEnd())' ;;
      paste) script='$ErrorActionPreference = [System.Management.Automation.ActionPreference]::Stop
$text = Get-Clipboard -Raw
if ($null -ne $text) {
  $bytes = [Text.Encoding]::UTF8.GetBytes($text)
  [Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length)
}' ;;
    esac
    exec "$powershell" -NoLogo -NoProfile -NonInteractive -Command "$script"
  fi
fi

printf 'No clipboard backend available.\n' >&2
exit 1
