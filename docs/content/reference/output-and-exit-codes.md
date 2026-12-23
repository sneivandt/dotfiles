---
title: Output and exit codes
description: Choose a dotfiles output format, parse JSON Lines records, and interpret exit codes for skipped, failed, or interrupted runs.
---

# Output and exit codes

For scripts, choose the format by command and check the
[process exit code](#exit-behavior). A successful exit can still mean
some tasks were skipped. For the symbols and counts in the terminal,
see [Console output](console-output.md).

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

For the fields returned by each lookup, see [lists and graphs](task-discovery.md#json-and-tsv),
[log history](run-logs.md#history-for-scripts),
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
All records share four fields: `schema` (integer, currently `1`), `run_id`
(opaque string identifying this process), `context` (emitting context, not
a selector) and `type` (record name). The last two are strings.

This excerpt comes from an isolated passing config check (run/task IDs and
elapsed time are normalized, and intermediate scope/context/duration/diagnostic
lines are omitted):

```json title="JSON Lines (fixture excerpt)"
{"schema":1,"run_id":"fixture-run","context":"main","type":"run_start","command":"check","parent_run_id":null}
{"schema":1,"run_id":"fixture-run","context":"fixture-task","type":"task_result","task_id":"fixture-task","selector":"diagnostics","name":"Config diagnostics","status":"passed","reason":null,"actions":{"applied":0,"planned":0,"skipped":0,"failed":0,"interrupted":0,"not_attempted":0}}
{"schema":1,"run_id":"fixture-run","context":"main","type":"run_finish","outcome":"succeeded","elapsed_us":0,"exit_code":0}
```

### JSON Lines record fields

Fields below are strings unless noted. A nullable field can contain JSON
`null`. An omitted field isn't present in the object.

| Type | Additional fields |
|---|---|
| `run_start` | `command`, nullable `parent_run_id` for a restarted or elevated child |
| `run_scope` | `only`, `skip` (arrays of strings), `with_deps`, `no_repo_update` (booleans). The latter records `--no-git-sync`. |
| `run_context` | `profile`, `platform`, `dry_run` (boolean) |
| `task_result` | `task_id`, `name`, `status`, nullable `reason`, `actions` (object). Internal tasks can omit `selector`. |
| `task_duration` | `task_id`, `elapsed_us` (integer microseconds) |
| `message` | `event`, `text` (diagnostic content, not a stable identifier) |
| `run_finish` | `outcome` (`succeeded`, `failed`, `interrupted`), `exit_code` (integer), `elapsed_us` (integer microseconds) |

`status` is one of `changed`, `ok`, `passed`, `dry_run`, `not_applicable`,
`skipped`, `blocked`, `interrupted` or `failed`. The terminal calls `ok`
unchanged and `dry_run` planned. Inapplicable tasks can have records even
when absent from [console totals](console-output.md#summary-and-timing).

`actions` counts items, not tasks. Its integer fields are `applied`,
`planned`, `skipped`, `failed`, `interrupted` and `not_attempted`.
`unmet` counts applicable actions that couldn't complete and is omitted
when zero. A failed task can still have applied actions.

### Reading a stream

Match tasks by public selector. Use `task_id` within one run to join a
duration to a result, not the order of adjacent lines. Group records by
run ID and follow parent IDs to connect related runs. Ignore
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
