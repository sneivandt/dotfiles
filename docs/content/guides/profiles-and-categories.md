---
title: Profiles and categories
description: Choose base or desktop profiles, resolve platform categories and saved selections, and safely retire desktop links without losing configuration.
---

# Profiles and categories

A profile describes how you use the machine. Choose base for terminal tools
and editors, or desktop to add graphical applications and settings.
Dotfiles combines your profile with the operating system it detects to
choose which groups of settings (categories) apply. That's why the same
profile can select different software on Arch Linux and Windows.

To try another profile, [preview it once](#preview-a-different-profile).
To switch back to base, [decide what to keep](#changing-profiles-or-categories)
before changing the default. Switching profiles doesn't remove existing settings.

## Built-in profiles

| Machine | Base includes | Desktop adds |
|---|---|---|
| Arch Linux | Zsh, tmux, Vim, Neovim | Hyprland, Quickshell, Alacritty, VS Code Insiders |
| Windows | Git, PowerShell, WSL host settings | Windows Terminal, Teams, VS Code Insiders |
| Other Linux distributions | Shell and editor configuration | VS Code settings and desktop shell helpers |

These are examples from the [package list](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml)
and [home links](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml).
On Linux outside Arch, install the applications yourself. In WSL, choose
a profile separately for [Windows and each distribution](windows-and-wsl.md#use-wsl).

Compare the tasks available for each profile without changing your saved choice:

```sh
dot list -p base
dot list -p desktop
```

The lists show **tasks, not their contents**. Both profiles list Symlinks
on Arch, but only the desktop profile links the Hyprland configuration.
To compare one path without applying changes, run:

```sh
dot why .config/hypr/hyprland.lua -p base
dot why .config/hypr/hyprland.lua -p desktop
```

On Arch with the tracked defaults, the first reports an inactive declaration.
The second shows the source, destination, and proposed action.

::: warning Base can change system settings
Even the base profile can install packages, change your login shell, or
merge system files under `/etc`. Both Linux profiles select
[automatic file cleanup](security-and-trust.md#automatic-file-cleanup).
Review a [preview](everyday-commands.md#dry-run-scope) before applying either profile.
:::

### Preview a different profile

To try desktop, inspect the full preview, including services, packages,
and home links. [Review any overlay scripts](everyday-commands.md#dry-run-scope)
first. The flag won't change your saved profile.

```sh
dot -n -p desktop
```

On Arch, installing a missing package can upgrade the whole system.
If you want to switch, repeat the command without `-n`. To keep
using desktop on later runs, set `git config --local dotfiles.profile desktop`
in the checkout and confirm the next preview selects it without the flag.

### Distinguish profiles from task filters

To preview just the home links for the base profile:

```sh
dot -n -p base -o symlinks
```

The profile decides **which links** belong on this machine. The task filter
excludes other work, such as installing packages. It doesn't change which
TOML sections match. If something you expected is missing, check the
[task's availability and prerequisites](troubleshooting.md#task-is-missing-or-skipped).

## Resolution priority

Dotfiles resolves the active profile in this order:

1. `--profile "$profile_name"` on the command line.
2. A nonempty `DOTFILES_PROFILE` environment variable.
3. The repository-local Git setting `dotfiles.profile`.
4. An interactive prompt, when the command supports one.

A command-line **profile** lasts one run. Answering the prompt saves your
choice once configuration loads, even during a check or preview. An
[overlay path](private-overlays.md#selection-and-persistence) works
differently: passing it on the command line can change the saved default.

To inspect the saved default from your checkout:

```sh
git config --local --get dotfiles.profile
```

No output with exit code 1 means there's no saved default. To make base
the default, run `git config --local dotfiles.profile base`. This changes
the choice for every linked worktree, not a tracked file. Use the command-line
flag to try a different profile in just one worktree.

### When there is no prompt

Listing tasks, viewing a graph, inspecting a path, and running unattended require a
profile from a flag, environment variable, or saved setting. Help, version, logs, and
[repository-only recovery](../reference/repository.md#sync-with-broken-configuration)
need none. See [Unattended runs](everyday-commands.md#unattended-runs) for
automation flags, or
[No profile selected](troubleshooting.md#no-profile-selected) if you run into a
selection error.

## Automatic categories

A category is a tag in a configuration section name. Both profiles
activate the base category. The desktop profile adds the desktop category.
The remaining tags depend on where you run the CLI:

| Where the CLI runs | Automatic categories |
|---|---|
| Windows | `windows` |
| Non-Arch Linux | `linux` |
| Arch Linux | `linux`, `arch` |
| Non-Arch WSL | `linux`, `wsl` |
| Arch WSL | `linux`, `arch`, `wsl` |

Arch detection checks for `/etc/arch-release`, and WSL detection checks the
Linux kernel release string. Because Windows and Linux inside WSL detect
different environments, each side manages its own configuration even on the
same machine.

```mermaid
flowchart TB
    accTitle: How profiles select configuration
    accDescr: The desktop profile and Arch Linux host combine to activate base, desktop, linux, and arch. All matching configuration sections contribute.
    machine["desktop profile<br/>on Arch Linux"] --> categories["base + desktop<br/>linux + arch"]
    categories --> sections["Use every matching section"]
```

## Section matching

Active categories decide which TOML entries apply. A hyphen in a section
name acts as **AND**, meaning every listed tag must be active. This excerpt
from [conf/packages.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/packages.toml)
illustrates how sections stack:

```toml title="conf/packages.toml (excerpt)"
[arch]
packages = ["git"]

[arch-desktop]
packages = ["quickshell"]
```

On Arch Linux, the base profile selects Git. Switching to desktop adds
Quickshell and keeps Git. On other distributions neither section matches.

Tag order does not matter (`[arch-desktop]` and `[desktop-arch]` are
equivalent), and all matching sections combine rather than the more specific
one replacing the rest. When editing a config file, add to the existing section
instead of declaring a duplicate table header.

Not every TOML file uses category sections: `conf/registry.toml`, for instance,
uses named settings groups that apply on every Windows run regardless of
profile. See [Category sections](../reference/configuration-files-and-paths.md#category-sections) for
file-specific rules and overlay merging.

## Changing profiles or categories

**Switching back to base doesn't uninstall the desktop.** Existing
packages, services, links, and settings stay in place. The profile only
changes what dotfiles manages from now on (see
[Removing declarations](../reference/configuration-files-and-paths.md#removing-declarations)).

If you only want future runs to manage base settings, [save base as the
default](#resolution-priority). Bear in mind that existing desktop links
still point to the checkout. A Git sync can change what those applications
read even when the base profile no longer selects the links.

### Retire desktop configuration

Keep the original overlay and checkout in place. Handle any cleanup you want
before changing the saved profile:

1. With the desktop profile still active, set unwanted services to `enabled = false`,
   preview the Systemd units task, and apply the change before removing their
   declarations. Save open work before stopping services tied to your live
   session.
2. If you want to detach the links, run
   `dot rm -n -p desktop -o symlinks`. This selects
   **shared links as well as desktop-only links**. Review which links would
   become standalone copies of their current sources. If that's what you
   want, repeat without `-n`. Keep the sources in place.
3. Restore the shared links you want to keep live. Start with
   `dot -n -p base -o symlinks`. Ordinary files
   left by removal block new links. Inspect each conflict, preserve any edits,
   and move only the copies you want re-linked to a backup directory. Preview
   again, then apply when the planned links point to the intended sources.
   Leave desktop-only copies you still want in place.
4. Save the new default in your checkout with
   `git config --local dotfiles.profile base`, make sure `DOTFILES_PROFILE` is
   not overriding it, and [review overlay scripts](everyday-commands.md#dry-run-scope)
   before previewing `dot -n`. Confirm
   the base profile appears in the header without forcing it with a flag.
5. Leave desktop-only package entries in place for other machines. Uninstall
   unwanted packages with your package manager after checking that the base profile
   doesn't also select or need them. Handle registry keys, system files, and
   other persistent settings manually.

On Arch Linux, check `~/.config/shell/profile-arch-desktop.sh` before
logging out. Even a standalone copy can start Hyprland on tty1. If you
don't want that, move the home entry aside, leaving any linked source
intact.

### Extend the built-in model

Custom profiles and category tags cannot be invented in TOML: an unrecognized
section header fails validation. Use the built-in categories together with a
[private overlay](private-overlays.md) for machine-specific additions; adding a
new built-in profile requires changing the CLI itself.
