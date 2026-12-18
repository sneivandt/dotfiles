---
title: Launcher
description: Install the dot command and its dotfiles alias on Linux or Windows, check which launcher runs, and resolve PATH conflicts.
---

# Launcher

The launcher lets you run `dot` from any directory. It calls the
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

- Linux: `~/.local/bin/dot`.
- Windows: `%USERPROFILE%\.local\bin\dot.cmd`, preferring PowerShell 7 and
  falling back to Windows PowerShell.

The task also installs the same wrapper under the name `dotfiles`
(`dotfiles.cmd` on Windows) so existing scripts work without a shell profile.
The managed Bash, Zsh, and PowerShell profiles alias `dotfiles` to `dot`.

If you also use Graphviz, check `command -v dot` on Linux or
`Get-Command dot -All` on Windows. The first matching command wins.
Use the full path to run the other program.

The task repairs stale launcher content. The paths and launcher format
are fixed, with no TOML setting. The wrapper handles downloads, source
builds, and argument forwarding.

If the launcher exists but your shell can't find it, check the separate
[PATH task](path.md) before reinstalling. It adds the launcher's directory
to your command search path. [Getting started](../guides/getting-started.md#5-verify-the-installation)
shows how to verify the installed command.

## Preview and apply

If `dot` isn't found, run the wrapper from the checkout you want the
launcher to use:

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh -n -o launcher
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 -n -o launcher
```

</template>
</PlatformCommands>

Confirm that the destination is this user's `.local/bin`. If an existing launcher
is reported as foreign or modified, back it up and move it aside rather than
overwriting it. After applying, verify that the launcher points to the intended
checkout. To set up command lookup at the same time, select
`-o launcher,path` for both preview and apply, then open a new shell.

## Removal

Removal checks both names independently. It deletes managed launchers,
preserves modified files, and leaves the PATH entry in place. Preview with
`dot remove -n -o launcher` before applying.
