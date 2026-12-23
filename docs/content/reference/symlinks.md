---
title: Symlinks
description: Link home-directory configuration to tracked sources, resolve existing-file conflicts, and preserve current contents when removing managed symlinks.
---

# Symlinks

A symbolic link points from your home directory to a file or directory in
the checkout. There's only one copy. Editing the source or pulling changes
from Git changes what your application reads without another dotfiles
update. Some applications reload immediately. Others need a restart.

| Task detail | Value |
|---|---|
| Selector | `symlinks` |
| Commands | `up`, `rm` |
| Availability | Configured links |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Developer Mode](developer-mode.md) during update |
| Implementation | [files/symlinks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/files/symlinks.rs) |

## What it does

Links sources from each declaring repository's `symlinks/` directory into your home
directory, preserving overlay origins.

Existing files, directories, and unrelated links are left untouched and reported
as conflicts rather than merged into the source. Back up and move conflicting files
aside before applying.

On Windows, preview lists planned file links even if your account can't
create them yet. Applying checks your original account's permissions after
[Developer Mode](developer-mode.md) runs, if selected. If file links are
unavailable, dotfiles reports pending file links as unmet but can still create
directory junctions and recognize correct links. It rejects Git symlink
placeholders checked out as plain files.

## Configuration

Each declaration in
[conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml)
pairs a source file or directory with a home destination. Both profiles
select this Git configuration:

```toml title="conf/symlinks.toml"
[base]
symlinks = ["config/git/config"]
```

| Part | In this example |
|---|---|
| Declaration | `"config/git/config"` in `conf/symlinks.toml` |
| Source to review or edit | [symlinks/config/git/config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config) |
| Destination in your home | `~/.config/git/config` |
| What applying does | Creates a link from the home destination to the source in this checkout |

Edit the source file to change a Git preference. Removing the declaration stops future
updates from selecting that link, without removing an already-installed link.

Linking an entire directory automatically exposes future files added inside it, while
linking individual files keeps ownership narrow at the cost of declaring each new file.
Choose that boundary deliberately when an application writes its own files into the
same directory. Linux's
[symbolic link reference](https://man.archlinux.org/man/symlink.7.en) covers
link resolution, and [Windows and WSL](../guides/windows-and-wsl.md#developer-mode-and-symlinks)
explains Windows symlinks, junctions, and checkout requirements.

### Source and target paths

A plain string names a source and derives a dot-prefixed home target:

```toml
[base]
symlinks = ["config/git/config", "ssh/config"]
```

The table form takes both `source` and `target`, which is useful for Windows paths
or sharing one source across multiple destinations:

```toml title="conf/symlinks.toml (excerpt)"
[linux]
symlinks = [
  "vim",
  { source = "vim", target = ".config/nvim" },
]
```

Paths must stay inside their respective roots: sources under the declaring repository's
`symlinks/` and targets under home. Absolute paths, `..`, and entries naming the root
itself are rejected; `./bashrc` normalizes to the same target as `bashrc`.

Dotfiles always installs application links under `~/.config` when the
declaration targets that directory. Leave `XDG_CONFIG_HOME` unset or point
it there. A different location fails both validation and link installation.
Removal still uses the declared home paths so you can recover.

### Conflicts and redirected destinations

Two active entries in one repository cannot claim the same target or overlapping
parent/child targets. An overlay can override an exact main target, though it cannot
turn a parent/child conflict into a valid pair. Target comparison normalizes separators
and `.` components, ignores case on Windows, and rejects targets that alias their own
source through existing directory links.

If an existing parent link redirects a destination outside home, dotfiles reports the
resolved path and skips the entry. Set `allow_external_target = true` on the table entry
only when you intend to manage that location, keeping `target` relative to home; the
opt-in applies to both installation and removal.

Even with that opt-in, dotfiles never places a home entry inside the public or overlay
`symlinks/` tree. If a parent directory is still linked into an old layout,
move that link aside and create a real home directory before retrying rather than
deleting the directory the link points to.

### Glob patterns

Use a standalone `*` path segment to link entries individually. For example, if
you maintain theme files under `symlinks/config/example-app/themes/`:

```toml title="conf/symlinks.toml (illustrative example)"
[base]
symlinks = ["config/example-app/themes/*"]
```

An entry named `dark.toml` maps to `~/.config/example-app/themes/dark.toml`.
The application name is illustrative; the pattern requires real source entries.

This syntax is intentionally narrower than shell globs:

- `*` matches one full path segment, including dot-prefixed names.
- Partial patterns like `*.yml` and recursive `**` are rejected.
- Expansion does not descend through symlinked directories.
- Zero matches, or a matched filename that is not valid UTF-8, is an error.
- Matches are sorted and checked for target conflicts after category filtering.

An explicit target can include captures as long as `source` and `target` have the
same number of `*` segments, which are substituted in order:

```toml title="conf/symlinks.toml (alternative target)"
[base]
symlinks = [
  { source = "config/example-app/themes/*", target = ".local/share/example-app/themes/*" },
]
```

This alternative sends the same source entries to
`~/.local/share/example-app/themes/`. Pick the path the application actually reads;
explicit targets do not receive an extra leading dot.

## Preview and apply

To inspect **one** destination, use `dot why .config/git/config`
with the home-relative path you want to check. For a linked directory,
you can also look up a path inside it. For example, on Linux,
`dot why .config/nvim/init.vim` shows the corresponding source file and
the directory link that an update or removal would affect.
To preview **all** active links:

```sh
dot -n -o symlinks
```

Review each source and home destination, especially explicit targets and
paths redirected by parent links. If the destination is occupied,
[back it up](../guides/manage-home-links.md#back-up-and-restore-a-file), move
only the conflicting entry aside, and preview again. Changing a declaration
doesn't retarget an existing link, even if its old source is gone.
After [applying](task-reference.md#preview-and-apply),
repeat the lookup and confirm the intended source and `Up: already linked`.

## Removal

Removal replaces matching managed links with local copies of their current source
contents (`copy <home path> from <source>`). Existing ordinary files and
directories stay untouched, and missing targets stay missing unless you pass
`--copy-missing`. Keep the original profile, overlay, sources, and declarations
available until removal completes.

Copy and safety behavior:

- Links pointing directly to their configured checkout entries become independent
  copies; links reached through another home path are left alone.
- Hard links within a copied directory continue sharing a file inside that copy.
- Nested symlinks are preserved, and a directory link stays in place if copying it
  would relocate a relative link pointing outside the copied tree.
- Ownership is rechecked right before replacement, so a link retargeted after
  inspection is preserved. If another process replaces a target during removal,
  keep the new entry and review the recovery path dotfiles prints.
- On Linux, copies are staged privately, preserve sparse-file holes when the
  source filesystem reports those extents, and copy source permissions, `user.*`
  extended attributes, and ACLs (`system.posix_acl_*` and `system.nfs4_acl`)
  while skipping host-managed security labels and capabilities. Removal leaves
  the managed link in place if a staged entry ends up with a different owner or
  group from its source, or if a preserved ACL or extended attribute cannot be
  copied; it never requests elevated privileges to change ownership.
- On Windows, removal leaves the managed link in place if it cannot verify that
  the copy matches the source's access policy, or if the source is encrypted
  (including entries inside a linked directory). With `--copy-missing`, the
  target stays absent on refusal. Do not loosen source permissions to force removal.

```sh
dot rm -n -o symlinks
```

Review the preview before re-running without `-n`. Add `--copy-missing`
to both preview and apply only if you also want source copies created at absent
targets. Remember that removal detaches live sources rather than restoring a backup.

If you reinstall links later, the local copies count as existing files or
directories, even when their contents still match the sources. Compare and
preserve any edits, move only the copies you intend to replace aside, and
preview the links again.

If a removal or link replacement was interrupted, dotfiles blocks changes to
that target and reports a recovery directory. Once no run is active, inspect
the target and the saved `original` entry. If the target is absent, move
`original` back to the target path. If both exist, keep the target and move
`original` somewhere safe. Remove the recovery directory only when it is
empty, then retry.
