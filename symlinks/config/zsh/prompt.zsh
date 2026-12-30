#!/usr/bin/env zsh

setopt PROMPT_SUBST
zmodload -F zsh/datetime p:EPOCHSECONDS 2>/dev/null || true
autoload -Uz add-zsh-hook

# Performance: Cache static values that don't change during session
typeset -g _ZSH_PROMPT_HOST=""
if [ -n "${SSH_CONNECTION:-}" ] || [ -e /.dockerenv ]; then
  _ZSH_PROMPT_HOST="%F{cyan}%m%f "
fi

typeset -g _ZSH_PROMPT_SHELL=""
# Compare physical paths so a symlink to the default shell doesn't add a label.
if [[ ${${commands[zsh]-}:P} != ${${SHELL:-}:P} ]]; then
  _ZSH_PROMPT_SHELL="%F{cyan}zsh%f "
fi

typeset -g _ZSH_PROMPT_DURATION=""
typeset -g _ZSH_PROMPT_CMD_START=""
typeset -g _ZSH_PROMPT_GIT=""

_zsh_prompt_preexec()
{
  _ZSH_PROMPT_CMD_START=${EPOCHSECONDS:-$SECONDS}
}

_zsh_prompt_precmd()
{
  _ZSH_PROMPT_DURATION=""
  if [[ -n "${_ZSH_PROMPT_CMD_START:-}" ]]; then
    local now=${EPOCHSECONDS:-$SECONDS}
    local elapsed=$(( now - _ZSH_PROMPT_CMD_START ))
    _ZSH_PROMPT_CMD_START=""
    if (( elapsed >= 5 )); then
      local formatted
      if (( elapsed < 60 )); then
        formatted="${elapsed}s"
      elif (( elapsed < 3600 )); then
        local mins=$(( elapsed / 60 ))
        local secs=$(( elapsed % 60 ))
        formatted="${mins}m"
        (( secs > 0 )) && formatted+="${secs}s"
      else
        local hours=$(( elapsed / 3600 ))
        local mins=$(( (elapsed % 3600) / 60 ))
        formatted="${hours}h"
        (( mins > 0 )) && formatted+="${mins}m"
      fi
      _ZSH_PROMPT_DURATION=" %F{magenta}${formatted}%f"
    fi
  fi
  git_prompt_info || :
}

add-zsh-hook preexec _zsh_prompt_preexec
add-zsh-hook precmd _zsh_prompt_precmd

# Fast git prompt info
git_prompt_info()
{
  local current_branch sha result
  _ZSH_PROMPT_GIT=""
  current_branch=$(git symbolic-ref --quiet --short HEAD 2>/dev/null) || {
    result=$?
    # Only exit 1 means a detached HEAD.
    (( result == 1 )) || return "$result"
    if ! current_branch=$(git describe --tags --exact-match HEAD 2>/dev/null); then
      sha=$(git rev-parse --short HEAD 2>/dev/null) || return
      [[ -n "$sha" ]] || return
      current_branch="@${sha}"
    fi
  }
  if [ -n "$current_branch" ]; then
    # Keep branch-name percent signs from becoming zsh prompt escapes.
    current_branch=${current_branch//\%/%%}
    _ZSH_PROMPT_GIT=" %F{white}${current_branch}%f"
  fi
}

PROMPT='%f${_ZSH_PROMPT_HOST}${_ZSH_PROMPT_SHELL}%F{yellow}%~%f${_ZSH_PROMPT_GIT}${_ZSH_PROMPT_DURATION}%f
%(?.%(!.%F{red}.%f).%F{red})%(!.#.$)%f '
