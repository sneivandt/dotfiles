---
title: Run logs
description: Find log files on Linux and Windows, filter dot log history by command and mode, and follow restarts or elevation by run ID.
---

# Run logs

`dot log` reads the most recent run, **including previews and checks**.
Use `dot log -l` to find a run by time and outcome. After a failure,
use the exact command printed by the CLI: the run ID stays stable across
retries, but the history index doesn't. Reading logs never creates a log.

## Log locations

`DOTFILES_LOG_DIR` overrides the whole log directory, even with a relative
path. Otherwise, look here:

- **Linux:** `~/.local/state/dotfiles/logs`, or `dotfiles/logs` under
  `XDG_STATE_HOME` if it's an absolute path.
- **Windows:** `%LOCALAPPDATA%\dotfiles\logs`. If `LOCALAPPDATA` isn't
  an absolute path, look under `%USERPROFILE%\AppData\Local\dotfiles\logs`.

If neither the state nor home variable supplies an absolute path, the
CLI uses `./dotfiles/logs`.
An unreadable directory raises an error rather than showing empty history.
[Check logs for private data](../guides/security-and-trust.md#sharing-logs)
before sharing them.

## Log filters

`dot log [INDEX]` counts back from the newest matching run (index 0).
For example, these commands list updates, read the latest non-preview
update, and read the **third** newest preview of an update:

```sh
dot log -l -c up
dot log -c up --mode apply
dot log 2 -c up --mode preview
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

**Mode isn't outcome.** An applied update may have failed or changed
nothing. Runs without recorded context show `unknown` rather than counting
as applied updates.

### History for scripts

`dot log -l --format json` writes an array, not [JSON Lines](output-and-exit-codes.md#execution-output-for-scripts).
Use the ID, not the filtered index, to select the same run later.

| Fields | Type and meaning |
|---|---|
| `index`, `size_bytes` | Integers: position in the filtered history and file size in bytes |
| `id`, `parent_id` | Opaque strings. Parent ID can be `null`. |
| `when`, `command` | Strings: UTC timestamp and recorded command |
| `profile`, `duration_us` | Profile string and integer microseconds. Either can be `null`. |
| `mode` | `preview`, `apply`, `check` or `unknown` |
| `outcome` | `succeeded`, `failed`, `interrupted`, `unfinished` or `unknown` |

For example, a history containing one successful check (illustrative ID
and timings):

```json
[
  {
    "index": 0, "when": "2026-01-01 12:00:00Z",
    "command": "check", "mode": "check", "outcome": "succeeded",
    "duration_us": 120000, "profile": "base", "size_bytes": 2864,
    "id": "20260101T120000Z-check-123", "parent_id": null
  }
]
```

TSV has no header. The order is index, time, command, outcome, formatted
duration, profile, bytes, ID, parent ID, then mode. Missing duration,
profile, or parent ID appears as `-`.

## Read a single run

Set `run_id` to an ID from history. To see only the Symlinks task in that run:

```sh
dot log --id "$run_id" --task symlinks -v
```

- **Default:** task outcomes, actions, warnings, and failed command output.
  A line like `Symlinks · Planned · link ~/.bashrc` shows both the task
  outcome and the action. The log omits a separate **Planned** line unless
  it adds a reason or the task showed no plan details.
- **Verbose:** adds passing check counts, task starts, resource operations,
  diagnostics for successful and unchecked commands, timings, and event IDs.
- **Raw:** copies stored records verbatim. A task filter preserves the
  original bytes and line endings of matching records.

If a task started but hasn't logged a result or any other visible activity,
the default view suggests `--verbose` to see its diagnostics. A task filter
that matches no records returns an error.

Default and verbose views escape NUL bytes as `\0` and keep unrecognized
lines visible. Raw output can't recover anything the logger didn't save.
It normally omits successful command stdout and marks oversized output
as truncated.

## Follow restarts and elevation

Restarted or elevated child processes write separate logs. Find the original
run in the **Parent** column of `dot log -l` and set `run_id` to its ID.
`dot log --id "$run_id" --tree` prints an indented outline of IDs and
outcomes, then the logs in the same order: parent first, each child's branch
before the next sibling, oldest sibling first. It follows only links through
logs retained in the same directory. Selecting a child doesn't include its
ancestors or siblings.

## Retention and unfinished runs

`unfinished` means there's no finish record. The process may still be
running or may have been killed. Dotfiles keeps the newest 50 logs plus
any older runs still active. The next run can prune those older logs once
they close. Unrelated files are left alone. Before retrying an interrupted
run, [check what already changed](../guides/troubleshooting.md#recover-from-a-partial-update).
