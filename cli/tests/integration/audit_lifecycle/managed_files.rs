use super::*;

#[cfg(unix)]
#[test]
fn nonregular_log_entries_cannot_block_update() {
    let repo = common::IntegrationTestContext::new();
    let cli = LifecycleCli::new(repo.root_path());
    let logs = cli.home.path().join("logs");
    std::fs::create_dir(&logs).unwrap();
    let fifo = logs.join("20250101T010101Z-update-7.log");
    rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, rustix::fs::Mode::RUSR).unwrap();
    let mut update = cli
        .command(None, "update", "git")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Some(status) = update.try_wait().unwrap() {
            assert!(status.success(), "update failed with {status}");
            assert!(
                fifo.exists(),
                "retention must leave nonregular log entries alone"
            );
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    update.kill().unwrap();
    let status = update.wait().unwrap();
    assert!(
        status.success(),
        "update stalled while scanning nonregular logs"
    );
}

#[test]
fn checks_reject_hard_linked_locks_without_overwriting_user_data() {
    let repo = common::IntegrationTestContext::new();
    let cli = LifecycleCli::new(repo.root_path());
    let unrelated = cli.home.path().join("unrelated");
    std::fs::write(&unrelated, "valuable user data").unwrap();
    // Initialize the fixture repository before installing the conflicting lock.
    let _command = cli.command(None, "check", "diagnostics");
    let lock = repo.root_path().join(".git/dotfiles-run.lock");
    std::fs::hard_link(&unrelated, &lock).unwrap();
    let text = cli.run(None, "check", "diagnostics", false);
    assert!(text.contains("multiply linked"), "{text}");
    assert_eq!(
        std::fs::read_to_string(&unrelated).unwrap(),
        "valuable user data"
    );
    std::fs::remove_file(lock).unwrap();
    cli.run(None, "check", "diagnostics", true);
    assert_eq!(
        std::fs::read_to_string(unrelated).unwrap(),
        "valuable user data"
    );
}

#[cfg(unix)]
#[test]
fn pam_conflicts_are_reported_by_configuration_diagnostics() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "system-files.toml",
            "[base]\nfiles=[{source='pam.d/test',merge='pam'}]\n",
        )
        .build();
    let cli = LifecycleCli::new(repo.root_path());
    let source = repo.root_path().join("system/pam.d/test");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        source,
        "auth optional pam_example.so first\n-auth required pam_example.so second\n",
    )
    .unwrap();
    let text = cli.run(None, "check", "diagnostics", false);
    assert!(text.contains("conflicting rules"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn default_linux_modes_preserve_local_zsh_files_and_restrict_ssh_config() {
    use std::os::unix::fs::PermissionsExt as _;

    let repo = common::TestContextBuilder::new()
        .with_config_file("chmod.toml", include_str!("../../../../conf/chmod.toml"))
        .build();
    let cli = LifecycleCli::new(repo.root_path());
    let files = [
        (".config/zsh/private-plugin.zsh", 0o600, 0o600),
        (".config/zsh/local-helper", 0o700, 0o700),
        (".ssh/config", 0o644, 0o600),
    ];
    for (path, mode, _) in files {
        let target = cli.home.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "fixture").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    cli.run(None, "update", "permissions", true);
    for (path, _, expected) in files {
        let mode = cli
            .home
            .path()
            .join(path)
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, expected, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn redirected_chmod_is_blocked_until_explicitly_allowed() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let repo = common::IntegrationTestContext::new();
    let cli = LifecycleCli::new(repo.root_path());
    let outside = tempfile::tempdir().unwrap();
    let private = outside.path().join("private");
    std::fs::write(&private, "private").unwrap();
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
    symlink(outside.path(), cli.home.path().join(".redirect")).unwrap();
    let config = repo.root_path().join("conf/chmod.toml");
    std::fs::write(
        &config,
        "[base]\npermissions = [{ mode = '755', path = 'redirect' }]\n",
    )
    .unwrap();
    for preview in [true, false] {
        let mut command = cli.command(None, "update", "permissions");
        command.arg("--fail-on-skip");
        if preview {
            command.arg("--dry-run");
        }
        let text = output(&mut command, false);
        assert!(text.contains("allow_external_target"), "{text}");
        assert_eq!(
            private.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(&config, "[base]\npermissions = [{ mode = '755', path = 'redirect', allow_external_target = true }]\n").unwrap();
    output(
        cli.command(None, "update", "permissions").arg("--dry-run"),
        true,
    );
    assert_eq!(
        private.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    cli.run(None, "update", "permissions", true);
    assert_eq!(
        private.metadata().unwrap().permissions().mode() & 0o777,
        0o644
    );
    let text = cli.run(None, "update", "permissions", true);
    assert!(text.contains("Tasks · 1 unchanged"), "{text}");
}

#[cfg(unix)]
#[test]
fn chmod_managed_source_links_converge_in_public_and_overlay_trees() {
    use std::os::unix::fs::PermissionsExt as _;
    for use_overlay in [false, true] {
        let repo = common::IntegrationTestContext::new();
        let overlay = tempfile::tempdir().unwrap();
        let origin = if use_overlay {
            overlay.path()
        } else {
            repo.root_path()
        };
        std::fs::create_dir_all(origin.join("conf")).unwrap();
        std::fs::create_dir_all(origin.join("symlinks/actual")).unwrap();
        std::fs::write(
            origin.join("conf/symlinks.toml"),
            "[base]\nsymlinks = [{ source = 'actual', target = '.custom' }]\n",
        )
        .unwrap();
        std::fs::write(origin.join("conf/chmod.toml"), "[base]\npermissions = [{ mode = '700', path = 'custom' }, { mode = '755', path = 'custom/run' }]\n").unwrap();
        let source = origin.join("symlinks/actual");
        std::fs::write(source.join("config"), "private").unwrap();
        std::fs::write(source.join("run"), "fixture").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(source.join("run"), std::fs::Permissions::from_mode(0o600))
            .unwrap();
        let cli = LifecycleCli::new(repo.root_path());
        let overlay_path = use_overlay.then_some(overlay.path());
        output(
            cli.command(overlay_path, "update", "symlinks,permissions")
                .arg("--fail-on-skip"),
            true,
        );
        assert_eq!(
            source
                .join("config")
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            source.join("run").metadata().unwrap().permissions().mode() & 0o777,
            0o755
        );
        let text = output(
            cli.command(overlay_path, "update", "symlinks,permissions")
                .arg("--fail-on-skip"),
            true,
        );
        assert!(text.contains("Tasks · 2 unchanged"), "{text}");
    }
}

#[test]
fn permission_source_checks_follow_explicit_and_overlay_directory_mappings() {
    for path in ["custom/config", ".custom/config", "./.custom/config"] {
        let repo = common::TestContextBuilder::new()
            .with_config_file(
                "chmod.toml",
                &format!("[base]\npermissions = [{{ mode = '600', path = '{path}' }}]\n"),
            )
            .build();
        let overlay = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(overlay.path().join("conf")).unwrap();
        std::fs::create_dir_all(overlay.path().join("symlinks/actual")).unwrap();
        std::fs::write(
            overlay.path().join("conf/symlinks.toml"),
            "[base]\nsymlinks = [{ source = 'actual', target = '.custom' }]\n",
        )
        .unwrap();
        let source = overlay.path().join("symlinks/actual/config");
        std::fs::write(&source, "fixture").unwrap();
        let cli = LifecycleCli::new(repo.root_path());
        cli.run(Some(overlay.path()), "check", "symlink-sources", true);
        std::fs::remove_file(&source).unwrap();
        let text = cli.run(Some(overlay.path()), "check", "symlink-sources", false);
        assert!(text.contains("file-permission source missing"), "{text}");
    }
}

#[test]
fn permission_source_checks_accept_home_public_and_overlay_sources() {
    for location in ["home", "public", "overlay"] {
        let repo = common::TestContextBuilder::new()
            .with_config_file(
                "chmod.toml",
                "[base]\npermissions = [{ mode = '600', path = '.custom' }]\n",
            )
            .build();
        let cli = LifecycleCli::new(repo.root_path());
        let overlay = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(overlay.path().join("symlinks")).unwrap();
        let source = match location {
            "home" => cli.home.path().join(".custom"),
            "public" => repo.root_path().join("symlinks/custom"),
            _ => overlay.path().join("symlinks/custom"),
        };
        std::fs::write(&source, "fixture").unwrap();
        cli.run(Some(overlay.path()), "check", "symlink-sources", true);
        std::fs::remove_file(source).unwrap();
        cli.run(Some(overlay.path()), "check", "symlink-sources", false);
    }
}

#[cfg(unix)]
const HISTORICAL_EDITOR_LINKS: &[(&str, &str, &str, Option<&str>)] = &[
    ("vim", ".config/nvim", "config/nvim", Some("init.vim")),
    (
        "config/Code/User/settings.json",
        ".config/Code - Insiders/User/settings.json",
        "config/Code - Insiders/User/settings.json",
        None,
    ),
    (
        "config/Code/User/keybindings.json",
        ".config/Code - Insiders/User/keybindings.json",
        "config/Code - Insiders/User/keybindings.json",
        None,
    ),
];
#[cfg(windows)]
const HISTORICAL_EDITOR_LINKS: &[(&str, &str, &str, Option<&str>)] = &[
    (
        "config/Code/User/settings.json",
        "AppData/Roaming/Code - Insiders/User/settings.json",
        "AppData/Roaming/Code - Insiders/User/settings.json",
        None,
    ),
    (
        "config/Code/User/keybindings.json",
        "AppData/Roaming/Code - Insiders/User/keybindings.json",
        "AppData/Roaming/Code - Insiders/User/keybindings.json",
        None,
    ),
];

#[test]
fn historical_editor_links_are_preserved_even_when_the_old_source_is_missing() {
    fn link(source: &Path, target: &Path, directory: bool) {
        #[cfg(unix)]
        {
            let _ = directory;
            std::os::unix::fs::symlink(source, target).unwrap();
        }
        #[cfg(windows)]
        if directory {
            std::os::windows::fs::symlink_dir(source, target).unwrap();
        } else {
            std::os::windows::fs::symlink_file(source, target).unwrap();
        }
    }

    for &(source, target, old, config_file) in HISTORICAL_EDITOR_LINKS {
        let content = "canonical configuration\n";
        let source_file =
            config_file.map_or_else(|| source.to_string(), |file| format!("{source}/{file}"));
        let repo = common::TestContextBuilder::new()
            .with_config_file(
                "symlinks.toml",
                &format!("[base]\nsymlinks=[{{ source='{source}', target='{target}' }}]\n"),
            )
            .with_symlink_source_content(&source_file, content)
            .build();
        let cli = LifecycleCli::new(repo.root_path());
        let target = cli.home.path().join(target);
        let old = dunce::canonicalize(repo.root_path())
            .unwrap()
            .join("symlinks")
            .join(old);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        link(&old, &target, config_file.is_some());
        assert!(!target.exists());

        for dry_run in [true, false] {
            for (verb, success) in [("update", false), ("remove", true)] {
                let mut command = cli.command(None, verb, "symlinks");
                if dry_run {
                    command.arg("--dry-run");
                }
                let text = output(&mut command, success);
                if verb == "update" {
                    assert!(text.contains("target already points to"), "{text}");
                }
                let actual = std::fs::read_link(&target).unwrap();
                assert_eq!(dunce::simplified(&actual), dunce::simplified(&old));
            }
        }
    }
}
