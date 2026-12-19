//! Task execution engine: applicability evaluation and outcome recording.
//!
//! This module is the runner that the orchestration layer drives.  Given a
//! [`Task`] trait object it decides applicability, runs the task,
//! and records the outcome into the logger.

use crate::engine::batch::is_interrupted;
use crate::engine::{BatchCompletion, BatchReport, Context, TaskResult, TaskStats};
use crate::infra::exec::ExecError;
use crate::infra::logging::{ActionCounts, LogEvent, TaskEntry, TaskStatus, log_task_context};

use super::{RegisteredTask, Task, TaskAssessment, assess_task};
use crate::infra::logging::OutputExt as _;

/// Dependency meaning of a task's recorded result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskOutcome {
    Satisfied,
    Unmet,
    Failed,
    Blocked,
    Cancelled,
}

impl TaskOutcome {
    /// Whether this task outcome counts as a run failure under `require_complete`.
    #[must_use]
    pub(crate) const fn is_failure(self, require_complete: bool) -> bool {
        matches!(self, Self::Failed) || (require_complete && matches!(self, Self::Unmet))
    }
}

/// Pre-execution outcome decided before the scheduler dispatches a task.
///
/// Seeds model elevation and delegation outcomes semantically so inconsistent
/// `(TaskStatus, TaskOutcome)` combinations are unrepresentable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TaskSeed {
    /// The task already ran in a delegated elevated session; dependents may run.
    Delegated {
        /// Human-readable message recorded in the parent run summary.
        reason: String,
    },
    /// The task could not run because a prerequisite condition (such as
    /// elevation) was unavailable; classifies identically to [`TaskResult::Unmet`].
    Unmet {
        /// Explanation recorded for the skipped or failed task.
        reason: String,
    },
    /// The task failed before normal dispatch (for example, an elevated child
    /// exited unsuccessfully).
    Failed {
        /// Failure explanation recorded for the task.
        reason: String,
    },
    /// The task was cancelled before normal dispatch.
    Cancelled {
        /// Cancellation message recorded for the task.
        reason: String,
    },
}

impl TaskSeed {
    /// Classify a seeded outcome into presentation status, dependency outcome,
    /// and action counts under `require_complete`.
    #[must_use]
    pub(crate) fn classify(&self, require_complete: bool) -> ClassifiedResult {
        match self {
            Self::Delegated { .. } => ClassifiedResult {
                execution: TaskExecution::new(TaskStatus::Skipped, TaskOutcome::Satisfied),
                actions: ActionCounts::default(),
            },
            Self::Unmet { .. } => ClassifiedResult {
                execution: TaskExecution::unmet(require_complete),
                actions: ActionCounts {
                    unmet: 1,
                    ..ActionCounts::default()
                },
            },
            Self::Failed { .. } => ClassifiedResult {
                execution: TaskExecution::new(TaskStatus::Failed, TaskOutcome::Failed),
                actions: ActionCounts {
                    failed: 1,
                    ..ActionCounts::default()
                },
            },
            Self::Cancelled { .. } => ClassifiedResult {
                execution: TaskExecution::new(TaskStatus::Interrupted, TaskOutcome::Cancelled),
                actions: ActionCounts::default(),
            },
        }
    }

    /// Human-readable reason recorded with the seeded task entry.
    #[must_use]
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::Delegated { reason }
            | Self::Unmet { reason }
            | Self::Failed { reason }
            | Self::Cancelled { reason } => reason,
        }
    }
}

/// Record a pre-determined task outcome in `log`, matching [`execute_assessed`]
/// classification and logging semantics without invoking [`Task::run`].
pub(crate) fn execute_seeded(
    task: &RegisteredTask,
    seed: &TaskSeed,
    require_complete: bool,
    log: &dyn crate::infra::logging::Log,
) -> TaskExecution {
    let span = tracing::info_span!("task", name = task.name());
    let _enter = span.enter();
    let _diag_context = log_task_context(task.log_key());
    let classified = seed.classify(require_complete);
    let reason = seed.reason();
    log.debug(reason);
    log.record_task(task_entry(
        task,
        classified.execution.status,
        Some(reason),
        classified.actions,
    ));
    classified.execution
}

/// Recorded presentation status plus dependency semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskExecution {
    pub(crate) status: TaskStatus,
    pub(crate) outcome: TaskOutcome,
}

impl TaskExecution {
    const fn new(status: TaskStatus, outcome: TaskOutcome) -> Self {
        Self { status, outcome }
    }

    const fn unmet(require_complete: bool) -> Self {
        let status = if require_complete {
            TaskStatus::Failed
        } else {
            TaskStatus::Skipped
        };
        Self::new(status, TaskOutcome::Unmet)
    }
}

/// Execute a task, recording the result in the logger.
///
/// Each task invocation is wrapped in a [`tracing::info_span`] so that
/// the log file and diagnostic output include structured context about
/// which task produced each message.
///
/// A typed executor cancellation error is recorded as [`TaskStatus::Interrupted`]
/// with an "interrupted" message. Other failures remain failures even if the
/// global cancellation token was requested independently.
///
/// Each executed task records its measured duration once. Parallel interleaving
/// makes subtracting timestamps from unrelated log entries unreliable.
pub fn execute(task: &dyn Task, ctx: &Context) -> TaskStatus {
    let assessment = assess_task(task, ctx);
    let task_id = task.log_key();
    execute_task_assessed(task, &task_id, &assessment, ctx).status
}

/// Execute a registered task using the assessment precomputed by the coordinator.
pub(crate) fn execute_assessed(
    task: &RegisteredTask,
    assessment: &TaskAssessment,
    ctx: &Context,
) -> TaskExecution {
    execute_task_assessed(task.task(), task.log_key(), assessment, ctx)
}

fn execute_task_assessed(
    task: &dyn Task,
    task_id: &str,
    assessment: &TaskAssessment,
    ctx: &Context,
) -> TaskExecution {
    let meta = task.meta();
    let span = tracing::info_span!("task", name = meta.name);
    let _enter = span.enter();
    let recording = TaskRecording { task, task_id, ctx };
    let _diag_context = log_task_context(recording.task_id);
    if !assessment.is_applicable() {
        recording.record(
            TaskStatus::NotApplicable,
            assessment.not_applicable_reason(),
            ActionCounts::default(),
            false,
        );
        return TaskExecution::new(TaskStatus::NotApplicable, TaskOutcome::Satisfied);
    }

    ctx.log()
        .record_task_start(recording.task_id, meta.selector(), meta.name);
    let started = std::time::Instant::now();
    let execution = recording.record_run_outcome();
    let elapsed = started.elapsed();
    ctx.log().record_task_duration(recording.task_id, elapsed);
    execution
}

/// Build a task result with the registered task's identity and presentation metadata.
pub(crate) fn task_entry(
    task: &RegisteredTask,
    status: TaskStatus,
    message: Option<&str>,
    actions: ActionCounts,
) -> TaskEntry {
    task_entry_for(task.task(), task.log_key(), status, message, actions)
}

fn task_entry_for(
    task: &dyn Task,
    task_id: &str,
    status: TaskStatus,
    message: Option<&str>,
    actions: ActionCounts,
) -> TaskEntry {
    let meta = task.meta();
    TaskEntry::new(
        task_id,
        meta.name,
        status,
        message,
        actions,
        meta.visibility,
    )
    .with_selector(meta.selector())
    .with_result_display(meta.result_display)
}

/// Identity and output context shared by every outcome of one task invocation.
struct TaskRecording<'a> {
    task: &'a dyn Task,
    task_id: &'a str,
    ctx: &'a Context,
}

impl TaskRecording<'_> {
    /// Record a task outcome with the task's own visibility, returning the status.
    fn record(
        &self,
        status: TaskStatus,
        message: Option<&str>,
        actions: ActionCounts,
        message_is_summary: bool,
    ) -> TaskStatus {
        self.ctx.log().record_task(
            task_entry_for(self.task, self.task_id, status, message, actions)
                .with_summary_message(message_is_summary),
        );
        status
    }

    /// Downgrade a cancellation-induced failure to [`TaskStatus::Interrupted`].
    ///
    /// Ctrl-C aborts in-flight work, so the resulting errors are signal artefacts
    /// rather than real failures and must not be counted as such in the summary.
    fn record_interrupted(&self, detail: &str, actions: ActionCounts) -> TaskStatus {
        self.ctx.log().warn(format!("interrupted: {detail}"));
        self.record(TaskStatus::Interrupted, Some("interrupted"), actions, false)
    }

    /// Run a task and record its already-classified outcome.
    ///
    /// Typed executor cancellation remains interrupted; unrelated failures retain
    /// their failure semantics even when cancellation was requested independently.
    fn record_run_outcome(&self) -> TaskExecution {
        let result = (|| {
            let claims = self.task.access_claims(self.ctx);
            let scoped = if claims.is_empty() {
                None
            } else {
                Some(self.ctx.scoped_access(claims)?)
            };
            let run_ctx = scoped.as_ref().map_or(self.ctx, |(ctx, _)| ctx);
            self.task.run(run_ctx)
        })();
        match result {
            Ok(result) => {
                let classified =
                    classify_result(&result, self.ctx.dry_run(), self.ctx.require_complete());
                let rec = |message: Option<&str>| {
                    self.record(
                        classified.execution.status,
                        message,
                        classified.actions,
                        false,
                    )
                };
                match &result {
                    TaskResult::Ok | TaskResult::DryRun | TaskResult::CheckPassed => {
                        rec(None);
                    }
                    TaskResult::NotApplicable(reason) => {
                        rec(Some(reason));
                    }
                    TaskResult::Skipped { reason }
                    | TaskResult::Unmet { reason }
                    | TaskResult::Failed(reason) => {
                        if classified.execution.status == TaskStatus::Failed {
                            self.ctx.log().warn(format!("failed: {reason}"));
                        }
                        rec(Some(reason));
                    }
                    TaskResult::Batch(stats) => {
                        self.record_batch_outcome(stats, classified);
                    }
                }
                classified.execution
            }
            Err(e) => {
                if let Some(report) = e.downcast_ref::<BatchReport>() {
                    return self.record_stopped_batch(&e, report);
                }
                if is_interrupted(&e) {
                    return TaskExecution::new(
                        self.record_interrupted(self.task.meta().name, ActionCounts::default()),
                        TaskOutcome::Cancelled,
                    );
                }
                let message = format!("{e:#}");
                self.ctx
                    .log()
                    .run_task_event(LogEvent::Debug, self.task_id, &message);
                let summary = concise_failure(&e);
                self.ctx.log().error(&summary);
                let status = self.record(
                    TaskStatus::Failed,
                    Some(&summary),
                    ActionCounts::default(),
                    false,
                );
                TaskExecution::new(status, TaskOutcome::Failed)
            }
        }
    }

    fn record_stopped_batch(&self, error: &anyhow::Error, report: &BatchReport) -> TaskExecution {
        let failed = report.completion() == BatchCompletion::Failed;
        let status = if failed {
            TaskStatus::Failed
        } else {
            TaskStatus::Interrupted
        };
        let mut actions = batch_actions(report.stats(), self.ctx.dry_run());
        actions.interrupted = report.interrupted_count();
        actions.not_attempted = report.not_attempted_count();
        let summary = report.summary(self.ctx.dry_run());
        let message = if failed {
            format!("{summary}; {}", concise_failure(error))
        } else {
            format!("interrupted: {summary}")
        };
        self.ctx.log().run_task_event(
            LogEvent::Debug,
            self.task_id,
            &format!("{message}\n{error:#}"),
        );
        self.ctx.log().warn(&message);
        TaskExecution::new(
            self.record(status, Some(&message), actions, false),
            if failed {
                TaskOutcome::Failed
            } else {
                TaskOutcome::Cancelled
            },
        )
    }

    fn record_batch_outcome(&self, stats: &TaskStats, classified: ClassifiedResult) {
        let message = stats
            .message()
            .map_or_else(|| stats.summary(self.ctx.dry_run()), str::to_string);
        let display_status = classified.execution.status;
        if display_status == TaskStatus::Failed {
            self.ctx.log().warn(format!("failed: {message}"));
        } else if stats.message().is_none() {
            self.ctx.log().summary(&message);
        } else {
            self.ctx.log().info(&message);
        }
        let recorded_message = batch_reason(stats, display_status, &message);
        self.record(
            display_status,
            recorded_message.as_deref(),
            classified.actions,
            stats.message().is_none()
                && matches!(display_status, TaskStatus::Changed | TaskStatus::Failed),
        );
    }
}

/// Presentation and dependency decisions computed before recording a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClassifiedResult {
    pub(crate) execution: TaskExecution,
    pub(crate) actions: ActionCounts,
}

/// Classify completed task results without logging or inspecting process state.
fn classify_result(result: &TaskResult, dry_run: bool, require_complete: bool) -> ClassifiedResult {
    let execution = match result {
        TaskResult::Ok => TaskExecution::new(TaskStatus::Ok, TaskOutcome::Satisfied),
        TaskResult::DryRun => TaskExecution::new(TaskStatus::DryRun, TaskOutcome::Satisfied),
        TaskResult::CheckPassed => TaskExecution::new(TaskStatus::Passed, TaskOutcome::Satisfied),
        TaskResult::NotApplicable(_) => {
            TaskExecution::new(TaskStatus::NotApplicable, TaskOutcome::Satisfied)
        }
        TaskResult::Skipped { .. } => {
            TaskExecution::new(TaskStatus::Skipped, TaskOutcome::Satisfied)
        }
        TaskResult::Unmet { .. } => TaskExecution::unmet(require_complete),
        TaskResult::Failed(_) => TaskExecution::new(TaskStatus::Failed, TaskOutcome::Failed),
        TaskResult::Batch(stats) => {
            if stats.failed_count() > 0 {
                TaskExecution::new(TaskStatus::Failed, TaskOutcome::Failed)
            } else if stats.unmet_count() > 0 {
                TaskExecution::unmet(require_complete)
            } else {
                let display_status = if stats.changed_count() > 0 {
                    if dry_run {
                        TaskStatus::DryRun
                    } else {
                        TaskStatus::Changed
                    }
                } else if stats.skipped_count() > 0 {
                    TaskStatus::Skipped
                } else {
                    TaskStatus::Ok
                };
                TaskExecution::new(display_status, TaskOutcome::Satisfied)
            }
        }
    };
    let actions = match result {
        TaskResult::Batch(batch) => batch_actions(batch, dry_run),
        TaskResult::Unmet { .. } => ActionCounts {
            unmet: 1,
            ..ActionCounts::default()
        },
        TaskResult::Failed(_) => ActionCounts {
            failed: 1,
            ..ActionCounts::default()
        },
        TaskResult::Ok
        | TaskResult::DryRun
        | TaskResult::CheckPassed
        | TaskResult::NotApplicable(_)
        | TaskResult::Skipped { .. } => ActionCounts::default(),
    };
    ClassifiedResult { execution, actions }
}

/// Keep the task context and first useful child diagnostic on the console.
/// The full chain has already been persisted by the caller.
pub(crate) fn concise_failure(error: &anyhow::Error) -> String {
    let mut context = Vec::new();
    concise_failure_into(error, &mut context);
    if context.is_empty() {
        format!("{error:#}")
    } else {
        context.join(": ")
    }
}

fn concise_failure_into(error: &anyhow::Error, context: &mut Vec<String>) {
    use crate::engine::resource::ResourceError;

    let has_batch_report = error.downcast_ref::<BatchReport>().is_some();
    for cause in error.chain() {
        if cause.downcast_ref::<BatchReport>().is_some()
            || (has_batch_report && cause.to_string() == BatchReport::DISPLAY)
        {
            continue;
        }
        if let Some(exec) = cause.downcast_ref::<ExecError>() {
            context.push(exec.concise_message());
            return;
        }
        if let Some(resource) = cause.downcast_ref::<ResourceError>() {
            match resource {
                ResourceError::Exec { source } => context.push(source.concise_message()),
                ResourceError::Io { source } => context.push(format!("I/O error: {source}")),
                ResourceError::Other { source } => concise_failure_into(source, context),
                ResourceError::CommandFailed { .. }
                | ResourceError::PermissionDenied { .. }
                | ResourceError::ConflictingState { .. }
                | ResourceError::NotSupported { .. } => context.push(resource.to_string()),
            }
            return;
        }
        context.push(cause.to_string());
    }
}

fn batch_actions(stats: &TaskStats, dry_run: bool) -> ActionCounts {
    ActionCounts {
        applied: if dry_run { 0 } else { stats.changed_count() },
        planned: if dry_run { stats.changed_count() } else { 0 },
        skipped: stats.skipped_count(),
        unmet: stats.unmet_count(),
        failed: stats.failed_count(),
        ..ActionCounts::default()
    }
}

/// The reason shown on a batch task's status row.
///
/// A skipped batch always states why it did nothing: the aggregate counters are
/// the only reason available once per-item detail has been filtered out, and a
/// bare `SKIPPED` row is the outcome users most often have to ask about.
fn batch_reason(stats: &TaskStats, outcome: TaskStatus, message: &str) -> Option<String> {
    if let Some(custom) = stats.message() {
        return Some(custom.to_string());
    }
    match outcome {
        TaskStatus::Changed | TaskStatus::Failed => Some(message.to_string()),
        TaskStatus::Skipped => {
            if stats.unmet_count() > 0 {
                Some(message.to_string())
            } else {
                Some(format!(
                    "{} {} skipped",
                    stats.skipped_count(),
                    if stats.skipped_count() == 1 {
                        "item"
                    } else {
                        "items"
                    }
                ))
            }
        }
        TaskStatus::Ok
        | TaskStatus::Passed
        | TaskStatus::DryRun
        | TaskStatus::NotApplicable
        | TaskStatus::Blocked
        | TaskStatus::Interrupted => None,
    }
}

#[cfg(test)]
mod classification_tests {
    use super::*;

    #[test]
    fn task_outcome_policy_methods_cover_all_variants() {
        for (outcome, local_fail, strict_fail) in [
            (TaskOutcome::Satisfied, false, false),
            (TaskOutcome::Unmet, false, true),
            (TaskOutcome::Failed, true, true),
            (TaskOutcome::Blocked, false, false),
            (TaskOutcome::Cancelled, false, false),
        ] {
            assert_eq!(outcome.is_failure(false), local_fail, "{outcome:?} local");
            assert_eq!(outcome.is_failure(true), strict_fail, "{outcome:?} strict");
        }
    }

    #[test]
    fn seed_classification_matches_task_result_policy() {
        for (label, seed, require_complete, status, outcome, actions) in [
            (
                "delegated local",
                TaskSeed::Delegated {
                    reason: "ran in elevated session".into(),
                },
                false,
                TaskStatus::Skipped,
                TaskOutcome::Satisfied,
                ActionCounts::default(),
            ),
            (
                "delegated strict",
                TaskSeed::Delegated {
                    reason: "ran in elevated session".into(),
                },
                true,
                TaskStatus::Skipped,
                TaskOutcome::Satisfied,
                ActionCounts::default(),
            ),
            (
                "unmet local",
                TaskSeed::Unmet {
                    reason: "unavailable".into(),
                },
                false,
                TaskStatus::Skipped,
                TaskOutcome::Unmet,
                ActionCounts {
                    unmet: 1,
                    ..ActionCounts::default()
                },
            ),
            (
                "unmet strict",
                TaskSeed::Unmet {
                    reason: "unavailable".into(),
                },
                true,
                TaskStatus::Failed,
                TaskOutcome::Unmet,
                ActionCounts {
                    unmet: 1,
                    ..ActionCounts::default()
                },
            ),
            (
                "failed",
                TaskSeed::Failed {
                    reason: "elevated step failed".into(),
                },
                false,
                TaskStatus::Failed,
                TaskOutcome::Failed,
                ActionCounts {
                    failed: 1,
                    ..ActionCounts::default()
                },
            ),
            (
                "cancelled",
                TaskSeed::Cancelled {
                    reason: "cancelled".into(),
                },
                true,
                TaskStatus::Interrupted,
                TaskOutcome::Cancelled,
                ActionCounts::default(),
            ),
        ] {
            let classified = seed.classify(require_complete);
            assert_eq!(classified.execution.status, status, "{label}");
            assert_eq!(classified.execution.outcome, outcome, "{label}");
            assert_eq!(classified.actions, actions, "{label}");
        }
    }

    #[test]
    fn classification_preserves_completion_policy() {
        let cases = [
            (
                "ok",
                TaskResult::Ok,
                false,
                false,
                TaskStatus::Ok,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "unquantified preview",
                TaskResult::DryRun,
                false,
                false,
                TaskStatus::DryRun,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "check",
                TaskResult::CheckPassed,
                false,
                true,
                TaskStatus::Passed,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "not applicable",
                TaskResult::NotApplicable("empty".into()),
                false,
                true,
                TaskStatus::NotApplicable,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "benign strict skip",
                TaskResult::skipped("optional"),
                false,
                true,
                TaskStatus::Skipped,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "unmet skip",
                TaskResult::unmet("unavailable"),
                false,
                false,
                TaskStatus::Skipped,
                TaskOutcome::Unmet,
                (0, 0, 0, 1, 0),
            ),
            (
                "strict unmet preview",
                TaskResult::unmet("unavailable"),
                true,
                true,
                TaskStatus::Failed,
                TaskOutcome::Unmet,
                (0, 0, 0, 1, 0),
            ),
            (
                "failure",
                TaskResult::Failed("failed".into()),
                true,
                false,
                TaskStatus::Failed,
                TaskOutcome::Failed,
                (0, 0, 0, 0, 1),
            ),
        ];
        assert_cases(cases);
    }

    #[test]
    fn satisfied_batches_classify_changes_before_skips() {
        let cases = [
            (
                "empty batch",
                TaskStats::new().finish(),
                false,
                true,
                TaskStatus::Ok,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "current batch",
                TaskStats::new().with_already_ok(3).finish(),
                true,
                true,
                TaskStatus::Ok,
                TaskOutcome::Satisfied,
                (0, 0, 0, 0, 0),
            ),
            (
                "skipped batch",
                TaskStats::new().with_skipped(2).finish(),
                false,
                true,
                TaskStatus::Skipped,
                TaskOutcome::Satisfied,
                (0, 0, 2, 0, 0),
            ),
            (
                "changes precede skips",
                TaskStats::new()
                    .with_changed(3)
                    .with_already_ok(1)
                    .with_skipped(2)
                    .finish(),
                false,
                true,
                TaskStatus::Changed,
                TaskOutcome::Satisfied,
                (3, 0, 2, 0, 0),
            ),
            (
                "planned changes",
                TaskStats::new()
                    .with_changed(3)
                    .with_already_ok(1)
                    .with_skipped(2)
                    .finish(),
                true,
                true,
                TaskStatus::DryRun,
                TaskOutcome::Satisfied,
                (0, 3, 2, 0, 0),
            ),
        ];
        assert_cases(cases);
    }

    #[test]
    fn incomplete_batches_classify_failures_before_unmet_and_changes() {
        let cases = [
            (
                "unmet with applied changes locally",
                TaskStats::new()
                    .with_changed(2)
                    .with_already_ok(1)
                    .with_unmet(1)
                    .finish(),
                false,
                false,
                TaskStatus::Skipped,
                TaskOutcome::Unmet,
                (2, 0, 0, 1, 0),
            ),
            (
                "unmet with applied changes under require_complete",
                TaskStats::new()
                    .with_changed(2)
                    .with_already_ok(1)
                    .with_unmet(1)
                    .finish(),
                false,
                true,
                TaskStatus::Failed,
                TaskOutcome::Unmet,
                (2, 0, 0, 1, 0),
            ),
            (
                "unmet with planned preview changes",
                TaskStats::new()
                    .with_changed(2)
                    .with_skipped(1)
                    .with_unmet(3)
                    .finish(),
                true,
                false,
                TaskStatus::Skipped,
                TaskOutcome::Unmet,
                (0, 2, 1, 3, 0),
            ),
            (
                "failure precedes unmet and changes",
                TaskStats::new()
                    .with_changed(3)
                    .with_already_ok(1)
                    .with_skipped(2)
                    .with_failed(1)
                    .with_unmet(2)
                    .finish(),
                false,
                false,
                TaskStatus::Failed,
                TaskOutcome::Failed,
                (3, 0, 2, 2, 1),
            ),
            (
                "failure precedes preview",
                TaskStats::new()
                    .with_changed(3)
                    .with_already_ok(1)
                    .with_skipped(2)
                    .with_failed(1)
                    .finish(),
                true,
                true,
                TaskStatus::Failed,
                TaskOutcome::Failed,
                (0, 3, 2, 0, 1),
            ),
        ];
        assert_cases(cases);
    }

    type Case = (
        &'static str,
        TaskResult,
        bool,
        bool,
        TaskStatus,
        TaskOutcome,
        (u32, u32, u32, u32, u32),
    );

    fn assert_cases<const N: usize>(cases: [Case; N]) {
        for (case, result, dry_run, strict, display_status, outcome, counters) in cases {
            let classified = classify_result(&result, dry_run, strict);
            assert_eq!(
                classified.execution,
                TaskExecution::new(display_status, outcome),
                "{case}"
            );
            assert_eq!(
                classified.actions,
                ActionCounts {
                    applied: counters.0,
                    planned: counters.1,
                    skipped: counters.2,
                    unmet: counters.3,
                    failed: counters.4,
                    ..ActionCounts::default()
                },
                "{case}"
            );
        }
    }
}
