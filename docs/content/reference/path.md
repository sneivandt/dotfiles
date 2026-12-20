---
title: PATH
description: Add the dotfiles launcher directory to the user PATH on Linux or Windows and distinguish command discovery from launcher installation.
---

# PATH

This task adds the [launcher's directory](launcher.md) to PATH, the list
of directories your shell searches for commands. It doesn't install the
launcher or choose your login shell.

| Task detail | Value |
|---|---|
| Selector | `path` |
| Commands | `up` |
| Availability | Linux or Windows |
| [Requires success](task-reference.md#scheduling-model) | [Launcher](launcher.md) |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [dotfiles/path.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/dotfiles/path.rs) |

## What it does

On Windows, dotfiles updates your user PATH. On Linux, it adds a shell
export to `~/.profile`. Both preserve existing entries. Open a new shell
to pick up the change.

If the Linux profile is a symlink, dotfiles updates its target atomically
and preserves permissions. It refuses dangling links, non-regular files,
and files with multiple hard links.

Look for blocks marked `# Added by dotfiles` in your Linux profile:

- An empty profile gets one block at the start. It doesn't need a second
  block until you add shell commands after the first.
- If the profile already contains commands, dotfiles puts a block before
  them and another after them. Each adds `~/.local/bin` only if missing,
  so a command that resets PATH doesn't hide the launcher.
- When both blocks exist, keep shell commands between them; blank lines and comments
  can sit outside.
- If your profile replaces PATH and returns early, include `~/.local/bin` in that
  assignment.

The [Bash invocation reference](https://www.gnu.org/software/bash/manual/html_node/Invoking-Bash.html)
explains login and interactive startup modes. There is no TOML declaration for
this task. Put application-specific PATH additions in your
[shell configuration](../guides/shells.md).

## Preview and apply

Use the wrapper from the checkout root if your shell can't find `dot`.
If the launcher itself is missing, [install it alongside PATH](launcher.md#preview-and-apply).
To preview just the PATH change:

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh -n -o path
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 -n -o path
```

</template>
</PlatformCommands>

Confirm that the directory is `~/.local/bin`, not the checkout or its
binary directory. Resolve any errors reading the profile or saved PATH
before applying. Verify the launcher in a new shell. Repeating the task
won't change an open terminal.

If the update reports a conflict, it leaves the profile untouched. Move displaced
commands back inside the two blocks (or after the block if you have only one).
Dotfiles can migrate its exact legacy marked export at the end of a profile, but it
will not remove bare exports, rewrite CRLF shell commands, or guess whether a line in
an example is live code. Remove only unguarded additions you recognize, or skip the
task if you prefer to manage PATH yourself.

If a fresh Linux shell still can't find the command, try the launcher
directly. This checks whether it starts without relying on shell lookup:

```sh
~/.local/bin/dot -V
```

If that works, check whether your shell reads `~/.profile` or replaces
PATH later in startup. If the launcher is missing or points to a moved
checkout, [repair the launcher](launcher.md#preview-and-apply) first.

## Removal

Removing the launcher leaves its directory on PATH. To retire it, edit
the user PATH on Windows or remove all managed PATH blocks from
`~/.profile` on Linux. Keep unrelated entries intact and open a new shell
afterward.
