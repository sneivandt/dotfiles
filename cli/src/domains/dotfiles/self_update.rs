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

use std::time::{Duration, Instant};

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
const DISCOVERY_BUDGET: Duration = Duration::from_secs(10);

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
    let deadline = Instant::now() + DISCOVERY_BUDGET;
    let auth_token = github_token();
    if token.is_cancelled() {
        return (UpdateCheck::Cancelled, log.is_some());
    }
    let mut releases = Releases::new(target.root, client, auth_token)
        .with_cancellation(token.clone())
        .with_deadline(deadline);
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
#[path = "self_update/tests/self_update.rs"]
mod tests;
