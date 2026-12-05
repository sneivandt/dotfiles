//! Directory comparisons during a preview, before a missing suffix is created.

use anyhow::Result;
use std::path::{Component, Path, PathBuf};

#[cfg(target_os = "linux")]
mod linux;

pub(crate) struct PlannedDirectory {
    existing: PathBuf,
    missing: PathBuf,
}

/// Only used on empty temporary fixture directories. Never request elevation.
#[cfg(test)]
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "set case sensitivity on the private fixture directory handle"
)]
pub(crate) fn enable_fixture_case_sensitivity(path: &Path) -> Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt as _, io::AsRawHandle as _};
    use windows_sys::Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED, ERROR_PRIVILEGE_NOT_HELD,
        },
        Storage::FileSystem::{
            FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
            FileCaseSensitiveInfo, SetFileInformationByHandle,
        },
    };
    if directory_case_sensitive(path)? {
        return Ok(true);
    }
    let dir = std::fs::File::options()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let info = FILE_CASE_SENSITIVE_INFO { Flags: 1 };
    // SAFETY: the live fixture handle and correctly sized input are valid.
    if unsafe {
        SetFileInformationByHandle(
            dir.as_raw_handle(),
            FileCaseSensitiveInfo,
            (&raw const info).cast(),
            u32::try_from(size_of::<FILE_CASE_SENSITIVE_INFO>())?,
        )
    } != 0
    {
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    match error
        .raw_os_error()
        .and_then(|code| u32::try_from(code).ok())
    {
        Some(
            ERROR_ACCESS_DENIED
            | ERROR_PRIVILEGE_NOT_HELD
            | ERROR_INVALID_FUNCTION
            | ERROR_INVALID_PARAMETER
            | ERROR_NOT_SUPPORTED,
        ) => Ok(false),
        _ => Err(error.into()),
    }
}

impl PlannedDirectory {
    pub(crate) fn resolve(path: &Path) -> Result<Self> {
        let (existing, missing) =
            super::resolve_with_suffix(path, |ancestor| dunce::canonicalize(ancestor))?;
        anyhow::ensure!(
            !missing
                .components()
                .any(|part| part == Component::ParentDir),
            "cannot resolve {}; use a path without unresolved '..' components",
            path.display()
        );
        anyhow::ensure!(
            std::fs::metadata(&existing)?.is_dir(),
            "not a directory: {}",
            existing.display()
        );
        Ok(Self { existing, missing })
    }

    pub(crate) fn same_directory(&self, other: &Self) -> Result<bool> {
        Ok(self.existing == other.existing
            && self.missing.components().count() == other.missing.components().count()
            && self.is_within(other)?)
    }

    /// Check tree separation for copying, not the identity of a declared entry.
    pub(crate) fn trees_overlap(&self, other: &Self) -> Result<bool> {
        #[cfg(target_os = "linux")]
        {
            linux::aliased_trees_overlap(self, other)
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.trees_overlap_non_linux(other)
        }
    }

    #[cfg(any(not(target_os = "linux"), test))]
    fn trees_overlap_non_linux(&self, other: &Self) -> Result<bool> {
        Ok(self.is_within(other)? || other.is_within(self)?)
    }

    #[cfg_attr(
        not(windows),
        expect(
            clippy::unnecessary_wraps,
            reason = "Windows must query the containing directory before comparing missing names"
        )
    )]
    fn is_within(&self, parent: &Self) -> Result<bool> {
        if parent.missing.as_os_str().is_empty() {
            return Ok(self.existing.starts_with(&parent.existing));
        }
        // If one lookup stopped sooner, its first missing entry cannot alias
        // the other's existing entry. Never fold the canonical existing prefix.
        if self.existing != parent.existing {
            return Ok(false);
        }
        if self.missing.starts_with(&parent.missing) {
            return Ok(true);
        }
        #[cfg(windows)]
        {
            self.is_within_windows_alias(parent)
        }
        #[cfg(not(windows))]
        Ok(false)
    }

    #[cfg(any(windows, test))]
    fn is_within_alias_with(
        &self,
        parent: &Self,
        case_sensitive: impl FnOnce(&Path) -> Result<bool>,
        mut alias_eq: impl FnMut(&std::ffi::OsStr, &std::ffi::OsStr) -> Result<bool>,
    ) -> Result<bool> {
        if case_sensitive(&self.existing)? {
            return Ok(false);
        }
        let mut candidate = self.missing.components();
        for part in parent.missing.components() {
            let Some(next) = candidate.next() else {
                return Ok(false);
            };
            if !alias_eq(part.as_os_str(), next.as_os_str())? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    #[cfg(windows)]
    fn is_within_windows_alias(&self, parent: &Self) -> Result<bool> {
        self.is_within_alias_with(parent, directory_case_sensitive, ordinal_alias)
    }
}

#[cfg(any(windows, test))]
const fn is_case_sensitive_dir_flags(flags: u32) -> bool {
    flags & 1 != 0 // FILE_CS_FLAG_CASE_SENSITIVE_DIR
}

#[cfg(any(windows, test))]
fn is_case_sensitivity_unsupported(raw_os_error: Option<i32>) -> bool {
    const ERROR_INVALID_FUNCTION: u32 = 1;
    const ERROR_NOT_SUPPORTED: u32 = 50;
    const ERROR_INVALID_PARAMETER: u32 = 87;
    #[cfg(windows)]
    const _: () = {
        use windows_sys::Win32::Foundation as win;
        assert!(
            ERROR_INVALID_FUNCTION == win::ERROR_INVALID_FUNCTION,
            "ERROR_INVALID_FUNCTION must match Win32 constant"
        );
        assert!(
            ERROR_NOT_SUPPORTED == win::ERROR_NOT_SUPPORTED,
            "ERROR_NOT_SUPPORTED must match Win32 constant"
        );
        assert!(
            ERROR_INVALID_PARAMETER == win::ERROR_INVALID_PARAMETER,
            "ERROR_INVALID_PARAMETER must match Win32 constant"
        );
    };
    matches!(
        raw_os_error.and_then(|code| u32::try_from(code).ok()),
        Some(ERROR_INVALID_FUNCTION | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED)
    )
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "read the enclosing directory's case-sensitivity flag"
)]
fn directory_case_sensitive(path: &Path) -> Result<bool> {
    use anyhow::Context as _;
    use std::os::windows::{fs::OpenOptionsExt as _, io::AsRawHandle as _};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
        FileCaseSensitiveInfo, GetFileInformationByHandleEx,
    };
    let directory = std::fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .with_context(|| format!("opening directory {}", path.display()))?;
    let mut info = FILE_CASE_SENSITIVE_INFO::default();
    // SAFETY: the directory handle is live and info is the expected writable structure.
    let success = unsafe {
        GetFileInformationByHandleEx(
            directory.as_raw_handle(),
            FileCaseSensitiveInfo,
            (&raw mut info).cast(),
            u32::try_from(size_of::<FILE_CASE_SENSITIVE_INFO>())?,
        )
    };
    if success != 0 {
        return Ok(is_case_sensitive_dir_flags(info.Flags));
    }
    let error = std::io::Error::last_os_error();
    if is_case_sensitivity_unsupported(error.raw_os_error()) {
        // Volumes/versions without per-directory case sensitivity.
        return Ok(false);
    }
    Err(error).with_context(|| format!("checking case sensitivity of {}", path.display()))
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 ordinal comparison for not-yet-created path components"
)]
fn ordinal_alias(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> Result<bool> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
    let a: Vec<_> = a.encode_wide().collect();
    let b: Vec<_> = b.encode_wide().collect();
    // SAFETY: both buffers are live for their specified lengths.
    let result = unsafe {
        CompareStringOrdinal(
            a.as_ptr(),
            i32::try_from(a.len())?,
            b.as_ptr(),
            i32::try_from(b.len())?,
            1,
        )
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(result == CSTR_EQUAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_identity_requires_the_same_prefix_and_entire_missing_suffix() {
        let fixture = tempfile::tempdir().unwrap();
        let left = fixture.path().join("left");
        let right = fixture.path().join("right");
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();

        let planned = PlannedDirectory::resolve(&left.join("next")).unwrap();
        for (candidate, same) in [
            (left.join("./next"), true),
            (left.join("next/child"), false),
            (left.join("another"), false),
            (right.join("next"), false),
        ] {
            let other = PlannedDirectory::resolve(&candidate).unwrap();
            assert_eq!(
                planned.same_directory(&other).unwrap(),
                same,
                "{candidate:?}"
            );
            assert_eq!(
                other.same_directory(&planned).unwrap(),
                same,
                "{candidate:?}"
            );
        }
    }

    #[test]
    fn missing_descendants_stay_within_their_own_existing_prefix() {
        let fixture = tempfile::tempdir().unwrap();
        let left = fixture.path().join("left");
        let right = fixture.path().join("right");
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();

        let parent = PlannedDirectory::resolve(&left.join("next")).unwrap();
        let child = PlannedDirectory::resolve(&left.join("next/item")).unwrap();
        let different_parent = PlannedDirectory::resolve(&right.join("next")).unwrap();
        assert!(child.is_within(&parent).unwrap());
        assert!(!parent.is_within(&child).unwrap());
        assert!(!child.is_within(&different_parent).unwrap());
        assert!(parent.trees_overlap(&child).unwrap());
        assert!(child.trees_overlap(&parent).unwrap());
        assert!(!child.trees_overlap(&different_parent).unwrap());

        assert!(parent.trees_overlap_non_linux(&child).unwrap());
        assert!(child.trees_overlap_non_linux(&parent).unwrap());
        assert!(!child.trees_overlap_non_linux(&different_parent).unwrap());
    }

    #[test]
    fn is_within_alias_with_respects_case_sensitivity_length_and_component_matching() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let parent = PlannedDirectory::resolve(&root.join("Next/Sub")).unwrap();
        let child = PlannedDirectory::resolve(&root.join("next/sub/leaf")).unwrap();
        let shorter = PlannedDirectory::resolve(&root.join("next")).unwrap();
        let sibling = PlannedDirectory::resolve(&root.join("next/other/leaf")).unwrap();

        let eq_ascii = |a: &std::ffi::OsStr, b: &std::ffi::OsStr| -> Result<bool> {
            Ok(a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy()))
        };

        // Case-sensitive directory stops immediately without comparing components.
        assert!(
            !child
                .is_within_alias_with(
                    &parent,
                    |_| Ok(true),
                    |_, _| { panic!("case-sensitive directory must not compare aliases") }
                )
                .unwrap()
        );
        // Case-sensitivity probe error propagates.
        assert!(
            child
                .is_within_alias_with(&parent, |_| anyhow::bail!("probe failed"), eq_ascii)
                .is_err()
        );
        // Case-insensitive directory matches descendant aliases.
        assert!(
            child
                .is_within_alias_with(&parent, |_| Ok(false), eq_ascii)
                .unwrap()
        );
        // Shorter candidate cannot be within a deeper parent.
        assert!(
            !shorter
                .is_within_alias_with(&parent, |_| Ok(false), eq_ascii)
                .unwrap()
        );
        // Non-matching component returns false.
        assert!(
            !sibling
                .is_within_alias_with(&parent, |_| Ok(false), eq_ascii)
                .unwrap()
        );
        // Alias comparator error propagates.
        assert!(
            child
                .is_within_alias_with(&parent, |_| Ok(false), |_, _| anyhow::bail!("cmp failed"))
                .is_err()
        );
    }

    #[test]
    fn case_sensitive_dir_flags_and_unsupported_errors_are_classified() {
        assert!(!is_case_sensitive_dir_flags(0));
        assert!(!is_case_sensitive_dir_flags(2));
        assert!(is_case_sensitive_dir_flags(1));
        assert!(is_case_sensitive_dir_flags(3));

        assert!(is_case_sensitivity_unsupported(Some(1)));
        assert!(is_case_sensitivity_unsupported(Some(50)));
        assert!(is_case_sensitivity_unsupported(Some(87)));
        assert!(!is_case_sensitivity_unsupported(Some(5)));
        assert!(!is_case_sensitivity_unsupported(Some(-1)));
        assert!(!is_case_sensitivity_unsupported(None));
    }
}
