---
title: Automation and concurrency
description: Run dotfiles without prompts, distinguish CI from redirected input, handle skipped tasks, and understand locks and Ctrl-C.
---

# Automation and concurrency

Disabling prompts and requiring complete work are separate decisions.
Only CI mode automatically does both.

## Unattended runs

For `up`, `rm` and `check`, these conditions combine. A row shows what
that condition does on its own:

| Condition | CLI prompts | Fail on incomplete applicable work |
|---|---|---|
| Interactive terminal, defaults | Allowed | No |
| `--non-interactive` | Disabled | No |
| Standard input isn't a terminal | Disabled | No |
| `--format jsonl` | Disabled | No |
| `--fail-on-skip` | Allowed | Yes |
| `CI` present, even empty or `false` | Disabled | Yes |

Redirecting stdout alone isn't the same as redirecting stdin. CI can
also change which tasks apply. Inapplicable tasks aren't failures, and
strict handling doesn't add filtered tasks or missing dependencies.

For an unattended check with an explicit profile and strict skip handling:

```sh
dot check -p base --non-interactive --fail-on-skip
```

If Agent Package Manager (APM) is missing, plugin validation skips and
this command fails. Check the [process exit code](output-and-exit-codes.md#exit-behavior)
even if you're also parsing output. CLI prompt controls don't restrict
what an [overlay script](overlay-scripts.md#script-protocol) can do.

## Concurrent runs

Run only one update, removal, or check at a time for a given checkout, Git
overlay, or home directory. This includes previews and separate clones.
You can still list tasks and read logs while a run is active.
Linked worktrees share repository coordination. [Lock locations](state-and-storage.md#run-locks)
don't depend on where you send the logs.

Within a run, independent tasks can execute in parallel. `--serial`
changes that scheduling, not the locks, task selection or failure rules.
It doesn't make the run transactional.

## Interrupting a run

1. Press Ctrl-C once to stop scheduling new tasks and let the CLI shut down.
   It can terminate an in-flight subprocess; don't assume its work finished.
2. Press Ctrl-C a second time to request a force quit. In an interactive
   terminal, the confirmation prompt defaults to no.
3. Confirming (or pressing Ctrl-C again while the prompt is open) exits
   immediately. In non-interactive mode, the second Ctrl-C force-quits without
   prompting.

Neither graceful cancellation nor force quit rolls back completed changes.
A force quit can leave external installers running. Check for them before
[recovering from a partial update](../guides/troubleshooting.md#recover-from-a-partial-update).
