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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskSeed {
    /// The task already ran in a delegated elevated session; dependents may run.
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "Windows delegation only")
    )]
    Delegated,
    /// The task could not run because a prerequisite condition (such as
    /// elevation) was unavailable; classifies identically to [`TaskResult::Unmet`].
    Unmet(&'static str),
    /// The task failed before normal dispatch (for example, an elevated child
    /// exited unsuccessfully).
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "Windows delegation only")
    )]
    Failed(&'static str),
    /// The task was cancelled before normal dispatch.
    Cancelled,
}

impl TaskSeed {
    /// Classify a seeded outcome into presentation status, dependency outcome,
    /// and action counts under `require_complete`.
    #[must_use]
    fn classify(self, require_complete: bool) -> TaskExecution {
        match self {
            Self::Delegated => TaskExecution::satisfied(TaskStatus::Skipped),
            Self::Unmet(_) => TaskExecution::unmet(require_complete),
            Self::Failed(_) => TaskExecution::failed(),
            Self::Cancelled => {
                TaskExecution::stopped(BatchCompletion::Interrupted, ActionCounts::default())
            }
        }
    }

    /// Human-readable reason recorded with the seeded task entry.
    #[must_use]
    pub(crate) const fn reason(self) -> &'static str {
        match self {
            Self::Delegated => "ran in elevated session",
            Self::Cancelled => "cancelled",
            Self::Unmet(reason) | Self::Failed(reason) => reason,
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
    let execution = seed.classify(require_complete);
    let reason = seed.reason();
    log.debug(reason);
    log.record_task(task_entry(
        task,
        execution.status,
        Some(reason),
        execution.actions,
    ));
    execution
}

/// One decision for the task row, dependency propagation and action totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskExecution {
    pub(crate) status: TaskStatus,
    pub(crate) outcome: TaskOutcome,
    actions: ActionCounts,
}

impl TaskExecution {
    fn satisfied(status: TaskStatus) -> Self {
        Self {
            status,
            outcome: TaskOutcome::Satisfied,
            actions: ActionCounts::default(),
        }
    }

    fn unmet(require_complete: bool) -> Self {
        Self {
            status: if require_complete {
                TaskStatus::Failed
            } else {
                TaskStatus::Skipped
            },
            outcome: TaskOutcome::Unmet,
            actions: ActionCounts {
                unmet: 1,
                ..ActionCounts::default()
            },
        }
    }

    fn failed() -> Self {
        Self::stopped(
            BatchCompletion::Failed,
            ActionCounts {
                failed: 1,
                ..ActionCounts::default()
            },
        )
    }

    fn stopped(completion: BatchCompletion, actions: ActionCounts) -> Self {
        let (status, outcome) = match completion {
            BatchCompletion::Failed => (TaskStatus::Failed, TaskOutcome::Failed),
            BatchCompletion::Interrupted => (TaskStatus::Interrupted, TaskOutcome::Cancelled),
        };
        Self {
            status,
            outcome,
            actions,
        }
    }

    fn batch(stats: &TaskStats, dry_run: bool, require_complete: bool) -> Self {
        let actions = batch_actions(stats, dry_run);
        let execution = if actions.failed > 0 {
            Self::failed()
        } else if actions.unmet > 0 {
            Self::unmet(require_complete)
        } else if actions.planned > 0 {
            Self::satisfied(TaskStatus::DryRun)
        } else if actions.applied > 0 {
            Self::satisfied(TaskStatus::Changed)
        } else if actions.skipped > 0 {
            Self::satisfied(TaskStatus::Skipped)
        } else {
            Self::satisfied(TaskStatus::Ok)
        };
        Self {
            actions,
            ..execution
        }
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
        return recording.record(
            TaskExecution::satisfied(TaskStatus::NotApplicable),
            assessment.not_applicable_reason(),
            false,
        );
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
    fn record(
        &self,
        execution: TaskExecution,
        message: Option<&str>,
        message_is_summary: bool,
    ) -> TaskExecution {
        self.ctx.log().record_task(
            task_entry_for(
                self.task,
                self.task_id,
                execution.status,
                message,
                execution.actions,
            )
            .with_summary_message(message_is_summary),
        );
        execution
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
            Ok(result) => self.record_result(&result),
            Err(e) => {
                if let Some(report) = e.downcast_ref::<BatchReport>() {
                    return self.record_stopped_batch(&e, report);
                }
                if is_interrupted(&e) {
                    self.ctx
                        .log()
                        .warn(format!("interrupted: {}", self.task.meta().name));
                    return self.record(
                        TaskExecution::stopped(
                            BatchCompletion::Interrupted,
                            ActionCounts::default(),
                        ),
                        Some("interrupted"),
                        false,
                    );
                }
                let message = format!("{e:#}");
                self.ctx
                    .log()
                    .run_task_event(LogEvent::Debug, self.task_id, &message);
                let summary = concise_failure(&e);
                self.ctx.log().error(&summary);
                self.record(
                    TaskExecution::stopped(BatchCompletion::Failed, ActionCounts::default()),
                    Some(&summary),
                    false,
                )
            }
        }
    }

    fn record_result(&self, result: &TaskResult) -> TaskExecution {
        let (execution, message) = match result {
            TaskResult::Ok => (TaskExecution::satisfied(TaskStatus::Ok), None),
            TaskResult::DryRun => (TaskExecution::satisfied(TaskStatus::DryRun), None),
            TaskResult::CheckPassed => (TaskExecution::satisfied(TaskStatus::Passed), None),
            TaskResult::NotApplicable(reason) => (
                TaskExecution::satisfied(TaskStatus::NotApplicable),
                Some(reason.as_str()),
            ),
            TaskResult::Skipped { reason } => (
                TaskExecution::satisfied(TaskStatus::Skipped),
                Some(reason.as_str()),
            ),
            TaskResult::Unmet { reason } => (
                TaskExecution::unmet(self.ctx.require_complete()),
                Some(reason.as_str()),
            ),
            TaskResult::Failed(reason) => (TaskExecution::failed(), Some(reason.as_str())),
            TaskResult::Batch(stats) => return self.record_batch_outcome(stats),
        };
        if execution.status == TaskStatus::Failed
            && let Some(reason) = message
        {
            self.ctx.log().warn(format!("failed: {reason}"));
        }
        self.record(execution, message, false)
    }

    fn record_stopped_batch(&self, error: &anyhow::Error, report: &BatchReport) -> TaskExecution {
        let mut actions = batch_actions(report.stats(), self.ctx.dry_run());
        actions.interrupted = report.interrupted_count();
        actions.not_attempted = report.not_attempted_count();
        let summary = report.summary(self.ctx.dry_run());
        let execution = TaskExecution::stopped(report.completion(), actions);
        let message = match report.completion() {
            BatchCompletion::Failed => format!("{summary}; {}", concise_failure(error)),
            BatchCompletion::Interrupted => format!("interrupted: {summary}"),
        };
        self.ctx.log().run_task_event(
            LogEvent::Debug,
            self.task_id,
            &format!("{message}\n{error:#}"),
        );
        self.ctx.log().warn(&message);
        self.record(execution, Some(&message), false)
    }

    fn record_batch_outcome(&self, stats: &TaskStats) -> TaskExecution {
        use std::borrow::Cow;

        let execution =
            TaskExecution::batch(stats, self.ctx.dry_run(), self.ctx.require_complete());
        let custom = stats.message();
        let message = custom.map_or_else(
            || Cow::Owned(stats.summary(self.ctx.dry_run())),
            Cow::Borrowed,
        );
        if execution.status == TaskStatus::Failed {
            self.ctx.log().warn(format!("failed: {message}"));
        } else if custom.is_some() {
            self.ctx.log().info(message.as_ref());
        } else {
            self.ctx.log().summary(message.as_ref());
        }
        let skipped;
        let (reason, is_summary) = match execution.status {
            _ if custom.is_some() => (custom, false),
            TaskStatus::Changed | TaskStatus::Failed => (Some(message.as_ref()), true),
            TaskStatus::Skipped if execution.outcome == TaskOutcome::Unmet => {
                (Some(message.as_ref()), false)
            }
            TaskStatus::Skipped => {
                let count = execution.actions.skipped;
                let noun = if count == 1 { "item" } else { "items" };
                skipped = format!("{count} {noun} skipped");
                (Some(skipped.as_str()), false)
            }
            TaskStatus::Ok
            | TaskStatus::Passed
            | TaskStatus::DryRun
            | TaskStatus::NotApplicable
            | TaskStatus::Blocked
            | TaskStatus::Interrupted => (None, false),
        };
        self.record(execution, reason, is_summary)
    }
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
}
