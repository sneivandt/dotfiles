//! Core resource traits and lifecycle result types.

use std::result::Result;

use super::ResourceError;

/// Result type returned by [`Resource`] operations (`apply`/`remove`) and by
/// resource state discovery.
///
/// The error half is the typed [`ResourceError`], so the orchestration layer
/// can classify failures (see [`ResourceError::category`]) without
/// downcasting. Helper errors that have no dedicated variant flow through
/// [`ResourceError::Other`], which preserves their context chain and still
/// recovers the original category on round-trip.
pub(crate) type ResourceResult<T> = Result<T, ResourceError>;

/// Interface for resources that can be described, applied, and removed.
///
/// State discovery is intentionally separate from this trait. The engine uses
/// a state-discovery function to determine whether each resource is already
/// in the desired state. Intrinsic checks and checks against a shared batch
/// cache use the same orchestration path.
pub trait Resource {
    /// Shared state held exclusively from discovery through preview/apply/remove.
    ///
    /// Cached discovery must not pre-read claimed mutable state before dispatch.
    /// Inside a claimed task, these must be a subset of the task's claims.
    fn access_claims(&self) -> Vec<crate::engine::AccessClaim> {
        vec![]
    }

    /// Human-readable description of this resource.
    fn description(&self) -> String;

    /// Return a user-visible warning that must be emitted immediately before
    /// applying this resource.
    ///
    /// Resources should override this when applying the current state can
    /// irreversibly discard user data. The default is no warning.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource cannot safely determine
    /// whether applying it is destructive.
    fn pre_apply_warning(&self) -> ResourceResult<Option<String>> {
        Ok(None)
    }

    /// Return optional read-only preview lines describing the planned change
    /// during `--dry-run --verbose`.
    ///
    /// Called only in dry-run mode for resources that would be applied when
    /// debug logging is active. Implementations must remain strictly read-only
    /// and return `None` when the destination cannot be inspected without
    /// elevated privileges.
    fn dry_run_preview(&self) -> Option<Vec<String>> {
        None
    }

    /// Apply the resource change.
    ///
    /// This method should:
    /// - Create parent directories if needed
    /// - Update the resource to match the desired state
    /// - Return the appropriate `ResourceChange` result
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource cannot be applied due to I/O
    /// failures, permission issues, invalid paths, or other system errors.
    fn apply(&self) -> ResourceResult<ResourceChange>;
}

/// State-checking extension for resources that can inspect themselves.
///
/// The engine calls this method through its shared state-discovery function.
pub trait IntrinsicState: Resource {
    /// Check the current state of the resource.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource state
    /// cannot be determined due to I/O failures, permission issues, or other
    /// system errors. Returning the typed error (rather than `anyhow::Error`)
    /// keeps [`ResourceError::category`]
    /// available to the orchestration layer without downcasting.
    fn current_state(&self) -> ResourceResult<ResourceState>;
}

/// A [`Resource`] that can also be removed, undoing a previous `apply()`.
///
/// Removability is a property of the resource type, not of a particular run, so
/// it is expressed as a separate trait rather than a defaulted method that
/// fails at runtime. The removal entry points in the orchestration layer
/// require this bound, which makes "this resource cannot be removed" a
/// compile error at the call site instead of a failed task.
pub(crate) trait RemovableResource: Resource {
    /// Human-readable subject for removal actions.
    ///
    /// Override when removal has different effects from applying the resource.
    fn removal_description(&self) -> String {
        self.description()
    }

    /// Inspect removal eligibility, which can differ from apply state.
    ///
    /// # Errors
    ///
    /// Returns a resource error when removal eligibility cannot be determined.
    fn removal_state(&self) -> ResourceResult<ResourceState>
    where
        Self: IntrinsicState,
    {
        self.current_state()
    }

    /// Whether removal must run when the managed target is already missing.
    ///
    /// Most resources are already removed in that state. Resources that
    /// materialize separate source content during uninstall can override this.
    fn remove_when_missing(&self) -> bool {
        false
    }

    /// Remove the resource, undoing a previous `apply()`.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource cannot be removed due to I/O
    /// failures, permission issues, or other system errors.
    fn remove(&self) -> ResourceResult<ResourceChange>;
}

/// A [`Resource`] whose discovery produces a typed immutable plan `Self::Plan`
/// consumed directly by pre-apply warnings, dry-run preview, and apply.
///
/// Use this when computing desired state or diffs is expensive or error-prone
/// and would otherwise be repeated between state inspection, preview, and apply.
/// Simple resources should continue implementing [`IntrinsicState`] +
/// [`Resource`].
pub(crate) trait PlannedResource: Resource {
    /// Immutable plan produced by discovery and consumed by preview/apply.
    type Plan: Send;

    /// Inspect the current system state and compute any convergence plan once.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource state or convergence plan
    /// cannot be determined due to I/O failures, permission issues, or other
    /// system errors.
    fn discover(&self) -> ResourceResult<PlannedState<Self::Plan>>;

    /// Return a user-visible warning that must be emitted immediately before
    /// applying the discovered plan.
    ///
    /// Defaults to delegating to [`Resource::pre_apply_warning`].
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the resource cannot safely determine
    /// whether applying the plan is destructive.
    fn pre_apply_warning_plan(&self, _plan: &Self::Plan) -> ResourceResult<Option<String>> {
        self.pre_apply_warning()
    }

    /// Return optional read-only preview lines describing the planned change
    /// during `--dry-run --verbose`, reusing the discovered plan.
    ///
    /// Defaults to delegating to [`Resource::dry_run_preview`].
    fn dry_run_preview_plan(&self, _plan: &Self::Plan) -> Option<Vec<String>> {
        self.dry_run_preview()
    }

    /// Apply the discovered plan.
    ///
    /// Implementations remain responsible for any safety revalidation
    /// immediately before mutation (for example, TOCTOU baseline checks).
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if applying the plan fails due to I/O
    /// failures, permission issues, invalid paths, or other system errors.
    fn apply_plan(&self, plan: Self::Plan) -> ResourceResult<ResourceChange>;
}

/// Discover a [`PlannedResource`]'s convergence plan and apply it in one call.
///
/// Useful for implementing [`Resource::apply`] on [`PlannedResource`] types
/// that are also invoked directly in unit tests or through
/// [`RemovableResource`].
///
/// # Errors
///
/// Returns a [`ResourceError`] if discovery fails, if the discovered state is
/// [`PlannedState::Invalid`] or [`PlannedState::Unknown`], or if applying the
/// plan fails.
pub(crate) fn apply_discovered<R: PlannedResource>(resource: &R) -> ResourceResult<ResourceChange> {
    match resource.discover()? {
        PlannedState::Missing(plan) | PlannedState::Incorrect { plan, .. } => {
            resource.apply_plan(plan)
        }
        PlannedState::Correct => Ok(ResourceChange::AlreadyCorrect),
        PlannedState::Invalid { reason } => Err(ResourceError::conflicting_state(
            resource.description(),
            "a valid resource state",
            reason,
        )),
        PlannedState::Unknown { reason } => Err(ResourceError::conflicting_state(
            resource.description(),
            "a known resource state",
            format!("state unknown: {reason}"),
        )),
    }
}

/// Discovered resource state carrying an immutable plan `P` for mutations.
///
/// Resources that implement [`PlannedResource`] compute their desired state and
/// diff once during discovery, then hand the exact discovered plan to pre-apply
/// warnings, dry-run preview, and apply without rediscovering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlannedState<P> {
    /// The resource does not exist yet and should be created according to `P`.
    Missing(P),
    /// The resource already matches its desired state; no action needed.
    Correct,
    /// The resource exists in a different state and should converge using `plan`.
    Incorrect {
        /// Human-readable description of the current divergent state.
        current: String,
        /// Typed immutable convergence plan produced during discovery.
        plan: P,
    },
    /// The resource is misconfigured or invalid and cannot converge.
    Invalid {
        /// Human-readable explanation of why the resource is invalid.
        reason: String,
    },
    /// Current state could not be determined (fail-closed).
    Unknown {
        /// Human-readable explanation of why discovery was inconclusive.
        reason: String,
    },
}

impl<P> std::fmt::Display for PlannedState<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(_) => write!(f, "missing"),
            Self::Correct => write!(f, "correct"),
            Self::Incorrect { current, .. } => write!(f, "incorrect (current: {current})"),
            Self::Invalid { reason } => write!(f, "invalid ({reason})"),
            Self::Unknown { reason } => write!(f, "unknown ({reason})"),
        }
    }
}

impl From<ResourceState> for PlannedState<()> {
    fn from(state: ResourceState) -> Self {
        match state {
            ResourceState::Missing => Self::Missing(()),
            ResourceState::Correct => Self::Correct,
            ResourceState::Incorrect { current } => Self::Incorrect { current, plan: () },
            ResourceState::Invalid { reason } => Self::Invalid { reason },
            ResourceState::Unknown { reason } => Self::Unknown { reason },
        }
    }
}

impl<P> From<PlannedState<P>> for ResourceState {
    fn from(state: PlannedState<P>) -> Self {
        match state {
            PlannedState::Missing(_) => Self::Missing,
            PlannedState::Correct => Self::Correct,
            PlannedState::Incorrect { current, .. } => Self::Incorrect { current },
            PlannedState::Invalid { reason } => Self::Invalid { reason },
            PlannedState::Unknown { reason } => Self::Unknown { reason },
        }
    }
}

impl<P> From<&PlannedState<P>> for ResourceState {
    fn from(state: &PlannedState<P>) -> Self {
        match state {
            PlannedState::Missing(_) => Self::Missing,
            PlannedState::Correct => Self::Correct,
            PlannedState::Incorrect { current, .. } => Self::Incorrect {
                current: current.clone(),
            },
            PlannedState::Invalid { reason } => Self::Invalid {
                reason: reason.clone(),
            },
            PlannedState::Unknown { reason } => Self::Unknown {
                reason: reason.clone(),
            },
        }
    }
}

/// State of a resource (file, registry entry, etc.).
///
/// # Examples
///
/// ```
/// use dotfiles_cli::testing::resources::ResourceState;
///
/// let missing = ResourceState::Missing;
/// let correct = ResourceState::Correct;
/// let wrong = ResourceState::Incorrect { current: "/other/path".into() };
/// let skip = ResourceState::Invalid { reason: "target is a directory".into() };
/// let unknown = ResourceState::Unknown { reason: "SHELL not set".into() };
///
/// assert_ne!(missing, correct);
/// assert_eq!(correct, ResourceState::Correct);
/// assert_ne!(unknown, missing);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceState {
    /// Resource does not exist or is not present.
    Missing,
    /// Resource exists and matches the desired state.
    Correct,
    /// Resource exists but does not match the desired state.
    Incorrect {
        /// The current value of the resource.
        current: String,
    },
    /// Resource cannot be applied (e.g., target is a directory that shouldn't be removed).
    Invalid {
        /// Reason why the resource cannot be applied.
        reason: String,
    },
    /// Resource state cannot be determined (e.g., detection tool unavailable).
    ///
    /// Unlike [`Missing`], this variant does not imply the resource needs to be
    /// created — it means the engine genuinely cannot tell what the current state
    /// is. The processing engine skips `Unknown` resources rather than applying
    /// them, and logs the reason so the operator can investigate.
    ///
    /// [`Missing`]: Self::Missing
    Unknown {
        /// Reason why the state could not be determined.
        reason: String,
    },
}

impl std::fmt::Display for ResourceState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "missing"),
            Self::Correct => write!(f, "correct"),
            Self::Incorrect { current } => write!(f, "incorrect (current: {current})"),
            Self::Invalid { reason } => write!(f, "invalid ({reason})"),
            Self::Unknown { reason } => write!(f, "unknown ({reason})"),
        }
    }
}

/// Result of applying a resource change.
///
/// # Examples
///
/// ```
/// use dotfiles_cli::testing::resources::ResourceChange;
///
/// let applied = ResourceChange::Applied;
/// let noop = ResourceChange::AlreadyCorrect;
/// let skipped = ResourceChange::skipped("source missing");
/// let unmet = ResourceChange::unmet("requires authentication");
///
/// assert_eq!(applied, ResourceChange::Applied);
/// assert_ne!(applied, noop);
/// assert_ne!(skipped, unmet);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceChange {
    /// A mutation was performed to converge the resource.
    Applied,
    /// The resource was already in the desired state.
    AlreadyCorrect,
    /// Benign skip (platform/mode/safety guard); work is satisfied.
    Skipped {
        /// Human-readable reason for skipping.
        reason: String,
    },
    /// Applicable work could not converge due to a missing capability,
    /// prerequisite, or authentication; blocks dependents and fails under
    /// `require_complete`.
    Unmet {
        /// Human-readable reason why the work remains unmet.
        reason: String,
    },
}

impl ResourceChange {
    /// A benign skip that leaves the work satisfied.
    ///
    /// Use this when the resource deliberately did nothing — the platform does
    /// not support it, or applying would destroy user data.
    #[must_use]
    pub fn skipped(reason: impl Into<String>) -> Self {
        Self::Skipped {
            reason: reason.into(),
        }
    }

    /// Applicable work that could not converge due to a missing capability,
    /// prerequisite, or authentication.
    ///
    /// Blocks dependents and fails the run under `require_complete`.
    #[must_use]
    pub fn unmet(reason: impl Into<String>) -> Self {
        Self::Unmet {
            reason: reason.into(),
        }
    }
}
