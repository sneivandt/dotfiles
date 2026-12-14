use super::super::symlink::*;
use crate::engine::{IntrinsicState, RemovableResource, Resource, ResourceChange, ResourceState};
use crate::infra::exec::{Executor, ProcessExecutor};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod apply;
#[cfg(unix)]
mod planning;
mod removal;

fn system_executor() -> Arc<dyn Executor> {
    Arc::new(ProcessExecutor::system())
}

#[cfg(windows)]
#[test]
fn create_junction_invokes_mklink_with_directory_args() {
    use crate::infra::exec::{ExecResult, MockExecutor};

    let mut mock = MockExecutor::new();
    mock.expect_execute()
            .once()
            .withf(|spec| {
                spec.program() == "cmd"
                    && !spec.is_checked()
                    && spec.working_dir().is_none()
                    && spec.windows_command_line()
                    == Some(r#""mklink /J C:\Users\test\.config\templates C:\repo\symlinks\config\git\templates""#)
            })
            .returning(|_| {
                Ok(ExecResult::success(""))
            });

    create_junction(
        Path::new(r"C:\repo\symlinks\config\git\templates"),
        Path::new(r"C:\Users\test\.config\templates"),
        &mock,
    )
    .unwrap();
}

#[cfg(windows)]
#[test]
fn junction_failure_preserves_both_diagnostic_streams() {
    use crate::infra::exec::{ExecResult, MockExecutor};

    let mut mock = MockExecutor::new();
    mock.expect_execute().once().returning(|spec| {
        assert_eq!(spec.program(), "cmd");
        assert!(!spec.is_checked());
        assert_eq!(spec.working_dir(), None);
        assert_eq!(
            spec.windows_command_line(),
            Some(r#""mklink /J "C:\fixture home\link" "C:\fixture source\directory"""#)
        );
        Ok(ExecResult::failure(
            "partial stdout",
            "access denied",
            Some(1),
        ))
    });
    let error = create_junction(
        Path::new(r"C:\fixture source\directory"),
        Path::new(r"C:\fixture home\link"),
        &mock,
    )
    .unwrap_err();
    let detail = format!("{error:#}");
    for expected in [
        "mklink",
        "fixture home",
        "fixture source",
        "partial stdout; access denied",
    ] {
        assert!(detail.contains(expected), "{detail}");
    }
}

#[cfg(unix)]
#[test]
fn paths_equal_resolves_through_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real_file");
    std::fs::write(&real, "content").unwrap();
    let link = dir.path().join("link_to_file");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    // Should be equal despite different literal paths
    assert!(paths_equal(&real, &link));
}

#[test]
fn paths_equal_handles_nonexistent_paths() {
    // When both paths don't exist and are different, should not be equal
    assert!(!paths_equal(
        Path::new("/nonexistent/path/a"),
        Path::new("/nonexistent/path/b")
    ));
    // When both are the same nonexistent path, should be equal (fast path)
    assert!(paths_equal(
        Path::new("/nonexistent/same"),
        Path::new("/nonexistent/same")
    ));
}

#[test]
fn symlink_resource_description() {
    let resource = SymlinkResource::new(
        PathBuf::from("/source"),
        PathBuf::from("/target"),
        system_executor(),
    );
    assert_eq!(resource.description(), "/target \u{2192} /source");
}

#[test]
fn symlink_resource_description_abbreviates_managed_paths() {
    let resource = SymlinkResource::new(
        PathBuf::from("/repo/symlinks/bashrc"),
        PathBuf::from("/home/user/.bashrc"),
        system_executor(),
    )
    .with_display_roots("/home/user", "/repo");

    assert_eq!(resource.description(), "~/.bashrc \u{2192} symlinks/bashrc");
}

#[test]
fn symlink_resource_invalid_when_source_missing() {
    let temp_dir = tempfile::tempdir().unwrap();
    let resource = SymlinkResource::new(
        temp_dir.path().join("nonexistent"),
        temp_dir.path().join("target"),
        system_executor(),
    );

    let state = resource.current_state().unwrap();
    assert!(matches!(state, ResourceState::Invalid { .. }));
}

#[test]
fn symlink_resource_missing_when_target_not_exists() {
    let temp_dir = tempfile::tempdir().unwrap();
    let source = temp_dir.path().join("source");
    std::fs::write(&source, "test").unwrap();

    let resource = SymlinkResource::new(source, temp_dir.path().join("target"), system_executor());

    let state = resource.current_state().unwrap();
    assert_eq!(state, ResourceState::Missing);
}

#[cfg(unix)]
#[test]
fn symlink_resource_classifies_absolute_relative_wrong_and_dangling_targets() {
    for (existing, absolute, correct) in [
        ("source", true, true),
        ("source", false, true),
        ("other", true, false),
        ("does_not_exist", true, false),
    ] {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("target");
        std::fs::write(&source, "managed content").unwrap();
        std::fs::write(fixture.path().join("other"), "other content").unwrap();
        let existing = if absolute {
            fixture.path().join(existing)
        } else {
            existing.into()
        };
        std::os::unix::fs::symlink(&existing, &target).unwrap();
        assert!(target.symlink_metadata().unwrap().is_symlink());
        if existing.ends_with("does_not_exist") {
            assert!(!existing.exists(), "dangling-link precondition");
        }
        let resource = SymlinkResource::new(source, target, system_executor());
        let state = resource.current_state().unwrap();
        if correct {
            assert_eq!(state, ResourceState::Correct, "{existing:?}");
        } else {
            assert!(
                matches!(state, ResourceState::Invalid { .. }),
                "{existing:?}: {state:?}"
            );
        }
        assert_eq!(resource.pre_apply_warning().unwrap(), None);
    }
}

#[cfg(unix)]
#[test]
fn symlink_resource_does_not_resolve_relative_target_from_process_directory() {
    let temp_dir = tempfile::tempdir().unwrap();
    let source = std::env::current_dir().unwrap().join("Cargo.toml");
    let target = temp_dir.path().join("target");
    std::fs::write(temp_dir.path().join("Cargo.toml"), "unrelated").unwrap();
    std::os::unix::fs::symlink("Cargo.toml", &target).unwrap();

    let resource = SymlinkResource::new(source, target, system_executor());

    assert!(matches!(
        resource.current_state().unwrap(),
        ResourceState::Invalid { .. }
    ));
}

#[test]
fn symlink_resource_rejects_existing_regular_file() {
    let temp_dir = tempfile::tempdir().unwrap();
    let source = temp_dir.path().join("source");
    let target = temp_dir.path().join("target");
    std::fs::write(&source, "content").unwrap();
    std::fs::write(&target, "other content").unwrap(); // regular file, not a symlink

    let resource = SymlinkResource::new(source, target, system_executor());

    let state = resource.current_state().unwrap();
    assert!(matches!(state, ResourceState::Invalid { .. }));
}

#[test]
fn symlink_resource_preserves_source_inspection_errors() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target");
    std::fs::write(&target, "keep existing content").unwrap();
    let resource = SymlinkResource::new(
        root.path().join("invalid\0source"),
        target.clone(),
        system_executor(),
    );
    let error = resource.current_state().unwrap_err();
    assert!(format!("{error:#}").contains("inspect source"));
    assert!(resource.apply().is_err());
    assert_eq!(
        std::fs::read_to_string(target).unwrap(),
        "keep existing content"
    );
}

#[test]
fn symlink_target_inspection_errors_never_trigger_install_or_materialization() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let source = fixture.path().join("source");
    std::fs::write(&source, "managed content").unwrap();
    let resource = SymlinkResource::new(
        source.clone(),
        fixture.path().join("invalid\0target"),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );

    for error in [
        resource.current_state().unwrap_err(),
        resource.apply().unwrap_err(),
        resource.remove().unwrap_err(),
    ] {
        assert!(format!("{error:#}").contains("stat target"), "{error:#}");
    }
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "managed content");
    assert_eq!(std::fs::read_dir(fixture.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn symlink_parent_resolution_preserves_non_missing_errors() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let source = root.join("source");
    let parent = root.join("file");
    std::fs::write(&source, "managed content").unwrap();
    std::fs::write(&parent, "user content").unwrap();
    let resource = SymlinkResource::new(source, parent.join("subdir/target"), system_executor())
        .with_display_roots(root, root);

    let state = resource.current_state().unwrap();
    assert!(
        matches!(&state, ResourceState::Invalid { reason } if reason.contains("resolve target parent")),
        "{state:?}"
    );
    for error in [
        resource.apply().unwrap_err(),
        resource.remove().unwrap_err(),
    ] {
        assert!(
            format!("{error:#}").contains("resolve target parent"),
            "{error:#}"
        );
    }
    assert_eq!(std::fs::read_to_string(&parent).unwrap(), "user content");
}
