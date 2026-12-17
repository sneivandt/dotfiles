mod access_claims;
mod apply_tests;
mod batch_reports;
mod failure_paths;
mod graph_invariants;
mod orchestrate;
mod parallel;
mod planned;
mod resource_contracts;
mod stats;

use crate::engine::mode::ProcessOpts;
use crate::engine::resource::ResourceError;
use crate::engine::{
    IntrinsicState, RemovableResource, Resource, ResourceChange, ResourceResult, ResourceState,
    TaskResult,
};
use crate::infra::exec::{ExecError, ExecResult};
use crate::test_helpers::{make_static_context, task_batch};

#[track_caller]
fn batch_counts(result: &TaskResult) -> (u32, u32, u32) {
    let stats = task_batch(result);
    (
        stats.changed_count(),
        stats.already_ok_count(),
        stats.failed_count(),
    )
}

// -----------------------------------------------------------------------
// Test doubles
// -----------------------------------------------------------------------

/// A configurable mock resource for testing the processing pipeline.
pub(super) struct MockResource {
    state_result: Result<ResourceState, String>,
    apply_result: Result<ResourceChange, String>,
    remove_result: Result<ResourceChange, String>,
    desc: String,
}

impl MockResource {
    pub(super) fn new(state: ResourceState) -> Self {
        Self {
            state_result: Ok(state),
            apply_result: Ok(ResourceChange::Applied),
            remove_result: Ok(ResourceChange::Applied),
            desc: "mock resource".to_string(),
        }
    }

    pub(super) fn with_desc(mut self, desc: impl Into<String>) -> Self {
        self.desc = desc.into();
        self
    }

    pub(super) fn with_state_error(mut self, err: impl Into<String>) -> Self {
        self.state_result = Err(err.into());
        self
    }

    pub(super) fn with_apply(mut self, result: Result<ResourceChange, String>) -> Self {
        self.apply_result = result;
        self
    }

    pub(super) fn with_remove(mut self, result: Result<ResourceChange, String>) -> Self {
        self.remove_result = result;
        self
    }
}

impl Resource for MockResource {
    fn description(&self) -> String {
        self.desc.clone()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        self.apply_result
            .clone()
            .map_err(|s| anyhow::anyhow!("{s}").into())
    }
}

impl RemovableResource for MockResource {
    fn remove(&self) -> ResourceResult<ResourceChange> {
        self.remove_result
            .clone()
            .map_err(|s| anyhow::anyhow!("{s}").into())
    }
}

impl IntrinsicState for MockResource {
    fn current_state(&self) -> ResourceResult<ResourceState> {
        self.state_result
            .clone()
            .map_err(|s| anyhow::anyhow!("{s}").into())
    }
}

/// A mock resource that returns a typed [`ResourceError`] from `apply()`.
pub(super) struct TypedErrorResource {
    pub error_variant: &'static str,
}

impl Resource for TypedErrorResource {
    fn description(&self) -> String {
        "typed-error resource".to_string()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        match self.error_variant {
            "command_failed" => Err(ResourceError::command_failed("pacman", "exit code 1")),
            "permission_denied" => Err(ResourceError::permission_denied("/etc/secure")),
            "conflicting_state" => Err(ResourceError::conflicting_state("test", "a", "b")),
            "not_supported" => Err(ResourceError::not_supported("linux only")),
            "cancelled" => Err(ExecError::Cancelled {
                command: "test command".to_string(),
                result: ExecResult::failure("", "", None),
            }
            .into()),
            other => Err(anyhow::anyhow!("unknown error variant: {other}").into()),
        }
    }
}

impl RemovableResource for TypedErrorResource {
    fn remove(&self) -> ResourceResult<ResourceChange> {
        Ok(ResourceChange::Applied)
    }
}

// -----------------------------------------------------------------------
// Helpers
// -----------------------------------------------------------------------

pub(super) fn test_context(
    root: std::path::PathBuf,
    overlay: Option<std::path::PathBuf>,
) -> (
    crate::engine::Context,
    std::sync::Arc<crate::infra::logging::Logger>,
) {
    make_static_context(root, overlay)
}

pub(super) fn dry_run_context(
    root: std::path::PathBuf,
    overlay: Option<std::path::PathBuf>,
) -> (
    crate::engine::Context,
    std::sync::Arc<crate::infra::logging::Logger>,
) {
    let (mut ctx, log) = test_context(root, overlay);
    ctx = ctx.with_dry_run(true);
    (ctx, log)
}

pub(super) fn parallel_context(
    root: std::path::PathBuf,
    overlay: Option<std::path::PathBuf>,
) -> (
    crate::engine::Context,
    std::sync::Arc<crate::infra::logging::Logger>,
) {
    let (mut ctx, log) = test_context(root, overlay);
    ctx = ctx.with_parallel(true);
    (ctx, log)
}

pub(super) fn default_opts() -> ProcessOpts {
    ProcessOpts::lenient("install")
}

pub(super) fn bail_opts() -> ProcessOpts {
    ProcessOpts::strict("install")
}
