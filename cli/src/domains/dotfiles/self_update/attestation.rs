//! GitHub build provenance verification for downloaded release assets.
//!
//! Release assets are attested by the release workflow with
//! `actions/attest-build-provenance`. After the SHA-256 checksum matches, the
//! downloaded bytes are additionally checked against that attestation using the
//! `gh` CLI.
//!
//! Verification is required by default. The policy can be relaxed explicitly
//! with a CLI flag or environment variable:
//!
//! - `--skip-attestation` — skip the check for this CLI invocation.
//! - `DOTFILES_SKIP_ATTESTATION=1` — skip the check entirely.

use std::path::Path;

use anyhow::{Result, bail};

use super::{REPO, SelfUpdateCancelled};
use crate::infra::cancellation::CancellationToken;
use crate::infra::env::Env;
use crate::infra::exec::{ExecError, Executor, ProcessExecutor};

/// Number of verification attempts before an unverifiable asset is rejected.
const MAX_VERIFY_ATTEMPTS: u32 = 3;
/// Environment variable that disables provenance verification.
const SKIP_ENV: &str = "DOTFILES_SKIP_ATTESTATION";

/// How strictly provenance verification is enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Policy {
    /// Do not verify provenance at all.
    Skip,
    /// Verification must succeed.
    Required,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verification {
    Verified,
    AuthenticationRequired,
    Unverified(String),
}

/// Resolve the policy from the CLI flag and environment variable.
fn policy_from_inputs(skip_flag: bool, skip_env: Option<&str>) -> Policy {
    if skip_flag || skip_env == Some("1") {
        return Policy::Skip;
    }
    Policy::Required
}

/// Resolve the policy for this invocation.
pub(super) fn policy(env: &dyn Env, skip_flag: bool) -> Policy {
    let skip = env.var(SKIP_ENV);
    policy_from_inputs(skip_flag, skip.as_deref())
}

/// Abstraction over the `gh` CLI, enabling test injection.
pub(super) trait GhCli: std::fmt::Debug + Send + Sync {
    /// Whether the `gh` CLI is available on `PATH`.
    fn available(&self) -> bool;

    /// Verify the build provenance of the file at `path` for `repo`.
    ///
    /// Returns the verification outcome reported by `gh`.
    ///
    /// # Errors
    ///
    /// Returns an error only when `gh` cannot be executed at all.
    fn verify(&self, path: &Path, repo: &str) -> Result<Verification>;
}

/// Production [`GhCli`] backed by the `gh` executable on `PATH`.
#[derive(Debug, Clone)]
pub(super) struct SystemGh {
    token: CancellationToken,
}

impl SystemGh {
    pub(super) const fn new(token: CancellationToken) -> Self {
        Self { token }
    }
}

impl GhCli for SystemGh {
    fn available(&self) -> bool {
        which::which("gh").is_ok()
    }

    fn verify(&self, path: &Path, repo: &str) -> Result<Verification> {
        verify_with_executor(&ProcessExecutor::managed(self.token.clone()), path, repo)
    }
}

fn verify_with_executor(executor: &dyn Executor, path: &Path, repo: &str) -> Result<Verification> {
    let request = super::unattended_gh()
        .args(&["attestation", "verify"])
        .arg(path)
        .args(&["--repo", repo])
        .unchecked()
        .timeout(std::time::Duration::from_mins(2));
    Ok(classify_result(&executor.execute(request)?))
}

fn classify_result(result: &crate::infra::exec::ExecResult) -> Verification {
    if result.success {
        Verification::Verified
    } else if result.code == Some(4) {
        Verification::AuthenticationRequired
    } else {
        let output = if result.stderr.trim().is_empty() {
            result.stdout.trim()
        } else {
            result.stderr.trim()
        };
        let status = result
            .code
            .map_or_else(|| "no exit code".to_string(), |code| format!("exit {code}"));
        let detail = if output.is_empty() {
            format!("gh attestation verify failed with {status}")
        } else {
            format!("gh attestation verify failed with {status}: {output}")
        };
        Verification::Unverified(detail)
    }
}

fn is_cancelled_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.is::<SelfUpdateCancelled>()
            || cause
                .downcast_ref::<ExecError>()
                .is_some_and(ExecError::is_cancelled)
    })
}

/// Retry verification because `gh` depends on several remote GitHub and
/// Sigstore endpoints that can fail independently.
fn verify_with_retry(
    gh: &dyn GhCli,
    path: &Path,
    repo: &str,
    token: &CancellationToken,
) -> Result<Verification> {
    for attempt in 1..=MAX_VERIFY_ATTEMPTS {
        if token.is_cancelled() {
            return Err(SelfUpdateCancelled.into());
        }
        match gh.verify(path, repo) {
            Ok(Verification::Verified) => return Ok(Verification::Verified),
            Ok(Verification::AuthenticationRequired) => {
                return Ok(Verification::AuthenticationRequired);
            }
            Ok(Verification::Unverified(reason)) => {
                if token.is_cancelled() {
                    return Err(SelfUpdateCancelled.into());
                }
                if attempt == MAX_VERIFY_ATTEMPTS {
                    return Ok(Verification::Unverified(reason));
                }
                tracing::debug!(
                    "attestation verification attempt {attempt}/{MAX_VERIFY_ATTEMPTS} failed; retrying: {reason}"
                );
            }
            Err(error) => {
                if is_cancelled_error(&error) || token.is_cancelled() {
                    return Err(SelfUpdateCancelled.into());
                }
                if attempt == MAX_VERIFY_ATTEMPTS {
                    return Err(error);
                }
                tracing::debug!(
                    "attestation verification attempt {attempt}/{MAX_VERIFY_ATTEMPTS} could not run; retrying: {error:#}"
                );
            }
        }

        if !token.sleep(retry_delay(attempt)) {
            return Err(SelfUpdateCancelled.into());
        }
    }
    Err(SelfUpdateCancelled.into())
}

#[cfg(not(test))]
fn retry_delay(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(u64::from(attempt))
}

#[cfg(test)]
const fn retry_delay(_attempt: u32) -> std::time::Duration {
    std::time::Duration::ZERO
}

pub(super) fn check_prerequisite(gh: &dyn GhCli, policy: Policy, asset: &str) -> Result<()> {
    if policy == Policy::Required && !gh.available() {
        return unverified(asset, "gh CLI not found; cannot verify build provenance");
    }
    Ok(())
}

/// Verify the provenance of the caller-owned staged release file.
///
/// # Errors
///
/// Returns an error when the policy is [`Policy::Required`] and provenance
/// cannot be verified, or when cancelled via `token`.
pub(super) fn verify_provenance(
    gh: &dyn GhCli,
    policy: Policy,
    asset: &str,
    staged: &Path,
    token: &CancellationToken,
) -> Result<()> {
    if token.is_cancelled() {
        return Err(SelfUpdateCancelled.into());
    }
    if policy == Policy::Skip {
        tracing::debug!("provenance verification skipped by --skip-attestation or {SKIP_ENV}");
        return Ok(());
    }

    let verification = match verify_with_retry(gh, staged, REPO, token) {
        Ok(verification) => verification,
        Err(error) if is_cancelled_error(&error) || token.is_cancelled() => {
            return Err(SelfUpdateCancelled.into());
        }
        Err(error) => {
            return unverified(
                asset,
                &format!(
                    "gh could not be executed after {MAX_VERIFY_ATTEMPTS} attempts: {error:#}"
                ),
            );
        }
    };

    match verification {
        Verification::Verified => {
            tracing::debug!("verified build provenance for {asset}");
            Ok(())
        }
        Verification::AuthenticationRequired => unverified(
            asset,
            "gh authentication required; set GH_TOKEN/GITHUB_TOKEN in the invoking shell and re-run; \
             automatic updates disable desktop keyring access to prevent hidden credential prompts",
        ),
        Verification::Unverified(reason) => unverified(
            asset,
            &format!(
                "gh could not verify the attestation after {MAX_VERIFY_ATTEMPTS} attempts: {reason}"
            ),
        ),
    }
}

/// Reject an asset whose provenance could not be verified.
fn unverified(asset: &str, reason: &str) -> Result<()> {
    bail!("build provenance verification failed for {asset}: {reason}");
}

#[cfg(test)]
#[path = "tests/attestation.rs"]
mod tests;
