---
title: Task reference
description: Find a task by selector, then review its behavior, configuration, prerequisites, and removal limits.
---

# Task reference

A task is the smallest group of changes you can select with `--only` or
exclude with `--skip`. For example, `--only symlinks` selects **all** active
home links. To inspect just one, use [dotfiles explain](cli-reference.md#explain).

Look up selectors by command: [update](#catalog-overview),
[remove](#remove-tasks), or [check](#validation-tasks).
For names from older commands, see [Selector aliases](#selector-aliases).

## Find the right task

| What do you want to do? | Task pages |
|---|---|
| Link application settings or inspect their permissions | [Symlinks](symlinks.md), [File permissions](file-permissions.md) |
| Install official Arch packages or Windows apps | [Packages](packages.md) |
| Build community packages or install the AUR helper | [AUR packages](aur-packages.md), [Paru](paru.md) |
| Install editor extensions | [VS Code extensions](vs-code-extensions.md) |
| Refresh or prepare custom Arch package recipes | [Recipe versions](recipe-versions.md), [Package recipes](package-recipes.md) |
| Configure services or administrator-owned files | [Systemd units](systemd-units.md), [System files](system-files.md) |
| Change Windows preferences or allow file links | [Registry](registry.md), [Developer Mode](developer-mode.md) |
| Change Git defaults or install repository hooks | [Git config](git-config.md), [Git hooks](git-hooks.md) |
| Set agent preferences or deploy reusable content | [Agent settings](agent-settings.md), [APM packages](apm-packages.md) |
| Fix a missing dotfiles command | [Launcher](launcher.md), [PATH](path.md) |
| Enable Tab completion or change the Linux login shell | [Completions](completions.md), [Login shell](login-shell.md) |
| Sync the checkout and Git overlay | [Repository](repository.md) |
| Run private setup or cleanup code | [Overlay scripts](overlay-scripts.md) |
| Diagnose configuration or source problems | [Validation tasks](#validation-tasks) |

## Catalog overview

Run `dotfiles list` to see which tasks apply to your platform and profile, or
`dotfiles list --all` to include the rest. Listing doesn't test prerequisites:
a task can appear here and still skip during an update if a tool is missing.
These are the built-in update selectors.

| Selector | Task and availability |
|---|---|
| `agent-settings` | [Agent settings](agent-settings.md): configured harness settings |
| `apm` | [APM packages](apm-packages.md): selected or unmanaged home fragments |
| `aur` | [AUR packages](aur-packages.md): Arch/AUR support and AUR entries |
| `completions` | [Completions](completions.md): supported shell registration |
| `developer-mode` | [Developer Mode](developer-mode.md): Windows |
| `git` | [Git config](git-config.md): global settings and `~/.gitconfig` creation |
| `git-hooks` | [Git hooks](git-hooks.md): Git checkout with hook sources |
| `launcher` | [Launcher](launcher.md): Linux or Windows |
| `login-shell` | [Login shell](login-shell.md): Linux, outside CI |
| `packages` | [Packages](packages.md): configured non-AUR packages |
| `paru` | [Paru](paru.md): pacman platform |
| `path` | [PATH](path.md): Linux or Windows |
| `permissions` | [File permissions](file-permissions.md): supported Unix modes and configured paths |
| `recipe-versions` | [Recipe versions](recipe-versions.md): Arch/AUR support (work depends on managed recipes) |
| `recipes` | [Package recipes](package-recipes.md): Arch/AUR support |
| `registry` | [Registry](registry.md): configured Windows values |
| `repo` | [Repository](repository.md): eligible checkout |
| `symlinks` | [Symlinks](symlinks.md): configured links |
| `system-files` | [System files](system-files.md): Linux fragments, outside CI |
| `systemd` | [Systemd units](systemd-units.md): supported platform and configured units, outside CI |
| `vscode` | [VS Code extensions](vs-code-extensions.md): configured extensions |

## Overlay scripts

Each active private overlay script registers its own `script-<normalized-name>`
task for updates and removals. See [Overlay scripts](overlay-scripts.md)
for discovery, preview behavior, and the script protocol.

## Remove tasks

Removal uses **current configuration rather than a historical inventory**, so
keep the original profile, overlay, and source files available until it finishes.

| Selector | What removal does |
|---|---|
| `symlinks` | [Copies current sources](symlinks.md#removal) over managed links. Preserves ordinary files. Only `--restore-missing` populates absent targets. |
| `git-hooks` | [Deletes managed hooks](git-hooks.md#removal) but preserves modified hooks and unrelated names |
| `launcher` | [Deletes a matching launcher](launcher.md#removal) but preserves modified copies and leaves PATH intact |
| `script-<name>` | Runs the active script's [removal protocol](overlay-scripts.md#script-protocol). Even a preview executes the script. |

Removal doesn't restore earlier settings or uninstall software. Packages,
services, registry values, Git and agent preferences, the login shell,
permissions, completions, WSL configuration, editor extensions, and agent
deployments stay in place. See
[Symlinks](symlinks.md#removal) for copy rules and links left in
place.

## Validation tasks

Checks inspect the checkout and active overlay, not installed state. Use
`dotfiles check --only <selector>` to run one of these checks:

| Selector | What it checks |
|---|---|
| `apm-plugins` | [APM plugins](apm-plugins.md): local packages in the checkout and active overlay |
| `config-files` | [Config files](config-files.md): required main TOML files (warns if `hooks/` is absent) |
| `diagnostics` | [Config diagnostics](config-diagnostics.md): aggregated diagnostics (warning-severity findings also fail) |
| `symlink-sources` | [Symlink sources](symlink-sources.md): symlink/glob and chmod sources, including inactive categories |

Configuration loads before task filters apply. Even a single check needs
valid [configuration files](../guides/configuration-basics.md#files). A missing
optional tool skips its check. In CI or with `--fail-on-skip`, that skip
fails the command. Local plugin checks don't validate every remote
package or private overlay script. See
[CLI validation](../development/testing.md#cli-validation) for local commands.

## Selector aliases

Listings and completions show current selectors. Task filters still accept
older console labels and aliases, including these:

| Current selector | Older names |
|---|---|
| `apm` | `agent-packages` |
| `aur` | `aur-packages` |
| `diagnostics` | `config-diagnostics`, `config-warnings` |
| `login-shell` | `shell` |
| `permissions` | `file-permissions` |
| `recipe-versions` | `custom-package-versions` |
| `recipes` | `custom-package-repository`, `paru-config` |
| `repo` | `repository` |
| `vscode` | `vscode-extensions` |

## Read a task page

The summary table lists the selector, commands, and availability. **Requires
success** and **Runs after** describe other tasks, not tools you need to
install. They apply only when both tasks are selected. For example, selecting
only AUR packages assumes Paru is ready. It doesn't install the helper.

## Preview and apply

Commands on task pages assume an installed launcher and saved profile (before
installation, use the checkout wrapper shown in
[Getting started](../guides/getting-started.md)).

For an update or removal, start with `--dry-run`. A preview can still
write logs, save selections, contact the network, and execute overlay
scripts; see [Dry-run scope](../guides/commands-and-usage.md#dry-run-scope).
Check the planned changes and unmet prerequisites before repeating without
`--dry-run`. The task inspects current state again. Checks have no apply step
and don't accept `--dry-run`.

## Scheduling model

Each command has its own graph. Tasks run as soon as their dependencies
clear, not in catalog order.

| Dependency | Meaning when both tasks are selected |
|---|---|
| `requires <-` (`blocking` in JSON) | Predecessor failure or unmet work blocks the dependent |
| `after <-` (`after` in JSON) | Wait, then inspect this task even if the predecessor failed |

For example, if Paru setup fails, AUR packages can't install. By contrast,
the Systemd units task waits for packages and home links but can still
manage installed units after an unrelated package failure.

On pacman systems, the tasks for systemd units, VS Code extensions, and APM
packages can start before the package tasks finish. Dotfiles first checks
that the configured packages are installed, Paru works, and the task's own
inputs are ready. Inspect each command's dependencies with:

```sh
dotfiles list --graph update
dotfiles list --graph remove
dotfiles list --graph check
```

Add `--with-deps` to a scoped update to include predecessors. Inspect the
[expanded graph](cli-reference.md#dependency-graphs) first: it may include
package installs or repository sync. Removal and validation don't support
dependency expansion.

Independent tasks run in parallel by default and print as they finish.
`--no-parallel` runs them sequentially. Neither mode rolls back completed
work on failure. See [Architecture](../development/architecture.md#requirements)
for the runtime checks that can shorten a wait.
