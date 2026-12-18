---
title: Getting started
description: Try dotfiles on Arch Linux, Windows, or WSL. Inspect a Git link, preview your first update, back up existing files, and verify the installation.
---

<script setup>
import { ref } from 'vue';
import PlatformCommands from '../../.vitepress/theme/PlatformCommands.vue';

const platform = ref('linux');
</script>

# Getting started

This is a personal setup, down to the name and email Git uses for commits.
If you want a prompt, editor shortcut, or theme, go straight to the files in
[Application settings](application-settings.md) or [Arch desktop](arch-desktop.md).
You don't need to install anything to borrow them.

To try the setup on your machine, clone the repository and
[inspect one home link](#inspect-one-link). For the full plan, continue
through [step 3](#3-preview-the-selected-work) and stop before applying.
Already installed? See [Commands and usage](commands-and-usage.md).

## 1. Clone into a permanent directory

For a published release, install Git and GitHub CLI first. The checkout's
wrapper downloads the CLI and uses GitHub CLI to [verify the release](security-and-trust.md#build-provenance-verification).
You don't need Rust.

| Published CLI | Also needed |
|---|---|
| Linux x86-64 or AArch64 | A POSIX shell, curl or wget, sha256sum, and flock |
| Windows x86-64 | [PowerShell](windows-and-wsl.md#requirements) and WinGet for package installation |

On Arch Linux and Windows, dotfiles can install applications for you. On
other Linux distributions, use your own package manager. For [WSL](windows-and-wsl.md#wsl),
follow the Linux steps inside each distribution and the Windows steps on the
host, with separate checkouts.

Clone the repository (or your fork) into a directory you intend to keep:

```sh
git clone https://github.com/sneivandt/dotfiles.git
cd dotfiles
```

Installed links and the launcher point back into this directory. If you
[move the checkout](commands-and-usage.md#move-a-checkout) later, you'll
need to repair those paths. For a fork or source build, choose
[how to get the CLI](#using-a-fork) before running the wrapper.

## 2. Review the configuration

Choose **base** for a terminal setup or **desktop** to add graphical
applications and settings. Both can install software and change system
settings. Your [profile and platform](profiles-and-categories.md) select
entries from the [package list](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml)
and [home links](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml).
Review these defaults before using either profile:

- **Git identity:** both profiles link `~/.config/git/config`. Check the
  [name and email](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config) and
  [HTTPS-to-SSH push rewriting](application-settings.md#git).
  Also review the [Git templates](application-settings.md#git-templates):
  new repositories can inherit hooks that delete merged local branches.
- **Arch packages:** installing one missing package can trigger a full
  system upgrade. [Recipe preparation](../reference/package-recipes.md)
  runs PKGBUILD code and replaces your Paru configuration. Back up any
  existing `paru.conf` before applying, even with the base profile.
- **Automatic cleanup:** both Linux profiles enable daily
  [~/tmp cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-home-tmp.service)
  for files, links, and empty directories whose contents, metadata, and access
  times are all at least 8 days old. Arch desktops also enable
  [~/screenshots cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-screenshots.service)
  for top-level `YYYYMMDD-HHMMSS-PID.png` files last modified at least 31 days ago.
- **System settings:** either profile can change privileged configuration. Inspect
  [system files](../reference/system-files.md#configuration),
  [services](../reference/systemd-units.md#configuration), and Windows
  [registry settings](windows-and-wsl.md#registry-settings).
- **Agent content:** packages can install executable integrations, and managed
  Copilot App workflows run in autopilot mode. Review
  [deployment targets](agent-configuration.md#deployment-targets).
- **Git hooks:** the [hooks in this checkout](../reference/git-hooks.md)
  are separate from Git templates. Back up any conflicting hooks before
  moving them aside.

### Inspect one link

From the checkout, run the wrapper as your normal user. Choose Linux or
Windows (PowerShell) once to switch all the examples on this page.
This first command can download and verify the CLI. The lookup itself
doesn't run tasks, execute overlay scripts, write a log, or save a profile.

<PlatformCommands v-model="platform">
<template #linux>

```sh
./dotfiles.sh explain .config/git/config -p base
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 explain .config/git/config -p base
```

</template>
</PlatformCommands>

Compare **Source** (the file Git would read) with **Target** (the path in
your home directory). If **Update** says `create managed link`, applying
will link those paths, not copy the file. Future edits to the source will
affect Git immediately. If it says `blocked`, read the reason before
changing anything. To use your own identity, review the
[Git settings](application-settings.md#git) or use a [private overlay](private-overlays.md).

## 3. Preview the selected work

In an interactive terminal, the CLI asks which profile to use if you haven't
selected one. It remembers your answer once configuration loads. To try a
profile just once or [run unattended](commands-and-usage.md#unattended-runs),
add `-p base` or `-p desktop` instead.

::: warning A preview is not a sandbox
If you use an overlay, read its scripts first: their check and preview modes
execute code as your user. The wrapper may download the CLI, and the CLI can
write a run log and save the selected profile or overlay. It does not apply
the planned configuration. See [Dry-run scope](commands-and-usage.md#dry-run-scope).
:::

Run from the checkout as your normal user. The wrapper defaults to an
update. Here `-n` previews it and `--no-git-sync` keeps the checkout and
overlay at the versions you reviewed.

<PlatformCommands v-model="platform">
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

Check the header for the profile, platform, and overlay. Here's part of a
Windows desktop preview with text labels instead of symbols (`--no-symbols`):

```text
Update · dry run · desktop profile · Windows

SKIPPED VS Code extensions · VS Code CLI not found

PLANNED Symlinks
  link ~/.config/git/config → symlinks/config/git/config
```

The Git link is ready to create, but the extensions won't install until
the VS Code CLI is available. Read the **whole plan**, including
packages, services, system files, failures, and skips. Add `--verbose` to
see unchanged tasks. To [narrow the preview](commands-and-usage.md#select-tasks),
append `-o symlinks`. That still selects every active home link, not just Git.

::: warning Back up existing configuration first
The Symlinks task leaves conflicting files, directories, and unrelated links in place.
If you want a managed link at one of those paths, inspect the existing entry,
[back it up](#back-up-and-restore-a-file), and move it aside. Keep backups
outside managed paths and cleanup directories. Repeat the preview and confirm
the planned destination and source before applying.
:::

## 4. Apply what you reviewed

**The commands below apply the full selected profile.** If you narrowed
your preview, use your own command and remove only `-n`. Keep any profile,
overlay, build option, and task filters. The CLI inspects the machine again
rather than replaying a saved plan.

Installing a missing Arch package can upgrade the whole system. On Windows,
check [which task needs elevation](windows-and-wsl.md#elevation) before
approving a prompt. Removal won't uninstall packages or restore old settings.

<PlatformCommands v-model="platform">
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

Open a new shell. For a full setup, check which command your shell finds
and where the Git link points. For a scoped update, check only the
integrations you selected.

<PlatformCommands v-model="platform">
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

1. The first command should resolve to the [launcher](../reference/launcher.md)
   in `~/.local/bin`, not Graphviz. If it doesn't, [check command lookup](troubleshooting.md#dot-is-missing-or-runs-graphviz).
2. The link should point to the source you inspected in the checkout or
   overlay. In a repository where you'll commit, check
   `git config --show-origin --get user.email` too. Another Git file can
   override the linked setting.
3. Run `dot list` to see tasks for your profile. If you chose a profile on
   the command line, repeat it here or [save a default](profiles-and-categories.md#resolution-priority).
   Neither the list nor `dot check` verifies installed state.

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
   overlay. `dot remove` would copy the **current managed contents**, not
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

<PlatformCommands v-model="platform">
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
and try `./dotfiles.sh --build --version` or `.\dotfiles.ps1 --build --version`.
Build mode isn't saved: include `--build` on each wrapper or launcher command.

## Where to go next

For routine maintenance, `dot` syncs the checkout and applies the
selected configuration. Commit local edits first, or keep `--no-git-sync`
while testing them. See [Commands and usage](commands-and-usage.md) for task
selection and logs, or [Configuration basics](configuration-basics.md) to
change what your next update will manage.
