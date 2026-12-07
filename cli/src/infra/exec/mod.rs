//! Command execution, output handling, and process-tree management.

use anyhow::{Result, anyhow};
use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::infra::cancellation::CancellationToken;

mod error;
#[cfg(test)]
pub(crate) mod mock;
mod output;
#[cfg(unix)]
mod pipe;
mod process;
mod spec;
#[cfg(any(windows, test))]
pub(crate) mod windows;

pub use error::ExecError;
#[cfg(test)]
pub(crate) use mock::MockExecutor;
pub(crate) use spec::OutputLog;
#[cfg(test)]
use spec::new_command;
pub use spec::{CommandSpec, ExecResult};
#[cfg(test)]
use std::ffi::OsStr;

use output::log_command_output;
#[cfg(any(
    target_os = "android",
    target_os = "freebsd",
    target_os = "haiku",
    target_os = "linux"
))]
use process::child_exited_without_reaping;
use process::{Child, terminate_child, wait_after_terminate};
use spec::decode_output;

const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_mins(30);
const SMOKE_TEST_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_CAPTURE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
struct CommandSettings {
    timeout: Duration,
    cancellation: Option<CancellationToken>,
}

impl CommandSettings {
    const fn timeout(timeout: Duration) -> Self {
        Self {
            timeout,
            cancellation: None,
        }
    }

    const fn managed(cancellation: CancellationToken, timeout: Duration) -> Self {
        Self {
            timeout,
            cancellation: Some(cancellation),
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    fn with_timeout(&self, timeout: Duration) -> Self {
        Self {
            timeout,
            cancellation: self.cancellation.clone(),
        }
    }
}

fn execute_spec(
    spec: CommandSpec,
    settings: &CommandSettings,
) -> std::result::Result<ExecResult, ExecError> {
    let checked = spec.is_checked();
    let effective_settings =
        settings.with_timeout(spec.timeout_override().unwrap_or(settings.timeout));
    let label = spec.label();
    let policy = spec.output_log_policy();
    let started = Instant::now();
    let executed = execute_unchecked(spec.into_command(), &label, &effective_settings);
    let mut result = match executed {
        Ok(result) => result,
        Err(mut error) => {
            output::log_command_error(&label, &error, policy, started.elapsed());
            if policy == OutputLog::Omit {
                error.omit_output();
            }
            return Err(error);
        }
    };
    log_command_output(&label, &result, policy, started.elapsed(), checked);
    if policy == OutputLog::Omit && checked && !result.success {
        result.stdout = "[output omitted]".into();
        result.stderr = "[output omitted]".into();
    }
    if checked && !result.success {
        return Err(ExecError::NonZero {
            command: label,
            result,
        });
    }
    Ok(result)
}

fn execute_unchecked(
    mut command: Command,
    label: &str,
    settings: &CommandSettings,
) -> std::result::Result<ExecResult, ExecError> {
    if settings.is_cancelled() {
        return Err(ExecError::Cancelled {
            command: label.to_string(),
            result: ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                success: false,
                code: None,
            },
        });
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = process::spawn(command).map_err(|source| ExecError::Spawn {
        command: label.to_string(),
        source,
    })?;
    collect_child(child, label, settings)
}

fn collect_child(
    mut child: Child,
    label: &str,
    settings: &CommandSettings,
) -> std::result::Result<ExecResult, ExecError> {
    let stdout = process::take_stdout(&mut child).ok_or_else(|| ExecError::Io {
        command: label.to_string(),
        operation: "capturing stdout",
        source: io::Error::other("child stdout pipe was unavailable"),
    })?;
    let stderr = process::take_stderr(&mut child).ok_or_else(|| ExecError::Io {
        command: label.to_string(),
        operation: "capturing stderr",
        source: io::Error::other("child stderr pipe was unavailable"),
    })?;
    let (pipe_tx, pipe_rx) = channel::<()>();
    #[cfg(unix)]
    let shutdown = pipe::ReaderShutdown::default();
    #[cfg(unix)]
    let (stdout, stderr) = (shutdown.reader(stdout), shutdown.reader(stderr));
    let stdout_reader = spawn_reader(stdout, pipe_tx.clone());
    let stderr_reader = spawn_reader(stderr, pipe_tx);

    let start = Instant::now();
    let mut pipes_closed = false;
    let status = loop {
        let cancelled = settings.is_cancelled();
        let remaining = settings.timeout.saturating_sub(start.elapsed());
        if cancelled || remaining.is_zero() {
            #[cfg(unix)]
            terminate_child(&child);
            #[cfg(windows)]
            terminate_child(&mut child);
            wait_after_terminate(&mut child);
            #[cfg(unix)]
            shutdown.finish(&pipe_rx);
            let result = collect_result(None, stdout_reader, stderr_reader, label)?;
            let command = label.to_string();
            return Err(if cancelled {
                ExecError::Cancelled { command, result }
            } else {
                ExecError::TimedOut {
                    command,
                    timeout: settings.timeout,
                    result,
                }
            });
        }

        #[cfg(any(
            target_os = "android",
            target_os = "freebsd",
            target_os = "haiku",
            target_os = "linux"
        ))]
        if pipes_closed
            && child_exited_without_reaping(&child).map_err(|source| ExecError::Io {
                command: label.to_string(),
                operation: "waiting for child",
                source: source.into(),
            })?
        {
            break child.wait().map_err(|source| ExecError::Io {
                command: label.to_string(),
                operation: "reaping child",
                source,
            })?;
        }

        #[cfg(not(any(
            target_os = "android",
            target_os = "freebsd",
            target_os = "haiku",
            target_os = "linux"
        )))]
        if pipes_closed
            && let Some(status) = child.try_wait().map_err(|source| ExecError::Io {
                command: label.to_string(),
                operation: "waiting for child",
                source,
            })?
        {
            break status;
        }

        if pipes_closed {
            std::thread::sleep(POLL_INTERVAL.min(remaining));
        } else if wait_for_pipe_close(&pipe_rx, settings, remaining) {
            pipes_closed = true;
        }
    };

    collect_result(Some(status), stdout_reader, stderr_reader, label)
}

fn wait_for_pipe_close(
    pipe_rx: &Receiver<()>,
    settings: &CommandSettings,
    remaining: Duration,
) -> bool {
    let slice = if settings.cancellation.is_some() {
        POLL_INTERVAL.min(remaining)
    } else {
        remaining
    };
    match pipe_rx.recv_timeout(slice) {
        Err(RecvTimeoutError::Timeout) => false,
        Ok(()) | Err(RecvTimeoutError::Disconnected) => true,
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    mut stream: R,
    done: Sender<()>,
) -> JoinHandle<io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let _done = done;
        let mut output = Vec::new();
        stream
            .by_ref()
            .take(
                u64::try_from(MAX_CAPTURE_BYTES)
                    .unwrap_or(u64::MAX)
                    .saturating_add(1),
            )
            .read_to_end(&mut output)?;
        // Keep draining after overflow so a full pipe cannot block the child.
        io::copy(&mut stream, &mut io::sink())?;
        Ok(output)
    })
}

fn collect_result(
    status: Option<std::process::ExitStatus>,
    stdout_reader: JoinHandle<io::Result<Vec<u8>>>,
    stderr_reader: JoinHandle<io::Result<Vec<u8>>>,
    label: &str,
) -> std::result::Result<ExecResult, ExecError> {
    let stdout = join_reader(stdout_reader, "reading stdout", label);
    let stderr = join_reader(stderr_reader, "reading stderr", label);
    let stdout = stdout?;
    let stderr = stderr?;
    let exceeded = if stdout.len() > MAX_CAPTURE_BYTES {
        Some("stdout")
    } else if stderr.len() > MAX_CAPTURE_BYTES {
        Some("stderr")
    } else {
        None
    };
    let success = status.is_some_and(|exit_status| exit_status.success());
    let code = status.and_then(|exit_status| exit_status.code());
    let result = ExecResult {
        stdout: decode_captured_output(stdout),
        stderr: decode_captured_output(stderr),
        success,
        code,
    };
    // Termination keeps its cancellation/timeout classification, with the same
    // bounded diagnostics. Completed commands must never expose partial data.
    if let Some(stream) = exceeded.filter(|_| status.is_some()) {
        return Err(ExecError::OutputLimit {
            command: label.to_string(),
            stream,
            limit: MAX_CAPTURE_BYTES,
            result,
        });
    }
    Ok(result)
}

fn decode_captured_output(mut bytes: Vec<u8>) -> String {
    let exceeded = bytes.len() > MAX_CAPTURE_BYTES;
    bytes.truncate(MAX_CAPTURE_BYTES);
    let mut text = decode_output(bytes);
    if exceeded {
        text.push_str("\n[output truncated: capture limit exceeded]");
    }
    text
}

fn join_reader(
    handle: JoinHandle<io::Result<Vec<u8>>>,
    operation: &'static str,
    label: &str,
) -> std::result::Result<Vec<u8>, ExecError> {
    handle
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("output reader thread panicked")))
        .map_err(|source| ExecError::Io {
            command: label.to_string(),
            operation,
            source,
        })
}

/// Trait for executing system commands, enabling test injection.
pub trait Executor: fmt::Debug + Send + Sync {
    /// Execute one typed command request.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the command is cancelled, times out, cannot
    /// be spawned or managed, or exits non-zero when checked.
    fn execute(&self, spec: CommandSpec) -> std::result::Result<ExecResult, ExecError>;

    /// Check if a program is available on `PATH`.
    #[cfg_attr(not(test), must_use)]
    fn which(&self, program: &str) -> bool;

    /// Resolve the full path of a program on `PATH`.
    ///
    /// # Errors
    ///
    /// Returns an error if the program cannot be found on `PATH`.
    fn which_path(&self, program: &str) -> Result<PathBuf>;
}

/// Executor that spawns real system processes.
#[derive(Debug, Clone)]
pub(crate) struct ProcessExecutor {
    settings: CommandSettings,
}

impl ProcessExecutor {
    /// Create an executor that uses the default command timeout and cannot be
    /// cancelled.
    #[must_use]
    pub(crate) const fn system() -> Self {
        Self {
            settings: CommandSettings::timeout(DEFAULT_COMMAND_TIMEOUT),
        }
    }

    /// Create an executor whose commands honour `cancellation`.
    ///
    /// A cancellation requested before execution prevents the command from
    /// being spawned; an in-flight command is terminated and its output retained.
    #[must_use]
    pub(crate) const fn managed(cancellation: CancellationToken) -> Self {
        Self {
            settings: CommandSettings::managed(cancellation, DEFAULT_COMMAND_TIMEOUT),
        }
    }

    /// Managed executor with an explicit timeout.
    #[cfg(test)]
    const fn managed_with_timeout(cancellation: CancellationToken, timeout: Duration) -> Self {
        Self {
            settings: CommandSettings::managed(cancellation, timeout),
        }
    }
}

impl Default for ProcessExecutor {
    fn default() -> Self {
        Self::system()
    }
}

impl Executor for ProcessExecutor {
    fn execute(&self, spec: CommandSpec) -> std::result::Result<ExecResult, ExecError> {
        execute_spec(spec, &self.settings)
    }

    fn which(&self, program: &str) -> bool {
        resolve_on_path(program).is_some()
    }

    fn which_path(&self, program: &str) -> Result<PathBuf> {
        resolve_on_path(program).ok_or_else(|| anyhow!("{program} not found on PATH"))
    }
}

fn resolve_on_path(program: &str) -> Option<PathBuf> {
    which::which(program).ok()
}

/// Run a path-addressed command with the smoke-test timeout.
///
/// # Errors
///
/// Returns a typed process error. Non-zero exit statuses are returned to the
/// caller for interpretation.
pub(crate) fn run_path_smoke_test(
    path: &Path,
    args: &[&str],
) -> std::result::Result<ExecResult, ExecError> {
    execute_spec(
        CommandSpec::new(path.as_os_str()).args(args).unchecked(),
        &CommandSettings::timeout(SMOKE_TEST_TIMEOUT),
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[cfg(windows)]
mod tests_windows;
