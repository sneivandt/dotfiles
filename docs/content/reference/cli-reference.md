---
title: CLI reference
description: Look up dotfiles command flags, wrapper bootstrap, configuration paths, stable run IDs, and JSON Lines output for scripts.
---

# CLI reference

`dotfiles [OPTIONS] [COMMAND]` defaults to **`update`**, not help.
Use `dotfiles --help` for the command list or `dotfiles <command> --help`
for accepted options. For task names and dependencies, see
[Task reference](task-reference.md).

Commands below use the installed `dotfiles` launcher and assume a configured
checkout and saved profile. Before installing the launcher, substitute
`./dotfiles.sh` on Linux or `.\dotfiles.ps1` on Windows from the checkout root
(see [Wrapper bootstrap](#wrapper-bootstrap)).

## Command summary

| Command | Purpose |
|---|---|
| `update` (default) | Sync the repository and apply configuration. Installing a missing Arch package can also [upgrade the system](packages.md#what-it-does). |
| `remove` | Detach a limited set of integrations (not a full restore to machine defaults) |
| `check` | Validate configuration and repository files |
| `list` | Discover task selectors or inspect a dependency graph |
| `explain` | Inspect the declaration and planned actions for a [managed home path or system configuration file](#explain) |
| `log` | Read saved run logs |
| `help` | Show general usage, or pass a command name for its flags |

## Command options

Flags can appear before or after the command name. Use `dotfiles --version`
or `dotfiles -V` for the CLI version.

`--color auto|always|never` is accepted by all commands. In the default `auto`
mode, a nonempty `NO_COLOR` disables ANSI styling, a nonempty `CLICOLOR_FORCE`
other than `0` enables it even when piped, and otherwise styling follows
whether the target stream is a terminal. Explicit `--color always` and
`--color never` override both environment variables.

### Configuration selection

Available on `update`, `remove`, `check`, `list`, and `explain`:

| Option | Purpose |
|---|---|
| `-p`, `--profile <name>` | Choose `base` or `desktop` for this run |
| `--root <path>` | Read configuration from a specific checkout |
| `--overlay <path>` | Include private or machine-specific configuration |

Profile and overlay selection have different persistence rules:

| Input | Saved for later runs? |
|---|---|
| `--profile`, `DOTFILES_PROFILE`, `DOTFILES_OVERLAY` | No |
| Answer to the profile prompt | Yes, after configuration loads |
| `--overlay` on `update`, `remove`, or `check` | Yes, even during a preview |
| `--overlay` on `list` or `explain` | No |

Flags take precedence over environment variables, then repository-local Git
settings. See [profile resolution](../guides/profiles-and-categories.md#resolution-priority)
and [overlay selection](../guides/private-overlays.md#selection-and-persistence)
for the exact rules.

### Task selection and previews

| Option | Where it applies |
|---|---|
| `--only <selectors>` | Include tasks in `update`, `remove`, `check`, or a `list` graph |
| `--skip <selectors>` | Exclude tasks in those commands; takes precedence over `--only` |
| `--with-deps` | With `--only`, include both required and ordering dependencies for `update` or an `update` graph |
| `-n`, `--dry-run` | Preview `update` or `remove` |
| `--no-repo-update` | Omit repository synchronization from `update` |
| `--restore-missing` | With `remove`, also create source copies at missing configured home targets |

Pass selectors as comma-separated values or repeated flags. `--only` does
not include prerequisites by default. `--with-deps` expands the selection
before `--skip` excludes tasks. Combining `--only repo` with
`--no-repo-update` is an error.

### Execution and output

Available on `update`, `remove`, and `check`:

| Option | Purpose |
|---|---|
| `-v`, `--verbose` | Include unchanged tasks, decisions, timings, and `--dry-run` unified diff previews for readable merged files (also accepted by `log`) |
| `-q`, `--quiet` | Send only warnings, incomplete outcomes, failure details, and recovery hints to stderr |
| `--format human\|jsonl` | Choose human-readable or JSON Lines output |
| `--no-parallel` | Run selected work sequentially |
| `--non-interactive` | Disable CLI prompts; does not by itself make skipped work fail |
| `--fail-on-skip` | Fail if applicable tasks cannot complete |
| `--no-symbols` | Use text status labels |

`update` and `remove` also accept `--skip-attestation` for CLI self-update.
Unlike `DOTFILES_SKIP_ATTESTATION=1`, the flag cannot bypass wrapper
provenance checks. Neither disables SHA-256 checksums. Investigate an
unexplained verification failure rather than bypassing it.

### Discovery and history

| Option | Where it applies |
|---|---|
| `--format table\|plain\|json` | Task listing, graphs, or `log --list` |
| `--format human\|json` | Structured output for `explain` |
| `--graph update\|remove\|check` | Inspect a command graph with `list` |
| `--all` | Include inapplicable tasks in `list` (cannot combine with `--graph`) |

See [Task discovery output](#task-discovery-output) for graph notation and
[Logs](#logs) for log filtering.

## Repository and overlay paths

`--root .` targets your current directory. Without `--root`, `dotfiles` checks
`DOTFILES_ROOT`, paths relative to its own executable, and then the current
directory (a directly invoked `bin/dotfiles` prefers its own checkout even when
nested inside another one, and wrappers set `DOTFILES_ROOT` to their checkout).

`--root` selects configuration, **not the executable**: an installed launcher
still invokes the binary from its own checkout. Run the target checkout's
wrapper or built binary directly when you need a specific executable.

Use `--overlay <PATH>` for private or machine-specific additions. `update`,
`remove`, and `check` remember an explicit overlay for subsequent runs (even
under `--dry-run`), whereas `list` and `explain` use it for that single call.
See [Private overlays](../guides/private-overlays.md) for setup, path
precedence, worktree confirmation, merging, and scripts.

## Wrapper bootstrap

The repository wrappers fetch or locate the CLI binary and forward your
arguments:

```bash
./dotfiles.sh --version
```

```powershell
.\dotfiles.ps1 --version
```

Both print the version without requiring a profile. If the wrapper needs to
download a binary, it checks the SHA-256 checksum, verifies build provenance
with `gh`, and checks that `--version` reports the requested release before
installing it in `bin/`. A checksum mismatch always stops the download from
being installed. See [Build provenance verification](../guides/security-and-trust.md#build-provenance-verification)
if the publisher or authentication is in doubt. The Linux shell wrapper uses
`flock` from `util-linux` to avoid concurrent installs.

**Even wrapper `--help`, `list`, and `--dry-run` can trigger a download.**
Invoke an existing binary directly if you want to skip bootstrap.

The release publisher comes from Git's `origin` remote unless overridden by
`DOTFILES_RELEASE_REPO=owner/repo`; missing or unsupported remotes fail loudly
instead of falling back to another repo. Forks without published releases need
an explicit publisher override or a
[source build](../development/contributing.md#source-builds); see
[fork setup](../guides/getting-started.md#using-a-fork) for both options.
`--build` compiles from source for that single invocation only.

Release binaries embed their publisher for future self-updates, so changing
`origin` or `DOTFILES_RELEASE_REPO` later does not retarget an existing binary.
Normal development builds never self-update.

Once `launcher` and `path` succeed, open a new shell. The installed launcher
in `~/.local/bin` delegates back to your checkout rather than standing alone,
so keep your checkout at a stable path.

## CLI self-update

`update` and `remove` check for a newer CLI before task selection if the
running binary is a release in the selected checkout's `bin/` with an
embedded publisher. `--only` and `--no-repo-update` do not disable that
check; `DOTFILES_SKIP_SELF_UPDATE=1` does. Fresh release metadata can be
reused for ten minutes. `--dry-run` reports an available version without
installing it or writing release caches.

A failed release lookup leaves the current CLI running. Once a newer release
is found, a failed download or verification stops the run. After [release
verification](../guides/security-and-trust.md#release-downloads), the CLI
checks the exact `--version` output both before and after replacement. If the
installed copy fails that check, it attempts to restore the backup. For an
interrupted replacement, see [CLI does not self-update](../guides/troubleshooting.md#cli-does-not-self-update).

## Task discovery output

```bash
dotfiles list
dotfiles list --all
dotfiles list --graph update
dotfiles list --format json
```

By default, `dotfiles list` groups selectors by `update`, `remove`, and `check`
and hides tasks ruled out by platform or configuration. `--all` includes
those tasks too. Neither option tests installed tools or predicts changes.

Table output sorts selectors alphabetically within each group, while `plain`
(tab-separated) and `json` list each selector once with its command membership.
`list --format json` returns an array of objects with `selector`, `task`
(display name), and `commands` (an array of command names).

### Dependency graphs

`--only` and `--skip` require `--graph` on `list`. To see what a scoped
update would select without repository sync, use `--skip repo` in the graph
and `--no-repo-update` on the actual update:

```sh
dotfiles list --graph update --only git-hooks --with-deps --skip repo
dotfiles update --only git-hooks --with-deps --no-repo-update --dry-run
```

The human graph prints one block per task in dependency order (including
internal tasks), labeling each as `default`, `requested`, `dependency`,
`filtered`, or `skipped`. `requires <-` means a predecessor must succeed;
`after <-` waits without inheriting failure. Filters annotate excluded nodes
instead of hiding them, and internal tasks cannot be selected directly.

Graph JSON replaces `commands` with `internal` (boolean), `blocking` and
`after` (arrays of predecessor selectors), and `selection` (the label above).
The graph shows declared dependencies, not which waits a readiness check
can waive at runtime.

`list` and `explain` need loadable configuration and a profile from `--profile`,
`DOTFILES_PROFILE`, or the saved setting. Neither prompts for a profile nor
saves selections. Passing a linked Git worktree via `--overlay` still requires
confirmation; without an interactive terminal or under CI, that selection
is declined.

## Explain

```bash
dotfiles explain .bashrc
dotfiles explain ~/.config/git/config
dotfiles explain /etc/pacman.conf
dotfiles explain .bashrc --format json
```

`explain <path>` inspects which declaration owns a managed home symlink or
`/etc` system configuration file and what `update` and `remove` would do for
it. Absolute paths are checked as given; `~`-prefixed and relative paths
resolve against the detected home directory. It accepts `--profile`, `--root`,
`--overlay`, `--format human|json`, and `--color`.

For a home path, `explain` checks all active symlink targets for collisions.
A collision elsewhere can fail the command even if the requested path
matched. An absolute `/etc` path uses the system-file declarations instead.
Both lookups report an inactive declaration if only another profile or
category selects the path. No matching declaration is an error.

**A successful lookup doesn't mean the change can proceed.** Check `Update`
and `Remove` for `blocked (...)` and the reason. Human output includes:

| Field | Meaning |
|---|---|
| `Profile` | Active profile name |
| `Active overlay` | Included when an overlay is active |
| `Status` | Shown when the match belongs to another profile (`inactive (not selected by current profile)`) |
| `Declaration` | Owning `conf/symlinks.toml` or `conf/system-files.toml` path and `[section]` |
| `Source` | Tracked source file or directory |
| `Target` | Declared home link or `/etc` destination |
| `Resolved target` / `Target blocked` | Verified target path for active home links, or why target resolution is blocked |
| `Merge strategy` | Merge strategy for `/etc` system files (`toml`, `json`, `ini`, `pam`, or `create-only`) |
| `Permissions` | Matching `conf/chmod.toml` mode for home paths, when declared |
| `Update` | Current state, proposed action, inactive selection, or reason the update is blocked |
| `Remove` | Whether removal would copy the source, leave the target alone, or be blocked |

`--format json` returns one object, not JSON Lines. Use `kind` (`symlink` or
`system-file`) and the boolean `active` rather than parsing a status label.
`declaration` and `section` are separate strings. `profile`, `source`,
`target`, `update`, and `remove` describe the selection and actions. Optional
fields (`overlay`, `resolved_target`, `target_blocked`, `merge_strategy`,
and the `permissions` array) are omitted when absent.

With an existing binary, `explain` runs no tasks, takes no run locks, requests
no elevation, writes no log, and saves no selections. Like `list`, it can
still ask for confirmation of an explicit linked-worktree overlay.

## Logs

After a failure, run the exact `dotfiles log --id ...` command printed by the
CLI. Run IDs stay stable across later runs, unlike numeric history indexes; in
`log --list`, copy the `ID` beside a timestamp, and check `PARENT` to see if a
run was spawned by a restart or elevation.

```bash
dotfiles log                          # newest run
dotfiles log --verbose                # newest run, with diagnostics
dotfiles log --list                   # history and stable run IDs
dotfiles log --list --format json
dotfiles log 2                        # third-newest run
dotfiles log --task symlinks --verbose # one task in the newest run
dotfiles log --raw                    # original stored records
```

| Option | Scope and restrictions |
|---|---|
| `-l`, `--list` | Show history. Only this view accepts `--format table\|plain\|json`. |
| `-c`, `--command <name>` | Filter history before indexing. Accepts `update`, `remove`, `check` (includes old `test` runs), `install`, or `uninstall`. |
| `--id <run-id>` | Select a run by exact ID. Cannot combine with an index, `--list`, or `--command`. |
| `--tree` | With `--id`, show the selected run and its retained descendants. Accepts `--verbose`, but not `--raw` or `--task`. |
| `--task <selector>` | Filter a single run by selector or stored task identity. |
| `-v`, `--verbose` | Expand diagnostics for one run. Cannot combine with `--raw`. |
| `--raw` | Show stored records for one run. |

Default log output shows task outcomes, actions, warnings, and failed-command
output; add `-v` for passing-check counts, task starts, resource operations,
successful and unchecked command diagnostics, timings, and event IDs. Both views
escape NUL bytes as `\0` and keep
unrecognized lines visible. `--raw` copies stored records verbatim. With
`--task`, it preserves the matching records' original bytes and line endings.
Routine successful stdout isn't saved in the first place, and oversized
command output is marked truncated rather than treated as a complete inventory.

Restarted or elevated child processes write their own logs linked via `PARENT`.
`dotfiles log --id <run-id> --tree` prints an indented outline of IDs and
outcomes, then the logs in the same order: parent first, each child's branch
before the next sibling, oldest sibling first. It follows only links through
logs retained in the same directory. Selecting a child doesn't include its
ancestors or siblings.

`unfinished` indicates no finish record yet (the process may still be
running or was killed). Retention keeps the newest 50 Dotfiles logs plus any
older runs still active. The next run can prune those older logs once they
close. Unrelated files are left alone. Reading logs never starts a new logged
run.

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

## Execution output for scripts

Quiet mode (`-q`) preserves logs and exit codes while sending warnings, failed,
blocked, skipped, or interrupted rows, explanatory failure details, and the
recovery hint to stderr (conflicts with `--verbose` and `--format`).

For scripted automation, use JSON Lines (`--format jsonl`):

```bash
dotfiles check --profile base --only diagnostics --format jsonl
```

Wrapper bootstrap logs go to stderr. Each stdout line is a JSON object with
`schema: 1`, `run_id`, `context`, and `type` (`run_start`, `run_scope`,
`run_context`, `task_result`, `task_duration`, `message`, or `run_finish`).
`task_result` carries IDs, selectors, stored statuses (`ok`, `dry_run`,
`not_applicable`, etc.), reasons, and action counts; `run_finish` carries
outcome, elapsed microseconds, and exit code.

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

Match tasks by `selector` rather than internal `task_id` or `context`. Group
records by `run_id`, linking children via `parent_run_id`. Ignore extra fields
and unknown record types, but reject an unrecognized `schema`. The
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

To look up individual task selectors and behaviors, continue to
[Task reference](task-reference.md), or see
[Troubleshooting](../guides/troubleshooting.md) for failure recovery.
