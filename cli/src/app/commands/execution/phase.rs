//! Matching scheduler inputs after applicability and elevation preparation.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;

use crate::engine::graph::ResolvedTaskGraph;
use crate::engine::scheduler::{self, ExecutionSummary, ScheduledPhase};
use crate::engine::{Context, RegisteredTask, TaskId};
use crate::infra::logging::Logger;

use super::super::ElevationPolicy;
use super::elevation::ElevationBroker;
use super::resolve_task_graph;

/// Owns one validated [`ScheduledPhase`] after assessing applicability,
/// applying ordering waivers, and preparing elevation seeds.
pub(super) struct PreparedPhase<'a> {
    scheduled: ScheduledPhase<'a>,
}

impl<'a> PreparedPhase<'a> {
    pub(super) fn prepare(
        tasks: &'a [&'a RegisteredTask],
        declared: Option<ResolvedTaskGraph>,
        ctx: &Context,
        log: &Arc<Logger>,
        prior: Option<&'a ExecutionSummary>,
        profile: Option<&str>,
        elevation: ElevationPolicy,
    ) -> Result<Self> {
        let declared = match declared {
            Some(graph) if graph.matches_tasks(tasks) => graph,
            Some(_) | None => {
                resolve_task_graph(tasks, log).inspect_err(|_| log.clear_phase_status())?
            }
        };
        let has_provider =
            |id: &TaskId| declared.contains(id) || prior.is_some_and(|s| s.outcome(id).is_some());
        let mut inputs = crate::engine::AssessmentInputs::new(&has_provider);
        let mut assessments = HashMap::new();
        for task in tasks {
            if ctx.is_cancelled() {
                break;
            }
            if task.visibility().is_visible() {
                log.set_phase_status(&format!("Checking {}", task.name()));
            }
            assessments.insert(task.task_id(), task.assess(ctx, &mut inputs));
        }
        let graph = declared.apply_waivers(tasks, &assessments)?;
        let seeded = if ctx.is_cancelled() {
            HashMap::new()
        } else {
            ElevationBroker::new(ctx, log, profile, elevation).prepare(
                tasks,
                &assessments,
                &graph,
                prior,
            )
        };
        let has_runnable = tasks
            .iter()
            .any(|task| !seeded.contains_key(&task.task_id()));
        if !has_runnable || !ctx.parallel() || ctx.is_cancelled() {
            log.clear_phase_status();
        }
        let scheduled = ScheduledPhase::new(tasks, graph, assessments, seeded, prior)?;
        Ok(Self { scheduled })
    }

    pub(super) fn run(self, ctx: &Context, log: &Arc<Logger>) -> ExecutionSummary {
        scheduler::run_phase(&self.scheduled, ctx, log)
    }
}
