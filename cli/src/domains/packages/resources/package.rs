//! Package inventory and installation providers.
//!
//! The [`PackageProvider`] trait abstracts over different package managers
//! (pacman, paru, winget). Adding support for a new manager requires a focused
//! provider module alongside this file and a corresponding variant in
//! [`PackageManager`].

use std::collections::HashSet;
use std::sync::Arc;

use anyhow::Result;

use crate::engine::ResourceChange;
use crate::infra::exec::{CommandSpec, ExecError, Executor};

use super::pacman::PacmanProvider;
use super::paru::ParuProvider;
use super::report::PackageInstallReport;
use super::winget::WingetProvider;

/// Membership index for one inventory snapshot, separate from the spelling
/// used in provider output and install arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstalledPackages {
    keys: Arc<HashSet<String>>,
    manager: PackageManager,
}

impl InstalledPackages {
    pub(super) fn new(manager: PackageManager, names: HashSet<String>) -> Self {
        let keys = match manager {
            PackageManager::Winget => names
                .into_iter()
                .map(|mut name| {
                    name.make_ascii_lowercase();
                    name
                })
                .collect(),
            PackageManager::Pacman | PackageManager::Paru => names,
        };
        Self {
            keys: Arc::new(keys),
            manager,
        }
    }

    /// Compare a configured name using the inventory provider's identity rules.
    #[must_use]
    pub(crate) fn contains_package(&self, name: &str) -> bool {
        match self.manager {
            PackageManager::Winget => self.keys.contains(&name.to_ascii_lowercase()),
            PackageManager::Pacman | PackageManager::Paru => self.keys.contains(name),
        }
    }
}

// ---------------------------------------------------------------------------
// PackageProvider trait
// ---------------------------------------------------------------------------

/// Abstraction over package manager operations.
///
/// Each implementation encapsulates the command-line interface of a specific
/// package manager, allowing new managers to be added without modifying the
/// core resource processing logic.
///
/// See [`PacmanProvider`], [`ParuProvider`], and [`WingetProvider`] for
/// concrete implementations.
pub(crate) trait PackageProvider: std::fmt::Debug + Send + Sync {
    /// Human-readable name of this provider (e.g., `"pacman"`).
    fn name(&self) -> &'static str;

    /// Query all currently installed package names.
    ///
    /// Returns an index for checking configured names with provider-specific
    /// identity rules. Runs a **single** command regardless of how many
    /// packages need checking.
    ///
    /// # Errors
    ///
    /// Returns an error if the package manager command fails or output
    /// cannot be parsed.
    fn query_installed(&self, executor: &dyn Executor) -> Result<InstalledPackages>;

    /// Install a single package.
    ///
    /// # Errors
    ///
    /// Returns an error if the installation command fails.
    fn install(&self, name: &str, executor: &dyn Executor) -> Result<ResourceChange>;

    /// Return the install result and whether the package needs a reboot.
    fn install_with_reboot_status(
        &self,
        name: &str,
        executor: &dyn Executor,
    ) -> Result<(ResourceChange, bool)> {
        self.install(name, executor).map(|change| (change, false))
    }

    /// Build a single command invocation that installs every name in `names`.
    ///
    /// Providers whose package manager resolves an entire set in one solver
    /// run override this; the default returns `None`, which makes
    /// [`PackageProvider::install_missing`] fall back to installing one
    /// package at a time.
    ///
    /// # Errors
    ///
    /// Returns an error if the invocation cannot be constructed, for example
    /// when a required privilege-escalation helper is unavailable.
    fn batch_invocation(
        &self,
        _names: &[&str],
        _executor: &dyn Executor,
    ) -> Result<Option<CommandSpec>> {
        Ok(None)
    }

    /// Install all missing packages using this provider's preferred
    /// strategy.
    ///
    /// Providers with native batch support (see
    /// [`PackageProvider::batch_invocation`]) install everything in one solver
    /// invocation, re-querying state after a failed transaction to account for
    /// packages installed before the failure. Providers without batch support
    /// install one at a time, continuing after individual failures and reporting
    /// them in the returned [`PackageInstallReport`].
    ///
    /// `progress` is called with each package name before the batch starts,
    /// or immediately before its individual install starts. One-at-a-time
    /// installs can be slow and, on Windows, can raise a per-installer UAC
    /// prompt, so the caller needs to be able to name
    /// the package a stalled run is waiting on rather than reporting only after
    /// every install has finished.
    ///
    /// # Errors
    ///
    /// Returns an error if a batch cannot start, is cancelled, times out,
    /// cannot be reconciled, or fails after installing every requested package.
    fn install_missing(
        &self,
        names: &[&str],
        executor: &dyn Executor,
        progress: &dyn Fn(&str),
    ) -> Result<PackageInstallReport> {
        if names.is_empty() {
            return Ok(PackageInstallReport::default());
        }
        if let Some(command) = self.batch_invocation(names, executor)? {
            for name in names {
                progress(name);
            }
            let failure = match executor.execute(command) {
                Ok(_) => None,
                Err(error @ (ExecError::NonZero { .. } | ExecError::TimedOut { .. })) => {
                    Some(error)
                }
                Err(error) => return Err(error.into()),
            };
            let installed = match self.query_installed(executor) {
                Ok(installed) => installed,
                Err(cause) => {
                    return Err(unverified_batch(cause, failure, names.len()));
                }
            };
            return reconcile_batch(names, &installed, failure);
        }

        let mut report = PackageInstallReport::default();
        for (index, &name) in names.iter().enumerate() {
            progress(name);
            match self.install_with_reboot_status(name, executor) {
                Ok((ResourceChange::Applied, reboot_required)) => {
                    report.record_applied(reboot_required.then(|| name.to_owned()));
                }
                Ok((ResourceChange::AlreadyCorrect, _)) => {
                    report.record_already_correct();
                }
                Ok((ResourceChange::Unmet { reason }, _)) => {
                    report.record_failure(name.to_owned(), reason);
                }
                Ok((ResourceChange::Skipped { .. }, _)) => {
                    report.record_skipped();
                }
                Err(err) if ExecError::is_cancellation(&err) => {
                    return Err(report.stopped(err, 1, names.len() - index - 1));
                }
                Err(err) => report.record_failure(name.to_owned(), err.to_string()),
            }
        }
        Ok(report)
    }
}

fn unverified_batch(
    cause: anyhow::Error,
    transaction_failure: Option<ExecError>,
    requested: usize,
) -> anyhow::Error {
    let cancelled = ExecError::is_cancellation(&cause);
    let cause = match transaction_failure {
        Some(error @ ExecError::TimedOut { .. }) if !cancelled => cause
            .context("rechecking installed packages")
            .context(error),
        Some(error) => cause.context(format!(
            "rechecking installed packages after batch failure: {error}"
        )),
        None => cause.context("verifying installed packages after successful batch"),
    };
    // The failed inventory cannot establish even one changed or failed item.
    PackageInstallReport::default().stopped(cause, if cancelled { requested } else { 0 }, 0)
}

fn reconcile_batch(
    names: &[&str],
    installed: &InstalledPackages,
    failure: Option<ExecError>,
) -> Result<PackageInstallReport> {
    let mut report = PackageInstallReport::default();
    for &name in names {
        if installed.contains_package(name) {
            report.record_applied(None);
        } else {
            let reason = failure.as_ref().map_or_else(
                || "package manager succeeded but the requested package is still absent".into(),
                ToString::to_string,
            );
            report.record_failure(name.to_owned(), reason);
        }
    }
    if let Some(error) = failure
        && (matches!(error, ExecError::TimedOut { .. }) || !report.has_failures())
    {
        // Keep a timeout typed, and never turn a failed post-transaction hook
        // into success just because all requested packages are now present.
        return Err(report.stopped(error.into(), 0, 0));
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// PackageManager enum
// ---------------------------------------------------------------------------

/// Supported package managers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PackageManager {
    /// Official Arch Linux packages (pacman).
    Pacman,
    /// AUR packages (paru).
    Paru,
    /// Windows packages (winget).
    Winget,
}

impl PackageManager {
    pub(crate) fn description(self, name: &str) -> String {
        format!("{name} ({self})")
    }

    /// Return the [`PackageProvider`] implementation for this manager.
    #[must_use]
    pub(crate) fn provider(self) -> &'static dyn PackageProvider {
        match self {
            Self::Pacman => &PacmanProvider,
            Self::Paru => &ParuProvider,
            Self::Winget => &WingetProvider,
        }
    }
}

impl std::fmt::Display for PackageManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.provider().name())
    }
}
