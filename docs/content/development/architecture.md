---
title: Architecture
description: Understand the Rust CLI's layers, task scheduling, resources, operations, and cross-platform execution boundaries.
---

# Architecture

The Rust CLI turns declarations into tasks. A dependency graph determines
which tasks can run together. Each resource inspects the machine and plans
changes only where needed. A repeated update can still find new work, for
example when a repository sync brings in different declarations.

This guide explains where code belongs and why the engine enforces its
boundaries. For the project's guiding trade-offs and non-goals, see
[Design decisions](design-decisions.md); for everyday commands, see
[Commands and usage](../guides/commands-and-usage.md); for configuration
schemas, see [Configuration basics](../guides/configuration-basics.md). When
you're ready to implement a feature, move on to
[Adding a task](adding-a-task.md) and [Writing tests](writing-tests.md).

## System view

```mermaid
flowchart TB
    accTitle: Tasks, resources, and operations
    accDescr: The command loads configuration and schedules tasks. A task may converge independent resources or a whole-workflow operation; both report outcomes to the command summary and run log.
    Command["Load configuration"] --> Task["Schedule a task"]
    Task --> Work["Converge individual resources<br/>or run one operation"]
    Work --> Result["Results & run log"]
```

Three core boundaries shape the CLI:

| Boundary | Responsibility |
|---|---|
| Task | Decides whether work applies and what must finish before it, such as the Symlinks task |
| Resource | Inspects and converges one independent item, such as a single home symlink |
| Operation | Plans and executes a single multi-step workflow, such as repository synchronization |

Two smaller primitives support them: a `Requirement` checks a runtime input
without creating it, and an `AccessClaim` keeps concurrent work from colliding
on shared state. Neither replaces graph dependencies.

Take a symlink declaration as an example: it becomes a resource inside the Home
symlinks task. The task waits for its graph predecessors, the resource inspects
its source and target, and the engine decides whether to skip, preview, or
create the link, feeding the outcome into the task summary and run log. An
operation travels through the same selection and scheduling path, but plans one
cohesive workflow rather than a batch of independent items.

## Repository layout

The Rust CLI is organized into four layers:

| Layer | Responsibility |
|---|---|
| [app/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/app) | CLI parsing, config loading, command composition, cross-domain dependencies, and re-exec/reload/elevation policy |
| [engine/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/engine) | Task graphs, scheduling, convergence lifecycles, cancellation, and result accounting |
| [domains/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/domains) | Concrete desired-state implementations (packages, files, Git, editors, services, and agents) |
| [infra/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/infra) | Filesystem, subprocesses, environment, platform capabilities, and logging |

Desired-state data lives outside Rust: `conf/` holds declarations, `symlinks/`
holds managed home content, `system/` holds `/etc` fragments, and `packages/`
holds custom Arch package recipes. Application, shell, desktop, wrapper, hook,
and integration tests live under
[tests/](https://github.com/sneivandt/dotfiles/tree/main/tests/), while CI
orchestration scripts stay under `.github/workflows/scripts/`. Most preference
edits stay in `conf/`, `symlinks/`, `system/`, or `packages/` rather than in
Rust.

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
from CLI flags, the injected environment, and terminal capabilities. Startup
splits that decision cleanly between the engine and the application:

- The engine's [Context](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/context.rs)
  stays lean with four fields: `Arc<SharedRuntime>` (paths, overlay, home,
  platform, executor, injected environment, and a lazy `HttpSlot` initialized
  on first network use), `Arc<dyn Log>`, a five-flag `ExecutionPolicy`
  (`dry_run`, `parallel`, `is_ci`, `require_complete`, `non_interactive`), and
  a `ConcurrencyScope` owning the cooperative `CancellationToken` and
  `AccessScope`.
- Application-only elevation and terminal prompting flags (`elevated_child`,
  `stdout_terminal`, and `can_prompt`) stay on `ElevationPolicy` inside the
  application layer rather than leaking into `Context`.
- `CI` activates whenever the variable is present (even if empty or `"false"`),
  disabling prompts and setting `require_complete`.
- Running non-interactively does **not** by itself turn unmet work into
  failures: locally, unmet prerequisites show as skipped unless you pass
  `--fail-on-skip`, whereas genuine task failures always fail the command.
- Both the binary self-update restart guard (which carries a runner-verified
  restart lease marker) and the elevated-child marker require nonempty values.
- Structured JSON Lines output disables interactive prompts, while terminal
  exit pauses on Windows and signal handling remain separate.

[CommandRunner](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/runner.rs)
holds the locks (main checkout, active Git overlay, and home), the
configuration store, and the execution context. The home lock coordinates even
independent clones targeting the same home directory regardless of
state-directory environment overrides. Static `update` and `remove` tasks come
from [catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs),
while `check` uses its own
[task list](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/check.rs).
The [execution coordinator](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution.rs)
manages elevation, reload phases, progress output, and final exit status.

### Read-only commands

`list` and `explain` read configuration without running tasks, writing run
logs, taking run locks, or saving selections.

| Command | What it inspects |
|---|---|
| `list` | Task metadata, platform, and configuration. The graph shows selection, not whether runtime prerequisites are ready. |
| `explain` | The requested destination and its declaration. For home paths it also checks active symlink targets for collisions. |

## Configuration flow

The loader resolves the active profile and overlay, parses every required main
TOML file, filters entries by active categories, and applies overlay overrides.
Each entry retains its source origin so relative paths inside an overlay stay
anchored to that overlay. Script tasks can only come from an overlay.

Structural parsing covers inactive categories too, and active declarations are
checked for conflicts within each repository before merging so an overlay can't
mask an invalid base file. Symlinks additionally expand globs and check for
merged target collisions; some domains also retain unfiltered views for source
validation.

Loading errors abort normal startup before tasks are built.
[Repository-only recovery](../reference/repository.md#sync-with-broken-configuration)
can still sync a checkout that fails to load. Semantic diagnostics come from
`Config::validate`: normal startup prints them as warnings, whereas
`diagnostics` fails if any remain. Keep those two stages distinct and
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
throughout without a lock handoff, and the reloaded catalog filters tasks
before stripping the completed repository sync. Failures or cancellations abort
before reloading, and a no-op sync keeps the existing snapshot. Filtering out
repository work skips the split and runs a single graph.

This reload boundary is built into the coordinator rather than exposed as a
selectable task. See
[update.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/update.rs)
and [execution.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution.rs).

## Task engine

The [Task](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/task/mod.rs)
trait has eight focused methods (`meta`, `task_id`, `log_key`, `access_claims`,
`should_run`, `needs_elevation`, `ordering_requirements`, and `run`), keeping
dependency plumbing and command membership out of domain structs. Tasks are
plain structs that implement `fn meta(&self) -> TaskMeta<'_>` explicitly to
declare their name, `--only`/`--skip` selector, visibility, and result display
policy.

Each task separates its internal, public, and logging identities:

| Identity | Purpose |
|---|---|
| `task_id()` | Dependency identity: a static `TypeId`, or a type plus a stable dynamic key |
| `selector()` | Stable public `--only` / `--skip` name from `TaskMeta` |
| `name()` | Human-readable display label from `TaskMeta` |
| `log_key()` | Persistent log identity, including any dynamic instance key |
| Visibility | Whether normal discovery, console rows, and totals include the task |

Command membership belongs to whichever catalog or command registers the task
(`all_update_tasks`, `all_remove_tasks`, or `check`'s task list) rather than a
trait method. Dynamic tasks must have stable instance keys and are discovered
from startup configuration rather than created during execution.

Every scheduled task is wrapped in `RegisteredTask`, which caches `task_id()`
and `log_key()` at construction and owns all static dependency edges centrally
in [catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs):

- `.requires::<T>()` and `.requires_ids(...)` add failure-blocking edges.
- `.after::<T>()` and `.after_ids(...)` add ordering-only waits.
- `.waive_ordering_when(deps, requirement)` attaches conditional early-dispatch
  waivers to selected ordering edges.

### Execution outcome model

The engine separates what a resource or task meant from how the console renders
it and whether the command fails:

- **Item outcomes:** `ResourceChange` has four variants (`Applied`,
  `AlreadyCorrect`, `Skipped`, and `Unmet`), mapping into `ItemOutcome`
  (`Changed`, `AlreadyOk`, `Skipped`, `Unmet`, `Failed`) and `TaskStats`
  counters (including `unmet`). Hard resource errors return `Err(ResourceError)`
  and count as `Failed`.
- **Task results:** `TaskResult` distinguishes benign `Skipped` from `Unmet`
  (applicable work could not converge), `Failed`, and structured `Batch(TaskStats)`.
- **Semantic vs. presentation outcomes:** Task execution produces a
  `TaskExecution` pairing console/log `TaskStatus` with semantic `TaskOutcome`
  (`Satisfied`, `Unmet`, `Failed`, `Blocked`, `Cancelled`). `TaskOutcome::is_failure(require_complete)`
  defines the single failure rule: `Failed` always fails, `Unmet` fails only
  under `require_complete` (such as CI or `--fail-on-skip`), and `Blocked` or
  `Cancelled` never inflate failure counts.
- **Pre-execution seeds:** `TaskSeed` (`Delegated`, `Unmet`, `Failed`,
  `Cancelled`) captures outcomes decided before dispatch (such as elevation
  delegation or refusal) so inconsistent `(TaskStatus, TaskOutcome)` pairs are
  unrepresentable.
- **Run accounting:** The scheduler's `ExecutionSummary` records each task's
  `TaskOutcome` and `DependencySignal` via `record_completion` (and
  `record_outcome` in tests), preserving dependency signals across phases such
  as the repository reload boundary.

### Dependencies and assessment

Execution order comes strictly from dependency edges, never from catalog order:

- **Blocking (`requires`):** predecessor failure or unmet work blocks the
  dependent task.
- **Ordering-only (`after`):** waits for the predecessor to finish, then runs
  and inspects its own state even if the predecessor failed.

The graph rejects duplicate task IDs and cycles. Each phase runs through one
validated pipeline in
[phase.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution/phase.rs)
and [scheduler.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/scheduler.rs):

1. **Graph reuse or resolution:** `PreparedPhase` reuses the declared
   `ResolvedTaskGraph` from `FilterSelection` when `--with-deps` already built
   one for the same task slice, or resolves it once.
2. **Phase assessment and waivers:** Each task is assessed once for
   applicability, elevation, and conditional ordering waivers;
   `ResolvedTaskGraph::apply_waivers` updates active ordering edges without
   touching blocking edges or static selection.
3. **Read-only elevation preparation:** `ElevationBroker::prepare` arranges
   credentials or delegation without mutating the task list, returning a
   `HashMap<TaskId, TaskSeed>` for any tasks whose outcome is already known.
4. **Validated dispatch:** `ScheduledPhase::new` verifies that the resolved
   graph matches the task slice and every seed targets a task in the phase,
   then `scheduler::run_phase` executes the phase as the single authoritative
   dependency-propagation path. Seeded `Unmet`, `Failed`, or `Cancelled` tasks
   propagate their `DependencySignal` to blocking dependents through the exact
   same rules as executed tasks, while `Delegated` seeds satisfy dependents.

Applicability and elevation must stay read-only and deterministic for a phase.
Inputs that a predecessor might create belong inside `run()` after dependencies
finish. A task with no active entries returns `NotApplicable` rather than a
changed status.

See [Scheduling model](../reference/task-reference.md#scheduling-model) for
task filtering and how the declared graph relates to runtime assessment.

### Parallelism and shared state

The scheduler dispatches each task as soon as its dependencies finish, running
ready tasks on a bounded scoped-thread pool. Resource batches run on a separate
Rayon pool. Passing `--no-parallel` limits task scheduling to one worker and
runs resource batches serially; `.sequential()` serializes a single batch,
though another task could still touch the same underlying file concurrently.

To prevent cross-task collisions on shared state, declare an
[AccessClaim](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/access.rs).
Matching namespace/key pairs never overlap inside the run's `AccessScope`
registry:

- A task acquires its full claim set after dependency waits and before running
  its body. Tasks and resources with no claims take a zero-cost empty
  `AccessGuard`.
- A resource acquires its claims before discovery and holds them through
  preview, apply, or removal.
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

Call `process_requirement()` inside `run()`. It checks the `Preview` or `Apply`
contract once and passes the evidence to the continuation, which still obeys
the normal dry-run gate. Never re-query the same input or silently install a
missing prerequisite.

Preview contracts can be lighter than apply contracts: an AUR package preview,
for example, checks pacman's installed database without needing the `paru`
binary that an earlier task only planned to install (while still noting that a
passing preview doesn't guarantee apply will succeed).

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
manages one independent item (a symlink, package, registry value, etc.) through
a **discover -> plan -> preview or apply** lifecycle. Two discovery contracts
feed the same orchestration pipeline:

- **Planned resources (`PlannedResource` + `PlannedState<P>`):** `discover()`
  computes the current state and an immutable typed plan `P` once, and the
  engine passes that exact plan directly to `pre_apply_warning_plan`,
  `dry_run_preview_plan`, and `apply_plan` via `process_planned_resources`,
  `process_planned_resources_with_cache`, or `run_planned_resource_task`. Use
  this when computing desired state or diffs is expensive or multi-step (such
  as symlinks, system files, systemd units, and agent settings). Resources
  remain responsible for deliberate safety revalidation right before mutation
  (such as TOCTOU baseline checks).
- **Simple resources (`IntrinsicState` + `Resource`):** `current_state()`
  returns a `ResourceState` without a separate plan payload, driven through
  `process_resources`, `run_resource_task`, or `run_batch_resource_task` (for a
  single shared batch query). Internally, `process_resources` and
  `run_resource_task` adapt `IntrinsicState` resources into the same planned
  pipeline with a unit `()` plan.

`Correct` items require no action. `Missing` and `Incorrect` items follow the
selected processing mode:

| Mode | Behavior |
|---|---|
| `Strict` | Create missing items and repair incorrect ones; stop on the first apply error |
| `Lenient` | Create and repair; record apply errors and continue with remaining items |
| `InstallMissing` | Create missing items and leave existing items alone; record apply errors and continue |
| `FixExisting` | Repair existing items and leave missing items absent; stop on the first apply error |

Unknown state is **never** treated as missing state: failed discovery must
never trigger speculative creation, and discovery or pre-apply warning errors
stay fatal even in `Lenient` mode (continuation applies only to apply errors).

`ResourceChange` distinguishes `Applied`, `AlreadyCorrect`, `Skipped`, and
`Unmet` outcomes so unmet prerequisites block dependents and escalate under
`require_complete` instead of masquerading as clean no-ops, while hard errors
return `Err(ResourceError)` and count as failed items regardless of
`require_complete`. Removal is a separate `RemovableResource` trait whose
default plan acts only on matching managed state; unknown ownership blocks
removal and reports a failure rather than touching user data.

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

`process_operation()` feeds that **exact plan** into `preview()` or `apply()`.
Planning stays strictly read-only, and preview must neither recompute nor
partially execute the plan. Always reuse this lifecycle instead of hand-rolling
parallel check/dry-run/apply branches.

Keep in mind that an operation is neither a transaction nor a sandbox: the
engine cannot roll back a partially executed external command, and script
checks and previews stay read-only only when the script honors its protocol.

## Platform abstraction

Use context capabilities plus injected environment, executor, and filesystem
adapters for runtime platform logic, reserving compile-time `cfg` gates for
OS-specific APIs. Keep paths in native OS encoding so a non-UTF-8 home path is
never misread as a missing environment variable.

The [elevation broker](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/execution/elevation.rs)
keeps the main run unelevated: Linux primes `sudo` for privileged commands and
invokes a scoped privileged helper (`system-file-helper`) inside an atomic
staging directory for `/etc` merges, while Windows delegates only
machine-scoped Developer Mode work to a short-lived elevated child so home
links and HKCU registry values remain under the original user account.
Unavailable elevation leaves unmet work and blocks blocking dependents without
halting independent tasks; see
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

The scheduler's `ExecutionSummary` (**not** logger counters) determines command
success. Genuine failures exit `1` and take precedence over interruption;
interruption alone exits `130`, and neither rolls back completed changes.

Logging records task identity, actions, commands, results, and timings. Normal
output surfaces changes and attention-worthy rows; `--verbose` adds unchanged
tasks and decision details. Internal and inapplicable tasks stay hidden from
normal rows and totals, and completed rows appear in completion order.

Run logs are schema-versioned with one physical line per event, and restarted
or elevated children write separate run IDs linked back to their parent. Keep
the log reader backward-compatible with legacy text logs; see
[Logs](../reference/cli-reference.md#logs) for viewing and retention details.

Argument redaction and output retention are independent.
`CommandSpec::redact_arguments()` hides command arguments. By default, logs
keep both streams on failure. On success, they keep stderr but record only
the byte count for stdout. `OutputLog::Omit` suppresses streams from both logs and checked
errors. Neither scrubs values logged separately by callers; see
[Secrets](../guides/security-and-trust.md#secrets).

## Desktop shell and Hyprland

The Arch desktop layer lives in tracked configuration trees rather than the
Rust engine, linked into `~/.config/` by `symlinks` and managed as user
services by `systemd`:

- **Hyprland session ([symlinks/config/hypr/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/hypr/)):**
  Uses a Lua configuration entry point (`hyprland.lua` loading `conf/*.lua`)
  instead of native `.conf` syntax, paired with `hypridle.conf`,
  `hyprlock.conf`, and small POSIX shell helpers under `scripts/`. UWSM owns
  session identity variables, while long-running desktop daemons live under
  [symlinks/config/systemd/user/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/systemd/user/)
  bound to the graphical session target rather than duplicated in Hyprland
  autostart.
- **Quickshell UI ([symlinks/config/quickshell/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/quickshell/)):**
  Rooted at `shell.qml`, which owns shared state modules (`state/`) so bars
  (`bar/`) and popups (`menus/`, built on `components/ShellPopup.qml`) reuse
  shared pollers and load expensive details on demand. Overlays (`overlays/`)
  render OSD and reload notices, `lib/` holds shared JS logic (theme, battery,
  active media player tracking), and `helpers/` provides Python JSON helpers
  (`network_helper.py`, `stocks.py`) that pass secrets only via stdin and never
  through argv or logs.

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

Avoid creating a task solely to split up a function. Next, walk through a
concrete implementation in [Adding a task](adding-a-task.md), review the
[Change checklists](contributing.md#change-checklists), and pick verification
steps from [Testing](testing.md).
