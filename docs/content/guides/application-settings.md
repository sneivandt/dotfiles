---
title: Application settings
description: Find the files behind shell prompts, terminal shortcuts, Git defaults, and editor settings. See which apps share a file and how to check your changes.
---

# Application settings

Most of my applications read their settings through links into this checkout.
Bash and Zsh share aliases but have separate prompts. Vim and Neovim share
key mappings, and both editions of VS Code use the same preferences.

## Find a common change

| What do you want to change? | Where to look |
|---|---|
| Shell prompt | [Bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/prompt.bash), [Zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/prompt.zsh), [PowerShell](windows-and-wsl.md#powershell-configuration) |
| Aliases, PATH, history, or Tab completion | [Shell configuration](#shell-configuration) |
| Terminal colors, fonts, or pane shortcuts | [Alacritty and tmux](#alacritty-and-tmux), [Windows Terminal](windows-and-wsl.md#windows-terminal) |
| Editor preferences, shortcuts, or plugins | [Visual Studio Code](#visual-studio-code), [Vim and Neovim](#vim-and-neovim) |
| Commit identity, Git shortcuts, or hooks | [Git](#git), [Git templates](#git-templates) |
| SSH host defaults | [SSH client settings](https://github.com/sneivandt/dotfiles/blob/main/symlinks/ssh/config) |
| Copilot or Codex preferences and skills | [Agent configuration](agent-configuration.md) |
| Window shortcuts, monitors, or the bar | [Arch desktop](arch-desktop.md#where-to-customize) |

## Make the change

**Borrowing a setting?** Copy just the part you want into your own config.
For example, you can use the Alacritty color palette without changing your
font or keyboard shortcuts. You don't need the dotfiles CLI.

**Already using dotfiles?** Check which file the application reads before
editing. For example, to change the `ll` shortcut in Bash and Zsh, run
this on Linux with a saved profile:

```sh
dot why .config/shell/aliases.sh
```

If the result says `Up: already linked`, edit the file on the Source
line. It may be in a private overlay. Open a new Bash or Zsh session and
run `type ll` to check which listing command the alias uses. No update is
needed. Editing through a home link changes the source too, so review
`git diff` there before committing.

To link a **new file or destination**, declare it in
[conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml)
and preview **all active links**:

```sh
dot -n -o symlinks
```

If the destination holds a file, directory, or unrelated link, dotfiles
reports a conflict. [Back it up](getting-started.md#back-up-and-restore-a-file),
move only that destination aside, and preview again. Apply without `-n`
once the plan shows the link you intended. For a private identity or a
different source on one machine, see
[Replace an application file](private-overlays.md#replace-an-application-file).
An overlay selects a whole source, not individual lines, and changing the
declaration alone does not retarget an installed link. Installing the app
itself is a separate step in [Package management](package-management.md).

## Shell configuration

On Linux, both profiles load the same interactive helpers in Bash and Zsh.
For example, `ll` uses eza when available, then exa, then ls. The `path`
alias prints one command directory per line. Start a fresh shell after
edits: both startup files guard against being loaded twice.

| Setting | Source |
|---|---|
| Shell prompt | [Bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/prompt.bash), [Zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/prompt.zsh) |
| Command directories on PATH | [config/shell/path.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/path.sh) |
| Bash and Zsh interactive startup | [bashrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bashrc), [zshrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zshrc) |
| Bash and Zsh login profiles | [bash_profile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bash_profile), [zprofile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zprofile) |
| Shared shell environment and pager defaults | [config/shell/profile.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/profile.sh) |
| Shared interactive startup helpers (history, virtualenvwrapper, FZF) | [config/shell/interactive.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/interactive.sh) |
| Shared commands and aliases | [config/shell/aliases.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/aliases.sh) |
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

### Prompts

Bash, Zsh, and PowerShell show the Git branch even before the first commit.
For a detached HEAD, they show an exact tag or `@<short-sha>`. Neither lookup
requires `git status`. The prompts show host and nested shell context only
when needed and turn the prompt sigil red after a failed command. Zsh and
PowerShell also show execution time for commands taking 5 seconds or longer.

### Environment and paging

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
for the `dot` launcher. Bash and Zsh also accept `dotfiles` as an alias.

### Completion

In Zsh, pressing Tab once uses normal completion; pressing Tab again tries
approximate matching.

The [Completions task](../reference/completions.md) sets up Zsh and
PowerShell to ask the running CLI for commands and task names.

If PowerShell is installed, Bash and Zsh also offer completion for its
scripts. The [shell helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/pwsh-completion.sh)
starts PowerShell only when you press Tab on a `.ps1` script's arguments,
not when you open a terminal. The [PowerShell helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/powershell/complete-script.ps1)
asks PowerShell for suggestions and leaves file paths to your shell.

### Extracting archives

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

## Alacritty and tmux

On the Arch desktop, [Alacritty](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/alacritty/alacritty.toml)
controls the font, colors, and scrollback. Change `size` under `[font]` to
resize the text. Shift+Home and Shift+End jump to the top and bottom of the
scrollback. Ctrl+Backspace deletes a word at the shell prompt instead of
moving to the pane on the left in tmux.

Both Linux profiles share the [tmux configuration](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/tmux/tmux.conf).
Press Ctrl+B, release it, then press one of these keys. The session name
turns yellow while tmux waits for the second key.

| Key | Action |
|---|---|
| `n` | Open a window in the current directory |
| `s` / `v` | Split into rows / columns in the current directory |
| `f` | Switch sessions or windows with fzf, or the built-in tree if fzf is missing |
| `z` | Toggle pane zoom. A zoomed window shows `[Z]`. |

To move between panes, use Ctrl+H/J/K/L without the prefix. In Vim or
Neovim, tmux passes those keys to the editor.

## Visual Studio Code

The desktop profile installs VS Code Insiders on Arch and Windows and links
shared settings into both stable and Insiders user directories. Changing a
preference in one edition can affect the other. Extensions, by contrast,
[install into one edition](#extensions).

- [settings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/settings.json)
  sets the Tokyo Night theme, Source Code Pro font, word wrap, save on focus
  change, and default terminal (Zsh on Linux, PowerShell on Windows).
- [keybindings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/keybindings.json)
  removes several default Ctrl+R bindings, including Open Recent.

Editor and extension updates are manual. Changes in the settings UI can
write through the link, so review `git diff` afterward.

These paths are relative to your home directory. The base profile omits them:

- Linux: `.config/Code/User/` and `.config/Code - Insiders/User/`
- Windows: `AppData/Roaming/Code/User/` and `AppData/Roaming/Code - Insiders/User/`
- Linux remote servers: `.vscode-server/data/Machine/settings.json` and
  `.vscode-server-insiders/data/Machine/settings.json`

Remote server paths receive `settings.json` only. Run dotfiles inside each host
home that owns those directories: configuring Windows does not configure WSL or
a remote Linux box, and workspace settings can still override user settings.

### Extensions

Add Marketplace IDs to [conf/vscode-extensions.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/vscode-extensions.toml).
The [VS Code extensions task](../reference/vs-code-extensions.md) prefers
Insiders when both command-line tools are available. If an extension seems
to be missing, check the selected edition before reinstalling:

```sh
dot -n -o vscode -v
```

The list installs missing extensions without pinning versions or uninstalling
removed IDs; use VS Code's Extensions view for upgrades and removals, or add
personal IDs in a private overlay.

On Arch, the managed Insiders launcher and URL handler store credentials in
GNOME libsecret (see
[GNOME Keyring stays locked](troubleshooting.md#gnome-keyring-stays-locked) if
sign-in fails). During chroot provisioning, extension installation is deferred
to the first graphical login when the first-login user service is enabled.

If installation fails, set `run_id` to the [failed run ID](troubleshooting.md#read-the-failed-run)
and run `dot log --id "$run_id" --task vscode -v`.

## Vim and Neovim

On Linux, both profiles link `~/.vim` and `~/.config/nvim` to the same
[Vim directory](https://github.com/sneivandt/dotfiles/tree/main/symlinks/vim).
Plain Vim uses the shared settings
with no third-party plugins, while Neovim loads lazy.nvim plugins. Because
those directories link directly into the checkout, edits and plugin lockfile
updates appear in `git diff`.

| Source | Change here |
|---|---|
| [vimrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/vimrc) | Shared behavior and mappings |
| [init.vim](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/init.vim) | Neovim entry point |
| [nvimrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/nvimrc) | Neovim mappings and terminal behavior |
| [lsp.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lsp.lua) | Native Neovim 0.11+ LSP server setup and diagnostics |
| [lazy-bootstrap.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lazy-bootstrap.lua) | Plugin-manager installation, recovery, and bootstrap pin |
| [lazy-config.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lazy-config.lua) | Plugin settings and mappings, including FZF, Dispatch, and vim-go, plus lazy.nvim options |
| [lazy-lock.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lazy-lock.json) | Recorded plugin revisions |

The leader key is comma. Shared mappings include `,w` (toggle wrapping), `,k`
(spell checking), and `,v` (open configuration). In Insert mode, Ctrl-V pastes
without reindenting the text. With ripgrep installed, `,g` searches hidden files
but skips `.git` directories even in nested repositories.

Neovim adds Ctrl-P (file search), `,/` (ripgrep search), Ctrl-E (file tree),
`,b` (buffers), and `,t` (terminal). Inside a Neovim terminal, Escape leaves
input mode and Alt+Escape
jumps back to the previous window. Check the source files for the complete list
of remapped navigation and search keys.

### First launch and plugins

Launching Neovim for the first time clones the pinned lazy.nvim plugin manager
and installs missing plugins. That requires Git and network access, so starting
Neovim is **not a read-only check**. Existing installs are never reset on
startup; run `:echo stdpath('data')` to see where `lazy/lazy.nvim` lives.

<details>
<summary>Bootstrap staging and lock recovery</summary>

Fresh installs clone and check out into a private sibling directory before
moving into place. If an earlier bootstrap left a manager missing its runtime
files, startup moves it aside as `lazy.nvim.bootstrap-*.interrupted` and
installs cleanly; inspect any backup before deleting it.

Concurrent startups may clone in parallel, with only one publishing the final
directory. An interrupted clone can leave an unused `lazy.nvim.bootstrap-*`
staging directory. Publication locks record their owning PID atomically and
recover once that process exits; if startup cannot acquire the lock, wait for
the other Neovim process to exit and retry. Abandoned staging directories can
be removed once no Neovim process is using that data path.

</details>

| Neovim command | What it does |
|---|---|
| `:Lazy` | Inspect plugin status and errors |
| `:Lazy update` | Update plugin revisions |
| `:Lazy sync` | Install missing plugins, update, and prune unused plugins |
| `:TSInstallConfigured` | Install missing Tree-sitter parsers |
| `:TSUpdate` | Refresh installed parsers |

Wait for parser installation to finish, then reopen the file. Regular
startup doesn't download parsers. If a parser is missing or fails to start,
Neovim falls back to built-in syntax and indentation. Review `git diff`
after plugin updates because they can change `lazy-lock.json`.

### Language servers and completion

Neovim 0.11+ enables language servers only when their executables are on
PATH. Check [lsp.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lsp.lua)
for the exact commands, file types, and project markers. For example, Python
uses Ruff and Basedpyright, while Rust uses rust-analyzer
with Clippy. Installing a Tree-sitter parser doesn't install a language server.

Once a server attaches, use these shortcuts alongside Neovim's `gr*` mappings:

| Key | Action |
|---|---|
| `gd` | Go to definition |
| `,lf` | Format the buffer |
| `,d` / `,q` | Show diagnostics in a popup / list for the buffer |
| Ctrl + Space | Request completion (also triggered automatically when supported) |
| `,lh` | Toggle inlay hints when supported |

Completion uses `menuone,noselect,fuzzy`. Neovim 0.12+ adds proximity
ranking and `,u` for the built-in undo tree.

### Troubleshoot or update a plugin

When a plugin errors out, check `:messages`, `:Lazy`, the failing Git command,
and the plugin's locked revision rather than wiping the entire plugin tree. If
a single plugin directory is corrupted, close Neovim and move only that
directory aside under your data path before retrying.

When updating lazy.nvim, set `lazy_commit` in `lua/lazy-bootstrap.lua` and the
`lazy.nvim` entry in `lazy-lock.json` to the same commit. Check the diff for
unintended changes to other plugins. Verify both Vim and Neovim startup with
the [isolated application tests](../development/testing.md#application-configuration).

## Git

The [shared Git config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config)
contains my name and email, rebases on pull, and rewrites GitHub HTTPS push
URLs to SSH. A clone over HTTPS can therefore succeed even if you haven't
set up SSH for pushing. Review the [hook templates](#git-templates) and
[replace the identity](private-overlays.md#replace-an-application-file)
before adopting the file.

To check your configured identity, run these in the repository where
you intend to commit:

```sh
git config --show-origin --get user.name
git config --show-origin --get user.email
```

Check both the values and their source. A repository-local setting can
override a shared default. The [Git config task](../reference/git-config.md)
writes individual global keys separately from the linked file. On Windows,
the desktop profile also [sets the editor](windows-and-wsl.md#git-editor).

### Try a Git alias without installing dotfiles

To borrow a Git alias from the
[shortcuts file](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases),
try it for one command in any repository:

```sh
git -c "alias.st=status --short --branch" st
```

The first line shows the branch, followed by any changes. Git forgets the
alias when the command finishes. To keep it, add `st = status --short --branch`
under `[alias]` in your own Git config after checking for an existing `st`.

| Shortcut | Purpose |
|---|---|
| `git st` | Show concise status and branch information |
| `git dis` | Review staged changes |
| `git lo` | Show a compact commit graph |
| `git gr "$pattern"` | Search tracked content for the given pattern |

With the full aliases file loaded, run `git alias` to see the complete list.
If you copy `git lo`, take the `compact` format from the `[pretty]` section too.

### Branch cleanup

To clean up local branches merged into the current commit, run
`git delete-merged`. It uses Git's safe branch deletion, leaves tags alone,
and protects the default branch of origin (if known), main, master, dev,
develop, and any branch checked out in a worktree.

### Git templates

The shared Git config points `init.templateDir` at
[symlinks/config/git/templates/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/git/templates/).
Whenever you initialize or clone a repository, Git copies those hook
entrypoints while their helper scripts resolve from the managed directory at
runtime. These personal templates are separate from this repository's
[repository hooks](../development/contributing.md#git-hooks). Existing clones
only pick up new template entrypoints if you install them explicitly without
overwriting repository-specific hooks.

**The templates can automatically delete local branches.** After a merge or
rebase, [branch cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/clean-merged-branches)
uses `git branch -d` on branches merged into the default branch of origin,
not necessarily your current branch. It protects the same names and worktrees
as manual cleanup, including the current branch. It never changes remote
branches and silently skips cleanup after an amend or if `origin/HEAD` is absent.

Both cleanup methods stop before deleting anything if Git reports an error
reading the default branch or listing branches or worktrees.

The [push-protection hook](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/pre-push)
guards main, master, develop, and the push remote's default branch. You
can protect extra branch names with repository-local `dotfiles.protectedBranch`
entries. GitHub remotes whose URL owner matches `github.user` (or fallback
`github.username`) are exempt based on that local name check rather than a live
GitHub permission lookup. When fetch and push URLs differ, the hook inspects
the push remote directly instead of trusting the fetch remote's cached default
branch, and it blocks the push if Git cannot read the destination or protection
settings.
