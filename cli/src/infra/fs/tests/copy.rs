use super::*;

#[cfg(windows)]
#[test]
fn windows_copy_checks_access_before_truncating_or_writing() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("source");
    let dst = root.path().join("destination");
    std::fs::create_dir(&src).unwrap();
    std::fs::create_dir(&dst).unwrap();
    let source = src.join("entry");
    let destination = dst.join("entry");
    crate::infra::fs::write_atomic(&source, "private").unwrap();
    std::fs::write(&destination, "original").unwrap();
    let error = copy_dir_recursive(&src, &dst, false).unwrap_err();
    assert!(
        format!("{error:#}").contains("Windows access policy"),
        "{error:#}"
    );
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "original");

    // A destination with the same protected descriptor can receive the bytes.
    std::fs::remove_file(&destination).unwrap();
    crate::infra::fs::write_atomic(&destination, "original").unwrap();
    copy_dir_recursive(&src, &dst, false).unwrap();
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "private");
    super::super::place::verify_copy_entry_access(&source, &destination).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn mode_only_files_and_default_acl_only_dirs_require_matching_principals() {
    use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, fsetxattr};
    use rustix::io::Errno;
    let root = tempfile::tempdir_in(".").unwrap();
    // Linux POSIX ACL v2 with just owner, owning group and other.
    let mut acl = 2_u32.to_le_bytes().to_vec();
    for (tag, rights) in [(1_u16, 7_u16), (4, 5), (32, 0)] {
        acl.extend(tag.to_le_bytes());
        acl.extend(rights.to_le_bytes());
        acl.extend(u32::MAX.to_le_bytes());
    }
    let default = "system.posix_acl_default";
    for is_dir in [false, true] {
        let create = |name: &str| {
            let path = root.path().join(format!("{name}-{is_dir}"));
            if is_dir {
                std::fs::create_dir(&path).unwrap();
                std::fs::File::open(path).unwrap()
            } else {
                std::fs::File::create_new(path).unwrap()
            }
        };
        let source = create("source");
        let staged = create("staged");
        if is_dir {
            fsetxattr(&source, default, &acl, XattrFlags::empty()).unwrap();
        }
        assert_eq!(
            fgetxattr_query(&source, "system.posix_acl_access"),
            Err(Errno::NODATA)
        );
        let (uid, gid) = access_identity(&source.metadata().unwrap());
        // Inject only the IDs: no chown, other account, or privileged test runner.
        for mismatch in [(uid ^ 1, gid), (uid, gid ^ 1)] {
            let error = preserve_attributes_and_permissions(
                &source,
                &staged,
                mismatch,
                |_| true,
                || Ok(()),
            )
            .unwrap_err();
            assert!(
                error.to_string().contains("different owner or group"),
                "{error:#}"
            );
            assert_eq!(fgetxattr_query(&staged, default), Err(Errno::NODATA));
        }
        preserve_copy_metadata(&source, &staged).unwrap();
        if is_dir {
            let mut actual = vec![0; acl.len()];
            assert_eq!(
                fgetxattr(&staged, default, actual.as_mut_slice()).unwrap(),
                acl.len()
            );
            assert_eq!(actual, acl);
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn preserve_copy_metadata_restores_user_xattr_and_acl_on_readonly_file() {
    use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, fsetxattr};
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir_in(".").unwrap();
    let source_path = root.path().join("source-ro");
    let staged_path = root.path().join("staged-ro");
    let source = std::fs::File::create_new(&source_path).unwrap();
    let staged = std::fs::File::create_new(&staged_path).unwrap();

    let (uid, _) = access_identity(&source.metadata().unwrap());
    // Extended POSIX access ACL (owner, named user, group, mask, other).
    let mut acl = 2_u32.to_le_bytes().to_vec();
    for (tag, rights, id) in [
        (1_u16, 4_u16, u32::MAX),
        (2, 4, uid),
        (4, 0, u32::MAX),
        (16, 4, u32::MAX),
        (32, 0, u32::MAX),
    ] {
        acl.extend(tag.to_le_bytes());
        acl.extend(rights.to_le_bytes());
        acl.extend(id.to_le_bytes());
    }
    fsetxattr(&source, "user.dotfiles.tag", b"ok", XattrFlags::empty()).unwrap();
    source
        .set_permissions(std::fs::Permissions::from_mode(0o400))
        .unwrap();
    fsetxattr(
        &source,
        "system.posix_acl_access",
        &acl,
        XattrFlags::empty(),
    )
    .unwrap();

    let mut acl_present_during_chmod = false;
    preserve_attributes_and_permissions(
        &source,
        &staged,
        access_identity(&source.metadata().unwrap()),
        is_user_preservable_xattr,
        || {
            acl_present_during_chmod = fgetxattr_query(&staged, "system.posix_acl_access").is_ok();
            staged.set_permissions(source.metadata()?.permissions())
        },
    )
    .unwrap();

    assert!(
        !acl_present_during_chmod,
        "ACL xattrs must be restored after set_permissions so fchmod cannot rewrite NFSv4/POSIX ACLs"
    );
    let mut actual_tag = vec![0; 2];
    assert_eq!(
        fgetxattr(&staged, "user.dotfiles.tag", actual_tag.as_mut_slice()).unwrap(),
        2
    );
    assert_eq!(actual_tag, b"ok");
    let mut actual_acl = vec![0; acl.len()];
    assert_eq!(
        fgetxattr(
            &staged,
            "system.posix_acl_access",
            actual_acl.as_mut_slice()
        )
        .unwrap(),
        acl.len()
    );
    assert_eq!(actual_acl, acl);
}

#[cfg(target_os = "linux")]
#[test]
fn user_preservable_xattr_filter_excludes_privileged_namespaces() {
    for allowed in [
        b"user.dotfiles.tag".as_slice(),
        b"system.posix_acl_access",
        b"system.posix_acl_default",
        b"system.nfs4_acl",
    ] {
        assert!(
            is_user_preservable_xattr(allowed),
            "should preserve {}",
            String::from_utf8_lossy(allowed)
        );
    }
    for excluded in [
        b"security.selinux".as_slice(),
        b"security.capability",
        b"security.ima",
        b"trusted.overlay.opaque",
    ] {
        assert!(
            !is_user_preservable_xattr(excluded),
            "must exclude privileged xattr {}",
            String::from_utf8_lossy(excluded)
        );
    }
}

#[test]
fn destination_resolution_preserves_non_missing_io_errors() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let destination = root.path().join("invalid\0destination");
    let expected = std::fs::canonicalize(&destination).unwrap_err().kind();
    assert_ne!(expected, std::io::ErrorKind::NotFound);

    let error = reject_recursive_destination(&source, &destination).unwrap_err();

    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        expected
    );
    assert_eq!(
        error.to_string(),
        format!("resolving copy destination {}", destination.display())
    );
}

#[test]
fn is_reparse_link_attrs_short_circuits_symlinks_and_checks_reparse_points() {
    let entry = Path::new("entry");
    assert!(is_reparse_link_attrs(entry, true, 0, |_| {
        panic!("symlink must not invoke read_link")
    }));
    assert!(!is_reparse_link_attrs(entry, false, 0x20, |_| {
        panic!("non-reparse entry must not invoke read_link")
    }));
    assert!(is_reparse_link_attrs(entry, false, 0x400, |p| {
        assert_eq!(p, entry);
        Ok(PathBuf::from("dest"))
    }));
    assert!(!is_reparse_link_attrs(entry, false, 0x400, |_| {
        Err(std::io::Error::from(std::io::ErrorKind::InvalidInput))
    }));
}

#[cfg(target_os = "linux")]
#[test]
fn copy_sparse_and_xattr_filter_and_identity_edge_cases() {
    use rustix::fs::{XattrFlags, fgetxattr_query, fsetxattr};
    use rustix::io::Errno;
    use std::os::unix::fs::MetadataExt as _;

    let root = tempfile::tempdir_in(".").unwrap();

    // All-holes sparse file exercises `data == length` after SEEK_DATA returns ENXIO.
    let sparse_src_path = root.path().join("all-holes-src");
    let sparse_dst_path = root.path().join("all-holes-dst");
    let mut sparse_src = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&sparse_src_path)
        .unwrap();
    sparse_src.set_len(64 * 1024).unwrap();
    let mut sparse_dst = std::fs::File::create_new(&sparse_dst_path).unwrap();
    assert!(copy_sparse_contents(&mut sparse_src, &mut sparse_dst, 64 * 1024).unwrap());
    assert_eq!(sparse_dst.metadata().unwrap().len(), 64 * 1024);

    // access_identity must report the file's real (uid, gid), never a constant pair.
    let src_meta = sparse_src.metadata().unwrap();
    assert_eq!(access_identity(&src_meta), (src_meta.uid(), src_meta.gid()));

    // preserve_attributes_and_permissions must skip xattrs rejected by `preserve`.
    let xattr_src = std::fs::File::create_new(root.path().join("xattr-src")).unwrap();
    let xattr_dst = std::fs::File::create_new(root.path().join("xattr-dst")).unwrap();
    fsetxattr(&xattr_src, "user.keep", b"1", XattrFlags::empty()).unwrap();
    fsetxattr(&xattr_src, "user.skip", b"2", XattrFlags::empty()).unwrap();
    preserve_attributes_and_permissions(
        &xattr_src,
        &xattr_dst,
        access_identity(&xattr_src.metadata().unwrap()),
        |name| name == b"user.keep",
        || Ok(()),
    )
    .unwrap();
    assert_eq!(fgetxattr_query(&xattr_dst, "user.keep"), Ok(1));
    assert_eq!(fgetxattr_query(&xattr_dst, "user.skip"), Err(Errno::NODATA));
}

#[cfg(target_os = "linux")]
#[test]
fn copy_regular_contents_preserves_sparse_holes_and_data_extents() {
    use rustix::fs::{XattrFlags, fgetxattr_query, fsetxattr};
    use rustix::io::Errno;
    use std::io::{Seek as _, SeekFrom, Write as _};
    use std::os::unix::fs::MetadataExt as _;
    let root = tempfile::tempdir_in(".").unwrap();
    let mixed_src_path = root.path().join("mixed-sparse-src");
    let mixed_dst_path = root.path().join("mixed-sparse-dst");
    let mut mixed_src = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&mixed_src_path)
        .unwrap();
    let data_a = vec![b'A'; 4096];
    let data_b = vec![b'B'; 4096];
    mixed_src.seek(SeekFrom::Start(64 * 1024)).unwrap();
    mixed_src.write_all(&data_a).unwrap();
    mixed_src.seek(SeekFrom::Start(192 * 1024)).unwrap();
    mixed_src.write_all(&data_b).unwrap();
    mixed_src.set_len(256 * 1024).unwrap();
    mixed_src.rewind().unwrap();

    let mut mixed_dst = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&mixed_dst_path)
        .unwrap();
    copy_regular_contents(&mut mixed_src, &mut mixed_dst).unwrap();
    let dst_meta = mixed_dst.metadata().unwrap();
    assert_eq!(dst_meta.len(), 256 * 1024);
    assert!(
        dst_meta.blocks().saturating_mul(512) < dst_meta.len(),
        "destination should remain sparse: blocks={} len={}",
        dst_meta.blocks(),
        dst_meta.len()
    );
    let expected_bytes = std::fs::read(&mixed_src_path).unwrap();
    let actual_bytes = std::fs::read(&mixed_dst_path).unwrap();
    assert_eq!(actual_bytes, expected_bytes);

    // Inherited ACL on destination must be cleared when source has no ACL.
    let mut acl = 2_u32.to_le_bytes().to_vec();
    for (tag, rights) in [(1_u16, 7_u16), (4, 5), (32, 0)] {
        acl.extend(tag.to_le_bytes());
        acl.extend(rights.to_le_bytes());
        acl.extend(u32::MAX.to_le_bytes());
    }
    let plain_dir_src = root.path().join("plain-dir-src");
    let inherited_dir_dst = root.path().join("inherited-dir-dst");
    std::fs::create_dir(&plain_dir_src).unwrap();
    std::fs::create_dir(&inherited_dir_dst).unwrap();
    let plain_src_fd = std::fs::File::open(&plain_dir_src).unwrap();
    let inherited_dst_fd = std::fs::File::open(&inherited_dir_dst).unwrap();
    fsetxattr(
        &inherited_dst_fd,
        "system.posix_acl_default",
        &acl,
        XattrFlags::empty(),
    )
    .unwrap();
    preserve_copy_metadata(&plain_src_fd, &inherited_dst_fd).unwrap();
    assert_eq!(
        fgetxattr_query(&inherited_dst_fd, "system.posix_acl_default"),
        Err(Errno::NODATA),
        "inherited default ACL must be removed when source has none"
    );
}

#[cfg(unix)]
#[test]
fn open_regular_source_nofollow_rejects_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target.txt");
    let link = root.path().join("link.txt");
    std::fs::write(&target, "secret").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert!(
        open_regular_source(&link).is_ok(),
        "open_regular_source must continue following symlinks to regular files"
    );
    assert!(
        open_regular_source_nofollow(&link).is_err(),
        "open_regular_source_nofollow must not follow symlinks"
    );
}

#[test]
fn copy_dir_recursive_rejects_hard_linked_destinations_without_truncating() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("src");
    let dst = root.path().join("dst");
    std::fs::create_dir(&src).unwrap();
    std::fs::create_dir(&dst).unwrap();
    let src_file = src.join("entry.txt");
    let dst_file = dst.join("entry.txt");
    let outside = root.path().join("outside.txt");
    std::fs::write(&src_file, "new-data").unwrap();
    std::fs::write(&outside, "preserved-outside").unwrap();
    std::fs::hard_link(&outside, &dst_file).unwrap();

    let err = copy_dir_recursive(&src, &dst, false)
        .expect_err("copy must refuse multiply-linked destinations");
    assert!(format!("{err:#}").contains("hard-linked"), "{err:#}");
    assert_eq!(
        std::fs::read_to_string(&outside).unwrap(),
        "preserved-outside"
    );

    // Also refuse when the destination is a hard link to the source itself.
    std::fs::remove_file(&dst_file).unwrap();
    std::fs::hard_link(&src_file, &dst_file).unwrap();
    let alias_err = copy_dir_recursive(&src, &dst, false)
        .expect_err("copy must refuse destinations hard-linked to the source");
    assert!(
        format!("{alias_err:#}").contains("hard-linked"),
        "{alias_err:#}"
    );
    assert_eq!(std::fs::read_to_string(&src_file).unwrap(), "new-data");
}
