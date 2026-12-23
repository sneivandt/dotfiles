---
title: Package management
description: Install missing software with dotfiles, update packages with pacman, Paru, or WinGet, and remove applications without reinstalling them on the next run.
---

# Package management

Dotfiles installs missing packages. Use your package manager for routine
upgrades and [uninstalls](#remove-a-package). On Arch, installing even one
missing official package can also upgrade the system.

| Software | Installer | Task |
|---|---|---|
| [Official Arch packages](#arch-linux) | pacman | `packages` |
| [Arch User Repository (AUR)](../reference/aur-packages.md) and [custom recipes](#custom-arch-packages) | Paru | `aur` |
| [Windows applications](#windows) | WinGet | `packages` |

Installing an app and configuring it are separate jobs. For example,
installing VS Code doesn't [link its settings](visual-studio-code.md)
or [install extensions](../reference/vs-code-extensions.md).

## Choose packages

Add or review declarations in
[conf/packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml).
Use the section for your platform to install a package on both profiles.
For desktop applications only, add the desktop tag to the section name
(see [Profiles and categories](profiles-and-categories.md)).

If you know the app's name but not its package ID, search before editing:

| Source | Example search | What to copy |
|---|---|---|
| Arch repositories | `pacman -Ss ripgrep` | The package name after the repository prefix |
| AUR | `paru -Ss visual-studio-code` | The name after `aur/`, without the version |
| Windows | `winget search --name Git` | The exact value in the Id column |

This example selects ripgrep, the stable VS Code AUR package, and Git for
Windows. The tracked desktop list selects VS Code **Insiders** instead.

```toml title="conf/packages.toml"
[arch]
packages = ["ripgrep"]

[arch-desktop]
packages = [{ name = "visual-studio-code-bin", aur = true }]

[windows]
packages = ["Git.Git"]
```

Always extend the existing arrays rather than duplicating TOML section headers,
and use exact package identifiers rather than display names. A
[private overlay](private-overlays.md) can add personal packages or override a
matching declaration (see [Merge rules](../reference/overlay-resolution.md#merge-rules) and
the [Packages reference](../reference/packages.md#configuration)).

On Linux distributions other than Arch, you can use the shared configuration
but need to install prerequisites with your own package manager.

## Install and upgrade

To **update packages you already have**, use your package manager.
On Arch, [upgrade with Paru](#upgrade-with-paru) if you use AUR or
custom packages. On [Windows](#windows), `winget upgrade` lists available
upgrades without installing them.

For a first installation, use [Quickstart](quickstart.md). On an
existing setup, preview missing official Arch packages or WinGet apps:

```sh
dot -n -o packages
```

This covers **all active native packages**, not one ID. Check the profile
and package names. A failed inventory query stops planning. Before applying,
review the [Arch upgrade risk](#arch-linux) or [Windows installer behavior](#windows).
Repeat without `-n` to install.

### Install AUR and custom packages

If Paru and the local recipes are ready, `dot -n -o aur` previews just
the missing AUR and custom packages. Otherwise, inspect what setup would
add before previewing it:

```sh
dot graph up -o aur --with-deps
dot -n -o aur --with-deps
```

This also selects native packages, Paru setup, release checks, and recipe
preparation. Before applying, review the [system upgrade risk](#arch-linux)
and [what happens to Paru settings](#upgrade-with-paru).

### Arch Linux

::: warning Installing a missing package can upgrade the system
Pacman runs `pacman -Syu --needed --noconfirm`, which refreshes package
databases and can upgrade already-installed packages while installing missing
ones. Dry-run warns about this once per batch; its list names only the missing
packages, not every package pacman may upgrade.
:::

When every declared native package is already installed, dotfiles queries the
inventory but does not run a pacman installation or upgrade.

Dotfiles installs Paru or rebuilds it if a library upgrade breaks it.
Run dotfiles as your normal user so Paru can build AUR packages without
elevation. Review the recipes and upstream sources before trusting them.

### Upgrade with Paru

Paru reads the last prepared [recipe snapshots](#custom-arch-packages),
not the files in your checkout. If you use the custom packages, refresh
the snapshots before upgrading.

::: warning Preparation executes recipes and replaces Paru preferences
A normal Arch update prepares every managed recipe, not just packages your
profile installs. Metadata generation executes PKGBUILD code. Preparation
replaces the entire Paru configuration without merging or backing up your
preferences. Review the recipes and preserve settings you need before applying.
:::

1. Preview `dot -n -o recipe-versions,recipes`. This selects the pin
   refresh and snapshot preparation without asking dotfiles to install
   packages or sync the checkout.
2. If the recipe sources and Paru changes are what you expect, repeat
   without `-n`. Check **both** task results. A snapshot can still use
   an older pin if the refresh failed.
3. Run `paru -Syu` and review its transaction before confirming. The upgrade
   covers official, AUR, and custom packages, not just your declarations.

### Arch mirrors and package cache

Both the weekly Reflector timer and the `update-mirrors` Zsh helper read
`/etc/xdg/reflector/reflector.conf` for mirror filters and sorting. Include
`--protocol https` there if you use the helper: if a generated mirrorlist is
empty or contains a non-HTTPS mirror, `update-mirrors` leaves your current
mirrorlist untouched even if those same filters work for the timer.

The default `paccache.timer` policy keeps two cached versions of each package.
On an existing machine, review `dot -n -o system-files`
before applying: this scope includes **all selected system files**, not just
the retention drop-in. Its two retention files are create-only; a differing
file is a conflict to review, not something dotfiles overwrites. Check the
effective `PACCACHE_ARGS`, reload systemd with `sudo systemctl daemon-reload`
after installing a drop-in, and use `paccache -d -k2` to preview the
two-version policy without pruning.

### Windows

WinGet installs missing packages using exact IDs. If an installer requires a
reboot to finish, dotfiles calls out that package in the summary so you can
reboot before retrying tasks that depend on it. Dotfiles never runs
`winget upgrade --all`; use WinGet directly when you want to review and apply
application upgrades.

Installations use `--exact --no-upgrade` and try `--scope user` first. Only
when WinGet reports no applicable installer does dotfiles retry **without a
scope**, allowing WinGet to choose a machine installer rather than forcing
one. WinGet's own prompts are suppressed and agreements accepted; an installer
can still raise its own UAC prompt.

If an install requires Administrator rights, is cancelled, or is blocked by
policy, the task fails even if other packages installed cleanly. Responses
indicating a package is already installed or has no applicable upgrade count as
current, whereas a failed or unparseable WinGet inventory query fails even
during a preview.

Keep your main dotfiles run unelevated, and read
[Windows elevation](windows-and-wsl.md#elevation) before retrying a package
that needs Administrator rights. Installing Windows applications does not
install Linux equivalents inside WSL; manage each environment separately.

## Remove a package

Removing a line from `conf/packages.toml` tells dotfiles to stop ensuring that
package is installed; neither deleting the entry nor running `dot rm`
uninstalls software.

1. Remove the declaration from every contributing source, including any private
   overlay.
2. Uninstall the package directly with pacman, Paru, or WinGet after reviewing
   any dependent packages it would remove.
3. Check for related symlinks, extensions, or services, since they are declared
   separately and may remain after uninstalling the application.

If an uninstalled package gets pulled back in on the next update, check your
active categories and overlays for another declaration. Switching profiles
likewise leaves previously installed packages in place.

## Logs and troubleshooting

First identify the failing task. **Packages** uses pacman on Arch and
WinGet on Windows. **Paru** installs the helper. **AUR packages** uses
that helper for AUR and custom packages. On other Linux distributions,
install applications yourself.

Set `run_id` to the ID printed after the failure or listed by `dot log -l`.
Choose the line for the failing task:

```sh
dot log --id "$run_id" --task packages -v
dot log --id "$run_id" --task paru -v
dot log --id "$run_id" --task aur -v
```

Fix the reported package-manager error before retrying. Packages already
installed stay installed.

- **Installed but reported as failed:** dotfiles rechecks the inventory
  after pacman or Paru exits. A timeout, nonzero exit, or missing package
  still fails the task. A retry won't replay a failed post-transaction
  hook for an already installed package.
- **Missing from the plan:** check inventory, active categories, spelling,
  overlays, and task filters. An inventory query error stops planning; it
  doesn't mean nothing is installed.
- **Installer refused:** check pacman's [elevation prerequisite](troubleshooting.md#elevation-is-unavailable)
  or WinGet's exact ID, installer scope, cancellation, and policy message.
- **Paru won't start or build:** check [helper health and Rust/Cargo prerequisites](#paru-cannot-build-or-start).
- **Custom package missing or out of date:** check the `recipe-versions`
  and `recipes` logs, then `version.sh`, `.SRCINFO`, and
  `paru -Sl --pkgbuilds`. A failed release refresh preserves the existing
  pin. If a recipe is excluded, inspect its release metadata, snapshot
  ownership, and generated repository section; dotfiles won't silently
  substitute a remote AUR package.

If an ownership check rejects a snapshot cache directory, investigate
what owns it instead of deleting unfamiliar directories.

Preview a native package retry with `dot -n -o packages -v`. This excludes
AUR entries. Selecting only `aur` assumes its prerequisites are in place.
[Inspect the expanded selection](everyday-commands.md#include-prerequisites)
before adding dependencies. **Installing a missing Arch package can upgrade
the whole system.** Don't apply an update just to test a fix.

### Paru cannot build or start

Run these read-only checks to tell a missing package, broken binary, and
incomplete Rust toolchain apart:

```sh
pacman -Q paru
/usr/bin/paru --version
cargo --version
```

Building Paru requires Git, makepkg, sudo, and a working Cargo installation.
If the last command fails even though your shell finds Cargo, check that
rustup has an active toolchain.

Install complete Arch build prerequisites through a full system upgrade, or
configure your intended rustup toolchain. Never attempt partial library
upgrades.

A missing `libalpm.so.*` error means Paru needs a rebuild against the updated
system libraries. Dotfiles detects a broken helper, rebuilds it, and verifies
the rebuilt binary. Inside an Arch chroot, make sure you inspect and repair the
target root rather than the live ISO environment.

## Custom Arch packages

Dotfiles maintains several custom Arch recipes under
[packages/](https://github.com/sneivandt/dotfiles/tree/main/packages/) to
package upstream binary releases cleanly. Using one only requires adding its
`aur = true` declaration in `conf/packages.toml`; you don't need to edit the
recipe itself.

| Package | Recipe |
|---|---|
| `apm-dotfiles` | [APM](https://github.com/sneivandt/dotfiles/tree/main/packages/apm/) |
| `github-copilot-app-dotfiles` | [Copilot App](https://github.com/sneivandt/dotfiles/tree/main/packages/github-copilot-app/) |
| `powershell-dotfiles` | [PowerShell](https://github.com/sneivandt/dotfiles/tree/main/packages/powershell/) |
| `github-copilot-cli-dotfiles` | [Copilot CLI](https://github.com/sneivandt/dotfiles/tree/main/packages/github-copilot-cli/) |
| `openai-codex-dotfiles` | [Codex CLI](https://github.com/sneivandt/dotfiles/tree/main/packages/openai-codex/) |

During a normal Arch update, dotfiles checks upstream releases and prepares
local Git snapshots for every managed recipe in the checkout, regardless of
whether your current profile installs all of them. **Preparing a recipe
doesn't upgrade an installed application.** [Upgrade with Paru](#upgrade-with-paru)
to use the new snapshot.

```mermaid
flowchart TB
    accTitle: Preparing and installing a custom Arch package
    accDescr: Release metadata and reviewed recipes produce snapshots for Paru. Package installation or upgrade is a separate step.
    Inputs["Recipe and release pin"] --> Snapshot["Local Git snapshot"]
    Snapshot --> Paru["Paru install or upgrade"]
```

These packages use distinct `*-dotfiles` names and may replace or conflict with
older upstream packages; review Paru's replacement prompt carefully. The
PowerShell recipe's install script adds `/usr/bin/pwsh` to `/etc/shells` when
absent, and uninstalling removes only the marked entry it added while leaving
existing or unmarked entries for you to review.

For release-descriptor details, see
[Recipe versions](../reference/recipe-versions.md#configuration).
To prepare snapshots on their own or customize the tracked Paru base config,
see [Package recipes](../reference/package-recipes.md).
