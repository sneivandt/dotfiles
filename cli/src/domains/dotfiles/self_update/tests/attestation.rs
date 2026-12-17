use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn verify_provenance(gh: &dyn GhCli, policy: Policy, asset: &str, data: &[u8]) -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let path = fixture.path().join("download");
    std::fs::write(&path, data)?;
    super::verify_provenance(gh, policy, asset, &path, &CancellationToken::new())
}

#[derive(Debug)]
struct StubGh {
    available: bool,
    result: Verification,
    fails_to_run: bool,
    attempts: AtomicUsize,
}

impl GhCli for StubGh {
    fn available(&self) -> bool {
        self.available
    }

    fn verify(&self, _path: &Path, _repo: &str) -> Result<Verification> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        if self.fails_to_run {
            bail!("gh exploded");
        }
        Ok(self.result.clone())
    }
}

fn stub(available: bool, result: bool) -> StubGh {
    StubGh {
        available,
        result: if result {
            Verification::Verified
        } else {
            Verification::Unverified("gh reported no verified attestation".to_string())
        },
        fails_to_run: false,
        attempts: AtomicUsize::new(0),
    }
}

#[test]
fn cli_flag_or_environment_selects_skip_policy() {
    use crate::infra::env::MapEnv;

    assert_eq!(policy(&MapEnv::new(), true), Policy::Skip);
    assert_eq!(
        policy(&MapEnv::new().with(SKIP_ENV, "1"), false),
        Policy::Skip
    );
}

#[test]
fn unset_or_disabled_bypasses_select_required_policy() {
    use crate::infra::env::MapEnv;

    assert_eq!(policy(&MapEnv::new(), false), Policy::Required);
    assert_eq!(
        policy(&MapEnv::new().with(SKIP_ENV, "0"), false),
        Policy::Required
    );
}

#[test]
fn skip_policy_does_not_invoke_gh() {
    #[derive(Debug)]
    struct ForbiddenGh;
    impl GhCli for ForbiddenGh {
        fn available(&self) -> bool {
            panic!("skip policy must not even probe gh availability");
        }
        fn verify(&self, _: &Path, _: &str) -> Result<Verification> {
            panic!("skip policy must not invoke gh");
        }
    }
    check_prerequisite(&ForbiddenGh, Policy::Skip, "dotfiles-linux-x86_64").unwrap();
    verify_provenance(&ForbiddenGh, Policy::Skip, "dotfiles-linux-x86_64", b"data").unwrap();
}

#[test]
fn required_policy_fails_when_gh_missing() {
    let gh = stub(false, false);
    let error = check_prerequisite(&gh, Policy::Required, "dotfiles-linux-x86_64")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("gh CLI not found"),
        "unexpected error: {error}"
    );
    assert_eq!(gh.attempts.load(Ordering::SeqCst), 0);
}

#[test]
fn required_policy_fails_when_attestation_missing() {
    let gh = stub(true, false);
    let error = verify_provenance(&gh, Policy::Required, "dotfiles-linux-x86_64", b"data")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("no verified attestation"),
        "unexpected error: {error}"
    );
    assert_eq!(
        gh.attempts.load(Ordering::SeqCst),
        usize::try_from(MAX_VERIFY_ATTEMPTS).unwrap()
    );
}

#[test]
fn required_policy_explains_when_gh_authentication_is_required() {
    let gh = StubGh {
        available: true,
        result: Verification::AuthenticationRequired,
        fails_to_run: false,
        attempts: AtomicUsize::new(0),
    };
    let error = verify_provenance(&gh, Policy::Required, "dotfiles-linux-x86_64", b"data")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("set GH_TOKEN/GITHUB_TOKEN")
            && error.contains("disable desktop keyring access"),
        "unexpected error: {error}"
    );
    assert_eq!(
        gh.attempts.load(Ordering::SeqCst),
        1,
        "authentication failures must not retry"
    );
}

#[test]
fn verification_disables_prompts_and_keeps_the_repository_constraint() {
    use crate::infra::exec::{CommandSpec, ExecResult, MockExecutor};

    let path = Path::new("staged download");
    let mut executor = MockExecutor::new();
    executor
        .expect_execute()
        .withf(move |request| {
            *request
                == CommandSpec::new("gh")
                    .env("GH_PROMPT_DISABLED", "1")
                    .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
                    .args(&["attestation", "verify"])
                    .arg(path)
                    .args(&["--repo", REPO])
                    .unchecked()
                    .timeout(std::time::Duration::from_mins(2))
        })
        .once()
        .returning(|_| Ok(ExecResult::failure("", "authentication required", Some(4))));

    assert_eq!(
        verify_with_executor(&executor, path, REPO).unwrap(),
        Verification::AuthenticationRequired
    );
}

#[test]
fn gh_exit_code_four_is_classified_as_authentication_required() {
    let result = crate::infra::exec::ExecResult::failure(
        "",
        "To get started with GitHub CLI, please run: gh auth login",
        Some(4),
    );
    assert_eq!(
        classify_result(&result),
        Verification::AuthenticationRequired
    );
}

#[test]
fn gh_failure_detail_is_preserved() {
    let result =
        crate::infra::exec::ExecResult::failure("", "HTTP 503 from the attestation API", Some(1));
    assert_eq!(
        classify_result(&result),
        Verification::Unverified(
            "gh attestation verify failed with exit 1: HTTP 503 from the attestation API"
                .to_string()
        )
    );
}

#[test]
fn classify_result_handles_success_stdout_fallback_and_missing_exit_code() {
    use crate::infra::exec::ExecResult;

    assert_eq!(
        classify_result(&ExecResult::success("verified\n")),
        Verification::Verified
    );
    assert_eq!(
        classify_result(&ExecResult::failure("stdout diagnostic\n", "  \n", Some(1))),
        Verification::Unverified(
            "gh attestation verify failed with exit 1: stdout diagnostic".to_string()
        )
    );
    assert_eq!(
        classify_result(&ExecResult::failure("", "stderr detail\n", None)),
        Verification::Unverified(
            "gh attestation verify failed with no exit code: stderr detail".to_string()
        )
    );
    assert_eq!(
        classify_result(&ExecResult::failure("   ", "   ", Some(2))),
        Verification::Unverified("gh attestation verify failed with exit 2".to_string())
    );
    assert_eq!(
        classify_result(&ExecResult::failure("", "", None)),
        Verification::Unverified("gh attestation verify failed with no exit code".to_string())
    );
}

#[derive(Debug)]
struct FlakyGh {
    attempts: AtomicUsize,
}

impl GhCli for FlakyGh {
    fn available(&self) -> bool {
        true
    }

    fn verify(&self, _path: &Path, _repo: &str) -> Result<Verification> {
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst);
        if attempt == 0 {
            Ok(Verification::Unverified(
                "temporary API failure".to_string(),
            ))
        } else {
            Ok(Verification::Verified)
        }
    }
}

#[test]
fn transient_verification_failure_is_retried() {
    let gh = FlakyGh {
        attempts: AtomicUsize::new(0),
    };
    verify_provenance(&gh, Policy::Required, "dotfiles-linux-x86_64", b"data").unwrap();
    assert_eq!(gh.attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn required_policy_fails_on_gh_execution_failure() {
    let gh = StubGh {
        available: true,
        result: Verification::Unverified("not verified".to_string()),
        fails_to_run: true,
        attempts: AtomicUsize::new(0),
    };
    let error = verify_provenance(&gh, Policy::Required, "dotfiles-linux-x86_64", b"data")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("gh could not be executed"),
        "unexpected error: {error}"
    );
    assert_eq!(
        gh.attempts.load(Ordering::SeqCst),
        usize::try_from(MAX_VERIFY_ATTEMPTS).unwrap()
    );
}

#[test]
fn verification_uses_the_callers_stage_without_removing_it_on_any_outcome() {
    #[derive(Debug)]
    struct RecordingGh {
        outcome: Option<Verification>,
        paths: std::sync::Mutex<Vec<std::path::PathBuf>>,
    }
    impl GhCli for RecordingGh {
        fn available(&self) -> bool {
            true
        }
        fn verify(&self, path: &Path, repo: &str) -> Result<Verification> {
            assert_eq!(repo, REPO, "provenance must be bound to this repository");
            assert_eq!(std::fs::read(path).unwrap(), b"downloaded bytes");
            self.paths.lock().unwrap().push(path.to_path_buf());
            self.outcome
                .clone()
                .ok_or_else(|| anyhow::anyhow!("cannot start gh"))
        }
    }

    for outcome in [
        Some(Verification::Verified),
        Some(Verification::AuthenticationRequired),
        Some(Verification::Unverified("rejected".to_string())),
        None,
    ] {
        let succeeds = outcome == Some(Verification::Verified);
        let expected_attempts = match outcome {
            Some(Verification::Verified | Verification::AuthenticationRequired) => 1,
            _ => usize::try_from(MAX_VERIFY_ATTEMPTS).unwrap(),
        };
        let gh = RecordingGh {
            outcome,
            paths: std::sync::Mutex::new(Vec::new()),
        };
        let fixture = tempfile::tempdir().unwrap();
        let staged = fixture.path().join("download");
        std::fs::write(&staged, b"downloaded bytes").unwrap();
        let result = super::verify_provenance(
            &gh,
            Policy::Required,
            "fixture-asset",
            &staged,
            &CancellationToken::new(),
        );
        assert_eq!(result.is_ok(), succeeds, "{result:?}");
        let paths = gh.paths.into_inner().unwrap();
        assert_eq!(paths.len(), expected_attempts);
        for path in &paths {
            assert_eq!(
                path, &staged,
                "retries must verify the same staged download"
            );
            assert_eq!(
                std::fs::read(path).unwrap(),
                b"downloaded bytes",
                "the installer owns staging cleanup"
            );
        }
    }
}

#[test]
fn cancellation_stops_provenance_verification_without_retrying_or_misreporting() {
    #[derive(Debug)]
    struct CancellingGh {
        attempts: AtomicUsize,
    }
    impl GhCli for CancellingGh {
        fn available(&self) -> bool {
            true
        }
        fn verify(&self, _path: &Path, _repo: &str) -> Result<Verification> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            Err(ExecError::Cancelled {
                command: "gh".into(),
                result: crate::infra::exec::ExecResult::failure("", "", None),
            }
            .into())
        }
    }

    let fixture = tempfile::tempdir().unwrap();
    let staged = fixture.path().join("download");
    std::fs::write(&staged, b"bytes").unwrap();

    let gh = CancellingGh {
        attempts: AtomicUsize::new(0),
    };
    let gh_err = super::verify_provenance(
        &gh,
        Policy::Required,
        "fixture-asset",
        &staged,
        &CancellationToken::new(),
    )
    .unwrap_err();
    assert!(gh_err.is::<SelfUpdateCancelled>(), "{gh_err:#}");
    assert_eq!(
        gh.attempts.load(Ordering::SeqCst),
        1,
        "cancelled gh invocation must not be retried"
    );

    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let gh_unused = CancellingGh {
        attempts: AtomicUsize::new(0),
    };
    let pre_err = super::verify_provenance(
        &gh_unused,
        Policy::Required,
        "fixture-asset",
        &staged,
        &pre_cancelled,
    )
    .unwrap_err();
    assert!(pre_err.is::<SelfUpdateCancelled>(), "{pre_err:#}");
    assert_eq!(gh_unused.attempts.load(Ordering::SeqCst), 0);
}
