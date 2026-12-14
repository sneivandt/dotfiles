//! Task: install the CLI launcher script.
//!
//! Creates a small script in `~/.local/bin/` that delegates to the
//! repository's wrapper (`dotfiles.sh` or `dotfiles.ps1`), allowing the
//! user to run `dotfiles` from any directory.
//!
//! The installed launcher format follows the target OS.

use crate::domains::dotfiles::resources::launcher::{LauncherResource, LauncherType};
use crate::engine::{
    Context, ProcessOpts, Task, TaskMeta, TaskResult, process_resources, process_resources_remove,
};

/// Install the CLI launcher script in `~/.local/bin`.
#[derive(Debug)]
pub(crate) struct InstallLauncher;

impl Task for InstallLauncher {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Launcher").with_selector("launcher")
    }

    fn run(&self, ctx: &Context) -> anyhow::Result<TaskResult> {
        let launcher_type = LauncherType::detect(ctx.platform());
        let resource = LauncherResource::new(launcher_type, ctx.root(), ctx.home());
        process_resources(
            ctx,
            std::iter::once(resource),
            &ProcessOpts::strict("install"),
        )
    }
}

/// Remove the CLI launcher script from `~/.local/bin`.
#[derive(Debug)]
pub(crate) struct UninstallLauncher;

impl Task for UninstallLauncher {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Launcher").with_selector("launcher")
    }

    fn run(&self, ctx: &Context) -> anyhow::Result<TaskResult> {
        let launcher_type = LauncherType::detect(ctx.platform());
        let resource = LauncherResource::new(launcher_type, ctx.root(), ctx.home());
        let mut resources = vec![resource];
        if launcher_type == LauncherType::Sh {
            resources.push(LauncherResource::new(
                LauncherType::Pwsh,
                ctx.root(),
                ctx.home(),
            ));
        }
        process_resources_remove(ctx, resources, "remove")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::exec::MockExecutor;
    use crate::infra::logging::Logger;
    use crate::infra::platform::{Os, Platform};
    use crate::test_helpers::assert_task_changed;
    use std::sync::Arc;

    #[test]
    fn uninstall_launcher_on_linux_removes_both_sh_and_pwsh_launchers() {
        let root = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let ctx = Context::from_raw(
            root.path().to_path_buf(),
            None,
            Platform::new(Os::Linux, false),
            Arc::new(Logger::test()),
            Arc::new(MockExecutor::new()),
            home.path().to_path_buf(),
            crate::engine::ContextOpts::default(),
        );
        let sh = LauncherResource::new(LauncherType::Sh, ctx.root(), ctx.home());
        let pwsh = LauncherResource::new(LauncherType::Pwsh, ctx.root(), ctx.home());
        crate::engine::Resource::apply(&sh).unwrap();
        crate::engine::Resource::apply(&pwsh).unwrap();
        let sh_path = home.path().join(".local/bin/dotfiles");
        let pwsh_path = home.path().join(".local/bin/dotfiles.cmd");
        assert!(sh_path.exists() && pwsh_path.exists());

        let result = UninstallLauncher.run(&ctx).unwrap();
        assert_task_changed(&result);
        assert!(!sh_path.exists());
        assert!(!pwsh_path.exists());
    }
}
