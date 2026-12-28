//! Execution engine: resource processing, dependency graphs, and task orchestration.
//!
//! This module is split into sub-modules:
//!
//! - [`apply`] — single-resource processing (`process_single`, `apply_resource`, `remove_single`)
//! - [`context`] — shared execution context for tasks
//! - [`graph`] — task dependency graph and cycle detection
//! - [`mode`] — processing strategy and action types
//! - [`orchestrate`] — top-level resource orchestration (sequential / parallel dispatch)
//! - [`parallel`] — Rayon-based parallel processing helpers
//! - [`plan`] — pure resource plan/diff construction
//! - [`stats`] — result and statistics types
//! - [`scheduler`] — dependency-driven parallel task scheduling

mod access;
/// Single-resource processing: check state, apply or remove one resource.
pub(crate) mod apply;
mod batch;
/// Shared execution context for tasks.
pub(crate) mod context;
/// Compact unified line-diff previews for verbose dry runs.
pub(crate) mod diff;
/// Task dependency graph and cycle detection.
pub(crate) mod graph;
mod mode;
mod operation;
mod orchestrate;
mod parallel;
pub(crate) mod plan;
pub(crate) mod requirement;
/// Dependency-driven parallel task scheduling.
pub(crate) mod scheduler;
mod stats;

/// Generic resource contract shared by all concrete domain resources.
pub(crate) mod resource;
/// Generic task contract, metadata vocabulary, registration, and executor.
pub(crate) mod task;

pub(crate) use crate::infra::cancellation::CancellationToken;
pub(crate) use access::AccessClaim;
pub(crate) use batch::{BatchCompletion, BatchReport};
pub use context::Context;
pub use context::ContextOpts;
pub use mode::ProcessMode;
pub use mode::ProcessOpts;
pub(crate) use operation::{Operation, OperationState, process_operation};
pub use orchestrate::process_resources;
#[cfg(test)]
pub(crate) use orchestrate::{process_planned_resources, process_resources_with_state};
pub(crate) use orchestrate::{
    process_planned_resources_with, process_resources_remove, run_batch_resource_task,
    run_planned_resource_task, run_resource_task,
};
#[cfg(test)]
pub(crate) use requirement::RequirementStage;
pub(crate) use requirement::{Requirement, RequirementState, process_requirement};
pub use resource::{IntrinsicState, ResourceChange, ResourceState};
pub(crate) use resource::{
    PlannedResource, PlannedState, RemovableResource, Resource, ResourceResult, apply_discovered,
};
pub(crate) use stats::ItemOutcome;
pub use stats::{TaskResult, TaskStats};
#[cfg(test)]
pub(crate) use task::requires_elevation;
pub(crate) use task::{AssessmentInputs, TaskAssessment, TaskResultDisplay, TaskVisibility};
pub use task::{RegisteredTask, Task, TaskId, TaskMeta, execute};
pub(crate) use task::{TaskOutcome, TaskSeed, concise_failure};

#[cfg(test)]
mod tests;
