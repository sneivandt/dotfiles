---
layout: home
title: About this project
titleTemplate: false
description: "My personal Arch Linux and Windows configuration: shells, editors, packages, and a Hyprland desktop, managed with a Rust CLI."
hero:
  name: Dotfiles
  tagline: My personal Arch Linux and Windows setup, managed with a Rust CLI.
  image:
    src: /assets/logo-hero.png
    alt: Dotfiles by Stuart Neivandt logo
  actions:
    - theme: brand
      text: Quickstart
      link: /quickstart
    - theme: alt
      text: Commands
      link: /everyday-commands
    - theme: alt
      text: Tasks
      link: /task-reference
---

<section class="home-explore">

## Borrow a setting

I'm Stuart Neivandt. I've kept my dotfiles here since 2014. Each guide
links to files you can borrow without installing dotfiles.

- [AI agents](guides/ai-agents.md)
  Share skills across projects or adjust Copilot and Codex preferences.
- [Git](guides/git.md)
  Try an alias or check which identity Git uses for commits.
- [Visual Studio Code](guides/visual-studio-code.md)
  Find a keybinding or choose where remote extensions run.
- [Vim and Neovim](guides/vim-and-neovim.md)
  Try shared mappings, plugins, and language servers.
- [Shells](guides/shells.md)
  Borrow a Bash or Zsh prompt, alias, or completion.
- [Alacritty and tmux](guides/alacritty-and-tmux.md)
  Change terminal colors or move between tmux panes and Vim splits.
- [Arch desktop](guides/arch-desktop.md)
  Explore my Hyprland shortcuts, Quickshell bar, and screen lock.
- [Windows and WSL](guides/windows-and-wsl.md)
  Separate Windows settings from each Linux distribution's files.

</section>

<section class="home-about">

## Try the whole setup

I use `dot up` to sync this repository, install missing packages,
and link files in my home directory to the checkout. When I edit a
linked file, I'm editing the repository itself.

[Review my defaults](guides/quickstart.md#2-review-the-configuration),
including my Git identity and automatic file cleanup, then
[preview an update](guides/quickstart.md#3-preview-the-selected-work).
To keep your own settings separate, use a [private overlay](guides/private-overlays.md).

Already installed? [Read a run log](guides/everyday-commands.md#logs),
[troubleshoot an update](guides/troubleshooting.md), or
[remove or move dotfiles](guides/remove-or-move-dotfiles.md).

</section>
