#!/bin/sh

_path_cargo="${CARGO_HOME:-$HOME/.cargo}/bin"
_path_go_workspace=${GOPATH:-$HOME/src/go}
_path_go="${GOBIN:-${_path_go_workspace%%:*}/bin}"
_path_key="$HOME/.local/bin:$HOME/.bin:$_path_go:$_path_cargo"

# Skip redundant scans when login + interactive startup sources path.sh twice
# with unchanged PATH and target directories.
if [ "${PATH:-}" != "${_DOTFILES_PATH_OUT:-}" ] || [ "$_path_key" != "${_DOTFILES_PATH_IN:-}" ]; then
  # Go and Cargo overrides can point to the same directory as another entry.
  _path_result="$HOME/.local/bin:$HOME/.bin"
  if [ "$_path_go" != "$HOME/.local/bin" ] && [ "$_path_go" != "$HOME/.bin" ]; then
    _path_result="$_path_result:$_path_go"
  fi
  if [ "$_path_cargo" != "$HOME/.local/bin" ] && [ "$_path_cargo" != "$HOME/.bin" ] &&
     [ "$_path_cargo" != "$_path_go" ]; then
    _path_result="$_path_result:$_path_cargo"
  fi

  # Scan inherited PATH once, retaining non-managed entries literally and in order.
  _path_remaining=${PATH:+$PATH:}
  while [ -n "$_path_remaining" ]; do
    _path_entry=${_path_remaining%%:*}
    _path_remaining=${_path_remaining#*:}
    if [ -n "$_path_entry" ] && [ "$_path_entry" != "$HOME/.local/bin" ] &&
       [ "$_path_entry" != "$HOME/.bin" ] && [ "$_path_entry" != "$_path_go" ] &&
       [ "$_path_entry" != "$_path_cargo" ]; then
      _path_result="$_path_result:$_path_entry"
    fi
  done
  PATH="$_path_result"
  export PATH
  _DOTFILES_PATH_IN="$_path_key"
  _DOTFILES_PATH_OUT="$PATH"

  unset _path_remaining _path_result _path_entry
fi

unset _path_cargo _path_go_workspace _path_go _path_key
