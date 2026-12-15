---
title: AUR packages
description: Declare Arch User Repository packages, install missing AUR software through Paru, and understand build and upgrade risks.
---

# AUR packages

The [Arch User Repository](https://wiki.archlinux.org/title/Arch_User_Repository)
(AUR) hosts community build recipes rather than official Arch binaries.
Paru builds and installs packages from those recipes. It also handles
local recipes, so choosing Paru doesn't mean a package comes from the AUR.

| Task detail | Value |
|---|---|
| Selector | `aur` |
| Commands | `update` |
| Availability | Arch/AUR support with AUR entries |
| [Requires success](task-reference.md#scheduling-model) | [Paru](paru.md) |
| [Runs after](task-reference.md#scheduling-model) | [Package recipes](package-recipes.md) |
| Implementation | [packages/install.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/packages/install.rs) |

## What it does

This task installs missing packages. If you also select Paru setup, it
must succeed first. The task waits for selected recipe preparation too,
but a broken custom recipe doesn't block unrelated AUR packages.

A preview asks pacman what's installed, so it works even before you install
Paru. A failed query fails the preview. Applying the task executes recipe code.

## Configuration

Declare AUR packages in
[conf/packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml)
with `aur = true` (extending an existing category's array rather than replacing
the file):

```toml title="conf/packages.toml (example)"
[arch-desktop]
packages = [{ name = "visual-studio-code-bin", aur = true }]
```

Use Arch package names, not winget IDs; see
[Packages](packages.md#configuration) for the shared schema and
[Package recipes](package-recipes.md) for locally managed
recipes.

Review recipes and upstream sources before installing: PKGBUILDs execute shell
code. Use the
[Arch upgrade workflow](../guides/package-management.md#arch-linux) to upgrade
existing AUR installs.

## Preview and apply

Preview missing AUR packages selected for Paru:

```sh
dotfiles update --only aur --dry-run
```

Verify the package names and fix any failed custom-recipe preparations rather
than falling back to a remote AUR package. Confirm Paru is healthy and review
recipes before [applying](task-reference.md#preview-and-apply); a clean pacman
inventory preview does not inspect recipe code.

## Removal

This task never uninstalls packages. Remove the declaration,
review dependencies, and uninstall deliberately with your package manager.
