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
  `RuntimePolicy` once: `Context` receives only the five-flag `ExecutionPolicy`,
  while `ElevationPolicy` stays in the application layer. CI depends on
  variable presence, the elevated marker on a nonempty value. Inject terminal
  capabilities in fixtures.
- Assess applicability, waivers, and elevation once per phase via
  `PreparedPhase` -> `ElevationBroker::prepare` (`TaskSeed`) -> validated
  `ScheduledPhase` -> `scheduler::run_phase`. Keep `scheduler::run_phase` as
  the single dependency-propagation path instead of pruning nodes or duplicating
  blocking logic outside it. Inspect state produced by prerequisites in `run()`.
  After repository sync, drop old tasks before reloading configuration and
  rebuilding dynamic tasks. Strip sync only after target selection.
- Keep blocking dependencies intact. Waive a conditional ordering edge only
  with positive readiness evidence. Unknown state retains the wait. Selection
  sees all declared edges. Scheduling uses assessed edges. Never reuse ordering
  evidence for preview or apply.
- Wire all static update/remove task edges centrally on `RegisteredTask` in
  `app/catalog.rs` (`.requires`, `.after`, `.waive_ordering_when`);
  `RegisteredTask` caches `task_id()` and `log_key()` at construction. Register
  command-specific tasks in the owning command and keep dynamic task IDs stable
  across a phase.

## Convergence and concurrency

- Use `IntrinsicState` + `Resource` for simple independent items,
  `PlannedResource` for multi-step or diff-producing items so the exact
  discovered `Plan` flows to pre-apply warning, preview, and `apply_plan`
  without rediscovering (while still revalidating safety right before mutation
  for TOCTOU protection), and `Operation` for a single workflow. Keep discovery
  read-only and apply idempotent. Preview must not change the managed resource,
  but the CLI can save selections and execute private overlay scripts.
- Resource removal requires `RemovableResource`. Opt into
  `remove_when_missing()` only when absence itself requires work.
- Declare all nested claims before dispatch. Acquire access before caching
  shared mutable state and wait on the caller thread, outside Rayon workers.
  `.sequential()` only serializes one batch.

For scheduler parity, extend [conformance.rs](../../../cli/src/engine/tests/scheduler/conformance.rs).
Keep synchronization tests in `parallel.rs` and ordering tests in `output.rs`.
Update the [task reference](../../../docs/content/reference/task-reference.md)
when public metadata or command membership changes.
