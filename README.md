<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/public/assets/logo-dark.svg">
    <img src="docs/public/assets/logo-light.svg" height="64" alt="Dotfiles">
  </picture>
</p>

<p align="center">
  My personal Arch Linux and Windows setup, managed with a Rust CLI.
</p>

<p align="center">
  <a href="https://dotfiles.stuartneivandt.com/">Wiki</a>
  &nbsp;&nbsp;
  <a href="https://dotfiles.stuartneivandt.com/getting-started">Getting started</a>
  &nbsp;&nbsp;
  <a href="https://dotfiles.stuartneivandt.com/commands-and-usage">Commands</a>
</p>

<p align="center">
  <a href="https://github.com/sneivandt/dotfiles/actions/workflows/ci.yml"><img alt="CI status" src="https://img.shields.io/github/actions/workflow/status/sneivandt/dotfiles/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="https://github.com/sneivandt/dotfiles/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/sneivandt/dotfiles?style=flat-square&label=release"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-9ece6a?style=flat-square"></a>
</p>

<p align="center">
  <img src="docs/public/assets/terminal-screenshot.svg" width="760" alt="Animated terminal session: running dot upgrades the CLI, syncs the Git checkout, reloads configuration, links files, refreshes shell completions, and installs missing packages">
</p>

This is a personal setup built around the tools I actually use, not a
general-purpose dotfiles manager. Profiles keep shared terminal basics separate
from my Arch desktop, and a private overlay holds work and machine-specific
settings outside this repository. Feel free to borrow ideas from the configs, or
review the settings and preview changes with a dry run before trying it on your
own machine.

## What's inside

| Area | Included |
|---|---|
| Shells and terminals | [Zsh, Bash, and PowerShell prompts](https://dotfiles.stuartneivandt.com/application-settings#prompts), plus tmux, Alacritty, and Windows Terminal |
| Editors | [Shared Vim and Neovim configuration](https://dotfiles.stuartneivandt.com/application-settings#vim-and-neovim), plus VS Code settings, keybindings, and extensions |
| Arch desktop | [Hyprland desktop](https://dotfiles.stuartneivandt.com/arch-desktop), a custom [Quickshell bar and menus](https://dotfiles.stuartneivandt.com/arch-desktop#bar-and-menus), fuzzel, mako notifications, and screen locking |
| Coding agents | Copilot and Codex preferences, plus [skills and plugins](https://dotfiles.stuartneivandt.com/agent-configuration#what-is-in-this-setup) managed through Agent Package Manager |
| Packages | Arch packages through pacman, AUR packages through paru, [custom Arch recipes](https://dotfiles.stuartneivandt.com/package-management#custom-arch-packages), and Windows packages through winget |
| Git | Shared Git settings, [aliases](https://dotfiles.stuartneivandt.com/application-settings#try-a-git-alias-without-installing-dotfiles), delta diffs, and lazygit |
| System settings | Arch [systemd services](conf/systemd-units.toml) and [`/etc` config merges](conf/system-files.toml), plus [Windows registry preferences](https://dotfiles.stuartneivandt.com/windows-and-wsl#registry-settings) for File Explorer, the taskbar, and the console |