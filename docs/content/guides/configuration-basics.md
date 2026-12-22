---
title: Make your first change
description: Add a home link to symlinks.toml, check its source, preview active links, and verify that the new link points to your file.
---

# Make your first change

After [Quickstart](quickstart.md), try managing one more file in your home
directory. If the file is [already linked](quickstart.md#inspect-one-link),
edit the source and reload the app instead. Editing through the home link
changes that same file, which may be in a [private overlay](private-overlays.md).

A configuration entry that describes what dotfiles should manage is called
a declaration. Here the declaration tells dotfiles **where to create the
link**. The file at the bottom tells Git **which settings to use**.

```mermaid
flowchart TB
    accTitle: How Git reads a managed configuration file
    accDescr: The declaration in conf/symlinks.toml tells update to create a home link at ~/.config/git/config. That link points to symlinks/config/git/config in the checkout, where you edit Git defaults.
    declaration["conf/symlinks.toml"] -->|update creates the link| home["~/.config/git/config"]
    home -->|points to| source["symlinks/config/git/config"]
```

## Making a configuration change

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
| Preview | Check **all active links**, not just the one you edited. [Back up](quickstart.md#back-up-and-restore-a-file) any conflicts you intend to move aside, then preview again. |

When the plan is correct, run `dot -o symlinks`. Repeat the lookup and
confirm **Up** says `already linked` for the expected source.

To undo this example, verify the home path still links to your example file,
then delete just that link before removing the list entry and source file.
[Deleting a declaration alone](../reference/configuration-files-and-paths.md#removing-configuration)
leaves the link in place.
