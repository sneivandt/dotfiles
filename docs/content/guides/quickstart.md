---
title: Quickstart
description: Set up dotfiles on Arch Linux, Windows, or WSL. Choose a profile, preview your first update, and check the result with dot log.
---

# Quickstart

You don't need to install dotfiles to borrow a
[shell prompt](shells.md#prompts), [Git alias](git.md#try-a-git-alias-without-installing-dotfiles),
or [desktop shortcut](arch-desktop.md#everyday-shortcuts).

To try the setup on your machine, start at step 1 and choose where to stop:

- [Step 2: inspect one link](#inspect-one-link) to see where your Git
  settings would come from. The wrapper can download the CLI, but no tasks run.
- [Step 3: preview](#3-preview-the-selected-work) to see what a whole profile
  would change. A preview can save choices and run private overlay scripts.
- [Step 5: verify](#5-verify-the-installation) after installation. Check
  which command runs and whose name Git will put on commits.

Already installed? See [Everyday commands](everyday-commands.md) or
[link your first file](#add-a-home-link).

## 1. Clone into a permanent directory

Install **Git** to clone the repository. To run the published CLI, you
also need an authenticated **GitHub CLI** to
[verify the download](security-and-trust.md#build-provenance-verification).
You don't need Rust. On Linux, including WSL, verification can't read the
desktop keyring. If that's where your credentials are stored, supply
`GH_TOKEN` or `GITHUB_TOKEN` in the invoking environment, never in a tracked file.

| Published CLI | Also needed |
|---|---|
| Linux x86-64 or AArch64 | A POSIX shell, curl or wget, sha256sum, and flock |
| Windows x86-64 | [PowerShell](windows-and-wsl.md#requirements) and WinGet for package installation |

Open a terminal as your normal user. On Windows, use PowerShell. For
[WSL](windows-and-wsl.md#use-wsl), keep separate checkouts on Windows and
inside each Linux distribution. If you're [using a fork](#using-a-fork),
clone your fork instead and choose how to get the CLI before step 2.

```sh
git clone https://github.com/sneivandt/dotfiles.git
cd dotfiles
```

Keep this directory (the checkout). The installed command and
[links in your home directory](#inspect-one-link) point back to it.
Editing a linked file changes the copy in the checkout.
To [move the checkout or remove dotfiles](remove-or-move-dotfiles.md),
keep the original files available until you've checked the new paths or copies.

## 2. Review the configuration

Pick a [profile](profiles-and-categories.md) for the next step:

- **Base** sets up the terminal, shell, and editors.
- **Desktop** includes base and adds graphical applications and settings.

Both can change system settings and install software on Arch Linux and
Windows. On other Linux distributions, install applications yourself.
Review the [package list](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml)
and [home links](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml),
especially these personal defaults:

| Applies to | Check before installing |
|---|---|
| Git | The linked file sets [my name and email](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config) and [rewrites push URLs](git.md). [Git templates](git.md#git-templates) can delete merged local branches in new repositories. |
| Coding agents | [Agent packages](ai-agents.md#deployment-targets) can install executable integrations. Managed Copilot App workflows run in autopilot mode. |
| Linux | Review [system files](../reference/system-files.md#configuration) and [services](../reference/systemd-units.md#configuration), especially the cleanup timers below. |
| Arch Linux | [Package recipes](../reference/package-recipes.md) run PKGBUILD code and replace Paru settings. |
| Windows | Review [registry preferences](windows-and-wsl.md#registry-settings) and [Developer Mode](windows-and-wsl.md#developer-mode-and-symlinks). |

::: warning Automatic file cleanup on Linux
Both profiles schedule daily cleanup of old files in `~/tmp`. The Arch
desktop also removes old captures from `~/screenshots`. Before applying,
move files you want to keep or [disable the timers](security-and-trust.md#automatic-file-cleanup).
Removing dotfiles later won't disable them.
:::

### Inspect one link

From the checkout, run the wrapper for your platform to see which file
would supply your Git settings. The wrapper can download the CLI, but
the lookup doesn't run tasks or overlay scripts, write a log, or save
a profile.

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh why .config/git/config -p base
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 why .config/git/config -p base
```

</template>
</PlatformCommands>

Read **Target** first. That's the path in your home directory. **Source**
is the file dotfiles wants it to point to. Check **Up** to see whether
the two are already connected:

| Up says | What it means |
|---|---|
| `create managed link` | The path is free. Applying will create a link, not a copy. |
| `already linked` | Edits to the source also change the file in your home directory. |
| `blocked` | Read the reason. If another file occupies the path, [back it up](#back-up-and-restore-a-file) before moving it aside. |

```mermaid
flowchart TB
    accTitle: How Git reads a managed configuration file
    accDescr: The declaration in conf/symlinks.toml tells update to create a home link at ~/.config/git/config. That link points to symlinks/config/git/config in the checkout, where you edit Git defaults.
    declaration["conf/symlinks.toml"] -->|update creates the link| home["~/.config/git/config"]
    home -->|points to| source["symlinks/config/git/config"]
```

Before installing the public file, [review your Git identity](git.md) or
[supply a private copy](private-overlays.md#replace-an-application-file).
If you chose a private copy, add `--overlay ../dotfiles-private` to the
lookup above and confirm the source changed. Use your actual overlay path
in the preview and apply commands too.

## 3. Preview the selected work

Run the wrapper again from the checkout. It defaults to an update.
The earlier lookup used base for that command only. If prompted now,
choose your profile. The CLI saves your answer once configuration loads.

::: warning A preview is not a sandbox
The wrapper can download the CLI. A preview can write a log and save your
profile. If you keep extra settings in a [private overlay](private-overlays.md),
a preview can also save its path and [run its scripts](everyday-commands.md#dry-run-scope)
as your user. Read any scripts first.
:::

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh -n --no-git-sync
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 -n --no-git-sync
```

</template>
</PlatformCommands>

`-n` requests a dry run. `--no-git-sync` keeps the checkout and overlay
at the versions you reviewed. Here's part of a Windows preview:

```text
Updating · dry run · desktop profile · Windows

⊘ VS Code extensions · skipped · VS Code CLI not found

~ Symlinks · planned
  link ~/.config/git/config → symlinks/config/git/config
```

Each task handles one part of setup. Here, Symlinks plans to create a
link for Git. The indented line shows where it will point. VS Code
extensions can't be installed yet because the editor's CLI is missing.

Before proceeding, check three things:

1. Does the header say `dry run` and show the right profile and overlay?
2. Do you want **every** planned change, including packages and services?
   To narrow the scope, [select tasks](everyday-commands.md#select-tasks)
   and preview again. Selecting Symlinks means all active links, not just Git.
3. Can you explain each skip or failure? [Resolve unexpected results](troubleshooting.md)
   before applying. A missing tool may become available during installation.

**If you're just exploring, stop here.** There's no need to run removal
after a preview. To see which choices will carry over, check the
[saved profile](profiles-and-categories.md#resolution-priority) and
[overlay](private-overlays.md).

## 4. Apply what you reviewed

::: warning Back up existing configuration first
Home links won't replace conflicting files, directories, or unrelated links.
[Back up](#back-up-and-restore-a-file) anything you want to move aside,
including conflicting [Git hooks](../reference/git-hooks.md). On Arch,
back up `paru.conf` too. Keep backups outside managed and temporary directories.
Preview again after resolving conflicts.
:::

**These commands apply the full profile.** If you customized the preview,
repeat your own command without `-n`. Keep all other options. The CLI checks
current state again.

Installing a missing Arch package can upgrade the whole system. On Windows,
check [which task needs elevation](windows-and-wsl.md#elevation) before
approving a prompt. Removal won't uninstall packages or restore old settings.

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh --no-git-sync
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 --no-git-sync
```

</template>
</PlatformCommands>

Check the final summary for skipped work even if the command succeeded.
If setup stopped partway through, [inspect that run](troubleshooting.md#recover-from-a-partial-update)
before retrying. Completed changes stay in place.

## 5. Verify the installation

Open a new shell. The launcher lets you run `dot` from any directory
instead of calling the wrapper yourself. Check the launcher and Git link,
or just the integrations you selected if you [limited the update](everyday-commands.md#select-tasks).

<PlatformCommands>
<template #linux>

```sh
command -v dot
readlink "$HOME/.config/git/config"
```

</template>
<template #windows>

```powershell
Get-Command dot -All
Get-Item "$HOME/.config/git/config" | Select-Object FullName, LinkType, Target
```

</template>
</PlatformCommands>

- **Launcher:** look for `dot` in `~/.local/bin`. If it's missing or runs
  Graphviz, [check command lookup](startup-problems.md#dot-is-missing-or-runs-graphviz).
- **Git:** the link should point into your checkout or overlay. Before
  committing, check both values in the repository where you'll work.
  Confirm they're yours and note which file supplies each one:

```sh
git config --show-origin --get user.name
git config --show-origin --get user.email
```

Run `dot log` to review your first update. For future updates and logs,
see [Everyday commands](everyday-commands.md).

## Add a home link

You can optionally add a home link for a new file. If a file is already linked, edit
its source and reload the app instead. Editing through the home link
changes that same file, which may be in a [private overlay](private-overlays.md).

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

## Using a fork

The configuration comes from your fork, but a new fork has no release binaries.
If you trust this project's CLI to apply your fork's configuration, set the
release publisher in the terminal you'll use for setup:

<PlatformCommands>
<template #linux>

```sh
export DOTFILES_RELEASE_REPO=sneivandt/dotfiles
```

</template>
<template #windows>

```powershell
$env:DOTFILES_RELEASE_REPO = 'sneivandt/dotfiles'
```

</template>
</PlatformCommands>

The downloaded CLI uses its publisher for self-updates. Keep the variable in
your shell configuration if you want future wrapper downloads to use it too.
A fork that publishes compatible releases can use its own publisher instead.

To build from source, install the [build prerequisites](../development/contributing.md#source-builds)
and check the version from the checkout:

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh --build --version
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 --build --version
```

</template>
</PlatformCommands>

Build mode isn't saved: include `--build` on each wrapper or launcher command.
