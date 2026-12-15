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

Writes the shell completion registration after repository synchronization:

- Linux: `symlinks/config/zsh/completions/_dotfiles` **inside the checkout**.
- Windows: `~/.config/powershell/profile.d/dotfiles-completions.ps1`.

This task does not install the shell itself or manage its profile symlinks.

Writing the file is only half of the setup: your shell still has to load it.
There is no TOML declaration because the running CLI generates its own
registration. If completion does not appear after an update, open a new shell
and check the managed profile's
[completion setup](../guides/application-settings.md#completion), or consult
the [completion system manual](https://man.archlinux.org/man/zshcompsys.1.en)
for zsh's function-search rules. Avoid editing the generated file directly;
update the CLI metadata or selected configuration instead.

## Preview and apply

Preview where the generated registration will be written:

```sh
dotfiles update --only completions --dry-run
```

Expect the zsh path inside the checkout on Linux or the PowerShell profile
fragment in your home directory on Windows. Resolve any destination read error
or unexpected symlink before applying. If the update warns that the file changed
while it was being generated, save any local edits elsewhere before retrying
since the next update regenerates it. Afterward, open a new shell and press Tab
after `dotfiles update --only `.

## Removal

Removal leaves the generated file in place. Delete it manually if
you no longer want completions, and make sure your shell profile does not still
expect it.
