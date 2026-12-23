---
title: State and storage
description: Locate saved profile and overlay settings, installed binaries, release caches, run logs, home locks and Git recovery markers.
---

# State and storage

The main checkout owns the configuration and saved selections. A run also
uses account-local files. A second clone has independent Git settings but
can share the same home, logs and destinations.

## Saved selections

From the main checkout, inspect the defaults without starting an update:

```sh
git config --local --get dotfiles.profile
git config --local --get dotfiles.overlay
```

Exit code 1 with no output means the key isn't set. Linked worktrees
share these repository-local settings. A flag or environment variable can
make the current run differ from the saved values.

| Input | What persists |
|---|---|
| `--profile`, `DOTFILES_PROFILE`, `DOTFILES_OVERLAY` | Nothing from that override |
| Answer to the [profile prompt](profile-resolution.md) | `dotfiles.profile` once configuration loads, even during a check or preview |
| `--overlay` on `up`, `rm`, `check` | Absolute path in `dotfiles.overlay`, including previews. [Repository-only recovery](overlay-resolution.md#selection-and-persistence) saves it without loading TOML. |
| `--overlay` on `list`, `graph`, `why` | Nothing |

Changing a default doesn't detach installed links. Before switching, see
[Changing profiles](../guides/profiles-and-categories.md#changing-profiles-or-categories)
or [Change or stop using an overlay](../guides/private-overlays.md#change-or-stop-using-an-overlay).

## Binaries, caches and history

| Location | Owner and lifetime |
|---|---|
| `~/.local/bin` | [Launcher](launcher.md) files point back to the checkout. Removing the launcher doesn't delete the checkout. |
| `bin/dotfiles` or `bin/dotfiles.exe` | Release binary in the checkout, installed by the [wrapper](wrapper-and-self-update.md) and replaced by eligible self-updates |
| `bin/.dotfiles-version-cache` | Latest CLI version check, reusable for up to ten minutes |
| `bin/.github-releases-v1/` | Cached GitHub release responses for self-update and [recipe versions](recipe-versions.md), not installed software |
| [Log directory](run-logs.md#log-locations) | Per-process history. The CLI retains the newest 50 logs and older active runs. |

## Run locks

| Scope | Location |
|---|---|
| Main repository | `dotfiles-run.lock` in the common Git directory. Outside Git, the CLI uses a checkout-specific directory under `dotfiles/repositories/` in account state. |
| Git checkout and active Git overlay | Account-local coordination files under `/tmp/.dotfiles-checkout-locks-UID/` on Linux or `dotfiles/checkout-locks/` in the Windows Local AppData known folder |
| Home | `~/.local/state/dotfiles/home-run.lock` on Linux or `~/AppData/Local/dotfiles/home-run.lock` on Windows, independent of log and state overrides |

The OS releases the lock when the holder exits. The file and its last
owner details can remain. **Don't delete a lock file to start a second run.**
See [Repository is locked](../guides/troubleshooting.md#repository-is-locked).

## Interrupted Git sync

Unlike a lock, `dotfiles-merge-in-progress` in the affected worktree's Git
directory can block later updates and removals after the process exits.
It means the merge hasn't been verified. Follow
[Recover from an interrupted merge](repository.md#recover-from-an-interrupted-merge)
before clearing it.
