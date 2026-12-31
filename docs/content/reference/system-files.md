---
title: System files
description: Merge TOML, JSON, INI, and PAM fragments into administrator-owned Linux files below /etc while preserving unrelated settings and file ownership.
---

# System files

Dotfiles merges configuration fragments into administrator-owned Linux
files under `/etc`. Unlike a home link, a merge leaves the destination
file independent of the checkout. The format determines which keys or
rules change. Unrelated settings stay in place.

| Task detail | Value |
|---|---|
| Selector | `system-files` |
| Commands | `up` |
| Availability | Linux with configured fragments, outside CI |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) |
| Implementation | [system/system_files.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/system_files.rs) |

## What it does

On Linux outside CI, merges declared `system/` fragments into files under `/etc`.
TOML, JSON, INI, and PAM follow different ownership rules, so review the
[configuration format](#configuration) before editing fragments.

Malformed or non-regular destinations fail, and missing PAM service files are never
created. Merging preserves an existing file's owner, group, and permissions, while
newly created files default to `root:root` and mode `0644`. Assessment and dry-run
never elevate to read protected files: if permissions block inspection, preview notes
that privileged assessment is needed and apply assesses and merges inside a scoped
root process. Both original and merged contents remain in a private staging directory
beside the destination rather than in user-owned temp files or command output.

## Configuration

Edit
[conf/system-files.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/system-files.toml).
Use structured fragments rather than home symlinks for administrator-owned files.
For an illustrative application that reads `/etc/example-app/settings.toml`,
add this declaration:

```toml title="conf/system-files.toml (example)"
[linux]
files = [{ source = "example-app/settings.toml", merge = "toml" }]
```

Create the matching fragment in the declaring repository:

```toml title="system/example-app/settings.toml (example)"
[logging]
level = "warn"
```

Applying this example manages `logging.level` while keeping unrelated keys intact.
The application and key are illustrative rather than files dotfiles requires every
machine to have; substitute the real application's format and keys.

Specify both a source and a merge strategy. The source is relative to the
declaring repository's `system/` directory. By default the same relative
path is used under `/etc`. To choose a different destination, set `target`
to an absolute path under that directory.

Neither path may contain `..`. The resolved destination must stay under
`/etc`. Only root may own or write to its parent directories. Two active
entries in one repository can't share a destination. One destination can't
be a parent of another, even across repositories.

### Choose a merge strategy

| Strategy | What the fragment manages |
|---|---|
| `toml` | Keys, recursively merging tables |
| `json` | Keys, recursively merging objects while replacing arrays as a whole |
| `ini` | Assigned keys and bare flags within sections, including Pacman options |
| `pam` | Updates existing module rules in place or appends new rules to their stack |
| `create-only` | Installs exact text at a missing path; accepts identical files and refuses to replace different ones |

Unrelated settings stay intact. TOML merges preserve comments and formatting around
existing keys, though managed values and newly added keys may reformat. JSON
fragments and destinations must contain a top-level object without duplicate keys;
merged JSON is pretty-printed without rounding large IDs or precise decimals.
For managed numbers, the exact spelling in the fragment wins, so `1.0` can
replace `1.00`.

TOML, JSON, and INI fragments are validated even when the destination does not
exist yet.
INI fragments cannot assign conflicting values to the same key in one section
(identical repeated assignments are permitted). Keys and section names must be
non-empty, section headers need matching non-nested brackets, and bare flags such as
`Color` are valid inside a section. If an installed INI file has a malformed section
header, repair that line before retrying because dotfiles cannot tell which section
owns the lines after it.

### Arch package cache retention

The Arch package cache timer uses a create-only drop-in and environment file.
Because systemd accumulates `EnvironmentFile=` directives, treating them as plain INI
keys could drop administrator settings; the drop-in instead adds a file that sets only
`PACCACHE_ARGS` without resetting the list.

Ordering and overrides follow these rules:

- The environment file is installed before the drop-in, so an interrupted run leaves
  the service using its previous configuration.
- An overlay can replace the environment file without moving it after the drop-in,
  since system-file overrides keep their main declaration's position.
- Once the drop-in is active, a missing policy file skips cleanup rather than falling
  back to other retention defaults.

If the task reports a conflict, compare the installed files under
`/etc/systemd/system/paccache.service.d/` with their tracked sources. An older
version of `retention.conf` reset the list with an empty `EnvironmentFile=`
directive. Back it up outside the active drop-in directory before installing
the tracked version. Keep local overrides in a separate drop-in.
Retry the task, then
[reload the service manager and preview the retention policy](../guides/package-management.md#arch-mirrors-and-package-cache).

### PAM login and session rules

PAM merges require an existing service file containing a stack of the same type as each
fragment rule. Unrecognized facilities or control names in fragments are rejected, and
existing rules keep their position. When several rules in a stack share a module path,
dotfiles leaves all of them untouched if one matches the fragment, and otherwise stops
so you can decide which rule should change. It also refuses to append rules to a stack
with a numeric jump (such as `success=1`) until you review the installed stack.

If the same module appears under different paths in a stack, specify the exact path in
your fragment before retrying. Dotfiles ignores blank lines and full-line comments in
fragments; a fragment may repeat an identical rule but can assign only one rule per
facility and module path.
The [PAM merge implementation](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/resources/system_file/merge_pam.rs)
and its [tests](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/resources/tests/system_file_pam.rs)
cover detailed rule matching and placement.

**These are privileged changes, not reversible patches.** An overlay replaces the
entire entry for a matching destination, including its source and strategy, and
removing a declaration never restores previous contents.

Pick the merge strategy from the file's actual format rather than its extension alone.
In particular, PAM (Pluggable Authentication Modules) rules govern login and session
authentication, and their order matters. Read the
[PAM configuration manual](https://man.archlinux.org/man/pam.d.5.en) before editing
PAM fragments, and keep a recovery path that does not depend on the login flow you are
changing. If a rule change ever breaks authentication, use an existing administrator
session or recovery environment to restore a known-good copy. For WSL-specific system
files and restart rules, see [Windows and WSL](../guides/windows-and-wsl.md).

## Preview and apply

Preview every selected destination. Include `--verbose` for a bounded
diff of files readable without elevation. Omit it to see just the paths.

```sh
dot -n -o system-files -v
```

1. Compare each destination with its fragment and current contents. A
   missing diff doesn't mean a file is unchanged. Resolve malformed files
   and unsafe paths before retrying.
2. Back up affected files. For authentication changes, keep an independent
   way to restore access before [applying the merge](task-reference.md#preview-and-apply).
3. Inspect the merged files and confirm the application has reloaded them.
   For WSL, follow the [restart procedure](../guides/windows-and-wsl.md#restart-and-verify-wsl).

## Removal

Removing a declaration leaves the merged file untouched because this task does not save
an undo patch or restore earlier contents. Restore from a reviewed backup or edit the
file directly while keeping unrelated administrator settings intact.
