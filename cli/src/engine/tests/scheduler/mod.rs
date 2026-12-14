//! Shared scheduler contracts run against both modes; concurrency has its own suite.

use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;

use super::*;
use crate::engine::{
    AccessClaim, AssessmentInputs, Requirement, RequirementState, Task, TaskMeta, TaskResult,
    TaskStats,
};
use crate::infra::exec::{ExecError, ExecResult};
use crate::infra::logging::TaskEntry;
use crate::test_helpers::ContextBuilder;

mod conformance;
mod output;
mod parallel;

#[derive(Debug, Clone, Copy)]
enum Mode {
    Sequential,
    Parallel,
}

impl Mode {
    fn run(
        self,
        tasks: &[&RegisteredTask],
        ctx: &Context,
        log: &Arc<Logger>,
        prior: Option<&ExecutionSummary>,
    ) -> ExecutionSummary {
        self.run_seeded(tasks, HashMap::new(), ctx, log, prior)
    }

    fn run_seeded(
        self,
        tasks: &[&RegisteredTask],
        seeded: HashMap<TaskId, TaskSeed>,
        ctx: &Context,
        log: &Arc<Logger>,
        prior: Option<&ExecutionSummary>,
    ) -> ExecutionSummary {
        let has_provider = |id: &TaskId| {
            tasks.iter().any(|task| task.task_id() == *id)
                || prior.is_some_and(|s| s.outcome(id).is_some())
        };
        let mut inputs = AssessmentInputs::new(&has_provider);
        let assessments = tasks
            .iter()
            .map(|task| (task.task_id(), task.assess(ctx, &mut inputs)))
            .collect();
        let declared = ResolvedTaskGraph::resolve(tasks).unwrap();
        let graph = declared.apply_waivers(tasks, &assessments).unwrap();
        let phase = ScheduledPhase::new(tasks, graph.clone(), assessments, seeded, prior).unwrap();
        let summary = run_phase(&phase, ctx, log);
        let entries = log.task_entries();
        for (idx, task) in tasks.iter().enumerate() {
            let positions: Vec<_> = entries
                .iter()
                .enumerate()
                .filter_map(|(pos, entry)| (entry.task_id == task.log_key()).then_some(pos))
                .collect();
            assert_eq!(
                positions.len(),
                1,
                "{self:?}: {} recorded once",
                task.name()
            );
            for &dep_idx in graph.dependencies(idx) {
                let dependency = tasks[dep_idx].log_key();
                let dep_pos = entries
                    .iter()
                    .position(|entry| entry.task_id == dependency)
                    .unwrap();
                assert!(
                    dep_pos < positions[0],
                    "{self:?}: {} must finish after {} even when blocked",
                    task.name(),
                    tasks[dep_idx].name()
                );
            }
        }
        summary
    }
}

/// Compare dependency outcomes and user-visible records, not incidental completion order or timing.
fn conformance(case: &str, contract: impl Fn(Mode, &Context, &Arc<Logger>) -> ExecutionSummary) {
    conformance_with_verbosity(case, false, contract);
}

fn conformance_with_verbosity(
    case: &str,
    verbose: bool,
    contract: impl Fn(Mode, &Context, &Arc<Logger>) -> ExecutionSummary,
) {
    let mut previous = None;
    for mode in [Mode::Sequential, Mode::Parallel] {
        let (ctx, log, _root, _guard) = fixture(mode, verbose);
        let summary = contract(mode, &ctx, &log);
        let mut records: Vec<_> = log
            .task_entries()
            .into_iter()
            .map(|entry| {
                (
                    entry.task_id,
                    entry.name,
                    entry.status,
                    entry.message,
                    entry.actions,
                    entry.visibility,
                    entry.duration.is_some(),
                    entry.selector,
                    entry.result_display,
                    entry.message_is_summary,
                )
            })
            .collect();
        records.sort_by(|left, right| left.0.cmp(&right.0));
        let actual = (summary, records);
        if let Some(expected) = &previous {
            assert_eq!(&actual, expected, "{case}: sequential/parallel parity");
        }
        previous = Some(actual);
    }
}

fn fixture(
    mode: Mode,
    verbose: bool,
) -> (
    Context,
    Arc<Logger>,
    tempfile::TempDir,
    logging::TestDispatchGuard,
) {
    let (mut log, root, guard) = logging::isolated_logger();
    log.set_verbose(verbose);
    let log = Arc::new(log);
    let output: Arc<dyn Log> = Arc::<Logger>::clone(&log);
    let ctx = ContextBuilder::new(root.path().to_path_buf())
        .overlay(None)
        .build()
        .with_log(output)
        .with_parallel(matches!(mode, Mode::Parallel));
    (ctx, log, root, guard)
}

#[derive(Clone)]
enum Behavior {
    Return(TaskResult),
    Error,
    PanicStr,
    PanicString,
    PanicOpaque,
    Cancel,
    Interrupted,
}

struct TestTaskInner {
    key: &'static str,
    name: &'static str,
    behavior: Behavior,
    metadata: Option<TaskMeta<'static>>,
    applicable: bool,
    ready_to_waive: bool,
    claims: Vec<AccessClaim>,
    runs: Arc<AtomicUsize>,
}

struct TestTask {
    key: &'static str,
    runs: Arc<AtomicUsize>,
    registered: RegisteredTask,
}

impl std::ops::Deref for TestTask {
    type Target = RegisteredTask;

    fn deref(&self) -> &Self::Target {
        &self.registered
    }
}

impl TestTask {
    fn new(name: &'static str) -> Self {
        Self::builder(name).build()
    }

    fn builder(name: &'static str) -> TestTaskBuilder {
        TestTaskBuilder {
            key: name,
            name,
            deps: Vec::new(),
            ordering: Vec::new(),
            behavior: Behavior::Return(TaskResult::Ok),
            metadata: None,
            applicable: true,
            satisfied_ordering: Vec::new(),
            claims: Vec::new(),
        }
    }

    fn assert_ran(&self, expected: bool) {
        assert_eq!(
            self.runs.load(Ordering::SeqCst),
            usize::from(expected),
            "{} must run exactly the expected number of times",
            self.key
        );
    }

    fn assert_record(
        &self,
        log: &Logger,
        summary: &ExecutionSummary,
        status: TaskStatus,
        outcome: TaskOutcome,
        message: Option<&str>,
    ) {
        let entry = log
            .task_entries()
            .into_iter()
            .find(|entry| entry.task_id == self.log_key())
            .expect("task must be recorded");
        assert_eq!(entry.status, status, "{}", self.key);
        assert_eq!(entry.message.as_deref(), message, "{}", self.key);
        assert_eq!(
            summary.outcome(&self.task_id()),
            Some(outcome),
            "{}",
            self.key
        );
    }
}

struct TestTaskBuilder {
    key: &'static str,
    name: &'static str,
    deps: Vec<TaskId>,
    ordering: Vec<TaskId>,
    behavior: Behavior,
    metadata: Option<TaskMeta<'static>>,
    applicable: bool,
    satisfied_ordering: Vec<TaskId>,
    claims: Vec<AccessClaim>,
}

impl TestTaskBuilder {
    fn returning(mut self, behavior: Behavior) -> Self {
        self.behavior = behavior;
        self
    }

    fn name(mut self, name: &'static str) -> Self {
        self.name = name;
        self
    }

    fn metadata(mut self, metadata: TaskMeta<'static>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    fn applicable(mut self, applicable: bool) -> Self {
        self.applicable = applicable;
        self
    }

    fn claims(mut self, claims: Vec<AccessClaim>) -> Self {
        self.claims = claims;
        self
    }

    fn after(mut self, tasks: &[&TestTask]) -> Self {
        self.deps = tasks.iter().map(|task| task.task_id()).collect();
        self
    }

    fn ordered_after(mut self, tasks: &[&TestTask]) -> Self {
        self.ordering = tasks.iter().map(|task| task.task_id()).collect();
        self
    }

    fn satisfied_ordering(mut self, ids: Vec<TaskId>) -> Self {
        self.satisfied_ordering = ids;
        self
    }

    fn build(self) -> TestTask {
        let runs = Arc::new(AtomicUsize::new(0));
        let ready_to_waive = !self.satisfied_ordering.is_empty();
        let inner = TestTaskInner {
            key: self.key,
            name: self.name,
            behavior: self.behavior,
            metadata: self.metadata,
            applicable: self.applicable,
            ready_to_waive,
            claims: self.claims,
            runs: Arc::clone(&runs),
        };
        let mut registered = RegisteredTask::new(inner)
            .requires_ids(self.deps)
            .after_ids(self.ordering);
        if !self.satisfied_ordering.is_empty() {
            registered = registered.waive_ordering_when(
                &self.satisfied_ordering,
                Requirement::new("provider-stable", |_, _| {
                    Ok(RequirementState::Satisfied(()))
                }),
            );
        }
        TestTask {
            key: self.key,
            runs,
            registered,
        }
    }
}

impl Task for TestTaskInner {
    fn meta(&self) -> TaskMeta<'_> {
        self.metadata.unwrap_or_else(|| TaskMeta::new(self.name))
    }

    fn task_id(&self) -> TaskId {
        TaskId::dynamic::<Self>(self.key)
    }

    fn access_claims(&self, _ctx: &Context) -> Vec<AccessClaim> {
        self.claims.clone()
    }

    fn should_run(&self, _ctx: &Context) -> bool {
        self.applicable
    }

    fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
        if self.ready_to_waive {
            vec![Requirement::new("consumer-ready", |_, _| {
                Ok(RequirementState::Satisfied(()))
            })]
        } else {
            vec![]
        }
    }

    #[expect(clippy::panic, reason = "exercise scheduler panic payload handling")]
    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        match &self.behavior {
            Behavior::Return(result) => Ok(result.clone()),
            Behavior::Error => anyhow::bail!("simulated error"),
            Behavior::PanicStr => panic!("simulated panic"),
            Behavior::PanicString => std::panic::panic_any(String::from("owned panic")),
            Behavior::PanicOpaque => std::panic::panic_any(17_u8),
            Behavior::Cancel => {
                ctx.cancellation_token().cancel();
                Ok(TaskResult::Ok)
            }
            Behavior::Interrupted => Err(ExecError::Cancelled {
                command: "fixture command".to_string(),
                result: ExecResult::failure("", "", None),
            }
            .into()),
        }
    }
}
