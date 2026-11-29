//! Matching scheduler inputs after applicability and elevation preparation.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;

use crate::engine::graph::ResolvedTaskGraph;
use crate::engine::scheduler::{self, ExecutionSummary};
use crate::engine::{Context, Task, TaskAssessment, TaskId};
use crate::infra::logging::Logger;

use super::elevation::ElevationBroker;
use super::resolve_task_graph;

/// Owns one validated task ordering, its indexed graph and cached assessments.
/// Scheduler inputs cannot be changed independently after preparation.
pub(super) struct PreparedPhase<'a> {
    tasks: Vec<&'a dyn Task>,
    graph: ResolvedTaskGraph,
    assessments: HashMap<TaskId, TaskAssessment>,
}

impl<'a> PreparedPhase<'a> {
    pub(super) fn prepare(
        mut tasks: Vec<&'a dyn Task>,
        ctx: &Context,
        log: &Arc<Logger>,
        prior: Option<&ExecutionSummary>,
        profile: Option<&str>,
    ) -> Result<(Self, ExecutionSummary)> {
        let task_count = tasks.len();
        let declared = resolve_task_graph(&tasks, log).inspect_err(|_| log.clear_phase_status())?;
        let has_provider =
            |id: &TaskId| declared.contains(id) || prior.is_some_and(|s| s.outcome(id).is_some());
        let mut inputs = crate::engine::AssessmentInputs::new(&has_provider);
        let mut assessments = HashMap::new();
        for task in &tasks {
            if ctx.is_cancelled() {
                break;
            }
            if task.visibility().is_visible() {
                log.set_phase_status(&format!("Checking {}", task.name()));
            }
            assessments.insert(task.task_id(), task.assess(ctx, &mut inputs));
        }
        let mut graph = ResolvedTaskGraph::resolve_assessed(&tasks, &assessments)?;
        let summary = if ctx.is_cancelled() {
            ExecutionSummary::default()
        } else {
            ElevationBroker::new(ctx, log, profile).prepare(&mut tasks, &assessments, &graph)
        };
        if tasks.len() != task_count {
            graph = ResolvedTaskGraph::resolve_assessed(&tasks, &assessments)?;
            assessments.retain(|id, _| graph.contains(id));
        }
        if tasks.is_empty() || !ctx.parallel() || ctx.is_cancelled() {
            log.clear_phase_status();
        }
        Ok((
            Self {
                tasks,
                graph,
                assessments,
            },
            summary,
        ))
    }

    pub(super) fn run(
        self,
        ctx: &Context,
        log: &Arc<Logger>,
        prior: &ExecutionSummary,
    ) -> ExecutionSummary {
        scheduler::run_tasks(
            &self.tasks,
            &self.graph,
            &self.assessments,
            ctx,
            log,
            Some(prior),
        )
    }
}
