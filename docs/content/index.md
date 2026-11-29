---
layout: home
title: About this project
titleTemplate: false
description: How Stuart Neivandt manages shell, editor, package, and Hyprland desktop settings across Arch Linux and Windows with a Rust CLI.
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

Hi, I'm Stuart Neivandt. I've kept my dotfiles here since 2014. Over the years
they grew into a Rust CLI that keeps my shell, editor, and package setup in
sync across Arch Linux and Windows, and sets up the Hyprland desktop on my
workstation. It's also where I experiment with coding agents, sometimes
building more than I strictly need.

This is a personal setup, not a general-purpose dotfiles manager. I build it
around the tools, packages, and defaults I actually use instead of trying to
support every platform or workflow. Profiles separate shared terminal basics
from my workstation desktop, and a private overlay holds work and
machine-specific settings outside this repository.

Feel free to borrow ideas from the configs below. If you want to try it on your
own machine, review the defaults, back up existing files, and preview what
would change before applying anything.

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
  Every update and validation task, its selector, dependencies, and config file.

</section>
