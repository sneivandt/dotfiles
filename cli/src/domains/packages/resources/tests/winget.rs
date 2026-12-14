use super::*;
use crate::infra::exec::{ExecError, ExecResult, MockExecutor};

fn assert_install_command(spec: &CommandSpec, scoped: bool) {
    let mut expected = vec![
        "install",
        "--id",
        "Git.Git",
        "--exact",
        "--no-upgrade",
        "--source",
        "winget",
        "--accept-source-agreements",
        "--accept-package-agreements",
        "--disable-interactivity",
    ];
    if scoped {
        expected.extend(["--scope", "user"]);
    }
    assert_eq!(spec.program(), "winget");
    assert_eq!(spec.arguments(), expected);
    assert!(
        !spec.is_checked(),
        "HRESULTs are classified by the provider"
    );
    assert_eq!(spec.working_dir(), None);
}

fn try_install_with_result(result: ExecResult) -> Result<ResourceChange> {
    try_install_with_results([result])
}

fn try_install_with_results(
    results: impl IntoIterator<Item = ExecResult>,
) -> Result<ResourceChange> {
    let mut mock = MockExecutor::new();
    let mut sequence = crate::infra::exec::mock::Sequence::new();
    for (index, result) in results.into_iter().enumerate() {
        mock.expect_execute()
            .once()
            .in_sequence(&mut sequence)
            .return_once(move |spec| {
                assert_install_command(&spec, index == 0);
                Ok(result)
            });
    }
    WingetProvider.install("Git.Git", &mock)
}

fn install_with_result(result: ExecResult) -> ResourceChange {
    try_install_with_result(result).unwrap()
}

#[test]
fn export_inventory_preserves_full_ids_across_sources_and_optional_fields() {
    let json = r#"{
            "Sources": [
                {"Packages": [
                    {"PackageIdentifier": "Microsoft.VisualStudioCode.Insiders", "Version": "1.0"},
                    {"PackageIdentifier": "Git.Git"}
                ], "SourceDetails": {"Name": "winget"}},
                {"Packages": [{"PackageIdentifier": "Git.Git"}]}
            ]
        }"#;
    assert_eq!(
        parse_winget_ids(json).unwrap(),
        HashSet::from([
            "Microsoft.VisualStudioCode.Insiders".into(),
            "Git.Git".into()
        ])
    );
    assert_eq!(
        parse_winget_ids(&format!("\u{feff}{json}")).unwrap(),
        parse_winget_ids(json).unwrap()
    );
    for empty in [r#"{"Sources":[]}"#, r#"{"Sources":[{"Packages":[]}]}"#] {
        assert!(parse_winget_ids(empty).unwrap().is_empty());
    }
}

#[test]
fn export_inventory_rejects_incomplete_or_invalid_inventory() {
    for json in [
        "",
        "not json",
        "{}",
        r#"{"Sources":null}"#,
        r#"{"Sources":[{}]}"#,
        r#"{"Sources":[{"Packages":[{}]}]}"#,
        r#"{"Sources":[{"Packages":[{"PackageIdentifier":""}]}]}"#,
    ] {
        assert!(parse_winget_ids(json).is_err(), "{json}");
    }
}

#[test]
fn winget_inventory_ignores_localized_console_output_and_cleans_export() {
    let output_path = std::sync::Arc::new(std::sync::Mutex::new(None));
    let captured = std::sync::Arc::clone(&output_path);
    let mut mock = MockExecutor::new();
    mock.expect_execute().once().returning(move |spec| {
        mock_inventory(&spec, &["Git.Git"]);
        *captured.lock().unwrap() = Some(std::path::PathBuf::from(&spec.arguments()[2]));
        Ok(ExecResult::success("Имя  ИД  Версия\nЭкспорт завершён"))
    });

    let ids = WingetProvider.query_installed(&mock).unwrap();

    assert_eq!(
        ids,
        InstalledPackages::new(PackageManager::Winget, ["Git.Git".into()].into())
    );
    assert!(
        !output_path
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .parent()
            .unwrap()
            .exists()
    );
}

#[test]
fn winget_export_success_without_output_is_not_empty_inventory() {
    let mut mock = MockExecutor::new();
    mock.expect_execute()
        .once()
        .returning(|_| Ok(ExecResult::success("")));
    let error = WingetProvider.query_installed(&mock).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("reading winget export inventory")
    );
}

#[test]
fn winget_unrecognized_exit_preserves_diagnostics_without_retrying() {
    for (code, status) in [
        (Some(0), "exit 0"),
        (Some(73), "exit 73"),
        (Some(-1), "exit -1, 0xFFFFFFFF"),
        (None, "no exit code"),
    ] {
        for (stdout, stderr, detail) in [
            ("", "", ""),
            (" No package found \n", "", ": No package found"),
            (
                " Installer output \n",
                " Access denied \n",
                ": Installer output\nAccess denied",
            ),
        ] {
            let error = try_install_with_result(ExecResult::failure(stdout, stderr, code))
                .expect_err("unrecognized winget exit must return an error");
            assert_eq!(
                error.to_string(),
                format!("winget install failed ({status}){detail}"),
                "exit={code:?}, stderr={stderr:?}",
            );
        }
    }
}

#[test]
fn winget_exit_code_constants_are_negative_hresults() {
    assert_eq!(
        classify_install(Some(-1_978_335_216)),
        InstallVerdict::RetryWithoutScope
    );
    assert_eq!(
        classify_install(Some(-1_978_335_207)),
        InstallVerdict::Refused(
            "requires administrator; re-run `dotfiles update --only packages` from an elevated shell"
        )
    );
    assert_eq!(
        classify_install(Some(-1_978_334_964)),
        InstallVerdict::Refused("installer elevation was declined")
    );
    assert_eq!(
        classify_install(Some(-1_978_334_961)),
        InstallVerdict::Refused("blocked by system policy")
    );
    assert_eq!(
        classify_install(Some(-1_978_335_135)),
        InstallVerdict::AlreadyInstalled
    );
    assert_eq!(
        classify_install(Some(-1_978_335_189)),
        InstallVerdict::AlreadyInstalled
    );
    assert_eq!(
        classify_install(Some(-1_978_334_963)),
        InstallVerdict::AlreadyInstalled
    );
    assert_eq!(
        classify_install(Some(-1_978_334_967)),
        InstallVerdict::PendingReboot
    );
}

#[test]
fn winget_install_prefers_user_scope() {
    assert_eq!(
        install_with_result(ExecResult::success("")),
        ResourceChange::Applied,
    );
}

#[test]
fn winget_scope_retry_preserves_the_final_installer_outcome() {
    for (result, expected) in [
        (ExecResult::success(""), Ok(ResourceChange::Applied)),
        (
            ExecResult::failure(
                "No available upgrade found. No newer package versions are available.",
                "",
                Some(-1_978_335_189),
            ),
            Ok(ResourceChange::AlreadyCorrect),
        ),
        (
            ExecResult::failure(
                "",
                "no applicable installer",
                Some(exit_code::NO_APPLICABLE_INSTALLER),
            ),
            Err(format!(
                "winget install failed (exit {}, 0x8A150010): no applicable installer",
                exit_code::NO_APPLICABLE_INSTALLER
            )),
        ),
    ] {
        let observed = try_install_with_results([
            ExecResult::failure(
                "No user-scope installer",
                "no applicable installer",
                Some(exit_code::NO_APPLICABLE_INSTALLER),
            ),
            result,
        ])
        .map_err(|error| error.to_string());
        assert_eq!(observed, expected);
    }
}

#[test]
fn winget_scope_retry_fails_with_elevation_diagnostic() {
    let error = try_install_with_results([
        ExecResult::failure("", "", Some(exit_code::NO_APPLICABLE_INSTALLER)),
        ExecResult::failure("", "", Some(exit_code::COMMAND_REQUIRES_ADMIN)),
    ])
    .expect_err("elevation requirement must fail the package item");
    let reason = error.to_string();
    assert!(reason.starts_with("requires administrator"), "{reason}");
    assert!(reason.contains("--only packages"), "{reason}");
}

#[test]
fn winget_install_preserves_already_installed_as_already_correct() {
    for code in [
        exit_code::PACKAGE_ALREADY_INSTALLED,
        exit_code::INSTALL_ALREADY_INSTALLED,
        exit_code::UPDATE_NOT_APPLICABLE,
    ] {
        assert_eq!(
            install_with_result(ExecResult::failure("", "", Some(code))),
            ResourceChange::AlreadyCorrect,
            "exit code {code} should not inflate the applied count",
        );
    }
}

#[test]
fn winget_distinguishes_a_pending_reboot_from_completed_installation() {
    for (result, pending) in [
        (ExecResult::success(""), false),
        (
            ExecResult::failure("", "", Some(exit_code::INSTALL_REBOOT_REQUIRED_TO_FINISH)),
            true,
        ),
    ] {
        let mut mock = MockExecutor::new();
        mock.expect_execute().once().return_once(move |spec| {
            assert_install_command(&spec, true);
            Ok(result)
        });
        let resource = crate::domains::packages::resources::package::PackageResource::new(
            "Git.Git".into(),
            PackageManager::Winget,
            std::sync::Arc::new(MockExecutor::new()),
        );
        let report = WingetProvider
            .install_missing(&[&resource], &mock, &|_| {})
            .unwrap();
        assert_eq!(report.applied_count(), 1);
        let expected: &[&str] = if pending { &["Git.Git"] } else { &[] };
        assert_eq!(report.pending_reboot(), expected);
    }
}

#[test]
fn winget_declined_elevation_fails_with_diagnostic() {
    let error = try_install_with_result(ExecResult::failure(
        "",
        "",
        Some(exit_code::INSTALL_CANCELLED_BY_USER),
    ))
    .expect_err("declined elevation must fail the package item");
    assert_eq!(error.to_string(), "installer elevation was declined");
}

#[test]
fn winget_install_preserves_transport_errors_without_retrying() {
    for retry in [false, true] {
        for (label, error) in [
            (
                "spawn",
                ExecError::spawn("winget", std::io::Error::other("fixture spawn failure")),
            ),
            (
                "cancelled",
                ExecError::Cancelled {
                    command: "winget".into(),
                    result: ExecResult::failure("partial installer output", "", None),
                },
            ),
            (
                "timeout",
                ExecError::TimedOut {
                    command: "winget".into(),
                    timeout: std::time::Duration::from_secs(30),
                    result: ExecResult::failure("partial installer output", "", None),
                },
            ),
        ] {
            let expected = error.to_string();
            let expected_kind = std::mem::discriminant(&error);
            let mut mock = MockExecutor::new();
            let mut sequence = crate::infra::exec::mock::Sequence::new();
            if retry {
                mock.expect_execute()
                    .once()
                    .in_sequence(&mut sequence)
                    .returning(|spec| {
                        assert_install_command(&spec, true);
                        Ok(ExecResult::failure(
                            "",
                            "",
                            Some(exit_code::NO_APPLICABLE_INSTALLER),
                        ))
                    });
            }
            mock.expect_execute()
                .once()
                .in_sequence(&mut sequence)
                .return_once(move |spec| {
                    assert_install_command(&spec, !retry);
                    Err(error)
                });
            let observed = WingetProvider.install("Git.Git", &mock).unwrap_err();
            assert_eq!(observed.to_string(), expected, "{label}, retry={retry}");
            assert_eq!(
                std::mem::discriminant(observed.downcast_ref::<ExecError>().unwrap()),
                expected_kind,
                "{label}, retry={retry}",
            );
        }
    }
}

#[test]
fn winget_policy_block_fails_with_diagnostic() {
    let error = try_install_with_result(ExecResult::failure(
        "",
        "",
        Some(exit_code::INSTALL_BLOCKED_BY_POLICY),
    ))
    .expect_err("policy block must fail the package item");
    assert_eq!(error.to_string(), "blocked by system policy");
}
