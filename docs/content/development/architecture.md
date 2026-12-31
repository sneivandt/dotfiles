---
title: Architecture
description: Understand the Rust CLI's layers, task scheduling, resources, operations, and cross-platform execution boundaries.
---

# Architecture

The Rust CLI loads declarations, selects tasks, and schedules them by
dependency. A task can manage many independent items, like home links,
or one coordinated operation, like synchronizing a Git checkout.

To trace a missing item, start with [configuration selection](#configuration-flow).
If the task didn't run, check the [task engine](#task-engine) and
[requirements](#requirements). If it ran but proposed the wrong change,
follow the [resource](#resources) or [operation](#operations) that inspected
the machine. The [repository layout](#repository-layout) maps these steps to code.

## System view

```mermaid
flowchart TB
    accTitle: Tasks, resources, and operations
    accDescr: The scheduler runs a task. It can process individual resources such as links, or run one operation such as a Git sync. Both paths report results to the summary and log.
    Task["Scheduled task"] --> Resources(("Resources"))
    Task --> Operation(("Operation"))
    Resources --> Result["Summary and run log"]
    Operation --> Result
```

Choose the unit of work by asking what can succeed or fail independently:

| Boundary | Responsibility |
|---|---|
| Task | Decides whether work applies. The catalog declares what must finish first. |
| Resource | Inspects one item and brings it into the requested state, such as creating one home link. |
| Operation | Plans and runs a coordinated sequence, such as fetching and fast-forwarding a checkout. |

A `Requirement` checks a runtime input without creating it. An `AccessClaim`
prevents concurrent tasks from changing the same state. Neither replaces
graph dependencies.

For example, an occupied home path can block one link while other links
in the same task succeed. The task reports the partial result. If Symlinks
fails, a selected File permissions task is blocked. The Systemd units task
has an ordering-only wait on Symlinks, so it can still inspect its own inputs.

## Repository layout

The Rust CLI is organized into four layers:

| Layer | Responsibility |
|---|---|
| [app/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/app) | CLI parsing, config loading, command composition, cross-domain dependencies, and re-exec/reload/elevation policy |
| [engine/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/engine) | Task graphs, scheduling, convergence lifecycles, cancellation, and result accounting |
| [domains/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/domains) | Concrete desired-state implementations (packages, files, Git, editors, services, and agents) |
| [infra/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/infra) | Filesystem, subprocesses, environment, platform capabilities, and logging |

Most preference changes don't need Rust. Edit the [declarations](../reference/configuration-files-and-paths.md),
[home files](https://github.com/sneivandt/dotfiles/tree/main/symlinks),
[system fragments](https://github.com/sneivandt/dotfiles/tree/main/system),
or [Arch recipes](https://github.com/sneivandt/dotfiles/tree/main/packages) directly.
Application, shell, desktop, wrapper, hook, and integration tests live in
[tests/](https://github.com/sneivandt/dotfiles/tree/main/tests/).
CI orchestration lives in [.github/workflows/scripts/](https://github.com/sneivandt/dotfiles/tree/main/.github/workflows/scripts/).

Sibling domains never import each other directly to coordinate work; cross-domain
edges live in the application catalog. The
[domain-boundary tests](https://github.com/sneivandt/dotfiles/blob/main/cli/tests/domain_boundaries.rs)
enforce this isolation alongside checks on direct environment and platform
access.

## Wrappers

[dotfiles.sh](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.sh) and
[dotfiles.ps1](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.ps1)
locate the checkout and binary, handle `--build`, download and verify a release
when needed, and forward all remaining arguments. The Rust binary owns profile
selection and command semantics.

See [Source builds](contributing.md#source-builds) for wrapper builds and
[Release downloads](../guides/security-and-trust.md#release-downloads) for
checksum and provenance verification.

## Application layer

Before logging starts, engine commands resolve a single
[RuntimePolicy](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/runtime.rs)
from CLI flags, the injected environment, and terminal capabilities.
The engine's [Context](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/context.rs)
receives only what tasks need:

| Component | Responsibility |
|---|---|
| Shared runtime | Paths, overlay, home, platform, executor, environment, and an HTTP client initialized on first use |
| Log | Shared event sink |
| Execution policy | Preview mode, parallelism, CI detection, completeness, and non-interactive execution |
| Concurrency scope | Cooperative cancellation and shared access claims |

The application keeps control of elevation and terminal prompts. This
distinction matters when deciding whether to skip a task or fail the run:

- Non-interactive mode and JSON Lines output disable prompts. Neither
  alone makes an unmet prerequisite fail the command.
- Setting `CI` to any value, even an empty string or “false”, disables
  prompts and requires complete work. Locally, use `--fail-on-skip` for
  the same completeness rule. Genuine task failures always fail the command.
- Unlike CI detection, both the elevated-child marker and the self-update
  restart guard require nonempty values. The runner verifies the restart
  lease. Windows exit pauses and signal handling remain separate.

[CommandRunner](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/runner.rs)
holds the locks (main checkout, active Git overlay, and home), the
configuration store, and the execution context. The home lock coordinates even
independent clones targeting the same home directory regardless of
state-directory environment overrides. Static update and removal tasks come
from [catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs),
while validation uses its own
[task list](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/check.rs).
The [execution coordinator](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution.rs)
manages elevation, reload phases, progress output, and final exit status.

### Read-only commands

Task listings and path lookups read configuration without running tasks, writing run
logs, taking run locks, or saving selections.

- [Task listings](../reference/task-discovery.md#task-discovery-output) show
  selectors across commands. By default they omit work ruled out by platform,
  CI environment, or configuration. `--all` bypasses that filter.
- [Graphs](../reference/task-discovery.md#dependency-graphs) show one command's
  dependencies and selection, including internal tasks. They don't assess
  runtime readiness or waive waits.
- [Path lookup](../reference/path-lookup.md) compares a home link or system
  file with its declaration. For a path inside a linked directory, the actions
  describe the directory link, not the child.

## Configuration flow

After profile and overlay resolution, the
[section loader](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/mod.rs)
decodes each category-based file once per repository. It records source roots
for links and system files, then derives two views:

- **Active entries** drive tasks. The loader filters by category and prepares
  each repository separately before applying
  [overlay precedence](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/merge.rs).
  For example, it expands link globs and rejects conflicting targets before
  an overlay can replace a main declaration. It checks the merged targets
  again because a new child path can overlap a main directory link.
- **Unfiltered declarations** include inactive categories and entries replaced
  by the overlay. Domains can retain these for validation. A missing link
  source can therefore fail a repository check even when the selected
  profile wouldn't install that link.

Registry files use a separate, platform-specific path. Script declarations
come only from the overlay.

Loading errors abort normal startup before tasks are built.
[Repository-only recovery](../reference/repository.md#sync-with-broken-configuration)
can still sync a checkout that fails to load. Semantic diagnostics come from
`Config::validate`: normal startup prints them as warnings, whereas
the diagnostics check fails if any remain. Keep those two stages distinct and
never silently substitute defaults for invalid input.

[ConfigStore](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/store.rs)
provides typed, `Arc`-backed handles to a single immutable snapshot. Cloning a
handle shares ownership and `get()` borrows the slice. All tasks (including
dynamic overlay script tasks) are constructed once per phase from that snapshot
and never mutate or reload config while running.

### Repository updates are a reload boundary

Syncing the checkout can update the very TOML files and scripts that define
the rest of the run, so continuing with the old snapshot would apply stale
configuration.

To avoid that, the coordinator runs the selected dependency closure ending at
the repository task first. If that phase succeeds and pulls in changes, it
drops all pre-sync tasks, reloads configuration in place into a fresh
`ConfigStore` snapshot, and rebuilds the task catalog before running the
remaining tasks in the same process and run log.

Because the reload stays in process, the active run locks remain held
throughout without a lock handoff. The coordinator matches explicit selectors
against the rebuilt catalog, expands dependencies again if requested, and
removes the completed repository task. An explicitly requested selector that
disappears stops the run unless it was also excluded.

If Git sync doesn't advance either checkout and the checkout snapshot is
still valid, the remaining tasks use the original configuration. This can
happen even after a fetch failure. The scheduler still uses the first phase's
outcomes, and a genuine failure still fails the command. Cancellation or a
sync that requires recovery stops the run at the boundary. A failed
configuration reload also stops the run, but does not undo the sync.
Filtering out repository work skips the split and runs a single graph.

This reload boundary is built into the coordinator rather than exposed as a
selectable task. See
[up.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/up.rs)
and [execution.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution.rs).

## Task engine

The [Task](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/task/mod.rs)
trait describes a task's identity, access claims, readiness checks,
privilege needs, and execution. Implement it on a plain struct. Declare the
name, selector, visibility, and result display policy in `meta()`. Keep
command membership and dependencies out of the domain struct.

Each task separates its internal, public, and logging identities:

| Identity | Purpose |
|---|---|
| `task_id()` | Dependency identity: a static `TypeId`, or a type plus a stable dynamic key |
| `selector()` | Stable public name used by task filters |
| `name()` | Human-readable display label |
| `log_key()` | Persistent log identity, including any dynamic instance key |
| Visibility | Whether normal discovery, console rows, and totals include the task |

Register a task separately for every command that supports it. Discover
dynamic tasks from startup configuration, not during execution, and give
each instance a stable key.

Each `RegisteredTask` caches its task ID and log key at construction.
Declare static dependencies centrally
in [catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs):

- `.requires::<T>()` and `.requires_ids(...)` add failure-blocking edges.
- `.after::<T>()` and `.after_ids(...)` add ordering-only waits.
- `.waive_ordering_when(deps, requirement)` attaches conditional early-dispatch
  waivers to selected ordering edges.

### Execution outcome model

Don't infer success from a console label. A skipped task may have had
nothing to do, lacked a prerequisite, or run in an elevated child.
`TaskExecution` keeps the display status, the outcome the scheduler uses,
and the action counts for the task record together.

| Outcome | Effect on the failure count |
|---|---|
| Satisfied | No failure |
| Unmet | Counts only when the run requires complete work |
| Failed | Always counts |
| Blocked or cancelled | Doesn't count as another failure |

Keep the decision in `TaskOutcome::is_failure`. A missing prerequisite can
block dependent tasks even when it doesn't fail the command.

At the item level, the engine counts changes, already-correct items, skips,
unmet work, and hard errors separately. A resource error counts as a failed
item. A task can report one result or return batch statistics.

When elevation or cancellation settles a task before dispatch, use
`TaskSeed` to keep its status and outcome consistent. The scheduler records
each outcome and dependency signal in `ExecutionSummary` so later phases
can use them even after a repository reload.

### Dependencies and assessment

Within a phase, dependency edges constrain execution order, not catalog order.
The distinction matters when both tasks are selected:

- **Blocking (`requires`):** predecessor failure or unmet work blocks the
  dependent task.
- **Ordering-only (`after`):** waits for the predecessor to finish, then runs
  and inspects its own state even if the predecessor failed.

An omitted prerequisite is not an unmet one. Selection doesn't automatically
include predecessors, and the scheduler treats an omitted required task as
satisfied if it has no recorded outcome from an earlier phase. See
[Task selection](../reference/task-selection.md#selection-order) for the
warning and expansion rules.

The graph rejects duplicate task IDs and cycles. Each phase runs through one
validated pipeline in
[phase.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution/phase.rs)
and [scheduler.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/scheduler.rs):

1. Resolve the graph once. If dependency expansion already built one for
   the same set of tasks in the same order, reuse it.
2. Assess each task once for applicability, elevation, and waits that can
   be waived. Waivers change ordering only, never selection or blocking edges.
3. Prepare credentials or delegation without changing the task list.
   Record any outcomes already known as seeds.
4. Verify that the graph matches the tasks and that every seed belongs to
   the phase. Then dispatch through `scheduler::run_phase`. A delegated
   seed satisfies dependents. Unmet, failed, or cancelled seeds affect
   blocking dependents just as if the task had run.

Applicability and elevation must stay read-only and deterministic for a phase.
Inputs that a predecessor might create belong inside `run()` after dependencies
finish. A task with no active entries returns `NotApplicable` rather than a
changed status.

See [Scheduling model](../reference/task-reference.md#scheduling-model) for
task filtering and how the declared graph relates to runtime assessment.

### Parallelism and shared state

The scheduler dispatches each task as soon as its dependencies finish, running
ready tasks on a bounded scoped-thread pool. Resource batches run on a separate
Rayon pool. Passing `--serial` limits task scheduling to one worker and
runs resource batches serially; `.sequential()` serializes a single batch,
though another task could still touch the same underlying file concurrently.

To prevent cross-task collisions on shared state, declare an
[AccessClaim](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/access.rs).
Matching namespace/key pairs never overlap inside the run's `AccessScope`
registry:

- A task acquires its full claim set after dependency waits and before running
  its body. Tasks and resources with no claims take a zero-cost empty
  `AccessGuard`.
- A resource acquires its claims before per-item discovery and holds them
  through preview, apply, or removal. A shared batch query runs earlier and
  needs task-level claims if it reads contested state.
- A task that holds claims must declare every claim its nested resources need;
  undeclared nested claims fail fast instead of risking deadlock.
- Resource dispatch waits on the caller thread rather than tying up Rayon
  workers; cancellation interrupts waits, and dropping a guard releases it.

Claims govern mutual exclusion only: they do not define ordering or propagate
failures, they do not detect filesystem aliases automatically, and they cannot
coordinate external apps or separate CLI processes. Agent settings, for
instance, claim each target settings document (JSON or TOML) rather than
individual keys.

## Requirements

A [requirement](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/requirement.rs)
is a named, read-only probe returning one of three outcomes:

| Result | Meaning |
|---|---|
| `Satisfied(evidence)` | Input is ready; passes typed evidence to the consumer |
| `Unsatisfied { reason }` | Required input is missing; records unmet work |
| `Unknown { error }` | Probe failed; preserves the original typed error |

Call `process_requirement()` inside the task's run method. It checks the preview or apply
contract once and passes the evidence to the continuation, which still obeys
the normal dry-run gate. Never re-query the same input or silently install a
missing prerequisite.

A preview can need less than an actual update. For example, pacman can tell
you which AUR packages are missing even if an earlier task only planned to
install Paru. A successful preview doesn't guarantee installation will work.

Requirements also enable conservative early dispatch. A task declares its
ordering requirements, and [catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs)
attaches a provider-stability check via `RegisteredTask::waive_ordering_when`.
Only when **all** checks pass at the `Ordering` stage are the selected
ordering-only waits waived; empty declarations, missing inputs, or unknown
results keep the waits, and blocking edges are never waived. If none of the
conditional providers were selected in the run, there is no wait to waive and
neither probe executes (providers with recorded outcomes from an earlier phase
still count as selected). Consumers sharing the same `Arc<Requirement>` share
its probe result within a phase.

Only the waived-edge decision carries into dispatch; execution still re-checks
its requirements once dependencies complete, and requirements never alter task
selection or discover new tasks.

VS Code extensions, agent packages, and systemd units use early dispatch for
package waits. On pacman systems, provider stability requires all configured
packages to be installed and Paru to be healthy (other package managers and
failed or unknown probes keep the waits). Systemd also requires already-converged
units and keeps its waits on symlinks (plus the launcher when enabling the
first-login service), while agent packages retains its blocking symlink edge.
The declared graph and `--with-deps` expansion stay unchanged.

## Resources

A [Resource](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/resource/contract.rs)
manages one independent item, such as a link, package, or registry value.
The engine inspects it, plans any changes, then previews or applies them.
Choose the discovery contract based on what the next step needs:

- Use `IntrinsicState` when each item can report its own state. If a single
  query covers a whole batch, supply a function that looks up each item's
  state in that inventory instead. Both paths use an empty plan.
- Use `PlannedResource` when discovery computes a diff or another costly
  plan. Warnings, previews, and application all receive that same immutable
  plan. For example, a system file preview shows the merge the resource
  planned. The resource must still check for intervening edits before writing.

See [Adding a task](adding-a-task.md#implement-inspection-and-application)
for the entry points. Correct items need no work. The processing mode
determines what happens to missing or incorrect items:

| Mode | Behavior |
|---|---|
| `Strict` | Create missing items and repair incorrect ones; stop on the first apply error |
| `Lenient` | Create and repair; record apply errors and continue with remaining items |
| `InstallMissing` | Create missing items and leave existing items alone; record apply errors and continue |
| `FixExisting` | Repair existing items and leave missing items absent; stop on the first apply error |

Distinguish a returned state from a failed query.
[Planning](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/plan.rs)
maps `Invalid` and `Unknown` to a failed item without attempting a write.
An error returned by discovery or a pre-apply warning stops dispatch even
in `Lenient` mode. Continuing after an apply error still counts the failed
item and doesn't turn the task into a success.

For a planned change, [dispatch](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/apply.rs)
counts the action in dry-run and requests preview details only when debug
logging is enabled. A real update checks the warning hook before handing
the plan to apply. Keep required validation out of optional preview output
and recheck safety before writing.

Report unmet prerequisites separately from items that are already correct
(see [Execution outcome model](#execution-outcome-model)). Removal uses a
separate trait, `RemovableResource`. Its default plan acts only on matching
managed state. Uncertain ownership fails removal and leaves user data alone.

Interrupted or stopped batches return a typed
[BatchReport](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/batch.rs)
tracking completed counts, interrupted items, and unattempted items. Parallel
batches join already-started work before returning. A failed shared inventory
query marks every prepared item unattempted and bubbles up as a task-level
error rather than synthetic per-item failures, and later cancellation never
masks an earlier genuine failure.

## Operations

An [Operation](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/operation.rs)
models a single workflow such as repository synchronization or an
overlay script. `current_state()` reports complete, not applicable, blocked, or
needs-run along with an immutable plan.

Use `process_operation()` to pass the same plan to preview or apply.
Planning must be read-only. A preview must neither recompute the plan nor
execute part of it.

Keep in mind that an operation is neither a transaction nor a sandbox: the
engine cannot roll back a partially executed external command, and script
checks and previews stay read-only only when the script honors its protocol.

## Platform abstraction

Use context capabilities plus injected environment, executor, and filesystem
adapters for runtime platform logic, reserving compile-time `cfg` gates for
OS-specific APIs. Keep paths in native OS encoding so a non-UTF-8 home path is
never misread as a missing environment variable.

The [elevation broker](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution/elevation.rs)
keeps the main run unelevated. Linux primes sudo for privileged commands and
invokes a scoped privileged helper (`system-file-helper`) inside an atomic
staging directory for `/etc` merges, while Windows delegates only
machine-scoped Developer Mode work to a short-lived elevated child so home
links and HKCU registry values remain under the original user account.
If elevation is unavailable, tasks that require that work can't proceed.
Independent tasks continue. See
[Elevation](../guides/security-and-trust.md#elevation).

## Error handling and observability

Prefer checked [CommandSpec](https://github.com/sneivandt/dotfiles/blob/main/cli/src/infra/exec/mod.rs)
calls unless a nonzero exit code carries explicit domain meaning that you
handle directly. Preserve typed spawn, I/O, nonzero-exit, capture-limit,
timeout, and cancellation errors across helper and task boundaries.

### Subprocess limits and file writes

Subprocess output capture is bounded: each stream keeps up to an 8 MiB prefix
plus a truncation marker while continuing to drain so child pipes never
deadlock. Exceeding the limit fails even unchecked commands so truncated output
can't look like a complete inventory. Timeouts and cancellations also bound
pipe draining, using Unix process groups or Windows job objects to clean up
descendant processes.

Atomic file writes stage content with owner-only Unix permissions. Replacing a
regular file preserves its mode, while new files and symlink replacements stay
owner-only unless the caller applies a different mode explicitly.

### Exit status and run logs

The scheduler's `ExecutionSummary` (**not** logger counters) determines the
task-based result. A configuration reload error or pending merge recovery
can also fail the command outside task accounting. Task failures exit `1`
and take precedence over interruption; interruption alone exits `130`.
Neither rolls back completed changes.

Logging records task identity, actions, commands, results, and timings. Normal
output surfaces changes and attention-worthy rows; `--verbose` adds unchanged
tasks and decision details. Internal and inapplicable tasks stay hidden from
normal rows and totals, and completed rows appear in completion order.

Run logs are schema-versioned with one physical line per event, and restarted
or elevated children write separate run IDs linked back to their parent. Keep
the log reader backward-compatible with legacy text logs; see
[Logs](../reference/run-logs.md) for viewing and retention details.

Argument redaction and output retention are independent.
`CommandSpec::redact_arguments()` hides command arguments. By default, logs
keep both streams on failure. On success, they keep stderr but record only
the byte count for stdout. `OutputLog::Omit` suppresses streams from both logs and checked
errors. Neither scrubs values logged separately by callers; see
[Secrets](../guides/security-and-trust.md#secrets).

## Desktop shell and Hyprland

The Arch desktop lives in tracked configuration, not the Rust engine.
Dotfiles links the files into your home directory and manages the background
processes as systemd user services.

The [Hyprland session](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/hypr/)
loads Lua modules from `hyprland.lua`. The same directory holds the Hypridle
and Hyprlock settings and POSIX shell helpers. UWSM sets session identity
variables. Bind long-running processes to the graphical session through
[user services](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/systemd/user/)
instead of starting them again in Hyprland.

In [Quickshell](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/quickshell/),
the root component owns shared state. Bars and popups reuse the same pollers
and load expensive details on demand. Overlays display status and reload
notices. Shared JavaScript handles themes, battery status, and media player
selection. The network and market helpers exchange JSON with Python. Pass
secrets only through standard input, never through arguments or logs.

Isolated regression suites live under
[tests/desktop/hypr/](https://github.com/sneivandt/dotfiles/tree/main/tests/desktop/hypr/)
and
[tests/desktop/quickshell/](https://github.com/sneivandt/dotfiles/tree/main/tests/desktop/quickshell/)
(Qt `qmllint` and `qmltestrunner` against component test doubles, mocked Python
helpers, and a headless Sway container in CI; see
[Desktop shell](testing.md#desktop-shell)).

## Extending the system

Pick the smallest abstraction that fits your change:

| Need | Owning layer |
|---|---|
| Different packages, recipes, settings, or application content | `conf/`, `symlinks/`, `system/`, or `packages/` |
| Another independently managed item | A `Resource` (or `PlannedResource`) and thin task adapter |
| One multi-step convergence workflow | An `Operation` |
| A checked input with reusable evidence | A `Requirement` |
| Eligibility, dependencies, visibility, or elevation | Task metadata and application wiring |
| Reusable OS or tool mechanics | An infrastructure adapter |
| Parsing or transformation only | A plain function or module |

Avoid creating a task solely to split up a function. For a worked example,
follow [one permission rule from declaration to execution](adding-a-task.md#follow-one-declaration-through-the-task).
