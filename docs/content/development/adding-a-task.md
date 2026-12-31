---
title: Adding a task
description: Take a desired-state feature from domain ownership and configuration through task registration, dependencies, and regression coverage.
---

# Adding a task

Add a task when users need to select work independently or the engine
needs to schedule or inspect it separately. For another package, preference,
or service, extend the [existing declaration](../reference/configuration-files-and-paths.md#files-and-paths)
instead.

For example, File permissions needs its own task because a link can point
to the right file but that file can still have the wrong mode. Follow
[one permission rule](#follow-one-declaration-through-the-task) through
the CLI, then use [Writing tests](writing-tests.md) to build a fixture
and [Development setup](contributing.md#development-setup) to run it.

## Choose the boundary

Before writing Rust types, spell out what the feature owns:

| Question | Decision to record |
|---|---|
| What is the desired state? | The file, setting, package, or workflow the feature manages |
| Who selects it? | Platform, profile categories, and whether an empty declaration means no work |
| What already exists? | Correct state, repairable differences, protected user content, and inspection failures |
| What can a preview know? | Read-only observations and prerequisites that only apply will create |
| What survives removal? | Whether the feature can safely remove owned state or only apply changes |

Can you inspect and change each item independently? If so, model each as a
[resource](architecture.md#resources). If several steps need one plan and
one result, use an [operation](architecture.md#operations). The task decides
whether the work applies and what privileges it needs. The application
catalog decides which tasks must run first.

In the File permissions example, each declared path gets its own resource,
but a parent directory can affect whether a descendant is reachable. The
task applies on platforms that support Unix permissions, and the resource
owns mode inspection and updates. Removal is unsupported because original
file modes are not recorded.

### Follow one declaration through the task

This entry in
[conf/chmod.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/chmod.toml)
sets the default Linux permission rule:

```toml
[linux]
permissions = [
  { mode = "600", path = "ssh/config" },
]
```

Only the owner should be able to read and write `~/.ssh/config`. The file
must already exist, whether created by Symlinks or by the user. To add a
rule, extend the existing array rather than repeating the section header.

Here is how that single entry flows through the codebase:

| Step | Connected implementation |
|---|---|
| Decode and select | The [chmod decoder](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/files/config/chmod.rs) parses `permissions` into `ChmodEntry` values while the shared loader filters active categories |
| Share the input | The [configuration inventory](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/mod.rs) exposes the selected entries as `store.chmod` |
| Construct the task | The update catalog registers `ApplyFilePermissions` with `store.chmod`; the remove catalog omits it |
| Schedule it | `Task::meta` sets selector `permissions`, `app/catalog.rs` wires `.requires::<InstallSymlinks>()`, and `applies_to` requires chmod support and at least one active rule |
| Inspect and apply | Each entry builds a `ChmodResource` via `from_entry` against `ctx.home()`; the adapter passes managed source roots and descendant exclusions into the shared lifecycle |

Here are the core metadata, catalog registration, and lifecycle calls from the
task adapter and catalog (with surrounding setup omitted):

```rust
impl Task for ApplyFilePermissions {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("permissions")
    }
    // ...
}
```

```rust
RegisteredTask::new(ApplyFilePermissions::new(store.chmod.clone()))
    .requires::<InstallSymlinks>()
```

```rust
resources.sort_by_key(|(order, _)| *order);
run_resource_task(
    ctx,
    resources
        .into_iter()
        .map(|(_, resource)| resource)
        .collect(),
    &ProcessOpts::fix_existing("configure").sequential(),
)
```

When both tasks are selected, Symlinks must succeed first. The adapter
sorts paths by depth so it can restore parent access before inspecting
descendants. `fix_existing` repairs existing files and skips missing ones.
Preserve the source-root and descendant-exclusion logic if you adapt this
pattern, since it protects linked checkout files and overlapping rules.

From `cli/`, inspect the task's update graph without changing any permissions:

```sh
cargo run --locked --profile ci -- graph up --root .. -p desktop -o permissions --with-deps
```

Look for `permissions [requested]` with `requires <- symlinks`, and for
`symlinks [dependency]`. These labels confirm the wiring, not whether the
permission rule is active or the file exists. Use [task discovery](../reference/task-discovery.md)
to check applicability and an isolated Unix test fixture to verify mode
changes.

## Add configuration only where needed

Keep fixed integration logic in Rust and put user-editable declarations in the
owning domain's TOML file under
[conf/](https://github.com/sneivandt/dotfiles/tree/main/conf/). Don't hardcode
application preferences in Rust when a managed file under `symlinks/` already
handles them.

When adding a new configuration section:

1. Implement and test its decoder, path checks, duplicate rules, and semantic
   validation in the domain's config module.
2. Register the field, type, filename constant, and count labels in
   [config_section_inventory!](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/mod.rs).
   If diagnostics need inactive or overridden entries, name the validation
   field beside the active field. The inventory initializes both in empty
   fixtures and generates the typed store handle, summary count, and
   required-file list. Add the main TOML file and
   update fixtures. Omit the filename only for sections loaded exclusively
   from an overlay, such as scripts.
3. Define what an overlay replaces in
   [OverlayEntry::target_key](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/config/merge.rs).
   Return the normalized identity, not a display label. Replacements follow
   unmatched main entries unless the domain needs to preserve their positions.
   Use `set_origin` for repository-relative sources and `prepare` for checks
   that must run on each repository's active entries before replacement.
4. Wire the decoder into `Config::load`. For category-based files, use
   `SectionLoader::collect_views`. Pass the active entries to tasks and
   keep the unfiltered view in the validation field when needed.
5. Reject unsafe combinations that only appear after merging in
   `validate_loaded`. Put nonfatal startup diagnostics in `Config::validate`
   and test that the diagnostics check fails on them.

Check [Configuration](../reference/configuration-files-and-paths.md) before picking
a merge key. Structural parsing covers inactive categories, and an overlay
can't mask conflicts inside the base repository. The
[configuration-drift tests](https://github.com/sneivandt/dotfiles/blob/main/cli/tests/config_drift.rs)
verify that real repository declarations stay aligned with the CLI.

## Implement inspection and application

Use the closest existing resource alongside the
[resource contracts](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/resource/contract.rs)
as a reference. File permissions pairs
[ChmodResource](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/files/resources/chmod.rs)
with the thin adapter
[ApplyFilePermissions](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/files/chmod.rs).

Keep constructors and discovery strictly read-only. Never collapse a failed
inspection query into "missing": return a typed resource error so the engine
doesn't speculatively overwrite or reinstall state.

Let the engine decide when to preview, apply, or skip work. Start with the
helper that matches the information your task needs:

| What discovery produces | Contract | Entry point |
|---|---|---|
| Current state for each item | `IntrinsicState` | `run_resource_task` |
| One inventory for a batch | `Resource` plus inventory loader and per-item state function | `run_batch_resource_task` |
| A typed plan or diff for each item | `PlannedResource` | `run_planned_resource_task` |
| One plan for the whole workflow | `Operation` | `process_operation` |

The [resource task helpers](https://github.com/sneivandt/dotfiles/blob/main/cli/src/engine/orchestrate.rs)
return `NotApplicable` for an empty list. If discovery needs both a shared
inventory and a typed plan per item, pass a closure that borrows the inventory
to `process_planned_resources_with`. The lower-level planned processors
return `TaskStats` with zero counts for empty input. Call `finish()` at the
task boundary, after deciding whether an empty task applies.

For a task with several planned batches, use `prior.combine(next_batch)`
to keep earlier counts even if the next batch fails or is interrupted.

Choose the processing policy by what should happen to missing items. File
permissions uses `fix_existing` because changing a mode must never create a file.

Route subprocesses and environment lookups through the injected executor and
environment, and declare `AccessClaim` entries whenever concurrent tasks or
resources might edit the same file or exclusive resource. A shared inventory
loads **before** individual resource claims are acquired. If another task
could change that inventory, claim the shared state on the task itself,
including any claims its resources need. Serializing the batch alone won't
protect the query.

Implement `RemovableResource` only when ownership and removal semantics are
well-defined; don't add stubs that fail at runtime or assume every update task
needs a remove counterpart.

## Define task metadata and readiness

Pick a stable public selector and a clear console label. Follow the
[permissions example](#follow-one-declaration-through-the-task) to declare
both in the task's metadata. Override visibility or result display only if
the defaults don't fit. Static tasks use their type as their identity.
Dynamic tasks also need a stable key for each instance.

Put platform, CI, and declaration checks in `Task::applies_to`. Both
[list discovery](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/list.rs)
and the default `should_run` use it. Keep uncertain work visible: discovery
must not probe tools or files. Override `should_run` only for execution-specific
checks, such as resuming queued work without an active declaration.

Keep applicability and runtime requirements cleanly separated: applicability
decides whether the task belongs in this run, whereas a requirement checks
whether a needed input is present. Put checks for inputs that a predecessor
might create inside `run()`, after dependency waits finish, so a missing tool
reports unmet work rather than silently marking the task inapplicable.

Use runtime platform capabilities for OS branching, keeping compile-time `cfg`
gates only where platform APIs demand them. Privilege assessment must stay
read-only and never prompt independently of the application's elevation broker.

## Wire command membership and dependencies

Register static update and removal tasks in
[app/catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs),
and validation tasks in the
[check command's task list](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/check.rs).
Register a removal task only if it can safely undo work it owns.

Declare dependencies when you register a task, not by importing a sibling
domain into its implementation. Catalog order doesn't control execution:

| Relationship | Registration method | Use it when |
|---|---|---|
| Requires success | `.requires::<T>()` / `.requires_ids(...)` | The task cannot safely run if its predecessor fails or stays unmet |
| Runs after | `.after::<T>()` / `.after_ids(...)` | The task should wait, then inspect its own state even if the predecessor failed |
| Conditional ordering wait | `.waive_ordering_when(deps, req)` | Readiness evidence can safely waive selected ordering-only waits early |

For example, File permissions requires Symlinks to succeed when both tasks
are selected. [Systemd units](../reference/systemd-units.md#what-it-does)
uses ordering-only waits instead, including a launcher wait when the
first-login user service is enabled. Package readiness can waive the package
waits, not the link or launcher waits. The removal graph is independent and
doesn't inherit update dependencies.

Use the [catalog tests](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs)
for configuration-dependent edges and the
[discovery tests](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/tests/list.rs)
for command membership, applicability, and selection with and without
`--with-deps`. Separately test how failed or unmet predecessors affect
execution. An explicitly excluded prerequisite is not the same as one that
ran and reported unmet work.

## Finish the reader-facing contract

Add a reference page following the
[task reference conventions](writing-documentation.md#task-reference-pages):
open by explaining the domain before implementation details, include a valid
declaration example, and document preview and removal boundaries. Add the
selector to [Task catalog](../reference/task-reference.md) and register the
page in the appropriate group in the Tasks sidebar. This also includes it
in the Tasks search filter.

Cover resource lifecycle, task wiring, and observable failures at their owning
layers, including preservation of unrelated state, repeat runs, and
non-mutating previews. See [Writing tests](writing-tests.md) to construct
isolated fixtures safely.

Select targeted and cross-platform checks from
[Choosing coverage](testing.md#choosing-coverage), and consider
[focused mutation testing](testing.md#focused-mutation-testing) before pushing
when safety or failure-propagation assertions need extra confidence. If
something behaves unexpectedly while wiring your task, see
[Debugging](debugging.md#locate-the-failing-boundary).
