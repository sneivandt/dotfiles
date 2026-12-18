---
title: Task reference
description: Look up task selectors for update, remove, and check. Find what each task changes and read the dependency graph before expanding a selection.
---

# Task reference

Choose the command first: [update](#catalog-overview) changes your machine,
[remove](#remove-tasks) detaches a few integrations, and
[check](#validation-tasks) validates configuration. Each has its own
selectors. Use a selector with `--only` to include a whole task or `--skip`
to exclude it.

## Find the right task

Run `dot list` for your platform and profile. If you haven't saved a
profile yet, use `dot list -p base` or `dot list -p desktop`. Add `--all`
to include tasks ruled out by platform or configuration. Listing doesn't
test tools, so a listed task can still skip at runtime.

For example, `dot -n -o symlinks` previews **all active home links**.
To inspect just the Git link, [look up its destination](cli-reference.md#explain)
with `dot explain .config/git/config`. To validate the sources instead,
use the [Symlink sources check](symlink-sources.md).

## Catalog overview

These are the built-in **update** selectors. Open a task for its
availability, configuration, prerequisites, and removal rules. Private
[overlay scripts](#overlay-scripts) add their own selectors.

| Selector | What do you want to do? |
|---|---|
| `agent-settings` | [Agent settings](agent-settings.md): edit Copilot and Codex preferences |
| `apm` | [APM packages](apm-packages.md): deploy agent skills, instructions, and plugins |
| `aur` | [AUR packages](aur-packages.md): install missing Arch User Repository packages with Paru |
| `completions` | [Completions](completions.md): enable Tab completion for dot in Zsh or PowerShell |
| `developer-mode` | [Developer Mode](developer-mode.md): allow Windows file symlinks without elevation |
| `git` | [Git config](git-config.md): set individual global keys in `~/.gitconfig` |
| `git-hooks` | [Git hooks](git-hooks.md): install hooks in this checkout |
| `launcher` | [Launcher](launcher.md): install the dot command and its dotfiles alias |
| `login-shell` | [Login shell](login-shell.md): change the shell for future Linux logins |
| `packages` | [Packages](packages.md): install missing pacman or WinGet packages |
| `paru` | [Paru](paru.md): install the AUR helper itself |
| `path` | [PATH](path.md): add the launcher directory to the command search path |
| `permissions` | [File permissions](file-permissions.md): set Unix modes on home paths |
| `recipe-versions` | [Recipe versions](recipe-versions.md): refresh release pins for custom Arch packages |
| `recipes` | [Package recipes](package-recipes.md): prepare PKGBUILD snapshots and replace Paru configuration |
| `registry` | [Registry](registry.md): set Windows preferences for the current user |
| `repo` | [Repository](repository.md): fast-forward the checkout and active Git overlay |
| `symlinks` | [Symlinks](symlinks.md): link home files and directories, including the shared Git configuration |
| `system-files` | [System files](system-files.md): merge Linux configuration under `/etc` |
| `systemd` | [Systemd units](systemd-units.md): manage system and user services, timers, and sockets |
| `vscode` | [VS Code extensions](vs-code-extensions.md): install missing editor extensions |

The list is alphabetical, not execution order. See the
[scheduling model](#scheduling-model) for dependencies and
[selector aliases](#selector-aliases) for older spellings.

## Overlay scripts

Each active private overlay script registers its own `script-<normalized-name>`
task for updates and removals. See [Overlay scripts](overlay-scripts.md)
for discovery, preview behavior, and the script protocol.

## Remove tasks

Removal uses **current configuration rather than a historical inventory**.
Preview before deleting declarations, switching profiles, or moving sources.
Keep the original overlay active. Even a preview can execute its scripts.

| Selector | What removal does |
|---|---|
| `symlinks` | [Copies current sources](symlinks.md#removal) over managed links. Preserves ordinary files. Only `--copy-missing` populates absent targets. |
| `git-hooks` | [Deletes managed hooks](git-hooks.md#removal) but preserves modified hooks and unrelated names |
| `launcher` | [Checks both launcher names](launcher.md#removal) independently. Deletes matching copies and leaves PATH intact. |
| `script-<name>` | Runs the active script's [removal protocol](overlay-scripts.md#script-protocol). Even a preview executes the script. |

Removal doesn't restore earlier settings or uninstall software. Packages,
services, system files, registry values, Git and agent preferences, the login shell,
permissions, completions, WSL configuration, editor extensions, and agent
deployments stay in place. Copies left by removal can block a later
installation. [Preserve edits before relinking](../guides/profiles-and-categories.md#retire-desktop-configuration).

## Validation tasks

Checks inspect the checkout and active overlay, not installed state. Use
`dot check -o <selector>` to run one of these checks:

| Selector | What it checks |
|---|---|
| `apm-plugins` | [APM plugins](apm-plugins.md): local packages in the checkout and active overlay |
| `config-files` | [Config files](config-files.md): required main TOML files (warns if `hooks/` is absent) |
| `diagnostics` | [Config diagnostics](config-diagnostics.md): configuration errors and warnings. Both fail the check. |
| `symlink-sources` | [Symlink sources](symlink-sources.md): link sources, glob matches, and permission paths, including inactive categories |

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

## Preview and apply

Commands on task pages assume an installed launcher and saved profile (before
installation, use the checkout wrapper shown in
[Getting started](../guides/getting-started.md)).

1. Start an update or removal with `-n` (dry run). Add `-v` for details.
   A preview can [save selections, write logs, contact the network, and
   execute overlay scripts](../guides/commands-and-usage.md#dry-run-scope).
2. Review the **whole task**, including conflicts and unmet prerequisites.
   If you change the selection or resolve a conflict, preview again.
3. Remove only `-n` to apply. The task inspects current state again.
   Verify the result using the task page, not just the exit code.

Checks have no apply step and don't accept `-n`.

## Scheduling model

Each command has its own graph. **Requires success** and **Runs after**
on task pages describe other tasks, not tools you need to install.
Both rules apply only when both tasks are selected.

| Dependency | Meaning when both tasks are selected |
|---|---|
| `requires <-` (`blocking` in JSON) | Predecessor failure or unmet work blocks the dependent |
| `after <-` (`after` in JSON) | Wait, then inspect this task even if the predecessor failed |

For example, selecting AUR packages alone assumes Paru is ready. Selecting
both makes a Paru failure block AUR installation. A failure preparing custom
recipes doesn't automatically block it: that's an ordering wait.

### Read an expanded graph

Compare a PATH-only update with one that includes its prerequisites:

```sh
dot graph update -o path
dot graph update -o path --with-deps
```

In the first graph, Launcher is `filtered`. In the second, look for these
two blocks among the other tasks:

```text
launcher [dependency] — Launcher

path [requested] — PATH
  requires <- launcher
```

The second selection can **install the launcher** as well as change PATH.
Expansion follows both kinds of dependency, so other selections can pull
in package installs or repository sync. `--skip` wins even after expansion.
The [graph labels](cli-reference.md#dependency-graphs) show excluded tasks
too. A graph isn't a preview of changes.

Use `dot graph remove` or `dot graph check` for the other commands.
Neither supports dependency expansion.

### When tasks run

On pacman systems, the tasks for systemd units, VS Code extensions, and APM
packages can start before the package tasks finish. Dotfiles first checks
that the configured packages are installed, Paru works, and the task's own
inputs are ready.

Independent tasks run in parallel by default and print as they finish.
`--serial` runs them sequentially. Neither mode rolls back completed
work on failure. See [Architecture](../development/architecture.md#requirements)
for the runtime checks that can shorten a wait.
