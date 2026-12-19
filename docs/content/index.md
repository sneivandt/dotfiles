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
      link: /commands
    - theme: alt
      text: Tasks
      link: /task-reference
---

<section class="home-about">

## About this project

I'm Stuart Neivandt. I've kept my dotfiles here since 2014. I use the same
Git aliases and editor settings on Arch Linux and Windows, with a Hyprland
desktop on my Arch workstation.

You can copy a setting without installing anything. To use the whole setup,
choose a profile: terminal basics or the full desktop.

I update my machine with one command, `dot up`. It runs several tasks.
One installs missing packages. Another links files in my home directory
to this repository, so editing my local copy changes what my apps read.

Review my defaults (including my Git identity), preview the changes, and
back up your files before applying them.

</section>

<section class="home-explore">

## What's inside

- [Application settings](guides/application-settings.md)
  Borrow a shell prompt, tmux shortcut, Git alias, or editor preference.
- [Quickstart](guides/quickstart.md)
  Choose a profile and preview what it would change before installing.
- [Update your machine](guides/commands.md#update)
  Preview the next update or apply just one task.
- [Read the logs](guides/commands.md#logs)
  See what changed, find an earlier update, or trace a failure.
- [Configuration basics](guides/configuration-basics.md)
  Choose which files, packages, and services to manage.
- [Private overlays](guides/private-overlays.md)
  Keep work or machine-specific settings outside the shared checkout.
- [Arch desktop](guides/arch-desktop.md)
  Tour the Hyprland desktop, customize the Quickshell bar, or change how the screen locks.
- [Windows and WSL](guides/windows-and-wsl.md)
  See which settings belong on Windows and which go inside each Linux distribution.
- [Package management](guides/package-management.md)
  Choose software for Arch or Windows and see when an install can trigger an upgrade.
- [Agent configuration](guides/agent-configuration.md)
  Set Copilot and Codex preferences or share skills across projects.
- [Task reference](reference/task-reference.md)
  Look up what a task changes, how to select it, and what removal leaves behind.
- [Troubleshooting](guides/troubleshooting.md)
  Find a symptom or recover from a partially completed update.

</section>
