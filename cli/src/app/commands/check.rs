//! Check command implementation.
use anyhow::Result;
use std::sync::Arc;

use super::{InterruptInstaller, RuntimePolicy};
use crate::app::cli::CheckOpts;
use crate::app::filter::apply_task_filters;
use crate::app::validation::{
    ValidateApmPlugins, ValidateConfigDiagnostics, ValidateConfigFiles, ValidateSymlinkSources,
};
use crate::engine::RegisteredTask;
use crate::infra::logging::Logger;

/// Run repository validation checks.
///
/// # Errors
///
/// Returns an error if profile resolution or configuration validation fails.
pub(crate) fn run(
    runtime: &RuntimePolicy<'_>,
    opts: &CheckOpts,
    log: &Arc<Logger>,
    token: &crate::engine::CancellationToken,
    interrupts: &mut InterruptInstaller<'_>,
) -> Result<()> {
    super::record_scope(log, opts, false, false);
    let (runner, recovery_pending) =
        super::CommandRunner::for_check(runtime, log, token, interrupts)?;
    let tasks = validation_tasks(runner.store().aggregate.clone());
    let filtered = apply_task_filters(&tasks, &opts.only, &opts.skip, false, log)?;
    runner.run_with_failure(
        filtered,
        recovery_pending.then_some("the checkout needs merge recovery"),
    )
}

/// Build the complete task set used by the `check` command.
#[must_use]
pub(crate) fn validation_tasks(
    handle: crate::infra::ConfigHandle<crate::app::config::Config>,
) -> Vec<RegisteredTask> {
    vec![
        RegisteredTask::new(ValidateConfigDiagnostics::new(handle.clone())),
        RegisteredTask::new(ValidateSymlinkSources::new(handle)),
        RegisteredTask::new(ValidateConfigFiles),
        RegisteredTask::new(ValidateApmPlugins),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::env::MapEnv;

    #[test]
    fn check_with_pending_merge_recovery_fails_summary_without_reporting_pass() {
        let root = tempfile::tempdir_in(".").unwrap();
        let repo = git2::Repository::init(root.path()).unwrap();
        let conf = root.path().join("conf");
        std::fs::create_dir(&conf).unwrap();
        for file in crate::app::config::REQUIRED_CONFIG_FILES {
            std::fs::write(conf.join(file), "").unwrap();
        }
        std::fs::write(
            repo.path().join("dotfiles-merge-in-progress"),
            "before a\nintended b\n",
        )
        .unwrap();

        let home = tempfile::tempdir_in(".").unwrap();
        let env = MapEnv::new()
            .with("HOME", home.path())
            .with("USERPROFILE", home.path())
            .with("DOTFILES_PROFILE", "base");
        let mut global = super::super::tests::global(&[]);
        global.root = Some(root.path().to_path_buf());
        let runtime = RuntimePolicy::new(&global, false, env.into_handle(), false, false);
        let log = Arc::new(Logger::new_in("check", &home.path().join("logs")));
        let token = crate::engine::CancellationToken::new();
        let mut interrupts = InterruptInstaller::noop();
        let opts = CheckOpts::default();

        let error = run(&runtime, &opts, &log, &token, &mut interrupts)
            .expect_err("pending merge recovery must fail dot check");
        assert!(
            error
                .to_string()
                .contains("the checkout needs merge recovery"),
            "{error:#}"
        );

        let lines = log.captured_lines();
        let summary = lines.last().expect("check must print a summary line");
        assert!(
            summary.starts_with("Failed · "),
            "pending merge recovery must render a failed summary, not a passing one: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("Unverified repository merge")),
            "expected merge recovery warning: {lines:?}"
        );
    }
}
