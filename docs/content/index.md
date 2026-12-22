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

<section class="home-about">

## About this project

I'm Stuart Neivandt. I've kept my dotfiles here since 2014. I use the same
[Git aliases](guides/git.md#try-a-git-alias-without-installing-dotfiles)
and editor settings on Arch Linux and Windows,
with a [Hyprland desktop](guides/arch-desktop.md) on my Arch workstation.

To borrow a setting, [pick an app below](#whats-inside). Each guide points
to the files you can read or copy without installing dotfiles.

For the whole setup, I use `dot up`. It installs missing packages and
links files in my home directory to this checkout. When I edit a linked
file, I'm editing the repository itself.

Before trying it, [review the defaults](guides/quickstart.md#2-review-the-configuration),
including my Git identity and automatic file cleanup. You can
[preview an update](guides/quickstart.md#3-preview-the-selected-work)
without applying the plan.

</section>

<section class="home-explore">

## What's inside

- [AI agents](guides/ai-agents.md)
- [Git](guides/git.md)
- [Visual Studio Code](guides/visual-studio-code.md)
- [Vim and Neovim](guides/vim-and-neovim.md)
- [Shells](guides/shells.md)
- [Alacritty and tmux](guides/alacritty-and-tmux.md)
- [Arch desktop](guides/arch-desktop.md)
- [Windows and WSL](guides/windows-and-wsl.md)

</section>
