---
title: Git config
description: Manage global Git configuration values in .gitconfig from conf/git-config.toml while preserving user-managed settings and private overlay overrides.
---

# Git config

This task writes individual Git defaults to `~/.gitconfig` for your account.
The linked file supplies the [shared identity](../guides/security-and-trust.md#git-identity-and-push-urls)
and [aliases](#shared-git-aliases) separately. For checks
that run when you commit in this checkout, see [Git hooks](git-hooks.md).

| Task detail | Value |
|---|---|
| Selector | `git` |
| Commands | `up` |
| Availability | All platforms |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [git/git_config.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/git/git_config.rs) |

## What it does

Creates a regular `~/.gitconfig` when it is missing and applies values from
`conf/git-config.toml` there. This gives tools such as GitHub CLI a machine-local
file for settings they add, including HTTPS credential helpers. The shared
`~/.config/git/config` remains linked from the checkout. Set `GIT_CONFIG_GLOBAL`
to apply configured values to a different file.
The task updates repeated occurrences of managed keys and preserves unrelated entries.
Profile and overlay selections stay in repository-local configuration.

Each update publishes the selected settings together, so if staging one setting fails,
the global file keeps its original contents until you fix the error and retry.

On Unix, updates stage content privately and preserve the existing file's permissions,
creating new config files as owner-only. Dotfiles honors Git's `.lock` file: if another
process holds it, wait for it to finish and retry, and investigate any stale lock before
removing it.

When no active Git settings are declared, the task creates an empty
`~/.gitconfig` if needed. With `GIT_CONFIG_GLOBAL` set, an empty settings list
leaves the selected file untouched.

## Configuration

The tracked [conf/git-config.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/git-config.toml)
sets Windows defaults for long paths, symlinks, and the credential helper.
For example, this is the long-path entry:

```toml
[windows]
core.longpaths = "true"
```

Declare keys directly under category sections as dotted keys or nested tables;
leaf values must be strings, including booleans written as `"true"` or `"false"`.
Because these entries write to **global** Git configuration, avoid contradicting
the shared files under
[symlinks/config/git/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/git).
Included files stay untouched. Managed values are written to the global file after its
includes so scalar settings win, though this does not clear inherited entries for
multivalue settings such as `credential.helper`.

### Shared Git aliases

The [aliases file](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases)
comes from [Symlinks](symlinks.md), not this task. To borrow a Git alias
without installing anything, run `git -c "alias.st=status --short --branch" st`
in a repository. It shows the branch and changes for that invocation only.

### Check which value wins

To see why a setting is not taking effect, run this inside the affected repository:

```sh
git config --show-origin --show-scope --get-all core.longpaths
```

Replace the key with the setting you are diagnosing. The output shows included files and
repository overrides alongside the managed global value; no output with exit status 1
means the key is unset. Git's
[configuration reference](https://git-scm.com/docs/git-config) explains precedence,
multivalue settings, and supported keys.

## Preview and apply

Preview file creation and the global keys that need changing:

```sh
dot -n -o git
```

Review the proposed values and resolve configuration read errors rather than treating
them as absent keys. After [applying the reviewed change](task-reference.md#preview-and-apply),
run the origin-and-scope command above inside an affected repository to distinguish the
stored global value from repository or included overrides.

## Removal

Global Git values stay in place after their declarations are removed because this task
has no remove action. Change or unset keys deliberately with Git, keeping included files
and repository-local overrides in mind.
