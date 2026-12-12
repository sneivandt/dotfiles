---
name: engine-orchestration
description: >
  Use for Rust task scheduling, Resource and Operation implementations,
  dependency assessment, access claims, runtime policy, and repository
  reloads. Excludes data-only configuration changes.
---

# Engine orchestration

Use [Adding a task](../../../docs/content/development/adding-a-task.md)
for wiring and [Architecture](../../../docs/content/development/architecture.md#extending-the-system)
for choosing an abstraction. Preserve the [domain boundaries](../../../cli/tests/domain_boundaries.rs).

## Phase boundaries

- Resolve prompts, child guards, and terminal capabilities through
  `RuntimePolicy` once. CI depends on variable presence, the elevated marker
  on a nonempty value. Inject terminal capabilities in fixtures.
- Assess applicability and elevation once per phase. Inspect state produced by
  prerequisites in `run()`. After repository sync, drop old tasks before
  reloading configuration and rebuilding dynamic tasks. Strip sync only after
  target selection.
- Keep blocking dependencies intact. Waive a conditional ordering edge only
  with positive readiness evidence. Unknown state retains the wait. Selection
  sees all declared edges. Scheduling uses assessed edges. Never reuse ordering
  evidence for preview or apply.
- Register command-specific tasks in the owning command. Keep dynamic task
  IDs stable across a phase. Decorators must forward
  `log_key()` independently of the selector and display label.

## Convergence and concurrency

- Use resource adapters for independent items and `Operation` for a single
  workflow. Keep discovery read-only, preview non-mutating, and apply
  idempotent. Pass the exact discovered plan to preview or apply.
- Resource removal requires `RemovableResource`. Opt into
  `remove_when_missing()` only when absence itself requires work.
- Declare all nested claims before dispatch. Acquire access before caching
  shared mutable state and wait on the caller thread, outside Rayon workers.
  `.sequential()` only serializes one batch.

For scheduler parity, extend [conformance.rs](../../../cli/src/engine/tests/scheduler/conformance.rs).
Keep synchronization tests in `parallel.rs` and ordering tests in `output.rs`.
Update the [task reference](../../../docs/content/reference/task-reference.md)
when public metadata or command membership changes.
