#!/usr/bin/env bash
# Lazy Bash completion for PowerShell (.ps1) scripts and `pwsh`.
# shellcheck shell=bash

if [[ ! -r ~/.config/shell/pwsh-completion.sh ]] || ! command -v pwsh >/dev/null 2>&1; then
  return 0 2>/dev/null || exit 0
fi

# shellcheck source=../shell/pwsh-completion.sh
. ~/.config/shell/pwsh-completion.sh

# Unquote a Bash command-line token without eval.
# Sets _PWSH_BASH_UNQUOTED and _PWSH_BASH_QUOTE_STYLE ("" | "'" | '"').
_pwsh_bash_unquote() {
  local raw=$1 out="" quote="" i=0 len=${#1} ch next
  while (( i < len )); do
    ch=${raw:i:1}
    if [[ -z $quote ]]; then
      if [[ $ch == "\\" ]] && (( i + 1 < len )); then
        (( i++ ))
        out+=${raw:i:1}
      elif [[ $ch == "'" || $ch == '"' ]]; then
        quote=$ch
      else
        out+=$ch
      fi
    elif [[ $quote == "'" ]]; then
      if [[ $ch == "'" ]]; then
        quote=""
      else
        out+=$ch
      fi
    else
      if [[ $ch == '"' ]]; then
        quote=""
      elif [[ $ch == "\\" ]] && (( i + 1 < len )); then
        next=${raw:i+1:1}
        case "$next" in
          '"'|'\'|'$'|'`')
            (( i++ ))
            out+=$next
            ;;
          *)
            out+=$ch
            ;;
        esac
      else
        out+=$ch
      fi
    fi
    (( i++ ))
  done
  _PWSH_BASH_UNQUOTED=$out
  _PWSH_BASH_QUOTE_STYLE=$quote
}

_pwsh_bash_format_candidate() {
  local val=$1 style=$2 escaped=""
  case "$style" in
    "'")
      printf "'%s'" "${val//\'/\'\\\'\'}"
      ;;
    '"')
      escaped=${val//\\/\\\\}
      escaped=${escaped//\"/\\\"}
      escaped=${escaped//\$/\\\$}
      escaped=${escaped//\`/\\\`}
      printf '"%s"' "$escaped"
      ;;
    *)
      printf '%q' "$val"
      ;;
  esac
}

_pwsh_bash_complete() {
  COMPREPLY=()
  local -a args=()
  local i word prev_idx strip_prefix="" cur_quote="" cur_raw=""
  local colon_breaks=0
  [[ ${COMP_WORDBREAKS:-} == *:* ]] && colon_breaks=1

  for (( i = 0; i <= COMP_CWORD; i++ )); do
    cur_raw=${COMP_WORDS[i]:-}
    _pwsh_bash_unquote "$cur_raw"
    word=$_PWSH_BASH_UNQUOTED
    if (( i == COMP_CWORD )); then
      cur_quote=$_PWSH_BASH_QUOTE_STYLE
    fi

    if (( colon_breaks && i > 0 && ${#args[@]} > 0 )); then
      prev_idx=$(( ${#args[@]} - 1 ))
      if [[ $word == ":" && ${args[prev_idx]} =~ ^-[A-Za-z_][A-Za-z0-9_]*$ ]]; then
        if (( i == COMP_CWORD )); then
          strip_prefix=${args[prev_idx]}
        fi
        args[prev_idx]+=":"
        continue
      elif [[ ${args[prev_idx]} =~ ^-[A-Za-z_][A-Za-z0-9_]*:$ && ${COMP_WORDS[i-1]:-} == ":" ]]; then
        if (( i == COMP_CWORD )); then
          strip_prefix=${args[prev_idx]}
        fi
        args[prev_idx]+=$word
        continue
      fi
    fi

    args+=("$word")
  done

  local output="" rc=0
  output=$(_dotfiles_pwsh_complete_query "${args[@]}") || rc=$?

  case "$rc" in
    0)
      local -a raw_vals=() prefix_vals=() substr_vals=() selected_vals=()
      local val formatted filter_cur=${args[${#args[@]}-1]:-}
      if [[ -n $strip_prefix && ${filter_cur,,} == "${strip_prefix,,}"* ]]; then
        filter_cur=${filter_cur:${#strip_prefix}}
      fi
      while IFS=$'\t' read -r val _; do
        [[ -n $val ]] || continue
        if [[ -n $strip_prefix ]]; then
          if [[ ${val,,} == "${strip_prefix,,}"* ]]; then
            val=${val:${#strip_prefix}}
          fi
        fi
        raw_vals+=("$val")
      done <<< "$output"

      # Filter candidates for completers that return the full set regardless
      # of $wordToComplete, preserving prefix > substring > raw order.
      if [[ -n $filter_cur && ${#raw_vals[@]} -gt 0 ]]; then
        for val in "${raw_vals[@]}"; do
          if [[ ${val,,} == "${filter_cur,,}"* ]]; then
            prefix_vals+=("$val")
          elif [[ ${val,,} == *"${filter_cur,,}"* ]]; then
            substr_vals+=("$val")
          fi
        done
        if (( ${#prefix_vals[@]} > 0 )); then
          selected_vals=("${prefix_vals[@]}")
        elif (( ${#substr_vals[@]} > 0 )); then
          selected_vals=("${substr_vals[@]}")
        else
          selected_vals=("${raw_vals[@]}")
        fi
      else
        selected_vals=("${raw_vals[@]}")
      fi

      for val in "${selected_vals[@]}"; do
        formatted=$(_pwsh_bash_format_candidate "$val" "$cur_quote")
        COMPREPLY+=("$formatted")
      done
      ;;
    2)
      compopt -o filenames -o default 2>/dev/null || true
      ;;
    3)
      local cur=${args[${#args[@]}-1]:-}
      local opt
      while IFS= read -r opt; do
        [[ -n $opt ]] || continue
        if [[ ${opt,,} == "${cur,,}"* ]]; then
          COMPREPLY+=("$opt")
        fi
      done < <(_dotfiles_pwsh_options)
      ;;
    4)
      local cur=${args[${#args[@]}-1]:-}
      local entry
      compopt -o filenames 2>/dev/null || true
      while IFS= read -r entry; do
        if [[ -d $entry || $entry == *.[pP][sS]1 ]]; then
          COMPREPLY+=("$entry")
        fi
      done < <(compgen -f -- "$cur")
      if (( ${#COMPREPLY[@]} == 0 )); then
        compopt -o default 2>/dev/null || true
      fi
      ;;
    *)
      compopt -o bashdefault -o default 2>/dev/null || true
      ;;
  esac
}

_pwsh_bash_default_complete() {
  _pwsh_bash_unquote "${1:-}"
  if [[ $_PWSH_BASH_UNQUOTED == *.[pP][sS]1 ]]; then
    _pwsh_bash_complete "$@"
    return $?
  fi

  if [[ -n ${_PWSH_BASH_PREV_DEFAULT_FUNC:-} ]] &&
     declare -F "$_PWSH_BASH_PREV_DEFAULT_FUNC" >/dev/null 2>&1; then
    local opt
    for opt in "${_PWSH_BASH_PREV_DEFAULT_OPTS[@]}"; do
      compopt -o "$opt" 2>/dev/null || true
    done
    "$_PWSH_BASH_PREV_DEFAULT_FUNC" "$@"
    return $?
  fi

  compopt -o bashdefault -o default 2>/dev/null || true
  COMPREPLY=()
  return 0
}

complete -F _pwsh_bash_complete pwsh pwsh.exe

# Wrap `complete -D` once for direct `./script.ps1` completions while preserving
# any existing default loader (such as bash-completion's `_completion_loader`).
_pwsh_bash_register_default() {
  local existing
  existing=$(complete -p -D 2>/dev/null || true)
  if [[ $existing == *"_pwsh_bash_default_complete"* ]]; then
    return 0
  fi

  _PWSH_BASH_PREV_DEFAULT_FUNC=""
  _PWSH_BASH_PREV_DEFAULT_OPTS=()
  if [[ -n $existing ]]; then
    local -a tokens=()
    read -r -a tokens <<< "$existing"
    local idx=0
    while (( idx < ${#tokens[@]} )); do
      case "${tokens[idx]}" in
        -F)
          if (( idx + 1 < ${#tokens[@]} )); then
            _PWSH_BASH_PREV_DEFAULT_FUNC=${tokens[idx+1]}
            (( idx++ ))
          fi
          ;;
        -o)
          if (( idx + 1 < ${#tokens[@]} )); then
            _PWSH_BASH_PREV_DEFAULT_OPTS+=("${tokens[idx+1]}")
            (( idx++ ))
          fi
          ;;
      esac
      (( idx++ ))
    done
  fi

  complete -D -F _pwsh_bash_default_complete
}

_pwsh_bash_register_default
unset -f _pwsh_bash_register_default
