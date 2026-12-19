//! Generic lifecycle for idempotent multi-step operations.
//!
//! Operations cover task bodies that are still checkable and idempotent, but do
//! not fit the one-resource check/apply shape. Examples include repository
//! synchronization, generated files, and tool-driven workflows.

use anyhow::Result;

use super::context::Context;
use super::stats::{TaskResult, TaskStats};
use crate::infra::logging::OutputExt as _;

/// Current lifecycle state and immutable execution plan for an [`Operation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OperationState<Plan> {
    /// The operation's desired post-condition is already satisfied.
    Complete {
        /// Count of already-correct items for operations that report batches.
        already_ok: Option<u32>,
    },
    /// The operation should run to converge state.
    NeedsRun {
        /// Immutable data discovered while checking current state.
        plan: Plan,
    },
    /// The operation cannot safely run right now.
    Blocked {
        /// Human-readable reason the operation is blocked.
        reason: String,
    },
    /// The operation does not apply to this environment.
    NotApplicable {
        /// Human-readable reason the operation is not applicable.
        reason: String,
    },
}

impl<Plan> OperationState<Plan> {
    /// Create a [`NeedsRun`](Self::NeedsRun) state.
    pub(crate) const fn needs_run(plan: Plan) -> Self {
        Self::NeedsRun { plan }
    }

    /// Create a [`Blocked`](Self::Blocked) state.
    pub(crate) fn blocked(reason: impl Into<String>) -> Self {
        Self::Blocked {
            reason: reason.into(),
        }
    }

    /// Create a [`NotApplicable`](Self::NotApplicable) state.
    pub(crate) fn not_applicable(reason: impl Into<String>) -> Self {
        Self::NotApplicable {
            reason: reason.into(),
        }
    }
}

/// Idempotent, checkable task body that does not fit the [`Resource`](crate::engine::Resource)
/// model.
pub(crate) trait Operation {
    /// Immutable data discovered during state inspection and consumed by
    /// preview or apply.
    type Plan;

    /// Inspect current state without mutating anything.
    ///
    /// Implementations that invoke opaque external scripts can only enforce
    /// this contract cooperatively. In particular, overlay scripts must honor
    /// their documented `--check` mode.
    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>>;

    /// Preview the change for dry-run mode.
    ///
    /// External scripts must honor their documented dry-run argument because
    /// the engine cannot sandbox or otherwise prevent script-side mutations.
    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult>;

    /// Apply the operation after [`current_state`](Self::current_state) reports
    /// [`OperationState::NeedsRun`].
    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult>;
}

/// Execute an [`Operation`] using the standard check → dry-run → apply order.
///
/// # Errors
///
/// Returns an error if state discovery, dry-run preview, or apply fails.
pub(crate) fn process_operation(ctx: &Context, operation: &impl Operation) -> Result<TaskResult> {
    let state = operation.current_state(ctx)?;
    match state {
        OperationState::Complete { already_ok } => {
            ctx.log().debug("already complete");
            Ok(already_ok.map_or(TaskResult::Ok, |count| {
                TaskStats::new().with_already_ok(count).finish()
            }))
        }
        OperationState::NotApplicable { reason } => Ok(TaskResult::NotApplicable(reason)),
        OperationState::Blocked { reason } => Ok(TaskResult::unmet(reason)),
        OperationState::NeedsRun { plan } if ctx.dry_run() => operation.preview(ctx, &plan),
        OperationState::NeedsRun { plan } => operation.apply(ctx, &plan),
    }
}

#[cfg(test)]
#[path = "tests/operation.rs"]
mod tests;
