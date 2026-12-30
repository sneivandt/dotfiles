#!/usr/bin/env bash
# shellcheck shell=bash

# Performance: Cache static checks that don't change during session
_BASH_PROMPT_SSH=""
if [ -n "${SSH_CONNECTION:-}" ] || [ -e /.dockerenv ]; then
  _BASH_PROMPT_SSH="$HOSTNAME "
fi

_BASH_PROMPT_SHELL=""
if [[ ! ${BASH:-} -ef ${SHELL:-} ]]; then
  _BASH_PROMPT_SHELL="bash "
fi

# Fast git prompt info
# Kept deliberately in sync with prompt.zsh: branch name (or detached ref) only.
# A per-prompt `git status` is too expensive in large working trees.
__bash_git_prompt()
{
  local branch sha result
  _BASH_PROMPT_GIT=""
  # Redirect the group so Bash can exec Git directly in the substitution.
  { branch=$(git symbolic-ref --quiet --short HEAD); } 2>/dev/null || {
    result=$?
    # Only exit 1 means a detached HEAD.
    [ "$result" -eq 1 ] || return "$result"
    if ! { branch=$(git describe --tags --exact-match HEAD); } 2>/dev/null; then
      { sha=$(git rev-parse --short HEAD); } 2>/dev/null || return
      [ -n "$sha" ] || return
      branch="@${sha}"
    fi
  }
  if [ -n "$branch" ]; then
    _BASH_PROMPT_GIT=" $branch"
  fi
}

_BASH_PROMPT_SIGIL_COLOR=""
_BASH_PROMPT_GIT=""

__bash_prompt_precmd()
{
  local status=$?
  __bash_git_prompt || :
  if [ "$status" -ne 0 ] || [ "${EUID:-0}" -eq 0 ]; then
    _BASH_PROMPT_SIGIL_COLOR=$'\e[0;31m'
  else
    _BASH_PROMPT_SIGIL_COLOR=""
  fi
  return "$status"
}

__bash_prompt_has_precmd()
{
  local entry re='(^|[[:space:];])__bash_prompt_precmd($|[[:space:];])'
  for entry in ${PROMPT_COMMAND[@]+"${PROMPT_COMMAND[@]}"}; do
    if [[ $entry =~ $re ]]; then
      return 0
    fi
  done
  return 1
}

# Run first in PROMPT_COMMAND so $? is captured before history hooks.
if ! __bash_prompt_has_precmd; then
  if [[ ${PROMPT_COMMAND+x} == x && ${PROMPT_COMMAND@a} == *a* ]]; then
    PROMPT_COMMAND=(__bash_prompt_precmd ${PROMPT_COMMAND[@]+"${PROMPT_COMMAND[@]}"})
  elif [ -n "${PROMPT_COMMAND:-}" ]; then
    PROMPT_COMMAND="__bash_prompt_precmd;${PROMPT_COMMAND}"
  else
    PROMPT_COMMAND=(__bash_prompt_precmd)
  fi
fi

PS1=""

# host name (cached)
PS1+="\\[\\e[0;36m\\]$_BASH_PROMPT_SSH"

# default shell (cached)
PS1+="\\[\\e[0;36m\\]$_BASH_PROMPT_SHELL"

# working dir
PS1+="\\[\\e[0;33m\\]\\w\\[\\e[0m\\]"

# Expand the value from PROMPT_COMMAND without another subshell.
PS1+="\${_BASH_PROMPT_GIT}"

# prompt
PS1+="\\n\\[\${_BASH_PROMPT_SIGIL_COLOR}\\]\\$ \\[\\e[0m\\]"
