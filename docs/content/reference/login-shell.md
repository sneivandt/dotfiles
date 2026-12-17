---
title: Login shell
description: Choose a Linux login shell in shell.toml, check executable and registration requirements, and verify the account setting for future sessions.
---

# Login shell

Dotfiles sets your Linux login shell for future sessions. It doesn't
switch your current shell or change the command your terminal launches.
For prompts, plugins, and startup files, see
[application settings](../guides/application-settings.md#shell-configuration).

| Task detail | Value |
|---|---|
| Selector | `login-shell` |
| Commands | `update` |
| Availability | Linux with an active declaration, outside CI |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) |
| Implementation | [shell/login_shell.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/shell/login_shell.rs) |

## Configuration

The default in [conf/shell.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/shell.toml)
is Zsh. To use Bash on one machine, put this in the same file in your
[private overlay](../guides/private-overlays.md):

```toml title="conf/shell.toml (overlay)"
[linux]
login = "bash"
```

Use an executable name, not a path or command. Start with an ASCII letter
or digit. The remaining characters can also include `.`, `_`, `+`, and `-`.
All active sections in one repository must agree. An active overlay choice
replaces the main choice. If neither repository selects a shell, the task
leaves the account alone.

## What it does

The task reads the account database with `getent passwd`, not `$SHELL`.
It accepts `/usr/bin/<name>` or `/bin/<name>` if the path is executable and
listed in `/etc/shells`. It doesn't search `PATH`.

If neither executable exists, the task reports unmet work. If the shell is
installed but neither path is registered, the task fails. It doesn't
install the shell or edit `/etc/shells`. When you select [Packages](packages.md)
too, the shell task waits for it before checking.

As root, dotfiles changes the account with usermod. As a normal user,
it checks whether `sudo -n` permits that exact command. If that
requires authentication, interactive runs fall back to
[chsh](https://man.archlinux.org/man/chsh.1.en) and non-interactive
runs report unmet work.

## Preview and apply

Preview whether the account needs switching:

```sh
dotfiles update --only login-shell --dry-run
```

Resolve any missing executable, registration, or account-query error before
[applying](task-reference.md#preview-and-apply). Check the last field of
your account record for the selected shell:

```sh
getent passwd "$(id -un)"
```

Log in again to use the new shell. If a terminal starts a different shell,
check the terminal's startup command.

## Removal

Your account keeps its login shell after removal. Switch back through
your operating system's account tools if needed.
