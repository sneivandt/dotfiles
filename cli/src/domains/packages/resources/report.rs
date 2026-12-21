//! Package installation outcome reporting.

use crate::engine::{BatchCompletion, BatchReport, ItemOutcome, TaskStats};
use crate::infra::exec::ExecError;

/// Per-package installation failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PackageInstallFailure {
    /// Package name or ID that failed to install.
    pub package: String,
    /// Human-readable failure reason.
    pub reason: String,
}

/// Outcome of installing a set of missing packages.
#[derive(Debug, Default)]
pub(crate) struct PackageInstallReport {
    stats: TaskStats,
    pending_reboot: Vec<String>,
    failures: Vec<PackageInstallFailure>,
}

impl PackageInstallReport {
    pub(crate) const fn stats(&self) -> &TaskStats {
        &self.stats
    }

    /// Per-package install failures.
    #[must_use]
    pub(crate) fn failures(&self) -> &[PackageInstallFailure] {
        &self.failures
    }

    pub(crate) fn pending_reboot(&self) -> &[String] {
        &self.pending_reboot
    }

    /// Whether any package failed.
    #[must_use]
    pub(crate) const fn has_failures(&self) -> bool {
        !self.failures.is_empty()
    }

    pub(super) fn stopped(
        self,
        mut error: anyhow::Error,
        interrupted: usize,
        not_attempted: usize,
    ) -> anyhow::Error {
        let completion = if !self.has_failures() && ExecError::is_cancellation(&error) {
            BatchCompletion::Interrupted
        } else {
            BatchCompletion::Failed
        };
        let report = BatchReport::new(
            self.stats,
            completion,
            u32::try_from(interrupted).unwrap_or(u32::MAX),
            u32::try_from(not_attempted).unwrap_or(u32::MAX),
        );
        for failure in self.failures {
            error = error.context(format!("{}: {}", failure.package, failure.reason));
        }
        for package in self.pending_reboot {
            error = error.context(format!("{package} requires a reboot to finish installing"));
        }
        error.context(report)
    }

    pub(super) fn record_applied(&mut self, pending_reboot: Option<String>) {
        self.stats.record(ItemOutcome::Changed);
        self.pending_reboot.extend(pending_reboot);
    }

    pub(super) fn record_already_correct(&mut self) {
        self.stats.record(ItemOutcome::AlreadyOk);
    }

    pub(super) fn record_skipped(&mut self) {
        self.stats.record(ItemOutcome::Skipped);
    }

    pub(super) fn record_failure(&mut self, package: String, reason: String) {
        self.stats.record(ItemOutcome::Failed);
        self.failures
            .push(PackageInstallFailure { package, reason });
    }
}
