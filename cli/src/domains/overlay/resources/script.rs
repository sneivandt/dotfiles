//! Overlay script resource.
//!
//! Runs custom scripts from a private overlay repository.  Scripts follow a
//! convention-based interface:
//!
//! - **Check**: Run the script with `--check`.  Exit code 0 means the resource
//!   is in the correct state; exit code 1 means it needs to be applied; any
//!   other non-zero status is treated as a check failure.
//! - **Apply**: Run the script with no arguments to apply the desired state.
//! - **Dry-run**: Run the script with `--dryrun` to preview changes without
//!   mutating state.
//! - **Remove**: Run the script with `--remove` to undo the applied state.
//!
//! Dry-run safety is cooperative for these opaque external scripts: the engine
//! passes `--check` and `--dryrun`, but cannot prevent a script from mutating
//! state if it violates that contract.
//!
//! `PowerShell` scripts (`.ps1`) are invoked via `pwsh`/`powershell`, shell
//! scripts (`.sh`) are invoked via `sh`.
use anyhow::{Context as _, Result, bail};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::engine::resource::ResourceError;
use crate::engine::{
    IntrinsicState, RemovableResource, Resource, ResourceChange, ResourceResult, ResourceState,
};
use crate::infra::exec::{CommandSpec, Executor};

/// A resource that runs a custom script from an overlay repository.
#[derive(Debug)]
pub(crate) struct ScriptResource {
    /// Human-readable name for this script.
    name: String,
    /// Absolute path to the script file.
    script_path: PathBuf,
    /// Working directory for script execution (overlay root).
    working_dir: PathBuf,
    /// Command executor.
    executor: Arc<dyn Executor>,
}

impl ScriptResource {
    /// Create a new script resource.
    #[must_use]
    pub(crate) fn new(
        name: String,
        script_path: PathBuf,
        working_dir: PathBuf,
        executor: Arc<dyn Executor>,
    ) -> Self {
        Self {
            name,
            script_path,
            working_dir,
            executor,
        }
    }

    /// Build a script resource from a config entry and overlay root.
    ///
    /// # Errors
    ///
    /// Returns an error when the configured script path is absolute or escapes
    /// the overlay root.
    pub(crate) fn from_entry(
        entry: &crate::domains::overlay::config::scripts::ScriptEntry,
        overlay_root: &Path,
        executor: Arc<dyn Executor>,
    ) -> Result<Self> {
        let script_path =
            crate::domains::overlay::config::scripts::resolve_script_path(entry, overlay_root)?;
        Ok(Self::new(
            entry.name.clone(),
            script_path,
            overlay_root.to_path_buf(),
            executor,
        ))
    }

    /// Run the script in apply mode and return its captured stdout.
    ///
    /// # Errors
    ///
    /// Returns an error when the script path is invalid, its interpreter is
    /// unavailable, or execution fails.
    pub(crate) fn apply_with_output(&self) -> Result<(ResourceChange, String)> {
        self.execute(ScriptMode::Apply)
    }

    /// Run the script in dry-run mode and return its captured stdout.
    ///
    /// # Errors
    ///
    /// Returns an error when the script path is invalid, its interpreter is
    /// unavailable, or execution fails.
    pub(crate) fn preview_with_output(&self) -> Result<(ResourceChange, String)> {
        self.execute(ScriptMode::DryRun)
    }

    /// Remove the script's managed state and return its captured stdout.
    ///
    /// # Errors
    ///
    /// Returns an error when the script cannot be run or removal fails.
    pub(crate) fn remove_with_output(&self) -> Result<(ResourceChange, String)> {
        self.execute(ScriptMode::Remove)
    }

    /// Build the complete command request for a mode.
    fn command(&self, flag: Option<&str>) -> Result<CommandSpec> {
        let (interpreter, fixed_args) = interpreter_args_for(&self.script_path, &*self.executor)?;
        let mut command = CommandSpec::new(interpreter)
            .args(&fixed_args)
            .arg(&self.script_path)
            .current_dir(&self.working_dir);
        if let Some(flag) = flag {
            command = command.arg(flag);
        }
        Ok(command)
    }

    fn execute(&self, mode: ScriptMode) -> Result<(ResourceChange, String)> {
        match self.inspect_script_file()? {
            ScriptPathState::File => {}
            ScriptPathState::Missing => {
                bail!("script not found: {}", self.script_path.display());
            }
            ScriptPathState::NotAFile => {
                bail!("script path is not a file: {}", self.script_path.display());
            }
        }
        self.ensure_script_path_within_working_dir()?;

        let result = self
            .executor
            .execute(self.command(mode.flag())?)
            .with_context(|| format!("{} script: {}", mode.action(), self.name))?;

        Ok((ResourceChange::Applied, result.stdout))
    }
}

#[derive(Debug, Clone, Copy)]
enum ScriptMode {
    Apply,
    DryRun,
    Remove,
}

impl ScriptMode {
    const fn flag(self) -> Option<&'static str> {
        match self {
            Self::Apply => None,
            Self::DryRun => Some("--dryrun"),
            Self::Remove => Some("--remove"),
        }
    }

    const fn action(self) -> &'static str {
        match self {
            Self::Apply => "running",
            Self::DryRun => "dry-run",
            Self::Remove => "removing",
        }
    }
}

impl Resource for ScriptResource {
    fn description(&self) -> String {
        self.name.clone()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        self.execute(ScriptMode::Apply)
            .map(|(change, _output)| change)
            .map_err(ResourceError::from)
    }
}

impl RemovableResource for ScriptResource {
    fn remove(&self) -> ResourceResult<ResourceChange> {
        self.remove_with_output()
            .map(|(change, _output)| change)
            .map_err(ResourceError::from)
    }
}

impl IntrinsicState for ScriptResource {
    fn current_state(&self) -> ResourceResult<ResourceState> {
        self.check("--check")
    }
}

impl ScriptResource {
    pub(crate) fn check_removal_state(&self) -> ResourceResult<ResourceState> {
        self.check("--check-remove")
    }

    fn check(&self, flag: &str) -> ResourceResult<ResourceState> {
        match self.inspect_script_file()? {
            ScriptPathState::File => {}
            ScriptPathState::Missing => {
                return Ok(ResourceState::Invalid {
                    reason: format!("script not found: {}", self.script_path.display()),
                });
            }
            ScriptPathState::NotAFile => {
                return Ok(ResourceState::Invalid {
                    reason: format!("script path is not a file: {}", self.script_path.display()),
                });
            }
        }
        self.ensure_script_path_within_working_dir()?;

        let result = self
            .executor
            .execute(self.command(Some(flag))?.unchecked())
            .with_context(|| format!("checking script state: {}", self.name))?;

        match (result.success, result.code) {
            (true, _) => Ok(ResourceState::Correct),
            (false, Some(1)) => Ok(ResourceState::Missing),
            (false, code) => Ok(ResourceState::Unknown {
                reason: format_check_failure(&self.name, code, &result.stdout, &result.stderr),
            }),
        }
    }
}

enum ScriptPathState {
    File,
    Missing,
    NotAFile,
}

impl ScriptResource {
    fn inspect_script_file(&self) -> Result<ScriptPathState> {
        match std::fs::metadata(&self.script_path) {
            Ok(metadata) if metadata.is_file() => Ok(ScriptPathState::File),
            Ok(_) => Ok(ScriptPathState::NotAFile),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(ScriptPathState::Missing)
            }
            Err(error) => Err(error)
                .with_context(|| format!("inspect script path: {}", self.script_path.display())),
        }
    }

    fn ensure_script_path_within_working_dir(&self) -> Result<()> {
        ensure_script_path_within(&self.working_dir, &self.script_path)
    }
}

/// Determine the interpreter and fixed arguments for an overlay script.
///
/// # Errors
///
/// Returns an error when a PowerShell script cannot be run on the current
/// platform because the required shell is unavailable.
pub(crate) fn interpreter_args_for(
    script_path: &Path,
    executor: &dyn Executor,
) -> Result<(&'static str, Vec<&'static str>)> {
    let ext = script_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    if ext.eq_ignore_ascii_case("ps1") {
        let shell = powershell_interpreter(executor)?;
        Ok((
            shell,
            vec![
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ],
        ))
    } else {
        Ok(("sh", vec![]))
    }
}

fn powershell_interpreter(executor: &dyn Executor) -> Result<&'static str> {
    if executor.which("pwsh") {
        return Ok("pwsh");
    }
    if cfg!(windows) && executor.which("powershell") {
        return Ok("powershell");
    }

    let reason = if cfg!(windows) {
        "PowerShell scripts require 'pwsh' or 'powershell' on Windows"
    } else {
        "PowerShell scripts require 'pwsh' on non-Windows platforms"
    };
    Err(ResourceError::not_supported(reason).into())
}

/// Ensure the resolved script path is inside the overlay root.
///
/// # Errors
///
/// Returns an error when either path cannot be canonicalized or the script
/// resolves outside the overlay root.
pub(crate) fn ensure_script_path_within(working_dir: &Path, script_path: &Path) -> Result<()> {
    let root = working_dir
        .canonicalize()
        .with_context(|| format!("resolve overlay root: {}", working_dir.display()))?;
    let script = script_path
        .canonicalize()
        .with_context(|| format!("resolve script path: {}", script_path.display()))?;

    if !script.starts_with(&root) {
        bail!(
            "script path escapes overlay root: {} is outside {}",
            script.display(),
            root.display()
        );
    }

    Ok(())
}

fn format_check_failure(name: &str, code: Option<i32>, stdout: &str, stderr: &str) -> String {
    let status = code.map_or_else(
        || "terminated by signal".to_string(),
        |c| format!("exit {c}"),
    );
    let stdout = stdout.trim();
    let stderr = stderr.trim();
    let detail = match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => "no output".to_string(),
        (false, true) => format!("stdout: {stdout}"),
        (true, false) => stderr.to_string(),
        (false, false) => format!("stdout: {stdout}; stderr: {stderr}"),
    };
    format!("script check failed for {name} ({status}): {detail}")
}

#[cfg(test)]
#[path = "../tests/script.rs"]
mod tests;
