---
title: Completions
description: Generate dotfiles tab completion for zsh and PowerShell, load shell registration, and diagnose missing command or task-selector suggestions.
---

# Completions

Press Tab in Zsh or PowerShell to see dotfiles commands, flags, and tasks
that match your configuration. The shell asks the running CLI for suggestions
so there's no separate list of task names to maintain.

| Task detail | Value |
|---|---|
| Selector | `completions` |
| Commands | `update` |
| Availability | Linux (zsh) or Windows (PowerShell) |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Repository](repository.md) |
| Implementation | [shell/completions.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/shell/completions.rs) |

## What it does

Writes the registration for your platform. When you also select repository
sync, generation waits for it to finish.

- Linux: `symlinks/config/zsh/completions/_dotfiles` **inside the checkout**.
- Windows: `~/.config/powershell/profile.d/dotfiles-completions.ps1`.

This task does not install the shell itself or manage its profile symlinks.

The running CLI generates these files, so don't edit them directly. On Linux,
Zsh finds the file through the linked [completion directory](../guides/application-settings.md#completion).
On Windows, the [PowerShell profile](../guides/windows-and-wsl.md#powershell-configuration)
loads the registration. Bash doesn't receive dotfiles completion from this task.

## Preview and apply

Preview where the generated registration will be written:

```sh
dotfiles update --only completions --dry-run
```

Expect the zsh path inside the checkout on Linux or the PowerShell profile
fragment in your home directory on Windows. Resolve any destination read error
or unexpected symlink before applying. If the update warns that the file changed
while it was being generated, save any local edits elsewhere before retrying
since the next update regenerates it.

### Check missing suggestions

In a new shell, type `dotfiles update --only` followed by a space and
press Tab. If no commands complete, check the registration and the startup
file your shell loads. If only task names are missing, run `dotfiles list`
with the same profile and overlay. Completion won't prompt for a profile.

## Removal

Removal leaves the generated file in place. Delete it manually if
you no longer want completions, and make sure your shell profile does not still
expect it.
