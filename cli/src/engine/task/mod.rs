//! Generic task contract, metadata types, task registration, and central executor.
//!
//! Concrete task implementations live in the domain layer; this module only
//! defines the reusable machinery they build on.

mod execute;
mod types;

pub(crate) use crate::infra::logging::{TaskResultDisplay, TaskVisibility};
pub use execute::execute;
pub(crate) use execute::{
    TaskOutcome, TaskSeed, concise_failure, execute_assessed, execute_seeded, task_entry,
};
pub(crate) use types::TaskAssessment;
pub use types::{TaskId, TaskMeta};

#[cfg(test)]
use crate::engine::{run_batch_resource_task, run_resource_task};

use std::sync::Arc;

use anyhow::Result;

use super::requirement::ordering_requirements_satisfied;
use super::{AccessClaim, Context, Requirement, TaskResult};

/// Inputs shared while assessing the tasks in a single execution phase.
pub(crate) struct AssessmentInputs<'a> {
    has_provider: &'a dyn Fn(&TaskId) -> bool,
    provider_stability: Vec<(Arc<Requirement<'static>>, bool)>,
}

impl std::fmt::Debug for AssessmentInputs<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssessmentInputs")
            .field("provider_stability", &self.provider_stability)
            .finish_non_exhaustive()
    }
}

impl<'a> AssessmentInputs<'a> {
    pub(crate) const fn new(has_provider: &'a dyn Fn(&TaskId) -> bool) -> Self {
        Self {
            has_provider,
            provider_stability: Vec::new(),
        }
    }

    fn provider_is_stable(
        &mut self,
        ctx: &Context,
        requirement: &Arc<Requirement<'static>>,
    ) -> bool {
        if let Some((_, stable)) = self
            .provider_stability
            .iter()
            .find(|(previous, _)| Arc::ptr_eq(previous, requirement))
        {
            return *stable;
        }
        let stable =
            ordering_requirements_satisfied(ctx, std::slice::from_ref(requirement.as_ref()));
        self.provider_stability
            .push((Arc::clone(requirement), stable));
        stable
    }
}

/// A named, executable task.
///
/// The `'static` bound is required so that each task struct has a stable
/// [`TaskId`] which the scheduler uses to match dependency declarations
/// registered on [`RegisteredTask`].
pub trait Task: Send + Sync + 'static {
    /// Static descriptive metadata: name, selector, visibility, and result
    /// presentation policy.
    fn meta(&self) -> TaskMeta<'_>;

    /// The unique identifier of this task, used by the scheduler to build the
    /// dependency graph.
    ///
    /// The default implementation returns `TaskId::of::<Self>()`, which is
    /// correct for all concrete singleton task structs. Dynamic tasks
    /// (multiple instances of the same struct in a single task list) must
    /// override this method and use [`TaskId::dynamic`] with a stable
    /// instance-specific key.
    fn task_id(&self) -> TaskId {
        TaskId::of::<Self>()
    }

    /// Persistent identity across rebuilds. Display labels do not affect it.
    /// Dynamic tasks retain their explicit instance key.
    fn log_key(&self) -> String {
        let kind = std::any::type_name::<Self>();
        match self.task_id() {
            TaskId::Type(_) => kind.into(),
            TaskId::NamedDynamic { key, .. } => format!("{kind}#named:{key}"),
        }
    }

    /// Shared state held exclusively while the body executes, after dependency
    /// waits. Claims do not imply ordering or dependency failure propagation.
    /// Nested resources must claim only keys declared here when this is nonempty.
    fn access_claims(&self, _ctx: &Context) -> Vec<AccessClaim> {
        vec![]
    }

    /// Whether the platform, CI policy and loaded declarations permit work.
    ///
    /// Used by read-only discovery and, by default, execution. Do not probe the
    /// filesystem, tools or runtime prerequisites here. Keep uncertain work visible.
    fn applies_to(&self, _platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
        true
    }

    /// Override only when execution needs more context or must report an
    /// empty batch from the task body rather than skipping it during assessment.
    fn should_run(&self, ctx: &Context) -> bool {
        self.applies_to(ctx.platform(), ctx.is_ci())
    }

    /// Whether this task will need elevated privileges based on current state.
    ///
    /// Called before parallel dispatch to allow the runner to prime the
    /// credential cache (`sudo -v`) so that interactive prompts do not
    /// collide with parallel output.  The default returns `false`.
    fn needs_elevation(&self, _ctx: &Context) -> bool {
        false
    }

    /// Conditions proving application-selected ordering waits may be waived.
    ///
    /// Empty, unmet or unknown requirements retain the declared waits. These
    /// observations are not execution evidence: use `crate::engine::process_requirement`
    /// in the task body to recheck runtime inputs after dependencies finish.
    fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
        vec![]
    }

    /// Execute the task after dependencies finish.
    ///
    /// Check prerequisite-produced state here and return
    /// [`TaskResult::NotApplicable`] when there is no configured work. The
    /// executor owns stage announcements and outcome recording.
    ///
    /// # Errors
    ///
    /// Returns an error if the task fails to execute, such as when system commands
    /// fail, file operations are not permitted, or configuration is invalid.
    fn run(&self, ctx: &Context) -> Result<TaskResult>;
}

/// Assess a bare task's applicability and elevation without registration edges.
pub(crate) fn assess_task(task: &dyn Task, ctx: &Context) -> TaskAssessment {
    if !task.should_run(ctx) {
        return TaskAssessment::not_applicable(None::<String>);
    }
    TaskAssessment::applicable().with_elevation(!ctx.dry_run() && task.needs_elevation(ctx))
}

/// Whether a task's single assessment requires elevation.
#[must_use]
#[cfg(test)]
pub(crate) fn requires_elevation(task: &dyn Task, ctx: &Context) -> bool {
    let assessment = assess_task(task, ctx);
    assessment.is_applicable() && assessment.requires_elevation()
}

/// Conditional ordering waiver attached to a [`RegisteredTask`].
struct ConditionalOrdering {
    ids: Vec<TaskId>,
    provider_stability: Arc<Requirement<'static>>,
}

/// A registered task with application-owned dependency edges and cached identity.
///
/// The application layer constructs `RegisteredTask` values and wires both
/// intra-domain and cross-domain edges centrally so domain tasks remain free of
/// dependency plumbing.
pub struct RegisteredTask {
    task: Box<dyn Task>,
    id: TaskId,
    log_key: String,
    dependencies: Vec<TaskId>,
    ordering_dependencies: Vec<TaskId>,
    conditional_ordering: Vec<ConditionalOrdering>,
}

impl RegisteredTask {
    /// Wrap a concrete task with no dependency edges.
    #[must_use]
    pub fn new(task: impl Task + 'static) -> Self {
        Self::from_boxed(Box::new(task))
    }

    /// Wrap a boxed trait-object task with no dependency edges.
    #[must_use]
    pub fn from_boxed(task: Box<dyn Task>) -> Self {
        let id = task.task_id();
        let log_key = task.log_key();
        Self {
            task,
            id,
            log_key,
            dependencies: Vec::new(),
            ordering_dependencies: Vec::new(),
            conditional_ordering: Vec::new(),
        }
    }

    fn push_unique(list: &mut Vec<TaskId>, id: TaskId) {
        if !list.contains(&id) {
            list.push(id);
        }
    }

    /// Declare a failure-blocking dependency on task type `T`.
    #[must_use]
    pub fn requires<T: ?Sized + 'static>(mut self) -> Self {
        Self::push_unique(&mut self.dependencies, TaskId::of::<T>());
        self
    }

    /// Declare failure-blocking dependencies by [`TaskId`].
    #[must_use]
    pub fn requires_ids(mut self, deps: impl IntoIterator<Item = TaskId>) -> Self {
        for dep in deps {
            Self::push_unique(&mut self.dependencies, dep);
        }
        self
    }

    /// Declare an ordering-only dependency on task type `T`.
    #[must_use]
    pub fn after<T: ?Sized + 'static>(mut self) -> Self {
        Self::push_unique(&mut self.ordering_dependencies, TaskId::of::<T>());
        self
    }

    /// Declare ordering-only dependencies by [`TaskId`].
    #[must_use]
    pub fn after_ids(mut self, deps: impl IntoIterator<Item = TaskId>) -> Self {
        for dep in deps {
            Self::push_unique(&mut self.ordering_dependencies, dep);
        }
        self
    }

    /// Waive selected ordering edges when the task's ordering requirements hold
    /// and the provider stability requirement proves its inputs will stay stable.
    /// Consumers that share an `Arc` instance share its probe within each phase.
    #[must_use]
    pub(crate) fn waive_ordering_when(
        mut self,
        deps: &[TaskId],
        requirement: impl Into<Arc<Requirement<'static>>>,
    ) -> Self {
        self.conditional_ordering.push(ConditionalOrdering {
            ids: deps.to_vec(),
            provider_stability: requirement.into(),
        });
        self
    }

    /// Static descriptive metadata for the underlying task.
    #[must_use]
    pub fn meta(&self) -> TaskMeta<'_> {
        self.task.meta()
    }

    /// Human-readable task name.
    #[must_use]
    pub fn name(&self) -> &str {
        self.meta().name
    }

    /// Stable selector used by `--only` and `--skip`.
    #[must_use]
    pub fn selector(&self) -> &str {
        self.meta().selector()
    }

    /// Whether this task is shown in user-facing discovery and results.
    #[must_use]
    pub fn visibility(&self) -> TaskVisibility {
        self.meta().visibility
    }

    /// How the completed task result is presented on the console.
    #[must_use]
    pub fn result_display(&self) -> TaskResultDisplay {
        self.meta().result_display
    }

    /// The cached unique identifier of this task.
    #[must_use]
    pub fn task_id(&self) -> TaskId {
        self.id.clone()
    }

    /// The cached persistent log key of this task.
    #[must_use]
    pub fn log_key(&self) -> &str {
        &self.log_key
    }

    /// Failure-blocking dependency IDs.
    #[must_use]
    pub fn dependencies(&self) -> &[TaskId] {
        &self.dependencies
    }

    /// Ordering-only dependency IDs.
    #[must_use]
    pub fn ordering_dependencies(&self) -> &[TaskId] {
        &self.ordering_dependencies
    }

    /// Borrow the underlying task implementation.
    #[must_use]
    pub fn task(&self) -> &dyn Task {
        self.task.as_ref()
    }

    /// Shared access claims declared by the underlying task.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn access_claims(&self, ctx: &Context) -> Vec<AccessClaim> {
        self.task.access_claims(ctx)
    }

    /// Whether the underlying task should run on the current platform/profile.
    #[must_use]
    pub fn should_run(&self, ctx: &Context) -> bool {
        self.task.should_run(ctx)
    }

    /// Whether the underlying task predicts an elevated mutation.
    #[must_use]
    pub fn needs_elevation(&self, ctx: &Context) -> bool {
        self.task.needs_elevation(ctx)
    }

    /// Execute the underlying task.
    ///
    /// # Errors
    ///
    /// Propagates errors returned by [`Task::run`].
    pub fn run(&self, ctx: &Context) -> Result<TaskResult> {
        self.task.run(ctx)
    }

    /// Assess this task once for the current execution phase, including any
    /// conditional ordering waivers registered on this entry.
    pub(crate) fn assess(
        &self,
        ctx: &Context,
        inputs: &mut AssessmentInputs<'_>,
    ) -> TaskAssessment {
        let mut assessment = assess_task(self.task.as_ref(), ctx);
        if !assessment.is_applicable() || self.conditional_ordering.is_empty() {
            return assessment;
        }
        let mut requirements_checked = None;
        for conditional in &self.conditional_ordering {
            if !conditional.ids.iter().any(inputs.has_provider) {
                continue;
            }
            let consumer_ready = *requirements_checked.get_or_insert_with(|| {
                ordering_requirements_satisfied(ctx, &self.task.ordering_requirements())
            });
            if consumer_ready && inputs.provider_is_stable(ctx, &conditional.provider_stability) {
                assessment = assessment.with_satisfied_ordering(&conditional.ids);
            }
        }
        assessment
    }

    #[cfg(test)]
    pub(crate) fn conditional_ordering_ids(&self) -> Vec<TaskId> {
        self.conditional_ordering
            .iter()
            .flat_map(|conditional| conditional.ids.iter().cloned())
            .collect()
    }
}

impl std::fmt::Debug for RegisteredTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let conditional_ids: Vec<&[TaskId]> = self
            .conditional_ordering
            .iter()
            .map(|conditional| conditional.ids.as_slice())
            .collect();
        f.debug_struct("RegisteredTask")
            .field("name", &self.name())
            .field("id", &self.id)
            .field("log_key", &self.log_key)
            .field("dependencies", &self.dependencies)
            .field("ordering_dependencies", &self.ordering_dependencies)
            .field("conditional_ordering", &conditional_ids)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
