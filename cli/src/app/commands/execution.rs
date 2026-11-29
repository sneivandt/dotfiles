//! Application task execution policy.

use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Result, anyhow};

use crate::engine::{Context, Task, TaskId};
use crate::infra::logging::{Logger, OutputExt as _};

use super::error::{CommandInterrupted, TaskFailures};
mod elevation;
mod phase;

#[cfg(test)]
use elevation::build_elevated_child_args;
pub(crate) use elevation::validate_elevated_child_command;
use phase::PreparedPhase;

type BoundaryDecision<'a> = Box<dyn FnOnce() -> Result<BoundaryAction> + 'a>;
type RestartAction<'a> = Box<dyn FnOnce() + 'a>;

pub(super) enum BoundaryAction {
    Continue,
    Restart,
    Stop,
}

/// A complete application execution plan.
///
/// The plan separates task discovery from execution policy. A simple plan runs
/// one graph; a restart plan runs the dependency closure ending at a boundary
/// before deciding whether the current process can continue.
pub(crate) struct ExecutionPlan<'a> {
    tasks: Vec<&'a dyn Task>,
    restart: Option<RestartPlan<'a>>,
}

struct RestartPlan<'a> {
    boundary: TaskId,
    decide: BoundaryDecision<'a>,
    action: RestartAction<'a>,
}

impl<'a> ExecutionPlan<'a> {
    /// Build a single-graph plan.
    pub(crate) fn single(tasks: impl IntoIterator<Item = &'a dyn Task>) -> Self {
        Self {
            tasks: tasks.into_iter().collect(),
            restart: None,
        }
    }

    /// Build a plan that may restart after `boundary` completes.
    pub(super) fn with_restart(
        tasks: impl IntoIterator<Item = &'a dyn Task>,
        boundary: TaskId,
        decide: impl FnOnce() -> Result<BoundaryAction> + 'a,
        action: impl FnOnce() + 'a,
    ) -> Self {
        Self {
            tasks: tasks.into_iter().collect(),
            restart: Some(RestartPlan {
                boundary,
                decide: Box::new(decide),
                action: Box::new(action),
            }),
        }
    }
}

/// Coordinates application execution phases around the generic task engine.
///
/// The engine owns graph validation and scheduling. This coordinator owns
/// application policy that spans graphs: visible progress totals, restart
/// boundaries, elevation preparation, and final run status.
#[derive(Debug)]
pub(crate) struct RunCoordinator<'a> {
    ctx: &'a Context,
    log: &'a Arc<Logger>,
    profile: Option<&'a str>,
}

impl<'a> RunCoordinator<'a> {
    /// Create a coordinator for one command run.
    pub(crate) const fn new(ctx: &'a Context, log: &'a Arc<Logger>) -> Self {
        Self {
            ctx,
            log,
            profile: None,
        }
    }

    /// Attach the resolved profile name so delegated children preserve it.
    pub(crate) const fn with_profile(mut self, profile: &'a str) -> Self {
        self.profile = Some(profile);
        self
    }

    /// Execute an application plan to completion.
    ///
    /// # Errors
    ///
    /// Returns an error if graph validation fails, tasks fail, or work is interrupted.
    pub(crate) fn execute(&self, mut plan: ExecutionPlan<'_>) -> Result<()> {
        elevation::validate_elevated_tasks(self.ctx, &plan.tasks)?;
        self.log
            .add_task_total(visible_count(plan.tasks.iter().copied()));

        let summary = if let Some(restart) = plan.restart.take() {
            self.execute_with_restart(plan.tasks, restart)?
        } else {
            self.log.separate_after_transition();
            Some(run_task_graph(
                plan.tasks,
                self.ctx,
                self.log,
                None,
                self.profile,
            )?)
        };

        summary.map_or(Ok(()), |summary| finish_run(self.ctx, self.log, &summary))
    }

    fn execute_with_restart(
        &self,
        tasks: Vec<&dyn Task>,
        restart: RestartPlan<'_>,
    ) -> Result<Option<crate::engine::scheduler::ExecutionSummary>> {
        let boundary_closure = dependency_closure(&tasks, restart.boundary.clone())?;
        if boundary_closure.is_empty() {
            self.log.separate_after_transition();
            return run_task_graph(tasks, self.ctx, self.log, None, self.profile).map(Some);
        }

        let (prefix, remaining): (Vec<_>, Vec<_>) = tasks
            .into_iter()
            .partition(|task| boundary_closure.contains(&task.task_id()));
        let mut next_phase = (self.ctx.parallel() && !remaining.is_empty())
            .then(|| self.log.hold_next_phase_status("Preparing tasks"));
        let mut summary = run_task_graph(prefix, self.ctx, self.log, None, self.profile)?;

        if self.ctx.is_cancelled() || summary.was_interrupted() {
            return Ok(Some(summary));
        }
        let boundary_satisfied = matches!(
            summary.outcome(&restart.boundary),
            Some(crate::engine::TaskOutcome::Satisfied)
        );
        match (restart.decide)()? {
            BoundaryAction::Continue => {
                if let Some(guard) = next_phase.take() {
                    guard.handoff();
                }
                self.log.separate_after_transition();
            }
            BoundaryAction::Restart
                if boundary_satisfied
                    && summary.failure_count() == 0
                    && !self.ctx.is_cancelled() =>
            {
                (restart.action)();
                return Ok(None);
            }
            BoundaryAction::Stop | BoundaryAction::Restart => return Ok(Some(summary)),
        }

        let next = run_task_graph(remaining, self.ctx, self.log, Some(&summary), self.profile)?;
        summary.merge(next);
        Ok(Some(summary))
    }
}

/// Execute a dependency-driven task graph.
///
/// # Errors
///
/// Returns an error if graph validation fails or one or more tasks fail.
#[cfg(test)]
pub(crate) fn run_tasks_to_completion<'a>(
    tasks: impl IntoIterator<Item = &'a dyn Task>,
    ctx: &Context,
    log: &Arc<Logger>,
) -> Result<()> {
    RunCoordinator::new(ctx, log).execute(ExecutionPlan::single(tasks))
}

/// Execute tasks and invoke a restart action after a dependency boundary.
///
/// # Errors
///
/// Returns an error if graph validation fails or one or more tasks fail.
#[cfg(test)]
pub(crate) fn run_tasks_to_completion_with_restart<'a>(
    tasks: impl IntoIterator<Item = &'a dyn Task>,
    ctx: &Context,
    log: &Arc<Logger>,
    boundary: TaskId,
    requested: impl FnOnce() -> bool + 'a,
    action: impl FnOnce() + 'a,
) -> Result<()> {
    RunCoordinator::new(ctx, log).execute(ExecutionPlan::with_restart(
        tasks,
        boundary,
        || {
            Ok(if requested() {
                BoundaryAction::Restart
            } else {
                BoundaryAction::Continue
            })
        },
        action,
    ))
}

/// Count the visible tasks scheduled for progress reporting.
///
/// Internal tasks appear in neither normal progress nor the run summary.
fn visible_count<'a>(tasks: impl IntoIterator<Item = &'a dyn Task>) -> usize {
    tasks
        .into_iter()
        .filter(|task| task.visibility().is_visible())
        .count()
}

fn dependency_closure(tasks: &[&dyn Task], boundary: TaskId) -> Result<HashSet<TaskId>> {
    let graph = crate::engine::graph::ResolvedTaskGraph::resolve(tasks)?;
    if !graph.contains(&boundary) {
        return Ok(HashSet::new());
    }

    let mut closure = HashSet::from([boundary]);
    graph.extend_dependency_closure(
        &mut closure,
        crate::engine::graph::DependencyEdges::Blocking,
    );
    Ok(closure)
}

fn run_task_graph(
    tasks: Vec<&dyn Task>,
    ctx: &Context,
    log: &Arc<Logger>,
    prior: Option<&crate::engine::scheduler::ExecutionSummary>,
    profile: Option<&str>,
) -> Result<crate::engine::scheduler::ExecutionSummary> {
    if tasks.is_empty() {
        return Ok(crate::engine::scheduler::ExecutionSummary::default());
    }

    let (phase, mut summary) = PreparedPhase::prepare(tasks, ctx, log, prior, profile)?;
    let mut combined_prior = prior.cloned().unwrap_or_default();
    combined_prior.merge(summary.clone());
    summary.merge(phase.run(ctx, log, &combined_prior));
    Ok(summary)
}

fn resolve_task_graph(
    tasks: &[&dyn Task],
    log: &Logger,
) -> Result<crate::engine::graph::ResolvedTaskGraph> {
    crate::engine::graph::ResolvedTaskGraph::resolve(tasks).map_err(|error| {
        let message = format!("{error} detected in task graph");
        log.error(&message);
        anyhow!(message)
    })
}

fn finish_run(
    ctx: &Context,
    log: &Arc<Logger>,
    summary: &crate::engine::scheduler::ExecutionSummary,
) -> Result<()> {
    use crate::infra::logging::CompletionDisposition;
    let count = summary.failure_count();
    let interrupted = ctx.is_cancelled() || summary.was_interrupted();
    let disposition = if count > 0 {
        CompletionDisposition::Failed
    } else if interrupted {
        CompletionDisposition::Interrupted
    } else {
        CompletionDisposition::Succeeded
    };
    log.print_summary(disposition);
    if count > 0 {
        return Err(TaskFailures::new(count).into());
    }
    if interrupted {
        return Err(CommandInterrupted.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
