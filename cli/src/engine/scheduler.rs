//! Dependency-driven scheduling with a bounded pool of scoped task workers.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, mpsc};

use super::graph::{ResolvedTaskGraph, active_ordering_dependencies};
use crate::engine::task::{TaskExecution, TaskOutcome, TaskSeed, execute_seeded, task_entry};
use crate::engine::{self, Context, RegisteredTask, TaskAssessment, TaskId};
use crate::infra::logging::OutputExt as _;
use crate::infra::logging::{
    self, ActionCounts, BufferedLog, Log, LogEvent, Logger, Output as _, TaskStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BlockingOutcome {
    Blocked,
    Incomplete,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DependencySignal {
    Satisfied,
    Blocked {
        task: String,
        outcome: BlockingOutcome,
    },
    Cancelled,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExecutionSummary {
    failed_tasks: usize,
    tasks: HashMap<TaskId, TaskRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TaskRecord {
    outcome: TaskOutcome,
    signal: DependencySignal,
}

impl ExecutionSummary {
    /// Number of tasks whose own execution failed.
    #[must_use]
    pub(crate) const fn failure_count(&self) -> usize {
        self.failed_tasks
    }

    /// Whether any scheduled task was stopped by cancellation.
    #[must_use]
    pub(crate) fn was_interrupted(&self) -> bool {
        self.tasks
            .values()
            .any(|task| task.outcome == TaskOutcome::Cancelled)
    }

    /// Merge another execution phase into this summary.
    pub(crate) fn merge(&mut self, other: Self) {
        self.failed_tasks = self.failed_tasks.saturating_add(other.failed_tasks);
        self.tasks.extend(other.tasks);
    }

    /// Record one task's semantic outcome and update failure accounting under `require_complete`.
    #[cfg(test)]
    pub(crate) fn record_outcome(
        &mut self,
        task_id: TaskId,
        name: impl Into<String>,
        outcome: TaskOutcome,
        require_complete: bool,
    ) {
        let name = name.into();
        let signal = DependencySignal::from_outcome(&name, outcome);
        self.record_entry(task_id, outcome, signal, require_complete);
    }

    fn record_completion(
        &mut self,
        task: &RegisteredTask,
        execution: TaskExecution,
        signal: DependencySignal,
        require_complete: bool,
    ) {
        self.record_entry(task.task_id(), execution.outcome, signal, require_complete);
    }

    fn record_entry(
        &mut self,
        task_id: TaskId,
        outcome: TaskOutcome,
        signal: DependencySignal,
        require_complete: bool,
    ) {
        self.failed_tasks = self
            .failed_tasks
            .saturating_add(usize::from(outcome.is_failure(require_complete)));
        self.tasks.insert(task_id, TaskRecord { outcome, signal });
    }

    /// Look up an outcome recorded by this or an earlier phase.
    #[must_use]
    pub(crate) fn outcome(&self, task_id: &TaskId) -> Option<TaskOutcome> {
        self.tasks.get(task_id).map(|task| task.outcome)
    }

    fn signal(&self, task_id: &TaskId) -> Option<&DependencySignal> {
        self.tasks.get(task_id).map(|task| &task.signal)
    }
}

/// Validated inputs for executing one dependency-scheduled phase.
#[derive(Debug)]
pub(crate) struct ScheduledPhase<'a> {
    tasks: &'a [&'a RegisteredTask],
    graph: ResolvedTaskGraph,
    assessments: HashMap<TaskId, TaskAssessment>,
    seeded: HashMap<TaskId, TaskSeed>,
    prior: Option<&'a ExecutionSummary>,
}

impl<'a> ScheduledPhase<'a> {
    /// Validate that `graph` matches `tasks` and every seed targets a task in
    /// the phase.
    ///
    /// # Errors
    ///
    /// Returns an error if `graph` does not match `tasks` or if `seeded`
    /// contains a [`TaskId`] not present in `tasks`.
    pub(crate) fn new(
        tasks: &'a [&'a RegisteredTask],
        graph: ResolvedTaskGraph,
        assessments: HashMap<TaskId, TaskAssessment>,
        seeded: HashMap<TaskId, TaskSeed>,
        prior: Option<&'a ExecutionSummary>,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            graph.matches_tasks(tasks),
            "resolved task graph does not match scheduled phase tasks"
        );
        for task_id in seeded.keys() {
            anyhow::ensure!(
                graph.contains(task_id),
                "seeded task {} is not present in the scheduled phase",
                task_id.record_key()
            );
        }
        Ok(Self {
            tasks,
            graph,
            assessments,
            seeded,
            prior,
        })
    }
}

impl DependencySignal {
    fn blocked(task: impl Into<String>, outcome: BlockingOutcome) -> Self {
        Self::Blocked {
            task: task.into(),
            outcome,
        }
    }

    fn combine(self, other: Self) -> Self {
        match (self, other) {
            (
                Self::Blocked {
                    task: left_task,
                    outcome: left_outcome,
                },
                Self::Blocked {
                    task: right_task,
                    outcome: right_outcome,
                },
            ) => {
                let (outcome, task) = (left_outcome, left_task).max((right_outcome, right_task));
                Self::blocked(task, outcome)
            }
            (blocked @ Self::Blocked { .. }, _) | (_, blocked @ Self::Blocked { .. }) => blocked,
            (Self::Cancelled, _) | (_, Self::Cancelled) => Self::Cancelled,
            _ => Self::Satisfied,
        }
    }

    fn from_outcome(name: &str, outcome: TaskOutcome) -> Self {
        match outcome {
            TaskOutcome::Satisfied => Self::Satisfied,
            TaskOutcome::Unmet => Self::blocked(name, BlockingOutcome::Incomplete),
            TaskOutcome::Failed => Self::blocked(name, BlockingOutcome::Failed),
            TaskOutcome::Blocked => Self::blocked(name, BlockingOutcome::Blocked),
            TaskOutcome::Cancelled => Self::Cancelled,
        }
    }

    fn for_edge(self, blocks_on_failure: bool) -> Self {
        match self {
            Self::Blocked { .. } if !blocks_on_failure => Self::Satisfied,
            signal @ (Self::Satisfied | Self::Blocked { .. } | Self::Cancelled) => signal,
        }
    }

    fn reason(&self) -> Option<String> {
        match self {
            Self::Blocked { task, outcome } => {
                let state = match outcome {
                    BlockingOutcome::Blocked => "",
                    BlockingOutcome::Incomplete => "incomplete ",
                    BlockingOutcome::Failed => "failed ",
                };
                Some(format!("blocked by {state}dependency: {task}"))
            }
            Self::Satisfied | Self::Cancelled => None,
        }
    }
}

fn record_scheduler_skip(task: &RegisteredTask, log: &dyn Log, reason: &str, status: TaskStatus) {
    let span = tracing::info_span!("task", name = task.name());
    let _enter = span.enter();
    log.debug(reason);
    log.record_task(task_entry(
        task,
        status,
        Some(reason),
        ActionCounts::default(),
    ));
}

/// Execute a single task, catching any panic.
///
/// Returns the recorded task status. On panic the task is recorded as
/// [`TaskStatus::Failed`], any buffered output is flushed, and dependents are
/// blocked the same way they are for ordinary task failures.
fn run_task_buffered(
    task: &RegisteredTask,
    assessment: &TaskAssessment,
    ctx: &Context,
    log: &Arc<Logger>,
    notify_start: bool,
) -> TaskExecution {
    if notify_start {
        log.notify_task_start(task.name());
    }
    let buf = Arc::new(BufferedLog::new(Arc::clone(log)));
    let buffered_log: Arc<dyn Log> = Arc::<BufferedLog>::clone(&buf);
    let task_ctx = ctx.with_log(buffered_log);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine::task::execute_assessed(task, assessment, &task_ctx)
    }));

    let execution = match result {
        Ok(execution) => execution,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| format!("task panicked: {s}"))
                .or_else(|| {
                    payload
                        .downcast_ref::<String>()
                        .map(|s| format!("task panicked: {s}"))
                })
                .unwrap_or_else(|| "task panicked".to_string());
            buf.error(format!("{}: {msg}", task.name()));
            log.record_task(task_entry(
                task,
                TaskStatus::Failed,
                Some(&msg),
                ActionCounts::default(),
            ));
            TaskExecution {
                status: TaskStatus::Failed,
                outcome: TaskOutcome::Failed,
            }
        }
    };

    buf.flush_and_complete(task.log_key(), task.name());
    execution
}

/// Resolve one task against its dependency outcome, running it only when the
/// dependencies were satisfied, no seed was pre-determined, and the run has
/// not been cancelled.
///
/// Parallel runs announce task starts because output can interleave.
fn dispatch_task(
    task: &RegisteredTask,
    assessments: &HashMap<TaskId, TaskAssessment>,
    seeded: &HashMap<TaskId, TaskSeed>,
    ctx: &Context,
    log: &Arc<Logger>,
    dependencies: &DependencySignal,
    notify_start: bool,
) -> (DependencySignal, TaskExecution) {
    let skip_reason = match dependencies {
        DependencySignal::Blocked { .. } => dependencies
            .reason()
            .map(|reason| (reason, dependencies.clone())),
        DependencySignal::Cancelled => Some(("cancelled".to_string(), DependencySignal::Cancelled)),
        DependencySignal::Satisfied => None,
    };

    if let Some((reason, signal)) = skip_reason {
        let task_id = task.log_key();
        let (status, outcome) = if signal == DependencySignal::Cancelled {
            (TaskStatus::Interrupted, TaskOutcome::Cancelled)
        } else {
            (TaskStatus::Blocked, TaskOutcome::Blocked)
        };
        record_scheduler_skip(task, &**log, &reason, status);
        log.mark_task_completed(task_id);
        log.emit_task_result_and_redraw(task_id);
        return (signal, TaskExecution { status, outcome });
    }

    if let Some(seed) = seeded.get(&task.task_id()) {
        let execution = execute_seeded(task, seed, ctx.require_complete(), &**log);
        let task_id = task.log_key();
        log.mark_task_completed(task_id);
        log.emit_task_result_and_redraw(task_id);
        return (
            DependencySignal::from_outcome(task.name(), execution.outcome),
            execution,
        );
    }

    if ctx.is_cancelled() {
        let task_id = task.log_key();
        record_scheduler_skip(task, &**log, "cancelled", TaskStatus::Interrupted);
        log.mark_task_completed(task_id);
        log.emit_task_result_and_redraw(task_id);
        return (
            DependencySignal::Cancelled,
            TaskExecution {
                status: TaskStatus::Interrupted,
                outcome: TaskOutcome::Cancelled,
            },
        );
    }

    let execution = run_task_buffered(
        task,
        assessments
            .get(&task.task_id())
            .unwrap_or(&TaskAssessment::applicable()),
        ctx,
        log,
        notify_start,
    );
    (
        DependencySignal::from_outcome(task.name(), execution.outcome),
        execution,
    )
}

/// Run a validated phase with one worker in sequential mode and a bounded pool
/// in parallel mode. Task workers stay separate from Rayon's resource pool.
pub(crate) fn run_phase(
    phase: &ScheduledPhase<'_>,
    ctx: &Context,
    log: &Arc<Logger>,
) -> ExecutionSummary {
    let worker_limit = if ctx.parallel() {
        std::thread::available_parallelism().map_or(2, |cpus| cpus.get().max(2))
    } else {
        1
    };
    run_phase_with_limit(phase, ctx, log, worker_limit)
}

/// Return tasks in `tasks` that are already blocked or cancelled directly or
/// transitively by outcomes recorded in `prior`.
#[expect(
    clippy::indexing_slicing,
    reason = "graph indices refer to tasks validated against this graph"
)]
pub(crate) fn blocked_by_prior(
    tasks: &[&RegisteredTask],
    graph: &ResolvedTaskGraph,
    assessments: &HashMap<TaskId, TaskAssessment>,
    prior: Option<&ExecutionSummary>,
) -> HashSet<TaskId> {
    let Some(prior) = prior else {
        return HashSet::new();
    };
    let mut signals: Vec<DependencySignal> = vec![DependencySignal::Satisfied; tasks.len()];
    let mut blocked = HashSet::new();
    for idx in graph.execution_order() {
        let task = tasks[idx];
        let id = task.task_id();
        let mut signal = prior_dependency_signal(task, assessments.get(&id), Some(prior));
        for &dep_idx in graph.dependencies(idx) {
            let incoming = signals[dep_idx]
                .clone()
                .for_edge(graph.blocks_on_failure(idx, dep_idx));
            signal = signal.combine(incoming);
        }
        if signal != DependencySignal::Satisfied {
            blocked.insert(id);
        }
        signals[idx] = signal;
    }
    blocked
}

struct PendingTask {
    remaining_dependencies: usize,
    signal: DependencySignal,
}

#[expect(
    clippy::indexing_slicing,
    reason = "the resolved graph and scheduler queues share indices into the task slice"
)]
fn build_pending_tasks(
    phase: &ScheduledPhase<'_>,
    ctx: &Context,
    log: &Logger,
) -> (VecDeque<usize>, Vec<PendingTask>) {
    let mut ready = VecDeque::new();
    let pending = phase
        .tasks
        .iter()
        .enumerate()
        .map(|(idx, task)| {
            let dependencies = phase.graph.dependencies(idx);
            if dependencies.is_empty() {
                ready.push_back(idx);
            }
            if ctx.parallel()
                && let Some(diag) = log.run_log()
            {
                let message = if dependencies.is_empty() {
                    "no deps, ready".to_owned()
                } else {
                    let names: Vec<_> = dependencies
                        .iter()
                        .map(|&dep| phase.tasks[dep].name())
                        .collect();
                    format!("waiting for: {}", names.join(", "))
                };
                diag.emit_task(LogEvent::TaskWait, task.log_key(), &message);
            }
            PendingTask {
                remaining_dependencies: dependencies.len(),
                signal: prior_dependency_signal(
                    task,
                    phase.assessments.get(&task.task_id()),
                    phase.prior,
                ),
            }
        })
        .collect();
    (ready, pending)
}

#[expect(
    clippy::expect_used,
    reason = "scoped workers report every dispatched task, including unwinds"
)]
#[expect(
    clippy::indexing_slicing,
    reason = "the resolved graph and scheduler queues share indices into the task slice"
)]
fn run_phase_with_limit(
    phase: &ScheduledPhase<'_>,
    ctx: &Context,
    log: &Arc<Logger>,
    worker_limit: usize,
) -> ExecutionSummary {
    let tasks = phase.tasks;
    let graph = &phase.graph;
    let assessments = &phase.assessments;
    let seeded = &phase.seeded;
    let (mut ready, mut pending) = build_pending_tasks(phase, ctx, log);

    let worker_count = worker_limit.min(tasks.len());
    let mut summary = ExecutionSummary::default();
    std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(worker_count);
        let (done, completed) = mpsc::channel();
        for worker in 0..worker_count {
            let (jobs, queue) = mpsc::channel::<(usize, DependencySignal)>();
            workers.push(jobs);
            let done = done.clone();
            scope.spawn(move || {
                for (idx, signal) in queue {
                    let task = tasks[idx];
                    // Report even a panic outside the task body's own panic handler,
                    // so the coordinator never waits for work the worker abandoned.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        logging::set_log_thread_name(task.log_key());
                        dispatch_task(task, assessments, seeded, ctx, log, &signal, ctx.parallel())
                    }));
                    if done.send((worker, idx, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done);

        let mut idle: Vec<_> = (0..worker_count).collect();
        for _ in tasks {
            // An idle slot represents a worker with no queued or running task.
            let dispatch_count = ready.len().min(idle.len());
            for worker in idle.drain(..dispatch_count) {
                let idx = ready.pop_front().expect("ready task was counted");
                let signal =
                    std::mem::replace(&mut pending[idx].signal, DependencySignal::Satisfied);
                workers[worker]
                    .send((idx, signal))
                    .expect("idle task worker is running");
            }

            assert_ne!(
                idle.len(),
                worker_count,
                "a resolved graph must have runnable work"
            );
            let (worker, idx, result) = completed
                .recv()
                .expect("dispatched task must report completion");
            idle.push(worker);
            let (signal, execution) =
                result.unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            summary.record_completion(
                tasks[idx],
                execution,
                signal.clone(),
                ctx.require_complete(),
            );
            for &dependent in graph.dependents(idx) {
                let state = &mut pending[dependent];
                let incoming = signal
                    .clone()
                    .for_edge(graph.blocks_on_failure(dependent, idx));
                let previous = std::mem::replace(&mut state.signal, DependencySignal::Satisfied);
                state.signal = previous.combine(incoming);
                state.remaining_dependencies -= 1;
                if state.remaining_dependencies == 0 {
                    ready.push_back(dependent);
                }
            }
        }
    });
    summary
}

fn prior_dependency_signal(
    task: &RegisteredTask,
    assessment: Option<&TaskAssessment>,
    prior: Option<&ExecutionSummary>,
) -> DependencySignal {
    let Some(prior) = prior else {
        return DependencySignal::Satisfied;
    };
    task.dependencies()
        .iter()
        .map(|dependency| (dependency, true))
        .chain(active_ordering_dependencies(task, assessment).map(|dependency| (dependency, false)))
        .filter_map(|(dependency, blocks_on_failure)| {
            prior
                .signal(dependency)
                .map(|signal| signal.clone().for_edge(blocks_on_failure))
        })
        .fold(DependencySignal::Satisfied, DependencySignal::combine)
}

#[cfg(test)]
#[path = "tests/scheduler/mod.rs"]
mod tests;
