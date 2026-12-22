---
title: Configuration
description: Find required TOML files, resolve paths and categories, and see when dotfiles validates and reloads configuration or stops managing an item.
---

# Configuration

Each declaration says what dotfiles should manage. For a worked example,
see [Add a home link](../guides/quickstart.md#add-a-home-link).

## Files and paths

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

### Path conventions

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

## Categories and overlays

### Category sections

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

### Private overlays

Keep personal, work, or machine-specific configuration in a separate
[private overlay](../guides/private-overlays.md). An overlay can replace a matching
entry, but can't hide an error in the main configuration.

## Validation and reloading

Dotfiles checks the configuration files
even when you select just one task. A typo in a package declaration can
therefore block a home link update.

### Validation

Use `dot check` to catch configuration problems, missing files, broken
link sources, and invalid local APM packages. Configuration warnings fail
the diagnostics check. Without APM, the plugin check skips.

A passing check doesn't mean a destination is free or the app is installed.
[Inspect one path](../guides/everyday-commands.md#inspect-a-managed-path) or
[preview a task](../guides/everyday-commands.md#select-tasks) to check the machine.
If you're changing the Rust loader or configuration schemas, also run
[CLI validation](../development/testing.md#cli-validation).

### Unknown keys are errors

Misspelling `symlinks` as `symlink` stops configuration from loading.
Dotfiles checks keys and value types even in inactive categories, so Linux
also catches typos in the Windows section.

### Loading and reload behavior

Updates, removals, and checks normally load every required TOML file before
selecting tasks. Narrowing the task list won't get you past a syntax error
or conflicting declarations in another file.

The one recovery exception is `dot -o repo` (with no
other selectors or skips), which can sync the checkout without a profile or
a successful configuration load. Use it to pull down an upstream fix for broken
configuration while still preserving Git's readiness and safety checks (see
[Repository](repository.md#what-it-does)).

When a normal update pulls new commits during repository sync, the CLI reloads
the updated configuration before running later tasks; see the
[reload boundary](../development/architecture.md#repository-updates-are-a-reload-boundary).

## Removing declarations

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
