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

I'm Stuart Neivandt. I've kept my dotfiles here since 2014. I use the same
Git shortcuts and editor settings on Arch Linux and Windows, with a Hyprland
desktop on my Arch workstation.

Most of the settings are plain files. The CLI links them into my home
directory, so changing a file in this checkout changes what the application
reads. Profiles let me choose between terminal basics and the full desktop.
I keep work and machine-specific settings in a separate private overlay.

To borrow a prompt, shortcut, or theme, follow the links below to the source
files. You don't need to install dotfiles. To try the whole setup, review
the defaults, preview the changes, and back up your files before applying.
The defaults are mine, right down to the Git identity.

</section>

<section class="home-explore">

## What's inside

- [Update your machine](guides/commands-and-usage.md#update)
  Preview changes with `dot update -n` before syncing and applying your profile.
- [Read the logs](guides/commands-and-usage.md#logs)
  Use `dot log` to see what changed, find an earlier update, or trace a failure.
- [Application settings](guides/application-settings.md)
  Find the files behind shell prompts, tmux shortcuts, Git aliases, and editor preferences.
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

</section>
