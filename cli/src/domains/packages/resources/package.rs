//! Package inventory, transaction verification and individual install accounting.

use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Context as _, Result};

use crate::engine::ResourceChange;
use crate::infra::exec::{CommandSpec, ExecError, Executor};

use super::super::PARU_EXECUTABLE;
use super::report::PackageInstallReport;
use super::{pacman, winget};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PackageManager {
    Pacman,
    Paru,
    Winget,
}

impl PackageManager {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Paru => "paru",
            Self::Winget => "winget",
        }
    }

    pub(crate) fn description(self, name: &str) -> String {
        format!("{name} ({self})")
    }

    pub(crate) fn query_installed(self, executor: &dyn Executor) -> Result<InstalledPackages> {
        match self {
            Self::Pacman => pacman::query_installed(executor),
            Self::Paru => {
                pacman::query_installed(executor).context("querying installed paru packages")
            }
            Self::Winget => winget::query_installed(executor),
        }
    }

    /// Announce packages before each installer or solver transaction. Verify
    /// started native transactions even after nonzero exits and timeouts.
    pub(crate) fn install_missing(
        self,
        names: &[&str],
        executor: &dyn Executor,
        progress: &dyn Fn(&str),
    ) -> Result<PackageInstallReport> {
        if names.is_empty() {
            return Ok(PackageInstallReport::default());
        }
        let command = match self {
            Self::Pacman => pacman::install_command(names, executor)?,
            Self::Paru => CommandSpec::new(PARU_EXECUTABLE)
                .args(&["-S", "--needed", "--noconfirm"])
                .args(names),
            Self::Winget => {
                return install_individually(names, progress, |name| {
                    winget::install(name, executor)
                });
            }
        };
        for name in names {
            progress(name);
        }
        let failure = match executor.execute(command) {
            Ok(_) => None,
            Err(error @ (ExecError::NonZero { .. } | ExecError::TimedOut { .. })) => Some(error),
            Err(error) => return Err(error.into()),
        };
        let installed = match self.query_installed(executor) {
            Ok(installed) => installed,
            Err(cause) => {
                return Err(unverified_batch(cause, failure, names.len()));
            }
        };
        reconcile_batch(names, &installed, failure)
    }
}

pub(super) fn install_individually(
    names: &[&str],
    progress: &dyn Fn(&str),
    mut install: impl FnMut(&str) -> Result<(ResourceChange, bool)>,
) -> Result<PackageInstallReport> {
    let mut report = PackageInstallReport::default();
    for (index, &name) in names.iter().enumerate() {
        progress(name);
        match install(name) {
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

impl std::fmt::Display for PackageManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
