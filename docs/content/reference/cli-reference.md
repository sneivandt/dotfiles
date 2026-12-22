---
title: CLI reference
description: Look up dot up options and dot log filters, then check task selectors, wrapper behavior, configuration paths, and JSON Lines output.
---

# CLI reference

Usage: `dot [OPTIONS] [COMMAND]`. **Omitting the command selects `up`.**
Square brackets mark optional arguments. Use `dot help up` or `dot help log`
for command-specific help.

For automation, see [output formats](#choose-an-output-format),
[JSON Lines records](#execution-output-for-scripts), and [exit codes](#exit-behavior).
Set variables such as `run_id` to your own values before running examples.

## Update and log

| Command | Effect |
|---|---|
| `dot up -n` or `dot -n` | [Preview changes](../guides/everyday-commands.md#dry-run-scope). Overlay scripts can still run. |
| `dot up` or `dot` | Sync and apply configuration. Installing a missing Arch package can [upgrade the system](packages.md#what-it-does). |
| `dot log [index]` | [Read a saved run](#logs), newest first |
| `dot log --list` | Find run IDs, outcomes, and parent runs |
| `dot log --id "$run_id"` | Read the same run by ID from `dot log --list` even after a retry |

See [update options](#task-selection-and-previews) and [log filters](#logs),
or follow the [update and log walkthrough](../guides/everyday-commands.md).

## Other commands

| Command syntax | Purpose |
|---|---|
| `dot rm [-n]` | [Detach managed integrations](task-reference.md#remove-tasks) or preview removal. Does not restore previous settings. |
| `dot check` | [Validate declarations and sources](task-reference.md#validation-tasks), not installed state |
| `dot list [--all]` | Find [task selectors](task-reference.md) by command |
| `dot graph "$command"` | Inspect [dependencies](#dependency-graphs) for `up`, `rm`, or `check` |
| `dot why "$destination"` | Inspect one [home link or system file](#why) by destination |
| `dot help [command]` | Show general usage or one command's flags |

Examples assume an installed [launcher](launcher.md) and a saved profile.
`dotfiles` is an alias for `dot`. From a fresh
checkout, substitute `./dotfiles.sh` on Linux or `.\dotfiles.ps1` on Windows
and [select a profile](#configuration-selection) for commands that need one.
The [wrapper](#wrapper-bootstrap) can download the CLI even for help.

## Command options

Flags can appear before or after the command name. Use `dot --version`
or `dot -V` for the CLI version. The version line keeps the `dotfiles` prefix
so existing wrappers can verify releases.

All commands accept `--color auto|always|never`. Forcing color on or off
overrides the environment. In automatic mode (the default), the first
matching rule wins:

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
| `--format` | Choose an [output format](#choose-an-output-format) |
| `--serial` | Run selected work sequentially. The older `--no-parallel` spelling still works. |
| `--non-interactive` | Disable CLI prompts; does not by itself make skipped work fail |
| `--fail-on-skip` | Fail if applicable tasks cannot complete |
| `--no-symbols` | Use text status labels |

Updates and removals also accept `--skip-attestation` for CLI self-update.
Unlike `DOTFILES_SKIP_ATTESTATION=1`, the flag cannot bypass wrapper
provenance checks. Neither disables SHA-256 checksums. Investigate an
unexplained verification failure rather than bypassing it.

### Choose an output format

| Command | Default | Other values for `--format` |
|---|---|---|
| `up`, `rm`, `check` | `human` | `jsonl` (one record per line) |
| `list`, `graph`, `log --list` | `table` | `tsv`, `json` |
| `why` | `human` | `json` (one object) |

`tsv` writes tab-separated rows without a header. The older `plain`
spelling produces the same output. Reading a single log doesn't accept
`--format`. Use `--raw` for the original stored records, or
`dot log -l --format json` for machine-readable history.

### Discovery and history

Use `dot list --all` to include inactive tasks. Graphs don't accept
`--all`. The older `list --graph "$command"` spelling still works for
`graph "$command"`. See [Task discovery output](#task-discovery-output)
for graph notation and [Logs](#logs) for history filters.

## Logs

`dot log [INDEX]` counts back from the newest matching run (index 0).
After a failure, use the exact `dot log --id ...` command printed by the
CLI. A run ID stays stable across retries. A history index doesn't.

```sh
dot log                    # newest run
dot log -v                 # newest run, with diagnostics
dot log -l                 # history and stable run IDs
dot log 2                  # third-newest run
dot log --task symlinks -v # one task in the newest run
dot log --raw              # original stored records
```

| Option | Scope and restrictions |
|---|---|
| `-l`, `--list` | Show history. Only this view accepts `--format table\|tsv\|json`. |
| `-c`, `--command "$command"` | Filter history before indexing. Accepts `up`, `rm`, `check` (includes old `test` runs), `install`, or `uninstall`. |
| `--mode "$mode"` | Filter by `preview`, `apply`, `check`, or `unknown` before indexing. Combine with `--command` to narrow the selection. |
| `--id "$run_id"` | Select a run by exact ID. Cannot combine with an index, `--list`, `--command`, or `--mode`. |
| `--tree` | With `--id`, show the selected run and its retained descendants. Accepts `--verbose`, but not `--raw` or `--task`. |
| `--task "$selector"` | Filter a single run by selector or stored task identity. |
| `-v`, `--verbose` | Expand diagnostics for one run. Cannot combine with `--raw`. |
| `--raw` | Show stored records for one run. |

`dot log -c up --mode apply` selects the latest non-preview update, even
if it failed or changed nothing. History shows the mode in the **Mode**
column, the JSON `mode` field, and the last TSV field. Runs without recorded
context show `unknown` rather than counting as applied updates.

### Read a single run

- **Default:** task outcomes, actions, warnings, and failed command output.
  A line like `Symlinks · Planned · link ~/.bashrc` shows both the task
  outcome and the action. The log omits a separate **Planned** line unless
  it adds a reason or the task showed no plan details.
- **Verbose:** adds passing check counts, task starts, resource operations,
  diagnostics for successful and unchecked commands, timings, and event IDs.
- **Raw:** copies stored records verbatim. A task filter preserves the
  original bytes and line endings of matching records.

Default and verbose views escape NUL bytes as `\0` and keep unrecognized
lines visible. Raw output can't recover anything the logger didn't save.
It normally omits successful command stdout and marks oversized output
as truncated.

### Follow restarts and elevation

Restarted or elevated child processes write separate logs. Find the original
run in the **Parent** column of `dot log -l` and set `run_id` to its ID.
`dot log --id "$run_id" --tree` prints an indented outline of IDs and
outcomes, then the logs in the same order: parent first, each child's branch
before the next sibling, oldest sibling first. It follows only links through
logs retained in the same directory. Selecting a child doesn't include its
ancestors or siblings.

### Retention and unfinished runs

`unfinished` means there's no finish record. The process may still be
running or may have been killed. Dotfiles keeps the newest 50 logs plus
any older runs still active. The next run can prune those older logs once
they close. Unrelated files are left alone. Reading logs never creates a log.

### Log locations

`DOTFILES_LOG_DIR` overrides the log folder (relative paths allowed). Otherwise
the defaults are:

- Linux: `~/.local/state/dotfiles/logs`
- Windows: `%USERPROFILE%\AppData\Local\dotfiles\logs`

An absolute `XDG_STATE_HOME` (Linux) or `LOCALAPPDATA` (Windows) replaces the
state base directory (appending `dotfiles/logs`), with `./dotfiles/logs` as the
final fallback if standard variables are empty or relative. An unreadable log
directory raises an error rather than showing empty history. **Check logs for
private paths, config values, and tool output before sharing them.**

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

## Why

Pass a **destination**, not the source in the checkout. For example,
use `.bashrc`, not `symlinks/bashrc`. Relative paths start at home, even
when you run the command from another directory.

```sh
dot why .bashrc
dot why .config/nvim/init.vim
dot why /etc/pacman.conf
dot why .bashrc --format json
```

The lookup shows which declaration owns a home link or system file and
what an update or removal would do. It accepts absolute paths and paths
starting with a tilde. Use the same [profile and overlay](#configuration-selection)
as the run you're investigating.

For a home path, the CLI checks all active symlink targets for collisions.
A collision elsewhere can fail the command even if the requested path
matched. An absolute `/etc` path uses the system-file declarations instead.
Both lookups report an inactive declaration if only another profile or
category selects the path. No matching declaration is an error.

For a path inside a linked directory, the CLI shows the corresponding
source path as well as the owning link. For example, on Linux,
`.config/nvim/init.vim` maps to `symlinks/vim/init.vim`. **Up** and
**Rm** describe the whole `.config/nvim` link, not just that file.

### Read the result

**A successful lookup doesn't mean the change can proceed.** Read the
Up and Rm lines for any reason the action is blocked.

| Field | Meaning |
|---|---|
| Profile | Active profile name |
| Active overlay | Shown only when an overlay is active |
| Status | Explains why a declaration is inactive |
| Declaration | Path and section in the symlink or system file configuration |
| Source | Tracked source file or directory |
| Target | Declared home link or system destination |
| Requested path / Requested source | File inside a linked directory and its corresponding source |
| Up/Rm scope | For a nested path, the action applies to the directory link |
| Resolved target / Target blocked | Verified destination for an active home link, or why it couldn't be resolved |
| Merge strategy | How the [system file](system-files.md#configuration) will be updated |
| Permissions | Declared home file mode, if any |
| Up | Current state, proposed action, inactive selection, or reason the update is blocked |
| Rm | Whether removal would copy the source, leave the target alone, or be blocked |

### Path lookup JSON

JSON output is one object, not JSON Lines. Read the boolean `active`
instead of parsing the status label. Optional fields are omitted when absent.

| JSON fields | Contents |
|---|---|
| `kind`, `active` | Resource type (`symlink` or `system-file`) and whether it's selected |
| `profile`, `overlay` | Profile and optional overlay |
| `declaration`, `section` | File and section as separate strings |
| `source`, `target` | Declared paths |
| `requested_path`, `requested_source`, `action_scope` | For a nested lookup, the requested home path, corresponding source path, and scope (`directory link`) |
| `up`, `rm` | Actions for the current state |
| `resolved_target`, `target_blocked` | Optional resolved path or reason resolution failed |
| `merge_strategy`, `permissions` | Optional merge strategy or array of permission rules |

With an existing binary, a lookup runs no tasks, takes no run locks, requests
no elevation, writes no log, and saves no selections. Like a task listing, it can
still ask for confirmation of an explicit linked-worktree overlay.

## Wrapper bootstrap

The repository wrappers fetch or locate the CLI binary and forward your
arguments:

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh --version
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 --version
```

</template>
</PlatformCommands>

Both print the version without requiring a profile. If the wrapper needs to
download a binary, it checks the SHA-256 checksum, verifies build provenance
with `gh`, and checks that `--version` reports the requested release before
installing it in `bin/`. A checksum mismatch always stops the download from
being installed. See [Build provenance verification](../guides/security-and-trust.md#build-provenance-verification)
if the publisher or authentication is in doubt. The Linux shell wrapper uses
`flock` from `util-linux` to avoid concurrent installs.

**Even asking for help, listing tasks, or previewing changes can trigger a download.**
Invoke an existing binary directly if you want to skip bootstrap.

The release publisher comes from Git's `origin` remote unless overridden by
`DOTFILES_RELEASE_REPO=owner/repo`; missing or unsupported remotes fail loudly
instead of falling back to another repo. Forks without published releases need
an explicit publisher override or a
[source build](../development/contributing.md#source-builds); see
[fork setup](../guides/quickstart.md#using-a-fork) for both options.
`--build` compiles from source for that single invocation only.

Release binaries embed their publisher for future self-updates, so changing
`origin` or `DOTFILES_RELEASE_REPO` later does not retarget an existing binary.
Normal development builds never self-update.

Once the Launcher and PATH tasks succeed, open a new shell. The installed launcher
in `~/.local/bin` delegates back to your checkout rather than standing alone,
so keep your checkout at a stable path.

## CLI self-update

Updates and removals check for a newer CLI before selecting tasks. This
requires a release binary with an embedded publisher in the selected
checkout's `bin/` directory. The CLI can reuse release metadata for ten
minutes. Previews report a newer version without installing it or writing
release caches.

Neither filtering tasks nor skipping Git sync disables the release check.
To keep the current CLI, set `DOTFILES_SKIP_SELF_UPDATE=1`.

The CLI allows ten seconds for release discovery, including GitHub login
lookup and retries. If discovery fails or times out, the current CLI continues.
Downloads have a separate timeout. When provenance verification is required,
the CLI checks for `gh` before downloading the checksum or binary.

A missing prerequisite, failed download, or failed verification stops the run.
After [release verification](../guides/security-and-trust.md#release-downloads), the CLI
checks the exact `--version` output both before and after replacement. If the
installed copy fails that check, it attempts to restore the backup. For an
interrupted replacement, see [CLI does not self-update](../guides/troubleshooting.md#cli-does-not-self-update).

## Execution output for scripts

Quiet mode (`-q`) preserves logs and exit codes while sending warnings, failed,
blocked, skipped, or interrupted rows, explanatory failure details, and the
recovery hint to stderr (conflicts with `--verbose` and `--format`).

For scripted automation, use JSON Lines (`--format jsonl`):

```sh
dot check -p base -o diagnostics --format jsonl
```

Wrapper bootstrap logs go to stderr. Each stdout line is one JSON object.
All records share four fields: schema version, run ID, context, and type.
The type determines what else to read.

| Record type | What to look for |
|---|---|
| `run_start`, `run_scope`, `run_context` | Command, selections, and execution context |
| `task_result` | Task identity, selector, stored status (such as `dry_run`), reason, and action counts |
| `task_duration`, `message` | Timings and diagnostics |
| `run_finish` | Outcome, elapsed microseconds, and exit code |

This excerpt comes from an isolated passing config check (run/task IDs and
elapsed time are normalized, and intermediate scope/context/duration/diagnostic
lines are omitted):

```json title="JSON Lines (fixture excerpt)"
{"schema":1,"run_id":"fixture-run","context":"main","type":"run_start","command":"check","parent_run_id":null}
{"schema":1,"run_id":"fixture-run","context":"fixture-task","type":"task_result","task_id":"fixture-task","selector":"diagnostics","name":"Config diagnostics","status":"passed","reason":null,"actions":{"applied":0,"planned":0,"skipped":0,"failed":0,"interrupted":0,"not_attempted":0}}
{"schema":1,"run_id":"fixture-run","context":"main","type":"run_finish","outcome":"succeeded","elapsed_us":0,"exit_code":0}
```

| Field | Type and consumer contract |
|---|---|
| `schema` | Integer envelope version; this format uses `1` |
| `run_id` | Opaque string identifying this started process; group records by it |
| `context` | String identifying the emitting context, not a task selector |
| `type` | String determining the record's remaining fields |
| `parent_run_id` | String or `null` on a start record; links a restarted/elevated child to its parent |
| `task_id`, `selector` | Opaque task identity and public selector; internal task records may omit `selector` |
| `status`, `reason` | Stored status string and a string or `null` explaining the result |
| `actions` | Object of integer item counts; these are not task totals |
| `outcome`, `exit_code`, `elapsed_us` | Finish outcome string, integer process code, and integer elapsed microseconds |

Match tasks by public selector, not by internal identity or context. Group
records by run ID and follow parent IDs to connect related runs. Ignore
extra fields and unknown record types, but reject an unfamiliar schema version. The
[documentation contract fixture](https://github.com/sneivandt/dotfiles/blob/main/cli/tests/docs_contracts.rs)
verifies this excerpt against real CLI output.

JSON Lines disables CLI prompts, keeps parse errors and logging warnings on
stderr, and writes detailed subprocess output to logs. Check the process
exit code as well: a parse error can precede `run_start`, and a hard kill
can leave no `run_finish`.

**Closing stdout does not cancel a run:** a broken pipe stops stdout writes,
but managed work continues to completion.

## Exit behavior

| Exit code | Meaning |
|---|---|
| `0` | No failures; skipped work is allowed unless strict skip handling is enabled |
| `1` | Configuration/runtime failure, task failure, or incomplete applicable work with `--fail-on-skip` or `CI` |
| `2` | Invalid command-line usage |
| `130` | Interrupted; a genuine task failure takes precedence during graceful shutdown |

Exit code 0 can include skipped tasks. For automation that requires every
applicable task to finish, use `--fail-on-skip`. After a failure, [inspect
the run](../guides/troubleshooting.md#read-the-failed-run) before retrying:
completed changes remain in place.
