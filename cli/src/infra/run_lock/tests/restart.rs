use super::*;

#[test]
fn command_restarts_require_the_parent_home_lock_and_live_repository_lease() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    git2::Repository::init(&root).unwrap();
    let home = fixture.path().join("home");
    let env = MapEnv::new();
    let platform = Platform::detect();
    let locks = CommandLocks::acquire(&root, &home, &env, platform, "update").unwrap();
    let (continuations, mode) = locks.prepare_restart().unwrap();
    let lease = RestartLease::new(&root, &env, platform, mode).unwrap();
    let marker = lease.marker().unwrap().to_owned();
    let child = CommandLocks::restart(&root, &home, &env, platform, &marker, "update").unwrap();
    drop(child);
    drop((locks, continuations));
    let _repository = RunLock::acquire(&root, &env, platform, "fixture").unwrap();
    let error = CommandLocks::restart(&root, &home, &env, platform, &marker, "update").unwrap_err();
    assert!(
        error.to_string().contains("no active home lock"),
        "{error:#}"
    );
    let _home =
        RunLock::acquire_path(&home_lock_path(&home, platform).unwrap(), "fixture").unwrap();
    drop(lease);
    assert!(CommandLocks::restart(&root, &home, &env, platform, &marker, "update").is_err());
}

#[test]
fn legacy_repository_leases_acquire_home_lock_before_applying_configuration() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    git2::Repository::init(&root).unwrap();
    let home = fixture.path().join("home");
    let env = MapEnv::new();
    let platform = Platform::detect();
    let _repository = RunLock::acquire(&root, &env, platform, "old binary").unwrap();
    let (marker, lease) = crate::infra::fs::TempGuard::create_unique_file_with_mode(
        &root.join(".git"),
        RESTART_PREFIX,
        "lock",
        0o600,
    )
    .unwrap();
    lease.try_lock().unwrap();
    let marker_name = marker.path().file_name().unwrap();
    let home_lock =
        CommandLocks::restart(&root, &home, &env, platform, marker_name, "update").unwrap();
    assert!(
        RunLock::acquire_path(&home_lock_path(&home, platform).unwrap(), "other clone").is_err()
    );
    let (continuations, mode) = home_lock.prepare_restart().unwrap();
    let modern = RestartLease::new(&root, &env, platform, mode).unwrap();
    drop(
        CommandLocks::restart(
            &root,
            &home,
            &env,
            platform,
            modern.marker().unwrap(),
            "update",
        )
        .unwrap(),
    );
    drop((home_lock, continuations));
    let unrelated =
        RunLock::acquire_path(&home_lock_path(&home, platform).unwrap(), "other clone").unwrap();
    assert!(CommandLocks::restart(&root, &home, &env, platform, marker_name, "update").is_err());
    drop(unrelated);
    CommandLocks::restart(&root, &home, &env, platform, marker_name, "retry").unwrap();
}

#[test]
fn shared_restart_rejects_a_legacy_lock_winner_before_work_can_resume() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    let home = fixture.path().join("home");
    git2::Repository::init(&root).unwrap();
    let env = MapEnv::new();
    let platform = Platform::detect();
    let parent = CommandLocks::acquire(&root, &home, &env, platform, "update").unwrap();
    let (continuation, mode) = parent.prepare_restart().unwrap();
    let lease = RestartLease::new(&root, &env, platform, mode).unwrap();
    let marker = lease.marker().unwrap();
    drop(parent);

    // Simulate an older invocation taking the base lock while the
    // continuation and lease are still present.
    let repository = repository_state_path(&root, &env, platform, LOCK_NAME).unwrap();
    let legacy = open_lock(&repository, false).unwrap();
    legacy.try_lock().unwrap();
    let error = CommandLocks::restart(&root, &home, &env, platform, marker, "update").unwrap_err();
    assert!(
        error.to_string().contains("another dotfiles run"),
        "{error:#}"
    );
    drop(legacy);
    drop(continuation);
}

#[test]
fn self_update_continuation_keeps_the_home_and_checkouts_locked_after_parent_exits() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    let overlay = fixture.path().join("overlay");
    let another_root = fixture.path().join("another");
    let home = fixture.path().join("home");
    let another_home = fixture.path().join("another-home");
    for repository in [&root, &overlay, &another_root] {
        git2::Repository::init(repository).unwrap();
    }
    let env = MapEnv::new();
    let platform = Platform::detect();
    let parent = CommandLocks::acquire(&root, &home, &env, platform, "update").unwrap();
    let (parent_continuation, parent_mode) = parent.prepare_restart().unwrap();
    let parent_lease = RestartLease::new(&root, &env, platform, parent_mode).unwrap();

    // Binary self-update takes place before selecting the overlay lock.
    let mut child = CommandLocks::restart(
        &root,
        &home,
        &env,
        platform,
        parent_lease.marker().unwrap(),
        "update",
    )
    .unwrap();
    child
        .protect_overlay(&overlay, &env, platform, "update")
        .unwrap();
    drop((parent, parent_lease, parent_continuation));

    for (repo, destination) in [
        (&root, &another_home),
        (&another_root, &home),
        (&overlay, &another_home),
    ] {
        let error = CommandLocks::acquire(repo, destination, &env, platform, "remove").unwrap_err();
        assert!(
            error.to_string().contains("another dotfiles run"),
            "{error:#}"
        );
        assert!(error.to_string().contains(".lock"), "{error:#}");
    }
    drop(child);
    for (repo, destination) in [
        (&root, &another_home),
        (&another_root, &home),
        (&overlay, &another_home),
    ] {
        CommandLocks::acquire(repo, destination, &env, platform, "retry").unwrap();
    }
}

#[test]
fn restart_requires_both_a_live_lease_and_its_repository_lock() {
    let root = tempfile::tempdir().unwrap();
    git2::Repository::init(root.path()).unwrap();
    let env = MapEnv::new();
    let platform = Platform::detect();
    let lock = RunLock::acquire(root.path(), &env, platform, "update").unwrap();
    let lease = RestartLease::new(root.path(), &env, platform, RestartLockMode::Legacy).unwrap();
    let marker = lease.marker().unwrap().to_owned();
    verify_restart(root.path(), &env, platform, &marker).unwrap();
    for invalid in [
        "",
        "../.dotfiles-restart-lock",
        ".dotfiles-restart-fake-lock",
    ] {
        assert!(verify_restart(root.path(), &env, platform, invalid.as_ref()).is_err());
    }
    drop(lock);
    assert!(
        verify_restart(root.path(), &env, platform, &marker)
            .unwrap_err()
            .to_string()
            .contains("no active repository lock")
    );
    let path = repository_state_path(root.path(), &env, platform, LOCK_NAME).unwrap();
    let _continuation = hold_continuation(&path).unwrap();
    verify_restart(root.path(), &env, platform, &marker).unwrap();
    drop(lease);
    assert!(verify_restart(root.path(), &env, platform, &marker).is_err());
}

#[test]
fn restart_lock_probes_reject_symlinks_and_hard_links() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    git2::Repository::init(&root).unwrap();
    let env = MapEnv::new();
    let platform = Platform::detect();

    let real_lock = fixture.path().join("real.lock");
    let _held = RunLock::acquire_path(&real_lock, "fixture").unwrap();
    assert!(is_held(&real_lock).unwrap());

    let symlink_lock = fixture.path().join("symlink.lock");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real_lock, &symlink_lock).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&real_lock, &symlink_lock).unwrap();
    assert!(
        is_held(&symlink_lock).is_err(),
        "is_held must reject symlinked lock paths"
    );

    let hard_link_lock = fixture.path().join("hardlink.lock");
    std::fs::hard_link(&real_lock, &hard_link_lock).unwrap();
    let hard_link_err = format!("{:#}", is_held(&hard_link_lock).unwrap_err());
    assert!(
        hard_link_err.contains("multiply linked"),
        "is_held must reject hard-linked lock paths: {hard_link_err}"
    );
    std::fs::remove_file(&hard_link_lock).unwrap();
    assert!(is_held(&real_lock).unwrap());

    let _repo_lock = RunLock::acquire(&root, &env, platform, "update").unwrap();
    let lease = RestartLease::new(&root, &env, platform, RestartLockMode::Legacy).unwrap();
    let lease_marker = lease.marker().unwrap().to_owned();
    let lease_path = root.join(".git").join(&lease_marker);

    let lease_alias = fixture.path().join("lease-alias.lock");
    std::fs::hard_link(&lease_path, &lease_alias).unwrap();
    let lease_err = format!(
        "{:#}",
        verify_restart(&root, &env, platform, &lease_marker).unwrap_err()
    );
    assert!(
        lease_err.contains("multiply linked"),
        "verify_restart must reject hard-linked leases: {lease_err}"
    );
    std::fs::remove_file(&lease_alias).unwrap();
    verify_restart(&root, &env, platform, &lease_marker).unwrap();

    let symlink_lease_name = ".dotfiles-restart-symlink-lock";
    let symlink_lease = root.join(".git").join(symlink_lease_name);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&lease_path, &symlink_lease).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&lease_path, &symlink_lease).unwrap();
    assert!(
        verify_restart(&root, &env, platform, symlink_lease_name.as_ref()).is_err(),
        "verify_restart must reject symlinked leases"
    );

    let repo_lock_path = repository_state_path(&root, &env, platform, LOCK_NAME).unwrap();
    let repo_alias = fixture.path().join("repo-alias.lock");
    std::fs::hard_link(&repo_lock_path, &repo_alias).unwrap();
    let repo_err = format!(
        "{:#}",
        verify_restart(&root, &env, platform, &lease_marker).unwrap_err()
    );
    assert!(
        repo_err.contains("multiply linked"),
        "verify_restart must reject hard-linked repository locks: {repo_err}"
    );
    std::fs::remove_file(&repo_alias).unwrap();
}

#[cfg(unix)]
#[test]
fn read_legacy_owner_accepts_metadata_up_to_limit_and_rejects_oversized_files() {
    let fixture = tempfile::tempdir().unwrap();
    let lock = fixture.path().join("legacy.lock");

    // 2048 bytes exceeds 64 + 1024 (1088) while remaining well within the 64 KiB cap.
    let valid_payload = vec![b'a'; 2048];
    std::fs::write(&lock, &valid_payload).unwrap();
    assert_eq!(read_legacy_owner(&lock).unwrap(), valid_payload);

    let oversized = vec![b'b'; 64 * 1024 + 1];
    std::fs::write(&lock, &oversized).unwrap();
    let err = read_legacy_owner(&lock).unwrap_err().to_string();
    assert!(err.contains("65536-byte limit"), "{err}");
}

#[cfg(unix)]
#[test]
fn unix_legacy_owner_read_enforces_open_in_place_and_size_bound() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    git2::Repository::init(&root).unwrap();
    let env = MapEnv::new();
    let platform = Platform::detect();

    let owner_file = fixture.path().join("legacy-owner.lock");
    std::fs::write(&owner_file, br#"{"pid":1}"#).unwrap();
    assert_eq!(read_legacy_owner(&owner_file).unwrap(), br#"{"pid":1}"#);

    let owner_symlink = fixture.path().join("legacy-owner-symlink.lock");
    std::os::unix::fs::symlink(&owner_file, &owner_symlink).unwrap();
    assert!(
        read_legacy_owner(&owner_symlink).is_err(),
        "read_legacy_owner must reject symlinks"
    );

    let owner_hard_link = fixture.path().join("legacy-owner-hardlink.lock");
    std::fs::hard_link(&owner_file, &owner_hard_link).unwrap();
    let hard_link_err = format!("{:#}", read_legacy_owner(&owner_hard_link).unwrap_err());
    assert!(
        hard_link_err.contains("multiply linked"),
        "read_legacy_owner must reject hard links: {hard_link_err}"
    );
    std::fs::remove_file(&owner_hard_link).unwrap();

    let oversized = fixture.path().join("legacy-owner-oversized.lock");
    std::fs::write(&oversized, vec![b'x'; 64 * 1024 + 1]).unwrap();
    let limit_err = format!("{:#}", read_legacy_owner(&oversized).unwrap_err());
    assert!(
        limit_err.contains("limit"),
        "read_legacy_owner must bound reads: {limit_err}"
    );

    let _repo_lock = RunLock::acquire(&root, &env, platform, "update").unwrap();
    let repo_lock_path = repository_state_path(&root, &env, platform, LOCK_NAME).unwrap();
    let repo_alias = fixture.path().join("repo-alias.lock");
    std::fs::hard_link(&repo_lock_path, &repo_alias).unwrap();
    let legacy_err = format!(
        "{:#}",
        verify_restart(&root, &env, platform, "1".as_ref()).unwrap_err()
    );
    assert!(
        legacy_err.contains("multiply linked"),
        "legacy verify_restart must reject hard-linked repository locks: {legacy_err}"
    );
    std::fs::remove_file(&repo_alias).unwrap();
}

#[test]
fn restart_lease_cannot_be_claimed_concurrently_by_a_second_process() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("repository");
    git2::Repository::init(&root).unwrap();
    let home = fixture.path().join("home");
    let env = MapEnv::new();
    let platform = Platform::detect();
    let locks = CommandLocks::acquire(&root, &home, &env, platform, "update").unwrap();
    let (_continuations, mode) = locks.prepare_restart().unwrap();
    let lease = RestartLease::new(&root, &env, platform, mode).unwrap();
    let marker = lease.marker().unwrap().to_owned();

    let first = CommandLocks::restart(&root, &home, &env, platform, &marker, "update").unwrap();
    let second_err = CommandLocks::restart(&root, &home, &env, platform, &marker, "update")
        .expect_err("a live restart lease must not be claimed concurrently");
    assert!(
        second_err.to_string().contains("another dotfiles run"),
        "{second_err:#}"
    );
    drop(first);
    drop(lease);
    assert!(
        !root
            .join(".git")
            .join(format!("{}.claim", marker.to_string_lossy()))
            .exists(),
        "dropping the restart lease must clean up its claim sidecar"
    );
}
