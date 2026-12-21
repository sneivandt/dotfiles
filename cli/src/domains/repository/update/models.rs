//! Domain types for the repository update task.
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UpdateTargetKind {
    Main,
    Overlay,
}

#[derive(Debug, Clone)]
pub(super) struct UpdateTarget {
    /// Target kind — controls human-readable labels and error messages.
    kind: UpdateTargetKind,
    /// Root directory of the repository.
    pub(super) root: PathBuf,
}

impl UpdateTarget {
    pub(super) const fn new(kind: UpdateTargetKind, root: PathBuf) -> Self {
        Self { kind, root }
    }

    pub(super) const fn description(&self) -> &'static str {
        match self.kind {
            UpdateTargetKind::Main => "repository",
            UpdateTargetKind::Overlay => "overlay repository",
        }
    }

    pub(super) fn reason(&self, reason: &str) -> String {
        match self.kind {
            UpdateTargetKind::Main => reason.to_string(),
            UpdateTargetKind::Overlay => format!("{reason} in {}", self.description()),
        }
    }

    pub(super) fn dry_run_action(&self) -> String {
        format!(
            "update {} · fast-forward available (local merge eligibility not checked)",
            self.description()
        )
    }
}

/// A repository whose HEAD is on a branch and whose worktree is clean, ready
/// to be considered for a pull.
#[derive(Debug, Clone)]
pub(crate) struct CheckedRepository {
    pub(super) target: UpdateTarget,
    pub(super) head_ref: String,
}

/// A repository and the exact commit eligible for a fast-forward.
#[derive(Debug)]
pub(super) struct RepositoryUpdatePlan<'a> {
    pub(super) repository: &'a CheckedRepository,
    pub(super) original_head: &'a str,
    pub(super) commit: Option<String>,
}

#[derive(Debug)]
pub(super) enum UpdateStatus {
    AlreadyCurrent,
    FastForward(String),
    Blocked(&'static str),
}
