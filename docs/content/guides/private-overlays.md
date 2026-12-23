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
[category rules](../reference/profile-resolution.md#category-sections) as the main repository. For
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

For a one-off preview in a POSIX shell, set the variable for just that
command. This example previews only home links. It leaves the saved
overlay alone:

```sh
DOTFILES_OVERLAY=../dotfiles-private dot -n -o symlinks
```

Run `git config --local --get dotfiles.overlay` from the checkout to
inspect the saved path. It may differ from the one in the preview header.

See [Overlay resolution](../reference/overlay-resolution.md) for path precedence,
linked worktrees and how to tell which entries replace one another.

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
