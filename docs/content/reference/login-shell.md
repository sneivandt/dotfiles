---
title: Login shell
description: Set the Linux account's login shell to zsh, check shell availability and account state, and distinguish login settings from the current session.
---

# Login shell

Dotfiles sets Zsh as your Linux login shell for future sessions. It doesn't
switch your current shell or change the command your terminal launches.
For prompts, plugins, and startup files, see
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

As root, dotfiles changes the account with usermod. As a normal user,
it checks whether `sudo -n` permits that exact command. If that
requires authentication, interactive runs fall back to
[chsh](https://man.archlinux.org/man/chsh.1.en) and non-interactive
runs report unmet work.

## Preview and apply

Preview whether the account needs switching to zsh:

```sh
dotfiles update --only login-shell --dry-run
```

Resolve any missing executable, registration, or account-query error before
[applying](task-reference.md#preview-and-apply). Check the last field of
your account record for `/usr/bin/zsh` or `/bin/zsh`:

```sh
getent passwd "$(id -un)"
```

Log in again to use the new shell. If the record says Zsh but a new
terminal still starts Bash, check the terminal's startup command.

## Removal

Your account keeps its login shell after removal. Switch back through
your operating system's account tools if needed.
