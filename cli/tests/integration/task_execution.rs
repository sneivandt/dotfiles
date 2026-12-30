//! Integration tests that exercise task execution against a real filesystem.
//!
//! Unlike the structural tests in `up_command.rs` (which verify task lists,
//! names, and dependency graphs), these tests call `task.run(&ctx)` and
//! `tasks::execute()` to validate that the full config-load → task-execution →
//! filesystem-outcome pipeline works correctly.

use crate::common;

use dotfiles_cli::testing as test_api;
#[cfg(unix)]
use test_api::tasks::files::chmod::ApplyFilePermissions;
#[cfg(unix)]
use test_api::tasks::files::symlinks::{InstallSymlinks, UninstallSymlinks};
use test_api::tasks::git::git_config::ConfigureGit;
use test_api::tasks::{self, Task, TaskResult};

#[track_caller]
fn assert_task_batch(task: &dyn Task, ctx: &tasks::Context, changed: u32, current: u32) {
    let result = task.run(ctx).unwrap();
    let TaskResult::Batch(stats) = result else {
        panic!("expected a resource batch, got {result:?}");
    };
    common::assert_counts(&stats, changed, current, 0);
}

/// The desktop profile should pick up symlinks from both `[base]` and
/// `[desktop]` sections in the config.
#[cfg(unix)]
#[test]
fn symlinks_install_desktop_profile_includes_both_sections() {
    let test = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            include_str!("../fixtures/desktop_profile.toml"),
        )
        .with_symlink_source("bashrc")
        .with_symlink_source("config/Code/User/settings.json")
        .build();

    let ec = test.make_context("desktop");
    assert_task_batch(&InstallSymlinks::new(ec.store.symlinks), &ec.ctx, 2, 0);

    assert!(
        ec.ctx
            .home()
            .join(".bashrc")
            .symlink_metadata()
            .unwrap()
            .is_symlink(),
        "base-section symlink should be installed"
    );
    assert!(
        ec.ctx
            .home()
            .join(".config/Code/User/settings.json")
            .symlink_metadata()
            .unwrap()
            .is_symlink(),
        "desktop-section symlink should be installed"
    );
}

#[cfg(unix)]
#[test]
fn chmod_apply_repeat_and_dry_run_preserve_permissions() {
    use std::os::unix::fs::PermissionsExt as _;

    let test = common::TestContextBuilder::new()
        .with_config_file(
            "chmod.toml",
            "[base]\npermissions = [{ path = \"ssh/config\", mode = \"600\" }]\n",
        )
        .build();
    let ec = test.make_context("base");
    let target = ec.ctx.home().join(".ssh/config");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "Host *\n").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();
    let mode = || target.metadata().unwrap().permissions().mode() & 0o777;
    let task = ApplyFilePermissions::new(ec.store.chmod);

    assert_task_batch(&task, &ec.ctx.with_dry_run(true), 1, 0);
    assert_eq!(mode(), 0o644, "preview must not chmod");
    assert_task_batch(&task, &ec.ctx, 1, 0);
    assert_eq!(mode(), 0o600, "apply configured permissions");
    assert_task_batch(&task, &ec.ctx, 0, 1);
    assert_eq!(mode(), 0o600, "repeat must preserve applied permissions");
}

#[test]
fn git_config_converges_without_mutating_dry_runs_or_current_values() {
    let test = common::TestContextBuilder::new()
        .with_config_file("git-config.toml", "[base]\ncore.autocrlf = \"false\"\n")
        .build();
    let ec = test.make_context("base");
    let path = ec.ctx.home().join("gitconfig");
    std::fs::write(&path, "").unwrap();
    let config = || git2::Config::open(&path).unwrap();
    let task = ConfigureGit::with_config_path(ec.store.git_settings, path.clone());

    assert_task_batch(&task, &ec.ctx.with_dry_run(true), 1, 0);
    assert_eq!(std::fs::read(&path).unwrap(), b"", "preview must not write");
    assert_eq!(
        config().get_string("core.autocrlf").unwrap_err().code(),
        git2::ErrorCode::NotFound,
        "absence must not hide a config read error"
    );

    config().set_str("core.autocrlf", "true").unwrap();
    assert_task_batch(&task, &ec.ctx, 1, 0);
    assert_eq!(config().get_string("core.autocrlf").unwrap(), "false");
    let applied = std::fs::read(&path).unwrap();
    assert_task_batch(&task, &ec.ctx, 0, 1);
    assert_eq!(config().get_string("core.autocrlf").unwrap(), "false");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        applied,
        "current config must not be rewritten"
    );
}

/// Running filesystem-safe install tasks in dry-run mode against a minimal
/// config must not produce any failures. This validates the config → task →
/// resource pipeline without side effects.
///
/// Tasks that require an executor (packages, shell, git operations) are
/// excluded — they are not filesystem-only and would panic on the stub.
const FILESYSTEM_TASKS: &[&str] = &["symlinks", "git-hooks", "git"];

#[test]
fn dry_run_pipeline_produces_no_failures() {
    let test = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            include_str!("../fixtures/base_profile.toml"),
        )
        .with_symlink_source("bashrc")
        .with_hook_source("pre-commit", "#!/bin/sh\nexit 0\n")
        .with_git_hooks_dir()
        .with_config_file("git-config.toml", "[base]\ncore.autocrlf = \"false\"\n")
        .build();

    let ec = test.make_dry_run_context("base");

    let git_config = ec.ctx.home().join(".gitconfig");
    let original = "[core]\n\tautocrlf = true\n";
    std::fs::write(&git_config, original).unwrap();
    let mut executed = Vec::new();
    for mut task in tasks::all_update_tasks(&ec.store) {
        let selector = task.selector().to_owned();
        if FILESYSTEM_TASKS.contains(&selector.as_str()) {
            if selector == "git" {
                // Native libgit2 is not scoped by Context's injected HOME.
                task = tasks::RegisteredTask::new(ConfigureGit::with_config_path(
                    ec.store.git_settings.clone(),
                    git_config.clone(),
                ));
            }
            assert!(task.should_run(&ec.ctx), "{selector} must be applicable");
            assert_eq!(
                tasks::execute(task.task(), &ec.ctx),
                test_api::logging::TaskStatus::DryRun,
                "{selector} must plan a real change",
            );
            executed.push(selector);
        }
    }
    executed.sort_unstable();
    assert_eq!(
        executed,
        ["git", "git-hooks", "symlinks"],
        "all intended pipeline tasks must execute"
    );
    assert_eq!(ec.log.failure_count(), 0);
    assert!(
        ec.ctx.home().join(".bashrc").symlink_metadata().is_err(),
        "preview must not create a home link"
    );
    assert!(
        !test.root_path().join(".git/hooks/pre-commit").exists(),
        "preview must not install a hook"
    );
    assert_eq!(
        std::fs::read_to_string(git_config).unwrap(),
        original,
        "preview must not rewrite Git config"
    );
}

/// Offline enablement must survive materialization and removal of the checkout.
#[cfg(unix)]
#[test]
fn offline_service_survives_symlink_uninstall_and_checkout_removal() {
    use test_api::exec::{CommandSpec, ExecError, ExecResult, Executor};
    use test_api::tasks::system::systemd_units::ConfigureSystemd;

    #[derive(Debug)]
    struct OfflineSystemdExecutor;

    impl Executor for OfflineSystemdExecutor {
        fn execute(&self, spec: CommandSpec) -> Result<ExecResult, ExecError> {
            common::StubExecutor.execute(spec)
        }

        fn which(&self, program: &str) -> bool {
            program == "systemctl"
        }

        fn which_path(&self, program: &str) -> anyhow::Result<std::path::PathBuf> {
            common::StubExecutor.which_path(program)
        }
    }

    let source = "config/systemd/user/example.service";
    let test = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[linux]\nsymlinks = [\"config/systemd/user/example.service\"]\n",
        )
        .with_config_file(
            "systemd-units.toml",
            "[linux]\nunits = [\"example.service\"]\n",
        )
        .with_symlink_source_content(
            source,
            "[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=default.target\n",
        )
        .build();
    let ec = test.make_context_with_executor(
        "base",
        test_api::platform::Platform {
            os: test_api::platform::Os::Linux,
            is_arch: false,
            is_wsl: false,
        },
        tasks::ContextOpts {
            dry_run: false,
            parallel: false,
            is_ci: Some(false),
        },
        std::sync::Arc::new(OfflineSystemdExecutor),
    );
    let ctx = ec.ctx.with_env(
        test_api::env::MapEnv::new()
            .with("DOTFILES_PROVISIONING", "arch-chroot")
            .into_handle(),
    );
    assert_task_batch(&InstallSymlinks::new(ec.store.symlinks.clone()), &ctx, 1, 0);
    let task = ConfigureSystemd::new(ec.store.units.clone());
    let link = ctx
        .home()
        .join(".config/systemd/user/default.target.wants/example.service");
    assert_task_batch(&task, &ctx.with_dry_run(true), 1, 0);
    assert!(!link.is_symlink(), "dry-run must not enable the unit");
    assert_task_batch(&task, &ctx, 1, 0);
    assert_task_batch(&task, &ctx, 0, 1);
    assert_task_batch(&UninstallSymlinks::new(ec.store.symlinks), &ctx, 1, 0);
    let materialized = ctx.home().join(".config/systemd/user/example.service");
    assert!(materialized.is_file() && !materialized.is_symlink());
    std::fs::remove_dir_all(test.root_path().join("symlinks")).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), materialized);
    assert_eq!(
        std::fs::read_to_string(&link).unwrap(),
        std::fs::read_to_string(&materialized).unwrap()
    );
    assert_task_batch(&task, &ctx, 0, 1);
}
