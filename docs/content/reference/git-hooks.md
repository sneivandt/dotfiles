---
title: Git hooks
description: Install repository commit and maintenance hooks, honor core.hooksPath and linked worktrees, and preserve foreign or modified hooks.
---

# Git hooks

This task installs commit and maintenance [hooks](https://git-scm.com/docs/githooks)
only in the dotfiles checkout. For hooks that Git copies into new repositories,
see [Git templates](../guides/application-settings.md#git-templates).

| Task detail | Value |
|---|---|
| Selector | `git-hooks` |
| Commands | `update`, `remove` |
| Availability | Git checkout with hook sources |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Repository](repository.md) during update |
| Implementation | [git/hooks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/git/hooks.rs) |

## What it does

Copies extensionless entrypoints from [hooks/](https://github.com/sneivandt/dotfiles/tree/main/hooks/).
The shell helpers and pattern files run directly from the checkout. After
editing a copied entrypoint such as `pre-commit`, reinstall it. Helper edits
take effect immediately. If the destination is the tracked source itself,
Git runs it directly and removal leaves it untouched.

On Linux, update flags any hook Git cannot execute: restore
execute permission with `chmod +x hooks/pre-commit`, or point a repository-local
`core.hooksPath` at a separate copy directory.

Foreign or locally modified hooks are preserved and reported as conflicts, even when
their filenames match managed hooks. Back them up and move them aside before installing
a replacement; dotfiles never merges hooks. [Contributing](../development/contributing.md#git-hooks)
describes what each installed hook checks.

## Configuration

Git chooses the destination, not a TOML declaration. From the dotfiles
checkout, inspect the override and common Git directory:

```sh
git config --show-origin --get core.hooksPath
git rev-parse --git-common-dir
```

No output with exit status 1 from the first command means no override is set. Dotfiles
honors a repository-local `core.hooksPath` (resolving relative values from the
repository root) and otherwise uses the common Git directory's `hooks/`, including in
linked worktrees. An inherited shared override blocks installation until you set a
repository-local destination.

Dotfiles can adopt matching legacy copies. Keep the `.dotfiles-owned` hash
record beside each installed hook so later runs can verify ownership.

## Preview and apply

Preview the hook copies after checking the destination above:

```sh
dotfiles update --only git-hooks --dry-run
```

Confirm that the hook names and destination belong to this checkout.
If ownership or an inherited hooks path blocks installation, resolve that
conflict before [applying the change](task-reference.md#preview-and-apply).
Compare the installed entrypoints with their tracked sources afterward; a
successful copy does not guarantee that every optional analyzer is installed.
Check for [skipped analyzers](../guides/troubleshooting.md#analyzers-are-skipped)
when committing.

## Removal

Removal deletes only hooks whose ownership can be verified, leaving modified hooks,
unrelated filenames, and a destination pointing at the tracked source itself intact.
Preview with `dotfiles remove --only git-hooks --dry-run` before applying.

A missing `hooks/` directory does not block removal of recorded copies, whereas a
broken link or unreadable directory stops removal until you fix the directory error.

Removal stages each hook to a sibling `.dotfiles-removing` path and verifies the moved
entry before deleting it. If removal is interrupted, check that path: restore it to the
original hook name if the hook is missing, or if both exist, keep the current hook and
move the saved entry somewhere safe before retrying.
