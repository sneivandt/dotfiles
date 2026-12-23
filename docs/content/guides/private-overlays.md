---
title: Private overlays
description: Keep private or machine-specific configuration outside the public repository, merge overlay declarations, replace installed links, and review script safety.
---

# Private overlays

An *overlay* is a separate directory or private repository that adds to the
public configuration. You can override one Git setting, link a different
file, or add work tools without editing the main checkout.

Choose the smallest change that fits. An overlay keeps files out of the
public checkout, but it isn't a secret store.

| What you need | What to put in the overlay |
|---|---|
| One preference, such as your Git editor | [One key](#create-an-overlay) in the matching TOML file |
| Your own version of a linked file | [A replacement file and its link declaration](#replace-an-application-file) |
| Extra software on a work machine | Just the additional entries in [conf/packages.toml](package-management.md#choose-packages) |

**Before installation**, substitute `./dotfiles.sh` on Linux or
`.\dotfiles.ps1` in PowerShell for `dot` below. Add `-p base` or
`-p desktop` if you haven't saved a profile.

## Create an overlay

Create `dotfiles-private` next to the main checkout and add a `conf`
directory inside it. Add only the files you need. Overlays use the same
[configuration formats](../reference/configuration-files-and-paths.md) and
[category rules](../reference/configuration-files-and-paths.md#category-sections) as the main repository. For
example, one file is enough to set your preferred Git editor:

```toml title="dotfiles-private/conf/git-config.toml"
[base]
core.editor = "nvim"
```

This tells Git to use Neovim. It doesn't install Neovim or replace the
linked Git file. From the main checkout, preview **all active global Git
keys**, including those from the main checkout. The preview **saves the
overlay path**. To avoid saving it, [list tasks instead](#select-and-preview).

```sh
dot -n --overlay ../dotfiles-private -o git
```

Check the path and proposed global settings before repeating without
`-n`. In a repository where you want to use Neovim, run
`git config --show-origin --get core.editor`. Expect `nvim` unless a
more specific setting overrides it.

### Replace an application file

To replace the linked Git config, the overlay needs both a source file
and a declaration. If you created the overlay above, keep it and skip the
first command. Otherwise, from the main checkout, create a new sibling
directory in a POSIX shell:

```sh
mkdir ../dotfiles-private
```

Confirm the directory is yours and doesn't already contain a Git config
at the destination. Then copy the public file as a starting point. On
Windows, create the same folders and copy the file in File Explorer.

```sh
private=../dotfiles-private
dest="$private/symlinks/config/git"
mkdir -p "$private/conf" "$dest" &&
cp -i symlinks/config/git/config "$dest/"
```

Update `[user]` name and email in the copied file and review `[github]` and the
other defaults. Then create `../dotfiles-private/conf/symlinks.toml`:

```toml title="dotfiles-private/conf/symlinks.toml"
[base]
symlinks = ["config/git/config"]
```

Both declarations target `~/.config/git/config`, so dotfiles selects
the private file instead of the public one. It doesn't merge their contents.

From the main checkout, inspect the source without changing your saved overlay:

```sh
dot why .config/git/config --overlay ../dotfiles-private
```

Look for the private copy on the **Source** line. **Changing a declaration
doesn't retarget an installed link.** Check **Up** to decide what to do:

| Result | Next step |
|---|---|
| `create managed link` | On a fresh machine, return to [setup](quickstart.md#3-preview-the-selected-work) with the overlay selected. On an existing installation, preview below. |
| `already linked` | Check the effective Git identity. There's no link to replace. |
| `blocked` | Read the reason. If the old link occupies the destination, follow the steps below. |

### Switch an installed link

When you're ready to save this overlay, preview all active links:

```sh
dot -n --overlay ../dotfiles-private -o symlinks
```

Check the overlay path in the header. If the Git link still points to
the main checkout, expect a conflict. Inspect it before touching it:

<PlatformCommands>
<template #linux>

```sh
readlink "$HOME/.config/git/config"
```

</template>
<template #windows>

```powershell
Get-Item -LiteralPath "$HOME/.config/git/config" |
    Select-Object FullName, LinkType, Target
```

</template>
</PlatformCommands>

If the destination is an ordinary file or an unrelated link, stop and
identify its owner. For a link to the old checkout:

1. [Back up its contents](manage-home-links.md#back-up-and-restore-a-file)
   and record its target.
2. Move **only the symlink** aside. Leave the original source in place.
3. Repeat the preview. Apply without `-n` only when it proposes the
   private source and you want every other planned link too.

Verify both parts afterward:

1. Run `dot why .config/git/config` to confirm the source is in the
   overlay and the result says `Up: already linked`.
2. In a repository that uses this identity, run
   `git config --show-origin --get user.name` and check both the **value** and
   origin (Git may display the home symlink path rather than its resolved
   source, and a repository-local value can still override global settings).

Keep the overlay directory in place while its links are active, and keep your
backup until both checks pass.

## Select and preview

From the main checkout, inspect an overlay in `../dotfiles-private` (assuming a
profile is already saved; see [Quickstart](quickstart.md) otherwise):

::: warning Review overlay scripts before previewing
A full update preview can run the overlay's setup scripts in `--check` and
`--dryrun` modes. Read them first: they run with your user permissions, and
neither flag restricts what a script can do.
:::

```sh
dot list --overlay ../dotfiles-private
dot -n --overlay ../dotfiles-private
```

The first command lists tasks without saving your choice. The second saves
the overlay. Check its resolved path and the profile in the preview header.

Missing optional config files in an overlay contribute nothing. If an
overlay file or its `conf/` directory is a broken symlink, however, loading
stops with an error rather than silently falling back to the main checkout. Fix
the broken target or remove the stale link before retrying.

### Selection and persistence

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

For a one-off preview in a POSIX shell, set the variable for just that
command. This example previews only home links. It leaves the saved
overlay alone:

```sh
DOTFILES_OVERLAY=../dotfiles-private dot -n -o symlinks
```

Run `git config --local --get dotfiles.overlay` from the checkout to
inspect the saved path. It may differ from the one in the preview header.

<details>
<summary>Linked worktrees and read-only overlays</summary>

- **Linked Git worktrees:** Passing a linked worktree (where `.git` is a file)
  to `--overlay` asks for interactive confirmation (defaulting to no) and is
  rejected in unattended or CI runs. Prefer a primary checkout for unattended
  overlays.
- **Locking and read-only overlays:** Updates, removals, and checks
  coordinate Git overlays with account-local locks. You can inspect or apply a
  read-only overlay with `dot --no-git-sync`, though syncing it with Git
  requires write access to its Git metadata.

</details>

## Merge rules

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
[fragment merge rules](../reference/apm-packages.md#fragment-merge-rules) rather
than TOML overlay precedence.

### Conflicting desired state

Duplicate rules depend on the resource. [Symlinks](../reference/symlinks.md#configuration)
and [system files](../reference/system-files.md#configuration) reject duplicate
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
- **[Login shell](../reference/login-shell.md):** all active sections in one
  repository must name the same shell.
- **Agent settings (`agent-settings.conflicting-values`):** matching harness
  and exact keys must have identical values, and
  [overlapping parent/child keys](../reference/agent-settings.md#configuration)
  must agree both within a repository and after merging.

Inactive categories for Git settings, systemd units, login shells, and agent
settings are excluded from these active-value conflict checks.

## Overlay scripts

Reach for an overlay script only when none of the built-in declaration types
can express the work. Declare scripts in the overlay's `conf/scripts.toml` (the
main repository cannot define script tasks); each active entry becomes its own
task for both updates and removals.

See [Overlay scripts](../reference/overlay-scripts.md) for the schema, task
names, required script modes, and failure handling. Keep secrets out of
script output: it can end up in logs.

## Change or stop using an overlay

**If you want to detach managed links or run a script's removal action, do
that before switching overlays.** [Removal](../reference/task-reference.md#remove-tasks)
uses the current declarations and sources. Keep the old overlay intact until
you've checked the result. Packages, settings, services, and merged system
files remain in place unless you change them separately.

To switch overlays, specify the new path on your next update, removal, or
check. To use just the main checkout, clear the saved setting there:

```sh
git config --local --unset dotfiles.overlay
```

Unset `DOTFILES_OVERLAY` as well if it is set, since the environment variable
overrides the saved Git value.

For the Git example, run `dot why .config/git/config` without
`--overlay` to verify the main source is selected again. Detaching links
leaves copies that block new links, including any shared links you detached.
Preserve your edits, move aside only the copies you intend to replace, and
[preview the links](../reference/symlinks.md#preview-and-apply) again.
Check the Git identity before using it for commits.

If the wrong overlay is still selected, see
[Overlay is ignored](troubleshooting.md#overlay-is-ignored).
