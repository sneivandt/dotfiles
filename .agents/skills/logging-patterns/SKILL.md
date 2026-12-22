---
name: logging-patterns
description: >
  Use for Rust console and log rendering, task records, progress, summaries,
  JSON Lines, and terminal-screenshot.svg. Subprocess capture policy belongs
  to error-handling-patterns.
---

# Logging and console output

See [Console output](../../../docs/content/guides/everyday-commands.md#console-output)
and [JSON Lines](../../../docs/content/reference/output-and-exit-codes.md#execution-output-for-scripts).

## Task output

- The executor records tasks by `log_key()`. Use `ExecutionSummary` to decide
  whether later phases can run. Workers inherit task context. Restarted or
  elevated children receive the parent run ID.
- Show rows in completion order. Persist `NotApplicable` tasks but omit them
  from rows and totals, reducing the progress denominator as they finish.
- Emit typed actions once before buffering. Sort only consecutive action runs
  between warnings or context lines. Keep the subject opaque when styling.
  Mark generated counters with `with_summary_message` to preserve custom reasons.
- Base spacing on visible details at the active verbosity. Hold the console lock
  through redraw and ticker shutdown. Fit text before styling and reserve the
  autowrap column. `NO_COLOR` still permits cursor control.

## Failure paths

- Preserve persistent records regardless of console filtering. JSON Lines
  must survive sink failure. Show recovery hints only for healthy sinks,
  targeting the exact run with `--id` and `-v`.
- Keep cancellation distinct from blocking. A closed pipe permits convergence.
  Other write failures affect exit status. Finish restarted and force-quit
  runs through `Output::finish_run`.
- Version record changes and preserve unknown records. A missing finish record
  means unfinished. Keep full error chains in debug diagnostics.

Check plain and ANSI [summary tests](../../../cli/src/infra/logging/logger/summary/).
Visible update changes can also affect [terminal-screenshot.svg](../../../docs/public/assets/terminal-screenshot.svg)
and [browser assertions](../../../docs/tests/browser/site.spec.ts).
