---
title: Manage home links
description: Add a home link, check its source and destination, back up a conflicting file, and restore the original without overwriting tracked settings.
---

# Manage home links

A home link lets an application read a file from your checkout at its usual
location in your home directory. If the file is already linked, edit its
source and reload the app. Editing through the link changes that same file,
which may be in a [private overlay](private-overlays.md).

If setup found a file in the way, [back it up](#back-up-and-restore-a-file)
before moving it aside. To see which declaration owns a path, use
[path lookup](../reference/path-lookup.md).

## Add a home link

This example assumes you've [installed the launcher](quickstart.md#5-verify-the-installation)
and selected a profile. It links one new file, but the Symlinks task
checks and applies **all active links**.

Create `symlinks/config/example.conf` in your checkout with some non-sensitive
text. In [conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml),
add `"config/example.conf",` on its own line inside the existing `symlinks`
list under `[base]`. This [category](../reference/configuration-files-and-paths.md#category-sections)
applies to both profiles. For a machine-specific change, use a private overlay instead.

Check the source, inspect the destination, then preview the task:

```sh
dot check -o symlink-sources
dot why .config/example.conf
dot -n -o symlinks
```

| Step | What to look for |
|---|---|
| Check | Missing sources, including those in inactive categories. Fix errors before continuing. |
| Lookup | The source should be your new file and the target `~/.config/example.conf`. The [leading dot](../reference/configuration-files-and-paths.md#path-conventions) is added automatically. |
| Preview | Check **all active links**, not just the one you edited. [Back up](#back-up-and-restore-a-file) any conflicts you intend to move aside, then preview again. |

When the plan is correct, run `dot -o symlinks`. Repeat the lookup and
confirm **Up** says `already linked` for the expected source.

To undo this example, verify the home path still links to your example file,
then delete just that link before removing the list entry and source file.
[Deleting a declaration alone](../reference/configuration-files-and-paths.md#removing-declarations)
leaves the link in place.

## Back up and restore a file

Before applying dotfiles for the first time, back up any existing file at a
path you plan to manage. On Linux, for example, back up `~/.config/git/config`
if it exists and is readable:

```sh
backup_dir=$(mktemp -d "$HOME/dotfiles-backup.XXXXXX") &&
cp -pL "$HOME/.config/git/config" "$backup_dir/config" &&
cmp "$HOME/.config/git/config" "$backup_dir/config" &&
printf 'Backup: %s\n' "$backup_dir/config"
```

Continue only if the command prints the backup path. Passing `-L` copies the
contents even if the source is a symlink. To restore that exact link later,
record its target with `readlink` as well. Back up any other targeted files
separately, including files included by your Git config. On Windows, copy the
resolved file contents to a separate backup folder and record any original
symlink target.

To restore the original later:

1. Stop selecting the link in `conf/symlinks.toml` and any contributing
   overlay. `dot rm` would copy the **current managed contents**, not
   recover the original.
2. Check where the installed link points and move the link itself aside.
   **Do not copy a backup onto an active symlink**: that overwrites the
   tracked file. Copy the saved contents to the now-vacant path, or recreate
   the original symlink after checking its recorded target still exists.
3. In the repository where the identity matters, run
   `git config --show-origin --get user.name`. Check the value *and* the
   file it came from before discarding your backup.
