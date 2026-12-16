---
title: Getting started
description: Install dotfiles on Arch Linux, Windows, or Windows Subsystem for Linux (WSL), choose a release or source build, back up existing configuration, and preview setup.
---

<script setup>
import { ref } from 'vue';
import PlatformCommands from '../../.vitepress/theme/PlatformCommands.vue';

const platform = ref('linux');
</script>

# Getting started

To try this setup, clone the repository, review the defaults, and run a
preview. **Stop after step 3** if you only want to see what would change.
The wrapper downloads and verifies the CLI, so you don't need Rust.

Just looking for a config? [Try a Git alias](application-settings.md#try-a-git-alias-without-installing-dotfiles)
or browse the [Arch desktop](arch-desktop.md) without installing anything.
Already installed? Go to [Commands and usage](commands-and-usage.md).

## Set up your machine

### 1. Clone into a permanent directory

Install Git and GitHub CLI first. The wrapper uses GitHub CLI to
[verify the release](security-and-trust.md#build-provenance-verification)
before dotfiles can install any packages.

| Published CLI | Also needed |
|---|---|
| Linux x86-64 or AArch64 | A POSIX shell, curl or wget, sha256sum, and flock |
| Windows x86-64 | [PowerShell](windows-and-wsl.md#requirements) |

On Arch Linux and Windows, dotfiles can install applications for you. On
other Linux distributions, use your own package manager. For [WSL](windows-and-wsl.md#wsl),
follow the Linux steps inside each distribution and the Windows steps on the
host, with separate checkouts.

Clone the repository (or your fork) into a directory you intend to keep:

```sh
git clone https://github.com/sneivandt/dotfiles.git
cd dotfiles
```

Keep this directory: installed links and the launcher point back into it.
If you cloned a fork or prefer a source build, choose [how to get the CLI](#using-a-fork)
before the first preview.
If its location must change later, use
[Move a checkout](commands-and-usage.md#move-a-checkout).

### 2. Review the configuration

Choose the base profile for the shared terminal setup, or desktop to
include workstation software and settings such as Hyprland on Arch Linux.
Either profile can change system settings. Your profile and operating system
determine [which configuration entries apply](profiles-and-categories.md).

For example, both profiles use the Git link in
[conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml),
which links `~/.config/git/config` to the tracked
[symlinks/config/git/config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config).
Read through its Git identity, defaults, and included files. Edit the tracked
source to change a preference, or edit the declaration to stop managing that
link (see [Symlinks](../reference/symlinks.md#configuration) for the
full example). Once installed, the link is live: Git reads the tracked file,
not a snapshot. For settings that should stay private, use a
[separate overlay](private-overlays.md).

Before applying for the first time, review these defaults carefully:

- **Git identity:** check the configured name, email, and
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
- **Git hooks:** back up any custom hooks that share managed filenames before
  [installing replacements](../development/contributing.md#installation-and-removal).

### 3. Preview the selected work

Open an interactive terminal in your checkout. If you haven't saved a profile,
the CLI asks you to choose one and remembers it once configuration loads.
For [unattended runs](commands-and-usage.md#unattended-runs), supply the profile
on the command line. Both previews below skip Git sync so you inspect the
checkout you just reviewed.

::: warning A preview is not a sandbox
If you use an overlay, read its scripts first: their check and preview modes
execute code as your user. The wrapper may download the CLI, and the CLI can
write a run log and save the selected profile or overlay. It does not apply
the planned configuration. See [Dry-run scope](commands-and-usage.md#dry-run-scope).
:::

Choosing a platform switches all the tabbed examples on this page.
On Windows, run PowerShell as your normal user rather than as Administrator.

<PlatformCommands v-model="platform">
<template #linux>

```sh
./dotfiles.sh update --no-repo-update --dry-run
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 update --no-repo-update --dry-run
```

</template>
</PlatformCommands>

Check the header for the profile, platform, and overlay. The output groups
related work into tasks. Here's part of a Windows desktop preview with
text labels instead of symbols (`--no-symbols`):

```text
Update · dry run · desktop profile · Windows

SKIPPED VS Code extensions · VS Code CLI not found

PLANNED Symlinks
  link ~/.config/git/config → symlinks/config/git/config
```

The Git link is ready to create, but the extensions won't install until
the VS Code CLI is available. Read the **whole plan**, including packages,
services, system files, failures, and skips. Unchanged items are hidden unless
you pass `--verbose`. You can [select fewer tasks](commands-and-usage.md#select-tasks),
but selecting Symlinks still covers every active link, not just Git.

::: warning Back up existing configuration first
Dotfiles leaves conflicting files, directories, and unrelated links in place.
If you want a managed link at one of those paths, inspect the existing entry,
[back it up](#back-up-and-restore-a-file), and move it aside. Keep backups
outside managed paths and cleanup directories. Repeat the preview and confirm
the planned destination and source before applying.
:::

### 4. Apply what you reviewed

These commands **modify your machine**. Repeat your preview command without
`--dry-run`. Keep any filters and any profile you supplied on the command
line. Unlike a prompted choice, that profile isn't saved. The CLI inspects the machine
again; it doesn't replay a cached plan.

Don't count on removal to undo an update: it can detach managed
links, for example, but it won't uninstall packages or restore old settings.

On Windows, review [which task needs elevation](windows-and-wsl.md#elevation)
before approving a prompt.

<PlatformCommands v-model="platform">
<template #linux>

```sh
./dotfiles.sh update --no-repo-update
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 update --no-repo-update
```

</template>
</PlatformCommands>

Check the final summary: even with exit code 0, a skipped task may mean part
of your setup was not applied.

### 5. Verify the installation

Open a new shell so the updated PATH and launcher take effect. If you chose
a profile on the command line, include it when listing tasks below or
[save a default](profiles-and-categories.md#resolution-priority).

<PlatformCommands v-model="platform">
<template #linux>

```sh
command -v dotfiles
readlink "$HOME/.config/git/config"
dotfiles list
```

</template>
<template #windows>

```powershell
Get-Command dotfiles -All
Get-Item "$HOME/.config/git/config" | Select-Object FullName, LinkType, Target
dotfiles list
```

</template>
</PlatformCommands>

Look for the launcher in `~/.local/bin`, a Git link pointing into your
checkout or overlay, and a task list for your profile and platform.
If you skipped a task or edited the link list, verify the integrations
you enabled instead.

If setup stopped partway through, [recover from the failed run](troubleshooting.md#recover-from-a-partial-update).
`dotfiles check` validates declarations and tracked sources; it doesn't verify
the installed links, packages, or services.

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
   overlay. `dotfiles remove` would copy the **current managed contents**, not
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

For routine maintenance, `dotfiles update` syncs the checkout and applies the
selected configuration. Commit local edits first, or keep `--no-repo-update`
while testing them. See [Commands and usage](commands-and-usage.md) for task
selection and logs, or [Configuration basics](configuration-basics.md) to
change what your next update will manage.
