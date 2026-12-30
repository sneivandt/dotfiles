use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::engine::{
    BatchCompletion, BatchReport, Context, IntrinsicState, ProcessOpts, RemovableResource,
    Resource, ResourceChange, ResourceResult, ResourceState, Task, TaskMeta, TaskResult, TaskStats,
    process_resources, process_resources_remove,
};
use crate::infra::exec::{ExecError, ExecResult};
use crate::infra::logging::TaskStatus;

use super::test_context;

#[derive(Debug, Clone, Copy)]
enum Behavior {
    Apply,
    Fail,
    Interrupt,
    CancelAfterApply,
    Current,
    ProbeFail,
    ProbeInterrupt,
    Unknown,
}

#[derive(Default)]
struct ConcurrentApply {
    started: Mutex<usize>,
    ready: Condvar,
}

impl ConcurrentApply {
    fn wait(&self) {
        let mut started = self.started.lock().unwrap();
        *started += 1;
        self.ready.notify_all();
        let (started, _) = self
            .ready
            .wait_timeout_while(started, Duration::from_secs(5), |started| *started < 2)
            .unwrap();
        assert_eq!(*started, 2, "both resources must reach apply concurrently");
    }
}

struct ProbeResource {
    index: usize,
    behavior: Behavior,
    ctx: Context,
    calls: Arc<Mutex<Vec<usize>>>,
    concurrent_apply: Option<Arc<ConcurrentApply>>,
}

impl Resource for ProbeResource {
    fn description(&self) -> String {
        format!("item-{}", self.index)
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        self.calls.lock().unwrap().push(self.index);
        if let Some(concurrent_apply) = &self.concurrent_apply {
            concurrent_apply.wait();
        }
        match self.behavior {
            Behavior::Fail => Err(crate::engine::resource::ResourceError::permission_denied(
                self.description(),
            )),
            Behavior::Interrupt => Err(ExecError::Cancelled {
                command: self.description(),
                result: ExecResult::failure("", "", None),
            }
            .into()),
            Behavior::CancelAfterApply => {
                self.ctx.cancellation_token().cancel();
                Ok(ResourceChange::Applied)
            }
            Behavior::Apply
            | Behavior::Current
            | Behavior::ProbeFail
            | Behavior::ProbeInterrupt
            | Behavior::Unknown => Ok(ResourceChange::Applied),
        }
    }
}

impl IntrinsicState for ProbeResource {
    fn current_state(&self) -> ResourceResult<ResourceState> {
        match self.behavior {
            Behavior::Current => Ok(ResourceState::Correct),
            Behavior::ProbeFail => Err(std::io::Error::other("probe failed").into()),
            Behavior::ProbeInterrupt => Err(ExecError::Cancelled {
                command: self.description(),
                result: ExecResult::failure("", "", None),
            }
            .into()),
            Behavior::Unknown => Ok(ResourceState::Unknown {
                reason: "ownership probe failed".into(),
            }),
            Behavior::Apply | Behavior::Fail | Behavior::Interrupt | Behavior::CancelAfterApply => {
                Ok(ResourceState::Missing)
            }
        }
    }
}

impl RemovableResource for ProbeResource {
    fn remove_when_missing(&self) -> bool {
        true
    }

    fn remove(&self) -> ResourceResult<ResourceChange> {
        self.apply()
    }
}

struct BatchTask {
    behaviors: Vec<Behavior>,
    calls: Arc<Mutex<Vec<usize>>>,
    concurrent_apply: Option<Arc<ConcurrentApply>>,
    remove: bool,
    opts: ProcessOpts,
}

impl BatchTask {
    fn new(behaviors: &[Behavior]) -> Self {
        Self {
            behaviors: behaviors.to_vec(),
            calls: Arc::default(),
            concurrent_apply: None,
            remove: false,
            opts: ProcessOpts::strict("apply"),
        }
    }
}

impl Task for BatchTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("batch report")
    }

    fn run(&self, ctx: &Context) -> anyhow::Result<TaskResult> {
        let resources = self
            .behaviors
            .iter()
            .enumerate()
            .map(|(index, &behavior)| ProbeResource {
                index,
                behavior,
                ctx: ctx.clone(),
                calls: Arc::clone(&self.calls),
                concurrent_apply: self.concurrent_apply.clone(),
            });
        if self.remove {
            process_resources_remove(ctx, resources, "remove")
        } else {
            process_resources(ctx, resources, &self.opts)
        }
    }
}

#[test]
fn stopped_batches_retain_counts_and_typed_causes() {
    for (behavior, dry_run, completion, changed, failed, interrupted, calls) in [
        (
            Behavior::Fail,
            false,
            BatchCompletion::Failed,
            1,
            1,
            0,
            vec![0, 1],
        ),
        (
            Behavior::ProbeFail,
            false,
            BatchCompletion::Failed,
            1,
            1,
            0,
            vec![0],
        ),
        (
            Behavior::ProbeFail,
            true,
            BatchCompletion::Failed,
            1,
            1,
            0,
            vec![],
        ),
        (
            Behavior::Interrupt,
            false,
            BatchCompletion::Interrupted,
            1,
            0,
            1,
            vec![0, 1],
        ),
        (
            Behavior::ProbeInterrupt,
            false,
            BatchCompletion::Interrupted,
            1,
            0,
            1,
            vec![0],
        ),
        (
            Behavior::ProbeInterrupt,
            true,
            BatchCompletion::Interrupted,
            1,
            0,
            1,
            vec![],
        ),
    ] {
        let (ctx, _) = test_context("/fixture".into(), None);
        let ctx = ctx.with_dry_run(dry_run);
        let task = BatchTask::new(&[Behavior::Apply, behavior, Behavior::Apply]);
        let error = task.run(&ctx).unwrap_err().context("task context");
        let report = error.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(
            report.completion(),
            completion,
            "{behavior:?}, dry={dry_run}"
        );
        assert_eq!(report.stats().changed_count(), changed);
        assert_eq!(report.stats().failed_count(), failed);
        assert_eq!(report.interrupted_count(), interrupted);
        assert_eq!(report.not_attempted_count(), 1);
        assert_eq!(*task.calls.lock().unwrap(), calls);
        assert!(
            error
                .downcast_ref::<crate::engine::resource::ResourceError>()
                .is_some(),
            "batch metadata must not hide the original resource error"
        );
    }
}

#[test]
fn task_records_keep_partial_failure_and_interruption_counts() {
    for remove in [false, true] {
        for (behavior, status, failed, interrupted, not_attempted) in [
            (Behavior::Fail, TaskStatus::Failed, 1, 0, 1),
            (Behavior::Interrupt, TaskStatus::Interrupted, 0, 1, 1),
            (Behavior::CancelAfterApply, TaskStatus::Interrupted, 0, 0, 1),
        ] {
            let (ctx, log) = test_context("/fixture".into(), None);
            let mut task = BatchTask::new(&[Behavior::Apply, behavior, Behavior::Apply]);
            task.remove = remove;
            assert_eq!(crate::engine::execute(&task, &ctx), status);
            let entry = log.task_entries().pop().unwrap();
            let changed = if matches!(behavior, Behavior::CancelAfterApply) {
                2
            } else {
                1
            };
            assert_eq!(entry.actions.applied, changed);
            assert_eq!(entry.actions.failed, failed);
            assert_eq!(entry.actions.interrupted, interrupted);
            assert_eq!(entry.actions.not_attempted, not_attempted);
            assert!(entry.message.unwrap().contains("1 not attempted"));
        }
    }
}

#[test]
fn a_fully_processed_batch_is_not_relabelled_by_late_cancellation() {
    let (ctx, log) = test_context("/fixture".into(), None);
    let task = BatchTask::new(&[Behavior::Current, Behavior::CancelAfterApply]);
    assert_eq!(crate::engine::execute(&task, &ctx), TaskStatus::Changed);
    assert!(ctx.is_cancelled());
    assert_eq!(log.task_entries().last().unwrap().actions.applied, 1);
}

#[test]
fn unknown_removal_state_fails_without_mutating_in_both_execution_modes() {
    for parallel in [false, true] {
        for dry_run in [false, true] {
            let (ctx, log) = test_context("/fixture".into(), None);
            let ctx = ctx.with_parallel(parallel).with_dry_run(dry_run);
            let mut task = BatchTask::new(&[Behavior::Unknown, Behavior::Current]);
            task.remove = true;

            assert_eq!(crate::engine::execute(&task, &ctx), TaskStatus::Failed);
            let entry = log.task_entries().pop().unwrap();
            assert_eq!(entry.actions.failed, 1);
            assert_eq!(entry.actions.skipped, 0);
            assert_eq!(entry.actions.applied, u32::from(!dry_run));
            assert_eq!(entry.actions.planned, u32::from(dry_run));
            assert_eq!(
                *task.calls.lock().unwrap(),
                if dry_run { vec![] } else { vec![1] },
                "unknown ownership must never authorize removal"
            );
        }
    }
}

#[test]
fn stopped_preview_records_plans_without_applied_changes() {
    let (ctx, log) = test_context("/fixture".into(), None);
    let task = BatchTask::new(&[Behavior::Apply, Behavior::ProbeFail, Behavior::Apply]);
    assert_eq!(
        crate::engine::execute(&task, &ctx.with_dry_run(true)),
        TaskStatus::Failed
    );
    let entry = log.task_entries().pop().unwrap();
    assert_eq!(entry.actions.applied, 0);
    assert_eq!(entry.actions.planned, 1);
    assert_eq!(entry.actions.failed, 1);
    assert_eq!(entry.actions.not_attempted, 1);
    assert!(task.calls.lock().unwrap().is_empty());
}

#[test]
fn terminal_failure_preserves_successful_items_without_inventing_failed_items() {
    struct HookFailure;
    impl Task for HookFailure {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("post-install hook")
        }

        fn run(&self, _ctx: &Context) -> anyhow::Result<TaskResult> {
            Err(anyhow::Error::from(ExecError::non_zero(
                "package install",
                ExecResult::failure("", "post-install hook failed", Some(1)),
            ))
            .context(BatchReport::new(
                TaskStats::new().with_changed(2).with_already_ok(1),
                BatchCompletion::Failed,
                0,
                0,
            )))
        }
    }

    let (ctx, log) = test_context("/fixture".into(), None);
    assert_eq!(
        crate::engine::execute(&HookFailure, &ctx),
        TaskStatus::Failed
    );
    let entry = log.task_entries().pop().unwrap();
    assert_eq!(entry.actions.applied, 2);
    assert_eq!(entry.actions.failed, 0);
    let message = entry.message.unwrap();
    assert!(message.contains("1 already ok"));
    assert!(message.contains("post-install hook failed"));
    assert!(
        !message.contains("resource batch did not complete"),
        "stopped batch status row must omit internal BatchReport carrier wording: {message}"
    );
}

#[test]
fn concise_failure_unwraps_batch_report_and_resource_error_variants() {
    use crate::engine::concise_failure;
    use crate::engine::resource::ResourceError;

    let report = BatchReport::new(
        TaskStats::changed().with_failed(1),
        BatchCompletion::Failed,
        0,
        1,
    );
    let make_exec = || {
        ExecError::non_zero(
            "sudo install",
            ExecResult::failure("", "first line\nsecond line", Some(1)),
        )
    };

    // Direct ExecError inside ResourceError::Other must stay concise, not dump multi-line stderr.
    let wrapped_other = anyhow::Error::new(ResourceError::from(anyhow::Error::new(make_exec())))
        .context("failed to configure /etc/demo.conf")
        .context(report);
    let concise = concise_failure(&wrapped_other);
    assert!(
        concise.contains("failed to configure /etc/demo.conf"),
        "{concise}"
    );
    assert!(concise.contains("first line"), "{concise}");
    assert!(!concise.contains("second line"), "{concise}");
    assert!(
        !concise.contains("resource batch did not complete"),
        "{concise}"
    );

    // Helper context inside ResourceError::Other around ExecError must be preserved.
    let helper_wrapped = anyhow::Error::new(ResourceError::from(
        anyhow::Error::new(make_exec()).context("publishing /etc/demo.conf"),
    ))
    .context("failed to configure /etc/demo.conf");
    let concise_helper = concise_failure(&helper_wrapped);
    assert!(
        concise_helper.contains("publishing /etc/demo.conf"),
        "{concise_helper}"
    );
    assert!(concise_helper.contains("first line"), "{concise_helper}");
    assert!(!concise_helper.contains("second line"), "{concise_helper}");

    // ResourceError::Io must not duplicate its inner I/O message.
    let io_err = anyhow::Error::new(ResourceError::from(std::io::Error::other("disk full")))
        .context("failed to write /etc/demo.conf");
    assert_eq!(
        concise_failure(&io_err),
        "failed to write /etc/demo.conf: I/O error: disk full"
    );
}

#[test]
fn lenient_failure_is_retained_when_later_work_is_interrupted() {
    for behavior in [Behavior::Interrupt, Behavior::CancelAfterApply] {
        let (ctx, log) = test_context("/fixture".into(), None);
        let mut task = BatchTask::new(&[Behavior::Fail, behavior, Behavior::Apply]);
        task.opts = ProcessOpts::lenient("apply");
        assert_eq!(crate::engine::execute(&task, &ctx), TaskStatus::Failed);
        let entry = log.task_entries().pop().unwrap();
        assert_eq!(entry.actions.failed, 1);
        assert_eq!(entry.actions.not_attempted, 1);
        assert_eq!(
            entry.actions.applied,
            u32::from(matches!(behavior, Behavior::CancelAfterApply))
        );
        assert_eq!(
            entry.actions.interrupted,
            u32::from(matches!(behavior, Behavior::Interrupt))
        );
        assert_eq!(*task.calls.lock().unwrap(), [0, 1]);
    }
}

#[test]
fn earlier_failures_take_precedence_over_interruption_in_either_batch() {
    for (prior, later, expected) in [
        (0, 0, BatchCompletion::Interrupted),
        (1, 0, BatchCompletion::Failed),
        (0, 1, BatchCompletion::Failed),
    ] {
        let stopped = anyhow::Error::new(ExecError::cancelled_before_start("fixture")).context(
            BatchReport::new(
                TaskStats::new().with_already_ok(1).with_failed(later),
                BatchCompletion::Interrupted,
                1,
                2,
            ),
        );
        let error = TaskStats::new()
            .with_already_ok(2)
            .with_failed(prior)
            .combine(Err(stopped))
            .unwrap_err();
        let report = error.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(report.completion(), expected);
        assert_eq!(report.stats().already_ok_count(), 3);
        assert_eq!(report.stats().failed_count(), prior + later);
        assert_eq!(report.interrupted_count(), 1);
        assert_eq!(report.not_attempted_count(), 2);
        assert!(ExecError::is_cancellation(&error));
    }
}

#[test]
fn failure_before_the_next_batch_starts_preserves_progress_and_the_original_cause() {
    let error = TaskStats::changed()
        .combine(Err(
            std::io::Error::other("cannot start second batch").into()
        ))
        .unwrap_err();
    let report = error.downcast_ref::<BatchReport>().unwrap();
    assert_eq!(report.completion(), BatchCompletion::Failed);
    assert_eq!(report.stats().changed_count(), 1);
    assert_eq!(report.stats().failed_count(), 0);
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().to_string(),
        "cannot start second batch"
    );
}

#[test]
fn parallel_failure_joins_and_accounts_for_other_in_flight_work() {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    for behavior in [Behavior::Apply, Behavior::Interrupt] {
        let (ctx, log) = test_context("/fixture".into(), None);
        let ctx = ctx.with_parallel(true);
        let mut task = BatchTask::new(&[behavior, Behavior::Fail]);
        task.concurrent_apply = Some(Arc::default());
        let status = pool.install(|| crate::engine::execute(&task, &ctx));
        assert_eq!(
            status,
            TaskStatus::Failed,
            "real failures beat interruption"
        );
        let entry = log.task_entries().pop().unwrap();
        assert_eq!(task.calls.lock().unwrap().len(), 2);
        assert_eq!(entry.actions.failed, 1);
        assert_eq!(entry.actions.not_attempted, 0);
        assert_eq!(
            entry.actions.applied,
            u32::from(matches!(behavior, Behavior::Apply))
        );
        assert_eq!(
            entry.actions.interrupted,
            u32::from(matches!(behavior, Behavior::Interrupt))
        );
        assert!(entry.message.unwrap().contains("permission denied"));
    }
}
