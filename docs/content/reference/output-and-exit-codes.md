---
title: Output and exit codes
description: Choose a dotfiles output format, parse JSON Lines records, and interpret exit codes for skipped, failed, or interrupted runs.
---

# Output and exit codes

For scripts, choose the format by command and check the
[process exit code](#exit-behavior). A successful exit can still mean
some tasks were skipped. For the symbols and counts in the terminal,
see [Console output](../guides/everyday-commands.md#console-output).

## Choose an output format

| Command | Default | Other values for `--format` |
|---|---|---|
| `up`, `rm`, `check` | `human` | `jsonl` (one record per line) |
| `list`, `graph`, `log --list` | `table` | `tsv`, `json` |
| `why` | `human` | `json` (one object) |

`tsv` writes tab-separated rows without a header. The older `plain`
spelling produces the same output. Reading a single log doesn't accept
`--format`. Use `--raw` for the original stored records, or
`dot log -l --format json` for machine-readable history.

For the fields returned by each lookup, see [task listings](cli-reference.md#task-discovery-output),
[dependency graphs](cli-reference.md#dependency-graphs), [log history](run-logs.md#history-for-scripts),
and [path lookup](path-lookup.md#path-lookup-json).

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
