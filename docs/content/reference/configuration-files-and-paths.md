---
title: Configuration files and paths
description: Find the required TOML files, match category sections, resolve home and system paths, and check what remains after removing a declaration.
---

# Configuration files and paths

Each declaration says what dotfiles should manage. To add a home link, follow
[Make your first change](../guides/configuration-basics.md). For parsing errors
or changes pulled during an update, see [Validation and loading](validation-and-loading.md).

## Files

Open a file to see the current choices, or follow the task link for its
format and a worked example. All ten files under
[conf/](https://github.com/sneivandt/dotfiles/tree/main/conf/) must exist
in the main checkout, even if unused on this platform. They can be empty.

| File | Purpose |
|---|---|
| [symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml) | [Symlinks](symlinks.md) |
| [packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml) | [Packages](packages.md) and [AUR packages](aur-packages.md) |
| [git-config.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/git-config.toml) | [Individual global Git keys](git-config.md), not the linked Git file |
| [agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml) | [Agent settings](agent-settings.md) |
| [chmod.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/chmod.toml) | [File permissions](file-permissions.md) |
| [shell.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/shell.toml) | [Linux login shell](login-shell.md) |
| [registry.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/registry.toml) | [Registry](registry.md) |
| [systemd-units.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml) | [Enable or stop services and timers](systemd-units.md) |
| [system-files.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/system-files.toml) | [System files](system-files.md) |
| [vscode-extensions.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/vscode-extensions.toml) | [VS Code extensions](vs-code-extensions.md) |

Private overlays can also supply
[conf/scripts.toml](../guides/private-overlays.md#overlay-scripts) for custom setup
scripts. Dotfiles ignores that file in the main checkout.

## Category sections

Aside from `conf/registry.toml`, configuration files group entries under
category headings:

```toml title="conf/symlinks.toml (excerpt)"
[base]
symlinks = ["config/git/config"]

[windows]
symlinks = ["wslconfig"]

[arch-desktop]
symlinks = ["config/hypr/hyprland.lua"]
```

Everyone gets the Git link. Only Windows gets the WSL file, and only Arch
machines using the desktop profile get the Hyprland link. A section must
match **all** its tags. Unknown tags are errors.
[Profiles and categories](../guides/profiles-and-categories.md) lists the supported
tags and explains how dotfiles decides which ones match.

## Path conventions

Unlike home links, [Linux system files](system-files.md) merge
fragments from [system/](https://github.com/sneivandt/dotfiles/tree/main/system/)
into files under `/etc`.

Source paths are resolved relative to the declaring repository: `symlinks/` for
home symlinks, `system/` for system-file fragments, and the overlay root for
overlay scripts. An overlay declaration always reads from the overlay's own
tree, not the main checkout.

- A shorthand symlink `"config/git/config"` maps to `~/.config/git/config`
  (with a leading dot added).
- An explicit `target = "Documents/file"` maps to `~/Documents/file` (no
  leading dot added).
- A permission `path = "ssh/config"` refers to `~/.ssh/config`.
- A system-file `source = "pacman.conf"` defaults to `/etc/pacman.conf` unless
  you set `target`.

Always use `/` as the path separator for portability, and write home-relative
paths without a leading `~/`.

## Private overlays

Keep personal, work, or machine-specific configuration in a separate
[private overlay](../guides/private-overlays.md). An overlay can replace a matching
entry, but can't hide an error in the main configuration.

## Removing configuration

Deleting a declaration tells dotfiles to **stop managing it**, not to **undo
it**. Already-installed packages, Git and agent settings, registry values,
systemd units, and merged system files remain untouched.

Decide what should happen to the installed item **before** editing the list:

- **One home link:** [restore the original](../guides/quickstart.md#back-up-and-restore-a-file)
  if you have a backup. Deleting the declaration alone leaves a live link.
- **All active links:** [preview removal](../guides/remove-or-move-dotfiles.md)
  while the declarations and sources still exist. Removal replaces the links
  with independent copies of today's contents, not pre-install backups.
- **A service or timer:** [disable it](systemd-units.md#configuration)
  and verify it stopped before dropping its declaration.
- **An overlay script:** run its [removal action](overlay-scripts.md#script-protocol)
  while the old overlay is still selected.

[Agent packages and targets](../guides/ai-agents.md#removing-packages-and-targets)
have their own cleanup procedure.
