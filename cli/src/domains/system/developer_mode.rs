//! Task: enable Windows Developer Mode.

use anyhow::Result;

use crate::domains::system::resources::developer_mode::DeveloperModeResource;
use crate::engine::{Context, ProcessOpts, Task, TaskMeta, TaskResult, run_resource_task};

/// Enable Windows Developer Mode (allows symlink creation without admin).
#[derive(Debug)]
pub(crate) struct EnableDeveloperMode;

const NAME: &str = "Developer Mode";

impl Task for EnableDeveloperMode {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("developer-mode")
    }

    fn applies_to(&self, platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
        platform.is_windows()
    }

    /// Writing `HKLM\...\AppModelUnlock` is the one Windows mutation in the
    /// catalog that genuinely requires an administrator token.
    ///
    /// Returns `false` once the flag is set, so only the first install on a
    /// machine ever plans elevation.
    fn needs_elevation(&self, ctx: &Context) -> bool {
        ctx.platform().is_windows()
            && !ctx.is_elevated()
            // Report discovery failures through current_state in the parent;
            // unknown state is not permission to request UAC.
            && crate::infra::platform::developer_mode_flag().is_ok_and(|flag| !flag.enabled())
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        run_resource_task(
            ctx,
            vec![DeveloperModeResource::new()],
            &ProcessOpts::lenient("enable"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Task;
    use crate::test_helpers::{make_linux_context, make_windows_context};
    use std::path::PathBuf;

    #[test]
    fn should_run_false_on_linux() {
        let ctx = make_linux_context(PathBuf::from("/tmp"), None);
        assert!(!EnableDeveloperMode.should_run(&ctx));
    }

    #[test]
    fn should_run_true_on_windows() {
        let ctx = make_windows_context(PathBuf::from("/tmp"), None);
        assert!(EnableDeveloperMode.should_run(&ctx));
    }

    #[test]
    fn needs_elevation_false_on_linux() {
        let ctx = make_linux_context(PathBuf::from("/tmp"), None);
        assert!(
            !EnableDeveloperMode.needs_elevation(&ctx),
            "developer mode is a Windows-only concept"
        );
    }

    #[test]
    #[cfg(not(windows))]
    fn needs_elevation_true_on_windows_when_developer_mode_is_unset() {
        let ctx = make_windows_context(PathBuf::from("/tmp"), None);
        // Off Windows the flag can never be observed as set and the process is
        // never elevated, so this exercises the first-run branch.
        assert!(
            EnableDeveloperMode.needs_elevation(&ctx),
            "an unset developer mode flag must plan elevation"
        );
    }
}
