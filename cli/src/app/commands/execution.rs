//! Application task execution policy.

use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Result, anyhow};

use crate::engine::graph::ResolvedTaskGraph;
use crate::engine::{Context, RegisteredTask, TaskId};
use crate::infra::logging::{Logger, OutputExt as _};

use super::ElevationPolicy;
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
    tasks: Vec<&'a RegisteredTask>,
}

impl<'a> ExecutionPlan<'a> {
    /// Build a single-graph plan.
    pub(crate) fn single(tasks: impl IntoIterator<Item = &'a RegisteredTask>) -> Self {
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
    elevation: ElevationPolicy,
    profile: Option<&'a str>,
    command_failure: Option<&'a str>,
}

impl<'a> RunCoordinator<'a> {
    /// Create a coordinator for one command run.
    pub(crate) const fn new(
        ctx: &'a Context,
        log: &'a Arc<Logger>,
        elevation: ElevationPolicy,
    ) -> Self {
        Self {
            ctx,
            log,
            elevation,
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
    pub(crate) fn execute(&self, plan: &ExecutionPlan<'_>) -> Result<()> {
        elevation::validate_elevated_tasks(self.elevation, &plan.tasks)?;
        self.log
            .add_task_total(visible_count(plan.tasks.iter().copied()));
        self.log.separate_after_transition();
        let summary = run_task_graph(
            &plan.tasks,
            None,
            self.ctx,
            self.log,
            None,
            self.profile,
            self.elevation,
        )?;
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
        tasks: Vec<RegisteredTask>,
        boundary: &TaskId,
        decide: impl FnOnce() -> Result<BoundaryAction>,
        reload: impl FnOnce() -> Result<Vec<RegisteredTask>>,
    ) -> Result<()> {
        let initial_refs: Vec<&RegisteredTask> = tasks.iter().collect();
        elevation::validate_elevated_tasks(self.elevation, &initial_refs)?;
        self.log
            .add_task_total(visible_count(initial_refs.iter().copied()));

        let initial_graph = resolve_task_graph(&initial_refs, self.log)?;
        let boundary_closure = dependency_closure_from_graph(&initial_graph, boundary);
        if boundary_closure.is_empty() {
            self.log.separate_after_transition();
            let summary = run_task_graph(
                &initial_refs,
                Some(initial_graph),
                self.ctx,
                self.log,
                None,
                self.profile,
                self.elevation,
            )?;
            return finish_run(self.ctx, self.log, &summary, self.command_failure);
        }
        drop(initial_graph);

        let (prefix, remaining): (Vec<_>, Vec<_>) = tasks
            .into_iter()
            .partition(|task| boundary_closure.contains(&task.task_id()));
        let remaining_visible = visible_count(remaining.iter());
        let mut next_phase = (self.ctx.parallel() && !remaining.is_empty())
            .then(|| self.log.hold_next_phase_status("Preparing tasks"));
        let mut summary = {
            let prefix_refs: Vec<&RegisteredTask> = prefix.iter().collect();
            run_task_graph(
                &prefix_refs,
                None,
                self.ctx,
                self.log,
                None,
                self.profile,
                self.elevation,
            )?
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
                let Some(reloaded) = self.reload_phase_two(remaining_visible, reload)? else {
                    return finish_run(self.ctx, self.log, &summary, self.command_failure);
                };
                reloaded
            }
            BoundaryAction::Stop | BoundaryAction::Reload => {
                drop(next_phase);
                return finish_run(self.ctx, self.log, &summary, self.command_failure);
            }
        };

        let next = {
            let phase_two_refs: Vec<&RegisteredTask> = phase_two.iter().collect();
            run_task_graph(
                &phase_two_refs,
                None,
                self.ctx,
                self.log,
                Some(&summary),
                self.profile,
                self.elevation,
            )?
        };
        summary.merge(next);
        finish_run(self.ctx, self.log, &summary, self.command_failure)
    }

    fn reload_phase_two(
        &self,
        remaining_visible: usize,
        reload: impl FnOnce() -> Result<Vec<RegisteredTask>>,
    ) -> Result<Option<Vec<RegisteredTask>>> {
        let reloaded = reload()?;
        if self.ctx.is_cancelled() {
            return Ok(None);
        }
        let reloaded_refs: Vec<&RegisteredTask> = reloaded.iter().collect();
        elevation::validate_elevated_tasks(self.elevation, &reloaded_refs)?;
        self.log.adjust_task_total(
            remaining_visible,
            visible_count(reloaded_refs.iter().copied()),
        );
        if reloaded.is_empty() {
            self.log.separate_after_transition();
        } else {
            self.log.separate_console_block();
        }
        Ok(Some(reloaded))
    }
}

/// Execute a dependency-driven task graph.
///
/// # Errors
///
/// Returns an error if graph validation fails or one or more tasks fail.
#[cfg(test)]
pub(crate) fn run_tasks_to_completion<'a>(
    tasks: impl IntoIterator<Item = &'a RegisteredTask>,
    ctx: &Context,
    log: &Arc<Logger>,
) -> Result<()> {
    RunCoordinator::new(ctx, log, ElevationPolicy::default()).execute(&ExecutionPlan::single(tasks))
}

/// Execute owned tasks and optionally reload the second phase after a boundary.
///
/// # Errors
///
/// Returns an error if graph validation, reload, or task execution fails.
#[cfg(test)]
pub(crate) fn run_tasks_to_completion_with_reload(
    tasks: Vec<RegisteredTask>,
    ctx: &Context,
    log: &Arc<Logger>,
    boundary: &TaskId,
    requested: impl FnOnce() -> bool,
    reload: impl FnOnce() -> Result<Vec<RegisteredTask>>,
) -> Result<()> {
    RunCoordinator::new(ctx, log, ElevationPolicy::default()).execute_with_reload(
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
fn visible_count<'a>(tasks: impl IntoIterator<Item = &'a RegisteredTask>) -> usize {
    tasks
        .into_iter()
        .filter(|task| task.visibility().is_visible())
        .count()
}

#[cfg(test)]
fn dependency_closure(tasks: &[&RegisteredTask], boundary: &TaskId) -> Result<HashSet<TaskId>> {
    let graph = ResolvedTaskGraph::resolve(tasks)?;
    Ok(dependency_closure_from_graph(&graph, boundary))
}

fn dependency_closure_from_graph(graph: &ResolvedTaskGraph, boundary: &TaskId) -> HashSet<TaskId> {
    if !graph.contains(boundary) {
        return HashSet::new();
    }

    let mut closure = HashSet::from([boundary.clone()]);
    graph.extend_dependency_closure(&mut closure);
    closure
}

fn run_task_graph(
    tasks: &[&RegisteredTask],
    declared: Option<ResolvedTaskGraph>,
    ctx: &Context,
    log: &Arc<Logger>,
    prior: Option<&crate::engine::scheduler::ExecutionSummary>,
    profile: Option<&str>,
    elevation: ElevationPolicy,
) -> Result<crate::engine::scheduler::ExecutionSummary> {
    if tasks.is_empty() {
        return Ok(crate::engine::scheduler::ExecutionSummary::default());
    }

    let phase = PreparedPhase::prepare(tasks, declared, ctx, log, prior, profile, elevation)?;
    Ok(phase.run(ctx, log))
}

fn resolve_task_graph(tasks: &[&RegisteredTask], log: &Logger) -> Result<ResolvedTaskGraph> {
    ResolvedTaskGraph::resolve(tasks).map_err(|error| {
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
