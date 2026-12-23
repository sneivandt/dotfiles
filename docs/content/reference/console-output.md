---
title: Console output
description: Read terminal status symbols, task totals, elapsed times and restart notices, and distinguish planned work from applied changes.
---

# Console output

Start with the header to check the run mode, platform, and active selections.
Upgrade and sync notices appear below it. Tasks print as they finish, not
necessarily in configuration order. Read the indented actions as well as the
status: one task can change many files or packages. When the details show
only some of the applied or planned actions, the task row includes the total.

## Task statuses

| Status | Meaning |
|---|---|
| ✓ CHANGED or PASSED | Changes were applied, or a check passed |
| ~ PLANNED | A dry run found changes to make |
| ○ UNCHANGED | Already matches configuration; visible in verbose mode |
| ⊘ SKIPPED | Read the reason. If it says “ran in elevated session”, look in the child log. |
| ⊖ BLOCKED | A required task didn't succeed |
| ⊗ INTERRUPTED | Work stopped during cancellation |
| ✗ FAILED | An operation failed |

The spinner and completed task rows show elapsed time for steps lasting at
least two seconds. Add `--verbose` to see every duration, unchanged tasks,
and the reasons behind decisions. Use `--no-symbols` for text labels.
Quiet mode sends warnings, incomplete tasks, failure details, and recovery
hints to stderr. See [Command options](cli-reference.md#command-options)
for color and output controls.

## Summary and timing

The summary counts tasks, not individual actions. **Unchanged** means the task
already matched its declaration. Inapplicable and internal tasks stay out of
normal totals; **No applicable tasks** doesn't mean a check passed.

Here is an illustrative update that upgraded the CLI and synced the repository,
with all configured tasks already up to date:

```text
Updating · desktop profile · Arch Linux

CLI upgraded · v2026.01.01-1 → v2026.01.01-2
Repository synced · reloading configuration

Tasks · 17 unchanged · 3.4s
```

The reload notice accounts for the sync; the summary doesn't count it again.
The duration spans the whole invocation. An exit code of 0 can include skipped
work: use `--fail-on-skip` when completeness matters. If a task failed or was
blocked, [read the failed run](../guides/troubleshooting.md#read-the-failed-run) before
retrying. Earlier changes stay in place.
