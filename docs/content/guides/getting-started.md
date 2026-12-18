---
title: Getting started
description: Set up dotfiles on Arch Linux, Windows, or WSL. Choose a profile, preview your first update, and check the result with dot log.
---

# Getting started

This setup links files from your checkout into your home directory and can
install software and change system settings. To see the plan without applying
it, **stop after the [preview in step 3](#3-preview-the-selected-work)**.

To borrow individual settings, go straight to [Application settings](application-settings.md)
or [Arch desktop](arch-desktop.md). Already installed? See
[Commands and usage](commands-and-usage.md).

## 1. Clone into a permanent directory

Install **Git** to clone the repository and **GitHub CLI** to
[verify the download](security-and-trust.md#build-provenance-verification).
You don't need Rust for a published release.

| Published CLI | Also needed |
|---|---|
| Linux x86-64 or AArch64 | A POSIX shell, curl or wget, sha256sum, and flock |
| Windows x86-64 | [PowerShell](windows-and-wsl.md#requirements) and WinGet for package installation |

Open a terminal as your normal user. On Windows, use PowerShell. For
[WSL](windows-and-wsl.md#wsl), keep separate checkouts on Windows and
inside each Linux distribution. If you're [using a fork](#using-a-fork),
clone your fork instead and choose how to get the CLI before running the wrapper.

```sh
git clone https://github.com/sneivandt/dotfiles.git
cd dotfiles
```

Keep this directory. Your settings and the installed command will
[point back to it](commands-and-usage.md#move-a-checkout).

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
| Git | The linked file sets [my name and email](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config) and [rewrites push URLs](application-settings.md#git). [Git templates](application-settings.md#git-templates) can delete merged local branches in new repositories. |
| Coding agents | [Agent packages](agent-configuration.md#deployment-targets) can install executable integrations. Managed Copilot App workflows run in autopilot mode. |
| Linux | Review [system files](../reference/system-files.md#configuration) and [services](../reference/systemd-units.md#configuration). Daily cleanup can delete old files in [~/tmp](#automatic-cleanup). |
| Arch Linux | [Package recipes](../reference/package-recipes.md) run PKGBUILD code and replace Paru settings. Desktop also enables [screenshot cleanup](#automatic-cleanup). |
| Windows | Review [registry preferences](windows-and-wsl.md#registry-settings) and [Developer Mode](windows-and-wsl.md#developer-mode-and-symlinks). |

To see which file would supply your Git settings without running any
tasks, [inspect one link](#inspect-one-link).

## 3. Preview the selected work

Run the command for your platform from the directory you cloned. If
prompted, choose your profile. The CLI saves your answer once configuration
loads.

::: warning A preview is not a sandbox
The wrapper can download the CLI. A preview can write a log, save your
profile or overlay choice, and [run overlay scripts](commands-and-usage.md#dry-run-scope)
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

`-n` previews the update without applying it. `--no-git-sync` keeps the
checkout and overlay at the versions you reviewed. Look for `dry run`
and the right profile in the header. For example, on Windows with
`--no-symbols`:

```text
Up · dry run · desktop profile · Windows

SKIPPED VS Code extensions · VS Code CLI not found

PLANNED Symlinks
  link ~/.config/git/config → symlinks/config/git/config
```

Here the Git link is ready to create, but the extensions need the VS Code
CLI. Review the whole plan, including packages, services, and skips.
**If you're just exploring, stop here.**

## 4. Apply what you reviewed

::: warning Back up existing configuration first
Home links won't replace conflicting files, directories, or unrelated links.
[Back up](#back-up-and-restore-a-file) anything you want to move aside,
including conflicting [Git hooks](../reference/git-hooks.md). On Arch,
back up `paru.conf` too. Keep backups outside managed and cleanup paths.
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

Open a new shell. Check the launcher and Git link, or just the integrations
you selected if you [limited the update](commands-and-usage.md#select-tasks).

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
  Graphviz, [check command lookup](troubleshooting.md#dot-is-missing-or-runs-graphviz).
- **Git:** the link should point into your checkout or overlay. Before
  committing, run `git config --show-origin --get user.email` in the
  repository where you'll work. Confirm the email is yours.

## After setup: updates and logs

Read the [log of your first update](commands-and-usage.md#logs) while it's
still the latest run. Look for skipped tasks as well as changes:

```sh
dot log
```

For future [updates](commands-and-usage.md#update), you can run the launcher
from any directory. Unlike the setup commands above, a normal update also
syncs the checkout. A profile passed on the command line lasts only one run:
repeat it or [save a default](profiles-and-categories.md#resolution-priority).

## Inspect one link

From the checkout, inspect the Git destination for the base profile.
The wrapper can download the CLI, but the lookup doesn't run tasks or
overlay scripts, write a log, or save a profile.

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

Compare **Source** (the file Git would read) with **Target** (the path in
your home directory). If **Up** says `create managed link`, applying
will link those paths, not copy the file. Edits to the source will affect
Git immediately. If it says `blocked`, read the reason before moving anything.
To use your own identity, review the [Git settings](application-settings.md#git)
or use a [private overlay](private-overlays.md).

## Automatic cleanup

Both Linux profiles enable daily [~/tmp cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-home-tmp.service)
for files, links, and empty directories whose modification, metadata change,
and access times are all at least 8 days old.

Arch desktops also enable [~/screenshots cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-screenshots.service)
for top-level `YYYYMMDD-HHMMSS-PID.png` files last modified at least 31 days ago.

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
