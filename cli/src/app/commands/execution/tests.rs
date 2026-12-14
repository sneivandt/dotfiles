use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::elevation::ElevationBroker;

use crate::engine::{RegisteredTask, Task, TaskAssessment, TaskMeta, TaskOutcome, TaskResult};
use crate::test_helpers::{empty_config, make_static_context, numeric_task_id};

use super::*;

#[test]
fn progress_counts_visible_tasks_across_the_plan() {
    crate::test_helpers::test_task! {
        FirstVisible { name: "First visible", }
        SecondVisible { name: "Second visible", }
        Internal {
            name: "Internal step",
            visibility: crate::engine::TaskVisibility::Internal,
        }
    }
    let first = RegisteredTask::new(FirstVisible);
    let second = RegisteredTask::new(SecondVisible);
    let internal_task = RegisteredTask::new(Internal);
    let internal = [&internal_task];
    let mixed = [&first, &internal_task, &second];
    assert_eq!(visible_count(internal), 0);
    assert_eq!(visible_count(mixed), 2);
}

/// Shared ordered record of which tasks ran.
type Trace = Arc<Mutex<Vec<String>>>;

fn trace() -> Trace {
    Arc::new(Mutex::new(Vec::new()))
}

#[derive(Debug, Clone, Copy)]
enum ProbeFailure {
    Error,
    Result,
}

/// Inner task implementation for [`ProbeTask`].
struct ProbeTaskInner {
    name: String,
    id: TaskId,
    trace: Trace,
    failure: Option<ProbeFailure>,
    cancels: bool,
    interrupts: bool,
    assessments: Arc<AtomicUsize>,
    requires_elevation: bool,
}

/// A task with a runtime-supplied identity, dependency list, and outcome.
///
/// [`TaskId::dynamic`] lets a test build an arbitrary graph shape, which
/// type-derived ids cannot express.
struct ProbeTask {
    name: String,
    assessments: Arc<AtomicUsize>,
    registered: RegisteredTask,
}

impl std::ops::Deref for ProbeTask {
    type Target = RegisteredTask;

    fn deref(&self) -> &Self::Target {
        &self.registered
    }
}

struct ProbeTaskBuilder {
    name: String,
    id: TaskId,
    dependencies: Vec<TaskId>,
    ordering_dependencies: Vec<TaskId>,
    trace: Trace,
    failure: Option<ProbeFailure>,
    cancels: bool,
    interrupts: bool,
    requires_elevation: bool,
}

impl ProbeTaskBuilder {
    fn depends_on(mut self, ids: &[u64]) -> Self {
        self.dependencies = ids.iter().copied().map(numeric_task_id).collect();
        self
    }

    fn depends_on_ids(mut self, ids: Vec<TaskId>) -> Self {
        self.dependencies = ids;
        self
    }

    fn ordering(mut self, ids: &[u64]) -> Self {
        self.ordering_dependencies = ids.iter().copied().map(numeric_task_id).collect();
        self
    }

    const fn failing(mut self) -> Self {
        self.failure = Some(ProbeFailure::Error);
        self
    }

    const fn with_failure(mut self, failure: ProbeFailure) -> Self {
        self.failure = Some(failure);
        self
    }

    const fn cancelling(mut self) -> Self {
        self.cancels = true;
        self
    }

    const fn interrupted(mut self) -> Self {
        self.interrupts = true;
        self
    }

    const fn elevating(mut self) -> Self {
        self.requires_elevation = true;
        self
    }

    fn build(self) -> ProbeTask {
        let assessments = Arc::new(AtomicUsize::new(0));
        let registered = RegisteredTask::new(ProbeTaskInner {
            name: self.name.clone(),
            id: self.id,
            trace: self.trace,
            failure: self.failure,
            cancels: self.cancels,
            interrupts: self.interrupts,
            assessments: Arc::clone(&assessments),
            requires_elevation: self.requires_elevation,
        })
        .requires_ids(self.dependencies)
        .after_ids(self.ordering_dependencies);
        ProbeTask {
            name: self.name,
            assessments,
            registered,
        }
    }
}

impl ProbeTask {
    #[expect(
        clippy::new_ret_no_self,
        reason = "fluent builder entry point for test probe fixtures"
    )]
    fn new(name: &str, id: u64, trace: &Trace) -> ProbeTaskBuilder {
        ProbeTaskBuilder {
            name: name.to_string(),
            id: numeric_task_id(id),
            dependencies: Vec::new(),
            ordering_dependencies: Vec::new(),
            trace: Arc::clone(trace),
            failure: None,
            cancels: false,
            interrupts: false,
            requires_elevation: false,
        }
    }

    fn into_registered(self) -> RegisteredTask {
        self.registered
    }
}

impl Task for ProbeTaskInner {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(&self.name)
    }

    fn task_id(&self) -> TaskId {
        self.id.clone()
    }

    fn should_run(&self, _ctx: &Context) -> bool {
        self.assessments.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn needs_elevation(&self, _ctx: &Context) -> bool {
        self.requires_elevation
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        self.trace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(self.name.clone());
        if self.cancels {
            ctx.cancellation_token().cancel();
        }
        if let Some(failure) = self.failure {
            let message = format!("{} failed", self.name);
            return match failure {
                ProbeFailure::Error => Err(anyhow!(message)),
                ProbeFailure::Result => Ok(TaskResult::Failed(message)),
            };
        }
        if self.interrupts {
            return Err(cancelled_command().into());
        }
        Ok(TaskResult::Ok)
    }
}

fn cancelled_command() -> crate::infra::exec::ExecError {
    crate::infra::exec::ExecError::Cancelled {
        command: "fixture command".into(),
        result: crate::infra::exec::ExecResult::success(""),
    }
}

fn execution_context(parallel: bool) -> (Context, Arc<Logger>) {
    let (ctx, log) = make_static_context("fixture-root".into(), None);
    (ctx.with_parallel(parallel), log)
}

struct ExecutionFixture {
    trace: Trace,
    ctx: Context,
    log: Arc<Logger>,
}

impl ExecutionFixture {
    fn with_parallel(parallel: bool) -> Self {
        let (ctx, log) = execution_context(parallel);
        Self {
            trace: trace(),
            ctx,
            log,
        }
    }

    fn task(&self, name: &str, id: u64) -> ProbeTaskBuilder {
        ProbeTask::new(name, id, &self.trace)
    }

    fn entries(&self) -> Vec<String> {
        self.trace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn run(&self, tasks: &[&RegisteredTask]) -> Result<()> {
        run_tasks_to_completion(tasks.iter().copied(), &self.ctx, &self.log)
    }

    fn run_with_reload(
        &self,
        tasks: Vec<RegisteredTask>,
        boundary: &TaskId,
        requested: impl FnOnce() -> bool,
        reload: impl FnOnce() -> Result<Vec<RegisteredTask>>,
    ) -> Result<()> {
        run_tasks_to_completion_with_reload(
            tasks, &self.ctx, &self.log, boundary, requested, reload,
        )
    }
}

#[test]
fn single_phase_run_separates_task_output_from_a_prior_startup_transition() {
    let fixture = ExecutionFixture::with_parallel(false);
    fixture.log.mark_startup_transition_emitted();
    let task = fixture.task("Check", 1).build();
    fixture.run(&[&task]).unwrap();
    let output: String = fixture
        .log
        .captured_output()
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert!(
        output.starts_with('\n'),
        "single-phase task execution must leave a blank line after a startup transition: {output:?}"
    );
}

mod completion;
mod elevation;
mod planning;
mod restart;
