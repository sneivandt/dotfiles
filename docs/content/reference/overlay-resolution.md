---
title: Overlay resolution
description: Resolve private overlay paths, check when a selection persists, and look up merge keys, ordering and conflicting declarations.
---

# Overlay resolution

An overlay replaces matching declarations, not the files already on disk.
To change an existing link, follow [Switch an installed link](../guides/private-overlays.md#switch-an-installed-link).

## Selection and persistence

Dotfiles resolves the overlay path in this order:

1. `--overlay "$overlay_path"` on the command line
2. A nonempty `DOTFILES_OVERLAY` environment variable
3. The repository-local Git setting `dotfiles.overlay`

Relative paths supplied by flag or environment start at your **current
working directory**. A relative path set manually in Git starts at the
main checkout. The directory must already exist.

Updates, removals, and checks save an explicit `--overlay` as an absolute
path once configuration loads, even during previews. A repository-only
update saves it at startup without loading TOML. Listing tasks, viewing a
graph, inspecting a path, or choosing an overlay through the environment
never saves the path.

### Linked worktrees and read-only overlays

- **Linked Git worktrees:** Passing a linked worktree (where `.git` is a file)
  to `--overlay` asks for interactive confirmation (defaulting to no) and is
  rejected in unattended or CI runs. Prefer a primary checkout for unattended
  overlays.
- **Locking and read-only overlays:** Updates, removals, and checks
  coordinate Git overlays with account-local locks. You can inspect or apply a
  read-only overlay with `dot --no-git-sync`, though syncing it with Git
  requires write access to its Git metadata.

## Merge rules

Missing optional config files in an overlay contribute nothing. If an
overlay file or its `conf/` directory is a broken symlink, however, loading
stops with an error rather than silently falling back to the main checkout. Fix
the broken target or remove the stale link before retrying.

When an active overlay entry targets the same package, destination, or setting
as a main entry, the overlay entry replaces the main one. Matching is by the
effective resource key below, not by section header or array index:

| Configuration | Entries match by |
|---|---|
| Packages | Package name (case-insensitive on Windows) |
| Symlinks | Normalized home target after glob expansion |
| Git config | Key (case-insensitive section and variable, case-sensitive subsection) |
| Agent settings | Harness and exact, case-sensitive key |
| Registry | Case-insensitive key path and value name |
| Permissions | Normalized home-relative path |
| Login shell | The current account, regardless of shell name |
| Systemd units | Scope and exact unit name |
| System files | Normalized destination path |
| VS Code extensions | Case-insensitive extension ID |

Unmatched main entries stay in order, followed by new overlay entries. System
configuration files are the one ordering exception: a replaced destination
keeps its original position from the main config so prerequisite files still
apply before files that activate them, while brand-new destinations append at
the end. Missing or empty overlay files never erase base entries, and inactive
overlay categories cannot override active main entries.

Every replacement takes the **entire overlay entry** (with sources still
relative to the overlay) rather than merging two symlink files line by line.
Each repository is validated on its own before replacements are merged.

APM YAML fragments follow their own filename-based
[fragment merge rules](apm-packages.md#fragment-merge-rules) rather
than TOML overlay precedence.

### Conflicting desired state

Duplicate rules depend on the resource. [Symlinks](symlinks.md#configuration)
and [system files](system-files.md#configuration) reject duplicate
active destinations within one repository, even for identical entries.
The following settings allow repeated declarations only if they agree.
An overlay cannot hide a conflict within the main checkout:

- **Git settings (`git.conflicting-values`):** matching normalized keys must
  have identical literal values.
- **Windows registry entries (`registry.conflicting-values`):** matching
  case-insensitive key paths and value names must agree in both type and data
  (stops loading on Windows; reported by `dot check` off Windows).
- **Systemd units (`systemd.conflicting-values`):** matching scope and unit
  names must agree on both `enabled` and `graphical`.
- **[Login shell](login-shell.md):** all active sections in one
  repository must name the same shell.
- **Agent settings (`agent-settings.conflicting-values`):** matching harness
  and exact keys must have identical values, and
  [overlapping parent/child keys](agent-settings.md#configuration)
  must agree both within a repository and after merging.

Inactive categories for Git settings, systemd units, login shells, and agent
settings are excluded from these active-value conflict checks.
