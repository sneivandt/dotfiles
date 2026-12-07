//! Resolve the editor launcher and interpret its inventory and installation commands.
use std::collections::HashSet;

use anyhow::Result;

#[cfg(not(target_os = "windows"))]
use crate::infra::exec::CommandSpec;
use crate::infra::exec::{self, Executor};

#[cfg(target_os = "windows")]
const CODE_COMMANDS: [&str; 2] = ["code-insiders.cmd", "code.cmd"];
#[cfg(not(target_os = "windows"))]
const CODE_COMMANDS: [&str; 2] = ["code-insiders", "code"];

/// Query the full set of installed VS Code extension IDs in a single command.
///
/// Returns a `HashSet` of **lower-cased** extension IDs.
///
/// # Errors
///
/// Returns an error if the VS Code command fails to execute, cannot be found,
/// or exits with a non-zero status code.
pub(super) fn get_installed_extensions(
    code_cmd: &str,
    executor: &dyn Executor,
) -> Result<HashSet<String>> {
    let result = run_code_cmd(code_cmd, &["--list-extensions"], executor)?;
    if !result.success {
        anyhow::bail!(
            "code --list-extensions failed (exit {:?}): {}",
            result.code,
            result.stderr.trim()
        );
    }
    Ok(result
        .stdout
        .lines()
        .map(|line| line.trim().to_lowercase())
        .filter(|id| !id.is_empty())
        .collect())
}

/// Request one installation. A successful command is not proof of installation.
pub(super) fn request_install(code_cmd: &str, id: &str, executor: &dyn Executor) -> Result<()> {
    let result = run_code_cmd(code_cmd, &["--install-extension", id, "--force"], executor)?;
    if !result.success {
        let exit = result
            .code
            .map_or_else(|| "unknown".to_string(), |code| code.to_string());
        anyhow::bail!(
            "{code_cmd} failed to install {id} (exit {exit}); stdout: {}; stderr: {}",
            nonempty_output(&result.stdout),
            nonempty_output(&result.stderr)
        )
    }
    Ok(())
}

fn nonempty_output(output: &str) -> &str {
    let output = output.trim();
    if output.is_empty() { "<empty>" } else { output }
}

/// Find the VS Code CLI command, preferring Code Insiders.
///
/// Windows installations include both an extensionless POSIX shell script and
/// a `.cmd` launcher in the same directory. The Windows command must include
/// the extension and be resolved to an absolute path because the launcher uses
/// `%~dp0` to locate the adjacent VS Code executable.
///
/// # Errors
///
/// Returns an error if an available launcher cannot be resolved. That failure
/// must not silently select a different VS Code installation.
pub(super) fn find_code_command(
    executor: &dyn Executor,
    skip_insiders: impl Fn(&std::path::Path) -> Result<bool>,
) -> Result<Option<String>> {
    for command in CODE_COMMANDS {
        if executor.which(command) {
            let path = executor.which_path(command)?;
            if command == CODE_COMMANDS[0] && skip_insiders(&path)? {
                continue;
            }
            return Ok(Some(path.to_string_lossy().into_owned()));
        }
    }
    Ok(None)
}

/// A tracked Insiders launcher can survive removal of the editor package.
#[cfg(target_os = "linux")]
pub(crate) fn managed_insiders_unavailable(
    path: &std::path::Path,
    root: &std::path::Path,
    home: &std::path::Path,
) -> Result<bool> {
    insiders_unavailable(path, root, home, || {
        std::fs::metadata("/usr/bin/code-insiders")
    })
}

#[cfg(not(target_os = "linux"))]
#[expect(clippy::unnecessary_wraps, reason = "matches the fallible Linux probe")]
pub(crate) const fn managed_insiders_unavailable_non_linux(
    _path: &std::path::Path,
    _root: &std::path::Path,
    _home: &std::path::Path,
) -> Result<bool> {
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
pub(crate) use managed_insiders_unavailable_non_linux as managed_insiders_unavailable;

#[cfg(target_os = "linux")]
fn insiders_unavailable(
    path: &std::path::Path,
    root: &std::path::Path,
    home: &std::path::Path,
    probe_backing: impl FnOnce() -> std::io::Result<std::fs::Metadata>,
) -> Result<bool> {
    use anyhow::Context as _;
    use std::os::unix::fs::PermissionsExt as _;
    if !is_managed_insiders(path, root, home) {
        return Ok(false);
    }
    match probe_backing() {
        Ok(meta) => {
            anyhow::ensure!(
                meta.is_file() && meta.permissions().mode() & 0o111 != 0,
                "managed Insiders launcher requires an executable /usr/bin/code-insiders"
            );
            Ok(false)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => {
            Err(error).context("checking /usr/bin/code-insiders for managed Insiders launcher")
        }
    }
}

#[cfg(target_os = "linux")]
fn is_managed_insiders(
    path: &std::path::Path,
    root: &std::path::Path,
    home: &std::path::Path,
) -> bool {
    let source = root.join("symlinks/local/bin/code-insiders");
    if let Ok(expected) = source.canonicalize()
        && path.canonicalize().is_ok_and(|found| found == expected)
    {
        return true;
    }
    // Removal can materialize the managed shim while keeping its exact bytes.
    path == home.join(".local/bin/code-insiders")
        && std::fs::read(&source)
            .is_ok_and(|expected| std::fs::read(path).is_ok_and(|contents| contents == expected))
}

/// Run a VS Code CLI command. On Windows, `.cmd` wrappers need `cmd.exe /C`.
///
/// # Errors
///
/// Returns an error if the command execution fails or if the command cannot be found.
fn run_code_cmd(cmd: &str, args: &[&str], executor: &dyn Executor) -> Result<exec::ExecResult> {
    #[cfg(target_os = "windows")]
    {
        exec::windows::CmdCommand::new(cmd)
            .args(args)
            .run_unchecked(executor)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(executor.execute(CommandSpec::new(cmd).args(args).unchecked())?)
    }
}

#[cfg(test)]
#[path = "tests/launcher.rs"]
mod tests;
