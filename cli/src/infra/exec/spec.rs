//! Typed child-process requests and captured execution results.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

/// Create a new [`Command`] with platform-appropriate defaults.
pub(super) fn new_command<S: AsRef<OsStr>>(program: S) -> Command {
    #[cfg_attr(
        not(unix),
        expect(unused_mut, reason = "unix configures process_group on cmd")
    )]
    let mut cmd = Command::new(program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }

    cmd
}

/// Result of a command execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecResult {
    /// Standard output as UTF-8 string.
    pub stdout: String,
    /// Standard error as UTF-8 string.
    pub stderr: String,
    /// Whether the command exited successfully (status code 0).
    pub success: bool,
    /// Exit code if available, or `None` if terminated by signal.
    pub code: Option<i32>,
}

#[cfg(test)]
impl ExecResult {
    /// Build a successful result with the given standard output.
    #[must_use]
    pub(crate) fn success(stdout: impl Into<String>) -> Self {
        Self {
            stdout: stdout.into(),
            stderr: String::new(),
            success: true,
            code: Some(0),
        }
    }

    /// Build an unsuccessful result with the given output and optional exit code.
    #[must_use]
    pub(crate) fn failure(
        stdout: impl Into<String>,
        stderr: impl Into<String>,
        code: Option<i32>,
    ) -> Self {
        Self {
            stdout: stdout.into(),
            stderr: stderr.into(),
            success: false,
            code,
        }
    }
}

impl From<Output> for ExecResult {
    fn from(output: Output) -> Self {
        Self {
            stdout: decode_output(output.stdout),
            stderr: decode_output(output.stderr),
            success: output.status.success(),
            code: output.status.code(),
        }
    }
}

pub(super) fn decode_output(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// A typed request describing one child-process invocation.
///
/// Requests are owned so they are straightforward to move into mock
/// expectations and across task-worker threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    command: CommandKind,
    args: Vec<OsString>,
    current_dir: Option<PathBuf>,
    env: Vec<(OsString, OsString)>,
    removed_env: Vec<OsString>,
    checked: bool,
    log_arguments: bool,
    timeout: Option<Duration>,
    output_log: OutputLog,
}

/// Persistent child-output policy. Argument redaction is independent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OutputLog {
    /// Retain failed output and successful stderr; summarise successful stdout.
    #[default]
    Diagnostics,
    /// Retain both streams, including successful stdout.
    Full,
    /// Retain byte counts only, even on failure. Use for sensitive output.
    Omit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CommandKind {
    Program(OsString),
    #[cfg(any(windows, test))]
    WindowsCmd(String),
}

const INTERNAL_HANDOFF_ENV_VARS: &[&str] = &[
    "DOTFILES_REEXEC_GUARD",
    "DOTFILES_SELF_UPDATE_REEXEC_GUARD",
    "DOTFILES_INVOCATION_START_US",
    "DOTFILES_STARTUP_TRANSITION",
    "DOTFILES_SELF_UPDATE_HEADER_EMITTED",
    "DOTFILES_SELF_UPDATE_PROFILE",
    "DOTFILES_SELF_UPDATE_PROFILE_PROMPTED",
];

impl CommandSpec {
    /// Create a checked command request for `program`.
    #[must_use]
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            command: CommandKind::Program(program.into()),
            args: Vec::new(),
            current_dir: None,
            env: Vec::new(),
            removed_env: Vec::new(),
            checked: true,
            log_arguments: true,
            timeout: None,
            output_log: OutputLog::Diagnostics,
        }
    }

    /// Create an unchecked, pre-quoted `cmd.exe /D /V:OFF /S /C` request.
    #[cfg(any(windows, test))]
    #[must_use]
    pub(crate) fn windows_cmd(command_line: impl Into<String>) -> Self {
        Self {
            command: CommandKind::WindowsCmd(command_line.into()),
            args: Vec::new(),
            current_dir: None,
            env: Vec::new(),
            removed_env: Vec::new(),
            checked: false,
            log_arguments: false,
            timeout: None,
            output_log: OutputLog::Diagnostics,
        }
    }

    /// Append one command argument.
    #[must_use]
    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Append command arguments.
    #[must_use]
    pub fn args<S: AsRef<OsStr>>(mut self, args: &[S]) -> Self {
        self.args
            .extend(args.iter().map(|arg| arg.as_ref().to_os_string()));
        self
    }

    /// Set the command's working directory.
    #[must_use]
    pub fn current_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.current_dir = Some(dir.into());
        self
    }

    /// Add one environment variable override.
    #[must_use]
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Add environment variable overrides.
    #[must_use]
    pub fn envs<K: AsRef<OsStr>, V: AsRef<OsStr>>(mut self, env: &[(K, V)]) -> Self {
        self.env.extend(
            env.iter()
                .map(|(key, value)| (key.as_ref().to_os_string(), value.as_ref().to_os_string())),
        );
        self
    }

    /// Suppress selected inherited environment variables for this invocation.
    #[must_use]
    pub fn remove_inherited_env(mut self, keys: &[&str]) -> Self {
        self.removed_env.extend(keys.iter().map(OsString::from));
        self
    }

    /// Allow a non-zero exit status to be returned as an [`ExecResult`].
    #[must_use]
    pub const fn unchecked(mut self) -> Self {
        self.checked = false;
        self
    }

    /// Suppress arguments in diagnostics for commands whose argv may contain
    /// credentials or other sensitive values.
    #[must_use]
    pub const fn redact_arguments(mut self) -> Self {
        self.log_arguments = false;
        self
    }

    /// Choose which captured streams may appear in logs and error messages.
    #[must_use]
    pub(crate) const fn output_log(mut self, policy: OutputLog) -> Self {
        self.output_log = policy;
        self
    }

    /// Override the executor's default timeout for this invocation.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Return the executable name.
    #[must_use]
    pub fn program(&self) -> &OsStr {
        match &self.command {
            CommandKind::Program(program) => program,
            #[cfg(any(windows, test))]
            CommandKind::WindowsCmd(_) => OsStr::new("cmd"),
        }
    }

    /// Return the command arguments.
    #[must_use]
    pub fn arguments(&self) -> &[OsString] {
        &self.args
    }

    /// Return the configured working directory, if any.
    #[must_use]
    pub fn working_dir(&self) -> Option<&Path> {
        self.current_dir.as_deref()
    }

    /// Return the configured environment overrides.
    #[must_use]
    pub fn environment(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    /// Return whether a non-zero exit is an error.
    #[must_use]
    pub const fn is_checked(&self) -> bool {
        self.checked
    }

    pub(super) const fn timeout_override(&self) -> Option<Duration> {
        self.timeout
    }

    pub(super) const fn output_log_policy(&self) -> OutputLog {
        self.output_log
    }

    /// Return the pre-quoted Windows command line, when this is a `cmd.exe`
    /// request.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn windows_command_line(&self) -> Option<&str> {
        match &self.command {
            CommandKind::WindowsCmd(command_line) => Some(command_line),
            CommandKind::Program(_) => None,
        }
    }

    pub(super) fn label(&self) -> String {
        let program = render_command_token(self.program());
        let command = if self.args.is_empty() {
            program
        } else if self.log_arguments {
            format!(
                "{program} {}",
                self.args
                    .iter()
                    .map(|arg| render_command_token(arg))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        } else {
            format!("{program} [arguments redacted]")
        };
        match &self.current_dir {
            Some(dir) => format!("{command} (in {})", dir.display()),
            None => command,
        }
    }

    pub(super) fn into_command(self) -> Command {
        let mut command = match self.command {
            CommandKind::Program(program) => {
                let mut command = new_command(program);
                command.args(self.args);
                command
            }
            #[cfg(windows)]
            CommandKind::WindowsCmd(command_line) => {
                use std::os::windows::process::CommandExt as _;

                let mut command = new_command("cmd");
                command
                    .args(["/D", "/V:OFF", "/S", "/C"])
                    .raw_arg(command_line);
                command
            }
            #[cfg(all(test, not(windows)))]
            CommandKind::WindowsCmd(command_line) => {
                let mut command = new_command("cmd");
                command.args(["/D", "/V:OFF", "/S", "/C"]).arg(command_line);
                command
            }
        };
        if let Some(dir) = self.current_dir {
            command.current_dir(dir);
        }
        for key in INTERNAL_HANDOFF_ENV_VARS {
            command.env_remove(key);
        }
        for key in self.removed_env {
            command.env_remove(key);
        }
        command.envs(self.env);
        command
    }
}

fn render_command_token(value: &OsStr) -> String {
    let value = value.to_string_lossy();
    if !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "/._-:=,@+".contains(character))
    {
        value.into_owned()
    } else {
        format!("{value:?}")
    }
}
