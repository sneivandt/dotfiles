//! Pure resource plan/diff construction.
//!
//! This module maps observed [`ResourceState`] values plus processing options
//! into typed plans.  The plans are side-effect free: they can be unit-tested,
//! rendered for dry-run output, and then handed to the apply layer for mutation.

use super::mode::ProcessOpts;
use crate::engine::{PlannedState, ResourceState};

/// Planned operation for installing or updating one resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApplyOperation<P = ()> {
    /// Resource is already in the desired state.
    Noop,
    /// Resource should not be changed (benign mode skip).
    Skip {
        /// Human-readable reason for skipping the resource.
        reason: String,
    },
    /// Resource cannot be applied because its state is invalid or unknown.
    Fail {
        /// Human-readable reason why the resource cannot be applied.
        reason: String,
    },
    /// Resource should be applied.
    Apply {
        /// Human-facing verb for log and dry-run output.
        verb: &'static str,
        /// Existing value when replacing an incorrect resource.
        current: Option<String>,
        /// Whether apply errors should abort the enclosing task.
        bail_on_error: bool,
        /// Typed immutable convergence plan produced during discovery.
        plan: P,
    },
}

impl ApplyOperation<()> {
    /// Choose an apply operation from current state and processing options.
    ///
    /// This is the resource lifecycle state machine: it maps every combination
    /// of [`ResourceState`] × [`ProcessMode`](super::ProcessMode) to a concrete
    /// [`ApplyOperation`].
    #[must_use]
    pub(crate) fn from_state(state: &ResourceState, opts: &ProcessOpts) -> Self {
        Self::from_planned(PlannedState::from(state.clone()), opts)
    }
}

impl<P> ApplyOperation<P> {
    /// Choose an apply operation from discovered planned state and processing options.
    ///
    /// Consumes `state` by value so the discovered plan `P` moves directly into
    /// [`ApplyOperation::Apply`] without cloning.
    #[must_use]
    pub(crate) fn from_planned(state: PlannedState<P>, opts: &ProcessOpts) -> Self {
        let apply = |current, plan| Self::Apply {
            verb: opts.verb,
            current,
            bail_on_error: opts.mode.bail_on_error(),
            plan,
        };
        match state {
            PlannedState::Correct => Self::Noop,
            PlannedState::Invalid { reason } => Self::Fail { reason },
            PlannedState::Unknown { reason } => Self::Fail {
                reason: format!("state unknown: {reason}"),
            },
            PlannedState::Missing(plan) if opts.mode.fix_missing() => apply(None, plan),
            PlannedState::Missing(_) => Self::Skip {
                reason: "mode skips missing resources".into(),
            },
            PlannedState::Incorrect { current, plan } if opts.mode.fix_incorrect() => {
                apply(Some(current), plan)
            }
            PlannedState::Incorrect { .. } => Self::Skip {
                reason: "mode skips incorrect resources".into(),
            },
        }
    }

    /// Dry-run message for an apply operation, if the plan would mutate state.
    #[must_use]
    pub(crate) fn dry_run_message(&self, description: &str) -> Option<String> {
        match self {
            Self::Apply {
                verb,
                current: Some(current),
                ..
            } => Some(format!("{verb} {description} (currently {current})")),
            Self::Apply {
                verb,
                current: None,
                ..
            } => Some(format!("{verb} {description}")),
            Self::Noop | Self::Skip { .. } | Self::Fail { .. } => None,
        }
    }
}

/// Planned operation for removing one resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemoveOperation {
    /// Resource is absent, not managed by us, or otherwise does not need removal.
    Noop,
    /// Resource ownership cannot be verified, so removal fails safely.
    Fail {
        /// Human-readable reason why removal cannot proceed.
        reason: String,
    },
    /// Resource should be removed.
    Remove {
        /// Human-facing verb for log and dry-run output.
        verb: &'static str,
    },
}

impl RemoveOperation {
    /// Choose a remove operation from current state.
    #[must_use]
    pub(crate) fn from_state(state: &ResourceState, verb: &'static str) -> Self {
        match state {
            ResourceState::Correct => Self::Remove { verb },
            ResourceState::Unknown { reason } => Self::Fail {
                reason: format!("state unknown ({reason})"),
            },
            ResourceState::Missing
            | ResourceState::Incorrect { .. }
            | ResourceState::Invalid { .. } => Self::Noop,
        }
    }

    /// Dry-run message for a remove operation, if the plan would mutate state.
    #[must_use]
    pub(crate) fn dry_run_message(&self, description: &str) -> Option<String> {
        match self {
            Self::Remove { verb } => Some(format!("{verb} {description}")),
            Self::Noop | Self::Fail { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ProcessMode, ProcessOpts};

    #[test]
    fn state_machine_matrix_covers_every_mode_and_state() {
        let cases = [
            (ProcessMode::Strict, true, true),
            (ProcessMode::Lenient, true, true),
            (ProcessMode::InstallMissing, false, true),
            (ProcessMode::FixExisting, true, false),
        ];

        for (mode, fixes_incorrect, fixes_missing) in cases {
            let opts = ProcessOpts {
                verb: "install",
                mode,
                sequential: false,
            };
            let plan_for = |state: &ResourceState| ApplyOperation::from_state(state, &opts);

            assert_eq!(
                plan_for(&ResourceState::Correct),
                ApplyOperation::Noop,
                "mode {mode:?}, state Correct",
            );
            assert_eq!(
                plan_for(&ResourceState::Invalid {
                    reason: "invalid target".to_string(),
                }),
                ApplyOperation::Fail {
                    reason: "invalid target".to_string(),
                },
                "mode {mode:?}, state Invalid",
            );
            assert_eq!(
                plan_for(&ResourceState::Unknown {
                    reason: "tool missing".to_string(),
                }),
                ApplyOperation::Fail {
                    reason: "state unknown: tool missing".to_string(),
                },
                "mode {mode:?}, state Unknown",
            );
            assert_eq!(
                plan_for(&ResourceState::Missing),
                if fixes_missing {
                    ApplyOperation::Apply {
                        verb: "install",
                        current: None,
                        bail_on_error: mode.bail_on_error(),
                        plan: (),
                    }
                } else {
                    ApplyOperation::Skip {
                        reason: "mode skips missing resources".to_string(),
                    }
                },
                "mode {mode:?}, state Missing",
            );
            assert_eq!(
                plan_for(&ResourceState::Incorrect {
                    current: "old".to_string(),
                }),
                if fixes_incorrect {
                    ApplyOperation::Apply {
                        verb: "install",
                        current: Some("old".to_string()),
                        bail_on_error: mode.bail_on_error(),
                        plan: (),
                    }
                } else {
                    ApplyOperation::Skip {
                        reason: "mode skips incorrect resources".to_string(),
                    }
                },
                "mode {mode:?}, state Incorrect",
            );
        }
    }

    #[test]
    fn from_planned_moves_non_clone_plan_without_cloning() {
        #[derive(Debug, PartialEq, Eq)]
        struct UniquePlan(&'static str);

        let missing = ApplyOperation::from_planned(
            PlannedState::Missing(UniquePlan("create-payload")),
            &ProcessOpts::strict("install"),
        );
        assert_eq!(
            missing,
            ApplyOperation::Apply {
                verb: "install",
                current: None,
                bail_on_error: true,
                plan: UniquePlan("create-payload"),
            }
        );

        let incorrect = ApplyOperation::from_planned(
            PlannedState::Incorrect {
                current: "stale".into(),
                plan: UniquePlan("update-payload"),
            },
            &ProcessOpts::lenient("configure"),
        );
        assert_eq!(
            incorrect,
            ApplyOperation::Apply {
                verb: "configure",
                current: Some("stale".into()),
                bail_on_error: false,
                plan: UniquePlan("update-payload"),
            }
        );

        let skipped = ApplyOperation::from_planned(
            PlannedState::Missing(UniquePlan("unused")),
            &ProcessOpts::fix_existing("configure"),
        );
        assert_eq!(
            skipped,
            ApplyOperation::Skip {
                reason: "mode skips missing resources".into(),
            }
        );
    }

    #[test]
    fn apply_plan_noops_for_correct_state() {
        let plan =
            ApplyOperation::from_state(&ResourceState::Correct, &ProcessOpts::strict("install"));

        assert_eq!(plan, ApplyOperation::Noop);
        assert!(plan.dry_run_message("thing").is_none());
    }

    #[test]
    fn apply_plan_captures_missing_apply_verb_and_bail_mode() {
        let plan =
            ApplyOperation::from_state(&ResourceState::Missing, &ProcessOpts::strict("install"));

        assert_eq!(
            plan,
            ApplyOperation::Apply {
                verb: "install",
                current: None,
                bail_on_error: true,
                plan: (),
            }
        );
        assert_eq!(
            plan.dry_run_message("thing").unwrap(),
            "install thing".to_string()
        );
    }

    #[test]
    fn apply_plan_captures_incorrect_current_value() {
        let plan = ApplyOperation::from_state(
            &ResourceState::Incorrect {
                current: "old".to_string(),
            },
            &ProcessOpts::lenient("replace"),
        );

        assert_eq!(
            plan,
            ApplyOperation::Apply {
                verb: "replace",
                current: Some("old".to_string()),
                bail_on_error: false,
                plan: (),
            }
        );
        assert_eq!(
            plan.dry_run_message("thing").unwrap(),
            "replace thing (currently old)".to_string()
        );
    }

    #[test]
    fn remove_plan_removes_only_correct_resources() {
        let plan = RemoveOperation::from_state(&ResourceState::Correct, "unlink");

        assert_eq!(plan, RemoveOperation::Remove { verb: "unlink" });
        assert_eq!(
            plan.dry_run_message("thing").unwrap(),
            "unlink thing".to_string()
        );
    }

    #[test]
    fn remove_plan_noops_for_unmanaged_resources() {
        let plan = RemoveOperation::from_state(&ResourceState::Missing, "unlink");

        assert_eq!(plan, RemoveOperation::Noop);
    }

    #[test]
    fn remove_plan_fails_unknown_resources() {
        let plan = RemoveOperation::from_state(
            &ResourceState::Unknown {
                reason: "tool missing".to_string(),
            },
            "unlink",
        );

        assert_eq!(
            plan,
            RemoveOperation::Fail {
                reason: "state unknown (tool missing)".to_string()
            }
        );
    }
}
