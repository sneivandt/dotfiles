---
title: Commands and flags
description: Look up dotfiles CLI syntax, flag compatibility, defaults and aliases, or find the reference for a specific operation.
---

# Commands and flags

Usage: `dot [OPTIONS] [COMMAND]`. **Omitting the command selects `up`.**
Square brackets mark optional arguments.

Use `dot -V` or `dot --version` to print the version. Lowercase `-v` requires
an explicit command: `dot -v` stops without updating, while `dot up -v` and
`dot --verbose` run a verbose update.

For the options supported by
your installed version, use the built-in help:

```sh
dot help up
dot help log
```

## Find by question

| Question | Reference |
|---|---|
| What advances during an update? What stays after removal? | [Updates and removal](updates-and-removal.md) |
| Does skipping a task override dependency expansion? | [Task selection](task-selection.md) |
| How do I read a dependency graph or list selectors? | [Task discovery](task-discovery.md) |
| Which checkout and files does the CLI load? | [Configuration](configuration-files-and-paths.md) |
| Which profile and platform categories apply? | [Profile resolution](profile-resolution.md) |
| Which entries does a private overlay replace? | [Overlay resolution](overlay-resolution.md) |
| What can I set for one invocation? | [Environment variables](environment-variables.md) |
| Can a preview run scripts or save settings? | [Previews and side effects](previews-and-side-effects.md) |
| What changes in CI or when two jobs overlap? | [Automation and concurrency](automation-and-concurrency.md) |
| Where are selections, caches and locks stored? | [State and storage](state-and-storage.md) |
| When does the wrapper download or the CLI replace the binary? | [Wrapper and self-update](wrapper-and-self-update.md) |
| What do the symbols and totals mean? | [Console output](console-output.md) |
| Which file owns this path? | [Path lookup](path-lookup.md) |
| Where can I find a previous run? | [Run logs](run-logs.md) |
| How can a script tell whether a run failed? | [Output and exit codes](output-and-exit-codes.md) |

## Usage

Examples assume an installed [launcher](launcher.md) and a saved profile.
From a fresh checkout, use `./dotfiles.sh` on Linux or `.\dotfiles.ps1` on
Windows instead of `dot`. The [wrapper](wrapper-and-self-update.md) can download
the CLI even for help. Set variables such as `destination` to your own values.

| Command | Effect |
|---|---|
| `dot up -n` or `dot -n` | [Preview changes](previews-and-side-effects.md#dry-run-scope). Overlay scripts can still run. |
| `dot up` or `dot` | Sync and apply configuration. Installing a missing Arch package can [upgrade the system](packages.md#what-it-does). |
| `dot rm -n` | [Preview removal](../guides/remove-or-move-dotfiles.md). Overlay scripts can still run. Omit `-n` to detach integrations, not to restore previous settings. |
| `dot check` | [Validate declarations and sources](task-reference.md#validation-tasks), not installed state |
| `dot log [index]` | [Read a saved run](run-logs.md), newest first. Use `dot log -l` to list IDs and outcomes. |
| `dot list [--all]` | Find [task selectors](task-reference.md) by command |
| `dot graph "$command"` | Inspect [dependencies](task-discovery.md#dependency-graphs) for `up`, `rm`, or `check` |
| `dot why "$destination"` | Inspect one [home link or system file](path-lookup.md) by destination |
| `dot help [command]` | Show general usage or one command's flags |

The launcher also provides `dotfiles` as an alias for `dot`. For routine
workflows, see [Everyday commands](../guides/everyday-commands.md).

## Command options

Flags can appear before or after the subcommand.

| Option | Effect |
|---|---|
| `-h`, `--help` | Show usage. Use `dot up --help` for update options rather than top-level help. |
| `-V`, `--version` | Print the version. The `dotfiles` prefix lets wrappers verify releases. |
| `--build` | [Wrapper only](wrapper-and-self-update.md#wrapper-bootstrap). Build from source for this invocation instead of using the release binary. |

### Option compatibility

| Options | Where they apply |
|---|---|
| [Configuration selection](#configuration-selection) | `up`, `rm`, `check`, `list`, `graph`, `why` |
| [Task filters](task-selection.md#task-filters) | `up`, `rm`, `check`, `graph` accept `--only` and `--skip`. `--with-deps` requires `--only` and an update or update graph. |
| Preview and release verification | `up`, `rm` accept `--dry-run` and `--skip-attestation` |
| Git sync control | `up` only. `--no-git-sync` conflicts with explicitly selecting `repo`. |
| Copy missing destinations | `rm` only, with `--copy-missing` |
| [Execution options](#execution-and-output) | `up`, `rm`, `check`. Quiet mode conflicts with verbose mode and explicit formats. |
| [Output formats](output-and-exit-codes.md#choose-an-output-format) | `up`, `rm`, `check`, `list`, `graph`, `why`, `log --list` |
| [Discovery options](task-discovery.md) | `--all` applies to `list`, not graphs |
| [Log filters](run-logs.md#log-filters) | `log` only. Verbose mode is also available for a single run. |

### Color

| Option | Effect |
|---|---|
| `--color auto` | Default for all commands. Use the environment and terminal rules below. |
| `--color always` | Force ANSI styling, even in a pipe |
| `--color never` | Disable ANSI styling |

An explicit `always` or `never` overrides the environment. In automatic
mode the first matching rule wins:

1. A nonempty `NO_COLOR` disables ANSI styling.
2. A nonempty `CLICOLOR_FORCE` other than `0` enables styling even in a pipe.
3. Otherwise, only streams connected to a terminal get styling.

### Configuration selection

Use these options for updates, removals, checks, task listings, graphs, and path lookups:

| Option | Purpose |
|---|---|
| `-p`, `--profile "$profile_name"` | Choose `base` or `desktop` for this run |
| `--root "$checkout_path"` | Select the [configuration root](configuration-files-and-paths.md#checkout-root), not a different executable |
| `--overlay "$overlay_path"` | Include a private overlay. **Even a preview can save this path.** |

Flags override environment variables, which override repository-local Git
settings for [profiles](profile-resolution.md) and [overlays](overlay-resolution.md).
Their [persistence rules](state-and-storage.md#saved-selections) differ.

### Update and removal options

| Option | Where it applies |
|---|---|
| `-n`, `--dry-run` | Preview an update or removal |
| `--no-git-sync` | During updates, skip Git sync for the checkout and overlay without disabling CLI self-update |
| `--copy-missing` | During removal, also copy sources to missing home destinations |

Existing scripts can still use `--no-repo-update` for `--no-git-sync`
and `--restore-missing` for `--copy-missing`.

### Execution and output

Available for updates, removals, and checks:

| Option | Purpose |
|---|---|
| `-v`, `--verbose` | Show unchanged tasks, decisions, timings, and unified diffs for readable merged files in previews. Also available when reading logs. |
| `-q`, `--quiet` | Send only warnings, incomplete outcomes, failure details, and recovery hints to stderr |
| `--format` | Choose an [output format](output-and-exit-codes.md#choose-an-output-format) |
| `--serial` | Run selected work sequentially. The older `--no-parallel` spelling still works. |
| `--non-interactive` | Disable CLI prompts; does not by itself make skipped work fail |
| `--fail-on-skip` | Fail if applicable tasks cannot complete |
| `--no-symbols` | Use text status labels |

### Release verification

The [wrapper and CLI](wrapper-and-self-update.md) check downloads at different times.

| Option | Scope |
|---|---|
| `--skip-attestation` | Skip provenance checks for CLI self-update during updates or removals, not wrapper downloads |
| `DOTFILES_SKIP_ATTESTATION=1` | Skip provenance checks for both the wrapper and CLI self-update |

Neither disables SHA-256 checksums. [Investigate a verification failure](../guides/startup-problems.md#wrapper-download-fails)
rather than bypassing it.
