---
title: Packages
description: Declare and install missing Arch Linux pacman packages or Windows WinGet IDs, preview provider actions, and understand upgrade and removal behavior.
---

# Packages

Install missing applications with [pacman](https://man.archlinux.org/man/pacman.8.en)
on Arch Linux or [WinGet](https://learn.microsoft.com/en-us/windows/package-manager/winget/)
on Windows. For community builds and custom Arch recipes, use
[AUR packages](aur-packages.md).

| Task detail | Value |
|---|---|
| Selector | `packages` |
| Commands | `update` |
| Availability | Configured non-AUR packages |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [packages/install.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/packages/install.rs) |

## What it does

Dotfiles first asks the package manager what's installed. If the query
fails, the task stops rather than assuming every package is missing.
A missing or unsupported package manager leaves work incomplete. Installing
pacman on another distribution doesn't make that distribution supported.

**Installing missing Arch packages can upgrade the whole system.** Dotfiles runs
`pacman -Syu --needed --noconfirm`. If every declared package is already installed,
this task does nothing and does not trigger a system upgrade. If a batch
fails, dotfiles checks again to report which packages installed. The
transaction still counts as a failure.

Windows installs pass `--no-upgrade` to WinGet so an application installed since the
inventory check stays on its current version. Any installer failure fails the task even
when other packages succeed, and installers may show their own UAC prompts. See
[Package management](../guides/package-management.md#windows) for user-scope fallback
and failure handling, and [Windows elevation](../guides/windows-and-wsl.md#elevation)
before retrying elevated.

## Configuration

Edit
[conf/packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml).

For example, declare common command-line tools using each provider's native IDs
(extend the existing arrays rather than replacing the whole file):

```toml title="conf/packages.toml (example)"
[arch]
packages = ["git", "ripgrep"]

[windows]
packages = ["Git.Git", "Microsoft.PowerShell"]
```

Notice that Git has different package names on Arch and Windows. Use the
exact ID for each platform. A plain string is shorthand for
`{ name = "...", aur = false }`.

On Arch, set `aur = true` to use Paru for community packages and
[custom recipes](../guides/package-management.md#custom-arch-packages).
The host's repositories and package policies, including `IgnorePkg`, still apply.

This task ensures packages are installed rather than keeping every package at its
latest release. For deliberate upgrades, package search, and uninstalls, see
[Package management](../guides/package-management.md). Removing a category never
uninstalls packages that it previously selected.

## Preview and apply

Preview the missing packages for your platform and profile:

```sh
dotfiles update --only packages --dry-run
```

Verify the provider-specific names and missing-package list, and resolve any
package-manager or inventory errors before [applying the
change](task-reference.md#preview-and-apply). On Arch, keep in mind that installing
missing packages also performs a full system upgrade; on Windows, installers may
prompt for UAC consent. Already-installed packages are skipped without checking for
newer versions.

## Removal

This task never uninstalls packages or rolls back an Arch system upgrade. Remove
unwanted declarations first, then uninstall the packages with the native package
manager as described in [Package removal](../guides/package-management.md#remove-a-package).
