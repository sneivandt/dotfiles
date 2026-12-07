use super::*;

#[cfg(unix)]
#[test]
fn privileged_fragment_read_rejects_changed_content_without_exposing_it() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let path = fixture.path().join("fragment");
    let fragment = "managed = true\n";
    let fingerprint = crate::infra::fs::content_hash(fragment);
    fs::write(&path, fragment).unwrap();
    assert_eq!(verified_fragment(&path, &fingerprint).unwrap(), fragment);
    fs::write(&path, "private = 'substituted fixture secret'\n").unwrap();
    let error = verified_fragment(&path, &fingerprint).unwrap_err();
    assert!(error.to_string().contains("fragment changed"));
    assert!(!format!("{error:#}").contains("substituted fixture secret"));
}

#[cfg(unix)]
#[test]
fn fragment_reads_reject_pipes_and_accept_symlinks_to_regular_files() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let system = root.join("system");
    fs::create_dir(&system).unwrap();
    let source = system.join("fragment");
    let pipe = system.join("pipe");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RUSR).unwrap();
    std::os::unix::fs::symlink("pipe", &source).unwrap();
    let content = "managed = true\n";
    let fingerprint = crate::infra::fs::content_hash(content);
    let target = root.join("target");
    fs::write(&target, content).unwrap();
    let resource = fixture_resource(
        entry(&root, &target, "fragment", MergeStrategy::Toml),
        Arc::new(MockExecutor::new()),
    );

    for error in [
        resource.current_state().unwrap_err(),
        resource.apply().unwrap_err(),
    ] {
        assert!(
            format!("{error:#}").contains("unsupported special file"),
            "{error:#}"
        );
    }
    let error = verified_fragment(&source, &fingerprint).unwrap_err();
    assert_eq!(error.to_string(), "could not read system file fragment");
    assert_eq!(fs::read_to_string(&target).unwrap(), content);

    fs::write(system.join("regular"), content).unwrap();
    fs::remove_file(&source).unwrap();
    std::os::unix::fs::symlink("regular", &source).unwrap();
    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
    assert_eq!(resource.apply().unwrap(), ResourceChange::AlreadyCorrect);
    assert_eq!(verified_fragment(&source, &fingerprint).unwrap(), content);
}

#[cfg(unix)]
#[test]
fn privileged_target_validation_rejects_traversal_and_etc_root() {
    for invalid in [
        "/etc",
        "/etc/",
        "/etc/.",
        "/etc/..",
        "/etc/../root/.bashrc",
        "/etc/sub/../file",
        "/etc/sub/./file",
        "etc/pacman.conf",
        "/outside/etc/target",
    ] {
        let error = validate_privileged_target(Path::new(invalid)).unwrap_err();
        assert!(
            error.to_string().contains("target must be below /etc"),
            "invalid={invalid}: {error}"
        );
    }
    validate_privileged_target(Path::new("/etc/pacman.conf")).unwrap();
    validate_privileged_target(Path::new("/etc/pam.d/system-login")).unwrap();
}

#[cfg(unix)]
#[test]
fn current_content_rejects_symlinks_and_fifos_without_following_or_blocking() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let regular = fixture.path().join("regular");
    fs::write(&regular, "managed = true\n").unwrap();

    let symlink = fixture.path().join("link");
    std::os::unix::fs::symlink(&regular, &symlink).unwrap();
    assert!(matches!(
        SystemFileResource::current_content(&symlink).unwrap(),
        CurrentFile::NonRegular
    ));

    let fifo = fixture.path().join("fifo");
    rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, rustix::fs::Mode::RUSR).unwrap();
    assert!(matches!(
        SystemFileResource::current_content(&fifo).unwrap(),
        CurrentFile::NonRegular
    ));
}

#[cfg(unix)]
#[test]
fn standalone_helper_rejects_unprivileged_calls_and_out_of_scope_targets_before_reading() {
    let error = privileged_prepare(
        Path::new("/outside/etc/target"),
        Path::new("source-must-not-be-read"),
        "fingerprint",
        "toml",
        Path::new("stage-must-not-be-created"),
    )
    .unwrap_err();
    let reason = if rustix::process::geteuid().is_root() {
        "target must be below /etc"
    } else {
        "helper requires root"
    };
    assert!(error.to_string().contains(reason), "{error}");
}

#[cfg(unix)]
#[test]
fn private_preparation_merges_fragments_then_converges_without_new_staged_contents() {
    use std::os::unix::fs::PermissionsExt as _;

    for (strategy, original, fragment, expected) in [
        (
            "toml",
            "managed = 1.0\nkeep = 'private'\n",
            "managed = nan\n",
            "managed = nan\nkeep = 'private'\n",
        ),
        (
            "ini",
            "# administrator\r\n[boot]\r\nsystemd=false\r\n\n[network]\r\n# retained",
            "[boot]\nsystemd=true\n",
            "# administrator\r\n[boot]\r\nsystemd=true\r\n\n[network]\r\n# retained",
        ),
        (
            "ini",
            "# retained\n[options]\nkeep=private\nmanaged=no\n",
            "[options]\nmanaged=yes\n",
            "# retained\n[options]\nkeep=private\nmanaged=yes\n",
        ),
        (
            "pam",
            "# retained\nauth include system-auth\nsession include system-login\n",
            "auth optional fixture.so\n",
            "# retained\nauth include system-auth\nauth optional fixture.so\nsession include system-login\n",
        ),
    ] {
        let fixture = PrivateStage::new("target");
        fixture.write_target(original);
        fs::set_permissions(&fixture.target, fs::Permissions::from_mode(0o600)).unwrap();
        let prepare = || fixture.prepare(fragment, strategy).unwrap();

        assert_eq!(prepare(), "prepared", "{strategy}");
        assert_eq!(fixture.staged_contents("input"), expected, "{strategy}");
        assert_eq!(fixture.staged_contents("original"), original, "{strategy}");
        assert_eq!(fixture.target_contents(), original, "{strategy}");
        fixture.write_target(expected);
        fs::remove_file(fixture.stage.join("input")).unwrap();
        fs::remove_file(fixture.stage.join("original")).unwrap();
        assert_eq!(prepare(), "already-correct", "{strategy}");
        assert!(fixture.stage_is_empty(), "{strategy}");
    }
}

#[cfg(unix)]
#[test]
fn preparation_keeps_original_and_merged_contents_in_verified_private_stage() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    let fixture = PrivateStage::new("target");
    let original = "# confidential\nprivate = 'fixture secret'\nmanaged = false\n";
    fixture.write_target(original);
    fs::set_permissions(&fixture.target, fs::Permissions::from_mode(0o600)).unwrap();
    let prepare = || fixture.prepare("managed = true\n", "toml").unwrap();
    assert_eq!(prepare(), "prepared");
    assert_eq!(fixture.staged_contents("original"), original);
    let merged = fixture.staged_contents("input");
    assert!(merged.contains("private = 'fixture secret'"));
    assert!(merged.contains("# confidential"));
    for name in ["input", "original"] {
        let metadata = fs::metadata(fixture.stage.join(name)).unwrap();
        assert_eq!(metadata.uid(), fixture.owner);
        assert_eq!(metadata.mode() & 0o777, 0o600);
        fs::remove_file(fixture.stage.join(name)).unwrap();
    }
    assert_eq!(fixture.target_contents(), original);
    fixture.write_target(&merged);
    assert_eq!(prepare(), "already-correct");
    assert!(fixture.stage_is_empty());
}

#[cfg(unix)]
#[test]
fn preparation_refuses_public_or_linked_staging_and_sanitizes_target_parse_errors() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = PrivateStage::new("target");
    let original = "private = 'fixture secret'\nmanaged = false\n";
    fixture.write_target(original);
    let fragment = "managed = true\n";
    fs::set_permissions(&fixture.stage, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(fixture.prepare(fragment, "toml").is_err());
    assert!(fixture.stage_is_empty());
    assert_eq!(fixture.target_contents(), original);

    fs::set_permissions(&fixture.stage, fs::Permissions::from_mode(0o700)).unwrap();
    let link = fixture.root.path().join("link");
    std::os::unix::fs::symlink(&fixture.stage, &link).unwrap();
    assert!(
        prepare_in_private_stage(&fixture.target, fragment, "toml", &link, fixture.owner).is_err()
    );
    assert!(fixture.stage_is_empty());
    assert_eq!(fixture.target_contents(), original);

    let invalid = "private = [fixture secret\n";
    fixture.write_target(invalid);
    let error = fixture.prepare(fragment, "toml").unwrap_err();
    assert!(!format!("{error:#}").contains("fixture secret"));
    assert_eq!(fixture.target_contents(), invalid);
    assert!(fixture.stage_is_empty());
}

#[cfg(unix)]
#[test]
fn preparation_validates_parent_permissions_ownership_paths_strategy_and_missing_original() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    // Missing target stages input without writing an original snapshot.
    let missing = PrivateStage::new("missing.toml");
    assert_eq!(
        missing.prepare("managed = true\n", "toml").unwrap(),
        "prepared"
    );
    assert!(missing.stage.join("input").is_file());
    assert_eq!(
        fs::metadata(missing.stage.join("input")).unwrap().mode() & 0o777,
        0o600
    );
    assert!(
        !missing.stage.join("original").exists(),
        "missing target must not stage an original snapshot"
    );

    // Group-writable parent violates the 0o022 parent safety check.
    let bad_parent = PrivateStage::new("target.toml");
    bad_parent.write_target("managed = false\n");
    let orig_parent_perms = fs::metadata(bad_parent.root.path()).unwrap().permissions();
    fs::set_permissions(bad_parent.root.path(), fs::Permissions::from_mode(0o775)).unwrap();
    assert!(bad_parent.prepare("managed = true\n", "toml").is_err());
    assert!(bad_parent.stage_is_empty());
    fs::set_permissions(bad_parent.root.path(), orig_parent_perms).unwrap();

    // Owner mismatch is rejected.
    assert!(
        prepare_in_private_stage(
            &bad_parent.target,
            "managed = true\n",
            "toml",
            &bad_parent.stage,
            bad_parent.owner.wrapping_add(1),
        )
        .is_err()
    );
    assert!(bad_parent.stage_is_empty());

    // Stage outside target parent is rejected.
    let other_dir = tempfile::tempdir_in(fs::canonicalize(".").unwrap()).unwrap();
    let outside_stage = other_dir.path().join("stage");
    fs::create_dir(&outside_stage).unwrap();
    fs::set_permissions(&outside_stage, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        prepare_in_private_stage(
            &bad_parent.target,
            "managed = true\n",
            "toml",
            &outside_stage,
            bad_parent.owner,
        )
        .is_err()
    );
    assert!(fs::read_dir(&outside_stage).unwrap().next().is_none());

    // Symlinked parent directory is rejected.
    let symlink_parent = other_dir.path().join("parent-link");
    std::os::unix::fs::symlink(bad_parent.root.path(), &symlink_parent).unwrap();
    assert!(
        prepare_in_private_stage(
            &symlink_parent.join("target.toml"),
            "managed = true\n",
            "toml",
            &symlink_parent.join("stage"),
            bad_parent.owner,
        )
        .is_err()
    );

    // Relative target path is rejected.
    assert!(
        prepare_in_private_stage(
            Path::new("relative/target.toml"),
            "managed = true\n",
            "toml",
            &bad_parent.stage,
            bad_parent.owner,
        )
        .is_err()
    );

    // Unknown merge strategy is rejected cleanly without staging files.
    assert!(bad_parent.prepare("managed = true\n", "unknown").is_err());
    assert!(bad_parent.stage_is_empty());
}
