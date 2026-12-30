use super::*;
use crate::engine::{
    IntrinsicState, ProcessOpts, Resource, ResourceChange, ResourceResult, ResourceState, TaskStats,
};
use crate::infra::logging::{ActionCounts, TaskStatus};
use crate::test_helpers::{make_static_context, numeric_task_id};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug)]
struct DummyResource;

impl Resource for DummyResource {
    fn description(&self) -> String {
        "dummy".to_string()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        panic!("already-correct and unprocessed resources must never be applied")
    }
}

impl IntrinsicState for DummyResource {
    fn current_state(&self) -> ResourceResult<ResourceState> {
        Ok(ResourceState::Correct)
    }
}

/// A mock task for testing `execute()`.
struct MockTask {
    name: &'static str,
    should_run: bool,
    result: Result<TaskResult, String>,
}

impl Task for MockTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(self.name)
    }
    fn should_run(&self, _ctx: &Context) -> bool {
        self.should_run
    }
    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        self.result.clone().map_err(|s| anyhow::anyhow!("{s}"))
    }
}

struct GatedTask {
    ran: Arc<AtomicBool>,
    should_run: bool,
    needs_elevation: bool,
}

impl Task for GatedTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("gated-task")
    }
    fn should_run(&self, _ctx: &Context) -> bool {
        self.should_run
    }
    fn needs_elevation(&self, _ctx: &Context) -> bool {
        self.needs_elevation
    }
    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        self.ran.store(true, Ordering::SeqCst);
        Ok(TaskResult::Ok)
    }
}

#[derive(Default)]
struct DelegationCalls {
    should_run: AtomicUsize,
    needs_elevation: AtomicUsize,
    run: AtomicUsize,
}

struct DelegatedTask {
    calls: Arc<DelegationCalls>,
}

impl Task for DelegatedTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("delegated-task")
            .with_selector("delegated")
            .with_visibility(TaskVisibility::Internal)
    }

    fn task_id(&self) -> TaskId {
        numeric_task_id(17)
    }

    fn should_run(&self, _ctx: &Context) -> bool {
        self.calls.should_run.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn needs_elevation(&self, _ctx: &Context) -> bool {
        self.calls.needs_elevation.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        self.calls.run.fetch_add(1, Ordering::SeqCst);
        Ok(TaskResult::Failed("direct".to_string()))
    }
}

#[test]
fn registered_task_forwards_task_contract_and_deduplicates_dependencies() {
    let (ctx, _) = make_static_context(PathBuf::from("/tmp"), None);
    let calls = Arc::new(DelegationCalls::default());
    let existing = TaskId::of::<u8>();
    let additional = TaskId::of::<u16>();
    let task = RegisteredTask::new(DelegatedTask {
        calls: Arc::clone(&calls),
    })
    .requires::<u8>()
    .requires_ids([existing.clone(), additional.clone(), additional.clone()]);

    assert_eq!(task.name(), "delegated-task");
    assert_eq!(task.selector(), "delegated");
    assert_eq!(task.visibility(), TaskVisibility::Internal);
    assert_eq!(task.task_id(), numeric_task_id(17));
    let diagnostic = format!("{task:?}");
    assert!(diagnostic.contains("delegated-task"));
    assert!(diagnostic.contains("ordering_dependencies"));
    assert!(diagnostic.contains("conditional_ordering"));
    assert_eq!(task.dependencies(), &[existing, additional]);
    assert!(task.should_run(&ctx));
    assert!(task.needs_elevation(&ctx));
    assert!(requires_elevation(task.task(), &ctx));
    assert!(matches!(
        task.run(&ctx).unwrap(),
        TaskResult::Failed(reason) if reason == "direct"
    ));

    assert_eq!(calls.should_run.load(Ordering::SeqCst), 2);
    assert_eq!(calls.needs_elevation.load(Ordering::SeqCst), 2);
    assert_eq!(calls.run.load(Ordering::SeqCst), 1);
}

#[test]
fn registered_task_merges_both_edge_kinds() {
    let calls = Arc::new(DelegationCalls::default());
    let blocking = TaskId::of::<u8>();
    let existing = TaskId::of::<u16>();
    let additional = TaskId::of::<u32>();
    let task = RegisteredTask::new(DelegatedTask { calls })
        .requires::<u8>()
        .after::<u16>()
        .after_ids([existing.clone(), additional.clone(), additional.clone()]);

    assert_eq!(task.dependencies(), &[blocking]);
    assert_eq!(task.ordering_dependencies(), &[existing, additional]);
    assert_eq!(task.task_id(), numeric_task_id(17));
}

#[test]
fn execute_skips_non_applicable_task() {
    let (ctx, log) = make_static_context(PathBuf::from("/tmp"), None);
    let task = MockTask {
        name: "test-task",
        should_run: false,
        result: Ok(TaskResult::Ok),
    };

    assert_eq!(execute(&task, &ctx), TaskStatus::NotApplicable);
    assert_eq!(log.failure_count(), 0);
    let entries = log.task_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "test-task");
    assert_eq!(entries[0].status, TaskStatus::NotApplicable);
}

#[test]
fn execute_records_status_reason_and_action_counts() {
    for (result, dry_run, status, message, counts) in [
        (
            Ok(TaskResult::Ok),
            false,
            TaskStatus::Ok,
            None,
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskResult::CheckPassed),
            false,
            TaskStatus::Passed,
            None,
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskStats::changed_with_message("created config file").finish()),
            false,
            TaskStatus::Changed,
            Some("created config file"),
            [1, 0, 0, 0],
        ),
        (
            Err("kaboom".to_string()),
            false,
            TaskStatus::Failed,
            Some("kaboom"),
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskResult::skipped("not needed")),
            false,
            TaskStatus::Skipped,
            Some("not needed"),
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskResult::NotApplicable("empty".into())),
            false,
            TaskStatus::NotApplicable,
            Some("empty"),
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskResult::DryRun),
            true,
            TaskStatus::DryRun,
            None,
            [0, 0, 0, 0],
        ),
        (
            Ok(TaskResult::Failed("git pull failed".into())),
            false,
            TaskStatus::Failed,
            Some("git pull failed"),
            [0, 0, 0, 1],
        ),
    ] {
        let (ctx, log) = make_static_context("/tmp".into(), None);
        let debug_result = format!("{result:?}");
        let task = RegisteredTask::new(MockTask {
            name: "outcome",
            should_run: true,
            result,
        });
        let ctx = ctx.with_dry_run(dry_run).with_require_complete(true);
        let execution = execute_assessed(&task, &TaskAssessment::applicable(), &ctx);
        assert_eq!(execution.status, status, "{debug_result}");
        let expected = if status == TaskStatus::Failed {
            TaskOutcome::Failed
        } else {
            TaskOutcome::Satisfied
        };
        assert_eq!(execution.outcome, expected, "{debug_result}");
        assert_eq!(
            log.failure_count(),
            usize::from(status == TaskStatus::Failed)
        );
        let entries = log.task_entries();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.name, "outcome");
        assert_eq!(entry.status, status);
        assert_eq!(entry.message.as_deref(), message);
        let [applied, planned, skipped, failed] = counts;
        assert_eq!(
            entry.actions,
            ActionCounts {
                applied,
                planned,
                skipped,
                failed,
                ..ActionCounts::default()
            }
        );
    }
}

#[test]
fn mixed_batches_preserve_counts_and_dependency_outcomes_in_every_mode() {
    for dry_run in [false, true] {
        for strict in [false, true] {
            let change = if dry_run {
                TaskStatus::DryRun
            } else {
                TaskStatus::Changed
            };
            let incomplete = if strict {
                TaskStatus::Failed
            } else {
                TaskStatus::Skipped
            };
            for (changed, current, skipped, unmet, failed, status, outcome) in [
                (0, 0, 0, 0, 0, TaskStatus::Ok, TaskOutcome::Satisfied),
                (0, 3, 0, 0, 0, TaskStatus::Ok, TaskOutcome::Satisfied),
                (0, 2, 3, 0, 0, TaskStatus::Skipped, TaskOutcome::Satisfied),
                (1, 0, 0, 0, 0, change, TaskOutcome::Satisfied),
                (3, 5, 2, 0, 0, change, TaskOutcome::Satisfied),
                (2, 1, 1, 3, 0, incomplete, TaskOutcome::Unmet),
                (1, 0, 2, 0, 3, TaskStatus::Failed, TaskOutcome::Failed),
                (3, 1, 2, 4, 5, TaskStatus::Failed, TaskOutcome::Failed),
            ] {
                let (ctx, log) = make_static_context("/fixture".into(), None);
                let ctx = ctx.with_dry_run(dry_run).with_require_complete(strict);
                let stats = TaskStats::new()
                    .with_changed(changed)
                    .with_already_ok(current)
                    .with_skipped(skipped)
                    .with_unmet(unmet)
                    .with_failed(failed);
                let case = format!("{stats:?}, preview={dry_run}, strict={strict}");
                let task = RegisteredTask::new(MockTask {
                    name: "batch-task",
                    should_run: true,
                    result: Ok(stats.finish()),
                });
                let execution = execute_assessed(&task, &TaskAssessment::applicable(), &ctx);
                assert_eq!(execution.outcome, outcome, "{case}");
                assert_eq!(
                    log.failure_count(),
                    usize::from(status == TaskStatus::Failed),
                    "{case}"
                );
                let entries = log.task_entries();
                assert_eq!(entries.len(), 1, "{case}");
                assert_eq!(entries[0].status, status, "{case}");
                let (applied, planned) = if dry_run { (0, changed) } else { (changed, 0) };
                assert_eq!(
                    entries[0].actions,
                    ActionCounts {
                        applied,
                        planned,
                        skipped,
                        unmet,
                        failed,
                        ..ActionCounts::default()
                    },
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn unmet_task_blocks_dependents_even_when_the_run_does_not_fail() {
    for (strict, status) in [(false, TaskStatus::Skipped), (true, TaskStatus::Failed)] {
        let (ctx, log) = make_static_context("/fixture".into(), None);
        let ctx = ctx.with_require_complete(strict).with_dry_run(true);
        let task = RegisteredTask::new(MockTask {
            name: "missing-tool",
            should_run: true,
            result: Ok(TaskResult::unmet("required tool unavailable")),
        });
        let execution = execute_assessed(&task, &TaskAssessment::applicable(), &ctx);
        assert_eq!(execution.outcome, TaskOutcome::Unmet);
        assert_eq!(execution.status, status);
        assert_eq!(log.failure_count(), usize::from(strict));
        let entry = log.task_entries().pop().unwrap();
        assert_eq!(
            entry.actions,
            ActionCounts {
                unmet: 1,
                ..ActionCounts::default()
            }
        );
        assert_eq!(entry.message.as_deref(), Some("required tool unavailable"));
    }
}

#[test]
fn execute_preserves_batch_failure_when_cancellation_was_requested_separately() {
    let (ctx, log) = make_static_context(PathBuf::from("/tmp"), None);
    ctx.cancellation_token().cancel();
    let task = MockTask {
        name: "batch-task",
        should_run: true,
        result: Ok(TaskResult::Batch(TaskStats::new().with_failed(1))),
    };

    assert_eq!(execute(&task, &ctx), TaskStatus::Failed);
    assert_eq!(log.failure_count(), 1);
    assert_eq!(log.task_entries()[0].actions.failed, 1);
}

#[test]
fn execute_detects_cancellation_through_resource_error_wrappers() {
    struct WrappedCancellationTask;

    impl Task for WrappedCancellationTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("wrapped-cancellation")
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            let exec = crate::infra::exec::ExecError::Cancelled {
                command: "wrapped command".to_string(),
                result: crate::infra::exec::ExecResult::failure("", "", None),
            };
            let resource = crate::engine::resource::ResourceError::from(anyhow::Error::new(
                crate::engine::resource::ResourceError::from(exec),
            ));
            Err(resource.into())
        }
    }

    let (ctx, log) = make_static_context(PathBuf::from("/tmp"), None);
    let task = WrappedCancellationTask;

    assert_eq!(execute(&task, &ctx), TaskStatus::Interrupted);
    assert_eq!(log.failure_count(), 0);
}

#[test]
fn execute_checks_applicability_before_running_task() {
    let (ctx, log) = make_static_context(PathBuf::from("/tmp"), None);
    let ran = Arc::new(AtomicBool::new(false));
    let task = GatedTask {
        ran: Arc::clone(&ran),
        should_run: false,
        needs_elevation: false,
    };

    execute(&task, &ctx);

    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(log.failure_count(), 0);
}

#[test]
fn requires_elevation_respects_applicability_prediction_and_dry_run() {
    let (ctx, _) = make_static_context("/tmp".into(), None);
    for should_run in [false, true] {
        for needs_elevation in [false, true] {
            let task = GatedTask {
                ran: Arc::new(AtomicBool::new(false)),
                should_run,
                needs_elevation,
            };
            for dry_run in [false, true] {
                assert_eq!(
                    requires_elevation(&task, &ctx.with_dry_run(dry_run)),
                    should_run && needs_elevation && !dry_run,
                    "applicable={should_run}, elevation={needs_elevation}, dry_run={dry_run}"
                );
            }
        }
    }
}

#[test]
fn assessment_evaluates_applicability_once_for_unelevated_tasks() {
    struct CountingGate {
        should_run_calls: Arc<AtomicUsize>,
    }

    impl Task for CountingGate {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("counting-gate")
        }
        fn should_run(&self, _ctx: &Context) -> bool {
            self.should_run_calls.fetch_add(1, Ordering::SeqCst);
            true
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }

    let (ctx, _) = make_static_context(PathBuf::from("/tmp"), None);
    let should_run_calls = Arc::new(AtomicUsize::new(0));
    let task = CountingGate {
        should_run_calls: Arc::clone(&should_run_calls),
    };

    assert!(!requires_elevation(&task, &ctx));
    assert_eq!(
        should_run_calls.load(Ordering::SeqCst),
        1,
        "the unified assessment must evaluate applicability exactly once"
    );
}

#[test]
fn precomputed_assessment_is_reused_during_execution() {
    struct CountingAssessment {
        should_run_calls: Arc<AtomicUsize>,
        elevation_calls: Arc<AtomicUsize>,
        ran: Arc<AtomicBool>,
    }

    impl Task for CountingAssessment {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("counting-assessment")
        }

        fn should_run(&self, _ctx: &Context) -> bool {
            self.should_run_calls.fetch_add(1, Ordering::SeqCst);
            true
        }

        fn needs_elevation(&self, _ctx: &Context) -> bool {
            self.elevation_calls.fetch_add(1, Ordering::SeqCst);
            false
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            self.ran.store(true, Ordering::SeqCst);
            Ok(TaskResult::Ok)
        }
    }

    let (ctx, _) = make_static_context(PathBuf::from("/tmp"), None);
    let should_run_calls = Arc::new(AtomicUsize::new(0));
    let elevation_calls = Arc::new(AtomicUsize::new(0));
    let ran = Arc::new(AtomicBool::new(false));
    let task = RegisteredTask::new(CountingAssessment {
        should_run_calls: Arc::clone(&should_run_calls),
        elevation_calls: Arc::clone(&elevation_calls),
        ran: Arc::clone(&ran),
    });

    let assessment = task.assess(&ctx, &mut AssessmentInputs::new(&|_| false));
    assert!(!assessment.requires_elevation());
    assert_eq!(
        execute_assessed(&task, &assessment, &ctx).status,
        TaskStatus::Ok
    );

    assert!(ran.load(Ordering::SeqCst));
    assert_eq!(should_run_calls.load(Ordering::SeqCst), 1);
    assert_eq!(elevation_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn task_id_record_key_and_assessment_debug() {
    let type_key = TaskId::of::<()>().record_key();
    assert!(type_key.starts_with("type:"), "{type_key}");
    let dyn_key = TaskId::dynamic::<()>("slot-a").record_key();
    assert!(
        dyn_key.starts_with("named:") && dyn_key.ends_with(":slot-a"),
        "{dyn_key}"
    );
    assert_ne!(type_key, dyn_key);

    let inputs = AssessmentInputs::new(&|_| false);
    assert_eq!(
        format!("{inputs:?}"),
        "AssessmentInputs { provider_stability: [], .. }"
    );
}

#[test]
fn empty_resource_task_bodies_skip_discovery() {
    let (ctx, _) = make_static_context("/fixture".into(), None);
    let loads = AtomicUsize::new(0);
    let checks = AtomicUsize::new(0);
    let opts = ProcessOpts::strict("install");

    let direct = run_resource_task(&ctx, Vec::<DummyResource>::new(), &opts).unwrap();
    let batch = run_batch_resource_task(
        &ctx,
        Vec::<DummyResource>::new(),
        |_, _| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        |_, &()| {
            checks.fetch_add(1, Ordering::SeqCst);
            Ok(ResourceState::Correct)
        },
        &opts,
    )
    .unwrap();
    for result in [direct, batch] {
        assert!(matches!(
            result,
            TaskResult::NotApplicable(reason) if reason == "nothing configured"
        ));
    }
    assert_eq!(loads.load(Ordering::SeqCst), 0);
    assert_eq!(checks.load(Ordering::SeqCst), 0);
}

#[test]
fn resource_task_records_one_outcome_per_prepared_resource() {
    let (ctx, _) = make_static_context("/fixture".into(), None);
    let result = run_resource_task(
        &ctx,
        vec![DummyResource, DummyResource, DummyResource],
        &ProcessOpts::strict("install"),
    )
    .unwrap();

    let TaskResult::Batch(stats) = result else {
        panic!("expected one outcome per configured item");
    };
    assert_eq!(stats.already_ok_count(), 3);
    assert_eq!(stats.changed_count(), 0);
    assert_eq!(stats.failed_count(), 0);
    assert_eq!(stats.skipped_count(), 0);
}

#[test]
fn failed_batch_load_never_checks_or_applies_resources() {
    for parallel in [false, true] {
        for dry_run in [false, true] {
            let (ctx, _) = make_static_context("/fixture".into(), None);
            let ctx = ctx.with_parallel(parallel).with_dry_run(dry_run);
            let loads = AtomicUsize::new(0);
            let checks = AtomicUsize::new(0);
            let error = run_batch_resource_task(
                &ctx,
                vec![DummyResource, DummyResource, DummyResource],
                |resources, _| {
                    loads.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(resources.len(), 3);
                    Err::<(), _>(
                        std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "batch discovery denied",
                        )
                        .into(),
                    )
                },
                |_, &()| {
                    checks.fetch_add(1, Ordering::SeqCst);
                    panic!("state lookup must not run without a loaded cache")
                },
                &ProcessOpts::strict("install"),
            )
            .unwrap_err();

            assert_eq!(loads.load(Ordering::SeqCst), 1);
            assert_eq!(checks.load(Ordering::SeqCst), 0);
            let cause = error.downcast_ref::<std::io::Error>().unwrap();
            assert_eq!(cause.kind(), std::io::ErrorKind::PermissionDenied);
            assert_eq!(cause.to_string(), "batch discovery denied");
            let report = error.downcast_ref::<crate::engine::BatchReport>().unwrap();
            assert_eq!(report.completion(), crate::engine::BatchCompletion::Failed);
            assert_eq!(report.not_attempted_count(), 3);
            assert_eq!(report.interrupted_count(), 0);
            assert_eq!(report.stats().failed_count(), 0);
            assert_eq!(report.stats().changed_count(), 0);
        }
    }
}

#[test]
fn batch_load_failure_and_cancellation_record_every_unattempted_resource() {
    struct InventoryTask {
        interrupted: bool,
        cancel_during_load: bool,
        loads: AtomicUsize,
    }

    impl Task for InventoryTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("inventory")
        }

        fn run(&self, ctx: &Context) -> Result<TaskResult> {
            run_batch_resource_task(
                ctx,
                vec![DummyResource, DummyResource, DummyResource],
                |_, ctx| {
                    self.loads.fetch_add(1, Ordering::SeqCst);
                    if self.cancel_during_load {
                        ctx.cancellation_token().cancel();
                    }
                    Err::<(), _>(if self.interrupted {
                        crate::infra::exec::ExecError::Cancelled {
                            command: "inventory query".into(),
                            result: crate::infra::exec::ExecResult::failure("", "", None),
                        }
                        .into()
                    } else {
                        std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "inventory denied",
                        )
                        .into()
                    })
                },
                |_, &()| panic!("failed inventory must never query resource state"),
                &ProcessOpts::lenient("configure"),
            )
        }
    }

    for parallel in [false, true] {
        for dry_run in [false, true] {
            for (pre_cancelled, interrupted, cancel_during_load) in [
                (false, false, false),
                (false, true, false),
                (false, false, true),
                (true, false, false),
            ] {
                let (ctx, log) = make_static_context("/fixture".into(), None);
                let ctx = ctx.with_parallel(parallel).with_dry_run(dry_run);
                if pre_cancelled {
                    ctx.cancellation_token().cancel();
                }
                let task = InventoryTask {
                    interrupted,
                    cancel_during_load,
                    loads: AtomicUsize::new(0),
                };
                let stopped_by_cancellation = pre_cancelled || interrupted;
                let expected = if stopped_by_cancellation {
                    TaskStatus::Interrupted
                } else {
                    TaskStatus::Failed
                };
                assert_eq!(execute(&task, &ctx), expected);
                assert_eq!(
                    task.loads.load(Ordering::SeqCst),
                    usize::from(!pre_cancelled)
                );
                let entry = log.task_entries().pop().unwrap();
                assert_eq!(
                    entry.actions,
                    ActionCounts {
                        not_attempted: 3,
                        ..ActionCounts::default()
                    },
                    "shared query failure does not invent a failed or interrupted resource"
                );
                let message = entry.message.unwrap();
                assert!(message.contains("3 not attempted"), "{message}");
                if !stopped_by_cancellation {
                    assert!(message.contains("inventory denied"), "{message}");
                }
                assert_eq!(log.failure_count(), usize::from(!stopped_by_cancellation));
            }
        }
    }
}

#[test]
fn inapplicable_registered_task_skips_elevation_and_conditional_ordering_probes() {
    struct InapplicableTask;
    impl Task for InapplicableTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("inapplicable-task")
        }

        fn should_run(&self, _ctx: &Context) -> bool {
            false
        }

        fn needs_elevation(&self, _ctx: &Context) -> bool {
            panic!("inapplicable tasks must not probe elevation")
        }

        fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
            panic!("inapplicable tasks must not probe ordering requirements")
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("a gated task must not run")
        }
    }

    let (ctx, log) = make_static_context("/fixture".into(), None);
    let dependency = TaskId::of::<DummyResource>();
    let registered = RegisteredTask::new(InapplicableTask)
        .after::<DummyResource>()
        .waive_ordering_when(
            std::slice::from_ref(&dependency),
            Requirement::new("provider-stable", |_, _| {
                panic!("inapplicable tasks must not probe provider stability")
            }),
        );
    let assessment = registered.assess(&ctx, &mut AssessmentInputs::new(&|_| true));
    assert!(!assessment.is_applicable());
    assert!(!assessment.requires_elevation());
    assert!(!assessment.ordering_satisfied(&dependency));
    assert_eq!(
        execute_assessed(&registered, &assessment, &ctx).status,
        TaskStatus::NotApplicable
    );
    let entries = log.task_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].task_id, InapplicableTask.log_key());
    assert_eq!(entries[0].duration, None);
}

#[test]
fn persistent_task_identity_preserves_dynamic_kind_and_registered_identity() {
    struct IdentityTask {
        id: TaskId,
    }
    impl Task for IdentityTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("same display name")
        }
        fn task_id(&self) -> TaskId {
            self.id.clone()
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }
    let named = IdentityTask {
        id: TaskId::dynamic::<IdentityTask>("5"),
    };
    let other_key = IdentityTask {
        id: TaskId::dynamic::<IdentityTask>("6"),
    };
    assert_ne!(named.task_id(), numeric_task_id(5));
    assert_ne!(named.log_key(), other_key.log_key());
    assert_eq!(
        named.log_key(),
        format!("{}#named:5", std::any::type_name::<IdentityTask>())
    );
    let key = named.log_key();
    let registered = RegisteredTask::new(named);
    assert_eq!(registered.log_key(), key);
}

#[test]
fn structured_outcomes_replace_duplicate_events_and_preserve_warnings() {
    use crate::infra::logging::{LogEvent, MsgKind, Output, TaskEntry, TaskRecorder};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Captured {
        messages: Mutex<Vec<(MsgKind, String)>>,
        events: Mutex<Vec<LogEvent>>,
        results: Mutex<Vec<TaskEntry>>,
    }
    impl Output for Captured {
        fn emit(&self, kind: MsgKind, message: std::borrow::Cow<'_, str>) {
            self.messages
                .lock()
                .unwrap()
                .push((kind, message.into_owned()));
        }
        fn run_task_event(&self, event: LogEvent, _task: &str, _message: &str) {
            self.events.lock().unwrap().push(event);
        }
    }
    impl TaskRecorder for Captured {
        fn record_task(&self, task: TaskEntry) {
            self.results.lock().unwrap().push(task);
        }
    }

    for (result, strict, status, warns) in [
        (
            TaskResult::unmet("missing tool"),
            false,
            TaskStatus::Skipped,
            false,
        ),
        (
            TaskResult::unmet("missing tool"),
            true,
            TaskStatus::Failed,
            true,
        ),
        (
            TaskResult::Batch(TaskStats::changed()),
            false,
            TaskStatus::Changed,
            false,
        ),
        (
            TaskResult::Batch(TaskStats::changed().with_failed(1)),
            false,
            TaskStatus::Failed,
            true,
        ),
    ] {
        let output = Arc::new(Captured::default());
        let (ctx, _) = make_static_context("/fixture".into(), None);
        let ctx = ctx.with_log(output.clone()).with_require_complete(strict);
        let task = MockTask {
            name: "outcome",
            should_run: true,
            result: Ok(result),
        };
        assert_eq!(execute(&task, &ctx), status);
        assert_eq!(*output.events.lock().unwrap(), [LogEvent::TaskStart]);
        let results = output.results.lock().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, status);
        drop(results);
        let warned = output
            .messages
            .lock()
            .unwrap()
            .iter()
            .any(|(kind, message)| *kind == MsgKind::Warn && message.starts_with("failed: "));
        assert_eq!(warned, warns);
    }
}

#[test]
fn conditional_ordering_is_assessed_once_without_changing_static_edges() {
    struct ReadyTask(bool);
    impl Task for ReadyTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("ready consumer")
        }
        fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
            vec![Requirement::new("consumer-input", |_, _| {
                Ok(if self.0 {
                    crate::engine::RequirementState::Satisfied(())
                } else {
                    crate::engine::RequirementState::unsatisfied("consumer not ready")
                })
            })]
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }
    let (ctx, _log) = make_static_context(PathBuf::from("/tmp"), None);
    for consumer_ready in [false, true] {
        for provider_ready in [false, true] {
            let probes = Arc::new(AtomicUsize::new(0));
            let count = Arc::clone(&probes);
            let id = TaskId::of::<DummyResource>();
            let task = RegisteredTask::new(ReadyTask(consumer_ready))
                .after::<DummyResource>()
                .waive_ordering_when(
                    std::slice::from_ref(&id),
                    Requirement::new("provider-stable", move |_, _| {
                        count.fetch_add(1, Ordering::SeqCst);
                        Ok(if provider_ready {
                            crate::engine::RequirementState::Satisfied(())
                        } else {
                            crate::engine::RequirementState::unsatisfied(
                                "provider has pending work",
                            )
                        })
                    }),
                );
            assert!(
                !task
                    .assess(&ctx, &mut AssessmentInputs::new(&|_| false))
                    .ordering_satisfied(&id)
            );
            assert_eq!(probes.load(Ordering::SeqCst), 0);
            let assessment = task.assess(
                &ctx,
                &mut AssessmentInputs::new(&|provider| provider == &id),
            );
            assert_eq!(
                assessment.ordering_satisfied(&id),
                consumer_ready && provider_ready
            );
            assert_eq!(probes.load(Ordering::SeqCst), usize::from(consumer_ready));
            assert_eq!(task.ordering_dependencies(), &[id]);
        }
    }
}

#[test]
fn default_readiness_keeps_conditional_dependencies() {
    let (ctx, _log) = make_static_context(PathBuf::from("/tmp"), None);
    let dependency = TaskId::of::<DummyResource>();
    let task = RegisteredTask::new(MockTask {
        name: "no readiness declaration",
        should_run: true,
        result: Ok(TaskResult::Ok),
    })
    .after::<DummyResource>()
    .waive_ordering_when(
        std::slice::from_ref(&dependency),
        Requirement::new("provider-stable", |_, _| {
            panic!("without consumer requirements, provider proof must not be queried")
        }),
    );
    assert!(
        !task
            .assess(&ctx, &mut AssessmentInputs::new(&|_| true))
            .ordering_satisfied(&dependency)
    );
}

#[test]
fn unknown_consumer_or_provider_requirements_never_waive_ordering() {
    struct Consumer(bool);
    impl Task for Consumer {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("consumer")
        }
        fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
            vec![Requirement::new("consumer-input", |_, _| {
                anyhow::ensure!(!self.0, "cannot inspect consumer");
                Ok(crate::engine::RequirementState::Satisfied(()))
            })]
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("assessment must never execute the task")
        }
    }
    let (ctx, _) = make_static_context("/tmp".into(), None);
    for consumer_unknown in [false, true] {
        let dependency = TaskId::of::<DummyResource>();
        let calls = Arc::new(AtomicUsize::new(0));
        let probe_calls = Arc::clone(&calls);
        let task = RegisteredTask::new(Consumer(consumer_unknown))
            .after::<DummyResource>()
            .waive_ordering_when(
                std::slice::from_ref(&dependency),
                Requirement::new("provider-stable", move |_, _| {
                    probe_calls.fetch_add(1, Ordering::SeqCst);
                    anyhow::bail!("cannot inspect provider")
                }),
            );
        assert!(
            !task
                .assess(&ctx, &mut AssessmentInputs::new(&|_| true))
                .ordering_satisfied(&dependency)
        );
        assert_eq!(calls.load(Ordering::SeqCst), usize::from(!consumer_unknown));
    }
}
