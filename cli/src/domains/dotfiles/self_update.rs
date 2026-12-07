//! Task: update the dotfiles binary to the latest GitHub release.
//!
//! Submodules:
//! - [`attestation`] — GitHub build provenance verification of downloads.
//! - [`paths`]   — binary and cache path helpers.
//! - [`cache`]   — version-check cache I/O.
//! - [`http`]    — streaming downloads and checksum verification.
//! - [`version`] — date-based release-tag parsing and ordering.
//! - [`install`] — binary replacement, smoke testing, and download.

mod attestation;
mod cache;
mod http;
mod install;
mod paths;
mod version;

/// Lower-case hex encoding of a byte slice.  Used to render SHA-256 digests
/// without pulling in an extra hex crate after `sha2` 0.11 dropped its
/// `LowerHex`/`UpperHex` impls on `Output`.
pub(super) fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().fold(
        String::with_capacity(bytes.len().saturating_mul(2)),
        |mut acc, b| {
            acc.push(nibble_to_lower(b >> 4));
            acc.push(nibble_to_lower(b & 0x0f));
            acc
        },
    )
}

/// Upper-case hex encoding of a byte slice.  Companion to [`hex_encode`].
#[cfg(test)]
pub(super) fn hex_encode_upper(bytes: &[u8]) -> String {
    bytes.iter().fold(
        String::with_capacity(bytes.len().saturating_mul(2)),
        |mut acc, b| {
            acc.push(nibble_to_upper(b >> 4));
            acc.push(nibble_to_upper(b & 0x0f));
            acc
        },
    )
}

fn nibble_to_lower(n: u8) -> char {
    match n & 0x0f {
        digit @ 0..=9 => char::from(b'0'.saturating_add(digit)),
        digit @ 10..=15 => char::from(b'a'.saturating_add(digit).saturating_sub(10)),
        _ => '0',
    }
}

#[cfg(test)]
fn nibble_to_upper(n: u8) -> char {
    match n & 0x0f {
        digit @ 0..=9 => char::from(b'0'.saturating_add(digit)),
        digit @ 10..=15 => char::from(b'A'.saturating_add(digit).saturating_sub(10)),
        _ => '0',
    }
}

use anyhow::Result;

use crate::infra::cancellation::CancellationToken;
use crate::infra::env::{Env, SystemEnv};
use crate::infra::exec::ProcessExecutor;
use crate::infra::github::{self, Releases, github_token, unattended_gh};
use crate::infra::logging::Output;
use crate::infra::logging::OutputExt as _;
/// GitHub repository used for release lookups.
pub(super) const REPO: &str = env!("DOTFILES_RELEASE_REPO");
/// Environment variable that disables the self-update preflight.
const SKIP_SELF_UPDATE_ENV: &str = "DOTFILES_SKIP_SELF_UPDATE";

/// Marker error returned when binary self-update is interrupted by cancellation.
#[derive(Debug, thiserror::Error)]
#[error("self-update cancelled")]
pub(crate) struct SelfUpdateCancelled;

use cache::{read_fresh_cache, write_cache_best_effort};
use http::default_http_client;
use install::download_and_install;
use paths::is_running_from_bin;
use version::{is_newer, is_release_version};

fn self_update_skipped(env: &dyn Env) -> bool {
    env.var(SKIP_SELF_UPDATE_ENV).as_deref() == Some("1")
}

/// Result of checking for an available update.
enum UpdateCheck {
    /// Interrupted by cooperative cancellation.
    Cancelled,
    /// Could not reach GitHub.
    Offline,
    /// Already running the latest version.
    AlreadyCurrent,
    /// Running a development build; self-update is not applicable.
    DevBuild,
    /// A newer version is available.
    UpdateAvailable {
        /// Latest release tag (e.g., "v2026.07.25-2").
        latest: String,
        /// Current version tag (e.g., "v2026.07.25-1").
        current: String,
    },
}

fn classify_update(current: &str, latest: String) -> UpdateCheck {
    if latest == current {
        return UpdateCheck::AlreadyCurrent;
    }
    if !is_newer(&latest, current) {
        tracing::debug!("latest release {latest} is not newer than current {current}, skipping");
        return UpdateCheck::AlreadyCurrent;
    }
    UpdateCheck::UpdateAvailable {
        latest,
        current: current.to_string(),
    }
}

fn update_check_failure_message(error: &anyhow::Error) -> String {
    format!("could not check GitHub releases: {error:#}")
}

/// Check whether an update is available by comparing the local cache and
/// Target metadata for a self-update version check.
struct UpdateTarget<'a> {
    root: &'a std::path::Path,
    raw_version: &'a str,
    repository: &'a str,
    dry_run: bool,
}

/// Check for a newer release, deferring the status line and token lookup until
/// a network query is actually required.
///
/// Only triggers an update when the latest release is strictly newer than the
/// running version (date-based tag comparison), preventing silent downgrades.
fn check_for_update_with_status(
    target: &UpdateTarget<'_>,
    client: &dyn github::HttpClient,
    log: Option<&dyn Output>,
    token: &CancellationToken,
    github_token: impl FnOnce() -> Option<String>,
) -> (UpdateCheck, bool) {
    if token.is_cancelled() {
        return (UpdateCheck::Cancelled, false);
    }
    let current = format!(
        "v{}",
        target
            .raw_version
            .strip_prefix('v')
            .unwrap_or(target.raw_version)
    );
    if !is_release_version(&current) {
        tracing::debug!("dev build ({current}), skipping update check");
        return (UpdateCheck::DevBuild, false);
    }
    if let Some(latest) = read_fresh_cache(target.root)
        && is_release_version(&latest)
    {
        return (classify_update(&current, latest), false);
    }
    if let Some(log) = log {
        log.status_line("Checking for CLI updates");
    }
    let auth_token = github_token();
    if token.is_cancelled() {
        return (UpdateCheck::Cancelled, log.is_some());
    }
    let mut releases = Releases::new(target.root, client, auth_token);
    let fetched = releases.latest(target.repository, |body| {
        let parsed: serde_json::Value = serde_json::from_str(body)?;
        let tag = parsed
            .get("tag_name")
            .and_then(serde_json::Value::as_str)
            .filter(|tag| is_release_version(tag))
            .ok_or_else(|| anyhow::anyhow!("GitHub returned no valid release tag"))?;
        Ok(tag.to_owned())
    });
    if token.is_cancelled() {
        return (UpdateCheck::Cancelled, log.is_some());
    }
    if !target.dry_run {
        releases.into_cache_writes().persist();
    }
    let latest = match fetched {
        Ok(latest) => latest,
        // Self-update runs unattended before mutating commands, so a
        // failed lookup must not fail the run. It must not vanish silently
        // either: without the cause, a persistently broken update (expired
        // proxy, rate limit, DNS) looks identical to being up to date.
        Err(error) => {
            tracing::warn!(
                "skipping self-update: {}",
                update_check_failure_message(&error)
            );
            return (UpdateCheck::Offline, log.is_some());
        }
    };
    let check = classify_update(&current, latest.clone());
    if !target.dry_run && !matches!(check, UpdateCheck::UpdateAvailable { .. }) {
        write_cache_best_effort(target.root, &latest);
    }
    (check, log.is_some())
}

#[cfg(test)]
fn check_for_update_with_current(
    root: &std::path::Path,
    client: &dyn github::HttpClient,
    raw_version: &str,
    github_token: Option<&str>,
    dry_run: bool,
    repository: &str,
) -> UpdateCheck {
    let target = UpdateTarget {
        root,
        raw_version,
        repository,
        dry_run,
    };
    check_for_update_with_status(&target, client, None, &CancellationToken::new(), || {
        github_token.map(str::to_owned)
    })
    .0
}

/// Run `work` while a transient status line is shown, clearing it afterwards.
///
/// The status describes work the user is waiting on rather than a result, so it
/// must leave no trace once the wait is over.
fn with_status<T>(log: &dyn Output, status: &str, work: impl FnOnce() -> T) -> T {
    log.status_line(status);
    let result = work();
    log.clear_status_line();
    result
}

fn apply_pre_update(
    target: &UpdateTarget<'_>,
    client: &dyn github::HttpClient,
    log: &dyn Output,
    token: &CancellationToken,
    token_provider: impl FnOnce() -> Option<String>,
    install: impl FnOnce(&str) -> Result<()>,
) -> Result<Option<String>> {
    let (check, showed_status) =
        check_for_update_with_status(target, client, Some(log), token, token_provider);
    match check {
        UpdateCheck::Cancelled => {
            if showed_status {
                log.clear_status_line();
            }
            Err(SelfUpdateCancelled.into())
        }
        UpdateCheck::Offline | UpdateCheck::DevBuild | UpdateCheck::AlreadyCurrent => {
            if showed_status {
                log.clear_status_line();
            }
            Ok(None)
        }
        UpdateCheck::UpdateAvailable { latest, current } => {
            if target.dry_run {
                if showed_status {
                    log.clear_status_line();
                }
                log.info(format!("CLI update available: {current} \u{2192} {latest}"));
                return Ok(None);
            }
            if token.is_cancelled() {
                if showed_status {
                    log.clear_status_line();
                }
                return Err(SelfUpdateCancelled.into());
            }
            log.stage("CLI upgrade");
            log.debug(format!("updating: {current} \u{2192} {latest}"));
            with_status(log, &format!("Updating CLI to {latest}"), || {
                install(&latest)
            })?;

            Ok(Some(format!(
                "CLI upgraded \u{00b7} {current} \u{2192} {latest}"
            )))
        }
    }
}

/// Run the self-update check before the task graph.
///
/// When the binary lives in `$root/bin/` and a newer release is available,
/// this function downloads and replaces the binary, returning an upgrade notice.
/// The caller should then re-exec the new binary so that all tasks run
/// with the updated code.
///
/// Progress is reported through a transient status line below the startup
/// header, so a run that was already current leaves no console output at all;
/// only an update that actually happened returns a lifecycle transition for
/// the caller to print before restarting.
///
/// Returns `Ok(None)` when no update is needed or when running from a
/// cargo build directory. Setting `DOTFILES_SKIP_SELF_UPDATE=1` also skips the
/// check without weakening verification for downloads performed by other
/// processes. `skip_attestation` bypasses provenance verification for the
/// downloaded update while preserving checksum verification.
///
/// # Errors
///
/// Returns an error if the download, checksum or provenance verification,
/// binary replacement, or smoke test fails, or if cancelled via `token`.
/// Release lookup and cache failures are reported without failing the
/// invocation.
pub(crate) fn pre_update(
    root: &std::path::Path,
    log: &dyn Output,
    dry_run: bool,
    skip_attestation: bool,
    token: &CancellationToken,
) -> Result<Option<String>> {
    if token.is_cancelled() {
        return Err(SelfUpdateCancelled.into());
    }
    if self_update_skipped(&SystemEnv) {
        tracing::debug!("self-update skipped by {SKIP_SELF_UPDATE_ENV}");
        return Ok(None);
    }
    if REPO.is_empty() {
        tracing::debug!("self-update disabled: no release repository embedded at build time");
        return Ok(None);
    }
    if !is_running_from_bin(root) {
        return Ok(None);
    }
    let client = default_http_client();
    let target = UpdateTarget {
        root,
        raw_version: option_env!("DOTFILES_VERSION")
            .unwrap_or(concat!("dev-", env!("CARGO_PKG_VERSION"))),
        repository: REPO,
        dry_run,
    };
    let executor = ProcessExecutor::managed(token.clone());
    apply_pre_update(
        &target,
        &client,
        log,
        token,
        || github_token(&SystemEnv, &executor),
        |latest| download_and_install(root, latest, &client, &SystemEnv, skip_attestation, token),
    )
}

/// Path of the installed binary inside `root`.
///
/// Exposed so the application layer can re-exec the binary that self-update
/// just replaced without re-deriving the platform-specific file name.
pub(crate) fn installed_binary_path(root: &std::path::Path) -> std::path::PathBuf {
    paths::binary_path(root)
}

#[cfg(test)]
mod tests {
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
                    timeout: std::time::Duration::from_secs(10),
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
                            .timeout(std::time::Duration::from_secs(10))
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
}
