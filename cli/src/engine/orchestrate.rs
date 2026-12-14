//! Top-level resource orchestration: check state, dispatch to sequential or
//! parallel processing, and collect stats.

use std::collections::VecDeque;

use anyhow::{Context as _, Result};

use super::apply;
use super::batch::{BatchCompletion, BatchProgress, BatchReport, is_interrupted};
use super::context::Context;
use super::mode::ProcessOpts;
use super::parallel;
use super::stats::{TaskResult, TaskStats};
use crate::engine::{
    AccessClaim, IntrinsicState, PlannedResource, PlannedState, RemovableResource, Resource,
    ResourceResult, ResourceState,
};
use crate::infra::logging::OutputExt as _;

/// Dispatch item processing, retaining completed outcomes when dispatch stops.
fn process_items<T: Send>(
    ctx: &Context,
    items: Vec<T>,
    sequential: bool,
    access_claims: impl Fn(&T) -> Vec<AccessClaim>,
    process_one: impl Fn(T) -> Result<TaskStats> + Sync + Send,
) -> Result<TaskResult> {
    let mut pending = VecDeque::with_capacity(items.len());
    for item in items {
        let claims = access_claims(&item);
        ctx.validate_access(&claims)?;
        pending.push_back((item, claims));
    }
    let mut progress = BatchProgress::default();
    while !pending.is_empty() {
        if ctx.is_cancelled() {
            ctx.log().warn("cancelled — stopping before next resource");
            progress.omit(pending.len());
            break;
        }
        // Reserve on the caller, never on a Rayon worker: a task holding a
        // conflicting claim may itself need the entire pool to make progress.
        let mut ready = Vec::new();
        let candidates = if sequential { 1 } else { pending.len() };
        for _ in 0..candidates {
            let Some((item, claims)) = pending.pop_front() else {
                break;
            };
            if let Some(guard) = ctx.try_access(&claims)? {
                ready.push((item, guard));
            } else if sequential {
                pending.push_front((item, claims));
            } else {
                pending.push_back((item, claims));
            }
        }
        if ready.is_empty() {
            if ctx.wait_for_access().is_err() {
                ctx.log().warn("cancelled — stopping before next resource");
                progress.omit(pending.len());
                break;
            }
            continue;
        }
        // Sequential dispatch reserves at most one item per wave.
        let wave = if ready.len() > 1 {
            parallel::collect_parallel_stats(ctx, ready, |(item, _guard)| process_one(item))
        } else {
            let mut wave = BatchProgress::default();
            let mut ready = ready.into_iter();
            while let Some((item, _guard)) = ready.next() {
                if ctx.is_cancelled() {
                    wave.omit(ready.len().saturating_add(1));
                    break;
                }
                if wave.record(process_one(item)) {
                    wave.omit(ready.len());
                    break;
                }
            }
            wave
        };
        let stopped = wave.stopped();
        progress = progress.merge(wave);
        if stopped {
            progress.omit(pending.len());
            break;
        }
    }
    progress.finish()
}

fn dispatch_apply_resources<R, S>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    kind: &'static str,
    opts: &ProcessOpts,
    discover: impl Fn(&R) -> ResourceResult<S> + Sync,
    process_one: impl Fn(&R, S) -> Result<TaskStats> + Sync,
) -> Result<TaskResult>
where
    R: Resource + Send,
{
    let resources: Vec<R> = resources.into_iter().collect();
    if resources.is_empty() {
        return Ok(TaskResult::Ok);
    }

    let span = tracing::debug_span!(
        "process_apply_items",
        kind,
        verb = opts.verb,
        count = resources.len()
    );
    let _enter = span.enter();
    process_items(
        ctx,
        resources,
        opts.sequential || !ctx.parallel(),
        Resource::access_claims,
        |resource| {
            let discovered = discover(&resource)
                .with_context(|| format!("failed to check {}", resource.description()))?;
            process_one(&resource, discovered)
        },
    )
}

/// Process resources with a state-discovery function.
///
/// The function may check each resource intrinsically or answer from bulk state
/// the caller gathered before the batch started.
///
/// # Errors
///
/// Returns an error if per-resource state checking or applying changes fails,
/// depending on the `bail_on_error` setting in `opts`.
pub(super) fn process_resources_with_state<R>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    state: impl Fn(&R) -> ResourceResult<ResourceState> + Sync,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: Resource + Send,
{
    dispatch_apply_resources(
        ctx,
        resources,
        "state_discovery",
        opts,
        state,
        |resource, current| apply::process_single(ctx, resource, &current, opts),
    )
}

/// Process resources whose current state is derived from a borrowed cache.
///
/// Do not snapshot mutable claimed state before entering this function. Gather
/// that state inside a task-level claim, or use intrinsic discovery instead.
///
/// # Errors
///
/// Returns an error if resource state discovery or processing fails.
pub(crate) fn process_resources_with_cache<R, Cache, State>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    cache: &Cache,
    state: State,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: Resource + Send,
    Cache: Sync + ?Sized,
    State: for<'a> Fn(&'a R, &Cache) -> ResourceResult<ResourceState> + Sync,
{
    process_resources_with_state(ctx, resources, |resource| state(resource, cache), opts)
}

/// Process [`PlannedResource`] items by discovering each resource's state and
/// convergence plan once, then passing the discovered plan directly to
/// warnings, dry-run preview, and apply.
///
/// # Errors
///
/// Returns an error if any resource fails discovery or applying changes,
/// depending on the `bail_on_error` setting in `opts`.
pub(crate) fn process_planned_resources<R: PlannedResource + Send>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    opts: &ProcessOpts,
) -> Result<TaskResult> {
    process_planned_resources_with_cache(
        ctx,
        resources,
        &(),
        |resource, ()| resource.discover(),
        opts,
    )
}

/// Process [`PlannedResource`] items whose state and convergence plan are
/// derived from a borrowed cache.
///
/// Do not snapshot mutable claimed state before entering this function. Gather
/// that state inside a task-level claim, or use intrinsic discovery instead.
///
/// # Errors
///
/// Returns an error if resource discovery or applying changes fails,
/// depending on the `bail_on_error` setting in `opts`.
pub(crate) fn process_planned_resources_with_cache<R, Cache, Discover>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    cache: &Cache,
    discover: Discover,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: PlannedResource + Send,
    Cache: Sync + ?Sized,
    Discover: for<'a> Fn(&'a R, &Cache) -> ResourceResult<PlannedState<R::Plan>> + Sync,
{
    dispatch_apply_resources(
        ctx,
        resources,
        "planned_discovery",
        opts,
        |resource| discover(resource, cache),
        |resource, discovered| apply::process_single_planned(ctx, resource, discovered, opts),
    )
}

/// Process resources by checking each one's intrinsic current state.
///
/// # Errors
///
/// Returns an error if any resource fails to check its state or apply changes,
/// depending on the `bail_on_error` setting in `opts`.
pub fn process_resources<R: IntrinsicState + Send>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    opts: &ProcessOpts,
) -> Result<TaskResult> {
    process_resources_with_state(ctx, resources, IntrinsicState::current_state, opts)
}

/// Run the body shared by resource tasks: skip empty resource lists, then
/// process the resources prepared by the domain.
pub(crate) fn run_resource_task<R>(
    ctx: &Context,
    resources: Vec<R>,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: IntrinsicState + Send,
{
    if resources.is_empty() {
        return Ok(TaskResult::NotApplicable("nothing configured".to_string()));
    }
    process_resources(ctx, resources, opts)
}

/// Run the body shared by planned resource tasks: skip empty resource lists,
/// then discover each resource's convergence plan once and apply it.
pub(crate) fn run_planned_resource_task<R>(
    ctx: &Context,
    resources: Vec<R>,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: PlannedResource + Send,
{
    if resources.is_empty() {
        return Ok(TaskResult::NotApplicable("nothing configured".to_string()));
    }
    process_planned_resources(ctx, resources, opts)
}

/// Run a resource task whose state for every resource comes from one shared
/// query rather than from each resource individually.
///
/// A failed or cancelled shared query leaves every resource unattempted; retain
/// that count without assigning the shared failure to an arbitrary resource.
pub(crate) fn run_batch_resource_task<Cache, R>(
    ctx: &Context,
    resources: Vec<R>,
    load: impl Fn(&[R], &Context) -> Result<Cache> + Sync,
    state: impl for<'a> Fn(&'a R, &Cache) -> ResourceResult<ResourceState> + Sync,
    opts: &ProcessOpts,
) -> Result<TaskResult>
where
    R: Resource + Send,
    Cache: Sync,
{
    if resources.is_empty() {
        return Ok(TaskResult::NotApplicable("nothing configured".to_string()));
    }
    let unstarted = |completion| {
        BatchReport::new(
            TaskStats::new(),
            completion,
            0,
            u32::try_from(resources.len()).unwrap_or(u32::MAX),
        )
    };
    if ctx.is_cancelled() {
        return Err(unstarted(BatchCompletion::Interrupted).into());
    }
    ctx.trace_fmt(|| {
        format!(
            "batch-checking {} resources with a single query",
            resources.len()
        )
    });

    let cache = load(&resources, ctx).map_err(|error| {
        let completion = if is_interrupted(&error) {
            BatchCompletion::Interrupted
        } else {
            BatchCompletion::Failed
        };
        error.context(unstarted(completion))
    })?;
    process_resources_with_cache(ctx, resources, &cache, state, opts)
}

/// Process resources for removal.
///
/// Only resources in [`ResourceState::Correct`] are removed (they are "ours").
/// Resources that are `Missing`, `Incorrect`, or `Invalid` are skipped.
/// `Unknown` resources are not removed and count as failures because ownership
/// could not be verified.
///
/// When `ctx.parallel` is `true` and there is more than one resource, removal
/// runs in parallel using Rayon (matching the behaviour of [`process_resources`]
/// and [`process_resources_with_state`]).
///
/// # Errors
///
/// Returns an error if a resource fails to check its current state or fails
/// during the removal process.
pub(crate) fn process_resources_remove<R: IntrinsicState + RemovableResource + Send>(
    ctx: &Context,
    resources: impl IntoIterator<Item = R>,
    verb: &'static str,
) -> Result<TaskResult> {
    let resources: Vec<R> = resources.into_iter().collect();
    let span = tracing::debug_span!("process_resources_remove", verb, count = resources.len());
    let _enter = span.enter();
    process_items(
        ctx,
        resources,
        !ctx.parallel(),
        Resource::access_claims,
        |resource| {
            let current = resource.removal_state().with_context(|| {
                format!("failed to check {} for removal", resource.description())
            })?;
            apply::remove_single(ctx, &resource, &current, verb)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::make_linux_context;

    #[test]
    fn single_ready_item_runs_inline_without_spawning_worker_thread() {
        let ctx =
            make_linux_context(std::path::PathBuf::from("/fixture"), None).with_parallel(true);
        let caller = std::thread::current().id();
        let ran_on = std::sync::Mutex::new(None);
        let result = process_items(
            &ctx,
            vec![1_u8],
            false,
            |_| Vec::new(),
            |_| {
                *ran_on.lock().unwrap() = Some(std::thread::current().id());
                Ok(TaskStats::new())
            },
        )
        .unwrap();
        assert!(matches!(result, TaskResult::Batch(_)));
        assert_eq!(*ran_on.lock().unwrap(), Some(caller));
    }
}
