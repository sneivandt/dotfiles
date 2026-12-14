use anyhow::Context as _;
use std::path::{Path, PathBuf};

use super::{SymlinkAction, SymlinkPlan, SymlinkResource};
use crate::domains::files::config::symlinks::InspectedSource;
use crate::engine::{PlannedState, ResourceResult};
use crate::infra::fs::{link_points_to_source, paths_equal, same_entry};

pub(super) fn discover_state(
    resource: &SymlinkResource,
    target: &Path,
) -> ResourceResult<PlannedState<SymlinkPlan>> {
    discover_state_with(resource, target, |path| std::fs::read_link(path))
}

fn discover_state_with(
    resource: &SymlinkResource,
    target: &Path,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<PlannedState<SymlinkPlan>> {
    if let Some(reason) = invalid_source_reason(resource, target)? {
        return Ok(PlannedState::Invalid { reason });
    }

    let Some(meta) = crate::infra::fs::symlink_metadata_optional(target, "stat target")? else {
        return Ok(PlannedState::Missing(SymlinkPlan {
            target: target.to_path_buf(),
            action: SymlinkAction::Create,
        }));
    };

    if let Some(existing) = read_link_if_link_like(target, &meta, read_link)? {
        if link_points_to_source(target, &existing, &resource.source)? {
            Ok(PlannedState::Correct)
        } else if let Some(legacy) = resource.legacy_link(target, &existing)? {
            Ok(PlannedState::Incorrect {
                current: format!("historical managed link to {}", existing.display()),
                plan: SymlinkPlan {
                    target: target.to_path_buf(),
                    action: SymlinkAction::MigrateLegacy {
                        legacy_source: legacy.to_path_buf(),
                    },
                },
            })
        } else {
            Ok(PlannedState::Invalid {
                reason: format!(
                    "target already points to {}; move it aside before installing the link",
                    existing.display()
                ),
            })
        }
    } else if paths_equal(target, &resource.source)? {
        Ok(PlannedState::Invalid {
            reason: "target resolves to the source instead of a separate managed link".to_string(),
        })
    } else {
        Ok(PlannedState::Invalid {
            reason: "target already exists; move it aside before installing the link".to_string(),
        })
    }
}

#[cfg(not(windows))]
fn read_link_if_link_like_unix(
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

#[cfg(any(windows, test))]
fn read_link_if_link_like_attrs(
    target: &Path,
    is_symlink: bool,
    file_attributes: u32,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<Option<PathBuf>> {
    if is_symlink {
        return Ok(Some(read_link(target).with_context(|| {
            format!("reading symlink {}", target.display())
        })?));
    }
    if file_attributes & 0x400 == 0 {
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
fn read_link_if_link_like_windows(
    target: &Path,
    meta: &std::fs::Metadata,
    read_link: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> ResourceResult<Option<PathBuf>> {
    use std::os::windows::fs::MetadataExt as _;

    read_link_if_link_like_attrs(
        target,
        meta.file_type().is_symlink(),
        meta.file_attributes(),
        read_link,
    )
}

pub(super) fn read_link_target(
    target: &Path,
    meta: &std::fs::Metadata,
) -> ResourceResult<Option<PathBuf>> {
    read_link_if_link_like(target, meta, |path| std::fs::read_link(path))
}

#[cfg(not(windows))]
use read_link_if_link_like_unix as read_link_if_link_like;
#[cfg(windows)]
use read_link_if_link_like_windows as read_link_if_link_like;

#[cfg(any(windows, test))]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_non_link_reparse_error_distinguishes_reparse_errors_from_access_failures() {
        for error in [
            std::io::Error::from(std::io::ErrorKind::InvalidInput),
            std::io::Error::from(std::io::ErrorKind::Unsupported),
            std::io::Error::from_raw_os_error(4390),
            std::io::Error::from_raw_os_error(4392),
            std::io::Error::from_raw_os_error(4393),
        ] {
            assert!(is_non_link_reparse_error(&error), "{error:?}");
        }
        for error in [
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            std::io::Error::from(std::io::ErrorKind::NotFound),
            std::io::Error::from_raw_os_error(5),
        ] {
            assert!(!is_non_link_reparse_error(&error), "{error:?}");
        }
    }

    #[test]
    fn read_link_if_link_like_attrs_handles_regular_symlink_and_reparse_points() {
        let target = Path::new("entry");
        // Regular file (non-symlink, no FILE_ATTRIBUTE_REPARSE_POINT bit): must not call read_link.
        assert_eq!(
            read_link_if_link_like_attrs(target, false, 0x20, |_| {
                panic!("regular file must not invoke read_link")
            })
            .unwrap(),
            None
        );

        // Symlink propagates even InvalidInput instead of treating it as a non-link reparse point.
        assert_eq!(
            read_link_if_link_like_attrs(target, true, 0x420, |_| Ok(PathBuf::from("dest")))
                .unwrap(),
            Some(PathBuf::from("dest"))
        );
        let sym_err = read_link_if_link_like_attrs(target, true, 0x420, |_| {
            Err(std::io::Error::from(std::io::ErrorKind::InvalidInput))
        })
        .unwrap_err();
        assert!(
            format!("{sym_err:#}").contains("reading symlink"),
            "{sym_err:#}"
        );

        // Non-symlink reparse point (0x400 bit set, is_symlink=false).
        assert_eq!(
            read_link_if_link_like_attrs(target, false, 0x400, |_| Ok(PathBuf::from("reparse")))
                .unwrap(),
            Some(PathBuf::from("reparse"))
        );
        assert_eq!(
            read_link_if_link_like_attrs(target, false, 0x400, |_| {
                Err(std::io::Error::from(std::io::ErrorKind::InvalidInput))
            })
            .unwrap(),
            None
        );
        let reparse_err = read_link_if_link_like_attrs(target, false, 0x400, |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "simulated denial",
            ))
        })
        .unwrap_err();
        assert!(
            format!("{reparse_err:#}").contains("reading link target"),
            "{reparse_err:#}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn current_state_propagates_read_link_io_and_permission_errors() {
        use crate::infra::exec::MockExecutor;
        use std::sync::Arc;

        let fixture = tempfile::tempdir_in(".").unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        std::fs::write(&source, "content").unwrap();
        std::os::unix::fs::symlink(&source, &target).unwrap();

        let resource = SymlinkResource::new(source, target.clone(), Arc::new(MockExecutor::new()));
        let error = discover_state_with(&resource, &target, |_| {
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

    #[cfg(windows)]
    #[test]
    fn read_link_if_link_like_windows_handles_files_symlinks_and_junctions() {
        use crate::infra::exec::ProcessExecutor;

        let fixture = tempfile::tempdir().unwrap();
        let regular = fixture.path().join("regular.txt");
        std::fs::write(&regular, "plain").unwrap();
        let regular_meta = regular.symlink_metadata().unwrap();
        assert_eq!(
            read_link_if_link_like_windows(&regular, &regular_meta, |_| {
                panic!("regular file must not invoke read_link")
            })
            .unwrap(),
            None
        );

        let symlink = fixture.path().join("symlink.txt");
        crate::infra::fs::create_native_symlink(&regular, &symlink, false).unwrap();
        let symlink_meta = symlink.symlink_metadata().unwrap();
        assert_eq!(
            read_link_if_link_like_windows(&symlink, &symlink_meta, |_| Ok(regular.clone()))
                .unwrap(),
            Some(regular)
        );
        let sym_err = read_link_if_link_like_windows(&symlink, &symlink_meta, |_| {
            Err(std::io::Error::from(std::io::ErrorKind::InvalidInput))
        })
        .unwrap_err();
        assert!(
            format!("{sym_err:#}").contains("reading symlink"),
            "{sym_err:#}"
        );

        let target_dir = fixture.path().join("target-dir");
        std::fs::create_dir(&target_dir).unwrap();
        let junction = fixture.path().join("junction-dir");
        super::super::platform::create_junction(&target_dir, &junction, &ProcessExecutor::system())
            .unwrap();
        let junction_meta = junction.symlink_metadata().unwrap();
        assert_eq!(
            read_link_if_link_like_windows(&junction, &junction_meta, |_| Ok(target_dir.clone()))
                .unwrap(),
            Some(target_dir)
        );
    }
}
