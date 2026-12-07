//! Helpers for putting content into place at a target path.
//!
//! Resources that replace an existing path stage their content next to the
//! target and rename it over the top, so the window where the target is absent
//! is as small as the filesystem allows. The staging and rename mechanics live
//! here; deciding *whether* a target may be replaced remains resource policy.

use anyhow::{Context as _, Result};
#[cfg(not(windows))]
use std::io::Write as _;
#[cfg(all(unix, not(target_os = "linux")))]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::{TempGuard, ensure_parent_dir};

#[cfg(windows)]
mod windows;
#[cfg(all(windows, test))]
pub(crate) use windows::check_private_fixture;
#[cfg(windows)]
pub(super) use windows::{
    copy_destination_options, create_private_dir, verify_copy_access, verify_copy_entry_access,
    verify_private_child,
};

/// Move an entry without replacing an existing destination.
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
pub(crate) fn rename_noreplace(source: &Path, target: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 provides the no-replace rename missing from std"
)]
pub(crate) fn rename_noreplace_windows(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::io;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let source = windows::wide_path(source)?;
    let target = windows::wide_path(target)?;
    // SAFETY: Both buffers are NUL-terminated and live throughout the call.
    // Zero flags disallow replacing an entry or falling back to a copy.
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_vendor = "apple")))]
pub(crate) fn rename_noreplace_unsupported(_source: &Path, _target: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(not(any(windows, target_os = "linux", target_vendor = "apple")))]
pub(crate) use rename_noreplace_unsupported as rename_noreplace;
#[cfg(windows)]
pub(crate) use rename_noreplace_windows as rename_noreplace;

/// Rename `staged` over `target` with consistent path context.
///
/// # Errors
///
/// Returns an error if the rename fails. Callers that need to handle a
/// cross-filesystem rename should inspect the source
/// [`std::io::ErrorKind::CrossesDevices`].
pub(crate) fn rename_into_place(staged: &Path, target: &Path) -> Result<()> {
    std::fs::rename(staged, target)
        .with_context(|| format!("rename {} to {}", staged.display(), target.display()))
}

/// Write `content` to `path`, replacing any existing file or symlink atomically.
///
/// The content is staged at a sibling temporary path and renamed over the
/// target, so readers never observe a partially written file and the target is
/// never briefly absent. The parent directory is created if needed.
///
/// On Unix, staging files are private and existing regular-file access modes
/// are preserved. New files and replacements of symlinks are owner-only.
/// Windows creates new files with a protected owner-only DACL. Replacements
/// must match the existing regular file's access descriptor before any bytes
/// are staged. Unsupported descriptors, reparse points and EFS files fail closed.
///
/// # Errors
///
/// Returns an error if target metadata cannot be read, the parent directory
/// cannot be created, the staged file cannot be written, its permissions cannot
/// be restored, or the rename fails.
pub(crate) fn write_atomic(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    write_atomic_checked(path, content, || Ok(()))
}

/// Record both possible target contents before publication, and retire the old
/// hash only after success. A failed or interrupted publish leaves a record
/// that recognizes either outcome on retry.
pub(crate) fn publish_with_ownership<E: From<anyhow::Error>>(
    ledger: &Path,
    before: Option<&[u8]>,
    desired: &[u8],
    publish: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    let committed = format!("{}\n", super::content_hash(desired));
    let pending = before.map(|old| format!("{committed}{}\n", super::content_hash(old)));
    write_atomic(ledger, pending.as_deref().unwrap_or(&committed))?;
    publish()?;
    write_atomic(ledger, committed).map_err(Into::into)
}

/// Stage a replacement and verify the caller's baseline immediately before publication.
///
/// The check detects intervening edits but cannot lock out uncooperative writers.
///
/// # Errors
///
/// Returns staging, validation, or publication errors without replacing the target.
pub(crate) fn write_atomic_checked(
    path: &Path,
    content: impl AsRef<[u8]>,
    check: impl FnOnce() -> Result<()>,
) -> Result<()> {
    ensure_parent_dir(path)?;

    write_checked(path, content, check)
}

#[cfg(windows)]
use windows::write_checked;

#[cfg(all(unix, not(target_os = "linux")))]
fn non_linux_file_mode(metadata: &std::fs::Metadata) -> u32 {
    metadata.permissions().mode() & 0o777
}

#[cfg(target_os = "linux")]
const METADATA_SOURCE_OPEN_FLAGS: i32 = rustix::fs::OFlags::NOFOLLOW
    .union(rustix::fs::OFlags::NONBLOCK)
    .bits()
    .cast_signed();

#[cfg(not(windows))]
fn write_checked(
    path: &Path,
    content: impl AsRef<[u8]>,
    check: impl FnOnce() -> Result<()>,
) -> Result<()> {
    #[cfg(unix)]
    let existing = super::symlink_metadata_optional(path, "read atomic-write target permissions")?
        .filter(std::fs::Metadata::is_file);
    #[cfg(all(unix, not(target_os = "linux")))]
    let mode = existing.map(|metadata| non_linux_file_mode(&metadata));
    #[cfg(target_os = "linux")]
    let source = existing
        .map(|_| {
            use std::os::unix::fs::OpenOptionsExt as _;
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(METADATA_SOURCE_OPEN_FLAGS)
                .open(path)
                .with_context(|| format!("open metadata source {}", path.display()))
        })
        .transpose()?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    #[cfg(target_os = "linux")]
    let (guard, staged, mut staged_file) = {
        use std::os::unix::fs::OpenOptionsExt as _;
        // Set the verified destination policy on an EMPTY inode. Its enclosing
        // 0700 directory keeps even group-readable payloads private until rename.
        let guard = TempGuard::create_unique_dir_with_mode(parent, ".dotfiles-write", "tmp", 0o700)
            .with_context(|| {
                format!(
                    "reserve private staging directory beside {}",
                    path.display()
                )
            })?;
        let staged = guard.path().join("replacement");
        let file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        (guard, staged, file)
    };
    #[cfg(not(target_os = "linux"))]
    let (mut guard, mut staged_file) =
        TempGuard::create_unique_file_with_mode(parent, ".dotfiles-write", "tmp", 0o600)
            .with_context(|| format!("create temporary file beside {}", path.display()))?;
    #[cfg(target_os = "linux")]
    if let Some(source) = source {
        anyhow::ensure!(
            source.metadata()?.is_file(),
            "metadata source is no longer a regular file: {}",
            path.display()
        );
        super::copy::preserve_replacement_metadata(&source, &staged_file).with_context(|| {
            format!(
                "preserve access permissions and attributes for {}",
                path.display()
            )
        })?;
    }
    staged_file
        .write_all(content.as_ref())
        .with_context(|| format!("write temporary file beside {}", path.display()))?;
    #[cfg(all(unix, not(target_os = "linux")))]
    if let Some(mode) = mode {
        staged_file
            .set_permissions(std::fs::Permissions::from_mode(mode))
            .with_context(|| format!("preserve access permissions for {}", path.display()))?;
    }
    drop(staged_file);

    check()?;
    #[cfg(target_os = "linux")]
    {
        rename_into_place(&staged, path)?;
        drop(guard);
    }
    #[cfg(not(target_os = "linux"))]
    {
        rename_into_place(guard.path(), path)?;
        guard.persist();
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/place.rs"]
mod tests;
