use anyhow::{Context as _, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Recursively copy a directory tree, preserving Unix directory permissions.
///
/// When `skip_git` is `true`, `.git` entries are skipped, including worktree
/// and submodule gitfiles — useful when Git metadata is unwanted.
///
/// Symlinks and Windows junctions within the source tree are **not followed**:
/// each link is recreated as a symlink in `dst` pointing to the same target.
/// On Windows this requires Developer Mode or elevated privileges.
/// Failure to recreate a link fails the copy rather than silently omitting it.
/// This prevents unexpected traversal of symlinks that point outside the
/// intended source tree. Existing destination links are rejected rather than
/// followed, so copying into an existing tree cannot write through those links.
/// A destination inside the source tree is rejected before anything is changed,
/// including when an existing ancestor aliases the source through a link.
///
/// # Errors
///
/// Returns an error if the destination directory cannot be created, a source
/// entry cannot be read, a file cannot be copied, a symlink cannot be recreated,
/// or (on Unix) directory permissions cannot be preserved.
pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path, skip_git: bool) -> Result<()> {
    copy_tree(src, dst, skip_git, &mut HashMap::new())
}

fn copy_tree(
    src: &Path,
    dst: &Path,
    skip_git: bool,
    hard_links: &mut HashMap<(u64, u64), PathBuf>,
) -> Result<()> {
    let source_metadata = std::fs::metadata(src)
        .with_context(|| format!("reading directory metadata for {}", src.display()))?;
    anyhow::ensure!(
        source_metadata.is_dir(),
        "copy source is not a directory: {}",
        src.display()
    );
    reject_destination_link(dst)?;
    reject_recursive_destination(src, dst)?;
    std::fs::create_dir_all(dst)
        .with_context(|| format!("creating directory {}", dst.display()))?;
    #[cfg(windows)]
    super::place::verify_copy_entry_access(&std::fs::canonicalize(src)?, dst)
        .with_context(|| format!("checking directory access for {}", src.display()))?;
    // Keep staged contents private while copying, and defer the source mode
    // until children are populated so read-only directories can be copied.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("restricting directory {}", dst.display()))?;
    }
    for entry in
        std::fs::read_dir(src).with_context(|| format!("reading directory {}", src.display()))?
    {
        let entry = entry.with_context(|| format!("reading entry in {}", src.display()))?;
        if skip_git && entry.file_name() == ".git" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());

        // Use symlink_metadata() so we detect symlinks without following them.
        let meta = src_path
            .symlink_metadata()
            .with_context(|| format!("reading metadata for {}", src_path.display()))?;

        if is_link_like(&src_path, &meta) {
            // Recreate the symlink in dst rather than following it, preventing
            // traversal of symlinks that point outside the intended source tree.
            let link_target = std::fs::read_link(&src_path)
                .with_context(|| format!("reading symlink {}", src_path.display()))?;
            #[cfg(windows)]
            verify_link_creation_access(&src_path, dst, super::is_dir_like(&meta))?;
            super::create_native_symlink(&link_target, &dst_path, super::is_dir_like(&meta))
                .with_context(|| {
                    format!(
                        "creating symlink {} -> {}",
                        dst_path.display(),
                        link_target.display()
                    )
                })?;
            #[cfg(target_os = "linux")]
            preserve_link_attributes(&src_path, &dst_path)?;
            #[cfg(windows)]
            super::place::verify_copy_entry_access(&src_path, &dst_path)?;
        } else if meta.is_dir() {
            copy_tree(&src_path, &dst_path, skip_git, hard_links)?;
        } else {
            reject_destination_link(&dst_path)?;
            anyhow::ensure!(
                meta.is_file(),
                "unsupported special file: {}",
                src_path.display()
            );
            let mut source = open_regular_source_nofollow(&src_path)?;
            let identity = super::mutation::shared_file_identity(&source)?;
            if let Some(previous) = identity.and_then(|identity| hard_links.get(&identity)) {
                std::fs::hard_link(previous, &dst_path).with_context(|| {
                    format!(
                        "preserve hard link {} to {}",
                        dst_path.display(),
                        previous.display()
                    )
                })?;
                continue;
            }
            let mut destination = open_regular_destination(&dst_path)?;
            copy_regular_contents(&mut source, &mut destination).with_context(|| {
                format!("copying {} to {}", src_path.display(), dst_path.display())
            })?;
            preserve_copy_metadata(&source, &destination)
                .with_context(|| format!("preserving metadata for {}", src_path.display()))?;
            if let Some(identity) = identity {
                hard_links.insert(identity, dst_path);
            }
        }
    }
    #[cfg(unix)]
    {
        let source = open_directory_nofollow(src)?;
        let destination = open_directory_nofollow(dst)?;
        preserve_copy_metadata(&source, &destination)
            .with_context(|| format!("preserving metadata for {}", src.display()))?;
    }
    Ok(())
}

#[cfg(windows)]
fn verify_link_creation_access(source: &Path, parent: &Path, directory: bool) -> Result<()> {
    // CreateSymbolicLinkW takes no security descriptor. Verify inheritance
    // on an empty sibling of the same type before exposing the link target.
    let probe = if directory {
        super::TempGuard::create_unique_dir(parent, ".dotfiles-access", "tmp")?
    } else {
        super::TempGuard::create_unique_file(parent, ".dotfiles-access", "tmp")?.0
    };
    super::place::verify_copy_entry_access(source, probe.path())
}

pub(crate) fn create_staged_file(target: &Path) -> Result<(super::TempGuard, std::fs::File)> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let prefix = ".dotfiles-materialize-file";
    #[cfg(windows)]
    let stage = super::TempGuard::reserve_file_with(parent, prefix, "tmp", |path| {
        super::place::copy_destination_options()
            .create_new(true)
            .open(path)
    });
    #[cfg(not(windows))]
    let stage = super::TempGuard::create_unique_file_with_mode(parent, prefix, "tmp", 0o600);
    stage.with_context(|| format!("create temporary file beside {}", target.display()))
}

/// Copy regular file contents, preserving sparse extents on supporting Linux filesystems.
pub(crate) fn copy_regular_contents(
    source: &mut std::fs::File,
    destination: &mut std::fs::File,
) -> Result<()> {
    #[cfg(windows)]
    {
        // Do not truncate an existing destination before checking its access.
        super::place::verify_copy_access(source, destination)?;
        destination.set_len(0)?;
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt as _;
        let metadata = source.metadata()?;
        if metadata.blocks().saturating_mul(512) < metadata.len()
            && copy_sparse_contents(source, destination, metadata.len())?
        {
            return Ok(());
        }
    }
    std::io::copy(source, destination)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn copy_sparse_contents(
    source: &mut std::fs::File,
    destination: &mut std::fs::File,
    length: u64,
) -> Result<bool> {
    use rustix::fs::{SeekFrom, seek};
    use rustix::io::Errno;
    use std::io::{Read as _, Seek as _};

    let mut data = match seek(&*source, SeekFrom::Data(0)) {
        Ok(offset) => offset,
        Err(Errno::NXIO) => length,
        Err(Errno::INVAL | Errno::NOTSUP) => {
            source.rewind()?;
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    while data < length {
        let hole = seek(&*source, SeekFrom::Hole(data))?.min(length);
        anyhow::ensure!(hole > data, "invalid sparse file extent");
        seek(&*source, SeekFrom::Start(data))?;
        seek(&*destination, SeekFrom::Start(data))?;
        let count = hole - data;
        let copied = std::io::copy(&mut (&mut *source).take(count), destination)?;
        anyhow::ensure!(
            copied == count,
            "source changed while copying a sparse extent"
        );
        data = match seek(&*source, SeekFrom::Data(hole)) {
            Ok(offset) => offset,
            Err(Errno::NXIO) => break,
            Err(error) => return Err(error.into()),
        };
    }
    destination.set_len(length)?;
    Ok(true)
}

#[cfg(target_os = "linux")]
fn is_acl_xattr(name: &[u8]) -> bool {
    name.starts_with(b"system.posix_acl_") || name == b"system.nfs4_acl"
}

#[cfg(target_os = "linux")]
fn is_user_preservable_xattr(name: &[u8]) -> bool {
    name.starts_with(b"user.") || is_acl_xattr(name)
}

/// Preserve metadata before publishing a staged copy.
pub(crate) fn preserve_copy_metadata(
    source: &std::fs::File,
    destination: &std::fs::File,
) -> Result<()> {
    let metadata = source.metadata()?;
    #[cfg(target_os = "linux")]
    preserve_attributes_and_permissions(
        source,
        destination,
        access_identity(&metadata),
        is_user_preservable_xattr,
        || destination.set_permissions(metadata.permissions()),
    )?;
    #[cfg(not(target_os = "linux"))]
    destination.set_permissions(metadata.permissions())?;
    #[cfg(windows)]
    super::place::verify_copy_access(source, destination)?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn preserve_replacement_metadata(
    source: &std::fs::File,
    destination: &std::fs::File,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    // Content signatures and capabilities must not be attached to new bytes.
    let metadata = source.metadata()?;
    let mode = metadata.permissions().mode() & 0o777;
    preserve_attributes_and_permissions(
        source,
        destination,
        access_identity(&metadata),
        is_user_preservable_xattr,
        || destination.set_permissions(std::fs::Permissions::from_mode(mode)),
    )?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn access_identity(metadata: &std::fs::Metadata) -> (u32, u32) {
    use std::os::unix::fs::MetadataExt as _;
    (metadata.uid(), metadata.gid())
}

#[cfg(target_os = "linux")]
fn preserve_attributes_and_permissions(
    source: &std::fs::File,
    destination: &std::fs::File,
    source_identity: (u32, u32),
    preserve: impl Fn(&[u8]) -> bool,
    set_permissions: impl FnOnce() -> std::io::Result<()>,
) -> Result<()> {
    use rustix::fs::{
        XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fremovexattr,
        fsetxattr,
    };
    use rustix::io::Errno;

    // The owner and group interpret the mode bits even when there is no
    // access ACL. Never restore attributes or modes onto different principals.
    anyhow::ensure!(
        access_identity(&destination.metadata()?) == source_identity,
        "the staged copy has a different owner or group and would change access"
    );
    let names = read_attribute_names(flistxattr_query(source), |buffer| {
        flistxattr(source, buffer)
    })?;
    let names: Vec<_> = names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty() && preserve(name))
        .collect();
    for acl in ["system.posix_acl_access", "system.posix_acl_default"] {
        if !names.contains(&acl.as_bytes()) {
            match fremovexattr(destination, acl) {
                Ok(()) | Err(Errno::NODATA | Errno::NOTSUP) => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("clear inherited {acl}"));
                }
            }
        }
    }
    let copy_xattr = |name: &[u8]| -> Result<()> {
        let name = std::ffi::OsStr::from_bytes(name);
        let mut value = vec![0; fgetxattr_query(source, name)?.max(1)];
        let size = fgetxattr(source, name, value.as_mut_slice())?;
        value.truncate(size);
        fsetxattr(destination, name, &value, XattrFlags::empty())
            .with_context(|| format!("copy extended attribute {}", name.to_string_lossy()))?;
        Ok(())
    };
    // Write user.* xattrs before fchmod so read-only targets remain writable.
    for name in names.iter().copied().filter(|name| !is_acl_xattr(name)) {
        copy_xattr(name)?;
    }
    set_permissions()?;
    // Restore ACL xattrs after fchmod: on NFSv4 (RFC 7530/8881), SETATTR
    // mode rewrites/masks an existing system.nfs4_acl if applied afterward.
    for name in names.iter().copied().filter(|name| is_acl_xattr(name)) {
        copy_xattr(name)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt as _;

#[cfg(target_os = "linux")]
fn read_attribute_names(
    size: rustix::io::Result<usize>,
    read: impl FnOnce(&mut [u8]) -> rustix::io::Result<usize>,
) -> rustix::io::Result<Vec<u8>> {
    match size {
        Err(rustix::io::Errno::NOTSUP) => Ok(Vec::new()),
        other => {
            let mut names = vec![0; other?.max(1)];
            let used = read(&mut names)?;
            names.truncate(used);
            Ok(names)
        }
    }
}

#[cfg(target_os = "linux")]
fn preserve_link_attributes(source: &Path, destination: &Path) -> Result<()> {
    use rustix::fs::{
        XattrFlags, lgetxattr, lgetxattr_query, llistxattr, llistxattr_query, lsetxattr,
    };

    let names = read_attribute_names(llistxattr_query(source), |buffer| {
        llistxattr(source, buffer)
    })?;
    for name in names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty() && is_user_preservable_xattr(name))
    {
        let name = std::ffi::OsStr::from_bytes(name);
        let mut value = vec![0; lgetxattr_query(source, name)?.max(1)];
        let size = lgetxattr(source, name, value.as_mut_slice())?;
        value.truncate(size);
        lsetxattr(destination, name, &value, XattrFlags::empty()).with_context(|| {
            format!(
                "copy extended attribute {} on {}",
                name.to_string_lossy(),
                source.display()
            )
        })?;
    }
    Ok(())
}

fn reject_recursive_destination(src: &Path, dst: &Path) -> Result<()> {
    let source = std::fs::canonicalize(src)
        .with_context(|| format!("resolving copy source {}", src.display()))?;
    let destination = std::path::absolute(dst)
        .with_context(|| format!("resolving copy destination {}", dst.display()))?;

    // Missing destination components have no canonical path yet. Resolve the
    // nearest existing ancestor first so symlinks followed by `..` retain their
    // filesystem meaning instead of being normalized lexically too early.
    for ancestor in destination.ancestors() {
        match std::fs::canonicalize(ancestor) {
            Ok(mut resolved) => {
                for component in destination.strip_prefix(ancestor)?.components() {
                    if component == std::path::Component::ParentDir {
                        resolved.pop();
                    } else {
                        resolved.push(component.as_os_str());
                    }
                }
                anyhow::ensure!(
                    !resolved.starts_with(&source),
                    "refusing to copy {} into itself: {}",
                    src.display(),
                    dst.display()
                );
                return Ok(());
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && ancestor.parent().is_some() => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("resolving copy destination {}", dst.display()));
            }
        }
    }
    anyhow::bail!("cannot resolve copy destination {}", dst.display())
}

/// Reject an existing symlink or junction before copying into `path`.
///
/// # Errors
///
/// Returns an error if metadata cannot be read or the destination is a link.
pub(crate) fn reject_destination_link(path: &Path) -> Result<()> {
    if let Some(metadata) = super::symlink_metadata_optional(path, "reading copy destination")? {
        anyhow::ensure!(
            !is_link_like(path, &metadata),
            "refusing to copy through destination link {}",
            path.display()
        );
    }
    Ok(())
}

fn is_link_like(path: &Path, metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        is_windows_reparse_link(path, metadata)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        metadata.is_symlink()
    }
}

#[cfg(any(windows, test))]
fn is_reparse_link_attrs(
    path: &Path,
    is_symlink: bool,
    file_attributes: u32,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> bool {
    is_symlink || (file_attributes & 0x400 != 0 && read_link(path).is_ok())
}

#[cfg(windows)]
fn is_windows_reparse_link(path: &Path, metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    is_reparse_link_attrs(
        path,
        metadata.is_symlink(),
        metadata.file_attributes(),
        |p| std::fs::read_link(p),
    )
}

/// Open a regular file source without blocking on a FIFO, following symlinks.
pub(crate) fn open_regular_source(path: &Path) -> Result<std::fs::File> {
    open_regular_source_inner(path, false)
}

/// Open a regular file source without following symlinks or blocking on a FIFO.
pub(super) fn open_regular_source_nofollow(path: &Path) -> Result<std::fs::File> {
    open_regular_source_inner(path, true)
}

fn open_regular_source_inner(
    path: &Path,
    #[cfg_attr(not(unix), allow(unused_variables))] nofollow: bool,
) -> Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut flags = rustix::fs::OFlags::NONBLOCK;
        if nofollow {
            flags |= rustix::fs::OFlags::NOFOLLOW;
        }
        options.custom_flags(flags.bits().cast_signed());
    }
    let file = options
        .open(path)
        .with_context(|| format!("open source file {}", path.display()))?;
    anyhow::ensure!(
        file.metadata()?.is_file(),
        "unsupported special file: {}",
        path.display()
    );
    Ok(file)
}

fn open_regular_destination(path: &Path) -> Result<std::fs::File> {
    #[cfg(windows)]
    let file = super::place::copy_destination_options()
        .create(true)
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .custom_flags(
                (rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::NOFOLLOW)
                    .bits()
                    .cast_signed(),
            )
            .open(path)
            .with_context(|| format!("create {}", path.display()))?
    };
    anyhow::ensure!(
        file.metadata()?.is_file(),
        "refusing to copy into non-regular destination {}",
        path.display()
    );
    anyhow::ensure!(
        super::mutation::shared_file_identity(&file)?.is_none(),
        "refusing to copy through hard-linked destination {}",
        path.display()
    );
    #[cfg(not(windows))]
    file.set_len(0)
        .with_context(|| format!("truncate {}", path.display()))?;
    Ok(file)
}

#[cfg(unix)]
fn open_directory_nofollow(path: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(
            (rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::NOFOLLOW)
                .bits()
                .cast_signed(),
        )
        .open(path)
        .with_context(|| format!("open directory {}", path.display()))
}

#[cfg(test)]
#[path = "tests/copy.rs"]
mod tests;
