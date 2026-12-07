use super::*;
use crate::infra::exec::{ExecError, ExecResult, MockExecutor};

#[cfg(target_os = "linux")]
#[test]
fn an_orphaned_managed_insiders_shim_yields_to_stable_code() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let home = root.join("home");
    let shim = root.join("symlinks/local/bin/code-insiders");
    let installed = home.join(".local/bin/code-insiders");
    let stable = home.join(".local/bin/code");
    let backing = root.join("missing-package-binary");
    std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::write(&shim, "managed shim").unwrap();
    for materialized in [false, true] {
        if materialized {
            std::fs::remove_file(&installed).unwrap();
            std::fs::copy(&shim, &installed).unwrap();
        } else {
            std::os::unix::fs::symlink(&shim, &installed).unwrap();
        }
        let mut executor = MockExecutor::new();
        executor.expect_which().return_const(true);
        for (command, path) in [("code-insiders", &installed), ("code", &stable)] {
            let path = path.clone();
            executor
                .expect_which_path()
                .with(exec::mock::eq(command))
                .once()
                .return_once(move |_| Ok(path));
        }
        let chosen = find_code_command(&executor, |path| {
            insiders_unavailable(path, root, &home, || std::fs::metadata(&backing))
        })
        .unwrap();
        assert_eq!(chosen.as_deref(), stable.to_str());
    }
    std::fs::write(&installed, "custom launcher").unwrap();
    assert!(!managed_insiders_unavailable(&installed, root, &home).unwrap());
    assert!(
        !insiders_unavailable(&installed, root, &home, || panic!(
            "custom launchers do not require the packaged binary"
        ))
        .unwrap()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn installed_insiders_with_a_nonexecutable_backing_does_not_redirect_extensions() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let home = root.join("home");
    let shim = root.join("symlinks/local/bin/code-insiders");
    let installed = home.join(".local/bin/code-insiders");
    let backing = root.join("insiders-binary");
    std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::write(
        &shim,
        include_bytes!("../../../../../../symlinks/local/bin/code-insiders"),
    )
    .unwrap();
    std::fs::copy(&shim, &installed).unwrap();
    std::fs::write(&backing, "installed").unwrap();
    for (mode, denied) in [(0o700, true), (0o600, false), (0o700, false)] {
        std::fs::set_permissions(&backing, std::fs::Permissions::from_mode(mode)).unwrap();
        let mut executor = MockExecutor::new();
        executor
            .expect_which()
            .with(exec::mock::eq("code-insiders"))
            .once()
            .return_const(true);
        let resolved = installed.clone();
        executor
            .expect_which_path()
            .with(exec::mock::eq("code-insiders"))
            .once()
            .return_once(move |_| Ok(resolved));
        let chosen = find_code_command(&executor, |path| {
            insiders_unavailable(path, root, &home, || {
                if denied {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                } else {
                    std::fs::metadata(&backing)
                }
            })
        });
        if denied {
            let error = chosen.unwrap_err();
            assert_eq!(
                error.downcast_ref::<std::io::Error>().unwrap().kind(),
                std::io::ErrorKind::PermissionDenied
            );
        } else if mode == 0o700 {
            assert_eq!(chosen.unwrap().as_deref(), installed.to_str());
        } else {
            assert!(
                chosen
                    .unwrap_err()
                    .to_string()
                    .contains("/usr/bin/code-insiders")
            );
        }
    }
}

fn expect_code_command(
    mock: &mut MockExecutor,
    args: &'static [&'static str],
    result: std::result::Result<ExecResult, ExecError>,
) {
    #[cfg(target_os = "windows")]
    {
        let command_line = format!("\"code {}\"", args.join(" "));
        mock.expect_execute()
            .once()
            .withf(move |spec| {
                spec.windows_command_line() == Some(command_line.as_str())
                    && !spec.is_checked()
                    && spec.working_dir().is_none()
            })
            .return_once(|_| result);
    }

    #[cfg(not(target_os = "windows"))]
    mock.expect_execute()
        .once()
        .withf(move |spec| {
            spec.program() == "code"
                && spec.arguments() == args
                && !spec.is_checked()
                && spec.working_dir().is_none()
        })
        .return_once(|_| result);
}

fn expect_list_extensions(mock: &mut MockExecutor, result: ExecResult) {
    expect_code_command(mock, &["--list-extensions"], Ok(result));
}

fn expect_install_extension(mock: &mut MockExecutor, result: ExecResult) {
    expect_code_command(
        mock,
        &["--install-extension", "ms-python.python", "--force"],
        Ok(result),
    );
}

#[test]
fn find_code_command_prefers_platform_specific_insiders_launcher() {
    let mut mock = MockExecutor::new();
    let expected = std::path::PathBuf::from(CODE_COMMANDS[0]);
    mock.expect_which()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[0]))
        .return_const(true);
    mock.expect_which_path()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[0]))
        .return_once({
            let expected = expected.clone();
            |_| Ok(expected)
        });

    assert_eq!(
        find_code_command(&mock, |_| Ok(false)).unwrap().as_deref(),
        expected.to_str(),
        "the platform-specific Code Insiders launcher should be preferred"
    );
}

#[test]
fn find_code_command_falls_back_to_platform_specific_stable_launcher() {
    let mut sequence = exec::mock::Sequence::new();
    let mut mock = MockExecutor::new();
    let expected = std::path::PathBuf::from(CODE_COMMANDS[1]);
    mock.expect_which()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[0]))
        .in_sequence(&mut sequence)
        .return_const(false);
    mock.expect_which()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[1]))
        .in_sequence(&mut sequence)
        .return_const(true);
    mock.expect_which_path()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[1]))
        .in_sequence(&mut sequence)
        .return_once({
            let expected = expected.clone();
            |_| Ok(expected)
        });

    assert_eq!(
        find_code_command(&mock, |_| Ok(false)).unwrap().as_deref(),
        expected.to_str(),
        "the platform-specific stable launcher should be used as fallback"
    );
}

#[test]
fn launcher_resolution_errors_do_not_fall_back_to_another_installation() {
    let mut mock = MockExecutor::new();
    mock.expect_which()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[0]))
        .return_const(true);
    mock.expect_which_path()
        .once()
        .with(exec::mock::eq(CODE_COMMANDS[0]))
        .returning(|_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "launcher inaccessible",
            )
            .into())
        });
    let error = find_code_command(&mock, |_| Ok(false)).unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied,
    );
}

#[test]
fn apply_failure_preserves_cli_diagnostics() {
    let mut mock = MockExecutor::new();
    expect_install_extension(
        &mut mock,
        ExecResult::failure(
            "Installing extensions...",
            "Signature verification failed",
            Some(1),
        ),
    );
    let error = request_install("code", "ms-python.python", &mock).unwrap_err();
    assert_eq!(
        error.to_string(),
        "code failed to install ms-python.python (exit 1); stdout: Installing extensions...; stderr: Signature verification failed"
    );
}

#[test]
fn apply_success_and_empty_failure_output_are_distinguished() {
    for (result, expected) in [
        (ExecResult::success("installed"), None),
        (
            ExecResult::failure(" \n", "\n ", None),
            Some(
                "code failed to install ms-python.python (exit unknown); stdout: <empty>; stderr: <empty>",
            ),
        ),
    ] {
        let mut mock = MockExecutor::new();
        expect_install_extension(&mut mock, result);
        let error = request_install("code", "ms-python.python", &mock)
            .err()
            .map(|e| e.to_string());
        assert_eq!(error.as_deref(), expected);
    }
}

#[test]
fn spawn_failure_is_not_reported_as_an_extension_skip_or_empty_inventory() {
    for install in [false, true] {
        let mut mock = MockExecutor::new();
        let args: &'static [&'static str] = if install {
            &["--install-extension", "ms-python.python", "--force"]
        } else {
            &["--list-extensions"]
        };
        expect_code_command(
            &mut mock,
            args,
            Err(ExecError::spawn(
                "code",
                std::io::Error::other("launcher unavailable"),
            )),
        );
        let error = if install {
            request_install("code", "ms-python.python", &mock)
                .unwrap_err()
                .to_string()
        } else {
            get_installed_extensions("code", &mock)
                .unwrap_err()
                .to_string()
        };
        assert!(error.contains("launcher unavailable"), "{error}");
    }
}

// ------------------------------------------------------------------
// get_installed_extensions
// ------------------------------------------------------------------

#[test]
fn get_installed_extensions_parses_and_lowercases() {
    let mut mock = MockExecutor::new();
    expect_list_extensions(
        &mut mock,
        ExecResult::success(
            " GitHub.Copilot \r\n\nms-python.python\nRust-lang.Rust-analyzer\nGITHUB.COPILOT\n \t\n",
        ),
    );
    let installed = get_installed_extensions("code", &mock).unwrap();
    assert_eq!(
        installed,
        HashSet::from([
            "github.copilot".to_string(),
            "ms-python.python".to_string(),
            "rust-lang.rust-analyzer".to_string(),
        ])
    );
}

#[test]
fn get_installed_extensions_returns_error_when_command_fails() {
    let mut mock = MockExecutor::new();
    expect_list_extensions(
        &mut mock,
        ExecResult::failure("partial.extension", " inventory failed \n", Some(2)),
    );
    let error = get_installed_extensions("code", &mock)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("exit Some(2)") && error.contains("inventory failed"),
        "{error}"
    );
}
