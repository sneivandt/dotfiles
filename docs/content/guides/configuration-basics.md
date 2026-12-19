---
title: Configuration basics
description: Find configuration files and understand categories, paths, loading, and changes that remain after a declaration is removed.
---

# Configuration basics

Start with what you want to change:

- **A preference in an already linked file:** [inspect the link](quickstart.md#inspect-one-link),
  edit its source, and reload the app. There's nothing to install again.
  The source may be in a private overlay. Editing through the home link
  changes that source too.
- **Which files, packages, or services dotfiles manages:** edit the
  [configuration entry](#files) that describes what you want, then
  [preview the task](#making-a-configuration-change) that applies it.
- **Only this machine:** keep the difference in a
  [private overlay](private-overlays.md) rather than changing a shared default.

A configuration entry that describes what dotfiles should manage is called
a declaration. Here the declaration tells dotfiles **where to create the
link**. The file at the bottom tells Git **which settings to use**.

```mermaid
flowchart TB
    accTitle: How Git reads a managed configuration file
    accDescr: The declaration in conf/symlinks.toml tells update to create a home link at ~/.config/git/config. That link points to symlinks/config/git/config in the checkout, where you edit Git defaults.
    declaration["conf/symlinks.toml"] -->|update creates the link| home["~/.config/git/config"]
    home -->|points to| source["symlinks/config/git/config"]
```

## Making a configuration change

If you haven't installed the launcher, start with
[Quickstart](quickstart.md). Otherwise, find the [file](#files)
for the task and add your entry to the [section](#category-sections) that
matches the machines you want to change. Don't repeat a TOML section header.

For example, after editing [symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml),
check the source files and preview all active home links:

```sh
dot check -o symlink-sources
dot -n -o symlinks
```

Look under Symlinks for the destination you intended, including the
[leading dot](#path-conventions). If the preview doesn't mention it, inspect
the home path with `dot why .config/git/config` (substitute your
destination). It may already be linked or belong to another profile.
Back up and move aside only conflicts you want to replace, then preview
again. Resolve failed checks and understand any skips. If **all** planned
links are correct, run `dot -o symlinks`. Repeat the lookup and check for
`already linked` and the expected source. Other changes have their own
[task selectors](../reference/task-reference.md).

## Files

Open a file to see the current choices, or follow the task link for its
format and a worked example. All ten files under
[conf/](https://github.com/sneivandt/dotfiles/tree/main/conf/) must exist
in the main checkout, even if unused on this platform. They can be empty.

| File | Purpose |
|---|---|
| [symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml) | [Symlinks](../reference/symlinks.md) |
| [packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml) | [Packages](../reference/packages.md) and [AUR packages](../reference/aur-packages.md) |
| [git-config.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/git-config.toml) | [Individual global Git keys](../reference/git-config.md), not the linked Git file |
| [agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml) | [Agent settings](../reference/agent-settings.md) |
| [chmod.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/chmod.toml) | [File permissions](../reference/file-permissions.md) |
| [shell.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/shell.toml) | [Linux login shell](../reference/login-shell.md) |
| [registry.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/registry.toml) | [Registry](../reference/registry.md) |
| [systemd-units.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml) | [Enable or stop services and timers](../reference/systemd-units.md) |
| [system-files.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/system-files.toml) | [System files](../reference/system-files.md) |
| [vscode-extensions.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/vscode-extensions.toml) | [VS Code extensions](../reference/vs-code-extensions.md) |

Private overlays can also supply
[conf/scripts.toml](private-overlays.md#overlay-scripts) for custom setup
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
[Profiles and categories](profiles-and-categories.md) lists the supported
tags and explains how dotfiles decides which ones match.

## Path conventions

Unlike home links, [Linux system files](../reference/system-files.md) merge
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
[private overlay](private-overlays.md). An overlay can replace a matching
entry, but can't hide an error in the main configuration.

## Removing configuration

Deleting a declaration tells dotfiles to **stop managing it**, not to **undo
it**. Already-installed packages, Git and agent settings, registry values,
systemd units, and merged system files remain untouched.

For managed symlinks or overlay scripts, keep the declaration in place while
you run the matching [remove task](../reference/task-reference.md#remove-tasks),
then delete the declaration afterward. Remember that symlink removal replaces
live links with standalone copies of their current sources rather than
restoring pre-install backups; see
[Symlinks removal](../reference/symlinks.md#removal) and
[Removing agent packages](ai-agents.md#removing-packages-and-targets).

## Validation

Use `dot check` to catch configuration problems, missing files, broken
link sources, and invalid local APM packages. Configuration warnings fail
the diagnostics check. Without APM, the plugin check skips.

A passing check doesn't mean a destination is free or the app is installed.
Use [explain](everyday-commands.md#inspect-a-managed-path) for one path or
[preview the task](everyday-commands.md#select-tasks) for the whole machine.
If you're changing the Rust loader or configuration schemas, also run
[CLI validation](../development/testing.md#cli-validation).

## Loading and reload behavior

Updates, removals, and checks normally load every required TOML file before
selecting tasks. Narrowing the task list won't get you past a syntax error
or conflicting declarations in another file.

The one recovery exception is `dot -o repo` (with no
other selectors or skips), which can sync the checkout without a profile or
a successful configuration load. Use it to pull down an upstream fix for broken
configuration while still preserving Git's readiness and safety checks (see
[Repository](../reference/repository.md#what-it-does)).

When a normal update pulls new commits during repository sync, the CLI reloads
the updated configuration before running later tasks; see the
[reload boundary](../development/architecture.md#repository-updates-are-a-reload-boundary).

### Unknown keys are errors

Misspelling `symlinks` as `symlink` stops configuration from loading.
Dotfiles checks keys and value types even in inactive categories, so Linux
also catches typos in the Windows section.
