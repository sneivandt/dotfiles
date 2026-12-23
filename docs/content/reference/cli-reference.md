---
title: Commands and flags
description: Use the dotfiles CLI reference to check flag syntax, profile and overlay precedence, task filters, and dependency graph labels.
---

# Commands and flags

Usage: `dot [OPTIONS] [COMMAND]`. **Omitting the command selects `up`.**
Square brackets mark optional arguments. Use `dot help up` or `dot help log`
for command-specific help.

Jump to [task filters](#task-selection-and-previews),
[profiles and overlays](#configuration-selection), or
[dependency graphs](#dependency-graphs). For what each task
changes, see [Task catalog](task-reference.md).

## Find by question

| Question | Reference |
|---|---|
| Which configuration wins when an overlay sets the same value? | [Configuration](configuration-files-and-paths.md#categories-and-overlays) |
| When does the wrapper download or the CLI replace the binary? | [Wrapper and self-update](wrapper-and-self-update.md) |
| Which file owns this path? | [Path lookup](path-lookup.md) |
| Where can I find a previous run? | [Run logs](run-logs.md) |
| How can a script tell whether a run failed? | [Output and exit codes](output-and-exit-codes.md) |

## Commands

Examples assume an installed [launcher](launcher.md) and a saved profile.
From a fresh checkout, use `./dotfiles.sh` on Linux or `.\dotfiles.ps1` on
Windows instead of `dot`. The [wrapper](wrapper-and-self-update.md) can download
the CLI even for help. Set variables such as `destination` to your own values.

| Command | Effect |
|---|---|
| `dot up -n` or `dot -n` | [Preview changes](../guides/everyday-commands.md#dry-run-scope). Overlay scripts can still run. |
| `dot up` or `dot` | Sync and apply configuration. Installing a missing Arch package can [upgrade the system](packages.md#what-it-does). |
| `dot rm -n` | [Preview removal](../guides/remove-or-move-dotfiles.md). Overlay scripts can still run. Omit `-n` to detach integrations, not to restore previous settings. |
| `dot check` | [Validate declarations and sources](task-reference.md#validation-tasks), not installed state |
| `dot log [index]` | [Read a saved run](run-logs.md), newest first. Use `dot log -l` to list IDs and outcomes. |
| `dot list [--all]` | Find [task selectors](task-reference.md) by command |
| `dot graph "$command"` | Inspect [dependencies](#dependency-graphs) for `up`, `rm`, or `check` |
| `dot why "$destination"` | Inspect one [home link or system file](path-lookup.md) by destination |
| `dot help [command]` | Show general usage or one command's flags |

The launcher also provides `dotfiles` as an alias for `dot`. For routine
workflows, see [Everyday commands](../guides/everyday-commands.md).

## Command options

Flags can appear before or after the command name. Use `dot --version`
or `dot -V` for the CLI version. The version line keeps the `dotfiles` prefix
so existing wrappers can verify releases.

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
| `--root "$checkout_path"` | Read configuration from a specific checkout |
| `--overlay "$overlay_path"` | Include private or machine-specific configuration |

Profile and overlay selection have different persistence rules:

| Input | Saved for later runs? |
|---|---|
| `--profile`, `DOTFILES_PROFILE`, `DOTFILES_OVERLAY` | No |
| Answer to the profile prompt | Yes, after configuration loads |
| `--overlay` during an update, removal, or check | Yes, even during a preview |
| `--overlay` when listing tasks, viewing a graph, or inspecting a path | No |

Flags take precedence over environment variables, then repository-local Git
settings. See [profile resolution](../guides/profiles-and-categories.md#resolution-priority)
and [overlay selection](../guides/private-overlays.md#selection-and-persistence)
for the exact rules.

### Task selection and previews

| Option | Where it applies |
|---|---|
| `-o`, `--only "$selectors"` | Select tasks for updates, removals, checks, or dependency graphs |
| `-s`, `--skip "$selectors"` | Exclude tasks from those selections |
| `--with-deps` | With `--only`, include required and ordering dependencies in updates or update graphs |
| `-n`, `--dry-run` | Preview an update or removal |
| `--no-git-sync` | During updates, skip Git sync for the checkout and overlay without disabling CLI self-update |
| `--copy-missing` | During removal, also copy sources to missing home destinations |

Separate selectors with commas or repeat the flag. For example,
`-o symlinks,git-hooks` and `-o symlinks -o git-hooks` select the same tasks.
Use the **Selector** column from `dot list`, not the display name.
Matching ignores case and treats punctuation and whitespace as separators.
Partial, unknown, and ambiguous selectors are errors.

Selection starts with the named tasks, or all tasks for that command if
you omit `--only`. Dependency expansion is opt-in. Exclusions apply last,
even after expansion. An empty selection is an error, as is combining
`--only repo` with `--no-git-sync`. Existing scripts can still use
`--no-repo-update` for `--no-git-sync` and `--restore-missing` for `--copy-missing`.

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

### Discovery and history

Use `dot list --all` to include inactive tasks. Graphs don't accept
`--all`. The older `list --graph "$command"` spelling still works for
`graph "$command"`. See [Task discovery output](#task-discovery-output)
for graph notation and [Run logs](run-logs.md#log-filters) for history filters.

## Repository and overlay paths

Use `--root .` to read configuration from your current directory. Without
an explicit root, the CLI checks `DOTFILES_ROOT`, paths relative to the
executable, then the current directory. Wrappers set the variable to their
own checkout. A binary invoked directly prefers its own checkout even
when it's nested inside another.

The root selects configuration, **not the executable**. To run a particular
binary, invoke it or its checkout's wrapper directly.

For private or machine-specific additions, see [Private overlays](../guides/private-overlays.md).
Check [which choices persist](#configuration-selection) before previewing
another overlay.

## Task discovery output

```sh
dot list
dot list --all
dot graph up
dot list --format json
```

The default list groups tasks by command. It hides tasks ruled out by
platform, configuration, or the CI environment. Add `--all` to include
those tasks too. Neither option tests installed tools or predicts changes.

The table sorts selectors alphabetically within each group. Tab-separated
text and JSON list each selector once with the commands that accept it.
The JSON array contains objects with `selector`, `task`
(display name), and `commands` (an array of command names).

### Dependency graphs

Task filters work on graphs, not on the ordinary list. To compare a graph
with an update that skips Git sync, exclude the repository task from the
graph too:

```sh
dot graph up -o git-hooks --with-deps -s repo
dot -n -o git-hooks --with-deps --no-git-sync
```

The graph prints one block per task in dependency order, including
internal tasks you can't select directly. Filters label excluded tasks
instead of hiding them.

| Selection | Meaning |
|---|---|
| `default` | Included without an explicit `--only` |
| `requested` | Named by `--only` |
| `dependency` | Added by `--with-deps` |
| `filtered` | Outside the requested selection |
| `skipped` | Explicitly excluded by `--skip`, not a runtime result |

`requires <-` means a predecessor must succeed. `after <-` waits without
inheriting failure. See [Read an expanded graph](task-reference.md#read-an-expanded-graph)
for a before-and-after example.

Graph JSON replaces `commands` with `internal` (boolean), `blocking` and
`after` (arrays of predecessor selectors), and `selection` (the label above).
The graph shows declared dependencies, not which waits a readiness check
can waive at runtime.

Task listings, graphs, and path lookups need valid configuration and a
[profile](#configuration-selection). None prompts for a profile or saves
your choices. Explicitly selecting a linked Git worktree as an overlay still
requires confirmation. The CLI declines that choice in CI or without an
interactive terminal.
