---
title: Paru
description: Install and check Paru, the Arch User Repository helper, and understand its bootstrap tools, configuration, and removal limits.
---

# Paru

This task installs or repairs [Paru](https://github.com/Morganamilo/paru),
the helper that builds packages from Arch User Repository recipes.
The [AUR packages](aur-packages.md) task uses it to install applications.

| Task detail | Value |
|---|---|
| Selector | `paru` |
| Commands | `update` |
| Availability | Pacman platform |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) |
| Implementation | [packages/install.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/packages/install.rs) |

## What it does

A library upgrade can leave Paru installed but unable to start. Dotfiles
checks both pacman's package records and the result of `/usr/bin/paru --version`.
It rebuilds a broken helper. A failed package query or an interrupted
version check fails the task instead of triggering a rebuild.

The task waits for system packages without letting unrelated package failures block it.
Rebuilding requires Git, makepkg, sudo, and a working Rust toolchain.
Check that `cargo --version` succeeds. Dotfiles verifies the rebuilt helper
before dependent AUR installations proceed.

During Arch provisioning, this task probes the target chroot rather than the live ISO.
AUR installations always invoke the validated `/usr/bin/paru` rather than an arbitrary
copy on PATH. The helper itself needs no TOML declaration.

## Preview and apply

Preview whether Paru is healthy, missing, or needs rebuilding:

```sh
dotfiles update --only paru --dry-run
```

If installation or a rebuild is proposed, verify the build prerequisites above before
applying; preview does not build the helper or test the toolchain. After applying,
confirm the task reports a validated helper before retrying AUR installs.

## Removal

Neither removal nor a change of profile or declarations uninstalls Paru.
