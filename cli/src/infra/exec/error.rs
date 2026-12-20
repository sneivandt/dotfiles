//! Typed child-process execution errors.

use std::io;
use std::time::Duration;

use super::output::{failure_output, failure_summary};
use super::spec::ExecResult;

/// Typed child-process failures.
#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    /// The cooperative cancellation token was set.
    #[error("{command} cancelled: {}", failure_output(.result))]
    Cancelled {
        /// Rendered command label.
        command: String,
        /// Output captured before termination.
        result: ExecResult,
    },
    /// The command exceeded its configured timeout.
    #[error(
        "{command} timed out after {} seconds: {}",
        .timeout.as_secs(),
        failure_output(.result)
    )]
    TimedOut {
        /// Rendered command label.
        command: String,
        /// Configured timeout.
        timeout: Duration,
        /// Output captured before termination.
        result: ExecResult,
    },
    /// A captured stream exceeded the bounded output budget.
    #[error(
        "{command} exceeded the {limit}-byte capture limit on {stream}: {}",
        failure_output(.result)
    )]
    OutputLimit {
        /// Rendered command label.
        command: String,
        /// Stream whose overflow is reported.
        stream: &'static str,
        /// Maximum retained bytes per stream before the truncation marker.
        limit: usize,
        /// Bounded diagnostic output, never returned as a successful result.
        result: ExecResult,
    },
    /// The operating system could not spawn the command.
    #[error("failed to execute {command}: {source}")]
    Spawn {
        /// Rendered command label.
        command: String,
        /// Underlying spawn error.
        source: io::Error,
    },
    /// Process management or output capture failed.
    #[error("{operation} for {command}: {source}")]
    Io {
        /// Rendered command label.
        command: String,
        /// Operation that failed.
        operation: &'static str,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A checked command exited unsuccessfully.
    #[error(
        "{command} failed (exit {}): {}",
        .result.code.unwrap_or(-1),
        failure_output(.result)
    )]
    NonZero {
        /// Rendered command label.
        command: String,
        /// Captured unsuccessful result.
        result: ExecResult,
    },
}

impl ExecError {
    /// Recognize a cancelled command through anyhow context without losing its typed cause.
    pub(crate) fn is_cancellation(error: &anyhow::Error) -> bool {
        error.downcast_ref::<Self>().is_some_and(Self::is_cancelled)
    }

    /// Cancellation before starting work, with no child output or exit status.
    pub(crate) fn cancelled_before_start(command: impl Into<String>) -> Self {
        Self::Cancelled {
            command: command.into(),
            result: ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                success: false,
                code: None,
            },
        }
    }

    /// Short command failure for a task row. Full streams belong in the run log.
    pub(crate) fn concise_message(&self) -> String {
        let (label, result) = match self {
            Self::NonZero { command, result } => (
                format!(
                    "{command} failed (exit {})",
                    result
                        .code
                        .map_or_else(|| "signal".into(), |code| code.to_string())
                ),
                result,
            ),
            Self::TimedOut {
                command,
                timeout,
                result,
            } => (format!("{command} timed out after {timeout:?}"), result),
            Self::Cancelled { command, result } => (format!("{command} interrupted"), result),
            Self::OutputLimit {
                command,
                stream,
                limit,
                ..
            } => {
                return format!("{command} exceeded the {limit}-byte capture limit on {stream}");
            }
            Self::Spawn { .. } | Self::Io { .. } => return self.to_string(),
        };
        match failure_summary(result) {
            Some(detail) => format!("{label}: {detail}"),
            None => label,
        }
    }

    pub(super) fn omit_output(&mut self) {
        match self {
            Self::Cancelled { result, .. }
            | Self::TimedOut { result, .. }
            | Self::OutputLimit { result, .. }
            | Self::NonZero { result, .. } => {
                result.stdout = "[output omitted]".into();
                result.stderr = "[output omitted]".into();
            }
            Self::Spawn { .. } | Self::Io { .. } => {}
        }
    }

    /// Create an unsuccessful checked-command error, primarily for executor
    /// implementations and mocks.
    #[must_use]
    pub fn non_zero(command: impl Into<String>, result: ExecResult) -> Self {
        Self::NonZero {
            command: command.into(),
            result,
        }
    }

    /// Create a spawn error, primarily for executor implementations and mocks.
    #[must_use]
    pub fn spawn(command: impl Into<String>, source: io::Error) -> Self {
        Self::Spawn {
            command: command.into(),
            source,
        }
    }

    /// Return the rendered command label.
    #[must_use]
    pub fn command(&self) -> &str {
        match self {
            Self::Cancelled { command, .. }
            | Self::TimedOut { command, .. }
            | Self::OutputLimit { command, .. }
            | Self::Spawn { command, .. }
            | Self::Io { command, .. }
            | Self::NonZero { command, .. } => command,
        }
    }

    /// Whether execution stopped because cooperative cancellation was requested.
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled { .. })
    }

    /// Return the underlying operating-system error for spawn and process I/O
    /// failures.
    #[must_use]
    pub const fn io_error(&self) -> Option<&io::Error> {
        match self {
            Self::Spawn { source, .. } | Self::Io { source, .. } => Some(source),
            Self::Cancelled { .. }
            | Self::TimedOut { .. }
            | Self::OutputLimit { .. }
            | Self::NonZero { .. } => None,
        }
    }
}
