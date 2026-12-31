---
title: Shells
description: Change a shell prompt, share Bash and Zsh aliases, adjust PATH and completion, or customize Alacritty colors and tmux shortcuts.
---

# Shells

On Linux, both profiles share aliases and PATH setup across Bash and Zsh.
Each shell has its own prompt, completion, and key bindings. Start a fresh
shell after edits: both interactive startup files guard against being
loaded twice.

| Setting | Source |
|---|---|
| Shell prompt | [Bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/prompt.bash), [Zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/prompt.zsh) |
| Command directories on PATH | [config/shell/path.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/path.sh) |
| Bash and Zsh interactive startup | [bashrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bashrc), [zshrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zshrc) |
| Bash and Zsh login profiles | [bash_profile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bash_profile), [zprofile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zprofile) |
| Shared shell environment and pager defaults | [config/shell/profile.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/profile.sh) |
| Shared interactive startup helpers (history, virtualenvwrapper, FZF) | [config/shell/interactive.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/interactive.sh) |
| Shared commands and aliases | [config/shell/aliases.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/aliases.sh) |
| Desktop shortcut for VS Code Insiders | [config/shell/aliases-desktop.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/aliases-desktop.sh) |
| Zsh key bindings | [config/zsh/key-bindings.zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/key-bindings.zsh) |
| Bash and Zsh completion | [config/bash/completion.bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/completion.bash), [config/zsh/completion.zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/completion.zsh) |
| Zsh command helpers | [config/zsh/functions/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/zsh/functions/) |

Login shells load the shared environment setup, and interactive shells load the
shared aliases. Keep cross-shell behavior in `config/shell/` and shell-specific
tweaks in the corresponding Bash or Zsh startup file. PowerShell has its own
profile under [PowerShell configuration](windows-and-wsl.md#powershell-configuration).

Set `BAT_THEME` or `EZA_COLORS` before login to override the shared colors.
Both shells preserve even an explicitly empty value.

In Zsh, `ff pattern` picks a file and prints its path. Use `ff -e pattern`
to open it in your editor. With `fd` or `fdfind`, the search includes hidden
files but skips `.git` directories and still respects ignore files.

## Check which command runs

Both shells set up PATH before loading aliases. Keep that order if you
borrow the `ll` shortcut: it picks eza when available, then exa, then ls.
If the output differs between terminals, run these in each Bash or Zsh session:

```sh
alias ll
type -a eza
path
```

The alias shows what the shell chose **at startup**. The second command
shows what it can find **now**, including any alias or function named
`eza`. If you just installed eza but `ll` still uses ls or exa, open a
fresh shell and check again.

The shared `path` alias prints one command directory per line. If the
shells find different executables, compare the order. A copy in `~/.local/bin` can take
precedence over `/usr/bin/eza`. Run `/usr/bin/eza --version` if that file
exists to check the system copy without changing PATH.

## Prompts

To change the shell prompt, edit the
[Bash prompt](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/prompt.bash)
or [Zsh prompt](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/prompt.zsh).
The terminal controls the [font and color palette](#alacritty-and-tmux),
not the text that appears before each command.

To borrow the Bash prompt without installing dotfiles, review the prompt
file, then start a temporary shell from the checkout:

```sh
bash --noprofile --norc
source symlinks/config/bash/prompt.bash
```

Look for the checkout's branch beside the working directory. Type `exit`
to return to your usual prompt. No startup file needs to change.

Bash, Zsh, and PowerShell show the Git branch even before the first commit.
For a detached HEAD, they show an exact tag or `@<short-sha>`. Neither lookup
requires `git status`. The prompts show host and nested shell context only
when needed and turn the prompt sigil red after a failed command. Zsh and
PowerShell also show execution time for commands taking 5 seconds or longer.

## Alacritty and tmux

On the Arch desktop, edit `[font]` in
[alacritty.toml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/alacritty/alacritty.toml)
to change the text size. To try a lighter background, change `background`
under `[colors.primary]` from `"#1a1b26"` to `"#283457"`. Open a new window
to see the change. Restore the original value to undo it.

Both Linux profiles use [tmux.conf](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/tmux/tmux.conf)
in any terminal. Press Ctrl+B, release it, then press `v` to split the pane
side by side or `s` to stack panes. Ctrl+H/J/K/L moves between panes or,
inside Vim and Neovim, between editor splits. Press Ctrl+B, then `f` to
search windows across sessions by name or working directory with fzf.
Without fzf, the same shortcut opens the tmux session tree. Opening another window
doesn't reload shortcuts. To load reviewed edits in **all sessions on the
same server**, run `tmux source-file ~/.config/tmux/tmux.conf` inside tmux.

On Hyprland, tmux leaves the clock to the desktop bar. SSH and text console
clients keep the clock, even when attached to the same server.

### Copy from tmux to the desktop

Press Ctrl+B, then `[` to enter copy mode. Move to the start of the text,
press `v`, extend the selection with the arrow keys, then press `y`.
Paste into a text editor outside tmux to check that the selection reached
the desktop. Ctrl+B followed by `]` only tests the tmux paste buffer.

If you're borrowing the bindings, put
[clipboard.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/clipboard.sh)
at `~/.config/shell/clipboard.sh` too. If the tmux buffer works but desktop
paste doesn't, check that the environment used by the binding has
`WAYLAND_DISPLAY` and can find `wl-copy`, or has `DISPLAY` and can find
`xclip`. The helper can also use the
[Windows clipboard under WSL](windows-and-wsl.md#copy-and-paste-with-windows-apps).
The managed Bash and Zsh aliases `pbcopy` and `pbpaste` use the same helper.

## Environment and paging

The managed Bash login profile first loads `~/.bash_login`. If that file is
missing or unreadable, Bash loads `~/.profile` instead.

The shared profile supplies defaults for XDG directories, the editor, locale,
terminal, and pager. It keeps your existing editor, language, and XDG settings.

Managed application links always go under `~/.config`. If you set
`XDG_CONFIG_HOME` elsewhere, the shell warns you and both validation and link
installation fail. Unset the variable or point it at that directory first.

Explicit `WGETRC` and `INPUTRC` values are kept as-is. When unset, the profile
checks the XDG directory first and then the managed `~/.config` path, leaving
the variable unset if neither file exists so tools don't break on missing
paths. Other defaults, including pager colors, are applied on startup.

The shared path script puts user command directories first on PATH without
duplicating entries. It respects CARGO_HOME, GOBIN, and GOPATH. This shell
startup ordering is separate from the CLI's
[PATH task](../reference/path.md), which persists `~/.local/bin`
for the `dot` launcher. Bash and Zsh define the `dotfiles` alias only if
`command -v dot` resolves to `~/.local/bin/dot` at startup, not another
program such as Graphviz.

## Completion

In Zsh, pressing Tab once uses normal completion; pressing Tab again tries
approximate matching.

The [Completions task](../reference/completions.md) sets up Zsh and
PowerShell to ask the running CLI for commands and task names.

If PowerShell is installed, Bash and Zsh also offer completion for its
scripts. The [shell helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/pwsh-completion.sh)
starts PowerShell only when you press Tab on a `.ps1` script's arguments,
not when you open a terminal. The [PowerShell helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/powershell/complete-script.ps1)
asks PowerShell for suggestions and leaves file paths to your shell.

## Extracting archives

The Zsh [extract helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/functions/extract)
accepts one archive and selects its extraction tool by filename extension.
Both Arch profiles include unzip for ZIP files. Archives such as tarballs,
ZIPs, and RPMs unpack into the current directory and leave the archive intact.
For a single compressed file (gzip, bzip2, xz, Unix compress, or Zstandard), the
helper writes beside the input and **deletes the compressed file on success**.

In Zsh, use `--keep` to preserve a standalone compressed input, or `--destination DIR`
to create and extract into another directory without changing your shell's
working directory:

```sh
extract --keep notes.txt.gz
extract --keep --destination "unpacked files" source.tar.gz
extract --destination unpacked -- --archive.zip
```

Choosing a destination doesn't change whether the input is kept. For a
single file, the helper refuses to overwrite existing output and only puts
the result in place after decompression succeeds. Archives follow the
extraction tool's own overwrite rules. A destination directory isn't a
sandbox for untrusted archives.
