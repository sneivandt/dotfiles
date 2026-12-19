//! Result and statistics types for task execution.

/// Outcome of processing one item in a batch task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemOutcome {
    Changed,
    AlreadyOk,
    Skipped,
    Unmet,
    Failed,
}

/// Result of a single task execution.
///
/// # Examples
///
/// ```
/// use dotfiles_cli::testing::tasks::{TaskResult, TaskStats};
///
/// let ok = TaskResult::Ok;
/// let changed = TaskResult::Batch(TaskStats::changed_with_message("installed 1 package"));
/// let na = TaskResult::NotApplicable("nothing configured".into());
/// let skipped = TaskResult::skipped("not on arch");
/// let unmet = TaskResult::unmet("missing authentication");
/// let failed = TaskResult::Failed("git pull failed".into());
///
/// assert!(matches!(ok, TaskResult::Ok));
/// assert!(matches!(changed, TaskResult::Batch(_)));
/// assert!(matches!(na, TaskResult::NotApplicable(_)));
/// assert!(matches!(skipped, TaskResult::Skipped { .. }));
/// assert!(matches!(unmet, TaskResult::Unmet { .. }));
/// assert!(matches!(failed, TaskResult::Failed(_)));
/// ```
#[derive(Debug, Clone)]
#[must_use]
pub enum TaskResult {
    /// Task completed successfully.
    Ok,
    /// Task identified work for a dry run, but cannot quantify concrete changes.
    DryRun,
    /// Validation check completed successfully.
    CheckPassed,
    /// Task is not applicable (e.g., no config matched the active profile).
    NotApplicable(String),
    /// Task was explicitly skipped (e.g., running on a different platform, detached HEAD).
    ///
    /// Skipped indicates a deliberate decision not to act.  Use [`Unmet`] when
    /// applicable work could not converge, or [`Failed`] when the task attempted
    /// work but did not succeed.
    ///
    /// [`Unmet`]: Self::Unmet
    /// [`Failed`]: Self::Failed
    Skipped {
        /// Human-readable explanation shown on the task status row.
        reason: String,
    },
    /// Applicable work could not converge due to a missing capability,
    /// prerequisite, or authentication.
    ///
    /// Blocks dependents and fails the run under `require_complete`.
    Unmet {
        /// Human-readable explanation shown on the task status row.
        reason: String,
    },
    /// Task attempted work but encountered a non-fatal failure.
    ///
    /// Unlike [`Skipped`], this variant means the task tried to do something
    /// and did not succeed.  The run continues, but the outcome is recorded
    /// as a failure for visibility.
    ///
    /// [`Skipped`]: Self::Skipped
    Failed(String),
    /// Task processed a batch of actions with structured counters.
    Batch(TaskStats),
}

impl TaskResult {
    /// Deliberately skip work without making the run incomplete.
    pub fn skipped(reason: impl Into<String>) -> Self {
        Self::Skipped {
            reason: reason.into(),
        }
    }

    /// Report applicable work that could not be converged.
    pub fn unmet(reason: impl Into<String>) -> Self {
        Self::Unmet {
            reason: reason.into(),
        }
    }
}

/// Counters for batch tasks that process many items.
///
/// Provides consistent summary logging across all tasks.
///
/// # Examples
///
/// ```
/// use dotfiles_cli::testing::tasks::TaskStats;
///
/// let stats = TaskStats::new().with_changed(3).with_already_ok(10);
///
/// assert_eq!(stats.summary(false), "3 changed, 10 already ok");
/// assert_eq!(stats.summary(true), "3 would change, 10 already ok");
/// ```
///
/// When items are skipped, unmet, or fail non-fatally, the summary includes the counts:
///
/// ```
/// use dotfiles_cli::testing::tasks::TaskStats;
///
/// let stats = TaskStats::changed().with_already_ok(2).with_skipped(3).with_failed(1).with_unmet(2);
/// assert_eq!(
///     stats.summary(false),
///     "1 changed, 2 already ok, 3 skipped, 2 unmet, 1 failed"
/// );
/// ```
#[derive(Debug, Clone, Default)]
pub struct TaskStats {
    /// Number of items changed or applied.
    changed: u32,
    /// Number of items already in the correct state.
    already_ok: u32,
    /// Number of items deliberately skipped due to inapplicability.
    skipped: u32,
    /// Number of applicable items that could not converge.
    unmet: u32,
    /// Number of items that failed without aborting the enclosing task.
    failed: u32,
    /// Optional domain-specific summary for this batch.
    message: Option<String>,
}

impl TaskStats {
    /// Create a new empty stats counter.
    ///
    /// # Examples
    ///
    /// ```
    /// use dotfiles_cli::testing::tasks::TaskStats;
    ///
    /// let stats = TaskStats::new();
    /// assert_eq!(stats.changed_count(), 0);
    /// assert_eq!(stats.already_ok_count(), 0);
    /// assert_eq!(stats.skipped_count(), 0);
    /// assert_eq!(stats.unmet_count(), 0);
    /// assert_eq!(stats.failed_count(), 0);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the number of changed or planned items.
    #[must_use]
    pub const fn with_changed(mut self, changed: u32) -> Self {
        self.changed = changed;
        self
    }

    /// Set the number of already-correct items.
    #[must_use]
    pub const fn with_already_ok(mut self, already_ok: u32) -> Self {
        self.already_ok = already_ok;
        self
    }

    /// Set the number of deliberately skipped items.
    #[must_use]
    pub const fn with_skipped(mut self, skipped: u32) -> Self {
        self.skipped = skipped;
        self
    }

    /// Set the number of failed items.
    #[must_use]
    pub const fn with_failed(mut self, failed: u32) -> Self {
        self.failed = failed;
        self
    }

    /// Set the count of applicable items that could not converge.
    #[must_use]
    pub const fn with_unmet(mut self, unmet: u32) -> Self {
        self.unmet = unmet;
        self
    }

    /// Create stats representing one changed item.
    #[must_use]
    pub const fn changed() -> Self {
        Self {
            changed: 1,
            already_ok: 0,
            skipped: 0,
            unmet: 0,
            failed: 0,
            message: None,
        }
    }

    /// Create stats representing one changed item with a descriptive summary.
    pub fn changed_with_message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
            ..Self::changed()
        }
    }

    /// Attach a domain-specific summary message.
    #[must_use]
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Number of changed items.
    #[must_use]
    pub const fn changed_count(&self) -> u32 {
        self.changed
    }

    /// Number of already-correct items.
    #[must_use]
    pub const fn already_ok_count(&self) -> u32 {
        self.already_ok
    }

    /// Number of deliberately skipped items.
    #[must_use]
    pub const fn skipped_count(&self) -> u32 {
        self.skipped
    }

    /// Number of applicable items that could not converge.
    #[must_use]
    pub const fn unmet_count(&self) -> u32 {
        self.unmet
    }

    /// Number of failed items.
    #[must_use]
    pub const fn failed_count(&self) -> u32 {
        self.failed
    }

    /// Optional domain-specific summary message.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Record one item outcome, saturating its counter.
    pub(crate) const fn record(&mut self, outcome: ItemOutcome) {
        match outcome {
            ItemOutcome::Changed => self.changed = self.changed.saturating_add(1),
            ItemOutcome::AlreadyOk => self.already_ok = self.already_ok.saturating_add(1),
            ItemOutcome::Skipped => self.skipped = self.skipped.saturating_add(1),
            ItemOutcome::Unmet => self.unmet = self.unmet.saturating_add(1),
            ItemOutcome::Failed => self.failed = self.failed.saturating_add(1),
        }
    }

    /// Format the summary string (e.g. "3 changed, 10 already ok, 1 skipped").
    ///
    /// # Examples
    ///
    /// ```
    /// use dotfiles_cli::testing::tasks::TaskStats;
    ///
    /// let stats = TaskStats::new().with_changed(5).with_already_ok(12);
    /// assert_eq!(stats.summary(false), "5 changed, 12 already ok");
    /// assert_eq!(stats.summary(true), "5 would change, 12 already ok");
    /// ```
    #[must_use]
    pub fn summary(&self, dry_run: bool) -> String {
        let verb = if dry_run { "would change" } else { "changed" };
        let mut parts = vec![
            format!("{} {verb}", self.changed),
            format!("{} already ok", self.already_ok),
        ];
        if self.skipped > 0 {
            parts.push(format!("{} skipped", self.skipped));
        }
        if self.unmet > 0 {
            parts.push(format!("{} unmet", self.unmet));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        parts.join(", ")
    }

    /// Merge another stats delta into this one, saturating each counter.
    pub const fn merge(&mut self, other: &Self) {
        self.changed = self.changed.saturating_add(other.changed);
        self.already_ok = self.already_ok.saturating_add(other.already_ok);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.unmet = self.unmet.saturating_add(other.unmet);
        self.failed = self.failed.saturating_add(other.failed);
    }

    /// Return these counters as a structured task result.
    pub const fn finish(self) -> TaskResult {
        TaskResult::Batch(self)
    }
}
