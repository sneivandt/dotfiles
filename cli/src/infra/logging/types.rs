//! Core logging types: task entries, status, and the [`Log`] trait.
use std::borrow::Cow;

use super::runlog::RunLog;

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes fields by reference"
)]
const fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Structured action totals contributed by a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActionCounts {
    /// Actions applied to the system.
    pub applied: u32,
    /// Actions planned during a dry run.
    pub planned: u32,
    /// Actions deliberately skipped.
    pub skipped: u32,
    /// Applicable actions that could not converge.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unmet: u32,
    /// Actions that failed.
    pub failed: u32,
    /// Actions interrupted after dispatch.
    #[serde(default)]
    pub interrupted: u32,
    /// Items not dispatched because processing stopped.
    #[serde(default)]
    pub not_attempted: u32,
}

impl ActionCounts {
    /// Merge another set of action totals, saturating each counter.
    pub const fn merge(&mut self, other: Self) {
        self.applied = self.applied.saturating_add(other.applied);
        self.planned = self.planned.saturating_add(other.planned);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.unmet = self.unmet.saturating_add(other.unmet);
        self.failed = self.failed.saturating_add(other.failed);
        self.interrupted = self.interrupted.saturating_add(other.interrupted);
        self.not_attempted = self.not_attempted.saturating_add(other.not_attempted);
    }
}

/// Whether a task is part of the user-facing workflow or internal orchestration.
///
/// Lives here rather than beside the task contract because it is purely a
/// presentation decision: it selects which rows and totals a run reports. The
/// engine re-exports it so task implementations need not reach into the
/// logging module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskVisibility {
    /// Show the task in discovery, completed rows, and aggregate totals.
    Visible,
    /// Keep the task in scheduling and diagnostics, but hide it from normal output.
    Internal,
}

/// How a completed task result is presented on the console.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskResultDisplay {
    /// Render the task's completed row normally.
    #[default]
    Standard,
    /// A changed result is superseded by the command's dedicated transition notice.
    TransitionNotice,
}

impl TaskVisibility {
    /// Whether this task contributes to user-facing rows and totals.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        matches!(self, Self::Visible)
    }
}

/// Task execution result for summary reporting.
#[derive(Debug, Clone)]
pub struct TaskEntry {
    /// Scheduler identity key.
    pub task_id: String,
    /// Stable public selector, when the entry belongs to a CLI task.
    pub selector: Option<String>,
    /// Human-readable task name.
    pub name: String,
    /// Final status of the task.
    pub status: TaskStatus,
    /// Optional detail message (e.g., skip reason or error description).
    pub message: Option<String>,
    /// The message is aggregate counters, retained in logs but not repeated on the console.
    pub message_is_summary: bool,
    /// Structured action totals produced by the task.
    pub actions: ActionCounts,
    /// Whether the task contributes to user-facing rows and totals.
    pub visibility: TaskVisibility,
    /// How the completed result is presented on the console.
    pub result_display: TaskResultDisplay,
    /// How long the task ran, once measured by the execution engine.
    ///
    /// Recorded separately from the outcome because the duration is only known
    /// after the task body returns. Surfaced on verbose status rows.
    pub duration: Option<std::time::Duration>,
}

impl TaskEntry {
    /// Create a task result before its duration is known.
    #[must_use]
    pub fn new(
        task_id: impl Into<String>,
        name: impl Into<String>,
        status: TaskStatus,
        message: Option<&str>,
        actions: ActionCounts,
        visibility: TaskVisibility,
    ) -> Self {
        Self {
            task_id: task_id.into(),
            selector: None,
            name: name.into(),
            status,
            message: message.map(str::to_string),
            message_is_summary: false,
            actions,
            visibility,
            result_display: TaskResultDisplay::Standard,
            duration: None,
        }
    }

    /// Attach the stable public selector used by task filters.
    #[must_use]
    pub fn with_selector(mut self, selector: impl Into<String>) -> Self {
        self.selector = Some(selector.into());
        self
    }

    /// Set the console presentation policy for this task result.
    #[must_use]
    pub const fn with_result_display(mut self, result_display: TaskResultDisplay) -> Self {
        self.result_display = result_display;
        self
    }

    /// Classify a generated counter message independently of its wording.
    #[must_use]
    pub const fn with_summary_message(mut self, summary: bool) -> Self {
        self.message_is_summary = summary;
        self
    }

    /// Whether cancellation prevented this task from starting.
    #[must_use]
    pub const fn is_unstarted_interruption(&self) -> bool {
        matches!(self.status, TaskStatus::Interrupted) && self.duration.is_none()
    }

    /// Whether a changed task result is represented by a transition notice
    /// instead of a task row and summary count.
    #[must_use]
    pub const fn is_superseded_by_transition(&self) -> bool {
        matches!(self.result_display, TaskResultDisplay::TransitionNotice)
            && matches!(self.status, TaskStatus::Changed)
    }
}

/// Status of a completed task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Task completed successfully and changed system state.
    Changed,
    /// Task completed successfully without a recorded state change.
    Ok,
    /// A validation check passed.
    Passed,
    /// Task was skipped because it does not apply to the current platform or profile.
    NotApplicable,
    /// Task was explicitly skipped (e.g., tool not found, config empty).
    Skipped,
    /// A prerequisite prevented this task from running.
    Blocked,
    /// Cancellation stopped or prevented this task.
    Interrupted,
    /// Task would change state in dry-run mode; no changes were applied.
    DryRun,
    /// Task encountered an error and could not complete.
    Failed,
}

/// Scheduler-authoritative completion, used only for final presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionDisposition {
    /// Execution completed without failure or cancellation.
    Succeeded,
    /// Execution failed, including failures hidden from task totals.
    Failed,
    /// Cancellation stopped the command, even if no visible task was interrupted.
    Interrupted,
}

/// The kind of a user-facing message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgKind {
    /// A stage header (major section).
    Stage,
    /// An informational message.
    Info,
    /// Aggregate counters retained in the run log, not repeated on the console.
    Summary,
    /// Diagnostic item detail; rendered dim on the console in verbose mode.
    Debug,
    /// De-emphasised context; rendered dim on the console in verbose mode.
    ///
    /// The caller owns any indentation so a contextual block can contain both
    /// a header and indented detail lines.
    Context,
    /// An internal plumbing message; recorded in the run log only.
    ///
    /// Unlike [`MsgKind::Debug`], this is never shown on the console even with
    /// `--verbose`. Use it for scheduling and batching details that describe
    /// how work was executed rather than what changed.
    Trace,
    /// A warning message.
    Warn,
    /// A warning continuation item without a repeated severity heading.
    WarnContinuation,
    /// An error message.
    Error,
    /// A dry-run action message.
    DryRun,
    /// A message that appears on the console regardless of the verbose setting.
    ///
    /// Used for structural output such as the version banner and summary.
    Always,
    /// Always-visible run header with a bold command and dim metadata.
    Startup,
    /// Always-visible lifecycle transition, distinct from the run header.
    Transition,
    /// Always-visible recovery command with subdued surrounding instructions.
    RecoveryHint,
    /// Foreground notice before an interactive sudo prompt.
    SudoRequired,
}

impl MsgKind {
    /// Persistent event kind recorded for this message.
    #[must_use]
    pub(in crate::infra::logging) const fn log_event(self) -> LogEvent {
        match self {
            Self::Stage => LogEvent::Stage,
            Self::Info
            | Self::Always
            | Self::SudoRequired
            | Self::Transition
            | Self::RecoveryHint => LogEvent::Info,
            Self::Startup => LogEvent::Startup,
            Self::Summary => LogEvent::Summary,
            Self::Debug | Self::Context | Self::Trace => LogEvent::Debug,
            Self::Warn | Self::WarnContinuation => LogEvent::Warn,
            Self::Error => LogEvent::Error,
            Self::DryRun => LogEvent::DryRun,
        }
    }
}

/// Semantic kinds recorded in the chronological execution log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogEvent {
    /// Versioned structured facts.
    Record,
    /// Informational message.
    Info,
    /// Console header, including any WSL or overlay context.
    Startup,
    /// Aggregate counters retained for diagnostics.
    Summary,
    /// Debug-level message.
    Debug,
    /// Warning message.
    Warn,
    /// Error message.
    Error,
    /// Stage header.
    Stage,
    /// Dry-run preview.
    DryRun,
    /// A task thread is waiting for dependencies.
    TaskWait,
    /// A task's execution begins.
    TaskStart,
    /// Resource state check.
    ResourceCheck,
    /// Resource apply mutation.
    ResourceApply,
    /// Resource apply result.
    ResourceResult,
    /// Resource removal.
    ResourceRemove,
}

impl LogEvent {
    /// Stable event name written to the persistent run log.
    #[must_use]
    pub(in crate::infra::logging) const fn name(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Info => "info",
            Self::Startup => "startup",
            Self::Summary => "summary",
            Self::Debug => "debug",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Stage => "stage",
            Self::DryRun => "dry_run",
            Self::TaskWait => "task_wait",
            Self::TaskStart => "task_start",
            Self::ResourceCheck => "resource_check",
            Self::ResourceApply => "resource_apply",
            Self::ResourceResult => "resource_result",
            Self::ResourceRemove => "resource_remove",
        }
    }

    /// Map a raw [`tracing`] level onto an execution event kind.
    pub(in crate::infra::logging) const fn from_level(level: tracing::Level) -> Self {
        match level {
            tracing::Level::ERROR => Self::Error,
            tracing::Level::WARN => Self::Warn,
            tracing::Level::INFO => Self::Info,
            tracing::Level::DEBUG | tracing::Level::TRACE => Self::Debug,
        }
    }
}

/// User-facing output sink.
///
/// This trait covers display-oriented logging: stage headers, informational
/// messages, debug output, warnings, errors, and dry-run annotations. It
/// intentionally excludes structured task recording, which belongs to
/// [`TaskRecorder`].
///
/// Implementors provide a single [`emit`](Output::emit) method; the named
/// helpers (`info`, `warn`, …) live on [`OutputExt`], which is blanket
/// implemented for every `Output`.
///
/// Both [`Logger`](super::logger::Logger) and
/// [`BufferedLog`](super::buffered::BufferedLog) implement this trait.
pub trait Output: Send + Sync {
    /// Emit a user-facing message of the given kind.
    ///
    /// Taking a [`Cow`] lets callers that already built a `String` (via
    /// `format!`) hand over ownership instead of forcing a second copy when
    /// the message has to be buffered for later console replay.
    fn emit(&self, kind: MsgKind, msg: Cow<'_, str>);

    /// Return whether debug logging is currently active on this thread.
    ///
    /// This intentionally avoids `tracing::enabled!`, which can leave stale
    /// per-layer filter state behind on replay paths.  The default
    /// implementation only checks whether a tracing dispatcher has been set,
    /// which is enough for this codebase because command execution installs a
    /// DEBUG-capable subscriber whenever logging is active.
    fn debug_enabled(&self) -> bool {
        tracing::dispatcher::has_been_set()
    }

    /// Access the run log, if one is available.
    fn run_log(&self) -> Option<&RunLog> {
        None
    }

    /// Stable identity for child linkage, including runs without a file log.
    fn run_id(&self) -> Option<String> {
        self.run_log().map(RunLog::id)
    }

    /// Finish this process's run, returning the final status after output errors.
    fn finish_run(&self, code: i32) -> i32 {
        if let Some(run) = self.run_log() {
            run.finish(super::records::RunOutcome::from_exit_code(code), code);
        }
        code
    }

    /// Emit a run-log event when the run log is enabled.
    ///
    /// This is a convenience wrapper around [`RunLog::emit`] that no-ops when
    /// no run log is configured, so call sites do not need to
    /// `if let Some(run_log) = ...` themselves.
    fn run_event(&self, event: LogEvent, message: &str) {
        if let Some(run_log) = self.run_log() {
            run_log.emit(event, message);
        }
    }

    /// Emit a task-scoped run-log event when the run log is enabled.
    ///
    /// Convenience wrapper around [`RunLog::emit_task`].
    fn run_task_event(&self, event: LogEvent, task: &str, message: &str) {
        if let Some(run_log) = self.run_log() {
            run_log.emit_task(event, task, message);
        }
    }

    /// Record a task's public selector before it begins emitting diagnostics.
    fn record_task_start(&self, task_id: &str, selector: &str, name: &str) {
        if let Some(run_log) = self.run_log() {
            run_log.record_in_context(
                task_id,
                super::records::Record::TaskStart {
                    selector: selector.into(),
                    name: name.into(),
                },
            );
        } else {
            self.run_task_event(LogEvent::TaskStart, task_id, name);
        }
    }

    /// Record an action and its ready-to-render console message.
    ///
    /// The message includes any contextual suffix; consumers do not infer action
    /// identity or tense from it. Use the imperative form, such as `install git`.
    fn action(&self, _verb: &str, _subject: &str, planned: bool, message: &str) {
        self.emit(
            if planned {
                MsgKind::DryRun
            } else {
                MsgKind::Info
            },
            message.into(),
        );
    }

    /// Show a transient one-line status on an interactive console.
    ///
    /// The line is overwritten by the next call and erased by
    /// [`Output::clear_status_line`], so it leaves no trace in scrollback.
    /// Implementations without an interactive terminal no-op.
    fn status_line(&self, _msg: &str) {}

    /// Erase any transient status line previously shown.
    fn clear_status_line(&self) {}
}

// Keep the named helpers identical in ownership and lifetime behavior.
macro_rules! output_methods {
    ($($(#[$doc:meta])* $method:ident => $kind:ident,)+) => {
        $(
            $(#[$doc])*
            fn $method<'a>(&self, msg: impl Into<Cow<'a, str>>) {
                self.emit(MsgKind::$kind, msg.into());
            }
        )+
    };
}

/// Named convenience methods for every [`Output`].
///
/// Each method accepts anything that converts into a `Cow<str>`, so both
/// `log.info("literal")` and `log.info(format!("{n} items"))` work, and the
/// latter moves its `String` rather than copying it.
///
/// Import it as `use crate::infra::logging::OutputExt as _;`.
pub(crate) trait OutputExt: Output {
    output_methods! {
        /// Persist aggregate counters without repeating them in console details.
        summary => Summary,
        /// Log a stage header (major section).
        stage => Stage,
        /// Log an informational message.
        info => Info,
        /// Log diagnostic item detail; visible on the console in verbose mode.
        debug => Debug,
        /// Log de-emphasised context; visible and dim in verbose mode.
        context => Context,
        /// Log an internal plumbing message; recorded in the run log only.
        ///
        /// Unlike [`OutputExt::debug`], this stays out of `--verbose` console
        /// output. Use it for scheduling and batching detail.
        trace => Trace,
        /// Log a warning message.
        warn => Warn,
        /// Log a warning continuation without repeating the severity heading.
        warn_continuation => WarnContinuation,
        /// Log an error message.
        error => Error,
        /// Log a dry-run action message.
        dry_run => DryRun,
        /// Log a message that always appears on the console regardless of the
        /// verbose setting.  Used for structural output (version, profile, summary).
        always => Always,
        /// Log the always-visible run header with a bold command.
        startup => Startup,
        /// Announce a lifecycle transition without repeating the run header.
        transition => Transition,
        /// Announce the tasks requiring an interactive sudo prompt.
        #[cfg(any(unix, test))]
        sudo_required => SudoRequired,
    }

    /// Show a copyable recovery command, retaining the complete instruction.
    fn recovery_hint<'a>(&self, command: impl Into<Cow<'a, str>>) {
        self.emit(
            MsgKind::RecoveryHint,
            format!("Run '{}' for details.", command.into()).into(),
        );
    }
}

impl<T: Output + ?Sized> OutputExt for T {}

/// Structured task result recording for summary reports.
///
/// Separated from [`Output`] so that resource-processing code can depend
/// only on display methods while the scheduler records task outcomes
/// independently.
pub trait TaskRecorder: Send + Sync {
    /// Record a task result for the summary.
    fn record_task(&self, task: TaskEntry);

    /// Attach a measured run duration to an already-recorded task.
    fn record_task_duration(&self, _task_id: &str, _duration: std::time::Duration) {}
}

/// Combined logging interface: user-facing output plus task recording.
///
/// This is the primary trait stored in the execution `Context`.
/// It composes `Output` (display methods) and `TaskRecorder` (structured
/// task results), allowing callers that need the full interface to accept a
/// single trait object.
///
/// A blanket implementation is provided for any type that implements both
/// sub-traits, so concrete types only need to implement `Output` and
/// `TaskRecorder`.
pub trait Log: Output + TaskRecorder {}

impl<T: Output + TaskRecorder> Log for T {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MinimalOutput {
        emitted: Mutex<Vec<(MsgKind, String)>>,
    }

    impl Output for MinimalOutput {
        fn emit(&self, kind: MsgKind, msg: Cow<'_, str>) {
            self.emitted.lock().unwrap().push((kind, msg.into_owned()));
        }
    }

    #[test]
    fn default_output_action_and_debug_enabled_follow_contract() {
        let out = MinimalOutput::default();
        assert_eq!(
            out.debug_enabled(),
            tracing::dispatcher::has_been_set(),
            "default Output::debug_enabled must match tracing::dispatcher::has_been_set()"
        );
        out.action("install", "git", false, "install git");
        out.action("install", "git", true, "install git");
        assert_eq!(
            *out.emitted.lock().unwrap(),
            vec![
                (MsgKind::Info, "install git".into()),
                (MsgKind::DryRun, "install git".into()),
            ]
        );
    }

    #[test]
    fn action_counts_merge_saturates() {
        let mut counts = ActionCounts {
            applied: u32::MAX,
            planned: 1,
            skipped: 2,
            unmet: u32::MAX,
            failed: 3,
            interrupted: u32::MAX,
            not_attempted: 7,
        };
        counts.merge(ActionCounts {
            applied: 1,
            planned: 4,
            skipped: 5,
            unmet: 2,
            failed: 6,
            interrupted: 1,
            not_attempted: 8,
        });

        assert_eq!(
            counts,
            ActionCounts {
                applied: u32::MAX,
                planned: 5,
                skipped: 7,
                unmet: u32::MAX,
                failed: 9,
                interrupted: u32::MAX,
                not_attempted: 15,
            }
        );
    }

    #[test]
    fn output_run_event_writes_to_attached_run_log() {
        let root = tempfile::tempdir().unwrap();
        let log = super::super::Logger::new_in("test", root.path());
        log.run_event(LogEvent::Info, "run-event-marker");
        let content = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
        assert!(content.contains("run-event-marker"), "{content}");
    }

    #[test]
    fn legacy_action_counts_default_unfinished_items_to_zero() {
        let counts: ActionCounts =
            serde_json::from_str(r#"{"applied":2,"planned":0,"skipped":1,"failed":0}"#).unwrap();
        assert_eq!(
            counts,
            ActionCounts {
                applied: 2,
                skipped: 1,
                ..ActionCounts::default()
            }
        );
        let json = serde_json::to_string(&counts).unwrap();
        assert!(
            !json.contains("\"unmet\""),
            "zero unmet should be omitted for schema compatibility: {json}"
        );

        let with_unmet = ActionCounts {
            applied: 1,
            unmet: 2,
            ..ActionCounts::default()
        };
        let round_trip: ActionCounts =
            serde_json::from_str(&serde_json::to_string(&with_unmet).unwrap()).unwrap();
        assert_eq!(round_trip, with_unmet);
    }
}
