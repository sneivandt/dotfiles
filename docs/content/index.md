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
      text: Getting started
      link: /getting-started
    - theme: alt
      text: Commands
      link: /commands-and-usage
    - theme: alt
      text: Tasks
      link: /task-reference
---

<section class="home-about">

## About this project

Hi, I'm Stuart Neivandt. I've kept my dotfiles here since 2014. I use a
Rust CLI to set up my terminal and editors on Arch Linux and Windows, and
Hyprland on my Arch workstation. This is also where I experiment with coding
agents, sometimes building more than I strictly need.

Most of the settings are plain files. The CLI links them into my home
directory, so changing a file in this checkout changes what the application
reads. Profiles let me choose between terminal basics and the full desktop.
I keep work and machine-specific settings in a separate private overlay.

You can borrow a config from the guides below without installing anything.
If you want to try the whole setup, start with a preview and back up your
files first. The defaults are mine, right down to the Git identity.

</section>

<section class="home-explore">

## What's inside

- [Application settings](guides/application-settings.md)
  Shells, Git, Vim, Neovim, and VS Code configured from tracked symlinks.
- [Arch desktop](guides/arch-desktop.md)
  Hyprland session, Quickshell bar and menus, systemd services, Linux `/etc` system files, and screen locking.
- [Windows and WSL](guides/windows-and-wsl.md)
  Windows setup, Developer Mode symlinks, registry preferences, and WSL configuration.
- [Package management](guides/package-management.md)
  Declarative Arch packages, AUR packages, custom recipes, and WinGet installations.
- [Agent configuration](guides/agent-configuration.md)
  Copilot and Codex preferences, reusable skills, and APM plugin bundles.
- [Task reference](reference/task-reference.md)
  What each task changes, how to select it, and what removal leaves behind.

</section>
