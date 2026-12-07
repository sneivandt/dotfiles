use super::*;
#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt as _;

#[test]
fn ownership_spans_publication_and_retires_the_old_hash_only_on_success() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("ownership");
    let new = format!("{}\n", crate::infra::fs::content_hash(b"new"));
    let both = format!("{new}{}\n", crate::infra::fs::content_hash(b"old"));
    for fail in [true, false] {
        let result = publish_with_ownership(&ledger, Some(b"old"), b"new", || {
            assert_eq!(std::fs::read_to_string(&ledger).unwrap(), both);
            anyhow::ensure!(!fail, "publication failed");
            Ok(())
        });
        assert_eq!(result.is_err(), fail);
        let final_record = std::fs::read_to_string(&ledger).unwrap();
        assert_eq!(&final_record, if fail { &both } else { &new });
    }
}

#[test]
fn cannot_publish_without_recording_ownership_first() {
    let dir = tempfile::tempdir().unwrap();
    let result: Result<()> = publish_with_ownership(dir.path(), None, b"new", || {
        panic!("must not publish when the ledger is unwritable")
    });
    assert!(result.is_err());
}

#[test]
fn write_atomic_creates_missing_parents() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("nested").join("deeper").join("file.txt");

    write_atomic(&target, "content").unwrap();

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "content");
}

#[test]
fn write_atomic_replaces_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("file.txt");
    std::fs::write(&target, "stale").unwrap();

    write_atomic(&target, "fresh").unwrap();

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "fresh");
}

#[test]
fn failed_prepublication_check_preserves_the_target_and_cleans_staging() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("document");
    std::fs::write(&target, "external edit").unwrap();
    let error = write_atomic_checked(&target, "stale replacement", || anyhow::bail!("conflict"))
        .unwrap_err();
    assert_eq!(error.to_string(), "conflict");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "external edit");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn write_atomic_stages_privately_and_preserves_existing_access_modes() {
    struct InspectStaging<'a> {
        parent: &'a Path,
        #[cfg(target_os = "linux")]
        mode: u32,
    }

    impl AsRef<[u8]> for InspectStaging<'_> {
        fn as_ref(&self) -> &[u8] {
            let staged = std::fs::read_dir(self.parent)
                .unwrap()
                .map(std::result::Result::unwrap)
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".dotfiles-write")
                })
                .expect("staging file must exist before reading payload");
            #[cfg(target_os = "linux")]
            {
                assert_eq!(
                    staged.metadata().unwrap().permissions().mode() & 0o777,
                    0o700
                );
                let metadata = staged.path().join("replacement").metadata().unwrap();
                assert_eq!(metadata.len(), 0);
                assert_eq!(
                    metadata.permissions().mode() & 0o777,
                    self.mode,
                    "final policy must already be established inside private staging"
                );
            }
            #[cfg(not(target_os = "linux"))]
            assert_eq!(
                staged.metadata().unwrap().permissions().mode() & 0o777,
                0o600,
                "staging must be private before any payload bytes are written"
            );
            b"replacement"
        }
    }

    let root = tempfile::tempdir_in(".").unwrap();
    for (name, mode) in [
        ("new", None),
        ("private", Some(0o600)),
        ("group-readable", Some(0o640)),
        ("executable", Some(0o750)),
        ("read-only", Some(0o400)),
    ] {
        let content = InspectStaging {
            parent: root.path(),
            #[cfg(target_os = "linux")]
            mode: mode.unwrap_or(0o600),
        };
        let target = root.path().join(name);
        if let Some(mode) = mode {
            std::fs::write(&target, "old").unwrap();
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        for _ in 0..2 {
            write_atomic(&target, &content).unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "replacement");
            assert_eq!(
                target.metadata().unwrap().permissions().mode() & 0o777,
                mode.unwrap_or(0o600),
                "{name}: replacement must retain the intended access mode"
            );
        }
    }
}

#[test]
fn write_atomic_leaves_no_staging_file_behind() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("file.txt");

    write_atomic(&target, "content").unwrap();

    let staging_files = std::fs::read_dir(dir.path())
        .unwrap()
        .map(std::result::Result::unwrap)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".dotfiles-write")
        })
        .count();
    assert_eq!(
        staging_files, 0,
        "temporary files must not survive a successful write"
    );
}

#[test]
fn write_atomic_cleans_staging_and_preserves_contents_when_rename_fails() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("existing-directory");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("keep"), "unchanged").unwrap();

    let error = write_atomic(&target, "must not replace directory").unwrap_err();

    #[cfg(not(windows))]
    assert!(error.to_string().starts_with("rename "), "{error:#}");
    #[cfg(windows)]
    assert!(
        error.to_string().starts_with("inspect access for "),
        "{error:#}"
    );
    assert!(error.downcast_ref::<std::io::Error>().is_some());
    assert_eq!(
        std::fs::read_to_string(target.join("keep")).unwrap(),
        "unchanged"
    );
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(
        entries,
        [target],
        "failed writes must remove the staged file"
    );
}

#[test]
fn write_atomic_rejects_a_file_parent_without_altering_it() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("file");
    std::fs::write(&parent, "keep parent").unwrap();
    let error = write_atomic(&parent.join("target"), "replacement").unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("create parent: {}", parent.display())
    );
    assert_eq!(std::fs::read_to_string(&parent).unwrap(), "keep parent");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn write_atomic_does_not_follow_a_preexisting_staging_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("config");
    let unrelated = dir.path().join("unrelated");
    std::fs::write(&unrelated, "keep me").unwrap();
    std::os::unix::fs::symlink(&unrelated, dir.path().join("config.dotfiles_tmp")).unwrap();

    write_atomic(&target, "replacement").unwrap();

    assert_eq!(std::fs::read_to_string(target).unwrap(), "replacement");
    assert_eq!(
        std::fs::read_to_string(unrelated).unwrap(),
        "keep me",
        "a path planted at the former fixed staging name must not be opened"
    );
}

#[cfg(unix)]
#[test]
fn write_atomic_replaces_symlink_with_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("other.txt");
    std::fs::write(&other, "other").unwrap();
    let target = dir.path().join("link");
    std::os::unix::fs::symlink(&other, &target).unwrap();

    write_atomic(&target, "content").unwrap();

    assert!(
        !std::fs::symlink_metadata(&target)
            .unwrap()
            .file_type()
            .is_symlink(),
        "target must be a regular file after an atomic write"
    );
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o600,
        "a replaced symlink must not inherit its referent's access mode"
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "content");
    assert_eq!(
        std::fs::read_to_string(&other).unwrap(),
        "other",
        "the symlink target must not be written through"
    );
    #[cfg(target_os = "linux")]
    {
        assert_ne!(
            METADATA_SOURCE_OPEN_FLAGS & rustix::fs::OFlags::NOFOLLOW.bits().cast_signed(),
            0
        );
        assert_ne!(
            METADATA_SOURCE_OPEN_FLAGS & rustix::fs::OFlags::NONBLOCK.bits().cast_signed(),
            0
        );
    }
}

#[test]
fn rename_into_place_preserves_staging_and_existing_targets_on_failure() {
    for staged_exists in [false, true] {
        let root = tempfile::tempdir_in(".").unwrap();
        let staged = root.path().join("staged");
        let target = root.path().join("target");
        let retained = if staged_exists {
            std::fs::write(&staged, "replacement").unwrap();
            std::fs::create_dir(&target).unwrap();
            target.join("keep")
        } else {
            target.clone()
        };
        std::fs::write(&retained, "existing content").unwrap();

        let error = rename_into_place(&staged, &target).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("rename {} to {}", staged.display(), target.display())
        );
        let source = error.downcast_ref::<std::io::Error>().unwrap();
        if staged_exists {
            assert_eq!(std::fs::read_to_string(&staged).unwrap(), "replacement");
            assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
        } else {
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            assert!(!staged.exists());
        }
        assert_eq!(
            std::fs::read_to_string(&retained).unwrap(),
            "existing content"
        );
    }
}

#[cfg(unix)]
#[test]
fn write_atomic_replaces_dangling_symlinks_without_creating_their_referents() {
    let root = tempfile::tempdir_in(".").unwrap();
    let missing = root.path().join("missing-parent").join("referent");
    let target = root.path().join("config");
    std::os::unix::fs::symlink(std::path::absolute(&missing).unwrap(), &target).unwrap();

    write_atomic(&target, [0, 0xff, b'\n']).unwrap();

    assert!(std::fs::symlink_metadata(&target).unwrap().is_file());
    assert_eq!(std::fs::read(&target).unwrap(), [0, 0xff, b'\n']);
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!missing.parent().unwrap().exists());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}
