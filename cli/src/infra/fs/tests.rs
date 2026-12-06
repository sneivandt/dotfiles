use super::*;

#[test]
fn is_dir_like_attrs_checks_windows_directory_attribute_bit() {
    assert!(!is_dir_like_attrs(0));
    assert!(!is_dir_like_attrs(0x20));
    assert!(is_dir_like_attrs(0x10));
    assert!(is_dir_like_attrs(0x410));
}

#[test]
fn ownership_only_cancels_parent_steps_through_known_plain_directories() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = canonicalize(fixture.path()).unwrap();
    let plain = root.join("plain");
    let alias = root.join("alias");
    let source = root.join("item");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(&source, b"preserve").unwrap();
    create_native_symlink(&plain, &alias, true).unwrap();
    let original_alias = std::fs::read_link(&alias).unwrap();

    // Only inspect ownership; no install or removal is attempted.
    let target = root.join("link");
    assert!(link_points_to_source(&target, Path::new("plain/../item"), &source).unwrap());
    assert!(link_points_to_source(&plain.join("link"), Path::new("../item"), &source).unwrap());
    assert!(link_points_to_source(&plain.join("link"), Path::new("./../item"), &source).unwrap());
    assert!(!link_points_to_source(&target, Path::new("alias/../item"), &source).unwrap());
    assert!(!link_points_to_source(&alias.join("link"), Path::new("../item"), &source).unwrap());
    assert!(!link_points_to_source(&alias.join("link"), Path::new("./../item"), &source).unwrap());
    assert!(link_points_to_source(&target, Path::new("missing/../item"), &source).is_err());
    assert!(
        link_points_to_source(&root.join("missing/link"), Path::new("./../item"), &source).is_err()
    );
    assert_eq!(std::fs::read(&source).unwrap(), b"preserve");
    assert_eq!(std::fs::read_link(&alias).unwrap(), original_alias);
    assert!(!target.try_exists().unwrap());
}

#[test]
fn ownership_compares_entries_and_declared_routes_not_referents() {
    let fixture = tempfile::tempdir().unwrap();
    let home = fixture.path();
    let declared = home.join("K");
    let other = home.join("\u{212a}");
    for parent in [&declared, &other] {
        std::fs::create_dir(parent).unwrap();
        std::fs::write(parent.join("item"), b"content").unwrap();
    }
    let source = declared.join("item");
    let target = home.join("link");
    assert!(!paths_equal(&declared, &other).unwrap());
    assert!(!same_entry(&source, &other.join("item")).unwrap());
    let filesystem_root = home.ancestors().last().unwrap();
    assert!(!same_entry(filesystem_root, &source).unwrap());
    assert!(!same_entry(&source, filesystem_root).unwrap());
    assert!(!link_points_to_source(&target, Path::new("\u{212a}/item"), &source).unwrap());
    // A directory redirect aliases the final entry but isn't the declared route.
    let redirect = home.join("redirect");
    create_native_symlink(&declared, &redirect, true).unwrap();
    assert!(same_entry(&source, &redirect.join("item")).unwrap());
    assert!(!link_points_to_source(&target, Path::new("redirect/item"), &source).unwrap());
    assert!(link_points_to_source(&target, Path::new("K/item"), &source).unwrap());
    // A retired source with multiple absent components retains its exact suffix.
    let missing = declared.join("gone/item");
    assert!(link_points_to_source(&target, Path::new("K/gone/item"), &missing).unwrap());
    assert!(!link_points_to_source(&target, Path::new("\u{212a}/gone/item"), &missing).unwrap());
    assert!(link_points_to_source(&target, Path::new("K/bad\0/item"), &missing).is_err());
}

#[cfg(windows)]
#[test]
fn ordinary_windows_entry_aliases_are_owned_even_above_a_missing_suffix() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let parent = root.join("Team");
    std::fs::create_dir(&parent).unwrap();
    if !root.join("TEAM").try_exists().unwrap() {
        return; // case-sensitive volume
    }
    let item = parent.join("Item");
    std::fs::write(&item, b"owned").unwrap();
    let alias = root.join("TEAM/ITEM");
    assert!(paths_equal(&alias, &item).unwrap());
    assert!(same_entry(&alias, &item).unwrap());
    assert!(link_points_to_source(&root.join("link"), &alias, &item).unwrap());
    assert!(
        link_points_to_source(
            &root.join("link"),
            Path::new("TEAM/gone/item"),
            &parent.join("gone/item")
        )
        .unwrap()
    );
}

#[test]
fn source_inspection_distinguishes_missing_existing_and_unreadable_paths() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    assert_eq!(
        missing_source_reason(&source).unwrap(),
        Some(format!("source does not exist: {}", source.display()))
    );
    std::fs::write(&source, "content").unwrap();
    assert_eq!(missing_source_reason(&source).unwrap(), None);
    assert_eq!(missing_source_reason(root.path()).unwrap(), None);

    let invalid = root.path().join("invalid\0source");
    let error = missing_source_reason(&invalid).unwrap_err();
    assert!(error.downcast_ref::<std::io::Error>().is_some());
    assert_eq!(
        error.to_string(),
        format!("inspect source: {}", invalid.display())
    );
}

#[test]
fn copies_files_and_subdirectories() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();

    std::fs::write(src.path().join("a.txt"), b"aaa").unwrap();
    std::fs::create_dir(src.path().join("sub")).unwrap();
    std::fs::write(src.path().join("sub/b.txt"), b"bbb").unwrap();

    let target = dst.path().join("out");
    copy_dir_recursive(src.path(), &target, false).unwrap();

    assert_eq!(std::fs::read(target.join("a.txt")).unwrap(), b"aaa");
    assert_eq!(std::fs::read(target.join("sub/b.txt")).unwrap(), b"bbb");
}

#[test]
fn skips_git_directory_when_flag_set() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();

    std::fs::write(src.path().join("file.txt"), b"content").unwrap();
    std::fs::create_dir(src.path().join(".git")).unwrap();
    std::fs::write(src.path().join(".git/HEAD"), b"ref: refs/heads/main").unwrap();

    let target = dst.path().join("out");
    copy_dir_recursive(src.path(), &target, true).unwrap();

    assert!(target.join("file.txt").exists());
    assert!(
        !target.join(".git").exists(),
        ".git directory should be skipped"
    );
}

#[test]
fn recursive_copy_rejects_invalid_sources_before_creating_a_destination() {
    let root = tempfile::tempdir().unwrap();
    let source_file = root.path().join("file");
    std::fs::write(&source_file, "not a directory").unwrap();
    for source in [root.path().join("missing"), source_file] {
        let destination = root.path().join("new-parent/destination");
        assert!(copy_dir_recursive(&source, &destination, false).is_err());
        assert!(!root.path().join("new-parent").exists());
    }
}

#[test]
fn recursive_copy_rejects_itself_and_descendants_before_mutating_source() {
    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    let existing = source.join("existing");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(source.join("data"), "keep source").unwrap();
    std::fs::write(existing.join("extra"), "keep nested").unwrap();
    let permissions = source.metadata().unwrap().permissions();
    for destination in [
        source.clone(),
        existing.clone(),
        source.join("new-parent").join("destination"),
        existing.join(".."),
        existing.join("..").join("new-destination"),
    ] {
        let error = copy_dir_recursive(&source, &destination, false).unwrap_err();

        assert!(error.to_string().contains("into itself"), "{error:#}");
        assert_eq!(
            std::fs::read_to_string(source.join("data")).unwrap(),
            "keep source"
        );
        assert_eq!(
            std::fs::read_to_string(existing.join("extra")).unwrap(),
            "keep nested"
        );
        assert_eq!(std::fs::read_dir(&source).unwrap().count(), 2);
        assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 1);
        assert_eq!(source.metadata().unwrap().permissions(), permissions);
    }
}

#[cfg(any(unix, windows))]
#[test]
fn recursive_copy_rejects_descendants_through_source_and_destination_aliases() {
    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    let alias = root.path().join("alias");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("data"), "keep source").unwrap();
    create_native_symlink(&std::path::absolute(&source).unwrap(), &alias, true).unwrap();

    for (source_path, destination) in [
        (&source, alias.join("nested").join("destination")),
        (&alias, source.join("nested").join("destination")),
        (&alias, source.clone()),
    ] {
        let error = copy_dir_recursive(source_path, &destination, false).unwrap_err();
        assert!(error.to_string().contains("into itself"), "{error:#}");
        assert_eq!(std::fs::read_dir(&source).unwrap().count(), 1);
        assert_eq!(
            std::fs::read_to_string(source.join("data")).unwrap(),
            "keep source"
        );
    }
}

#[test]
fn recursive_copy_allows_distinct_destinations_with_shared_prefixes_and_parent_components() {
    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("data"), "source content").unwrap();

    for destination in [
        root.path().join("source-copy").join("nested"),
        source.join("..").join("sibling"),
        root.path().join("new-parent").join("..").join("other"),
    ] {
        copy_dir_recursive(&source, &destination, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(destination.join("data")).unwrap(),
            "source content"
        );
        assert_eq!(std::fs::read_dir(&source).unwrap().count(), 1);
    }
}

#[test]
fn recursive_copy_skips_worktree_git_files_only_when_requested() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir_all(source.join("submodule")).unwrap();
    for directory in [&source, &source.join("submodule")] {
        std::fs::write(
            directory.join(".git"),
            "gitdir: /fixture/git/worktrees/source\n",
        )
        .unwrap();
        std::fs::write(directory.join("file"), "content").unwrap();
    }
    for skip_git in [false, true] {
        let destination = root
            .path()
            .join(if skip_git { "without-git" } else { "with-git" });
        copy_dir_recursive(&source, &destination, skip_git).unwrap();
        for directory in [&destination, &destination.join("submodule")] {
            assert_eq!(directory.join(".git").exists(), !skip_git);
            assert_eq!(
                std::fs::read_to_string(directory.join("file")).unwrap(),
                "content"
            );
        }
    }
}

#[test]
fn copies_git_directory_when_flag_not_set() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();

    std::fs::write(src.path().join("file.txt"), b"content").unwrap();
    std::fs::create_dir(src.path().join(".git")).unwrap();
    std::fs::write(src.path().join(".git/HEAD"), b"ref: refs/heads/main").unwrap();

    let target = dst.path().join("out");
    copy_dir_recursive(src.path(), &target, false).unwrap();

    assert!(target.join("file.txt").exists());
    assert!(
        target.join(".git/HEAD").exists(),
        ".git directory should be copied"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn fails_when_a_symlink_cannot_be_recreated() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&target).unwrap();
    let original = root.path().join("original");
    std::fs::write(&original, "source content").unwrap();
    create_native_symlink(&original, &source.join("link"), false).unwrap();
    std::fs::write(target.join("link"), "keep existing content").unwrap();

    let error = copy_dir_recursive(&source, &target, false).unwrap_err();

    assert!(format!("{error:#}").contains("creating symlink"));
    assert_eq!(
        std::fs::read_to_string(target.join("link")).unwrap(),
        "keep existing content"
    );
    assert_eq!(std::fs::read_to_string(original).unwrap(), "source content");
}

#[cfg(any(unix, windows))]
#[test]
fn recursive_copy_rejects_destination_links_without_mutating_their_targets() {
    #[derive(Debug, PartialEq, Eq)]
    enum Destination {
        Root,
        Directory,
        File,
        DanglingFile,
    }
    for (kind, destination) in [
        ("root", Destination::Root),
        ("directory", Destination::Directory),
        ("file", Destination::File),
        ("dangling file", Destination::DanglingFile),
    ] {
        let root = tempfile::tempdir_in(".").unwrap();
        let source = root.path().join("source");
        let target = root.path().join("target");
        let unrelated = root.path().join("unrelated");
        std::fs::create_dir(&source).unwrap();
        std::fs::create_dir(&unrelated).unwrap();
        let original = unrelated.join("data");
        std::fs::write(&original, "keep original").unwrap();
        let original_permissions = unrelated.metadata().unwrap().permissions();
        let (link, referent, directory) = match destination {
            Destination::Root => {
                std::fs::write(source.join("data"), "replacement").unwrap();
                (target.clone(), unrelated.clone(), true)
            }
            Destination::Directory => {
                std::fs::create_dir(source.join("nested")).unwrap();
                std::fs::write(source.join("nested/data"), "replacement").unwrap();
                std::fs::create_dir(&target).unwrap();
                (target.join("nested"), unrelated.clone(), true)
            }
            Destination::File | Destination::DanglingFile => {
                std::fs::write(source.join("data"), "replacement").unwrap();
                std::fs::create_dir(&target).unwrap();
                let referent = if destination == Destination::File {
                    original.clone()
                } else {
                    unrelated.join("missing")
                };
                (target.join("data"), referent, false)
            }
        };
        let referent = std::path::absolute(&referent).unwrap();
        create_native_symlink(&referent, &link, directory).unwrap();

        let error = copy_dir_recursive(&source, &target, false).unwrap_err();

        assert!(
            error.to_string().contains("refusing to copy through"),
            "{kind}: {error:#}"
        );
        assert_eq!(std::fs::read_link(&link).unwrap(), referent, "{kind}");
        assert_eq!(
            std::fs::read_to_string(&original).unwrap(),
            "keep original",
            "{kind}: unrelated file must not be overwritten"
        );
        assert_eq!(
            unrelated.metadata().unwrap().permissions(),
            original_permissions,
            "{kind}: unrelated directory permissions must not change"
        );
        assert!(!unrelated.join("missing").exists(), "{kind}");
    }
}

#[test]
fn recursive_copy_merges_existing_real_directories_and_preserves_extra_files() {
    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir_all(source.join("nested")).unwrap();
    std::fs::create_dir_all(target.join("nested")).unwrap();
    std::fs::write(source.join("nested/data"), "updated").unwrap();
    std::fs::write(target.join("nested/data"), "old").unwrap();
    std::fs::write(target.join("nested/extra"), "keep").unwrap();

    copy_dir_recursive(&source, &target, false).unwrap();
    copy_dir_recursive(&source, &target, false).unwrap();

    assert_eq!(
        std::fs::read_to_string(target.join("nested/data")).unwrap(),
        "updated"
    );
    assert_eq!(
        std::fs::read_to_string(target.join("nested/extra")).unwrap(),
        "keep"
    );
}

#[cfg(windows)]
#[test]
fn recursive_copy_rejects_destination_junctions() {
    use crate::infra::exec::{ProcessExecutor, windows::CmdCommand};

    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target & (junction)!");
    let unrelated = root.path().join("unrelated & (directory)!");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&unrelated).unwrap();
    std::fs::write(source.join("data"), "replacement").unwrap();
    std::fs::write(unrelated.join("data"), "keep original").unwrap();
    let result = CmdCommand::new("mklink")
        .arg("/J")
        .arg(std::path::absolute(&target).unwrap().to_str().unwrap())
        .arg(std::path::absolute(&unrelated).unwrap().to_str().unwrap())
        .run_unchecked(&ProcessExecutor::system())
        .unwrap();
    assert!(result.success, "fixture junction creation: {result:?}");

    let error = copy_dir_recursive(&source, &target, false).unwrap_err();

    assert!(error.to_string().contains("refusing to copy through"));
    assert_eq!(
        std::fs::read_to_string(unrelated.join("data")).unwrap(),
        "keep original"
    );
    assert!(std::fs::read_link(&target).is_ok());
    std::fs::remove_dir(target).unwrap();
}

#[cfg(windows)]
#[test]
fn recursive_copy_recreates_source_junctions_without_traversing_them() {
    use crate::infra::exec::{ProcessExecutor, windows::CmdCommand};

    let root = tempfile::tempdir_in(".").unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    let unrelated = root.path().join("unrelated");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&unrelated).unwrap();
    std::fs::write(unrelated.join("data"), "outside source").unwrap();
    let junction = source.join("external");
    let result = CmdCommand::new("mklink")
        .arg("/J")
        .arg(std::path::absolute(&junction).unwrap().to_str().unwrap())
        .arg(std::path::absolute(&unrelated).unwrap().to_str().unwrap())
        .run_unchecked(&ProcessExecutor::system())
        .unwrap();
    assert!(result.success, "fixture junction creation: {result:?}");

    copy_dir_recursive(&source, &target, false).unwrap();

    let copied_link = target.join("external");
    assert!(
        copied_link.symlink_metadata().unwrap().is_symlink(),
        "a source junction must become a link, not a recursively copied directory"
    );
    assert_eq!(
        std::fs::read_link(&copied_link).unwrap(),
        std::fs::read_link(&junction).unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(unrelated.join("data")).unwrap(),
        "outside source"
    );
    std::fs::remove_dir(copied_link).unwrap();
    std::fs::remove_dir(junction).unwrap();
}

#[cfg(unix)]
#[test]
fn recreates_symlinks_in_destination() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();

    // Create a shared target directory that both symlinks point at.
    let shared = tempfile::tempdir().unwrap();
    std::fs::write(shared.path().join("shared.txt"), b"shared").unwrap();

    // Two branches each have a symlink to the same external directory.
    std::fs::create_dir(src.path().join("a")).unwrap();
    std::os::unix::fs::symlink(shared.path(), src.path().join("a/link")).unwrap();
    std::fs::create_dir(src.path().join("b")).unwrap();
    std::os::unix::fs::symlink(shared.path(), src.path().join("b/link")).unwrap();

    let target = dst.path().join("out");
    copy_dir_recursive(src.path(), &target, false).unwrap();

    // Symlinks are recreated in dst (not followed/inlined).
    let meta_a = target.join("a/link").symlink_metadata().unwrap();
    assert!(
        meta_a.file_type().is_symlink(),
        "a/link should be a symlink"
    );
    let meta_b = target.join("b/link").symlink_metadata().unwrap();
    assert!(
        meta_b.file_type().is_symlink(),
        "b/link should be a symlink"
    );
    // The recreated symlinks still point at the same external location.
    assert_eq!(
        std::fs::read_link(target.join("a/link")).unwrap(),
        shared.path()
    );
    assert_eq!(
        std::fs::read_link(target.join("b/link")).unwrap(),
        shared.path()
    );
}

#[cfg(unix)]
#[test]
fn does_not_traverse_symlink_cycles() {
    let src = tempfile::tempdir().unwrap();
    std::fs::write(src.path().join("file.txt"), b"content").unwrap();
    std::fs::create_dir(src.path().join("sub")).unwrap();
    // Create a symlink that would form a cycle if followed.
    std::os::unix::fs::symlink(src.path(), src.path().join("sub/loop")).unwrap();

    let dst = tempfile::tempdir().unwrap();
    let target = dst.path().join("out");

    // The copy should succeed: the cycle-forming symlink is recreated as
    // a symlink rather than followed, so no infinite recursion occurs.
    copy_dir_recursive(src.path(), &target, false).unwrap();

    assert!(target.join("file.txt").exists());
    assert!(target.join("sub").is_dir());
    let loop_meta = target.join("sub/loop").symlink_metadata().unwrap();
    assert!(
        loop_meta.file_type().is_symlink(),
        "sub/loop should be recreated as a symlink"
    );
}

#[cfg(unix)]
#[test]
fn does_not_copy_external_symlink_directory_contents() {
    let external = tempfile::tempdir().unwrap();
    std::fs::write(external.path().join("secret.txt"), b"secret").unwrap();

    let src = tempfile::tempdir().unwrap();
    std::fs::write(src.path().join("local.txt"), b"local").unwrap();
    // Symlink inside src pointing outside the source tree.
    std::os::unix::fs::symlink(external.path(), src.path().join("ext_link")).unwrap();

    let dst = tempfile::tempdir().unwrap();
    let target = dst.path().join("out");
    copy_dir_recursive(src.path(), &target, false).unwrap();

    // Local file is copied normally.
    assert_eq!(std::fs::read(target.join("local.txt")).unwrap(), b"local");

    // The external symlink is recreated as a symlink — not inlined as a
    // real directory containing the external contents.
    let ext_meta = target.join("ext_link").symlink_metadata().unwrap();
    assert!(
        ext_meta.file_type().is_symlink(),
        "ext_link should be recreated as a symlink, not a real directory"
    );
    assert_eq!(
        std::fs::read_link(target.join("ext_link")).unwrap(),
        external.path()
    );
}

// -----------------------------------------------------------------------
// ensure_parent_dir
// -----------------------------------------------------------------------

#[test]
fn ensure_parent_dir_is_idempotent_and_preserves_existing_content_without_creating_the_file() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let nested = dir.path().join("a").join("b").join("file.txt");
    let retained = dir.path().join("keep");
    std::fs::write(&retained, "existing").unwrap();

    for _ in 0..2 {
        ensure_parent_dir(&nested).unwrap();
        assert!(nested.parent().unwrap().is_dir());
        assert!(!nested.exists(), "only the parent should be created");
        assert_eq!(std::fs::read_to_string(&retained).unwrap(), "existing");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}

#[test]
fn removing_optional_files_is_idempotent_but_does_not_suppress_directory_errors() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("file");
    assert!(!remove_file_if_present(&file, "inspect optional file").unwrap());
    std::fs::write(&file, "content").unwrap();
    assert!(remove_file_if_present(&file, "inspect optional file").unwrap());
    assert!(!remove_file_if_present(&file, "inspect optional file").unwrap());

    let directory = root.path().join("directory");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("keep"), "unchanged").unwrap();
    let error = remove_file_if_present(&directory, "inspect optional file").unwrap_err();
    assert_eq!(error.to_string(), format!("remove {}", directory.display()));
    assert!(error.downcast_ref::<std::io::Error>().is_some());
    assert_eq!(
        std::fs::read_to_string(directory.join("keep")).unwrap(),
        "unchanged"
    );
}

#[test]
fn file_reads_preserve_bytes_and_report_errors_with_path_context() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("binary");
    std::fs::write(&file, [b'a', 0xff, b'b']).unwrap();
    assert_eq!(read_bytes(&file).unwrap(), [b'a', 0xff, b'b']);
    let missing = root.path().join("missing");
    let error = read_bytes(&missing).unwrap_err();
    assert_eq!(error.to_string(), format!("read {}", missing.display()));
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::NotFound
    );
}

#[cfg(unix)]
#[test]
fn optional_metadata_and_removal_recognize_dangling_links() {
    let root = tempfile::tempdir().unwrap();
    let missing_target = root.path().join("missing");
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&missing_target, &link).unwrap();
    assert!(
        symlink_metadata_optional(&link, "inspect link")
            .unwrap()
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(remove_file_if_present(&link, "inspect link").unwrap());
    assert!(
        symlink_metadata_optional(&link, "inspect link")
            .unwrap()
            .is_none()
    );
    assert!(!missing_target.exists());
}

// -----------------------------------------------------------------------
// is_dir_like
// -----------------------------------------------------------------------

#[test]
fn is_dir_like_reports_directories_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, "content").unwrap();

    assert!(is_dir_like(&dir.path().symlink_metadata().unwrap()));
    assert!(!is_dir_like(&file.symlink_metadata().unwrap()));
}

#[cfg(unix)]
#[test]
fn is_dir_like_reports_false_for_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let real_dir = dir.path().join("real");
    std::fs::create_dir(&real_dir).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real_dir, &link).unwrap();

    assert!(
        !is_dir_like(&link.symlink_metadata().unwrap()),
        "a Unix symlink is removed as a file even when it points at a directory"
    );
}

// -----------------------------------------------------------------------
// TempGuard::file
// -----------------------------------------------------------------------

#[test]
fn temp_path_removes_file_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tmp_file");
    std::fs::write(&file, "data").unwrap();
    assert!(file.exists());

    {
        let _guard = TempGuard::file(file.clone());
    }
    assert!(!file.exists(), "file should be removed on drop");
}

#[test]
fn temp_path_persist_prevents_removal() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("keep_file");
    std::fs::write(&file, "data").unwrap();

    {
        let mut guard = TempGuard::file(file.clone());
        guard.persist();
    }
    assert!(file.exists(), "file should remain after persist + drop");
}

#[test]
fn temp_path_noop_when_file_missing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("nonexistent");
    // Should not panic when the file doesn't exist
    let _guard = TempGuard::file(file);
}

// -----------------------------------------------------------------------
// TempGuard::dir
// -----------------------------------------------------------------------

#[test]
fn temp_dir_removes_directory_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let td = dir.path().join("tmp_dir");
    std::fs::create_dir(&td).unwrap();
    std::fs::write(td.join("child.txt"), "data").unwrap();
    assert!(td.exists());

    {
        let _guard = TempGuard::dir(td.clone());
    }
    assert!(!td.exists(), "directory should be removed on drop");
}

#[test]
fn temp_dir_persist_prevents_removal() {
    let dir = tempfile::tempdir().unwrap();
    let td = dir.path().join("keep_dir");
    std::fs::create_dir(&td).unwrap();

    {
        let mut guard = TempGuard::dir(td.clone());
        guard.persist();
    }
    assert!(td.exists(), "directory should remain after persist + drop");
}

#[cfg(unix)]
#[test]
fn copy_populates_read_only_directories_before_preserving_permissions() {
    use std::os::unix::fs::PermissionsExt as _;
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let source = src.path().join("readonly");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("data"), "contents").unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o500)).unwrap();
    let target = dst.path().join("copied");
    copy_dir_recursive(src.path(), &target, false).unwrap();
    assert_eq!(
        std::fs::read_to_string(target.join("readonly/data")).unwrap(),
        "contents"
    );
    assert_eq!(
        std::fs::metadata(target.join("readonly"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o500
    );
    // Restore write access so the temporary trees can be removed.
    for path in [&source, &target.join("readonly")] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn directory_like_entries_include_only_directories_removed_with_remove_dir() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let file = fixture.path().join("file");
    std::fs::write(&file, b"data").unwrap();
    assert!(is_dir_like(&fixture.path().symlink_metadata().unwrap()));
    assert!(!is_dir_like(&file.symlink_metadata().unwrap()));
    let dir_link = fixture.path().join("dir-link");
    create_native_symlink(Path::new("."), &dir_link, true).unwrap();
    assert_eq!(
        is_dir_like(&dir_link.symlink_metadata().unwrap()),
        cfg!(windows)
    );
    if cfg!(windows) {
        std::fs::remove_dir(dir_link).unwrap();
    } else {
        std::fs::remove_file(dir_link).unwrap();
    }
}
