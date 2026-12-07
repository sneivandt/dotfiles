use super::*;
use crate::infra::exec::{ExecError, ExecResult, MockExecutor};

fn make_script_resource(name: &str, path: &Path, executor: Arc<dyn Executor>) -> ScriptResource {
    ScriptResource::new(
        name.to_string(),
        path.to_path_buf(),
        path.parent()
            .unwrap_or_else(|| Path::new("/"))
            .to_path_buf(),
        executor,
    )
}

#[test]
fn missing_script_is_invalid_and_never_invoked_by_any_mode() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let resource = make_script_resource(
        "Managed workspace setup",
        &dir.path().join("missing.ps1"),
        Arc::new(MockExecutor::new()),
    );
    assert_eq!(resource.description(), "Managed workspace setup");
    let state = resource.current_state().unwrap();
    assert!(matches!(state, ResourceState::Invalid { .. }));
    for mode in [ScriptMode::Apply, ScriptMode::DryRun, ScriptMode::Remove] {
        let error = resource.execute(mode).unwrap_err();
        assert!(error.to_string().contains("script not found"), "{mode:?}");
    }
}

#[test]
fn ensure_script_path_within_rejects_escaped_paths_and_accepts_inside_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("overlay");
    let outside = dir.path().join("outside.sh");
    let inside = root.join("sub/ok.sh");
    std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
    std::fs::write(&outside, "#!/bin/sh\n").unwrap();
    std::fs::write(&inside, "#!/bin/sh\n").unwrap();

    ensure_script_path_within(&root, &inside).unwrap();
    let err = ensure_script_path_within(&root, &outside).unwrap_err();
    assert!(err.to_string().contains("escapes overlay root"), "{err:#}");

    let escaped = ScriptResource::new(
        "escaped".into(),
        outside,
        root,
        Arc::new(MockExecutor::new()),
    );
    let state_err = escaped.current_state().unwrap_err();
    assert!(
        state_err.to_string().contains("escapes overlay root"),
        "{state_err:#}"
    );
    let exec_err = escaped.execute(ScriptMode::Apply).unwrap_err();
    assert!(
        exec_err.to_string().contains("escapes overlay root"),
        "{exec_err:#}"
    );
}

#[test]
fn script_inspection_failures_are_not_reported_as_missing() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let resource = make_script_resource(
        "test",
        &dir.path().join("invalid\0script.sh"),
        Arc::new(MockExecutor::new()),
    );
    let state_error = resource.current_state().unwrap_err();
    assert!(format!("{state_error:#}").contains("inspect script path"));
    for mode in [ScriptMode::Apply, ScriptMode::DryRun, ScriptMode::Remove] {
        let error = resource.execute(mode).unwrap_err();
        assert!(
            error.to_string().contains("inspect script path"),
            "{mode:?}: {error:#}"
        );
    }
}

#[cfg(unix)]
#[test]
fn interpreter_preserves_non_utf8_script_path_arguments() {
    use std::os::unix::ffi::OsStringExt as _;

    let path = PathBuf::from(std::ffi::OsString::from_vec(b"script-\xff.sh".to_vec()));
    let resource = make_script_resource("test", &path, Arc::new(MockExecutor::new()));
    for flag in [None, Some("--check"), Some("--dryrun"), Some("--remove")] {
        let command = resource.command(flag).unwrap();
        let mut expected = vec![path.as_os_str().to_os_string()];
        expected.extend(flag.map(std::ffi::OsString::from));
        assert_eq!(command.arguments(), expected, "{flag:?}");
    }
}

#[test]
fn interpreter_uses_sh_for_shell_scripts() {
    let mock = Arc::new(MockExecutor::new());
    let resource = make_script_resource("test", Path::new("/scripts/test.sh"), mock);
    for flag in [None, Some("--check"), Some("--dryrun"), Some("--remove")] {
        let command = resource.command(flag).unwrap();
        let mut args = vec!["/scripts/test.sh"];
        args.extend(flag);
        assert_eq!(command.program(), "sh", "{flag:?}");
        assert_eq!(command.arguments(), args, "{flag:?}");
        assert_eq!(
            command.working_dir(),
            Some(Path::new("/scripts")),
            "{flag:?}"
        );
        assert!(command.is_checked(), "{flag:?}");
    }
}

#[test]
#[cfg(windows)]
fn interpreter_uses_powershell_for_ps1_scripts() {
    // Mock executor does not find pwsh on PATH, so falls back to powershell
    let mut mock = MockExecutor::new();
    mock.expect_which()
        .once()
        .withf(|p: &str| p == "pwsh")
        .returning(|_| false);
    mock.expect_which()
        .once()
        .withf(|p: &str| p == "powershell")
        .returning(|_| true);
    let mock = Arc::new(mock);
    let resource = make_script_resource("test", Path::new("/scripts/test.ps1"), mock);
    let command = resource.command(None).unwrap();
    assert_eq!(command.program(), "powershell");
    assert_eq!(
        command.arguments(),
        [
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            "/scripts/test.ps1"
        ]
    );
    assert!(command.is_checked());
    assert_eq!(command.working_dir(), Some(Path::new("/scripts")));
}

#[test]
#[cfg(not(windows))]
fn interpreter_requires_pwsh_for_ps1_scripts_off_windows() {
    let mut mock = MockExecutor::new();
    mock.expect_which()
        .once()
        .withf(|p: &str| p == "pwsh")
        .returning(|_| false);
    let mock = Arc::new(mock);
    let resource = make_script_resource("test", Path::new("/scripts/test.ps1"), mock);
    let err = resource
        .command(None)
        .expect_err("missing pwsh should fail off Windows");
    assert!(
        err.to_string()
            .contains("PowerShell scripts require 'pwsh'")
    );
}

#[test]
fn interpreter_prefers_pwsh_for_ps1_scripts_when_available() {
    let mut mock = MockExecutor::new();
    mock.expect_which()
        .times(4)
        .withf(|p: &str| p == "pwsh")
        .returning(|_| true);
    let mock = Arc::new(mock);
    let resource = make_script_resource("test", Path::new("/scripts/test.ps1"), mock);
    for flag in [None, Some("--check"), Some("--dryrun"), Some("--remove")] {
        let command = resource.command(flag).unwrap();
        let mut expected = vec![
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            "/scripts/test.ps1",
        ];
        expected.extend(flag);
        assert_eq!(command.program(), "pwsh");
        assert_eq!(command.arguments(), expected, "{flag:?}");
        assert_eq!(command.working_dir(), Some(Path::new("/scripts")));
        assert!(command.is_checked());
    }
}

#[test]
fn interpreter_recognizes_powershell_extensions_without_case_sensitivity() {
    for filename in ["setup.PS1", "setup.Ps1", "setup.pS1"] {
        let mut mock = MockExecutor::new();
        mock.expect_which()
            .times(4)
            .withf(|program| program == "pwsh")
            .return_const(true);
        let resource = make_script_resource("test", Path::new(filename), Arc::new(mock));
        for flag in [None, Some("--check"), Some("--dryrun"), Some("--remove")] {
            let command = resource.command(flag).unwrap();
            let mut expected = vec![
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                filename,
            ];
            expected.extend(flag);
            assert_eq!(command.program(), "pwsh", "{filename} {flag:?}");
            assert_eq!(command.arguments(), expected, "{filename} {flag:?}");
            assert!(command.is_checked());
        }
    }
}

#[test]
fn from_entry_resolves_path() {
    let mock = Arc::new(MockExecutor::new());
    let entry = crate::domains::overlay::config::scripts::ScriptEntry {
        name: "Setup database".to_string(),
        path: "scripts/setup-db.ps1".to_string(),
        description: None,
        check_remove: false,
    };
    let resource = ScriptResource::from_entry(&entry, Path::new("/overlay"), mock)
        .expect("relative script path should create resource");
    assert_eq!(
        resource.script_path,
        PathBuf::from("/overlay/scripts/setup-db.ps1")
    );
    assert_eq!(resource.working_dir, PathBuf::from("/overlay"));
}

#[test]
fn from_entry_rejects_script_path_traversal() {
    let mock = Arc::new(MockExecutor::new());
    let entry = crate::domains::overlay::config::scripts::ScriptEntry {
        name: "Setup database".to_string(),
        path: "../setup-db.ps1".to_string(),
        description: None,
        check_remove: false,
    };
    let err = ScriptResource::from_entry(&entry, Path::new("/overlay"), mock)
        .expect_err("path traversal should be rejected");
    assert!(err.to_string().contains("must not contain '..'"));
}

#[test]
fn current_state_maps_only_documented_check_statuses() {
    for (result, expected) in [
        (ExecResult::success(""), ResourceState::Correct),
        (ExecResult::failure("", "", Some(1)), ResourceState::Missing),
        (
            ExecResult::failure("", " syntax error \n", Some(2)),
            ResourceState::Unknown {
                reason: "script check failed for test (exit 2): syntax error".to_string(),
            },
        ),
        (
            ExecResult::failure(" partial output \n", " interrupted \n", None),
            ResourceState::Unknown {
                reason: "script check failed for test (terminated by signal): stdout: partial output; stderr: interrupted".to_string(),
            },
        ),
        (
            ExecResult::failure("", "", Some(3)),
            ResourceState::Unknown {
                reason: "script check failed for test (exit 3): no output".to_string(),
            },
        ),
    ] {
        let dir = tempfile::tempdir_in(".").unwrap();
        let script_path = dir.path().join("test.sh");
        std::fs::write(&script_path, "#!/bin/sh\n").unwrap();
        let expected_path = script_path.clone();
        let expected_root = dir.path().to_path_buf();
        let mut mock = MockExecutor::new();
        mock.expect_execute()
            .once()
            .withf(move |spec| {
                spec.program() == "sh"
                    && spec.arguments() == [expected_path.as_os_str(), std::ffi::OsStr::new("--check")]
                    && spec.working_dir() == Some(expected_root.as_path())
                    && !spec.is_checked()
            })
            .return_once(|_| Ok(result));
        let resource = make_script_resource("test", &script_path, Arc::new(mock));

        assert_eq!(resource.current_state().unwrap(), expected);
    }
}

#[test]
fn execution_modes_propagate_checked_failures_with_context() {
    for (mode, flag, context) in [
        (ScriptMode::Apply, None, "running script: test"),
        (ScriptMode::DryRun, Some("--dryrun"), "dry-run script: test"),
        (
            ScriptMode::Remove,
            Some("--remove"),
            "removing script: test",
        ),
    ] {
        let dir = tempfile::tempdir_in(".").unwrap();
        let script_path = dir.path().join("test.sh");
        std::fs::write(&script_path, "#!/bin/sh\n").unwrap();
        let mut expected_args = vec![script_path.as_os_str().to_os_string()];
        expected_args.extend(flag.map(std::ffi::OsString::from));
        let expected_root = dir.path().to_path_buf();
        let mut mock = MockExecutor::new();
        mock.expect_execute()
            .once()
            .withf(move |spec| {
                spec.program() == "sh"
                    && spec.arguments() == expected_args
                    && spec.working_dir() == Some(expected_root.as_path())
                    && spec.is_checked()
            })
            .returning(|_| {
                Err(ExecError::non_zero(
                    "sh test.sh",
                    ExecResult::failure("", "fixture failure", Some(2)),
                ))
            });
        let resource = make_script_resource("test", &script_path, Arc::new(mock));

        let error = resource.execute(mode).unwrap_err();
        assert!(error.to_string().contains(context), "{mode:?}: {error:#}");
        assert!(
            format!("{error:#}").contains("fixture failure"),
            "{error:#}"
        );
    }
}
