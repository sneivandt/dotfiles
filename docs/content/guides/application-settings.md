---
title: Application settings
description: Customize Git, shell prompts and completion, Vim, Neovim, and VS Code through tracked symlink sources.
---

# Application settings

Shells, Git, Vim, Neovim, tmux, Alacritty, and VS Code are configured as plain
tracked files under
[symlinks/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/). You can
browse or borrow any file directly from the repository; on a managed machine,
each file is live-linked into your home directory so editing the tracked source
exposes changes immediately (though an application may still need to reload or
restart), without running `dotfiles update` again. To install the applications
themselves, see [Package management](package-management.md).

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
(see [Global Git settings](../reference/global-git-settings.md#configuration)
for platform rules). Avoid setting
conflicting values in both the linked config and `git-config.toml`.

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

`git delete-merged` uses `git branch -d` on local branches merged into `HEAD`.
It skips branches checked out in any worktree, the branch named by
`origin/HEAD` when present, and the names `main`, `master`, `dev`, and
`develop`. Tags are not candidates.

On Windows, the `base` profile leaves Git's editor choice to your environment,
while `desktop` adds `config/git/windows-desktop` to select VS Code Insiders.
Switching back to `base` leaves an already-installed desktop link in place, so
remove that link deliberately if you no longer want it.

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
prunes local branches merged into `origin/HEAD` using `git branch -d`. It
preserves the current branch, the default branch, `main`, `master`, `dev`,
`develop`, and any branch checked out in a worktree. It never touches remote
branches and skips silently if `origin/HEAD` is absent or after an amend.
Both manual and automatic cleanup stop before deleting any branches if Git
reports an error reading `origin/HEAD` or listing branches or worktrees.

The [push-protection hook](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/pre-push)
guards `main`, `master`, `develop`, and the push remote's default branch. You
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
| Shared interactive helpers (`mkcd`, `up`, `path`, `bak`, `backup`) | [config/shell/interactive.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/interactive.sh) |
| Shared commands and aliases | [config/shell/aliases.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/aliases.sh) |
| Bash and Zsh completion | [config/bash/completion.bash](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/bash/completion.bash), [config/zsh/completion.zsh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/completion.zsh) |
| Zsh command helpers | [config/zsh/functions/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/zsh/functions/) |

### Environment and paging

Login shells load the shared environment setup, and interactive shells load the
shared aliases. Keep cross-shell behavior in `config/shell/` and shell-specific
tweaks in the corresponding Bash or Zsh startup file. PowerShell has its own
profile under [PowerShell configuration](windows-and-wsl.md#powershell-configuration).

The Bash, Zsh, and PowerShell prompts stay minimal: they show host and nested
shell context only when needed, resolve the current Git branch or detached ref
(exact tag or `@<short-sha>`) without running `git status`, highlight the prompt
sigil red after a failed command, and (in Zsh and PowerShell) append execution
time for commands taking 5 seconds or longer. In tmux, `prefix + f` opens a
fuzzy session/window switcher popup when `fzf` is installed (falling back to
`choose-tree`), the session badge highlights while prefix is armed, and zoomed
windows display `[Z]`.

To preserve any login setup you had before installing dotfiles, the managed
`~/.bash_profile` sources `~/.bash_login` first (falling back to `~/.profile`
if `~/.bash_login` is absent or unreadable).

`config/shell/profile.sh` provides defaults for XDG directories, editor,
locale, terminal settings, and `less`, while keeping any existing `EDITOR`,
`VISUAL`, `LANG`, and XDG values intact. Managed `.config` symlinks always
target `~/.config`, so setting `XDG_CONFIG_HOME` elsewhere triggers a shell
warning and fails `dotfiles check` and symlink installation; unset it or point
it at `~/.config` before applying.

Explicit `WGETRC` and `INPUTRC` values are kept as-is. When unset, the profile
checks the XDG directory first and then the managed `~/.config` path, leaving
the variable unset if neither file exists so tools don't break on missing
paths. Other defaults, including pager colors, are applied on startup.

`config/shell/path.sh` prepends user command directories to `PATH` without
duplicating entries, honoring `CARGO_HOME`, `GOBIN`, and `GOPATH`. This shell
startup ordering is separate from the CLI's
[Shell PATH task](../reference/shell-path.md), which persists `~/.local/bin`
for the dotfiles launcher.

### Completion

In Zsh, pressing Tab once uses normal completion; pressing Tab again tries
approximate matching.

Tab completion for `dotfiles` itself is generated by the
[Shell completions task](../reference/shell-completions.md) directly from the
running CLI rather than maintained by hand.

When `pwsh` is installed, Bash and Zsh lazily register completion for `pwsh`
and `.ps1` scripts via PowerShell's `TabExpansion2`
([config/powershell/complete-script.ps1](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/powershell/complete-script.ps1),
[config/shell/pwsh-completion.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/pwsh-completion.sh)).
`pwsh` is not started during shell startup or non-PowerShell completions; it
only runs when pressing Tab on a `.ps1` script's arguments, and delegates
filesystem path parameters back to native shell file completion.

### Extracting archives

The Zsh [extract helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/zsh/functions/extract)
accepts one archive and selects its extraction tool by filename extension.
Archive containers such as `.tar.gz`, `.zip`, and `.rpm` extract into the
current directory and keep the archive. Standalone `.gz`, `.bz2`, `.xz`,
`.Z`, and `.zst` files decompress beside the input and remove it on success.

Use `--keep` to preserve a standalone compressed input, or `--destination DIR`
to create and extract into another directory without changing your shell's
working directory:

```zsh
extract --keep notes.txt.gz
extract --keep --destination "unpacked files" source.tar.gz
extract --destination unpacked -- --archive.zip
```

`--keep` also works with containers, which already retain their input.
Without `--keep`, standalone files still remove their compressed input after
successful extraction into a destination. With either option, standalone
output is published only after decompression succeeds and refuses existing
output paths. Container extraction retains the selected tool's own overwrite
behavior; a destination directory is not a sandbox for untrusted archives.

## Visual Studio Code

The `desktop` profile installs VS Code Insiders on Arch and Windows and links
shared settings into both stable and Insiders user directories (even if only
one edition is installed). Edit
[settings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/settings.json)
and
[keybindings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/keybindings.json)
to adjust the Tokyo Night theme, Source Code Pro font, word wrapping, save on
focus change, and default terminal (Zsh on Linux, PowerShell on Windows).
Editor and extension updates stay manual, and changing settings inside the VS
Code UI writes back through the symlink, so review `git diff` afterward.

Under the `desktop` profile, dotfiles links these paths beneath your home
directory (`base` omits them):

- Linux: `.config/Code/User/` and `.config/Code - Insiders/User/`
- Windows: `AppData/Roaming/Code/User/` and `AppData/Roaming/Code - Insiders/User/`
- Remote servers: `.vscode-server/data/Machine/settings.json` and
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
`dotfiles log --id <run-id> --task vscode-extensions --verbose` and check the
selected CLI, profile, home path, symlink targets, and workspace overrides
before reinstalling anything. Coding-agent preferences and skills are managed
separately in [Agent configuration](agent-configuration.md).

## Vim and Neovim

On Linux, `symlinks/vim/` is linked to both `~/.vim` and `~/.config/nvim`
across both `base` and `desktop` profiles. Plain Vim uses the shared settings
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
(spell checking), and `,v` (open configuration). Neovim adds Ctrl-P (file
search), `,/` (ripgrep search), Ctrl-E (file tree), `,b` (buffers), and `,t`
(terminal). Inside a Neovim terminal, Escape leaves input mode and Alt+Escape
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

Run `:TSInstallConfigured` to install missing Tree-sitter parsers, wait for the
background install to finish, and reopen the file. Files whose parser is not
installed yet (or cannot start) fall back silently to Neovim's built-in syntax
and indentation. Regular startup does not download parsers, though `:TSUpdate`
refreshes installed parsers during plugin updates.

Use `:Lazy` to inspect plugin status and errors, `:Lazy update` to bump
revisions, and `:Lazy sync` to install missing plugins and prune unused ones.
Review `git diff` afterward since updates can modify `lazy-lock.json`. Keep
plugin-only configuration on the Neovim path so plain Vim continues to start
cleanly on its own. Neovim 0.11+ configures built-in completion
(`menuone,noselect,fuzzy`) and registers native LSP configurations
(`rust-analyzer` with Clippy, `gopls`, `lua-language-server`, `ruff`,
`basedpyright`, `qmlls`, `bash-language-server`, `taplo`,
`vscode-json-language-server`, `yaml-language-server`, and
`typescript-language-server`) for whichever language servers are already on
`PATH`. On attach, it binds `gd` (go to definition), `,lf` (format), `,d`
(diagnostic float), and `,q` (buffer diagnostic list) alongside Neovim's
built-in `gr*` mappings, enables native LSP completion (`Ctrl-Space` and
auto-trigger) when supported, and binds `,lh` to toggle inlay hints when the
server supports them. Neovim 0.12+ adds proximity ranking plus `,u` for the
built-in undo tree.

When a plugin errors out, check `:messages`, `:Lazy`, the failing Git command,
and the plugin's locked revision rather than wiping the entire plugin tree. If
a single plugin directory is corrupted, close Neovim and move only that
directory aside under your data path before retrying.

If you change bootstrap or plugin-loading behavior, keep the separate Vim and
Neovim entrypoints intact, touch the bootstrap pin or lockfile only when
intended, and verify startup with the isolated
[application configuration tests](../development/testing.md#application-configuration)
instead of your live home directory.

To configure AI coding agents next, continue to
[Agent configuration](agent-configuration.md).
