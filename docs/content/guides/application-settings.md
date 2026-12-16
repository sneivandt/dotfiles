---
title: Application settings
description: Borrow a Git alias without installing dotfiles, or customize your shell prompt, completion, Vim, Neovim, and VS Code through linked files.
---

# Application settings

You can borrow a single setting without adopting my whole setup. If you already
use dotfiles, [find the file](#find-a-common-change) and edit the linked
source directly.

## Try a Git alias without installing dotfiles

I use `git st` to see the current branch and a short list of changes. This
[alias](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases)
only needs Git. In any existing repository, try it for one command:

```sh
git -c "alias.st=status --short --branch" st
```

Look for a line starting with `##` followed by the branch name. On a clean
branch that may be the only line. Git forgets the temporary alias when the
command finishes.

To keep it, check whether you already have a shortcut with that name:

```sh
git config --show-origin --get-all alias.st
```

If Git prints a definition, keep it or choose a different name. If it finds
no definition (no output and exit code 1), save the alias **only in this
repository** and compare the result with the first command:

```sh
git config --local alias.st "status --short --branch"
git st
```

To undo just that addition, run `git config --local --unset alias.st`.
None of these steps changes your global Git settings or imports my identity
or [hook templates](#git-templates).

## Find a common change

- **Git and SSH:** [Git identity, defaults, aliases, and templates](#git);
  [SSH client defaults](https://github.com/sneivandt/dotfiles/blob/main/symlinks/ssh/config).
- **Shells:** [Bash and Zsh startup and completion](#shell-configuration),
  [command directories on PATH](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/path.sh),
  [Bash prompt](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/prompt.bash),
  [Zsh prompt](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/prompt.zsh),
  or the [PowerShell profile](windows-and-wsl.md#powershell-configuration).
- **Terminal and desktop:** [Alacritty](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/alacritty/alacritty.toml),
  [Windows Terminal](windows-and-wsl.md#windows-terminal), [tmux](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/tmux/tmux.conf),
  or [Arch desktop shortcuts, monitors, and bar](arch-desktop.md#where-to-customize).
- **Editors and coding agents:** [Visual Studio Code](#visual-studio-code),
  [Vim and Neovim](#vim-and-neovim), or [Agent configuration](agent-configuration.md).

## Make the change

On a managed machine, edit the source under
[symlinks/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/)
and reload the application. An existing link already points at your edits.
To install the application itself, see [Package management](package-management.md).

To link a **new file or destination**, declare it in
[conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml)
and preview the link task:

```sh
dotfiles update --only symlinks --dry-run
```

If the destination holds a file, directory, or unrelated link, dotfiles
reports a conflict. [Back it up](getting-started.md#back-up-and-restore-a-file),
move only that destination aside, and preview again. Apply without `--dry-run`
once the plan shows the link you intended. For a private identity or a
different source on one machine, see
[Replace an application file](private-overlays.md#replace-an-application-file).
An overlay selects a whole source, not individual lines, and changing the
declaration alone does not retarget an installed link.

## Git

Shared Git identity and defaults live in
[config/git/config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config),
and aliases live in
[config/git/aliases](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases).
Review the configured identity before applying. Note that the shared config
rewrites GitHub HTTPS push URLs to SSH, so pushing requires your own SSH
authentication. Because these settings apply across all repositories on the
machine, follow the
[overlay file example](private-overlays.md#replace-an-application-file) if you
need a separate work identity or custom defaults.

If you want dotfiles to set individual global Git keys directly, declare them
in [conf/git-config.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/git-config.toml)
(see [Git config](../reference/git-config.md#configuration)
for platform rules). Avoid setting
conflicting values in the linked config and the global settings file.

| Shortcut | Purpose |
|---|---|
| `git st` | Show concise status and branch information |
| `git dis` | Review staged changes |
| `git lo` | Show a compact commit graph |
| `git gr <pattern>` | Search tracked content |

Run `git alias` to see the complete list. If a setting behaves unexpectedly,
run `git config --show-origin --get <key>` inside the affected repository to
see whether an included file or repository-local value is overriding the shared
default.

To clean up local branches merged into the current commit, run
`git delete-merged`. It uses Git's safe branch deletion, leaves tags alone,
and protects the default branch of origin (if known), main, master, dev,
develop, and any branch checked out in a worktree.

On Windows, the base profile leaves Git's editor choice to your environment.
The desktop profile links `config/git/windows-desktop` to select VS Code
Insiders. Switching back to base leaves that link in place. Remove it
separately if you no longer want it.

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

## Shell configuration

| Setting | Source |
|---|---|
| Bash and Zsh interactive startup | [bashrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bashrc), [zshrc](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zshrc) |
| Bash and Zsh login profiles | [bash_profile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/bash_profile), [zprofile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zprofile) |
| Shared shell environment and pager defaults | [config/shell/profile.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/profile.sh) |
| Shared interactive startup helpers (history, virtualenvwrapper, FZF) | [config/shell/interactive.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/interactive.sh) |
| Shared commands and aliases | [config/shell/aliases.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/aliases.sh) |
| Bash and Zsh completion | [config/bash/completion.bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/completion.bash), [config/zsh/completion.zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/completion.zsh) |
| Zsh command helpers | [config/zsh/functions/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/zsh/functions/) |

### Prompts and tmux

Login shells load the shared environment setup, and interactive shells load the
shared aliases. Keep cross-shell behavior in `config/shell/` and shell-specific
tweaks in the corresponding Bash or Zsh startup file. PowerShell has its own
profile under [PowerShell configuration](windows-and-wsl.md#powershell-configuration).

Bash, Zsh, and PowerShell show the Git branch even before the first commit.
For a detached HEAD, they show an exact tag or `@<short-sha>`. Neither lookup
requires `git status`. The prompts show host and nested shell context only
when needed and turn the prompt sigil red after a failed command. Zsh and
PowerShell also show execution time for commands taking 5 seconds or longer.

In tmux, press the prefix key, then f to switch sessions or windows. The
switcher uses fzf if installed and the built-in tree otherwise. The session
badge lights up while tmux waits for the next key. Zoomed windows show `[Z]`.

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
for the dotfiles launcher.

### Completion

In Zsh, pressing Tab once uses normal completion; pressing Tab again tries
approximate matching.

The [Completions task](../reference/completions.md) sets up Zsh and
PowerShell to ask the running CLI for dotfiles commands and task names.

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

Use `--keep` to preserve a standalone compressed input, or `--destination DIR`
to create and extract into another directory without changing your shell's
working directory:

```zsh
extract --keep notes.txt.gz
extract --keep --destination "unpacked files" source.tar.gz
extract --destination unpacked -- --archive.zip
```

Choosing a destination doesn't change whether the input is kept. For a
single file, the helper refuses to overwrite existing output and only puts
the result in place after decompression succeeds. Archives follow the
extraction tool's own overwrite rules. A destination directory isn't a
sandbox for untrusted archives.

## Visual Studio Code

The desktop profile installs VS Code Insiders on Arch and Windows and links
shared settings into both stable and Insiders user directories (even if only
one edition is installed). Edit
[settings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/settings.json)
and
[keybindings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/keybindings.json)
to adjust the Tokyo Night theme, Source Code Pro font, word wrapping, save on
focus change, and default terminal (Zsh on Linux, PowerShell on Windows).
Editor and extension updates stay manual, and changing settings inside the VS
Code UI writes back through the symlink, so review `git diff` afterward.

These paths are relative to your home directory. The base profile omits them:

- Linux: `.config/Code/User/` and `.config/Code - Insiders/User/`
- Windows: `AppData/Roaming/Code/User/` and `AppData/Roaming/Code - Insiders/User/`
- Linux remote servers: `.vscode-server/data/Machine/settings.json` and
  `.vscode-server-insiders/data/Machine/settings.json`

Remote server paths receive `settings.json` only. Run dotfiles inside each host
home that owns those directories: configuring Windows does not configure WSL or
a remote Linux box, and workspace settings can still override user settings.

### Extensions

Declare Marketplace extension IDs in `conf/vscode-extensions.toml` using the
[VS Code extensions task](../reference/vs-code-extensions.md), which covers the
declaration format, editor CLI preference, previews, and first-login behavior.
For a fresh setup, run a normal update so package prerequisites are already in
place.

The list installs missing extensions without pinning versions or uninstalling
removed IDs; use VS Code's Extensions view for upgrades and removals, or add
personal IDs in a private overlay.

On Arch, the managed Insiders launcher and URL handler store credentials in
GNOME libsecret (see
[GNOME Keyring stays locked](troubleshooting.md#gnome-keyring-stays-locked) if
sign-in fails). During chroot provisioning, extension installation is deferred
to the first graphical login when the first-login user service is enabled.

If extension installation fails, inspect
`dotfiles log --id <run-id> --task vscode --verbose` and check the
selected CLI, profile, home path, symlink targets, and workspace overrides
before reinstalling anything. Coding-agent preferences and skills are managed
separately in [Agent configuration](agent-configuration.md).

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
| [lazy-config.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lazy-config.lua) | Plugin declarations, configuration, and lazy.nvim options |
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

To configure AI coding agents next, continue to
[Agent configuration](agent-configuration.md).
