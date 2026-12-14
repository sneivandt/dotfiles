use super::*;

#[test]
fn apply_preserves_nonempty_user_directory() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let source = fixture.path().join("source");
    let target = fixture.path().join("target");
    std::fs::write(&source, "managed content").unwrap();
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("user-file"), "user content").unwrap();
    let resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );

    let error = resource.apply().unwrap_err();
    assert!(format!("{error:#}").contains("move it aside"), "{error:#}");
    assert!(std::fs::symlink_metadata(&target).unwrap().is_dir());
    assert_eq!(
        std::fs::read_to_string(target.join("user-file")).unwrap(),
        "user content"
    );
    assert_eq!(std::fs::read_to_string(source).unwrap(), "managed content");
}

#[test]
fn source_entries_are_not_replaced_through_an_aliased_target_parent() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let sources = root.join("sources");
    let home = root.join("home");
    std::fs::create_dir(&sources).unwrap();
    std::fs::create_dir(&home).unwrap();
    std::fs::write(sources.join("managed"), "source content").unwrap();
    crate::infra::fs::create_native_symlink(Path::new("managed"), &sources.join("alias"), false)
        .unwrap();
    crate::infra::fs::create_native_symlink(&sources, &home.join(".config"), true).unwrap();
    let original_config_target = std::fs::read_link(home.join(".config")).unwrap();
    assert!(paths_equal(&original_config_target, &sources));
    for (source, target, expected_reason) in [
        (
            "managed",
            "managed",
            "target aliases the source entry through its parent directory",
        ),
        (
            "alias",
            "alias",
            "target aliases the source entry through its parent directory",
        ),
        (
            "alias",
            "managed",
            "target resolves to the source instead of a separate managed link",
        ),
    ] {
        let resource = SymlinkResource::new(
            sources.join(source),
            home.join(".config").join(target),
            system_executor(),
        );
        assert_eq!(
            resource.current_state().unwrap(),
            ResourceState::Invalid {
                reason: expected_reason.to_string(),
            },
            "{source} -> {target} would mutate the source entry"
        );
        assert!(resource.apply().is_err(), "{source} -> {target}");
        assert!(
            matches!(resource.remove().unwrap(), ResourceChange::Skipped { .. }),
            "{source} -> {target}"
        );
        assert_eq!(
            std::fs::read_to_string(sources.join("managed")).unwrap(),
            "source content"
        );
        assert_eq!(
            std::fs::read_link(sources.join("alias")).unwrap(),
            Path::new("managed")
        );
        assert_eq!(
            std::fs::read_link(home.join(".config")).unwrap(),
            original_config_target
        );
    }

    let independent_target = home.join("managed");
    let independent = SymlinkResource::new(
        sources.join("managed"),
        independent_target.clone(),
        system_executor(),
    );
    independent.apply().unwrap();
    assert_eq!(independent.current_state().unwrap(), ResourceState::Correct);
    assert_eq!(independent.remove().unwrap(), ResourceChange::Applied);
    assert_eq!(
        std::fs::read_to_string(independent_target).unwrap(),
        "source content"
    );
    assert_eq!(
        std::fs::read_to_string(sources.join("managed")).unwrap(),
        "source content"
    );
}

#[test]
fn retired_parent_link_cannot_turn_checkout_entries_into_home_targets() {
    let fixture = tempfile::tempdir().unwrap();
    let home = fixture.path().canonicalize().unwrap();
    let repo = home.join("checkout");
    let sources = repo.join("symlinks");
    let source = sources.join("settings");
    let old_source = sources.join("old-directory");
    let old_parent = home.join(".app");
    std::fs::create_dir_all(&old_source).unwrap();
    std::fs::write(&source, "managed").unwrap();
    crate::infra::fs::create_native_symlink(&old_source, &old_parent, true).unwrap();
    let tracked_link = old_source.join("existing");
    let referent = Path::new("../settings");
    crate::infra::fs::create_native_symlink(referent, &tracked_link, false).unwrap();
    let executor: Arc<dyn Executor> = Arc::new(crate::infra::exec::MockExecutor::new());

    for name in ["existing", "absent"] {
        let target = old_parent.join(name);
        let resource = SymlinkResource::new(&source, &target, Arc::clone(&executor))
            .with_display_roots(&home, &repo)
            .with_restore_missing(true)
            .with_external_target_allowed(true);
        assert!(
            matches!(resource.current_state().unwrap(), ResourceState::Invalid { reason }
                if reason.contains("managed source tree"))
        );
        assert!(matches!(
            resource.removal_state().unwrap(),
            ResourceState::Unknown { .. }
        ));
        assert!(resource.apply().is_err());
        assert!(resource.remove().is_err());
        assert_eq!(std::fs::read_link(&tracked_link).unwrap(), referent);
        assert_eq!(std::fs::read_dir(&old_source).unwrap().count(), 1);
    }

    std::fs::rename(&old_parent, home.join(".app.previous")).unwrap();
    let target = old_parent.join("existing");
    let resource =
        SymlinkResource::new(&source, &target, executor).with_display_roots(&home, &repo);
    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
    assert_eq!(resource.remove().unwrap(), ResourceChange::Applied);
    assert!(!target.is_symlink());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "managed");
    assert_eq!(std::fs::read_link(&tracked_link).unwrap(), referent);
}

#[test]
fn applying_correct_symlink_preserves_its_relative_target() {
    for directory in [false, true] {
        let fixture = tempfile::tempdir_in(".").unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let source = root.join("source");
        let target = root.join("target");
        if directory {
            std::fs::create_dir(&source).unwrap();
        } else {
            std::fs::write(&source, "managed content").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("source", &target).unwrap();
        #[cfg(windows)]
        if directory {
            std::os::windows::fs::symlink_dir("source", &target).unwrap();
        } else {
            std::os::windows::fs::symlink_file("source", &target).unwrap();
        }
        let resource = SymlinkResource::new(
            source,
            target.clone(),
            Arc::new(crate::infra::exec::MockExecutor::new()),
        );

        assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
        for _ in 0..2 {
            assert_eq!(resource.apply().unwrap(), ResourceChange::AlreadyCorrect);
            assert_eq!(std::fs::read_link(&target).unwrap(), Path::new("source"));
        }
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    }
}

#[test]
fn symlink_apply_requires_existing_target_to_be_moved_aside() {
    for directory in [false, true] {
        for existing in ["file", "empty directory", "wrong link", "dangling link"] {
            let fixture = tempfile::tempdir_in(".").unwrap();
            let root = fixture.path().canonicalize().unwrap();
            let source = root.join("source");
            let target = root.join("target");
            let other = root.join("other");
            let source_file = if directory {
                std::fs::create_dir(&source).unwrap();
                source.join("content")
            } else {
                source.clone()
            };
            std::fs::write(&source_file, "managed content").unwrap();
            std::fs::write(&other, "unmanaged content").unwrap();
            match existing {
                "file" => std::fs::write(&target, "replaced content").unwrap(),
                "empty directory" => std::fs::create_dir(&target).unwrap(),
                "wrong link" => {
                    crate::infra::fs::create_native_symlink(&other, &target, false).unwrap();
                }
                "dangling link" => {
                    crate::infra::fs::create_native_symlink(&root.join("absent"), &target, false)
                        .unwrap();
                }
                _ => panic!("unexpected target kind: {existing}"),
            }
            let resource = SymlinkResource::new(
                source,
                target.clone(),
                Arc::new(crate::infra::exec::MockExecutor::new()),
            );

            assert!(
                matches!(
                    resource.current_state().unwrap(),
                    ResourceState::Invalid { .. }
                ),
                "directory={directory}, existing={existing}"
            );
            let error = resource.apply().unwrap_err();
            assert!(format!("{error:#}").contains("move it aside"));
            let backup = root.join("backup");
            std::fs::rename(&target, &backup).unwrap();
            assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
            assert!(target.symlink_metadata().unwrap().is_symlink());
            assert!(paths_equal(
                &std::fs::read_link(&target).unwrap(),
                &resource.source
            ));
            assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
            assert_eq!(resource.apply().unwrap(), ResourceChange::AlreadyCorrect);
            assert_eq!(
                std::fs::read_to_string(&source_file).unwrap(),
                "managed content"
            );
            assert_eq!(
                std::fs::read_to_string(&other).unwrap(),
                "unmanaged content"
            );
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 4);
        }
    }
}

#[track_caller]
fn assert_dry_run_target_unchanged(parent: &Path, target: &Path, existing: &str) {
    if existing == "missing" {
        assert!(!parent.exists(), "preview must not create target parents");
        assert!(target.symlink_metadata().is_err());
    } else {
        assert_eq!(std::fs::read_dir(parent).unwrap().count(), 1);
        match existing {
            "file" => {
                assert!(target.symlink_metadata().unwrap().is_file());
                assert_eq!(std::fs::read_to_string(target).unwrap(), "user content");
            }
            "directory" => {
                assert!(target.symlink_metadata().unwrap().is_dir());
                assert_eq!(
                    std::fs::read_to_string(target.join("user-file")).unwrap(),
                    "user content"
                );
            }
            _ => assert!(target.symlink_metadata().unwrap().is_symlink()),
        }
    }
}

#[test]
fn symlink_apply_and_remove_dry_runs_preserve_every_target_kind() {
    use crate::engine::{ProcessOpts, process_resources, process_resources_remove};
    use crate::test_helpers::{ContextBuilder, task_batch};

    for directory in [false, true] {
        for existing in ["missing", "managed", "file", "directory", "dangling"] {
            let fixture = tempfile::tempdir_in(".").unwrap();
            let root = fixture.path().canonicalize().unwrap();
            let source = root.join("source");
            let parent = root.join("home");
            let target = parent.join("target");
            let source_file = if directory {
                std::fs::create_dir(&source).unwrap();
                source.join("content")
            } else {
                source.clone()
            };
            std::fs::write(&source_file, "managed content").unwrap();
            if existing != "missing" {
                std::fs::create_dir(&parent).unwrap();
            }
            match existing {
                "managed" => {
                    crate::infra::fs::create_native_symlink(&source, &target, directory).unwrap();
                }
                "file" => std::fs::write(&target, "user content").unwrap(),
                "directory" => {
                    std::fs::create_dir(&target).unwrap();
                    std::fs::write(target.join("user-file"), "user content").unwrap();
                }
                "dangling" => {
                    crate::infra::fs::create_native_symlink(
                        Path::new("missing-user-source"),
                        &target,
                        false,
                    )
                    .unwrap();
                }
                "missing" => {}
                _ => panic!("unexpected target kind: {existing}"),
            }
            let original_link = std::fs::read_link(&target).ok();
            let resource = SymlinkResource::new(
                source,
                target.clone(),
                Arc::new(crate::infra::exec::MockExecutor::new()),
            );
            let ctx = ContextBuilder::new(root)
                .overlay(None)
                .build()
                .with_dry_run(true);
            for remove in [false, true] {
                let result = if remove {
                    process_resources_remove(&ctx, [resource.clone()], "unlink")
                } else {
                    process_resources(&ctx, [resource.clone()], &ProcessOpts::strict("link"))
                }
                .unwrap();
                let expected_change = if remove {
                    existing == "managed"
                } else {
                    existing == "missing"
                };
                let blocked = !remove && !matches!(existing, "missing" | "managed");
                let stats = task_batch(&result);
                assert_eq!(
                    stats.changed_count(),
                    u32::from(expected_change),
                    "directory={directory}, existing={existing}, remove={remove}"
                );
                assert_eq!(
                    stats.already_ok_count(),
                    u32::from(!expected_change && !blocked)
                );
                assert_eq!(stats.failed_count(), u32::from(blocked));
                assert_eq!(stats.skipped_count(), 0);
                assert_eq!(
                    std::fs::read_to_string(&source_file).unwrap(),
                    "managed content"
                );
                assert_eq!(std::fs::read_link(&target).ok(), original_link);
                assert_dry_run_target_unchanged(&parent, &target, existing);
            }
        }
    }
}
