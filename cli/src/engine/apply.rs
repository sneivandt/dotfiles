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

struct PlanHooks<R, P> {
    warning: fn(&R, &P) -> ResourceResult<Option<String>>,
    preview: fn(&R, &P) -> Option<Vec<String>>,
    mutate: fn(&R, P) -> ResourceResult<ResourceChange>,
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
        &PlanHooks {
            warning: |r, ()| r.pre_apply_warning(),
            preview: |r, ()| r.dry_run_preview(),
            mutate: |r, ()| r.apply(),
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
        &PlanHooks {
            warning: PlannedResource::pre_apply_warning_plan,
            preview: PlannedResource::dry_run_preview_plan,
            mutate: PlannedResource::apply_plan,
        },
    )
}

fn dispatch_planned_apply<R: Resource, P>(
    ctx: &Context,
    resource: &R,
    planned_state: PlannedState<P>,
    opts: &ProcessOpts,
    hooks: &PlanHooks<R, P>,
) -> Result<TaskStats> {
    let description = resource.description();
    ctx.log().run_event(
        LogEvent::ResourceCheck,
        &format!("{description} state={planned_state}"),
    );
    let mut delta = TaskStats::new();
    match ApplyOperation::from_planned(planned_state, opts) {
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
            current,
            plan,
            ..
        } if ctx.dry_run() => {
            let message = current.map_or_else(
                || format!("{verb} {description}"),
                |value| format!("{verb} {description} (currently {value})"),
            );
            ctx.log().action(verb, &description, true, &message);
            if ctx.log().debug_enabled()
                && let Some(preview) = (hooks.preview)(resource, &plan)
            {
                for line in preview {
                    ctx.log().debug(line);
                }
            }
            return Ok(TaskStats::changed());
        }
        ApplyOperation::Apply {
            verb,
            bail_on_error,
            plan,
            ..
        } => {
            if let Some(warning) = (hooks.warning)(resource, &plan)
                .with_context(|| format!("failed to check pre-apply warning for {description}"))?
            {
                ctx.log().warn(&warning);
            }
            return execute_mutation(
                ctx,
                &description,
                verb,
                LogEvent::ResourceApply,
                bail_on_error,
                || (hooks.mutate)(resource, plan),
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

fn execute_mutation(
    ctx: &Context,
    description: &str,
    verb: &str,
    event: LogEvent,
    bail_on_error: bool,
    mutate: impl FnOnce() -> ResourceResult<ResourceChange>,
) -> Result<TaskStats> {
    ctx.log().run_event(event, &format!("{verb} {description}"));
    let mut delta = TaskStats::new();
    match mutate() {
        Ok(change) => record_resource_change(ctx, &mut delta, change, description, verb),
        Err(e) => {
            let cancelled = e.is_cancelled();
            if !cancelled {
                ctx.log().run_event(
                    LogEvent::ResourceResult,
                    &format!("{description} error [{}]: {e:#}", e.category()),
                );
            }
            let context = format!("failed to {verb} {description}");
            if cancelled || bail_on_error {
                return Err(anyhow::Error::new(e).context(context));
            }
            let summary = super::task::concise_failure(&anyhow::Error::new(e));
            ctx.log().warn(format!("{context}: {summary}"));
            delta.record(ItemOutcome::Failed);
        }
    }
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
    let mut delta = TaskStats::new();
    match RemoveOperation::from_state(effective_state) {
        RemoveOperation::Remove if ctx.dry_run() => {
            ctx.log()
                .action(verb, &description, true, &format!("{verb} {description}"));
            return Ok(TaskStats::changed());
        }
        RemoveOperation::Remove => {
            return execute_mutation(
                ctx,
                &description,
                verb,
                LogEvent::ResourceRemove,
                true,
                || resource.remove(),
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
