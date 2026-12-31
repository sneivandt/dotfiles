---
title: Path lookup
description: Use dot why to find which source manages a home link or system file, inspect conflicts, and interpret the JSON result.
---

# Path lookup

`dot why` identifies the declaration behind a home link or system file
and reports what update and removal would do. Pass a **destination**,
not the source in the checkout. For example, use `.bashrc`, not
`symlinks/bashrc`. Relative paths start at home, not the current directory.

Use the same [profile and overlay](cli-reference.md#configuration-selection)
as the run you're investigating. If you haven't saved a profile, add
`-p base` or `-p desktop`. Examples below use Linux paths.

```sh
dot why .bashrc
dot why .config/nvim/init.vim
dot why /etc/pacman.conf
dot why .bashrc --format json
```

## Which paths match

The lookup also accepts absolute paths and home paths starting with `~/`.

For a home path, the CLI checks all active symlink targets for collisions.
A collision elsewhere can fail the command even if the requested path
matched. An absolute `/etc` path uses the system-file declarations instead.
Both lookups report an inactive declaration if only another profile or
category selects the path. No matching declaration is an error.

For a path inside a linked directory, the CLI shows the corresponding
source path as well as the owning link. For example, on Linux,
`.config/nvim/init.vim` maps to `symlinks/vim/init.vim`. **Up** and
**Rm** describe the whole `.config/nvim` link, not just that file.

## Read the result

**A successful lookup doesn't mean the change can proceed.** Read the
Up and Rm lines for any reason the action is blocked.

| Field | Meaning |
|---|---|
| Profile | Active profile name |
| Active overlay | Shown only when an overlay is active |
| Status | Explains why a declaration is inactive |
| Declaration | Path and section in the symlink or system file configuration |
| Source | Tracked source file or directory |
| Target | Declared home link or system destination |
| Requested path / Requested source | File inside a linked directory and its corresponding source |
| Up/Rm scope | For a nested path, the action applies to the directory link |
| Resolved target / Target blocked | Verified destination for an active home link, or why it couldn't be resolved |
| Merge strategy | How the [system file](system-files.md#configuration) will be updated |
| Permissions | Explicit [file permission rules](file-permissions.md#configuration) for the link target. For example, `ssh/config` in `chmod.toml` matches `dot why .ssh/config`. |
| Up | Current state, proposed action, inactive selection, or reason the update is blocked |
| Rm | Whether removal would copy the source, leave the target alone, or be blocked |

## Path lookup JSON

JSON output is one object, not JSON Lines. Read the boolean `active`
instead of parsing the status label. Optional fields are omitted when absent.
Except for `active` and `permissions` (an array of strings), all values
are strings. `up` and `rm` are descriptions, not exit codes.

| JSON fields | Contents |
|---|---|
| `kind`, `active` | Resource type (`symlink` or `system-file`) and whether it's selected |
| `profile`, `overlay` | Profile and optional overlay |
| `declaration`, `section` | File and section as separate strings |
| `source`, `target` | Declared paths |
| `requested_path`, `requested_source`, `action_scope` | For a nested lookup, the requested home path, corresponding source path, and scope (`directory link`) |
| `up`, `rm` | Actions for the current state |
| `resolved_target`, `target_blocked` | Optional resolved path or reason resolution failed |
| `merge_strategy`, `permissions` | Optional system-file merge strategy or nonempty array of permission rules |

For example, this isolated Linux checkout declares a home link that
doesn't exist yet. The absence of `overlay` means none was selected:

```json
{
  "kind": "symlink",
  "active": true,
  "profile": "base",
  "declaration": "/fixture/conf/symlinks.toml",
  "section": "base",
  "source": "/fixture/symlinks/bashrc",
  "target": "/fixture/home/.bashrc",
  "resolved_target": "/fixture/home/.bashrc",
  "up": "create managed link",
  "rm": "leave target as it is"
}
```

## Side effects

The [wrapper](wrapper-and-self-update.md) can download a missing CLI.
With an existing binary, a lookup runs no tasks, takes no run locks, requests
no elevation, writes no log, and saves no selections. Like a task listing, it
can still ask for confirmation of an explicit linked-worktree overlay.
