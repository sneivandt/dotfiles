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

pub(super) enum BoundaryAction {
    Continue,
    Reload,
    Stop,
}

/// A single-graph application execution plan.
///
/// The plan separates task discovery from execution policy. Two-phase runs
/// that reload configuration after a boundary use [`RunCoordinator::execute_with_reload`].
pub(crate) struct ExecutionPlan<'a> {
    tasks: Vec<&'a dyn Task>,
}

impl<'a> ExecutionPlan<'a> {
    /// Build a single-graph plan.
    pub(crate) fn single(tasks: impl IntoIterator<Item = &'a dyn Task>) -> Self {
        Self {
            tasks: tasks.into_iter().collect(),
        }
    }
}

/// Coordinates application execution phases around the generic task engine.
///
/// The engine owns graph validation and scheduling. This coordinator owns
/// application policy that spans graphs: visible progress totals, reload
/// boundaries, elevation preparation, and final run status.
#[derive(Debug)]
pub(crate) struct RunCoordinator<'a> {
    ctx: &'a Context,
    log: &'a Arc<Logger>,
    profile: Option<&'a str>,
    command_failure: Option<&'a str>,
}

impl<'a> RunCoordinator<'a> {
    /// Create a coordinator for one command run.
    pub(crate) const fn new(ctx: &'a Context, log: &'a Arc<Logger>) -> Self {
        Self {
            ctx,
            log,
            profile: None,
            command_failure: None,
        }
    }

    /// Attach the resolved profile name so delegated children preserve it.
    pub(crate) const fn with_profile(mut self, profile: &'a str) -> Self {
        self.profile = Some(profile);
        self
    }

    /// Fail the run with a command-level error even when every task succeeds.
    pub(crate) const fn with_command_failure(mut self, message: &'a str) -> Self {
        self.command_failure = Some(message);
        self
    }

    /// Execute a single-graph application plan to completion.
    ///
    /// # Errors
    ///
    /// Returns an error if graph validation fails, tasks fail, or work is interrupted.
    pub(crate) fn execute(&self, plan: ExecutionPlan<'_>) -> Result<()> {
        elevation::validate_elevated_tasks(self.ctx, &plan.tasks)?;
        self.log
            .add_task_total(visible_count(plan.tasks.iter().copied()));
        self.log.separate_after_transition();
        let summary = run_task_graph(plan.tasks, self.ctx, self.log, None, self.profile)?;
        finish_run(self.ctx, self.log, &summary, self.command_failure)
    }

    /// Execute owned tasks, reloading the remaining task graph in-process if
    /// `decide` returns [`BoundaryAction::Reload`] after `boundary` succeeds.
    ///
    /// All pre-boundary tasks are dropped before `reload` runs so no stale
    /// configuration handles survive across the phase boundary.
    ///
    /// # Errors
    ///
    /// Returns an error if graph validation, reload, or task execution fails,
    /// or if work is interrupted.
    pub(super) fn execute_with_reload(
        &self,
        tasks: Vec<Box<dyn Task>>,
        boundary: &TaskId,
        decide: impl FnOnce() -> Result<BoundaryAction>,
        reload: impl FnOnce() -> Result<Vec<Box<dyn Task>>>,
    ) -> Result<()> {
        let initial_refs: Vec<&dyn Task> = tasks.iter().map(Box::as_ref).collect();
        elevation::validate_elevated_tasks(self.ctx, &initial_refs)?;
        self.log
            .add_task_total(visible_count(initial_refs.iter().copied()));

        let boundary_closure = dependency_closure(&initial_refs, boundary.clone())?;
        if boundary_closure.is_empty() {
            self.log.separate_after_transition();
            let summary = run_task_graph(initial_refs, self.ctx, self.log, None, self.profile)?;
            return finish_run(self.ctx, self.log, &summary, self.command_failure);
        }

        let (prefix, remaining): (Vec<_>, Vec<_>) = tasks
            .into_iter()
            .partition(|task| boundary_closure.contains(&task.task_id()));
        let remaining_visible = visible_count(remaining.iter().map(Box::as_ref));
        let mut next_phase = (self.ctx.parallel() && !remaining.is_empty())
            .then(|| self.log.hold_next_phase_status("Preparing tasks"));
        let mut summary = {
            let prefix_refs: Vec<&dyn Task> = prefix.iter().map(Box::as_ref).collect();
            run_task_graph(prefix_refs, self.ctx, self.log, None, self.profile)?
        };
        drop(prefix);

        if self.ctx.is_cancelled() || summary.was_interrupted() {
            drop(next_phase);
            return finish_run(self.ctx, self.log, &summary, self.command_failure);
        }
        let boundary_satisfied = matches!(
            summary.outcome(boundary),
            Some(crate::engine::TaskOutcome::Satisfied)
        );
        let phase_two = match decide()? {
            BoundaryAction::Continue => {
                if let Some(guard) = next_phase.take() {
                    guard.handoff();
                }
                self.log.separate_after_transition();
                remaining
            }
            BoundaryAction::Reload
                if boundary_satisfied
                    && summary.failure_count() == 0
                    && !self.ctx.is_cancelled() =>
            {
                drop(remaining);
                drop(next_phase);
                let reloaded = reload()?;
                if self.ctx.is_cancelled() {
                    return finish_run(self.ctx, self.log, &summary, self.command_failure);
                }
                let reloaded_refs: Vec<&dyn Task> = reloaded.iter().map(Box::as_ref).collect();
                elevation::validate_elevated_tasks(self.ctx, &reloaded_refs)?;
                self.log.adjust_task_total(
                    remaining_visible,
                    visible_count(reloaded_refs.iter().copied()),
                );
                if reloaded.is_empty() {
                    self.log.separate_after_transition();
                } else {
                    self.log.separate_console_block();
                }
                reloaded
            }
            BoundaryAction::Stop | BoundaryAction::Reload => {
                drop(next_phase);
                return finish_run(self.ctx, self.log, &summary, self.command_failure);
            }
        };

        let next = {
            let phase_two_refs: Vec<&dyn Task> = phase_two.iter().map(Box::as_ref).collect();
            run_task_graph(
                phase_two_refs,
                self.ctx,
                self.log,
                Some(&summary),
                self.profile,
            )?
        };
        summary.merge(next);
        finish_run(self.ctx, self.log, &summary, self.command_failure)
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

/// Execute owned tasks and optionally reload the second phase after a boundary.
///
/// # Errors
///
/// Returns an error if graph validation, reload, or task execution fails.
#[cfg(test)]
pub(crate) fn run_tasks_to_completion_with_reload(
    tasks: Vec<Box<dyn Task>>,
    ctx: &Context,
    log: &Arc<Logger>,
    boundary: &TaskId,
    requested: impl FnOnce() -> bool,
    reload: impl FnOnce() -> Result<Vec<Box<dyn Task>>>,
) -> Result<()> {
    RunCoordinator::new(ctx, log).execute_with_reload(
        tasks,
        boundary,
        || {
            Ok(if requested() {
                BoundaryAction::Reload
            } else {
                BoundaryAction::Continue
            })
        },
        reload,
    )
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
    command_failure: Option<&str>,
) -> Result<()> {
    use crate::infra::logging::CompletionDisposition;
    let count = summary.failure_count();
    let interrupted = ctx.is_cancelled() || summary.was_interrupted();
    let disposition = if count > 0 {
        CompletionDisposition::Failed
    } else if interrupted {
        CompletionDisposition::Interrupted
    } else if command_failure.is_some() {
        CompletionDisposition::Failed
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
    if let Some(message) = command_failure {
        anyhow::bail!("{message}");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
