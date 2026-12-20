//! End-to-end convergence against a temporary repository and home.
//!
//! Exercise configuration loading, real task execution, dry-run safety,
//! repeated installation, and conservative removal without system commands.

use crate::common;

#[test]
fn ambiguous_copilot_members_survive_preview_apply_and_retry() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "agent-settings.toml",
            "[base.copilot]\nmodel = 'requested'\nfooter.showBranch = true\n",
        )
        .build();
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join(".copilot/settings.json");
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    let original = r#"{"model":"old","footer":{"note":"first","n\u006fte":"second"}}"#;
    std::fs::write(&path, original).unwrap();
    let run = |preview| {
        let mut command =
            common::cli_command(repo.root_path(), home.path(), None, "up", "agent-settings");
        if preview {
            command.arg("--dry-run");
        }
        command.output().unwrap()
    };
    for preview in [true, false] {
        let result = run(preview);
        assert!(!result.status.success(), "{result:?}");
        let text = common::combined_output(&result);
        assert!(text.contains("duplicate JSON member"), "{text}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    }

    std::fs::write(&path, r#"{"model":"old","footer":{"note":"retained"}}"#).unwrap();
    assert!(run(false).status.success());
    let applied = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&applied).unwrap(),
        serde_json::json!({"model":"requested","footer":{"note":"retained","showBranch":true}})
    );
    assert!(run(false).status.success());
    assert_eq!(std::fs::read(&path).unwrap(), applied);
}

#[test]
fn agent_settings_overlay_preview_and_repeat_preserve_unmanaged_values() {
    for with_overlay in [false, true] {
        let test = common::TestContextBuilder::new()
            .with_config_file(
                "agent-settings.toml",
                "[base.copilot]\nmodel = 'baseline'\nbeep = false\n",
            )
            .build();
        let home = tempfile::tempdir().unwrap();
        let overlay = tempfile::tempdir().unwrap();
        std::fs::create_dir(overlay.path().join("conf")).unwrap();
        std::fs::write(
            overlay.path().join("conf/agent-settings.toml"),
            "[base.copilot]\nmodel = 'work-model'\n",
        )
        .unwrap();
        let settings_path = home.path().join(".copilot/settings.json");
        std::fs::create_dir(settings_path.parent().unwrap()).unwrap();
        let original = "{\"model\":\"original\",\"unmanaged\":true}\n";
        std::fs::write(&settings_path, original).unwrap();
        let overlay_path = with_overlay.then_some(overlay.path());
        for dry_run in [true, false, false] {
            let mut command = common::cli_command(
                test.root_path(),
                home.path(),
                overlay_path,
                "up",
                "agent-settings",
            );
            if dry_run {
                command.arg("--dry-run");
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "overlay={with_overlay}, dry_run={dry_run}:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let actual = std::fs::read_to_string(&settings_path).unwrap();
            if dry_run {
                assert_eq!(actual, original, "preview must not change settings");
            } else {
                let expected_model = if with_overlay {
                    "work-model"
                } else {
                    "baseline"
                };
                assert_eq!(
                    serde_json::from_str::<serde_json::Value>(&actual).unwrap(),
                    serde_json::json!({
                        "model": expected_model,
                        "beep": false,
                        "unmanaged": true,
                    })
                );
            }
        }
    }
}

#[cfg(unix)]
mod unix_e2e {
    use super::common;
    use dotfiles_cli::testing::logging::TaskStatus;
    use dotfiles_cli::testing::tasks;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use tasks::files::chmod::ApplyFilePermissions;
    use tasks::files::symlinks::{InstallSymlinks, UninstallSymlinks};
    use tasks::git::hooks::{InstallGitHooks, UninstallGitHooks};

    #[test]
    fn first_run_preserves_an_occupied_link_and_distinguishes_previews_from_updates() {
        let repo = common::TestContextBuilder::new()
            .with_config_file(
                "symlinks.toml",
                "[base]\nsymlinks = ['config/git/config']\n",
            )
            .with_symlink_source_content("config/git/config", "managed\n")
            .build();
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join(".config/git/config");
        let backup = home.path().join("saved");
        let run = |verb, selector, args: &[&str]| {
            common::cli_command(repo.root_path(), home.path(), None, verb, selector)
                .args(args)
                .output()
                .unwrap()
        };
        let inspect = run("why", "", &[".config/git/config"]);
        assert!(inspect.status.success(), "{inspect:?}");
        assert!(common::combined_output(&inspect).contains("create managed link"));
        let preview = run("up", "symlinks", &["-n"]);
        assert!(preview.status.success(), "{preview:?}");
        assert!(
            target
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        );

        // Another application writes its config between preview and apply.
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "original\n").unwrap();
        let conflict = run("up", "symlinks", &[]);
        assert!(!conflict.status.success(), "{conflict:?}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original\n");
        std::fs::rename(&target, &backup).unwrap();
        for expected in ["changed", "unchanged"] {
            let update = run("up", "symlinks", &[]);
            assert!(update.status.success(), "{update:?}");
            let text = common::combined_output(&update);
            assert!(text.contains(&format!("1 {expected}")), "{text}");
            assert!(target.is_symlink());
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "managed\n");
        }
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "original\n");
        let latest = run("up", "symlinks", &["-n"]);
        assert!(latest.status.success(), "{latest:?}");
        let history = run("log", "", &["-l", "-c", "up", "--format", "json"]);
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&history.stdout).unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0]["mode"], "preview");
        assert_eq!(rows[1]["mode"], "apply");
        assert_eq!(rows[3]["outcome"], "failed");
        assert_eq!(rows[4]["mode"], "preview");
        let selected = run("log", "", &["-c", "up", "--mode", "apply", "--raw"]);
        assert!(selected.status.success(), "{selected:?}");
        assert!(common::combined_output(&selected).contains(rows[1]["id"].as_str().unwrap()));
    }

    #[test]
    fn remove_reports_blocked_external_symlink_and_leaves_it_intact() {
        let test = common::TestContextBuilder::new()
            .with_config_file(
                "symlinks.toml",
                "[base]\nsymlinks = [{ source = 'settings', target = 'redirect/config' }]\n",
            )
            .with_symlink_source_content("settings", "managed config\n")
            .build();
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let source = test.root_path().join("symlinks/settings");
        let target = outside.path().join("config");
        std::os::unix::fs::symlink(&source, &target).unwrap();
        std::os::unix::fs::symlink(outside.path(), home.path().join("redirect")).unwrap();

        for dry_run in [true, false] {
            let mut command =
                common::cli_command(test.root_path(), home.path(), None, "rm", "symlinks");
            command.arg("--fail-on-skip");
            if dry_run {
                command.arg("--dry-run");
            }
            let output = command.output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{stdout}\n{stderr}");
            assert!(
                stdout.contains("resolves outside home")
                    || stderr.contains("resolves outside home"),
                "{stdout}\n{stderr}"
            );
            assert_eq!(std::fs::read_link(&target).unwrap(), source);
        }
    }

    fn build_full_fixture() -> (common::IntegrationTestContext, common::ExecutionContext) {
        let test = common::TestContextBuilder::new()
            .with_config_file("symlinks.toml", "[base]\nsymlinks = [\"bashrc\"]\n")
            .with_symlink_source_content("bashrc", "# bash config\n")
            .with_hook_source("pre-commit", "#!/bin/sh\nexit 0\n")
            .with_git_hooks_dir()
            .with_config_file(
                "chmod.toml",
                "[base]\npermissions = [{ path = \"ssh/config\", mode = \"600\" }]\n",
            )
            .build();
        let ec = test.make_context("base");
        let ssh_config = ec.ctx.home().join(".ssh/config");
        std::fs::create_dir_all(ssh_config.parent().unwrap()).unwrap();
        std::fs::write(&ssh_config, "Host *\n").unwrap();
        std::fs::set_permissions(&ssh_config, std::fs::Permissions::from_mode(0o644)).unwrap();
        (test, ec)
    }

    fn install(ec: &common::ExecutionContext, ctx: &tasks::Context, expected: TaskStatus) {
        assert_eq!(
            tasks::execute(&InstallSymlinks::new(ec.store.symlinks.clone()), ctx),
            expected,
            "symlinks"
        );
        assert_eq!(
            tasks::execute(&InstallGitHooks::new(), ctx),
            expected,
            "hooks"
        );
        assert_eq!(
            tasks::execute(&ApplyFilePermissions::new(ec.store.chmod.clone()), ctx),
            expected,
            "permissions"
        );
        assert_eq!(ec.log.failure_count(), 0, "install must not fail");
    }

    fn uninstall(ec: &common::ExecutionContext, ctx: &tasks::Context, expected: TaskStatus) {
        assert_eq!(
            tasks::execute(&UninstallSymlinks::new(ec.store.symlinks.clone()), ctx),
            expected,
            "symlinks"
        );
        assert_eq!(
            tasks::execute(&UninstallGitHooks::new(), ctx),
            expected,
            "hooks"
        );
        assert_eq!(ec.log.failure_count(), 0, "uninstall must not fail");
    }

    fn permissions(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn install_preview_repeat_and_uninstall_preserve_the_lifecycle() {
        let (test, ec) = build_full_fixture();
        let dry_run = ec.ctx.with_dry_run(true);
        let link = ec.ctx.home().join(".bashrc");
        let hook = test.root_path().join(".git/hooks/pre-commit");
        let ssh_config = ec.ctx.home().join(".ssh/config");

        install(&ec, &dry_run, TaskStatus::DryRun);
        assert!(
            link.symlink_metadata().is_err(),
            "preview must not create a link"
        );
        assert!(!hook.exists(), "preview must not install a hook");
        assert_eq!(permissions(&ssh_config), 0o644, "preview must not chmod");
        assert_eq!(std::fs::read_to_string(&ssh_config).unwrap(), "Host *\n");

        for (pass, expected) in [
            ("initial install", TaskStatus::Changed),
            ("repeat install", TaskStatus::Ok),
        ] {
            install(&ec, &ec.ctx, expected);
            assert!(
                link.symlink_metadata().unwrap().is_symlink(),
                "{pass}: .bashrc must be a symlink"
            );
            assert_eq!(
                std::fs::read_link(&link).unwrap(),
                test.root_path().join("symlinks/bashrc"),
                "{pass}: link target"
            );
            assert_eq!(
                std::fs::read_to_string(&link).unwrap(),
                "# bash config\n",
                "{pass}: source content must be readable through the link"
            );
            assert!(hook.is_file(), "{pass}: hook must exist");
            assert_eq!(permissions(&ssh_config), 0o600, "{pass}: configured mode");
        }

        let installed_hook = std::fs::read(&hook).unwrap();
        uninstall(&ec, &dry_run, TaskStatus::DryRun);
        assert!(
            link.symlink_metadata().unwrap().is_symlink(),
            "uninstall preview must not materialize the link"
        );
        assert_eq!(std::fs::read(&hook).unwrap(), installed_hook);

        for (pass, expected) in [
            ("initial uninstall", TaskStatus::Changed),
            ("repeat uninstall", TaskStatus::Ok),
        ] {
            uninstall(&ec, &ec.ctx, expected);
            assert!(
                !link.symlink_metadata().unwrap().is_symlink(),
                "{pass}: managed link must be materialized"
            );
            assert_eq!(
                std::fs::read_to_string(&link).unwrap(),
                "# bash config\n",
                "{pass}: materialized content must survive"
            );
            assert!(!hook.exists(), "{pass}: managed hook must be removed");
            assert_eq!(
                permissions(&ssh_config),
                0o600,
                "{pass}: retain permissions"
            );
            assert_eq!(
                std::fs::read_to_string(&ssh_config).unwrap(),
                "Host *\n",
                "{pass}: retain unrelated user files"
            );
        }
    }
}
