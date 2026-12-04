use anyhow::Context as _;
use std::path::{Path, PathBuf};

use super::SymlinkResource;
use crate::domains::files::config::symlinks::InspectedSource;
use crate::engine::{ResourceResult, ResourceState};
use crate::infra::fs::{link_points_to_source, paths_equal, same_entry};

pub(super) fn current_state(
    resource: &SymlinkResource,
    target: &Path,
) -> ResourceResult<ResourceState> {
    current_state_with(resource, target, |path| std::fs::read_link(path))
}

fn current_state_with(
    resource: &SymlinkResource,
    target: &Path,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<ResourceState> {
    if let Some(reason) = invalid_source_reason(resource, target)? {
        return Ok(ResourceState::Invalid { reason });
    }

    let Some(meta) = crate::infra::fs::symlink_metadata_optional(target, "stat target")? else {
        return Ok(ResourceState::Missing);
    };

    if let Some(existing) = read_link_if_link_like(target, &meta, read_link)? {
        if link_points_to_source(target, &existing, &resource.source)? {
            Ok(ResourceState::Correct)
        } else if resource.legacy_link(target, &existing)?.is_some() {
            Ok(ResourceState::Incorrect {
                current: format!("historical managed link to {}", existing.display()),
            })
        } else {
            Ok(ResourceState::Invalid {
                reason: format!(
                    "target already points to {}; move it aside before installing the link",
                    existing.display()
                ),
            })
        }
    } else if paths_equal(target, &resource.source)? {
        Ok(ResourceState::Invalid {
            reason: "target resolves to the source instead of a separate managed link".to_string(),
        })
    } else {
        Ok(ResourceState::Invalid {
            reason: "target already exists; move it aside before installing the link".to_string(),
        })
    }
}

#[cfg(not(windows))]
fn read_link_if_link_like(
    target: &Path,
    meta: &std::fs::Metadata,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<Option<PathBuf>> {
    if !meta.is_symlink() {
        return Ok(None);
    }
    Ok(Some(read_link(target).with_context(|| {
        format!("reading symlink {}", target.display())
    })?))
}

#[cfg(windows)]
fn read_link_if_link_like(
    target: &Path,
    meta: &std::fs::Metadata,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<Option<PathBuf>> {
    use std::os::windows::fs::MetadataExt as _;

    if meta.file_type().is_symlink() {
        return Ok(Some(read_link(target).with_context(|| {
            format!("reading symlink {}", target.display())
        })?));
    }
    if meta.file_attributes() & 0x400 == 0 {
        return Ok(None);
    }
    match read_link(target) {
        Ok(existing) => Ok(Some(existing)),
        Err(error) if is_non_link_reparse_error(&error) => Ok(None),
        Err(error) => Err(error)
            .with_context(|| format!("reading link target {}", target.display()))
            .map_err(Into::into),
    }
}

#[cfg(windows)]
fn is_non_link_reparse_error(error: &std::io::Error) -> bool {
    // Non-link Windows reparse points (such as cloud placeholders or app
    // execution aliases) report InvalidInput / Unsupported (or Win32
    // ERROR_NOT_A_REPARSE_POINT / ERROR_REPARSE_TAG_*). Real access and I/O
    // failures like PermissionDenied must still propagate.
    matches!(
        error.kind(),
        std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported
    ) || matches!(error.raw_os_error(), Some(4390 | 4392 | 4393))
}

pub(super) fn invalid_source_reason(
    resource: &SymlinkResource,
    target: &Path,
) -> ResourceResult<Option<String>> {
    if let Some(reason) = &resource.validation_error {
        return Ok(Some(reason.clone()));
    }
    match resource.inspect_source()? {
        InspectedSource::Available(_) => {}
        InspectedSource::Missing(reason) | InspectedSource::Outside(reason) => {
            return Ok(Some(reason));
        }
    }
    Ok(same_entry(&resource.source, target)?
        .then(|| "target aliases the source entry through its parent directory".to_string()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::infra::exec::MockExecutor;
    use std::sync::Arc;

    #[test]
    fn current_state_propagates_read_link_io_and_permission_errors() {
        let fixture = tempfile::tempdir_in(".").unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        std::fs::write(&source, "content").unwrap();
        std::os::unix::fs::symlink(&source, &target).unwrap();

        let resource = SymlinkResource::new(source, target.clone(), Arc::new(MockExecutor::new()));
        let error = current_state_with(&resource, &target, |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "simulated read_link denial",
            ))
        })
        .unwrap_err();
        let detail = format!("{error:#}");
        assert!(detail.contains("reading symlink"), "{detail}");
        assert!(detail.contains("simulated read_link denial"), "{detail}");
    }
}
