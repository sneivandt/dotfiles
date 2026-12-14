---
title: Login shell
description: Set the Linux account's login shell to zsh, check shell availability and account state, and distinguish login settings from the current session.
---

# Login shell

The login shell is an account setting that chooses the shell for future login
sessions. It is distinct from a terminal application's command and from the
shell process already running. Dotfiles chooses zsh on Linux; its prompt,
plugins, and startup files are managed separately through
[application settings](../guides/application-settings.md#shell-configuration).

| Task detail | Value |
|---|---|
| Selector | `login-shell` |
| Commands | `update` |
| Availability | Linux, outside CI |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) |
| Implementation | [shell/login_shell.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/shell/login_shell.rs) |

## What it does

The task reads the account database with `getent passwd`, not `$SHELL`.
It accepts `/usr/bin/zsh` or `/bin/zsh` if the path is executable and
listed in `/etc/shells`. The choice of zsh is fixed, not a TOML setting.

If neither executable exists, the task reports unmet work. If zsh is
installed but neither path is registered, the task fails. It doesn't
install zsh or edit `/etc/shells`. When you select [Packages](packages.md)
too, the shell task waits for it before checking.

To change the account, dotfiles uses `usermod` as root. As a normal user,
it checks whether `sudo -n` permits the exact `usermod` command. If that
requires authentication, interactive runs fall back to
[chsh](https://man.archlinux.org/man/chsh.1.en) and non-interactive
runs report unmet work.

## Preview and apply

Preview whether the account needs switching to zsh:

```sh
dotfiles update --only login-shell --dry-run
```

Resolve any missing executable, registration, or account-query error before
[applying](task-reference.md#preview-and-apply). Confirm the new shell in
a fresh login session. The current terminal won't switch shells.

## Removal

Your account keeps its login shell after `dotfiles remove`. Switch back through
your operating system's account tools if needed.
