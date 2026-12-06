#!/bin/sh

_path_cargo="${CARGO_HOME:-$HOME/.cargo}/bin"
_path_go_workspace=${GOPATH:-$HOME/src/go}
_path_go="${GOBIN:-${_path_go_workspace%%:*}/bin}"
_path_key="$HOME/.local/bin:$HOME/.bin:$_path_go:$_path_cargo"

# Skip redundant scans when login + interactive startup sources path.sh twice
# with unchanged PATH and target directories.
if [ "${PATH:-}" != "${_DOTFILES_PATH_OUT:-}" ] || [ "$_path_key" != "${_DOTFILES_PATH_IN:-}" ]; then
  _path_prepend() {
    # Move existing entries too, so inherited PATH order cannot override ours.
    # Parse without word splitting or globbing; drop empty entries and preserve other entries literally.
    _path_remaining=${PATH:+$PATH:}
    _path_retained=
    while [ -n "$_path_remaining" ]; do
      _path_entry=${_path_remaining%%:*}
      _path_remaining=${_path_remaining#*:}
      if [ -n "$_path_entry" ] && [ "$_path_entry" != "$1" ]; then
        _path_retained="$_path_retained:$_path_entry"
      fi
    done
    PATH="$1$_path_retained"
  }

  _path_prepend "$_path_cargo"
  _path_prepend "$_path_go"
  _path_prepend "$HOME/.bin"
  _path_prepend "$HOME/.local/bin"
  export PATH
  _DOTFILES_PATH_IN="$_path_key"
  _DOTFILES_PATH_OUT="$PATH"

  unset -f _path_prepend
  unset _path_remaining _path_retained _path_entry
fi

unset _path_cargo _path_go_workspace _path_go _path_key
