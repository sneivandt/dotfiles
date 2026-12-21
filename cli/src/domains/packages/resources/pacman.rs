//! Pacman package provider.

use anyhow::{Context as _, Result};

use super::package::{InstalledPackages, PackageManager};
use crate::infra::exec::{CommandSpec, Executor};

#[cfg(unix)]
fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

#[cfg(not(unix))]
const fn is_root() -> bool {
    false
}

pub(super) fn install_command(names: &[&str], executor: &dyn Executor) -> Result<CommandSpec> {
    let command = if is_root() {
        CommandSpec::new("pacman")
    } else {
        anyhow::ensure!(
            executor.which("sudo"),
            "sudo not found; run as root or install/configure sudo before installing packages"
        );
        CommandSpec::new("sudo").arg("pacman")
    };
    Ok(command
        .args(&["-Syu", "--needed", "--noconfirm"])
        .args(names))
}

pub(super) fn query_installed(executor: &dyn Executor) -> Result<InstalledPackages> {
    let result = executor
        .execute(CommandSpec::new("pacman").arg("-Q"))
        .context("querying installed pacman packages")?;
    let names = result
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect();
    Ok(InstalledPackages::new(PackageManager::Pacman, names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::exec::{ExecError, ExecResult, MockExecutor};

    #[test]
    fn query_names_extracts_first_tokens_and_ignores_blank_lines() {
        let mut mock = MockExecutor::new();
        mock.expect_execute()
            .once()
            .withf(|spec| {
                spec.program() == "pacman" && spec.arguments() == ["-Q"] && spec.is_checked()
            })
            .returning(|_| Ok(ExecResult::success("git 2.51.0\n\nbase-devel 1-2\nvim\n")));

        let names = query_installed(&mock).unwrap();

        assert_eq!(
            names,
            InstalledPackages::new(
                PackageManager::Pacman,
                ["git", "base-devel", "vim"].map(String::from).into(),
            )
        );
    }

    #[test]
    fn query_names_includes_exit_code_and_stderr_on_failure() {
        let mut mock = MockExecutor::new();
        mock.expect_execute().once().returning(|_| {
            Err(ExecError::non_zero(
                "pacman -Q",
                ExecResult::failure("", "database lock held", Some(42)),
            ))
        });

        let err = query_installed(&mock).unwrap_err();
        let message = format!("{err:#}");

        assert!(
            message.contains("querying installed pacman packages"),
            "message: {message}"
        );
        assert!(message.contains("42"), "message: {message}");
        assert!(message.contains("database lock held"), "message: {message}");
    }

    #[test]
    fn pacman_invocation_requires_sudo_for_non_root_users() {
        if is_root() {
            return;
        }

        let mut mock = MockExecutor::new();
        mock.expect_which()
            .once()
            .withf(|program| program == "sudo")
            .returning(|_| false);

        let err = install_command(&["git"], &mock).unwrap_err();

        assert!(err.to_string().contains("sudo not found"));
    }

    #[test]
    fn pacman_invocation_uses_sudo_for_non_root_users_when_available() {
        if is_root() {
            return;
        }

        let mut mock = MockExecutor::new();
        mock.expect_which()
            .once()
            .withf(|program| program == "sudo")
            .returning(|_| true);

        let command = install_command(&["git", "vim"], &mock).unwrap();

        assert_eq!(command.program(), "sudo");
        assert_eq!(
            command.arguments(),
            ["pacman", "-Syu", "--needed", "--noconfirm", "git", "vim"]
        );
    }

    #[test]
    fn pacman_invocation_uses_host_config() {
        let mut mock = MockExecutor::new();
        if !is_root() {
            mock.expect_which()
                .once()
                .withf(|program| program == "sudo")
                .returning(|_| true);
        }

        let command = install_command(&["git"], &mock).unwrap();
        let (program, args) = (command.program(), command.arguments());

        if is_root() {
            assert_eq!(program, "pacman");
            assert_eq!(args, ["-Syu", "--needed", "--noconfirm", "git"]);
        } else {
            assert_eq!(program, "sudo");
            assert_eq!(args, ["pacman", "-Syu", "--needed", "--noconfirm", "git"]);
        }
    }
}
