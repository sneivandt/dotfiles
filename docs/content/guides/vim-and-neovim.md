---
title: Vim and Neovim
description: Find shared editor mappings, set up plugins on first launch, configure language servers, and troubleshoot completion and plugin updates.
---

# Vim and Neovim

On Linux, both profiles link `~/.vim` and `~/.config/nvim` to the same
[Vim directory](https://github.com/sneivandt/dotfiles/tree/main/symlinks/vim).
Plain Vim uses the shared settings without third-party plugins, while
Neovim adds plugins through lazy.nvim. Because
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

If you're borrowing the Neovim setup, `init.vim` alone isn't enough. It
loads `~/.vim/vimrc` first, then `~/.vim/nvimrc`. Keep both paths available
or adapt them to your layout. Restart the editor after changing startup files.

For a single shortcut, copy its mapping from `vimrc` and keep your own
leader key. This setup uses comma for `<leader>`, so `,w` toggles wrapping, `,k`
toggles spell checking, and `,v` opens the startup file named by `$MYVIMRC`
(`init.vim` in Neovim). With ripgrep installed, `,g` searches hidden files
but skips `.git` directories even in nested repositories. You can search
for a flag like `--help` without ripgrep treating it as an option.

Neovim adds Ctrl-P (file search), `,/` (ripgrep search), Ctrl-E (file tree),
`,b` (buffers), and `,t` (terminal). Inside a Neovim terminal, Escape leaves
input mode and Alt+Escape
jumps back to the previous window. Check the source files for the complete list
of remapped navigation and search keys.

## Copy and paste with other applications

Ordinary yanks stay in the editor. To copy to the system clipboard, select
text in Visual mode and press Ctrl-C. Press Ctrl-V in Insert mode to paste
without reindenting, or on the command line to paste into a command.
In Normal mode, Ctrl-V still starts a rectangular selection.

These mappings use the `+` register. If copying works inside the editor but
not in other applications, check `:echo has('clipboard')` in Vim (look for
`1`) or run `:checkhealth vim.provider` in Neovim to check for a clipboard
tool.

## Trace a shortcut

If `,w` doesn't toggle wrapping, run `:verbose nmap ,w` in the affected
buffer. The mapping should point to `:set wrap!`, and the **Last set from**
line tells you which file defined it. A buffer-local mapping can take
precedence over the shared one, so compare the result in another file type
before editing the shared configuration.

To check the effect, run `:set wrap?` before and after pressing `,w` in
Normal mode. The result alternates between `wrap` and `nowrap`. This changes
how the window displays long lines, not the contents of the file.

## First launch and plugins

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

## Language servers and completion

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

### Rust files have highlighting but no completion

Open a Rust source file in a Cargo project. In Neovim, check each step
before changing plugin or parser settings:

| Command | What to look for |
|---|---|
| `:set filetype?` | `filetype=rust` selects the Rust configuration. |
| `:echo exepath('rust-analyzer')` | A path means Neovim can find the executable. If blank, check [PATH](shells.md#check-which-command-runs) in the shell that launches Neovim. |
| `:lua =#vim.lsp.get_clients({bufnr=0, name='rust_analyzer'})` | A count above zero means rust-analyzer is attached to this buffer. |

If you installed the server or fixed PATH, restart Neovim from that shell.
If the executable is visible but the client still doesn't attach, run
`:checkhealth vim.lsp` and check `:messages` for startup errors.

## Troubleshoot or update a plugin

When a plugin errors out, check `:messages`, `:Lazy`, the failing Git command,
and the plugin's locked revision rather than wiping the entire plugin tree. If
a single plugin directory is corrupted, close Neovim and move only that
directory aside under your data path before retrying.

When updating lazy.nvim, set `lazy_commit` in `lua/lazy-bootstrap.lua` and the
`lazy.nvim` entry in `lazy-lock.json` to the same commit. Check the diff for
unintended changes to other plugins. Verify both Vim and Neovim startup with
the [isolated application tests](../development/testing.md#application-configuration).
