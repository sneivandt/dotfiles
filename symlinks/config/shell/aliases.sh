#!/bin/sh

alias ..="cd .."
alias ...="cd ../.."
alias ....="cd ../../.."
alias .....="cd ../../../.."
alias ......="cd ../../../../.."

alias cls="clear"

alias df="df -h -T"

# Keep an older launcher usable until dot is installed, even with Graphviz on PATH.
if [ "$(command -v dot)" = "$HOME/.local/bin/dot" ]; then
  alias dotfiles="dot"
fi

alias du1="du -h --max-depth=1"

alias g="git"

alias grep="grep --color=auto"

alias l="ls -h --color=auto"
alias ls="ls -h --color=auto"
alias la="ls -A"
alias ll="ls -l"

alias md="mkdir -p"

alias path='printf "%s\n" "$PATH" | tr -s ":" "\n"'

alias pwsh="pwsh -nologo"

alias sudo="sudo "

alias diff="diff --color=auto"
alias ip="ip -c"

# Modern replacements
if command -v eza >/dev/null 2>&1; then
  alias l="eza"
  alias ls="eza"
  alias ll="eza -l --group-directories-first"
  alias la="eza -la --group-directories-first"
  alias tree="eza --tree"
elif command -v exa >/dev/null 2>&1; then
  alias l="exa"
  alias ls="exa"
  alias ll="exa -l"
  alias la="exa -la"
fi

if ! command -v bat >/dev/null 2>&1 && command -v batcat >/dev/null 2>&1; then
  alias bat="batcat"
fi

if command -v nvim >/dev/null 2>&1; then
  alias vi="nvim"
elif command -v vim >/dev/null 2>&1; then
  alias vi="vim"
fi

if command -v tldr >/dev/null 2>&1; then
  # Deliberately not "help": that would shadow the bash builtin.
  alias tl="tldr"
fi

if [ -r "$HOME/.config/shell/clipboard.sh" ]; then
  alias clip='sh "$HOME/.config/shell/clipboard.sh" copy'
  alias pbcopy='sh "$HOME/.config/shell/clipboard.sh" copy'
  alias pbpaste='sh "$HOME/.config/shell/clipboard.sh" paste'
fi

# AI CLI aliases
if command -v codex >/dev/null 2>&1; then
  alias ai="codex"
fi
