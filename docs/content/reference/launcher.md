---
title: Launcher
description: Install the dotfiles command launcher on Linux or Windows, preserve its checkout path, and distinguish it from the CLI binary and PATH entry.
---

# Launcher

The launcher lets you run `dotfiles` from any directory. It calls the
wrapper in your checkout rather than installing another copy of the CLI.
Keep the checkout in place so the launcher can find it.

| Task detail | Value |
|---|---|
| Selector | `launcher` |
| Commands | `update`, `remove` |
| Availability | Linux or Windows |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [dotfiles/launcher.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/dotfiles/launcher.rs) |

## What it does

Writes a small launcher script that invokes this checkout's wrapper:

- Linux: `~/.local/bin/dotfiles`.
- Windows: `%USERPROFILE%\.local\bin\dotfiles.cmd`, preferring PowerShell 7 and
  falling back to Windows PowerShell.

The task repairs stale launcher content. The paths and launcher format
are fixed, with no TOML setting. The wrapper handles downloads, source
builds, and argument forwarding.

If the launcher exists but your shell can't find it, check the separate
[PATH task](path.md) before reinstalling. It adds the launcher's directory
to your command search path. [Getting started](../guides/getting-started.md#5-verify-the-installation)
shows how to verify the installed command.

## Preview and apply

If `dotfiles` isn't found, run the wrapper from the checkout you want the
launcher to use. On Linux:

```sh
./dotfiles.sh update --only launcher --dry-run
```

On Windows:

```powershell
.\dotfiles.ps1 update --only launcher --dry-run
```

Confirm that the destination is this user's `.local/bin`. If an existing launcher
is reported as foreign or modified, back it up and move it aside rather than
overwriting it. After applying, verify that the launcher points to the intended
checkout. To set up command lookup at the same time, select
`--only launcher,path` for both preview and apply, then open a new shell.

## Removal

Removal deletes the launcher only while its contents still match the managed version. Any
modified launcher is preserved, and the PATH entry stays in place. Preview with
`dotfiles remove --only launcher --dry-run` before applying.
