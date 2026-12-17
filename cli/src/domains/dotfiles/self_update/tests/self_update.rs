use std::fs;

use super::cache::{cache_path, write_cache};
use super::*;
use crate::infra::env::MapEnv;
use crate::infra::exec::{CommandSpec, ExecError, ExecResult, MockExecutor, OutputLog};
use crate::infra::github::tests::MockHttpClient;

const GH_TOKEN_ENV: &str = "GH_TOKEN";
const GITHUB_TOKEN_ENV: &str = "GITHUB_TOKEN";

#[test]
fn self_update_skip_requires_explicit_one() {
    assert!(self_update_skipped(
        &MapEnv::new().with(SKIP_SELF_UPDATE_ENV, "1")
    ));
    assert!(!self_update_skipped(&MapEnv::new()));
    assert!(!self_update_skipped(
        &MapEnv::new().with(SKIP_SELF_UPDATE_ENV, "0")
    ));
}

#[test]
fn github_token_prefers_gh_token_and_ignores_empty_values() {
    // No executor calls are expected when explicit credentials exist.
    let executor = MockExecutor::new();
    let env = MapEnv::new()
        .with(GH_TOKEN_ENV, "gh-token")
        .with(GITHUB_TOKEN_ENV, "github-token");
    assert_eq!(github_token(&env, &executor).as_deref(), Some("gh-token"));

    let fallback_env = MapEnv::new()
        .with(GH_TOKEN_ENV, "")
        .with(GITHUB_TOKEN_ENV, "github-token");
    assert_eq!(
        github_token(&fallback_env, &executor).as_deref(),
        Some("github-token")
    );
}

#[test]
fn github_token_is_optional_without_gh() {
    let mut executor = MockExecutor::new();
    executor
        .expect_which()
        .withf(|program| program == "gh")
        .once()
        .return_const(false);
    assert_eq!(github_token(&MapEnv::new(), &executor), None);
}

#[test]
fn github_token_uses_saved_login_and_handles_unavailable_credentials() {
    for (result, expected) in [
        (
            Ok(ExecResult::success("saved-token\n")),
            Some("saved-token"),
        ),
        (Ok(ExecResult::success(" \n")), None),
        (Ok(ExecResult::failure("secret", "no login", Some(1))), None),
        (Ok(ExecResult::failure("secret", "terminated", None)), None),
        (
            Err(ExecError::TimedOut {
                command: "gh auth token".into(),
                timeout: Duration::from_secs(10),
                result: ExecResult::failure("secret", "secret", None),
            }),
            None,
        ),
    ] {
        let mut executor = MockExecutor::new();
        executor
            .expect_which()
            .withf(|program| program == "gh")
            .once()
            .return_const(true);
        executor
            .expect_execute()
            .withf(|request| {
                *request
                    == CommandSpec::new("gh")
                        .env("GH_PROMPT_DISABLED", "1")
                        .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
                        .args(&["auth", "token", "--hostname", "github.com"])
                        .unchecked()
                        .output_log(OutputLog::Omit)
                        .timeout(Duration::from_secs(10))
            })
            .once()
            .return_once(|_| result);
        let env = MapEnv::new()
            .with(GH_TOKEN_ENV, "")
            .with(GITHUB_TOKEN_ENV, "");
        assert_eq!(github_token(&env, &executor).as_deref(), expected);
    }
}

#[test]
fn fresh_cache_newer_than_current_returns_update_available() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    write_cache(dir.path(), "v9999.12.31-1").unwrap();
    let client = MockHttpClient::new(vec![]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );

    match result {
        UpdateCheck::UpdateAvailable { latest, .. } => {
            assert_eq!(latest, "v9999.12.31-1");
        }
        UpdateCheck::Cancelled
        | UpdateCheck::Offline
        | UpdateCheck::AlreadyCurrent
        | UpdateCheck::DevBuild => {
            panic!("expected cached newer release to trigger update")
        }
    }
}

#[test]
fn network_update_available_does_not_write_cache_before_install() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );

    assert!(matches!(result, UpdateCheck::UpdateAvailable { .. }));
    assert!(
        !cache_path(dir.path()).exists(),
        "cache should only be written after a successful install"
    );
}

#[test]
fn raw_version_without_v_prefix_is_normalized_for_comparison() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v2026.07.25-2"}"#.to_vec())]);

    let available = check_for_update_with_current(
        dir.path(),
        &client,
        "2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );
    assert!(matches!(
        available,
        UpdateCheck::UpdateAvailable {
            ref latest,
            ref current
        } if latest == "v2026.07.25-2" && current == "v2026.07.25-1"
    ));

    let current_dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(current_dir.path().join("bin")).unwrap();
    let current_client =
        MockHttpClient::new(vec![Ok(br#"{"tag_name": "v2026.07.25-1"}"#.to_vec())]);
    let current = check_for_update_with_current(
        current_dir.path(),
        &current_client,
        "2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );
    assert!(matches!(current, UpdateCheck::AlreadyCurrent));
}

#[test]
fn malformed_or_non_release_github_responses_return_offline_without_caching() {
    for body in [
        b"not-json".as_slice(),
        b"{}".as_slice(),
        br#"{"tag_name": 42}"#.as_slice(),
        br#"{"tag_name": "dev-1"}"#.as_slice(),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("bin")).unwrap();
        let client = MockHttpClient::new(vec![Ok(body.to_vec())]);

        let result = check_for_update_with_current(
            dir.path(),
            &client,
            "v2026.07.25-1",
            None,
            false,
            "example/dotfiles",
        );
        assert!(
            matches!(result, UpdateCheck::Offline),
            "body={:?}: expected Offline",
            String::from_utf8_lossy(body)
        );
        assert!(!cache_path(dir.path()).exists());
    }
}

#[test]
fn non_newer_network_tag_is_cached_as_latest() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    // GitHub reports an older release than the running binary.
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v2026.07.25-1"}"#.to_vec())]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-9",
        None,
        false,
        "example/dotfiles",
    );

    assert!(matches!(result, UpdateCheck::AlreadyCurrent));
    let cached = fs::read_to_string(cache_path(dir.path())).unwrap();
    assert!(
        cached.starts_with(&format!("{REPO}\nv2026.07.25-1\n")),
        "the cache holds the latest published tag, not the running version; got {cached:?}"
    );
}

#[test]
fn cache_write_failure_does_not_fail_a_successful_version_check() {
    let dir = tempfile::tempdir_in(".").unwrap();
    fs::create_dir_all(cache_path(dir.path())).unwrap();
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v2026.07.25-1"}"#.to_vec())]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );

    assert!(matches!(result, UpdateCheck::AlreadyCurrent));
    assert!(
        cache_path(dir.path()).is_dir(),
        "preserve conflicting cache state"
    );
    assert_eq!(client.request_urls().len(), 1);
}

#[test]
fn malformed_fresh_cache_falls_back_to_network() {
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = dir.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    fs::write(
        bin_dir.join(".dotfiles-version-cache"),
        format!("bad\n{now}\n"),
    )
    .unwrap();
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );

    assert!(matches!(result, UpdateCheck::UpdateAvailable { .. }));
}

#[test]
fn fresh_cache_matching_current_skips_network() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    write_cache(dir.path(), "v2026.07.25-1").unwrap();
    let client = MockHttpClient::new(vec![]);

    let result = check_for_update_with_current(
        dir.path(),
        &client,
        "v2026.07.25-1",
        None,
        false,
        "example/dotfiles",
    );

    assert!(matches!(result, UpdateCheck::AlreadyCurrent));
    assert!(
        client.request_headers().is_empty(),
        "a fresh version cache must avoid a redundant release lookup"
    );
}

#[test]
fn http_403_failure_preserves_cause_without_assuming_anonymous_rate_limiting() {
    let error = anyhow::anyhow!(
        "querying latest release: GET https://api.github.com/repos/example/releases/latest: http status: 403"
    );

    let message = update_check_failure_message(&error);

    assert_eq!(
        message,
        "could not check GitHub releases: querying latest release: GET https://api.github.com/repos/example/releases/latest: http status: 403"
    );
}

#[test]
fn preview_writes_no_caches_and_available_metadata_survives_an_install_retry() {
    let dir = tempfile::tempdir().unwrap();
    let http = MockHttpClient::new(vec![
        Ok(br#"{"tag_name":"v9999.12.31-1"}"#.to_vec()),
        Ok(br#"{"tag_name":"v9999.12.31-1"}"#.to_vec()),
    ]);
    for dry_run in [true, false, false] {
        let result = check_for_update_with_current(
            dir.path(),
            &http,
            "v2026.07.25-1",
            None,
            dry_run,
            "example/dotfiles",
        );
        assert!(matches!(result, UpdateCheck::UpdateAvailable { .. }));
        assert!(
            !cache_path(dir.path()).exists(),
            "availability is not a successful installation"
        );
        assert_eq!(
            dir.path().join("bin/.github-releases-v1").exists(),
            !dry_run
        );
    }
    assert_eq!(
        http.request_urls().len(),
        2,
        "an install retry must reuse fresh release metadata"
    );
}

#[test]
fn other_update_failures_preserve_the_underlying_detail() {
    let error = anyhow::anyhow!("DNS lookup failed");

    let message = update_check_failure_message(&error);

    assert_eq!(
        message,
        "could not check GitHub releases: DNS lookup failed"
    );
}

struct RecordingOutput {
    events: std::sync::Mutex<Vec<String>>,
}

impl RecordingOutput {
    fn new() -> Self {
        Self {
            events: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

impl Output for RecordingOutput {
    fn emit(&self, kind: crate::infra::logging::MsgKind, msg: std::borrow::Cow<'_, str>) {
        if matches!(kind, crate::infra::logging::MsgKind::Info) {
            self.events.lock().unwrap().push(format!("info:{msg}"));
        }
    }

    fn status_line(&self, msg: &str) {
        self.events.lock().unwrap().push(format!("status:{msg}"));
    }

    fn clear_status_line(&self) {
        self.events.lock().unwrap().push("clear".to_string());
    }
}

fn run_pre_update_case(
    root: &std::path::Path,
    raw_version: &str,
    dry_run: bool,
    responses: Vec<Result<Vec<u8>>>,
    allow_token: bool,
    install: impl FnOnce(&str) -> Result<()>,
) -> (Result<Option<String>>, Vec<String>, bool) {
    let output = RecordingOutput::new();
    let token_called = std::cell::Cell::new(false);
    let target = UpdateTarget {
        root,
        raw_version,
        repository: "example/dotfiles",
        dry_run,
    };
    let result = apply_pre_update(
        &target,
        &MockHttpClient::new(responses),
        &output,
        &CancellationToken::new(),
        || {
            assert!(allow_token, "unexpected GitHub token lookup");
            token_called.set(true);
            None
        },
        install,
    );
    (result, output.events(), token_called.get())
}

#[test]
fn apply_pre_update_skips_status_and_token_for_dev_builds_and_fresh_cache() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();

    let (dev_res, dev_events, _) =
        run_pre_update_case(dir.path(), "dev-0.1.0", false, vec![], false, |_| {
            panic!("dev build must not install")
        });
    assert_eq!(dev_res.unwrap(), None);
    assert!(dev_events.is_empty());

    write_cache(dir.path(), "v2026.07.25-1").unwrap();
    let (curr_res, curr_events, _) =
        run_pre_update_case(dir.path(), "v2026.07.25-1", false, vec![], false, |_| {
            panic!("up-to-date cache hit must not install")
        });
    assert_eq!(curr_res.unwrap(), None);
    assert!(curr_events.is_empty());

    write_cache(dir.path(), "v9999.12.31-1").unwrap();
    let (dry_res, dry_events, _) =
        run_pre_update_case(dir.path(), "v2026.07.25-1", true, vec![], false, |_| {
            panic!("dry run must not install")
        });
    assert_eq!(dry_res.unwrap(), None);
    assert_eq!(
        dry_events,
        ["info:CLI update available: v2026.07.25-1 → v9999.12.31-1"]
    );

    let installed = std::cell::RefCell::new(None);
    let (cached_res, cached_events, _) = run_pre_update_case(
        dir.path(),
        "v2026.07.25-1",
        false,
        vec![],
        false,
        |latest| {
            *installed.borrow_mut() = Some(latest.to_string());
            Ok(())
        },
    );
    assert_eq!(
        cached_res.unwrap().as_deref(),
        Some("CLI upgraded · v2026.07.25-1 → v9999.12.31-1")
    );
    assert_eq!(installed.borrow().as_deref(), Some("v9999.12.31-1"));
    assert_eq!(
        cached_events,
        ["status:Updating CLI to v9999.12.31-1", "clear"]
    );
}

#[test]
fn apply_pre_update_transitions_in_place_on_network_update_and_clears_otherwise() {
    let fresh_dir = || {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("bin")).unwrap();
        dir
    };

    let current_dir = fresh_dir();
    let (curr_res, curr_events, curr_token) = run_pre_update_case(
        current_dir.path(),
        "v2026.07.25-1",
        false,
        vec![Ok(br#"{"tag_name": "v2026.07.25-1"}"#.to_vec())],
        true,
        |_| panic!("current release must not install"),
    );
    assert_eq!(curr_res.unwrap(), None);
    assert!(curr_token);
    assert_eq!(curr_events, ["status:Checking for CLI updates", "clear"]);

    let offline_dir = fresh_dir();
    let (off_res, off_events, _) = run_pre_update_case(
        offline_dir.path(),
        "v2026.07.25-1",
        false,
        vec![Err(anyhow::anyhow!("offline"))],
        true,
        |_| panic!("offline check must not install"),
    );
    assert_eq!(off_res.unwrap(), None);
    assert_eq!(off_events, ["status:Checking for CLI updates", "clear"]);

    let dry_dir = fresh_dir();
    let (dry_res, dry_events, _) = run_pre_update_case(
        dry_dir.path(),
        "v2026.07.25-1",
        true,
        vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())],
        true,
        |_| panic!("dry run must not install"),
    );
    assert_eq!(dry_res.unwrap(), None);
    assert_eq!(
        dry_events,
        [
            "status:Checking for CLI updates",
            "clear",
            "info:CLI update available: v2026.07.25-1 → v9999.12.31-1",
        ]
    );

    let update_dir = fresh_dir();
    let (upd_res, upd_events, _) = run_pre_update_case(
        update_dir.path(),
        "v2026.07.25-1",
        false,
        vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())],
        true,
        |_| Ok(()),
    );
    assert_eq!(
        upd_res.unwrap().as_deref(),
        Some("CLI upgraded · v2026.07.25-1 → v9999.12.31-1")
    );
    assert_eq!(
        upd_events,
        [
            "status:Checking for CLI updates",
            "status:Updating CLI to v9999.12.31-1",
            "clear",
        ]
    );

    let fail_dir = fresh_dir();
    let (fail_res, fail_events, _) = run_pre_update_case(
        fail_dir.path(),
        "v2026.07.25-1",
        false,
        vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())],
        true,
        |_| Err(anyhow::anyhow!("download failed")),
    );
    assert!(
        fail_res
            .unwrap_err()
            .to_string()
            .contains("download failed")
    );
    assert_eq!(
        fail_events,
        [
            "status:Checking for CLI updates",
            "status:Updating CLI to v9999.12.31-1",
            "clear",
        ]
    );
}

#[test]
fn discovery_shares_the_login_budget_and_stops_retries_on_cancellation() {
    #[derive(Debug)]
    struct CancellingClient(CancellationToken);
    impl github::HttpClient for CancellingClient {
        fn get(
            &self,
            _: &str,
            _: &[(&str, &str)],
            timeout: Option<Duration>,
        ) -> Result<github::Response> {
            assert!(!self.0.is_cancelled(), "cancelled discovery retried");
            let remaining = timeout.expect("discovery must have a deadline");
            assert!(remaining > Duration::ZERO && remaining <= Duration::from_millis(9_990));
            self.0.cancel();
            anyhow::bail!("connection reset")
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let target = UpdateTarget {
        root: dir.path(),
        raw_version: "v2026.07.25-1",
        repository: "example/dotfiles",
        dry_run: false,
    };
    let client = CancellingClient(CancellationToken::new());
    let output = RecordingOutput::new();
    let error = apply_pre_update(
        &target,
        &client,
        &output,
        &client.0,
        || {
            std::thread::sleep(Duration::from_millis(20));
            None
        },
        |_| panic!("cancelled discovery must not install"),
    )
    .unwrap_err();
    assert!(error.is::<SelfUpdateCancelled>(), "{error:#}");
    assert_eq!(
        output.events(),
        ["status:Checking for CLI updates", "clear"]
    );
    assert!(!dir.path().join("bin").exists());
}

#[test]
fn apply_pre_update_stops_promptly_and_clears_status_when_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    let target = UpdateTarget {
        root: dir.path(),
        raw_version: "v2026.07.25-1",
        repository: "example/dotfiles",
        dry_run: false,
    };

    // Pre-cancelled token exits before showing status or touching the network.
    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let pre_output = RecordingOutput::new();
    let pre_err = apply_pre_update(
        &target,
        &MockHttpClient::new(vec![]),
        &pre_output,
        &pre_cancelled,
        || panic!("cancelled preflight must not look up tokens"),
        |_| panic!("cancelled preflight must not install"),
    )
    .unwrap_err();
    assert!(pre_err.is::<SelfUpdateCancelled>(), "{pre_err:#}");
    assert!(pre_output.events().is_empty());

    // Cancellation triggered during token lookup clears the status line and skips network/cache writes.
    let mid_cancelled = CancellationToken::new();
    let mid_output = RecordingOutput::new();
    let cancel_on_token = mid_cancelled.clone();
    let client = MockHttpClient::new(vec![Ok(br#"{"tag_name": "v9999.12.31-1"}"#.to_vec())]);
    let mid_err = apply_pre_update(
        &target,
        &client,
        &mid_output,
        &mid_cancelled,
        move || {
            cancel_on_token.cancel();
            None
        },
        |_| panic!("cancelled preflight must not install"),
    )
    .unwrap_err();
    assert!(mid_err.is::<SelfUpdateCancelled>(), "{mid_err:#}");
    assert!(client.request_urls().is_empty());
    assert_eq!(
        mid_output.events(),
        ["status:Checking for CLI updates", "clear"]
    );
    assert!(!cache_path(dir.path()).exists());
}
