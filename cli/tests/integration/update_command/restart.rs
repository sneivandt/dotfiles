use super::*;

#[cfg(unix)]
#[test]
fn repository_reload_keeps_the_task_selected_by_its_display_name() {
    check_reloaded_script_selection(false);
}

#[cfg(unix)]
#[test]
fn repository_reload_rejects_a_retired_selected_task() {
    check_reloaded_script_selection(true);
}

#[cfg(unix)]
fn check_reloaded_script_selection(retire_selected: bool) {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("main");
    let overlay = fixture.path().join("overlay");
    let home = fixture.path().join("home");
    std::fs::create_dir(&home).unwrap();
    common::setup_minimal_repo(&root);
    std::fs::create_dir_all(overlay.join("conf")).unwrap();
    let original = "[base]\n[[base.scripts]]\nname = 'Script cleanup'\npath = 'selected.sh'\n";
    std::fs::write(overlay.join("conf/scripts.toml"), original).unwrap();
    let write_marker_script = |checkout: &std::path::Path, name: &str| {
        std::fs::write(
            checkout.join(format!("{name}.sh")),
            format!(
                "#!/bin/sh\nif [ \"$1\" = --check ]; then exit 1; fi\ntouch \"$HOME/{name}\"\n"
            ),
        )
        .unwrap();
    };
    write_marker_script(&overlay, "selected");
    initialize_local_remote(fixture.path(), &root, "main-origin");
    initialize_local_remote(fixture.path(), &overlay, "overlay-origin");
    git(fixture.path(), &["clone", "overlay-origin", "publisher"]);
    let publisher = fixture.path().join("publisher");
    let (reloaded, added_name) = if retire_selected {
        ("[base]\n", "Script script cleanup")
    } else {
        (original, "Cleanup")
    };
    std::fs::write(
        publisher.join("conf/scripts.toml"),
        format!("{reloaded}\n[[base.scripts]]\nname = '{added_name}'\npath = 'added.sh'\n"),
    )
    .unwrap();
    write_marker_script(&publisher, "added");
    git(&publisher, &["add", "."]);
    git(
        &publisher,
        &["commit", "-m", "add script with a colliding selector"],
    );
    git(&publisher, &["push", "origin", "main"]);

    let output = common::isolated_cli_command(
        &root,
        &home,
        Some(&overlay),
        "update",
        "repository,Script cleanup",
        true,
    )
    .output()
    .unwrap();
    assert_eq!(
        git(&overlay, &["rev-parse", "HEAD"]),
        git(&publisher, &["rev-parse", "HEAD"])
    );
    assert!(!home.join("added").exists(), "{output:?}");
    assert_eq!(
        home.join("selected").is_file(),
        !retire_selected,
        "{output:?}"
    );
    assert_eq!(output.status.success(), !retire_selected, "{output:?}");
    if retire_selected {
        let output = common::combined_output(&output);
        assert!(
            output.contains(
                "--only task 'script-script-cleanup' is no longer available after repository sync"
            ),
            "{output}"
        );
    }
}

#[test]
fn reloaded_overlay_update_keeps_a_validated_exclusion_when_its_script_is_retired() {
    check_reloaded_exclusion(false);
}

#[test]
fn repository_reload_honors_skip_when_an_included_script_is_retired() {
    check_reloaded_exclusion(true);
}

fn check_reloaded_exclusion(also_include_retired: bool) {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("main");
    let overlay = fixture.path().join("overlay");
    let home = fixture.path().join("home");
    std::fs::create_dir(&home).unwrap();
    common::setup_minimal_repo(&root);
    std::fs::create_dir_all(overlay.join("conf")).unwrap();
    for (repo, remote) in [(&root, "main-origin"), (&overlay, "overlay-origin")] {
        git(fixture.path(), &["init", "--bare", "-b", "main", remote]);
        git(repo, &["init", "-b", "main"]);
        let path = fixture.path().join(remote);
        git(repo, &["remote", "add", "origin", path.to_str().unwrap()]);
    }

    let overlay_scripts = overlay.join("conf/scripts.toml");
    std::fs::write(
        &overlay_scripts,
        "[base]\nscripts = [{ name = 'Retire fixture', path = 'retired.sh' }]\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        std::fs::create_dir(overlay.join("symlinks")).unwrap();
        std::fs::write(
            overlay.join("conf/symlinks.toml"),
            "[base]\nsymlinks = ['retired-source', 'foreign-replacement']\n",
        )
        .unwrap();
        for name in ["retired-source", "foreign-replacement"] {
            std::fs::write(overlay.join("symlinks").join(name), "managed\n").unwrap();
        }
        std::os::unix::fs::symlink(
            overlay.join("symlinks/retired-source"),
            home.join(".retired-source"),
        )
        .unwrap();
        std::fs::write(home.join("foreign-source"), "personal\n").unwrap();
        std::os::unix::fs::symlink("foreign-source", home.join(".foreign-replacement")).unwrap();
    }
    for repo in [&root, &overlay] {
        git(repo, &["add", "."]);
        git(repo, &["commit", "-m", "initial"]);
        git(repo, &["push", "-u", "origin", "main"]);
    }
    let initial = git(&overlay, &["rev-parse", "HEAD"]);
    // Publish the retirement from a separate clone so the tested checkout remains clean.
    git(fixture.path(), &["clone", "overlay-origin", "publisher"]);
    let publisher = fixture.path().join("publisher");
    std::fs::write(publisher.join("conf/scripts.toml"), "").unwrap();
    #[cfg(unix)]
    git(
        &publisher,
        &[
            "rm",
            "conf/symlinks.toml",
            "symlinks/retired-source",
            "symlinks/foreign-replacement",
        ],
    );
    git(&publisher, &["commit", "-am", "retire fixture script"]);
    git(&publisher, &["push", "origin", "main"]);

    let output = common::isolated_cli_command(
        &root,
        &home,
        Some(&overlay),
        "update",
        if also_include_retired {
            "repository,launcher,script-retire-fixture"
        } else {
            "repository,launcher"
        },
        true,
    )
    .args(["--skip", "script-retire-fixture"])
    .output()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_ne!(git(&overlay, &["rev-parse", "HEAD"]), initial);
    #[cfg(unix)]
    {
        let text = common::combined_output(&output);
        assert!(text.contains("points to a missing source"), "{text}");
        assert!(!text.contains("foreign-replacement"), "{text}");
        assert_eq!(
            std::fs::read_link(home.join(".retired-source")).unwrap(),
            overlay.join("symlinks/retired-source"),
        );
        assert_eq!(
            std::fs::read_to_string(home.join(".foreign-replacement")).unwrap(),
            "personal\n",
        );
    }
    let launcher = if cfg!(windows) {
        "dotfiles.cmd"
    } else {
        "dotfiles"
    };
    assert!(home.join(".local/bin").join(launcher).is_file());
}

#[cfg(unix)]
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "real repository reload and concurrent command lock fixture"
)]
fn running_repository_reload_keeps_shared_overlay_and_home_locked() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("main");
    let overlay = fixture.path().join("overlay");
    let home = fixture.path().join("home");
    let other_home = fixture.path().join("other-home");
    for directory in [&home, &other_home, &overlay] {
        std::fs::create_dir(directory).unwrap();
    }
    common::setup_minimal_repo(&root);
    std::fs::create_dir(overlay.join("conf")).unwrap();
    std::fs::write(
        overlay.join("conf/scripts.toml"),
        "[base]\nscripts = [{ name = 'Hold fixture', path = 'hold.sh' }]\n",
    )
    .unwrap();
    std::fs::write(
        overlay.join("hold.sh"),
        r#"#!/bin/sh
case "$1" in
    --check) test -f "$HOME/running"; exit $?;;
    --remove) touch "$HOME/removed"; exit $?;;
esac
touch "$HOME/running" || exit 1
tries=0
while [ ! -f "$HOME/proceed" ] && [ "$tries" -lt 300 ]; do
    tries=$((tries + 1))
    sleep 0.1
done
test -f "$HOME/proceed" && cat revision > "$HOME/result"
"#,
    )
    .unwrap();
    std::fs::write(overlay.join("revision"), "original").unwrap();
    for (checkout, remote) in [(&root, "main-origin"), (&overlay, "overlay-origin")] {
        initialize_local_remote(fixture.path(), checkout, remote);
    }
    let other = fixture.path().join("other");
    git(fixture.path(), &["clone", "main-origin", "other"]);
    git(&other, &["commit", "--allow-empty", "-m", "trigger reload"]);
    git(&other, &["push", "origin", "main"]);

    let mut update = common::isolated_cli_command(
        &root,
        &home,
        Some(&overlay),
        "update",
        "repository,script-hold-fixture",
        true,
    )
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !home.join("running").is_file() {
        assert!(Instant::now() < deadline, "reloaded script never ran");
        assert!(update.try_wait().unwrap().is_none(), "update exited early");
        std::thread::sleep(Duration::from_millis(25));
    }
    let initial_overlay = git(&overlay, &["rev-parse", "HEAD"]);
    git(
        fixture.path(),
        &["clone", "overlay-origin", "publish-overlay"],
    );
    let publisher = fixture.path().join("publish-overlay");
    std::fs::write(publisher.join("revision"), "updated").unwrap();
    git(&publisher, &["commit", "-am", "advance overlay"]);
    git(&publisher, &["push", "origin", "main"]);

    let sync_overlay = || {
        common::isolated_cli_command(
            &other,
            &other_home,
            Some(&overlay),
            "update",
            "repository",
            true,
        )
        .output()
        .unwrap()
    };
    let remove_script = || {
        common::cli_command(
            &root,
            &home,
            Some(&overlay),
            "remove",
            "script-hold-fixture",
        )
        .output()
        .unwrap()
    };
    let locked_paths = [
        root.join(".git/dotfiles-run.lock"),
        home.join(".local/state/dotfiles/home-run.lock"),
        overlay.join(".git/dotfiles-run.lock"),
    ]
    .map(|path| {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    });
    let while_running = sync_overlay();
    let remove_while_running = remove_script();
    let held_overlay = git(&overlay, &["rev-parse", "HEAD"]);
    let removed_early = home.join("removed").exists();

    std::fs::write(home.join("proceed"), "").unwrap();
    let output = update.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Repository synced · reloading configuration"),
        "{output:?}"
    );
    assert!(home.join("result").is_file(), "{output:?}");
    assert_eq!(
        std::fs::read_to_string(home.join("result")).unwrap(),
        "original"
    );
    for blocked in [while_running, remove_while_running] {
        assert!(!blocked.status.success(), "{blocked:?}");
        assert!(
            String::from_utf8_lossy(&blocked.stderr).contains("another dotfiles run"),
            "{blocked:?}"
        );
    }
    assert_eq!(held_overlay, initial_overlay);
    assert_eq!(locked_paths, [true; 3]);
    assert!(!removed_early);
    let finished_sync = sync_overlay();
    assert!(finished_sync.status.success(), "{finished_sync:?}");
    assert_ne!(git(&overlay, &["rev-parse", "HEAD"]), initial_overlay);
    let finished_remove = remove_script();
    assert!(finished_remove.status.success(), "{finished_remove:?}");
    assert!(home.join("removed").exists());
}

#[cfg(unix)]
#[test]
fn repository_reload_preserves_non_unicode_paths_and_loads_new_configuration() {
    use std::os::unix::ffi::OsStringExt as _;
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture
        .path()
        .join(std::ffi::OsString::from_vec(b"checkout-\xff".to_vec()));
    let home = fixture.path().join("home");
    let remote = fixture.path().join("upstream");
    std::fs::create_dir(&home).unwrap();
    common::setup_minimal_repo(&root);
    git(
        fixture.path(),
        &["init", "--bare", "-b", "main", remote.to_str().unwrap()],
    );
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "initial"]);
    let initial = git(&root, &["rev-parse", "HEAD"]);
    git(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&root, &["push", "-u", "origin", "main"]);
    std::fs::write(
        root.join("conf/symlinks.toml"),
        "[base]\nsymlinks = [\"fresh\"]\n",
    )
    .unwrap();
    std::fs::write(root.join("symlinks/fresh"), "new configuration\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "new configuration"]);
    let updated = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["push", "origin", "main"]);
    git(&root, &["reset", "--hard", &initial]);
    let run_update = || {
        common::isolated_cli_command(&root, &home, None, "update", "repository,symlinks", true)
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    };
    let result = run_update();
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8(result.stdout).unwrap();
    let after_reload = stdout
        .split_once("Repository synced · reloading configuration\n")
        .expect("expected the repository reload notice")
        .1;
    assert!(
        after_reload.starts_with('\n') && !after_reload.starts_with("\n\n"),
        "expected one separator after the reload notice in {stdout:?}"
    );
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), updated);
    assert_eq!(
        std::fs::read_to_string(home.join(".fresh")).unwrap(),
        "new configuration\n"
    );
    assert_eq!(
        std::fs::read_link(home.join(".fresh")).unwrap(),
        root.join("symlinks/fresh")
    );
    let logs = common::retained_logs(&home.join("logs"));
    assert_eq!(logs.len(), 1, "in-process reload must keep one run log");
    let log_content = std::fs::read_to_string(&logs[0]).unwrap();
    assert!(
        !log_content.contains("\"parent_run_id\":\""),
        "in-process reload must not split into a child run"
    );

    // Repeat the fast-forward with the managed link already in place.
    git(&root, &["reset", "--hard", &initial]);
    let repeat = run_update();
    assert!(repeat.status.success(), "{repeat:?}");
    let repeat_stdout = String::from_utf8(repeat.stdout).unwrap();
    assert!(
        repeat_stdout
            .contains("Repository synced · reloading configuration\n\nTasks · 1 unchanged ·"),
        "expected the single-run summary after one separator in {repeat_stdout:?}"
    );
}

#[test]
fn repository_reload_stops_cleanly_when_synced_configuration_is_invalid() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("main");
    let home = fixture.path().join("home");
    std::fs::create_dir(&home).unwrap();
    common::setup_minimal_repo(&root);
    initialize_local_remote(fixture.path(), &root, "main-origin");
    git(fixture.path(), &["clone", "main-origin", "publisher"]);
    let publisher = fixture.path().join("publisher");
    std::fs::write(publisher.join("conf/symlinks.toml"), "[invalid").unwrap();
    git(&publisher, &["commit", "-am", "break symlinks config"]);
    git(&publisher, &["push", "origin", "main"]);

    let output =
        common::isolated_cli_command(&root, &home, None, "update", "repository,launcher", true)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
    assert!(!output.status.success(), "{output:?}");
    let combined = common::combined_output(&output);
    assert!(
        combined.contains("Repository synced · reloading configuration"),
        "{combined}"
    );
    assert!(combined.contains("symlinks.toml"), "{combined}");
    let launcher = if cfg!(windows) {
        "dotfiles.cmd"
    } else {
        "dotfiles"
    };
    assert!(
        !home.join(".local/bin").join(launcher).exists(),
        "phase two must not run when reloaded configuration fails to parse"
    );
}
