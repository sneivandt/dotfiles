---
title: Profile resolution
description: Find which profile wins, when dotfiles prompts or saves a choice, and which category sections match on Arch, Windows and WSL.
---

# Profile resolution

The profile selects groups of declarations, not tasks. Use
[task filters](task-selection.md) to limit the work within that profile.

## Resolution priority

Dotfiles resolves the active profile in this order:

1. `--profile "$profile_name"` on the command line.
2. A nonempty `DOTFILES_PROFILE` environment variable.
3. The repository-local Git setting `dotfiles.profile`.
4. An interactive prompt, when the command supports one.

Use exactly `base` or `desktop`. An invalid value, including stray
whitespace, is an error rather than a request to try the next source.

A command-line profile lasts one run. Answering the prompt saves your
choice once configuration loads, even during a check or preview. An
[overlay path](overlay-resolution.md#selection-and-persistence) works
differently: passing it on the command line can change the saved default.

## When there is no prompt

Listing tasks, viewing a graph, inspecting a path, and running unattended require a
profile from a flag, environment variable, or saved setting. Help, version, logs, and
[repository-only recovery](repository.md#sync-with-broken-configuration)
need none. See [Unattended runs](automation-and-concurrency.md#unattended-runs) for
automation flags, or
[No profile selected](../guides/troubleshooting.md#no-profile-selected) if you run into a
selection error.

## Category sections

Both [profiles](../guides/profiles-and-categories.md) activate `base`.
The desktop profile also activates `desktop`. The CLI adds these tags
based on where it runs:

| Where the CLI runs | Automatic categories |
|---|---|
| Windows | `windows` |
| Non-Arch Linux | `linux` |
| Arch Linux | `linux`, `arch` |
| Non-Arch WSL | `linux`, `wsl` |
| Arch WSL | `linux`, `arch`, `wsl` |

The CLI detects Arch by checking for `/etc/arch-release` and WSL by
reading the Linux kernel release string. Windows and its WSL distributions
select their configurations independently.

A section matches when **all** its hyphen-separated tags are active.
Tag order and case don't matter. Unknown tags are errors. All matching
sections contribute, so `[arch-desktop]` adds to `[arch]` rather than
replacing it. Add entries to an existing section instead of repeating its header.

For example, these home links apply to different machines:

```toml title="conf/symlinks.toml (excerpt)"
[base]
symlinks = ["config/git/config"]

[windows]
symlinks = ["wslconfig"]

[arch-desktop]
symlinks = ["config/hypr/hyprland.lua"]
```

Everyone gets the Git link. Only Windows gets the WSL file, and only Arch
machines using the desktop profile get the Hyprland link.

`conf/registry.toml` doesn't use categories. Its named settings groups
apply on Windows regardless of profile.
