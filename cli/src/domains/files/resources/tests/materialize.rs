use super::*;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

const INTERRUPTION_ROOT: &str = "DOTFILES_TEST_MATERIALIZATION_INTERRUPTION_ROOT";

#[test]
fn failed_readonly_materialization_cleans_staged_files_and_preserves_symlink_targets() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path();

    // Failing file materialization on a read-only source must clean up the staged file.
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();
    let source = src_dir.join("readonly.txt");
    std::fs::write(&source, "readonly-content").unwrap();
    let mut perms = std::fs::metadata(&source).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&source, perms).unwrap();

    let target = dst_dir.join("target.txt");
    std::fs::write(&target, "existing-non-link").unwrap();
    assert!(copy_file_into_place(&source, &target, &source, false).is_err());

    let remaining: Vec<_> = std::fs::read_dir(&dst_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        remaining,
        vec![std::ffi::OsString::from("target.txt")],
        "no staged temporary file should remain after failed materialization"
    );

    // clear_readonly_tree must clear read-only flags on nested files/dirs without
    // following symlinks to external read-only files.
    let outside = root.join("outside-readonly.txt");
    std::fs::write(&outside, "keep-ro").unwrap();
    let mut outside_perms = std::fs::metadata(&outside).unwrap().permissions();
    outside_perms.set_readonly(true);
    std::fs::set_permissions(&outside, outside_perms).unwrap();

    let staged = root.join("staged-tree");
    let nested = staged.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let nested_file = nested.join("file.txt");
    std::fs::write(&nested_file, "nested").unwrap();
    let mut file_perms = std::fs::metadata(&nested_file).unwrap().permissions();
    file_perms.set_readonly(true);
    std::fs::set_permissions(&nested_file, file_perms).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, nested.join("link-to-outside")).unwrap();

    clear_readonly_tree(&staged).unwrap();
    assert!(
        !std::fs::metadata(&nested_file)
            .unwrap()
            .permissions()
            .readonly()
    );
    assert!(
        std::fs::metadata(&outside)
            .unwrap()
            .permissions()
            .readonly(),
        "symlink targets outside the staged tree must remain read-only"
    );

    // Restore write permissions on fixture read-only files so tempdir cleanup succeeds on Windows too.
    clear_readonly_if_not_link(&source).unwrap();
    clear_readonly_if_not_link(&outside).unwrap();
}

#[test]
fn discard_staged_file_removes_files_ignores_missing_and_propagates_errors() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();

    // Missing file is ignored.
    discard_staged_file(&root.join("does-not-exist")).unwrap();

    // Regular file is removed.
    let regular = root.join("regular.txt");
    std::fs::write(&regular, "data").unwrap();
    discard_staged_file(&regular).unwrap();
    assert!(!regular.exists());

    // Read-only file is removed cleanly on both Unix and Windows.
    let readonly = root.join("readonly.txt");
    std::fs::write(&readonly, "ro").unwrap();
    let mut perms = std::fs::metadata(&readonly).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&readonly, perms).unwrap();
    discard_staged_file(&readonly).unwrap();
    assert!(!readonly.exists());

    // Directory cannot be removed as a file and must surface an error.
    let dir = root.join("subdir");
    std::fs::create_dir(&dir).unwrap();
    assert!(discard_staged_file(&dir).is_err());

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;

        // A read-only file locked with share_mode(0) fails remove_file with a sharing
        // violation (not PermissionDenied), so discard_staged_file must leave its
        // read-only bit intact and return an error.
        let locked = root.join("locked-ro.txt");
        std::fs::write(&locked, "locked").unwrap();
        let mut locked_perms = std::fs::metadata(&locked).unwrap().permissions();
        locked_perms.set_readonly(true);
        std::fs::set_permissions(&locked, locked_perms).unwrap();
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        assert!(discard_staged_file(&locked).is_err());
        assert!(std::fs::metadata(&locked).unwrap().permissions().readonly());
        drop(handle);
        clear_readonly_if_not_link(&locked).unwrap();

        // make_staged_tree_removable_windows clears read-only attributes on a tree.
        let staged_tree = root.join("staged-ro-tree");
        std::fs::create_dir(&staged_tree).unwrap();
        let tree_file = staged_tree.join("ro.txt");
        std::fs::write(&tree_file, "ro").unwrap();
        let mut tree_perms = std::fs::metadata(&tree_file).unwrap().permissions();
        tree_perms.set_readonly(true);
        std::fs::set_permissions(&tree_file, tree_perms).unwrap();
        make_staged_tree_removable_windows(&staged_tree).unwrap();
        assert!(
            !std::fs::metadata(&tree_file)
                .unwrap()
                .permissions()
                .readonly()
        );
    }
}

#[test]
fn discard_staged_file_with_readonly_fallback_retries_only_on_permission_denied() {
    let sample = Path::new("sample.txt");

    let mut ok_attempts = 0usize;
    discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            ok_attempts += 1;
            Ok(())
        },
        |_| panic!("clear_readonly must not run when remove_file succeeds"),
    )
    .unwrap();
    assert_eq!(ok_attempts, 1);

    let mut missing_attempts = 0usize;
    discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            missing_attempts += 1;
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        },
        |_| panic!("clear_readonly must not run on NotFound"),
    )
    .unwrap();
    assert_eq!(missing_attempts, 1);

    let mut retry_ok_attempts = 0usize;
    let mut cleared = false;
    discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            retry_ok_attempts += 1;
            if retry_ok_attempts == 1 {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                Ok(())
            }
        },
        |_| {
            cleared = true;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(retry_ok_attempts, 2);
    assert!(cleared);

    let mut clear_fail_attempts = 0usize;
    let clear_err = discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            clear_fail_attempts += 1;
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        },
        |_| Err(anyhow::anyhow!("clear failed")),
    )
    .unwrap_err();
    assert_eq!(clear_fail_attempts, 1);
    assert!(clear_err.to_string().contains("clear failed"));

    let mut retry_fail_attempts = 0usize;
    let retry_err = discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            retry_fail_attempts += 1;
            if retry_fail_attempts == 1 {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                Err(std::io::Error::other("still locked"))
            }
        },
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(retry_fail_attempts, 2);
    assert!(retry_err.to_string().contains("still locked"));

    let mut other_attempts = 0usize;
    let other_err = discard_staged_file_with_readonly_fallback(
        sample,
        |_| {
            other_attempts += 1;
            Err(std::io::Error::other("sharing violation"))
        },
        |_| panic!("clear_readonly must not run on non-PermissionDenied errors"),
    )
    .unwrap_err();
    assert_eq!(other_attempts, 1);
    assert!(other_err.to_string().contains("sharing violation"));
}

#[test]
fn a_disappeared_link_stays_missing_without_explicit_restoration() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let target = root.join("target");
    std::fs::write(&source, "source").unwrap();
    let error = copy_into_place(&source, &target, &source, &[root], false).unwrap_err();
    assert!(format!("{error:#}").contains("managed link disappeared"));
    assert!(!target.exists());
    copy_into_place(&source, &target, &source, &[root], true).unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "source");
}

#[cfg(unix)]
#[test]
fn discard_staged_tree_does_not_chmod_on_non_permission_error_and_stays_in_tree_handles_missing_and_loop()
 {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();

    // discard_staged_tree on a read-only regular file fails with non-PermissionDenied
    // and must NOT chmod it to 0o700.
    let file = root.join("regular-file");
    std::fs::write(&file, "keep").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let error = discard_staged_tree(&file).unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::NotADirectory
    );
    assert_eq!(
        std::fs::symlink_metadata(&file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o444
    );

    // stays_in_tree: missing plain child stays in tree (Ok(true)), killing NotFound -> false / !=.
    assert!(stays_in_tree(root, root, Path::new("missing-leaf")).unwrap());

    // stays_in_tree: symlink loop fails canonicalize with non-NotFound (ELOOP) and must
    // propagate directly without the "cannot resolve link component" NotFound context.
    let loop_link = root.join("loop-a");
    std::os::unix::fs::symlink("loop-a", &loop_link).unwrap();
    let err = stays_in_tree(root, root, Path::new("loop-a")).unwrap_err();
    assert!(
        !format!("{err:#}").contains("cannot resolve link component"),
        "non-NotFound error must not take NotFound link branch: {err:#}"
    );
}

#[test]
#[ignore = "subprocess fixture for interrupted publication"]
fn interrupt_publication() {
    let root = std::path::PathBuf::from(std::env::var_os(INTERRUPTION_ROOT).unwrap());
    publish(
        &root.join("source"),
        &root.join("stage"),
        &root.join("target"),
        true,
        |_, _| std::process::exit(73),
    )
    .unwrap();
}

#[test]
fn interrupted_publication_identifies_the_original_link_for_recovery() {
    use crate::infra::exec::{CommandSpec, Executor as _, ProcessExecutor};
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let target = root.join("target");
    let staged = root.join("stage");
    std::fs::write(&source, "source").unwrap();
    std::fs::write(&staged, "replacement").unwrap();
    crate::infra::fs::create_native_symlink(Path::new("source"), &target, false).unwrap();
    let result = ProcessExecutor::system()
        .execute(
            CommandSpec::new(std::env::current_exe().unwrap())
                .args(&[
                    "--ignored",
                    "--exact",
                    "domains::files::resources::symlink::materialize::tests::interrupt_publication",
                ])
                .env(INTERRUPTION_ROOT, root.as_os_str())
                .timeout(std::time::Duration::from_secs(20))
                .unchecked(),
        )
        .unwrap();
    assert_eq!(result.code, Some(73), "{result:?}");
    let backup = recovery_directory(&target);
    assert!(!target.exists());
    assert!(
        check_recovery(&target)
            .unwrap_err()
            .to_string()
            .contains(&backup.display().to_string())
    );
    rename_noreplace(&backup.join("original"), &target).unwrap();
    std::fs::remove_dir(backup).unwrap();
    publish(&source, &staged, &target, true, rename_noreplace).unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "replacement");
}

#[test]
fn unwinding_during_publication_preserves_the_original_and_blocks_retry() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let target = root.join("target");
    let staged = root.join("stage");
    std::fs::write(&source, "source").unwrap();
    std::fs::write(&staged, "replacement").unwrap();
    let referent = Path::new("source");
    crate::infra::fs::create_native_symlink(referent, &target, false).unwrap();

    let interrupted = std::panic::catch_unwind(|| {
        publish(&source, &staged, &target, false, |_, _| {
            panic!("interrupted while placing the staged copy")
        })
    });
    assert!(interrupted.is_err());
    let recovery = recovery_directory(&target);
    let original = recovery.join("original");
    assert_eq!(std::fs::read_link(&original).unwrap(), referent);
    let retry = publish(&source, &staged, &target, true, rename_noreplace).unwrap_err();
    assert!(retry.to_string().contains(&recovery.display().to_string()));
    assert_eq!(
        target.symlink_metadata().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );

    rename_noreplace(&original, &target).unwrap();
    std::fs::remove_dir(recovery).unwrap();
    publish(&source, &staged, &target, false, rename_noreplace).unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "replacement");
}

#[test]
fn update_preserves_interrupted_removal_before_and_after_publication() {
    use crate::engine::{IntrinsicState, Resource, ResourceState};
    use crate::infra::exec::MockExecutor;
    use std::sync::Arc;

    for published in [false, true] {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        let recovery = recovery_directory(&target);
        std::fs::write(&source, "source").unwrap();
        std::fs::create_dir(&recovery).unwrap();
        let original = recovery.join("original");
        crate::infra::fs::create_native_symlink(&source, &original, false).unwrap();
        if published {
            std::fs::write(&target, "replacement").unwrap();
        }

        let resource =
            super::super::SymlinkResource::new(&source, &target, Arc::new(MockExecutor::new()));
        assert!(matches!(
            resource.current_state().unwrap(),
            ResourceState::Invalid { reason } if reason.contains("unfinished removal")
        ));
        assert!(resource.apply().is_err());
        assert_eq!(std::fs::read_link(original).unwrap(), source);
        if published {
            assert_eq!(std::fs::read_to_string(target).unwrap(), "replacement");
        } else {
            assert!(target.symlink_metadata().is_err());
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn named_pipes_are_rejected_before_or_during_copy() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    std::fs::create_dir(&source).unwrap();
    let pipe = source.join("pipe");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RUSR).unwrap();
    for error in [
        validate_source(&source, &[root]).unwrap_err(),
        copy_dir_into_place(&source, &root.join("target"), &source, &[root], true).unwrap_err(),
        crate::infra::fs::open_regular_source(&pipe).unwrap_err(),
    ] {
        assert!(format!("{error:#}").contains("unsupported special file"));
    }
}

#[test]
fn failed_publication_restores_original_link_and_can_retry() {
    let fixture = tempfile::tempdir().unwrap();
    let source = fixture.path().join("source");
    let target = fixture.path().join("target");
    let staged = fixture.path().join("staged");
    std::fs::write(&source, "source content").unwrap();
    std::fs::write(&staged, "staged content").unwrap();
    let referent = Path::new("source");
    crate::infra::fs::create_native_symlink(referent, &target, false).unwrap();

    let error = publish(&source, &staged, &target, true, |_, destination| {
        assert!(!destination.exists());
        Err(std::io::ErrorKind::PermissionDenied.into())
    })
    .unwrap_err();

    assert!(error.to_string().contains("place replacement"));
    assert_eq!(std::fs::read_link(&target).unwrap(), referent);
    assert_eq!(std::fs::read_dir(fixture.path()).unwrap().count(), 3);
    publish(&source, &staged, &target, true, rename_noreplace).unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "staged content");
}

#[cfg(windows)]
#[test]
fn removal_preserves_the_link_when_a_file_has_a_protected_dacl() {
    for nested in [false, true] {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let source = root.join("source");
        let file = if nested {
            std::fs::create_dir(&source).unwrap();
            source.join("private")
        } else {
            source.clone()
        };
        // New atomic documents have a protected owner-only DACL, unlike
        // the ordinary staging file that would inherit its parent's ACL.
        crate::infra::fs::write_atomic(&file, "private fixture").unwrap();
        let target = root.join("installed");
        crate::infra::fs::create_native_symlink(&source, &target, nested).unwrap();
        let error = copy_into_place(&source, &target, &source, &[], false).unwrap_err();
        assert!(
            format!("{error:#}").contains("Windows access policy"),
            "{error:#}"
        );
        assert_eq!(std::fs::read_link(&target).unwrap(), source);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "private fixture");
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 2);
        let missing = root.join("missing");
        let restore_error = copy_into_place(&source, &missing, &source, &[], true).unwrap_err();
        assert!(
            format!("{restore_error:#}").contains("Windows access policy"),
            "{restore_error:#}"
        );
        assert!(!missing.exists());
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 2);
    }
}

#[test]
fn publication_preserves_an_intervening_file_or_directory() {
    for directory in [false, true] {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        let staged = fixture.path().join("staged");
        if directory {
            std::fs::create_dir(&source).unwrap();
            std::fs::create_dir(&staged).unwrap();
        } else {
            std::fs::write(&source, "source content").unwrap();
            std::fs::write(&staged, "staged content").unwrap();
        }
        crate::infra::fs::create_native_symlink(&source, &target, directory).unwrap();

        let error = publish(&source, &staged, &target, true, |staged, destination| {
            if directory {
                std::fs::create_dir(destination)?;
            } else {
                std::fs::write(destination, "user content")?;
            }
            rename_noreplace(staged, destination)
        })
        .unwrap_err();

        let message = error.to_string();
        let (_, saved) = message.split_once("Original entry saved at ").unwrap();
        assert_eq!(std::fs::read_link(saved).unwrap(), source);
        if directory {
            assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
        } else {
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "user content");
        }
    }
}

#[test]
fn materialization_refuses_user_files_and_directories_and_cleans_staging() {
    for directory in [false, true] {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        let content = |path: &Path| {
            if directory {
                path.join("content")
            } else {
                path.to_path_buf()
            }
        };
        if directory {
            std::fs::create_dir(&source).unwrap();
            std::fs::create_dir(&target).unwrap();
        }
        std::fs::write(content(&source), "managed content").unwrap();
        std::fs::write(content(&target), "user replacement").unwrap();

        let error = copy_into_place(&source, &target, &source, &[&source], true).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("refusing to overwrite non-symlink target"),
            "{error:#}"
        );
        assert_eq!(
            std::fs::read_to_string(content(&target)).unwrap(),
            "user replacement"
        );
        assert_eq!(
            std::fs::read_to_string(content(&source)).unwrap(),
            "managed content"
        );
        assert_eq!(
            std::fs::read_dir(fixture.path()).unwrap().count(),
            2,
            "failed staging must leave no temporary entries"
        );
    }
}

#[test]
fn materialization_cannot_replace_its_own_source() {
    let fixture = tempfile::tempdir().unwrap();
    let source = fixture.path().join("source");
    std::fs::write(&source, "source must survive").unwrap();

    let error = copy_into_place(&source, &source, &source, &[&source], true).unwrap_err();

    assert!(
        error
            .to_string()
            .contains("refusing to replace the source entry"),
        "{error:#}"
    );
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        "source must survive"
    );
    assert_eq!(std::fs::read_dir(fixture.path()).unwrap().count(), 1);
}

#[test]
fn failed_directory_staging_preserves_link_and_retry_materializes_content() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let source = root.join("source");
    let target = root.join("target");
    std::fs::create_dir(&source).unwrap();
    crate::infra::fs::create_native_symlink(&source, &target, true).unwrap();
    let original_link = std::fs::read_link(&target).unwrap();
    // The directory changed after the caller classified it, before staging.
    std::fs::remove_dir(&source).unwrap();
    std::fs::write(&source, "changed source").unwrap();

    let error = copy_dir_into_place(&source, &target, &source, &[&root], true).unwrap_err();

    assert!(error.to_string().contains("recursive copy"), "{error:#}");
    assert_eq!(std::fs::read_link(&target).unwrap(), original_link);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "changed source");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);

    std::fs::remove_file(&source).unwrap();
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("content"), "restored directory").unwrap();
    copy_dir_into_place(&source, &target, &source, &[&root], true).unwrap();
    assert!(std::fs::read_link(&target).is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("content")).unwrap(),
        "restored directory"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("content")).unwrap(),
        "restored directory"
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn failed_publication_cleans_read_only_staged_directories_before_retry() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let destination = root.join("target");
    let nested = source.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("content"), "managed").unwrap();
    // The helper sees a conflict after the copy has been prepared.
    std::fs::write(&destination, "user replacement").unwrap();
    std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o555)).unwrap();

    let result = copy_dir_into_place(&source, &destination, &source, &[], false);
    let source_mode = nested.metadata().unwrap().permissions().mode() & 0o777;
    // Restore fixture access even when the regression assertion fails.
    std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(format!("{:#}", result.unwrap_err()).contains("non-symlink"));
    assert_eq!(source_mode, 0o555);
    assert_eq!(
        std::fs::read_to_string(&destination).unwrap(),
        "user replacement"
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 2);

    std::fs::rename(&destination, root.join("user-copy")).unwrap();
    std::os::unix::fs::symlink(&source, &destination).unwrap();
    copy_dir_into_place(&source, &destination, &source, &[], false).unwrap();
    assert!(!destination.is_symlink());
    assert_eq!(
        std::fs::read_to_string(destination.join("nested/content")).unwrap(),
        "managed"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("user-copy")).unwrap(),
        "user replacement"
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn staging_file_is_private_before_copying_source_content() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let (guard, file) = create_staged_file(&fixture.path().join("target")).unwrap();
    assert_eq!(
        file.metadata().unwrap().permissions().mode() & 0o077,
        0,
        "source content must never be copied into a group/world-readable staging file"
    );
    assert_eq!(file.metadata().unwrap().len(), 0);
    drop(file);
    drop(guard);
    assert_eq!(std::fs::read_dir(fixture.path()).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn private_staging_retains_the_final_source_permissions() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let source = fixture.path().join("source");
    let target = fixture.path().join("target");
    std::fs::write(&source, "managed content").unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o640)).unwrap();

    copy_into_place(&source, &target, &source, &[&source], true).unwrap();

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "managed content");
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(std::fs::read_dir(fixture.path()).unwrap().count(), 2);
}
