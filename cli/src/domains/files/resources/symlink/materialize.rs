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
    let saved = recovery.join("original");
    let result = if let Err(error) = rename_noreplace(target, &saved) {
        Err(error).with_context(|| format!("save original link at {}", target.display()))
    } else {
        // Another writer could have replaced the link between inspection and the move.
        let result = require_managed_link(source, target, &saved).and_then(|()| place_staged());
        if result.is_err()
            && let Err(restore) = rename_noreplace(&saved, target)
        {
            return result.with_context(|| {
                format!(
                    "could not restore {} ({restore}). Original entry saved at {}",
                    target.display(),
                    saved.display()
                )
            });
        }
        result
    };
    // An unwind during publication must leave the original available for recovery.
    drop(TempGuard::dir(recovery));
    result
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
    use rustix::fs::{Mode, OFlags, fchmod, open};
    let dir = open(
        path,
        OFlags::RDONLY
            .union(OFlags::DIRECTORY)
            .union(OFlags::NOFOLLOW),
        Mode::empty(),
    )?;
    fchmod(&dir, Mode::RWXU)?;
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
#[path = "../tests/materialize.rs"]
mod tests;
