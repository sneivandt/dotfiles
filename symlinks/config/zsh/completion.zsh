#!/usr/bin/env zsh

fpath=(~/.config/zsh/completions $fpath)

autoload -Uz compinit

# Limit full completion scans to once per day.
typeset -g ZSH_COMPDUMP="${ZSH_COMPDUMP:-${XDG_CACHE_HOME:-$HOME/.cache}/zsh/zcompdump-${ZSH_VERSION}}"

# Ensure cache directory exists (extract directory from ZSH_COMPDUMP path)
[[ -d ${ZSH_COMPDUMP:h} ]] || mkdir -p "${ZSH_COMPDUMP:h}"

# compinit leaves an unchanged dump's mtime alone, so track the last scan separately.
if [[ -f "$ZSH_COMPDUMP" && -n ${ZSH_COMPDUMP}.checked(#qNmh-24) ]]; then
  compinit -C -d "$ZSH_COMPDUMP" || return
else
  compinit -d "$ZSH_COMPDUMP" || return
  touch "${ZSH_COMPDUMP}.checked"
  # Compile zsh compdump for faster loading
  if [[ -f "$ZSH_COMPDUMP" && ( ! -f "${ZSH_COMPDUMP}.zwc" || "${ZSH_COMPDUMP}" -nt "${ZSH_COMPDUMP}.zwc" ) ]]; then
    zcompile "$ZSH_COMPDUMP"
  fi
fi

_dotfiles_complete() {
  # Generic candidates quote the leading tilde. Let Zsh complete home paths.
  if [[ $PREFIX == '~/'* && -z $QIPREFIX ]]; then
    _files
    return
  fi
  if (( ! $+functions[_clap_dynamic_completer_dot] )); then
    [[ -r ~/.config/zsh/completions/_dotfiles ]] || return 1
    source ~/.config/zsh/completions/_dotfiles
    if [[ ${_comps[dot]:-} == _clap_dynamic_completer_dot ]]; then
      compdef _dotfiles_complete dot dotfiles
    fi
  fi
  if (( $+functions[_clap_dynamic_completer_dot] )); then
    _clap_dynamic_completer_dot "$@"
  fi
}

# Don't source output from an unrelated dot (for example, Graphviz).
if [[ -r ~/.config/zsh/completions/_dotfiles && ${commands[dot]:-} == "$HOME/.local/bin/dot" ]]; then
  compdef _dotfiles_complete dot dotfiles
fi

_pwsh_complete() {
  # Claim completion for matching .ps1 patterns so _dispatch does not re-invoke
  # us for both full path and basename or fall through to _default files.
  _compskip=all

  local -a args entries opts match mbegin mend
  local i output rc line val tip escaped key cur broadened strip_prefix=""
  key="${HISTNO:-0}:${BUFFER:-}:${CURSOR:-0}"

  for (( i = 1; i < CURRENT; i++ )); do
    args+=("${(Q)words[i]}")
  done
  if [[ -z ${QIPREFIX:-} ]]; then
    cur="${(Q)PREFIX}"
  else
    cur="$PREFIX"
  fi
  args+=("$cur")

  if (( ${_matcher_num:-1} > 1 )) && [[ ${_PWSH_COMPLETE_LAST_KEY:-} == "$key" ]]; then
    rc=${_PWSH_COMPLETE_LAST_RC:-1}
    output=${_PWSH_COMPLETE_LAST_OUT:-}
    # When prefix-only TabExpansion2 returns no matches, query the broader
    # position once so Zsh's partial/substring matchers can match candidates.
    if (( rc == 0 && ${_PWSH_COMPLETE_LAST_BROADENED:-0} == 0 )) && [[ -z $output && -n $cur ]]; then
      if [[ $cur =~ '^-[A-Za-z_][A-Za-z0-9_]*:.+' ]]; then
        broadened="${cur%%:*}:"
      elif [[ $cur =~ '^-[A-Za-z0-9_]+$' ]]; then
        broadened="-"
      else
        broadened=""
      fi
      if [[ $broadened != "$cur" ]]; then
        args[-1]="$broadened"
        rc=0
        output=$(_dotfiles_pwsh_complete_query "${args[@]}") || rc=$?
        _PWSH_COMPLETE_LAST_RC=$rc
        _PWSH_COMPLETE_LAST_OUT=$output
      fi
      _PWSH_COMPLETE_LAST_BROADENED=1
    fi
  else
    rc=0
    output=$(_dotfiles_pwsh_complete_query "${args[@]}") || rc=$?
    _PWSH_COMPLETE_LAST_KEY=$key
    _PWSH_COMPLETE_LAST_RC=$rc
    _PWSH_COMPLETE_LAST_OUT=$output
    _PWSH_COMPLETE_LAST_BROADENED=0
  fi

  case $rc in
    0)
      [[ -n $output ]] || return 1
      if [[ -z ${QIPREFIX:-} && $PREFIX =~ '^(-[A-Za-z_][A-Za-z0-9_]*:)' ]]; then
        strip_prefix=${match[1]}
        compset -P "${(b)strip_prefix}"
      fi
      for line in "${(@f)output}"; do
        val=${line%%$'\t'*}
        if [[ $line == *$'\t'* ]]; then
          tip=${line#*$'\t'}
        else
          tip=""
        fi
        [[ -n $val ]] || continue
        if [[ -n $strip_prefix && ${(L)val} == ${(L)strip_prefix}* ]]; then
          val=${val:${#strip_prefix}}
        fi
        escaped=${val//\\/\\\\}
        escaped=${escaped//:/\\:}
        if [[ -n $tip ]]; then
          entries+=("${escaped}:${tip}")
        else
          entries+=("${escaped}")
        fi
      done
      (( ${#entries} > 0 )) && _describe -t pwsh-completions 'PowerShell completion' entries
      ;;
    2)
      if [[ -z ${QIPREFIX:-} && $PREFIX =~ '^(-[A-Za-z_][A-Za-z0-9_]*:)' ]]; then
        compset -P "${(b)match[1]}"
      fi
      _files
      ;;
    3)
      opts=("${(@f)$(_dotfiles_pwsh_options)}")
      _describe -t options 'pwsh option' opts
      ;;
    4)
      _files -g '*.[pP][sS]1(-.)'
      ;;
    *)
      _default
      ;;
  esac
}

# Register PowerShell script completion lazily without forking pwsh at startup.
if [[ -r ~/.config/shell/pwsh-completion.sh ]] && command -v pwsh >/dev/null 2>&1; then
  source ~/.config/shell/pwsh-completion.sh
  compdef _pwsh_complete pwsh pwsh.exe
  compdef -p _pwsh_complete '*.[pP][sS]1' '*.[pP][sS]1"' "*.[pP][sS]1'"
fi

setopt always_to_end
setopt auto_menu
setopt complete_in_word
unsetopt flowcontrol
unsetopt menu_complete

zstyle ':completion:*' group-name ''
zstyle ':completion:*' list-colors ${(s.:.)LS_COLORS:-}
zstyle ':completion:*' matcher-list 'm:{a-zA-Z}={A-Za-z}' 'r:|[._-]=* r:|=*' 'l:|=* r:|=*'
zstyle ':completion:*' menu select=2
zstyle ':completion:*' rehash true
zstyle ':completion:*' use-cache on
zstyle ':completion:*' cache-path "${XDG_CACHE_HOME:-$HOME/.cache}/zsh"
zstyle ':completion:*' verbose yes
zstyle ':completion:*:*:kill:*' menu yes select
zstyle ':completion:*:*:kill:*:processes' list-colors "=(#b) #([0-9]#)*=29=31"
zstyle ':completion:*:*:killall:*' menu yes select
# Only try spelling corrections on a repeated completion of the same input.
zstyle -e ':completion:*' completer '
  reply=(_expand _complete _ignored)
  if [[ ${_DOTFILES_COMPLETION_LAST_TRY-} == "$HISTNO:$BUFFER:$CURSOR" ]]; then
    reply+=(_approximate)
  fi
  _DOTFILES_COMPLETION_LAST_TRY="$HISTNO:$BUFFER:$CURSOR"
'
zstyle ':completion:*:kill:*' force-list always
zstyle ':completion:*:killall:*' force-list always
zstyle ':completion:*:manuals' separate-sections true
zstyle ':completion:*:processes' command 'ps -u "$USER" -o pid,tty,time,args'

# use /etc/hosts and known_hosts for hostname completion
typeset -g _ZSH_HOSTS_CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/zsh/hosts.cache"
typeset -gaU hosts

() {
  # Track readable inputs so removal invalidates the cache as well as edits.
  local inputs='# Inputs v3 '
  local newer=false
  local loaded_cache=false
  local source_file line field candidate tmp_hosts_cache
  local -a cached_lines known_hosts etc_hosts ssh_config

  for source_file in /etc/hosts /etc/ssh/ssh_known_hosts ~/.ssh/known_hosts ~/.ssh/config; do
    if [[ -r "$source_file" ]]; then
      inputs+=1
      if [[ "$source_file" -nt "$_ZSH_HOSTS_CACHE" ]]; then
        newer=true
      fi
    else
      inputs+=0
    fi
  done

  if [[ $newer == false && -f "$_ZSH_HOSTS_CACHE" &&
        -n ${_ZSH_HOSTS_CACHE}(#qNmh-24) ]]; then
    cached_lines=("${(@f)$(<"$_ZSH_HOSTS_CACHE")}")
    if [[ ${cached_lines[1]-} == "$inputs" ]]; then
      hosts=("${(@)cached_lines[2,-1]}")
      hosts=(${hosts:#})
      loaded_cache=true
    fi
  fi

  if [[ $loaded_cache == false ]]; then
    known_hosts=()
    for source_file in /etc/ssh/ssh_known_hosts ~/.ssh/known_hosts; do
      [[ -r "$source_file" ]] || continue
      for line in "${(@f)$(<"$source_file")}"; do
        line=${line##[[:blank:]]#}
        if [[ $line == '@cert-authority'[[:blank:]]* ]]; then
          line=${line##@cert-authority[[:blank:]]##}
        fi
        field=${line%%[[:blank:]]*}
        [[ -z $field || $field == [\|\#@]* ]] && continue
        for candidate in "${(@s:,:)field}"; do
          [[ $candidate == '!'* || $candidate == *[\*\?]* ]] && continue
          known_hosts+=("$candidate")
        done
      done
    done
    [ -r /etc/hosts ] && : ${(A)etc_hosts:=${(s: :)${(ps:\t:)${${(f)~~"$(</etc/hosts)"}%%\#*}##[:blank:]#[^[:blank:]]#}}} || etc_hosts=()
    ssh_config=()
    if [[ -r ~/.ssh/config ]] && command -v awk >/dev/null 2>&1; then
      ssh_config=("${(@f)$(awk '
        {
          sub(/#.*/, "")
          sub(/^[[:space:]]+/, "")
          if (tolower($0) ~ /^host([[:space:]]+|=)/) {
            sub(/^[^[:space:]=]+[[:space:]]*=*[[:space:]]*/, "")
            n = split($0, parts, /[[:space:]]+/)
            for (i = 1; i <= n; i++) {
              if (parts[i] != "" && parts[i] !~ /[*?!]/) print parts[i]
            }
          }
        }
      ' ~/.ssh/config)}")
      ssh_config=(${ssh_config:#})
    fi
    hosts=(
      "${known_hosts[@]}"
      "${etc_hosts[@]}"
      "${ssh_config[@]}"
      "${HOST:-}"
      localhost
    )
    hosts=(${hosts:#})

    if mkdir -p "${_ZSH_HOSTS_CACHE:h}" 2>/dev/null &&
       tmp_hosts_cache="$(mktemp "${_ZSH_HOSTS_CACHE}.XXXXXX" 2>/dev/null)"; then
      {
        print -r -- "$inputs"
        if (( ${#hosts} > 0 )); then
          print -rl -- "${hosts[@]}"
        fi
      } > "$tmp_hosts_cache" && mv "$tmp_hosts_cache" "$_ZSH_HOSTS_CACHE" || rm -f "$tmp_hosts_cache"
    fi
  fi
}
zstyle ':completion:*:hosts' hosts $hosts
