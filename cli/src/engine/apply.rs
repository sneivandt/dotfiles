//! Single-resource processing: check state, apply or remove one resource.

use anyhow::{Context as _, Result};

use super::context::Context;
use super::mode::ProcessOpts;
use super::plan::{ApplyOperation, RemoveOperation};
use super::stats::{ItemOutcome, TaskStats};
use crate::engine::{
    PlannedResource, PlannedState, RemovableResource, Resource, ResourceChange, ResourceResult,
    ResourceState,
};
use crate::infra::logging::LogEvent;
use crate::infra::logging::OutputExt as _;

struct PlanHooks<W, Pr, M> {
    warning: W,
    preview: Pr,
    mutate: M,
}

/// Process a single resource given its current state, returning a stats delta.
pub(super) fn process_single<R: Resource>(
    ctx: &Context,
    resource: &R,
    resource_state: &ResourceState,
    opts: &ProcessOpts,
) -> Result<TaskStats> {
    dispatch_planned_apply(
        ctx,
        resource,
        PlannedState::from(resource_state.clone()),
        opts,
        PlanHooks {
            warning: |r: &R, (): &()| r.pre_apply_warning(),
            preview: |r: &R, (): &()| r.dry_run_preview(),
            mutate: |r: &R, (): ()| r.apply(),
        },
    )
}

/// Process a single [`PlannedResource`] given its discovered [`PlannedState`],
/// returning a stats delta.
///
/// The discovered plan moves directly into dry-run preview, pre-apply warning,
/// or apply without rediscovering or cloning.
pub(super) fn process_single_planned<R: PlannedResource>(
    ctx: &Context,
    resource: &R,
    planned_state: PlannedState<R::Plan>,
    opts: &ProcessOpts,
) -> Result<TaskStats> {
    dispatch_planned_apply(
        ctx,
        resource,
        planned_state,
        opts,
        PlanHooks {
            warning: PlannedResource::pre_apply_warning_plan,
            preview: PlannedResource::dry_run_preview_plan,
            mutate: PlannedResource::apply_plan,
        },
    )
}

fn dispatch_planned_apply<R, P, W, Pr, M>(
    ctx: &Context,
    resource: &R,
    planned_state: PlannedState<P>,
    opts: &ProcessOpts,
    hooks: PlanHooks<W, Pr, M>,
) -> Result<TaskStats>
where
    R: Resource,
    W: FnOnce(&R, &P) -> ResourceResult<Option<String>>,
    Pr: FnOnce(&R, &P) -> Option<Vec<String>>,
    M: FnOnce(&R, P) -> ResourceResult<ResourceChange>,
{
    let description = resource.description();
    ctx.log().run_event(
        LogEvent::ResourceCheck,
        &format!("{description} state={planned_state}"),
    );
    let op = ApplyOperation::from_planned(planned_state, opts);
    let dry_run_message = op.dry_run_message(&description);
    let mut delta = TaskStats::new();
    match op {
        ApplyOperation::Noop => {
            ctx.debug_fmt(|| format!("ok {description}"));
            delta.record(ItemOutcome::AlreadyOk);
        }
        ApplyOperation::Skip { reason } => {
            ctx.debug_fmt(|| format!("skipping {description}: {reason}"));
            delta.record(ItemOutcome::Skipped);
        }
        ApplyOperation::Fail { reason } => {
            ctx.log()
                .warn(format!("cannot {} {description}: {reason}", opts.verb));
            delta.record(ItemOutcome::Failed);
        }
        ApplyOperation::Apply {
            verb,
            bail_on_error,
            plan,
            ..
        } => {
            return execute_mutation(
                ctx,
                resource,
                ResourceMutation::apply(&description, verb, dry_run_message, bail_on_error),
                plan,
                hooks,
            );
        }
    }
    Ok(delta)
}

/// Record the outcome of a single resource change, updating `delta` and
/// emitting the appropriate log events.
///
/// `verb` is the human-facing action word used in dry-run and error output
/// (e.g. `"link"` or `"unlink"`).
fn record_resource_change(
    ctx: &Context,
    delta: &mut TaskStats,
    change: ResourceChange,
    desc: &str,
    verb: &str,
) {
    match change {
        ResourceChange::Applied => {
            ctx.log()
                .action(verb, desc, false, &format!("{verb} {desc}"));
            delta.record(ItemOutcome::Changed);
        }
        ResourceChange::AlreadyCorrect => {
            ctx.log()
                .run_event(LogEvent::ResourceResult, &format!("{desc} already_correct"));
            delta.record(ItemOutcome::AlreadyOk);
        }
        ResourceChange::Skipped { reason } => {
            ctx.log().run_event(
                LogEvent::ResourceResult,
                &format!("{desc} skipped: {reason}"),
            );
            ctx.log().warn(format!("skipping {desc}: {reason}"));
            delta.record(ItemOutcome::Skipped);
        }
        ResourceChange::Unmet { reason } => {
            ctx.log()
                .run_event(LogEvent::ResourceResult, &format!("{desc} unmet: {reason}"));
            ctx.log().warn(format!("skipping {desc}: {reason}"));
            delta.record(ItemOutcome::Unmet);
        }
    }
}

#[derive(Debug)]
struct ResourceMutation<'a> {
    description: &'a str,
    verb: &'a str,
    dry_run_message: Option<String>,
    event: LogEvent,
    bail_on_error: bool,
    warn_before_apply: bool,
}

impl<'a> ResourceMutation<'a> {
    const fn apply(
        description: &'a str,
        verb: &'a str,
        dry_run_message: Option<String>,
        bail_on_error: bool,
    ) -> Self {
        Self {
            description,
            verb,
            dry_run_message,
            event: LogEvent::ResourceApply,
            bail_on_error,
            warn_before_apply: true,
        }
    }

    const fn remove(description: &'a str, verb: &'a str, dry_run_message: Option<String>) -> Self {
        Self {
            description,
            verb,
            dry_run_message,
            event: LogEvent::ResourceRemove,
            bail_on_error: true,
            warn_before_apply: false,
        }
    }
}

fn execute_mutation<R, P, W, Pr, M>(
    ctx: &Context,
    resource: &R,
    mutation: ResourceMutation<'_>,
    plan: P,
    hooks: PlanHooks<W, Pr, M>,
) -> Result<TaskStats>
where
    R: Resource,
    W: FnOnce(&R, &P) -> ResourceResult<Option<String>>,
    Pr: FnOnce(&R, &P) -> Option<Vec<String>>,
    M: FnOnce(&R, P) -> ResourceResult<ResourceChange>,
{
    if ctx.dry_run() {
        if let Some(message) = mutation.dry_run_message {
            ctx.log()
                .action(mutation.verb, mutation.description, true, &message);
        }
        if mutation.warn_before_apply
            && ctx.log().debug_enabled()
            && let Some(preview) = (hooks.preview)(resource, &plan)
        {
            for line in preview {
                ctx.log().debug(line);
            }
        }
        return Ok(TaskStats::changed());
    }
    if mutation.warn_before_apply
        && let Some(warning) = (hooks.warning)(resource, &plan).with_context(|| {
            format!(
                "failed to check pre-apply warning for {}",
                mutation.description
            )
        })?
    {
        ctx.log().warn(&warning);
    }
    ctx.log().run_event(
        mutation.event,
        &format!("{} {}", mutation.verb, mutation.description),
    );
    let mut delta = TaskStats::new();
    let change = match (hooks.mutate)(resource, plan) {
        Ok(change) => change,
        Err(e) => {
            if e.is_cancelled() {
                return Err(anyhow::Error::new(e).context(format!(
                    "failed to {} {}",
                    mutation.verb, mutation.description
                )));
            }
            let category = e.category();
            ctx.log().run_event(
                LogEvent::ResourceResult,
                &format!("{} error [{category}]: {e:#}", mutation.description),
            );
            if mutation.bail_on_error {
                // Keep the failing resource identifiable once the error leaves
                // the engine: the typed error alone says what went wrong, not
                // which resource it went wrong on.
                return Err(anyhow::Error::new(e).context(format!(
                    "failed to {} {}",
                    mutation.verb, mutation.description
                )));
            }
            let summary = super::task::concise_failure(&anyhow::Error::new(e));
            ctx.log().warn(format!(
                "failed to {} {}: {summary}",
                mutation.verb, mutation.description
            ));
            delta.record(ItemOutcome::Failed);
            return Ok(delta);
        }
    };

    record_resource_change(ctx, &mut delta, change, mutation.description, mutation.verb);
    Ok(delta)
}

/// Remove a single resource, returning a stats delta.
pub(super) fn remove_single<R: RemovableResource>(
    ctx: &Context,
    resource: &R,
    current: &ResourceState,
    verb: &'static str,
) -> Result<TaskStats> {
    let effective_state =
        if matches!(current, ResourceState::Missing) && resource.remove_when_missing() {
            &ResourceState::Correct
        } else {
            current
        };
    let description = resource.removal_description();
    let plan = RemoveOperation::from_state(effective_state, verb);
    let mut delta = TaskStats::new();
    match &plan {
        RemoveOperation::Remove { verb: remove_verb } => {
            return execute_mutation(
                ctx,
                resource,
                ResourceMutation::remove(
                    &description,
                    remove_verb,
                    plan.dry_run_message(&description),
                ),
                (),
                PlanHooks {
                    warning: |_: &R, (): &()| Ok(None),
                    preview: |_: &R, (): &()| None,
                    mutate: |r: &R, (): ()| RemovableResource::remove(r),
                },
            );
        }
        RemoveOperation::Fail { reason } => {
            // Cannot determine if this resource is ours — fail removal rather
            // than risking removing something we did not install. Unlike a
            // known unmanaged target, this leaves removal unverified.
            ctx.log()
                .warn(format!("cannot {verb} {description}: {reason}"));
            delta.record(ItemOutcome::Failed);
        }
        RemoveOperation::Noop => {
            // Not ours or doesn't exist — skip silently
            delta.record(ItemOutcome::AlreadyOk);
        }
    }
    Ok(delta)
}
