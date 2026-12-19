---
title: Find a setting
description: Locate an application setting, borrow a single preference, or check which linked file to edit before changing your setup.
---

# Find a setting

Most of my applications read their settings through links into this checkout.
Bash and Zsh share aliases but have separate prompts. Vim and Neovim share
key mappings, and both editions of VS Code use the same preferences.

| What do you want to change? | Where to look |
|---|---|
| Shell prompt | [Bash and Zsh prompts](shells.md#prompts), [PowerShell](windows-and-wsl.md#powershell-configuration) |
| Aliases, PATH, history, or Tab completion | [Shells](shells.md) |
| Terminal colors, fonts, or pane shortcuts | [Alacritty and tmux](alacritty-and-tmux.md), [Windows Terminal](windows-and-wsl.md#windows-terminal) |
| Editor preferences, shortcuts, or plugins | [Visual Studio Code](visual-studio-code.md), [Vim and Neovim](vim-and-neovim.md) |
| Commit identity, Git shortcuts, or hooks | [Git](git.md), [Git templates](git.md#git-templates) |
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
reports a conflict. [Back it up](quickstart.md#back-up-and-restore-a-file),
move only that destination aside, and preview again. Apply without `-n`
once the plan shows the link you intended. For a private identity or a
different source on one machine, see
[Replace an application file](private-overlays.md#replace-an-application-file).
An overlay selects a whole source, not individual lines, and changing the
declaration alone does not retarget an installed link. Installing the app
itself is a separate step in [Package management](package-management.md).
