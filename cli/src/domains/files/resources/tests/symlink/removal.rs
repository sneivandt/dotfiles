use super::*;

#[test]
fn failed_materialization_keeps_original_link_and_cleans_staging() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let source = root.join("source");
    let target = root.join("target");
    std::fs::write(&source, "managed content").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &target).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&source, &target).unwrap();
    let original_link = std::fs::read_link(&target).unwrap();
    std::fs::remove_file(&source).unwrap();
    let resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );

    let error = resource.remove().unwrap_err();
    let detail = format!("{error:#}");
    assert!(
        detail.contains("inspect copy source")
            && detail.contains("source does not exist")
            && detail.contains(&source.display().to_string()),
        "{detail}"
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), original_link);
    assert_eq!(
        std::fs::read_dir(&root).unwrap().count(),
        1,
        "staging must be removed"
    );

    std::fs::write(&source, "restored content").unwrap();
    assert_eq!(resource.remove().unwrap(), ResourceChange::Applied);
    assert!(!std::fs::symlink_metadata(&target).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(target).unwrap(), "restored content");
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn materialization_preserves_a_link_retargeted_after_state_discovery() {
    for directory in [false, true] {
        let fixture = tempfile::tempdir_in(".").unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let source = root.join("source");
        let user = root.join("user");
        let target = root.join("target");
        let content_path = |path: &Path| {
            if directory {
                path.join("content")
            } else {
                path.to_path_buf()
            }
        };
        if directory {
            std::fs::create_dir(&source).unwrap();
            std::fs::create_dir(&user).unwrap();
        }
        std::fs::write(content_path(&source), "managed content").unwrap();
        std::fs::write(content_path(&user), "user content").unwrap();
        crate::infra::fs::create_native_symlink(&source, &target, directory).unwrap();
        let resource = SymlinkResource::new(source.clone(), target.clone(), system_executor());
        assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);

        if cfg!(windows) && directory {
            std::fs::remove_dir(&target).unwrap();
        } else {
            std::fs::remove_file(&target).unwrap();
        }
        crate::infra::fs::create_native_symlink(Path::new("user"), &target, directory).unwrap();

        let error = resource.remove().unwrap_err();
        assert!(
            format!("{error:#}").contains("no longer points to the managed source"),
            "{error:#}"
        );
        assert_eq!(std::fs::read_link(&target).unwrap(), Path::new("user"));
        assert_eq!(
            std::fs::read_to_string(content_path(&target)).unwrap(),
            "user content"
        );
        assert_eq!(
            std::fs::read_to_string(content_path(&source)).unwrap(),
            "managed content"
        );
        assert_eq!(
            std::fs::read_dir(&root).unwrap().count(),
            3,
            "failed materialization must clean its staging path"
        );
    }
}

#[test]
fn copy_dir_into_place_preserves_an_unrelated_former_staging_directory() {
    let temp_dir = tempfile::tempdir().unwrap();
    let source = temp_dir.path().join("source");
    let target = temp_dir.path().join("target");
    let stale_tmp = temp_dir.path().join("target_dotfiles_tmp");

    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("kept.txt"), "fresh").unwrap();
    std::fs::create_dir(&stale_tmp).unwrap();
    std::fs::write(stale_tmp.join("stale.txt"), "stale").unwrap();

    copy_dir_into_place(&source, &target, temp_dir.path()).unwrap();

    assert_eq!(
        std::fs::read_to_string(target.join("kept.txt")).unwrap(),
        "fresh"
    );
    assert!(!target.join("stale.txt").exists());
    assert_eq!(
        std::fs::read_to_string(stale_tmp.join("stale.txt")).unwrap(),
        "stale",
        "materialization must clean up only the temporary directory it created"
    );
}

#[test]
fn absent_source_only_blocks_removal_when_restoring_an_absent_target() {
    let fixture = tempfile::tempdir().unwrap();
    let resource = SymlinkResource::new(
        fixture.path().join("missing-source"),
        fixture.path().join("missing-target"),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );
    assert_eq!(resource.removal_state().unwrap(), ResourceState::Missing);
    assert_eq!(resource.remove().unwrap(), ResourceChange::AlreadyCorrect);
    assert!(!resource.target.exists());
    assert!(matches!(
        resource.with_restore_missing(true).removal_state().unwrap(),
        ResourceState::Unknown { reason } if reason.contains("source does not exist")
    ));
}

#[test]
fn remove_materializes_files_and_directories_even_when_links_are_gone() {
    for directory in [false, true] {
        for missing_link in [false, true] {
            let fixture = tempfile::tempdir_in(".").unwrap();
            let root = fixture.path().canonicalize().unwrap();
            let source = root.join("source");
            let target = root.join("target");
            let files = if directory {
                std::fs::create_dir_all(source.join("sub")).unwrap();
                &[("a.txt", "aaa"), ("sub/b.txt", "bbb")][..]
            } else {
                &[("", "hello dotfiles")][..]
            };
            let content_path = |base: &Path, relative: &str| {
                if relative.is_empty() {
                    base.to_path_buf()
                } else {
                    base.join(relative)
                }
            };
            for &(relative, content) in files {
                std::fs::write(content_path(&source, relative), content).unwrap();
            }
            #[cfg(unix)]
            if directory {
                use std::os::unix::fs::PermissionsExt as _;
                for (relative, mode) in [("", 0o700), ("sub", 0o750)] {
                    std::fs::set_permissions(
                        source.join(relative),
                        std::fs::Permissions::from_mode(mode),
                    )
                    .unwrap();
                }
            }
            let resource = SymlinkResource::new(
                source.clone(),
                target.clone(),
                Arc::new(crate::infra::exec::MockExecutor::new()),
            );
            let resource = resource.with_restore_missing(missing_link);
            resource.apply().unwrap();
            assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
            if missing_link {
                if cfg!(windows) && directory {
                    std::fs::remove_dir(&target).unwrap();
                } else {
                    std::fs::remove_file(&target).unwrap();
                }
                assert!(target.symlink_metadata().is_err(), "target must be absent");
            }

            assert_eq!(resource.remove().unwrap(), ResourceChange::Applied);

            let metadata = target.symlink_metadata().unwrap();
            assert!(
                !metadata.is_symlink(),
                "materialization must replace the link"
            );
            assert_eq!(metadata.is_dir(), directory);
            assert_eq!(metadata.is_file(), !directory);
            for &(relative, content) in files {
                assert_eq!(
                    std::fs::read_to_string(content_path(&target, relative)).unwrap(),
                    content
                );
                assert_eq!(
                    std::fs::read_to_string(content_path(&source, relative)).unwrap(),
                    content
                );
            }
            #[cfg(unix)]
            if directory {
                use std::os::unix::fs::PermissionsExt as _;
                for (relative, mode) in [("", 0o700), ("sub", 0o750)] {
                    assert_eq!(
                        std::fs::metadata(target.join(relative))
                            .unwrap()
                            .permissions()
                            .mode()
                            & 0o777,
                        mode,
                        "materialization must preserve directory permissions"
                    );
                }
            }
            let (relative, original_content) = files[0];
            let materialized_file = content_path(&target, relative);
            std::fs::write(&materialized_file, "user edit after uninstall").unwrap();
            assert!(matches!(
                resource.remove().unwrap(),
                ResourceChange::Skipped { .. }
            ));
            assert_eq!(
                std::fs::read_to_string(&materialized_file).unwrap(),
                "user edit after uninstall"
            );
            assert_eq!(
                std::fs::read_to_string(content_path(&source, relative)).unwrap(),
                original_content
            );
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        }
    }
}

#[test]
fn remove_does_not_overwrite_user_files_or_directories() {
    for directory in [false, true] {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        let (source_file, user_file) = if directory {
            std::fs::create_dir(&source).unwrap();
            std::fs::create_dir(&target).unwrap();
            (source.join("source.txt"), target.join("user.txt"))
        } else {
            (source.clone(), target.clone())
        };
        std::fs::write(source_file, "source content").unwrap();
        std::fs::write(&user_file, "user content").unwrap();
        let resource = SymlinkResource::new(source, target, system_executor());
        let result = resource.remove().unwrap();
        assert!(
            matches!(result, ResourceChange::Skipped { .. }),
            "remove must preserve non-link targets, got {result:?}"
        );
        assert_eq!(std::fs::read_to_string(user_file).unwrap(), "user content");
    }
}

#[cfg(unix)]
#[test]
fn missing_managed_source_legacy_source_and_removal_description_contracts() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let legacy = root.join("legacy");
    let other = root.join("other");
    let target = root.join("target");

    let resource = SymlinkResource::new(&source, &target, system_executor())
        .with_legacy_source(Some(legacy.clone()));
    assert_eq!(
        resource.removal_description(),
        format!("{} from {}", target.display(), source.display())
    );

    // 1. Target absent -> false.
    assert!(!resource.has_missing_managed_source().unwrap());

    // 2. Target is a regular file -> false.
    std::fs::write(&target, "plain").unwrap();
    assert!(!resource.has_missing_managed_source().unwrap());
    std::fs::remove_file(&target).unwrap();

    // 3. Target is a symlink pointing to an unrelated missing path -> false.
    std::os::unix::fs::symlink(&other, &target).unwrap();
    assert!(!resource.has_missing_managed_source().unwrap());
    std::fs::remove_file(&target).unwrap();

    // 4. Target points to managed source while source exists -> false.
    std::fs::write(&source, "present").unwrap();
    std::os::unix::fs::symlink(&source, &target).unwrap();
    assert!(!resource.has_missing_managed_source().unwrap());

    // 5. Managed source disappears while target still points to it -> true.
    std::fs::remove_file(&source).unwrap();
    assert!(resource.has_missing_managed_source().unwrap());
    std::fs::remove_file(&target).unwrap();

    // 6. Legacy link is NOT retired while the legacy source still exists on disk.
    std::fs::write(&source, "new").unwrap();
    std::fs::write(&legacy, "still-here").unwrap();
    std::os::unix::fs::symlink(&legacy, &target).unwrap();
    assert!(
        matches!(
            resource.current_state().unwrap(),
            ResourceState::Invalid { .. }
        ),
        "existing legacy source must not be treated as a retired link"
    );

    // Once the legacy source is gone, the link is recognized as a retired legacy link.
    std::fs::remove_file(&legacy).unwrap();
    assert!(
        matches!(
            resource.current_state().unwrap(),
            ResourceState::Incorrect { .. }
        ),
        "removed legacy source should be eligible for migration"
    );
}

#[cfg(unix)]
#[test]
fn symlink_removal_state_and_remove_enforce_validation_recovery_and_legacy_boundaries() {
    use base64::Engine as _;
    use sha2::{Digest as _, Sha256};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let source = root.join("source");
    let legacy = root.join("legacy");
    let other = root.join("other");
    let target = root.join("target");
    std::fs::write(&source, "managed").unwrap();
    std::fs::write(&other, "unrelated").unwrap();

    // 1. Validation error causes remove() to skip without replacing the existing symlink.
    std::os::unix::fs::symlink(&source, &target).unwrap();
    let invalid = SymlinkResource::new(source.clone(), target.clone(), system_executor())
        .with_validation_error(Some("git symlink placeholder".into()));
    assert!(matches!(
        invalid.remove().unwrap(),
        ResourceChange::Skipped { .. }
    ));
    assert!(
        target.symlink_metadata().unwrap().is_symlink(),
        "invalid resource must leave existing symlink untouched on remove"
    );
    std::fs::remove_file(&target).unwrap();

    // 2. removal_state() rejects a regular file and an unmanaged symlink as Incorrect.
    let resource = SymlinkResource::new(source, target.clone(), system_executor())
        .with_legacy_source(Some(legacy.clone()));
    std::fs::write(&target, "user file").unwrap();
    assert!(matches!(
        resource.removal_state().unwrap(),
        ResourceState::Incorrect { ref current } if current == "target is not a managed link"
    ));
    std::fs::remove_file(&target).unwrap();

    std::os::unix::fs::symlink(&other, &target).unwrap();
    assert!(matches!(
        resource.removal_state().unwrap(),
        ResourceState::Incorrect { ref current } if current == "target is not a managed link"
    ));
    std::fs::remove_file(&target).unwrap();

    // 3. removal_state() treats a retired legacy link as Correct (removable),
    //    but rejects it when the legacy source still exists.
    std::fs::write(&legacy, "old").unwrap();
    std::os::unix::fs::symlink(&legacy, &target).unwrap();
    assert!(matches!(
        resource.removal_state().unwrap(),
        ResourceState::Incorrect { ref current } if current == "target is not a managed link"
    ));
    std::fs::remove_file(&legacy).unwrap();
    assert_eq!(resource.removal_state().unwrap(), ResourceState::Correct);

    // 4. removal_state() and direct remove() both fail closed when a leftover
    //    recovery directory exists (even if the target itself is already absent).
    let name = target.file_name().unwrap();
    let digest = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(name.as_encoded_bytes()));
    let recovery = target.with_file_name(format!(".dotfiles-materialize-link-{digest}"));
    std::fs::create_dir(&recovery).unwrap();
    let error = resource.removal_state().unwrap_err();
    assert!(
        format!("{error:#}").contains("unfinished removal"),
        "{error:#}"
    );
    std::fs::remove_file(&target).unwrap();
    let remove_error = resource.remove().unwrap_err();
    assert!(
        format!("{remove_error:#}").contains("unfinished removal"),
        "{remove_error:#}"
    );
    std::fs::remove_dir(&recovery).unwrap();
}
