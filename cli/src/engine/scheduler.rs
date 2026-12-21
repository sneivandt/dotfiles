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

// max() retains the strongest cause regardless of completion order.
// Equal blocking outcomes break ties by task name.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
enum DependencySignal {
    #[default]
    Satisfied,
    Cancelled,
    Blocked {
        outcome: BlockingOutcome,
        task: String,
    },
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
        self.record_entry(
            task_id,
            TaskRecord::new(&name.into(), outcome),
            require_complete,
        );
    }

    fn record_entry(&mut self, task_id: TaskId, record: TaskRecord, require_complete: bool) {
        self.failed_tasks = self
            .failed_tasks
            .saturating_add(usize::from(record.outcome.is_failure(require_complete)));
        self.tasks.insert(task_id, record);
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

    fn for_edge(&self, blocks_on_failure: bool) -> Self {
        match self {
            Self::Blocked { .. } if !blocks_on_failure => Self::Satisfied,
            Self::Satisfied | Self::Blocked { .. } | Self::Cancelled => self.clone(),
        }
    }
}

impl TaskRecord {
    fn new(name: &str, outcome: TaskOutcome) -> Self {
        use DependencySignal as Signal;
        let signal = match outcome {
            TaskOutcome::Satisfied => Signal::Satisfied,
            TaskOutcome::Unmet => Signal::blocked(name, BlockingOutcome::Incomplete),
            TaskOutcome::Failed => Signal::blocked(name, BlockingOutcome::Failed),
            TaskOutcome::Blocked => Signal::blocked(name, BlockingOutcome::Blocked),
            TaskOutcome::Cancelled => Signal::Cancelled,
        };
        Self { outcome, signal }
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
    let task_ctx = ctx.with_log(buf.clone());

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
            TaskExecution::FAILED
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
    signal: DependencySignal,
) -> TaskRecord {
    let id = task.task_id();
    let record = match (&signal, seeded.get(&id)) {
        (
            DependencySignal::Blocked {
                task: cause,
                outcome,
            },
            _,
        ) => {
            let state = match outcome {
                BlockingOutcome::Blocked => "",
                BlockingOutcome::Incomplete => "incomplete ",
                BlockingOutcome::Failed => "failed ",
            };
            let reason = format!("blocked by {state}dependency: {cause}");
            record_scheduler_skip(task, &**log, &reason, TaskStatus::Blocked);
            TaskRecord {
                outcome: TaskOutcome::Blocked,
                signal,
            }
        }
        (DependencySignal::Satisfied, Some(seed)) => {
            let execution = execute_seeded(task, seed, ctx.require_complete(), &**log);
            TaskRecord::new(task.name(), execution.outcome)
        }
        (DependencySignal::Satisfied, None) if !ctx.is_cancelled() => {
            let execution = run_task_buffered(
                task,
                assessments
                    .get(&id)
                    .unwrap_or(&TaskAssessment::applicable()),
                ctx,
                log,
                ctx.parallel(),
            );
            // Buffered output completes the task while holding the console lock.
            return TaskRecord::new(task.name(), execution.outcome);
        }
        (DependencySignal::Cancelled, _) | (DependencySignal::Satisfied, None) => {
            record_scheduler_skip(task, &**log, "cancelled", TaskStatus::Interrupted);
            TaskRecord::new(task.name(), TaskOutcome::Cancelled)
        }
    };
    log.mark_task_completed(task.log_key());
    log.emit_task_result_and_redraw(task.log_key());
    record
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
            let incoming = signals[dep_idx].for_edge(graph.blocks_on_failure(idx, dep_idx));
            signal = signal.max(incoming);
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
                        dispatch_task(task, assessments, seeded, ctx, log, signal)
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
                let signal = std::mem::take(&mut pending[idx].signal);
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
            let record = result.unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            for &dependent in graph.dependents(idx) {
                let state = &mut pending[dependent];
                let incoming = record
                    .signal
                    .for_edge(graph.blocks_on_failure(dependent, idx));
                state.signal = std::mem::take(&mut state.signal).max(incoming);
                state.remaining_dependencies -= 1;
                if state.remaining_dependencies == 0 {
                    ready.push_back(dependent);
                }
            }
            summary.record_entry(tasks[idx].task_id(), record, ctx.require_complete());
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
                .map(|signal| signal.for_edge(blocks_on_failure))
        })
        .max()
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/scheduler/mod.rs"]
mod tests;
