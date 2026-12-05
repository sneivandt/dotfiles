use anyhow::{Context as _, Result};
use std::path::{Component, Path};

use super::platform::{create_symlink, is_link_like};
use crate::infra::exec::Executor;
use crate::infra::fs::{TempGuard, create_staged_file, ensure_parent_dir, rename_noreplace};
use crate::infra::fs::{link_points_to_source, resolve_directory, same_entry};

/// Stage a copy beside the target before replacing its managed link.
pub(super) fn copy_into_place(
    source: &Path,
    target: &Path,
    managed_source: &Path,
    repositories: &[&Path],
    allow_missing: bool,
) -> Result<()> {
    ensure_parent_dir(target)?;

    if source.is_dir() {
        copy_dir_into_place(source, target, managed_source, repositories, allow_missing)
    } else {
        copy_file_into_place(source, target, managed_source, allow_missing)
    }
}

/// Stage the new link before moving the historical entry out of the way.
pub(super) fn replace_link(
    source: &Path,
    target: &Path,
    legacy_source: &Path,
    executor: &dyn Executor,
) -> Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let staging =
        TempGuard::create_unique_dir_with_mode(parent, ".dotfiles-migrate-link", "tmp", 0o700)
            .with_context(|| format!("stage replacement link beside {}", target.display()))?;
    let staged = staging.path().join("link");
    // The replacement moves out of the staging directory, so its referent
    // must be absolute.
    let source = std::path::absolute(source)?;
    create_symlink(&source, &staged, executor)?;
    publish(legacy_source, &staged, target, false, rename_noreplace)
}

fn recovery_directory(target: &Path) -> std::path::PathBuf {
    use base64::Engine as _;
    use sha2::{Digest as _, Sha256};
    let name = target.file_name().unwrap_or(target.as_os_str());
    let digest = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(name.as_encoded_bytes()));
    target.with_file_name(format!(".dotfiles-materialize-link-{digest}"))
}

pub(super) fn check_recovery(target: &Path) -> Result<()> {
    let recovery = recovery_directory(target);
    if crate::infra::fs::symlink_metadata_optional(&recovery, "inspect removal recovery directory")?
        .is_some()
    {
        anyhow::bail!(
            "unfinished removal or link replacement for {}. Check {}. If the target is missing and the directory contains original, move original back to the target. If both entries exist, inspect them and move original somewhere safe before retrying. Remove the empty recovery directory when finished",
            target.display(),
            recovery.display()
        );
    }
    Ok(())
}

/// Keep the original entry until publication succeeds. Both moves into the
/// target use no-replace semantics, including recovery after a failed publish.
fn publish(
    source: &Path,
    staged: &Path,
    target: &Path,
    allow_missing: bool,
    place_staged: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    anyhow::ensure!(
        !same_entry(source, target)?,
        "refusing to replace the source entry: {}",
        target.display()
    );
    let place_staged = || {
        place_staged(staged, target)
            .with_context(|| format!("place replacement at {}", target.display()))
    };
    check_recovery(target)?;
    if crate::infra::fs::symlink_metadata_optional(target, "stat target")?.is_none() {
        anyhow::ensure!(
            allow_missing,
            "managed link disappeared while preparing its copy: {}",
            target.display()
        );
        return place_staged();
    }
    require_managed_link(source, target, target)?;

    let recovery = recovery_directory(target);
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
        .create(&recovery)
        .with_context(|| format!("reserve recovery directory beside {}", target.display()))?;
    let mut backup = TempGuard::dir(recovery);
    let saved = backup.path().join("original");
    rename_noreplace(target, &saved)
        .with_context(|| format!("save original link at {}", target.display()))?;

    // Another writer could have replaced the link between inspection and the
    // move. Recheck the saved entry before letting the guard dispose of it.
    let result = require_managed_link(source, target, &saved).and_then(|()| place_staged());
    if let Err(error) = result {
        if let Err(restore) = rename_noreplace(&saved, target) {
            backup.persist();
            return Err(error.context(format!(
                "could not restore {} ({restore}). Original entry saved at {}",
                target.display(),
                saved.display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

fn require_managed_link(source: &Path, target: &Path, entry: &Path) -> Result<()> {
    anyhow::ensure!(
        is_link_like(entry, &entry.symlink_metadata()?),
        "refusing to overwrite non-symlink target: {}",
        target.display()
    );
    let existing =
        std::fs::read_link(entry).with_context(|| format!("read link for {}", target.display()))?;
    anyhow::ensure!(
        link_points_to_source(target, &existing, source)?,
        "refusing to replace link that no longer points to the managed source: {}",
        target.display()
    );
    Ok(())
}

fn copy_file_into_place(
    source: &Path,
    target: &Path,
    managed_source: &Path,
    allow_missing: bool,
) -> Result<()> {
    let (mut guard, mut staged_file) = create_staged_file(target)?;
    let result = (|| {
        let mut source_file = crate::infra::fs::open_regular_source(source)?;
        crate::infra::fs::copy_regular_contents(&mut source_file, &mut staged_file)
            .with_context(|| format!("copy source file {}", source.display()))?;
        crate::infra::fs::preserve_copy_metadata(&source_file, &staged_file)
            .with_context(|| format!("preserve metadata for {}", source.display()))?;
        drop(staged_file);

        publish(
            managed_source,
            guard.path(),
            target,
            allow_missing,
            rename_noreplace,
        )
    })();

    match result {
        Ok(()) => {
            guard.persist();
            Ok(())
        }
        Err(error) => {
            if let Err(cleanup) = discard_staged_file(guard.path()) {
                return Err(error.context(format!(
                    "cannot clean {}: {cleanup}",
                    guard.path().display()
                )));
            }
            guard.persist();
            Err(error)
        }
    }
}

pub(super) fn copy_dir_into_place(
    source: &Path,
    target: &Path,
    managed_source: &Path,
    repositories: &[&Path],
    allow_missing: bool,
) -> Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let staging =
        TempGuard::create_unique_dir_with_mode(parent, ".dotfiles-materialize-dir", "tmp", 0o700)
            .with_context(|| format!("create temporary directory beside {}", target.display()))?;
    // Keep even the completed copy private until publication. Its source modes
    // (including read-only directories) need not match the staging area.
    let staged = staging.path().join("tree");
    let result = (|| {
        crate::infra::fs::copy_dir_recursive(source, &staged, false).with_context(|| {
            format!(
                "recursive copy {} to {}",
                source.display(),
                staged.display()
            )
        })?;
        validate_relocated_links(&staged, &staged, repositories)
            .with_context(|| format!("cannot safely copy directory {}", source.display()))?;

        publish(
            managed_source,
            &staged,
            target,
            allow_missing,
            rename_noreplace,
        )
    })();

    if let Err(error) = result {
        if let Err(cleanup) = discard_staged_tree(&staged) {
            return Err(error.context(format!("cannot clean {}: {cleanup}", staged.display())));
        }
        return Err(error);
    }
    result
}

#[cfg(not(windows))]
fn discard_staged_file_unix(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => Ok(result?),
    }
}

#[cfg(any(windows, test))]
fn discard_staged_file_with_readonly_fallback(
    path: &Path,
    mut remove_file: impl FnMut(&Path) -> std::io::Result<()>,
    clear_readonly: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    match remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            clear_readonly(path)?;
            Ok(remove_file(path)?)
        }
        result => Ok(result?),
    }
}

#[cfg(windows)]
fn discard_staged_file_windows(path: &Path) -> Result<()> {
    discard_staged_file_with_readonly_fallback(
        path,
        |p| std::fs::remove_file(p),
        clear_readonly_if_not_link,
    )
}

#[cfg(not(windows))]
use discard_staged_file_unix as discard_staged_file;
#[cfg(windows)]
use discard_staged_file_windows as discard_staged_file;

fn discard_staged_tree(path: &Path) -> Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            make_staged_tree_removable(path)?;
            Ok(std::fs::remove_dir_all(path)?)
        }
        result => Ok(result?),
    }
}

#[cfg(unix)]
fn make_staged_tree_removable(path: &Path) -> Result<()> {
    use nix::sys::stat::{FchmodatFlags, Mode, fchmodat};
    fchmodat(
        nix::fcntl::AT_FDCWD,
        path,
        Mode::S_IRWXU,
        FchmodatFlags::NoFollowSymlink,
    )?;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            make_staged_tree_removable(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn make_staged_tree_removable_windows(path: &Path) -> Result<()> {
    clear_readonly_tree(path)
}

#[cfg(windows)]
use make_staged_tree_removable_windows as make_staged_tree_removable;

#[cfg(any(windows, test))]
#[expect(
    clippy::permissions_set_readonly_false,
    reason = "Windows cleanup clears FILE_ATTRIBUTE_READONLY on private staged entries before deletion"
)]
fn clear_readonly_if_not_link(path: &Path) -> Result<()> {
    let metadata = path.symlink_metadata()?;
    if is_link_like(path, &metadata) {
        return Ok(());
    }
    let mut permissions = metadata.permissions();
    if permissions.readonly() {
        permissions.set_readonly(false);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn clear_readonly_tree(path: &Path) -> Result<()> {
    let metadata = path.symlink_metadata()?;
    if is_link_like(path, &metadata) {
        return Ok(());
    }
    clear_readonly_if_not_link(path)?;
    if metadata.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let child = entry.path();
            let child_meta = child.symlink_metadata()?;
            if is_link_like(&child, &child_meta) {
                continue;
            }
            if child_meta.is_dir() {
                clear_readonly_tree(&child)?;
            } else {
                clear_readonly_if_not_link(&child)?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate_source(source: &Path, repositories: &[&Path]) -> Result<()> {
    let metadata = source
        .metadata()
        .with_context(|| format!("inspect copy source {}", source.display()))?;
    if metadata.is_dir() {
        validate_relocated_links(source, source, repositories)?;
    } else {
        anyhow::ensure!(
            metadata.is_file(),
            "unsupported special file: {}",
            source.display()
        );
    }
    Ok(())
}

fn validate_relocated_links(root: &Path, directory: &Path, repositories: &[&Path]) -> Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = path.symlink_metadata()?;
        if is_link_like(&path, &metadata) {
            let target = std::fs::read_link(&path)?;
            let relative = path.strip_prefix(root)?;
            if target.is_absolute() {
                for repository in repositories {
                    let checkout = resolve_directory(repository)?;
                    for ancestor in target.ancestors() {
                        anyhow::ensure!(
                            !resolve_directory(ancestor)?.starts_with(&checkout),
                            "absolute link {} -> {} depends on the checkout. Change it before retrying",
                            relative.display(),
                            target.display()
                        );
                    }
                }
            } else {
                anyhow::ensure!(
                    stays_in_tree(root, directory, &target)?,
                    "relative link {} -> {} escapes the copied directory",
                    relative.display(),
                    target.display()
                );
            }
        } else if metadata.is_dir() {
            validate_relocated_links(root, &path, repositories)?;
        } else {
            anyhow::ensure!(
                metadata.is_file(),
                "unsupported special file: {}",
                path.display()
            );
        }
    }
    Ok(())
}

fn stays_in_tree(root: &Path, directory: &Path, target: &Path) -> Result<bool> {
    let root = dunce::canonicalize(root)?;
    let mut resolved = dunce::canonicalize(directory)?;
    for part in target.components() {
        match part {
            Component::Normal(name) => {
                resolved.push(name);
                match dunce::canonicalize(&resolved) {
                    Ok(path) => resolved = path,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        if let Some(metadata) = crate::infra::fs::symlink_metadata_optional(
                            &resolved,
                            "stat link component",
                        )? && is_link_like(&resolved, &metadata)
                        {
                            return Err(error).with_context(|| {
                                format!("cannot resolve link component {}", resolved.display())
                            });
                        }
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Prefix(_) | Component::RootDir => return Ok(false),
        }
        if !resolved.starts_with(&root) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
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
        assert!(discard_staged_tree(&file).is_err());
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
        let result = ProcessExecutor::system().execute(
            CommandSpec::new(std::env::current_exe().unwrap()).args(&[
                "--ignored", "--exact",
                "domains::files::resources::symlink::materialize::tests::interrupt_publication",
            ]).env(INTERRUPTION_ROOT, root.as_os_str())
              .timeout(std::time::Duration::from_secs(20)).unchecked()
        ).unwrap();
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
}
