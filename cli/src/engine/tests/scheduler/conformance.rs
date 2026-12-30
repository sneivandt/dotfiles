//! Mode-independent readiness, outcomes, cancellation, and phase boundaries.

use super::*;
use crate::engine::{Requirement, RequirementState, process_requirement};
use std::sync::atomic::AtomicBool;

#[test]
fn claims_do_not_propagate_failures_and_are_released_after_errors_and_panics() {
    for behavior in [Behavior::Error, Behavior::PanicStr] {
        conformance("exclusive access is not a dependency", |mode, ctx, log| {
            let claim = AccessClaim::exclusive("fixture", "document");
            let failed = TestTask::builder("failed")
                .returning(behavior.clone())
                .claims(vec![claim.clone()])
                .build();
            let independent = TestTask::builder("independent")
                .claims(vec![claim.clone()])
                .build();
            let summary = mode.run(&[&failed, &independent], ctx, log, None);
            failed.assert_ran(true);
            independent.assert_ran(true);
            independent.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
            assert_eq!(summary.failure_count(), 1);
            assert!(ctx.try_access(&[claim]).unwrap().is_some());
            summary
        });
    }
}

#[test]
fn claims_are_acquired_after_dependency_waits_and_forwarded_by_registered_tasks() {
    conformance("shared claims across a real edge", |mode, ctx, log| {
        let claim = AccessClaim::exclusive("fixture", "document");
        let provider = TestTask::builder("provider")
            .claims(vec![claim.clone()])
            .build();
        let consumer = TestTask::builder("consumer")
            .after(&[&provider])
            .claims(vec![claim.clone()])
            .build();
        assert_eq!(consumer.access_claims(ctx), vec![claim.clone()]);
        let summary = mode.run(&[&consumer, &provider], ctx, log, None);
        assert_eq!(summary.failure_count(), 0);
        assert!(ctx.try_access(&[claim]).unwrap().is_some());
        summary
    });
}

#[test]
fn independent_missing_and_empty_graphs() {
    conformance("empty", |mode, ctx, log| {
        let summary = mode.run(&[], ctx, log, None);
        assert_eq!(summary, ExecutionSummary::default());
        assert!(log.task_entries().is_empty());
        summary
    });
    for count in [1, 2] {
        conformance("independent and filtered dependencies", |mode, ctx, log| {
            let missing = TestTask::new("filtered-out");
            let first = TestTask::builder("first").after(&[&missing]).build();
            let second = TestTask::new("second");
            let tasks: &[&RegisteredTask] = &[&first, &second];
            let summary = mode.run(&tasks[..count], ctx, log, None);
            first.assert_ran(true);
            second.assert_ran(count == 2);
            missing.assert_ran(false);
            assert_eq!(summary.failure_count(), 0);
            summary
        });
    }
}

#[test]
fn readiness_follows_edges_not_catalog_order() {
    conformance("diamond with reversed catalog", |mode, ctx, log| {
        let root = TestTask::new("root");
        let left = TestTask::builder("left").after(&[&root]).build();
        let right = TestTask::builder("right").after(&[&root]).build();
        let leaf = TestTask::builder("leaf").after(&[&left, &right]).build();
        let summary = mode.run(&[&leaf, &right, &left, &root], ctx, log, None);
        for task in [&root, &left, &right, &leaf] {
            task.assert_ran(true);
            task.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
        }
        assert_eq!(summary.failure_count(), 0);
        summary
    });
}

#[test]
fn failure_and_panic_block_transitively_without_stopping_independent_work() {
    let cases = [
        (
            "failed result",
            Behavior::Return(TaskResult::Failed("simulated failure".into())),
            "simulated failure",
        ),
        ("error", Behavior::Error, "simulated error"),
        (
            "borrowed panic",
            Behavior::PanicStr,
            "task panicked: simulated panic",
        ),
        (
            "owned panic",
            Behavior::PanicString,
            "task panicked: owned panic",
        ),
        ("opaque panic", Behavior::PanicOpaque, "task panicked"),
    ];
    for (name, behavior, message) in cases {
        conformance(name, |mode, ctx, log| {
            let root = TestTask::builder("root")
                .returning(behavior.clone())
                .build();
            let child = TestTask::builder("child").after(&[&root]).build();
            let leaf = TestTask::builder("leaf").after(&[&child]).build();
            let independent = TestTask::new("independent");
            let summary = mode.run(&[&leaf, &child, &root, &independent], ctx, log, None);
            root.assert_ran(true);
            root.assert_record(
                log,
                &summary,
                TaskStatus::Failed,
                TaskOutcome::Failed,
                Some(message),
            );
            for task in [&child, &leaf] {
                task.assert_ran(false);
                task.assert_record(
                    log,
                    &summary,
                    TaskStatus::Blocked,
                    TaskOutcome::Blocked,
                    Some("blocked by failed dependency: root"),
                );
            }
            independent.assert_ran(true);
            independent.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
            assert_eq!(summary.failure_count(), 1, "{name}: only the root failed");
            assert_eq!(log.failure_count(), 1);
            summary
        });
    }
}

#[test]
fn incomplete_dependencies_block_in_both_completion_policies() {
    for require_complete in [false, true] {
        conformance("incomplete dependency", |mode, ctx, log| {
            let ctx = ctx.with_require_complete(require_complete);
            let root = TestTask::builder("incomplete")
                .returning(Behavior::Return(TaskResult::unmet(
                    "prerequisite unavailable",
                )))
                .build();
            let child = TestTask::builder("child").after(&[&root]).build();
            let summary = mode.run(&[&child, &root], &ctx, log, None);
            let status = if require_complete {
                TaskStatus::Failed
            } else {
                TaskStatus::Skipped
            };
            root.assert_record(
                log,
                &summary,
                status,
                TaskOutcome::Unmet,
                Some("prerequisite unavailable"),
            );
            child.assert_ran(false);
            child.assert_record(
                log,
                &summary,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some("blocked by incomplete dependency: incomplete"),
            );
            assert_eq!(summary.failure_count(), usize::from(require_complete));
            summary
        });
    }
}

#[test]
fn harmless_results_and_inapplicability_satisfy_dependencies() {
    let cases = [
        ("ok", TaskResult::Ok, TaskStatus::Ok, None),
        (
            "skip",
            TaskResult::skipped("deliberate skip"),
            TaskStatus::Skipped,
            Some("deliberate skip"),
        ),
        (
            "not applicable",
            TaskResult::NotApplicable("no items".into()),
            TaskStatus::NotApplicable,
            Some("no items"),
        ),
        ("dry run", TaskResult::DryRun, TaskStatus::DryRun, None),
        ("check", TaskResult::CheckPassed, TaskStatus::Passed, None),
    ];
    for (name, result, status, message) in cases {
        conformance(name, |mode, ctx, log| {
            let root = TestTask::builder("root")
                .returning(Behavior::Return(result.clone()))
                .build();
            let child = TestTask::builder("child").after(&[&root]).build();
            let inapplicable = TestTask::builder("inapplicable")
                .returning(Behavior::PanicStr)
                .applicable(false)
                .build();
            let other = TestTask::builder("other").after(&[&inapplicable]).build();
            let summary = mode.run(&[&child, &other, &root, &inapplicable], ctx, log, None);
            root.assert_record(log, &summary, status, TaskOutcome::Satisfied, message);
            inapplicable.assert_ran(false);
            inapplicable.assert_record(
                log,
                &summary,
                TaskStatus::NotApplicable,
                TaskOutcome::Satisfied,
                None,
            );
            for task in [&child, &other] {
                task.assert_ran(true);
                task.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
            }
            assert_eq!(summary.failure_count(), 0);
            summary
        });
    }
}

#[test]
fn ordering_only_edges_wait_without_propagating_failure() {
    conformance("ordering-only chain and mixed edge", |mode, ctx, log| {
        let failed = TestTask::builder("failed")
            .returning(Behavior::Error)
            .build();
        let blocked = TestTask::builder("blocked").after(&[&failed]).build();
        let incomplete = TestTask::builder("incomplete")
            .returning(Behavior::Return(TaskResult::unmet("missing")))
            .build();
        let ordered = TestTask::builder("ordered")
            .ordered_after(&[&failed, &blocked, &incomplete])
            .build();
        let mixed = TestTask::builder("mixed")
            .after(&[&failed])
            .ordered_after(&[&failed])
            .build();
        let summary = mode.run(
            &[&mixed, &ordered, &blocked, &failed, &incomplete],
            ctx,
            log,
            None,
        );
        ordered.assert_ran(true);
        ordered.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
        mixed.assert_ran(false);
        mixed.assert_record(
            log,
            &summary,
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by failed dependency: failed"),
        );
        assert_eq!(summary.failure_count(), 1);
        summary
    });
}

#[test]
fn dynamic_identity_disambiguates_same_label_records_and_edges() {
    conformance("same display name", |mode, ctx, log| {
        let successful = TestTask::builder("successful")
            .name("same-display-name")
            .build();
        let failed = TestTask::builder("failed")
            .name("same-display-name")
            .returning(Behavior::Error)
            .build();
        let allowed = TestTask::builder("allowed").after(&[&successful]).build();
        let blocked = TestTask::builder("blocked").after(&[&failed]).build();
        let summary = mode.run(&[&blocked, &allowed, &failed, &successful], ctx, log, None);
        successful.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
        failed.assert_record(
            log,
            &summary,
            TaskStatus::Failed,
            TaskOutcome::Failed,
            Some("simulated error"),
        );
        allowed.assert_ran(true);
        blocked.assert_ran(false);
        blocked.assert_record(
            log,
            &summary,
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by failed dependency: same-display-name"),
        );
        assert_eq!(summary.failure_count(), 1);
        summary
    });
}

#[test]
fn cancellation_before_dispatch_and_after_start_records_every_task() {
    for pre_cancelled in [false, true] {
        conformance("cooperative cancellation", |mode, ctx, log| {
            let root = TestTask::builder("root")
                .returning(Behavior::Cancel)
                .build();
            let child = TestTask::builder("child").after(&[&root]).build();
            let ordered = TestTask::builder("ordered")
                .ordered_after(&[&child])
                .build();
            if pre_cancelled {
                ctx.cancellation_token().cancel();
            }
            let summary = mode.run(&[&ordered, &child, &root], ctx, log, None);
            root.assert_ran(!pre_cancelled);
            if pre_cancelled {
                root.assert_record(
                    log,
                    &summary,
                    TaskStatus::Interrupted,
                    TaskOutcome::Cancelled,
                    Some("cancelled"),
                );
            } else {
                root.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
            }
            for task in [&child, &ordered] {
                task.assert_ran(false);
                task.assert_record(
                    log,
                    &summary,
                    TaskStatus::Interrupted,
                    TaskOutcome::Cancelled,
                    Some("cancelled"),
                );
            }
            assert_eq!(summary.failure_count(), 0);
            summary
        });
    }
}

#[test]
fn interrupted_execution_cancels_transitive_dependents_but_not_independent_work() {
    conformance("typed cancellation", |mode, ctx, log| {
        let root = TestTask::builder("interrupted")
            .returning(Behavior::Interrupted)
            .build();
        let child = TestTask::builder("child").after(&[&root]).build();
        let ordered = TestTask::builder("ordered").ordered_after(&[&root]).build();
        let leaf = TestTask::builder("leaf").after(&[&ordered]).build();
        let ordered_leaf = TestTask::builder("ordered-leaf")
            .ordered_after(&[&child])
            .build();
        let independent = TestTask::new("independent");
        let summary = mode.run(
            &[&leaf, &ordered_leaf, &child, &ordered, &root, &independent],
            ctx,
            log,
            None,
        );
        root.assert_ran(true);
        root.assert_record(
            log,
            &summary,
            TaskStatus::Interrupted,
            TaskOutcome::Cancelled,
            Some("interrupted"),
        );
        for task in [&child, &ordered, &leaf, &ordered_leaf] {
            task.assert_ran(false);
            task.assert_record(
                log,
                &summary,
                TaskStatus::Interrupted,
                TaskOutcome::Cancelled,
                Some("cancelled"),
            );
        }
        independent.assert_ran(true);
        independent.assert_record(log, &summary, TaskStatus::Ok, TaskOutcome::Satisfied, None);
        assert!(
            !ctx.is_cancelled(),
            "typed interruption alone propagates over both edge kinds"
        );
        assert_eq!(summary.failure_count(), 0);
        summary
    });
}

#[test]
fn dependency_failure_precedes_cancellation_and_incomplete_results() {
    for reversed in [false, true] {
        conformance("deterministic blocking reason", |mode, ctx, log| {
            let failed = TestTask::builder("failed")
                .returning(Behavior::Error)
                .build();
            let incomplete = TestTask::builder("incomplete")
                .returning(Behavior::Return(TaskResult::unmet("missing")))
                .build();
            let cancel = TestTask::builder("cancel")
                .returning(Behavior::Cancel)
                .ordered_after(&[&failed, &incomplete])
                .build();
            let interrupted = TestTask::builder("interrupted").after(&[&cancel]).build();
            let deps = if reversed {
                [&interrupted, &incomplete, &failed]
            } else {
                [&failed, &incomplete, &interrupted]
            };
            let child = TestTask::builder("child").after(&deps).build();
            let summary = mode.run(
                &[&child, &interrupted, &cancel, &incomplete, &failed],
                ctx,
                log,
                None,
            );
            cancel.assert_ran(true);
            child.assert_ran(false);
            child.assert_record(
                log,
                &summary,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some("blocked by failed dependency: failed"),
            );
            assert!(ctx.is_cancelled());
            assert_eq!(summary.failure_count(), 1);
            summary
        });
    }
}

#[test]
fn previous_phase_outcomes_preserve_blocking_and_ordering_semantics() {
    let cases = [
        (TaskOutcome::Satisfied, None),
        (
            TaskOutcome::Unmet,
            Some("blocked by incomplete dependency: earlier"),
        ),
        (
            TaskOutcome::Failed,
            Some("blocked by failed dependency: earlier"),
        ),
        (TaskOutcome::Blocked, Some("blocked by dependency: earlier")),
        (TaskOutcome::Cancelled, Some("cancelled")),
    ];
    for (outcome, reason) in cases {
        conformance("previous-phase result", |mode, ctx, log| {
            let earlier = TestTask::new("earlier");
            let mut prior = ExecutionSummary::default();
            prior.record_outcome(earlier.task_id(), earlier.name(), outcome, false);
            let failed_count = usize::from(outcome == TaskOutcome::Failed);
            let child = TestTask::builder("child").after(&[&earlier]).build();
            let ordered = TestTask::builder("ordered")
                .ordered_after(&[&earlier])
                .build();
            let mut summary = mode.run(&[&child, &ordered], ctx, log, Some(&prior));
            earlier.assert_ran(false);
            child.assert_ran(reason.is_none());
            let (status, expected) = match outcome {
                TaskOutcome::Satisfied => (TaskStatus::Ok, TaskOutcome::Satisfied),
                TaskOutcome::Cancelled => (TaskStatus::Interrupted, TaskOutcome::Cancelled),
                TaskOutcome::Unmet | TaskOutcome::Failed | TaskOutcome::Blocked => {
                    (TaskStatus::Blocked, TaskOutcome::Blocked)
                }
            };
            child.assert_record(log, &summary, status, expected, reason);
            let cancelled = outcome == TaskOutcome::Cancelled;
            ordered.assert_ran(!cancelled);
            ordered.assert_record(
                log,
                &summary,
                if cancelled {
                    TaskStatus::Interrupted
                } else {
                    TaskStatus::Ok
                },
                if cancelled {
                    TaskOutcome::Cancelled
                } else {
                    TaskOutcome::Satisfied
                },
                cancelled.then_some("cancelled"),
            );
            assert_eq!(
                summary.failure_count(),
                0,
                "prior failures must not be counted twice"
            );
            assert_eq!(summary.outcome(&earlier.task_id()), None);
            summary.merge(prior);
            assert_eq!(summary.failure_count(), failed_count);
            assert_eq!(summary.outcome(&earlier.task_id()), Some(outcome));
            summary
        });
    }
}

#[test]
fn mixed_phase_dependencies_keep_the_original_failure_and_edge_policy() {
    for (prior_name, current_name, expected_cause) in [
        ("z-prior", "a-current", "z-prior"),
        ("a-prior", "z-current", "z-current"),
    ] {
        conformance("mixed-phase failure precedence", |mode, ctx, log| {
            let earlier = TestTask::new(prior_name);
            let cancelled = TestTask::new("earlier-cancelled");
            let mut prior = ExecutionSummary::default();
            prior.record_outcome(
                earlier.task_id(),
                earlier.name(),
                TaskOutcome::Failed,
                false,
            );
            prior.record_outcome(
                cancelled.task_id(),
                cancelled.name(),
                TaskOutcome::Cancelled,
                false,
            );
            let current = TestTask::builder(current_name)
                .returning(Behavior::Error)
                .build();
            let middle = TestTask::builder("middle").after(&[&current]).build();
            let leaf = TestTask::builder("leaf")
                .after(&[&middle, &earlier])
                .ordered_after(&[&earlier, &cancelled])
                .build();
            let ordered = TestTask::builder("ordered")
                .ordered_after(&[&middle, &earlier])
                .build();

            let mut summary = mode.run(
                &[&leaf, &ordered, &middle, &current],
                ctx,
                log,
                Some(&prior),
            );

            middle.assert_ran(false);
            middle.assert_record(
                log,
                &summary,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some(&format!("blocked by failed dependency: {current_name}")),
            );
            leaf.assert_ran(false);
            leaf.assert_record(
                log,
                &summary,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some(&format!("blocked by failed dependency: {expected_cause}")),
            );
            ordered.assert_ran(true);
            assert_eq!(summary.failure_count(), 1);
            summary.merge(prior);
            assert_eq!(summary.failure_count(), 2);
            summary
        });
    }
}

#[test]
fn completed_phase_results_are_used_by_later_dispatch() {
    conformance("two actual execution phases", |mode, ctx, log| {
        let root = TestTask::builder("root").returning(Behavior::Error).build();
        let child = TestTask::builder("child").after(&[&root]).build();
        let ordered = TestTask::builder("ordered").ordered_after(&[&root]).build();
        let mut first = mode.run(&[&root], ctx, log, None);
        let second = mode.run(&[&child, &ordered], ctx, log, Some(&first));
        child.assert_ran(false);
        child.assert_record(
            log,
            &second,
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by failed dependency: root"),
        );
        ordered.assert_ran(true);
        first.merge(second);
        assert_eq!(first.failure_count(), 1);
        assert_eq!(first.outcome(&child.task_id()), Some(TaskOutcome::Blocked));
        first.record_outcome(
            TestTask::new("pre-dispatch").task_id(),
            "pre-dispatch",
            TaskOutcome::Failed,
            false,
        );
        assert_eq!(
            first.failure_count(),
            2,
            "pre-dispatch failures survive merging"
        );
        first
    });
}

#[test]
fn satisfied_ordering_never_waives_blocking_dependencies() {
    conformance(
        "readiness does not waive failure blocking",
        |mode, ctx, log| {
            let provider = TestTask::builder("provider")
                .returning(Behavior::Error)
                .build();
            let ordered = TestTask::builder("ordered")
                .ordered_after(&[&provider])
                .satisfied_ordering(vec![provider.task_id()])
                .build();
            let blocking = TestTask::builder("blocking")
                .after(&[&provider])
                .satisfied_ordering(vec![provider.task_id()])
                .build();
            let summary = mode.run(&[&ordered, &blocking, &provider], ctx, log, None);
            ordered.assert_ran(true);
            blocking.assert_ran(false);
            assert_eq!(summary.failure_count(), 1);
            summary
        },
    );
}

#[test]
fn conditional_ordering_applies_to_prior_phase_outcomes() {
    conformance("prior phase readiness", |mode, ctx, log| {
        let provider = TestTask::new("earlier-provider");
        let ready = TestTask::builder("ready")
            .ordered_after(&[&provider])
            .satisfied_ordering(vec![provider.task_id()])
            .build();
        let waiting = TestTask::builder("waiting")
            .ordered_after(&[&provider])
            .build();
        let mut prior = ExecutionSummary::default();
        prior.record_outcome(
            provider.task_id(),
            provider.name(),
            TaskOutcome::Cancelled,
            false,
        );
        let summary = mode.run(&[&ready, &waiting], ctx, log, Some(&prior));
        ready.assert_ran(true);
        waiting.assert_ran(false);
        assert_eq!(
            summary.outcome(&waiting.task_id()),
            Some(TaskOutcome::Cancelled)
        );
        summary
    });
}

struct RequirementProvider {
    available: Arc<AtomicBool>,
    after: bool,
    fails: bool,
}

impl Task for RequirementProvider {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("input provider")
    }

    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        self.available.store(self.after, Ordering::SeqCst);
        anyhow::ensure!(!self.fails, "unrelated provider work failed");
        Ok(TaskResult::Ok)
    }
}

struct RequirementConsumer {
    available: Arc<AtomicBool>,
    unknown: bool,
    probes: Arc<AtomicUsize>,
    mutations: Arc<AtomicUsize>,
}

impl Task for RequirementConsumer {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("input consumer")
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        process_requirement(
            ctx,
            &Requirement::new("fixture-input", |_, _| {
                self.probes.fetch_add(1, Ordering::SeqCst);
                if self.unknown {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "probe refused",
                    )
                    .into());
                }
                Ok(if self.available.load(Ordering::SeqCst) {
                    RequirementState::Satisfied(())
                } else {
                    RequirementState::unsatisfied("fixture input unavailable")
                })
            }),
            |()| {
                self.mutations.fetch_add(1, Ordering::SeqCst);
                Ok(TaskResult::Ok)
            },
        )
    }
}

#[test]
fn requirements_check_actual_inputs_after_selected_providers_finish() {
    use TaskOutcome::{Blocked, Failed, Satisfied, Unmet};
    for (case, initial, provider_result, blocking, unknown, expected) in [
        ("preinstalled", true, None, false, false, Satisfied),
        ("missing, no provider", false, None, false, false, Unmet),
        (
            "provider supplies input",
            false,
            Some((true, false)),
            false,
            false,
            Satisfied,
        ),
        (
            "success without input",
            false,
            Some((false, false)),
            false,
            false,
            Unmet,
        ),
        (
            "usable after failure",
            false,
            Some((true, true)),
            false,
            false,
            Satisfied,
        ),
        (
            "input invalidated",
            true,
            Some((false, false)),
            false,
            false,
            Unmet,
        ),
        ("probe failed", true, None, false, true, Failed),
        (
            "blocking failure",
            true,
            Some((true, true)),
            true,
            false,
            Blocked,
        ),
    ] {
        conformance(case, |mode, ctx, log| {
            let available = Arc::new(AtomicBool::new(initial));
            let (after, fails) = provider_result.unwrap_or((initial, false));
            let provider = RegisteredTask::new(RequirementProvider {
                available: Arc::clone(&available),
                after,
                fails,
            });
            let probes = Arc::new(AtomicUsize::new(0));
            let mutations = Arc::new(AtomicUsize::new(0));
            let consumer = RegisteredTask::new(RequirementConsumer {
                available,
                unknown,
                probes: Arc::clone(&probes),
                mutations: Arc::clone(&mutations),
            });
            let consumer = if blocking {
                consumer.requires_ids([provider.task_id()])
            } else {
                consumer.after_ids([provider.task_id()])
            };
            let mut tasks: Vec<&RegisteredTask> = vec![&consumer];
            if provider_result.is_some() {
                tasks.push(&provider);
            }
            let summary = mode.run(&tasks, ctx, log, None);
            assert_eq!(
                summary.outcome(&consumer.task_id()),
                Some(expected),
                "{case}"
            );
            assert_eq!(
                probes.load(Ordering::SeqCst),
                usize::from(expected != Blocked),
                "{case}: inspect once, only after dependencies allow execution",
            );
            assert_eq!(
                mutations.load(Ordering::SeqCst),
                usize::from(expected == Satisfied),
                "{case}: never mutate without proof",
            );
            if fails {
                assert_eq!(
                    summary.failure_count(),
                    1,
                    "{case}: retain the provider failure"
                );
            }
            summary
        });
    }
}

fn assert_seeded_propagation(
    case: &str,
    require_complete: bool,
    seed: &TaskSeed,
    expected_root: (TaskStatus, TaskOutcome, usize),
    expected_child: (TaskStatus, TaskOutcome, Option<&str>),
    ordered_runs: bool,
) {
    conformance(case, |mode, ctx, log| {
        let ctx = ctx.with_require_complete(require_complete);
        let root = TestTask::new("root");
        let child = TestTask::builder("child").after(&[&root]).build();
        let leaf = TestTask::builder("leaf").after(&[&child]).build();
        let ordered = TestTask::builder("ordered").ordered_after(&[&root]).build();
        let seeded = HashMap::from([(root.task_id(), *seed)]);

        let summary = mode.run_seeded(&[&leaf, &ordered, &child, &root], seeded, &ctx, log, None);

        root.assert_ran(false);
        let entry = root.assert_record(
            log,
            &summary,
            expected_root.0,
            expected_root.1,
            Some(match seed {
                TaskSeed::Delegated => "ran in elevated session",
                TaskSeed::Cancelled => "cancelled",
                TaskSeed::Unmet(reason) | TaskSeed::Failed(reason) => reason,
            }),
        );
        assert_eq!(
            entry.actions,
            ActionCounts {
                unmet: u32::from(expected_root.1 == TaskOutcome::Unmet),
                failed: u32::from(expected_root.1 == TaskOutcome::Failed),
                ..ActionCounts::default()
            }
        );
        for dependent in [&child, &leaf] {
            dependent.assert_ran(expected_child.1 == TaskOutcome::Satisfied);
            dependent.assert_record(
                log,
                &summary,
                expected_child.0,
                expected_child.1,
                expected_child.2,
            );
        }
        ordered.assert_ran(ordered_runs);
        assert_eq!(summary.failure_count(), expected_root.2, "{case}");
        summary
    });
}

#[test]
fn seeded_tasks_propagate_dependency_signals_identically_to_executed_tasks() {
    assert_seeded_propagation(
        "unmet local",
        false,
        &TaskSeed::Unmet("sudo unavailable"),
        (TaskStatus::Skipped, TaskOutcome::Unmet, 0),
        (
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by incomplete dependency: root"),
        ),
        true,
    );
    assert_seeded_propagation(
        "unmet require_complete",
        true,
        &TaskSeed::Unmet("sudo unavailable"),
        (TaskStatus::Failed, TaskOutcome::Unmet, 1),
        (
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by incomplete dependency: root"),
        ),
        true,
    );
    assert_seeded_propagation(
        "failed",
        false,
        &TaskSeed::Failed("elevated step failed"),
        (TaskStatus::Failed, TaskOutcome::Failed, 1),
        (
            TaskStatus::Blocked,
            TaskOutcome::Blocked,
            Some("blocked by failed dependency: root"),
        ),
        true,
    );
    assert_seeded_propagation(
        "cancelled",
        true,
        &TaskSeed::Cancelled,
        (TaskStatus::Interrupted, TaskOutcome::Cancelled, 0),
        (
            TaskStatus::Interrupted,
            TaskOutcome::Cancelled,
            Some("cancelled"),
        ),
        false,
    );
    assert_seeded_propagation(
        "delegated",
        true,
        &TaskSeed::Delegated,
        (TaskStatus::Skipped, TaskOutcome::Satisfied, 0),
        (TaskStatus::Ok, TaskOutcome::Satisfied, None),
        true,
    );
}

#[test]
fn multi_phase_transitive_blocking_preserves_original_root_cause_and_severity() {
    for (case, behavior, expected_reason, expected_failures) in [
        (
            "failed root",
            Behavior::Error,
            "blocked by failed dependency: root",
            1,
        ),
        (
            "unmet root",
            Behavior::Return(TaskResult::unmet("missing prerequisite")),
            "blocked by incomplete dependency: root",
            0,
        ),
    ] {
        conformance(case, |mode, ctx, log| {
            let root = TestTask::builder("root")
                .returning(behavior.clone())
                .build();
            let middle = TestTask::builder("middle").after(&[&root]).build();
            let leaf = TestTask::builder("leaf").after(&[&middle]).build();

            let mut phase_one = mode.run(&[&middle, &root], ctx, log, None);
            middle.assert_ran(false);
            middle.assert_record(
                log,
                &phase_one,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some(expected_reason),
            );

            let phase_two = mode.run(&[&leaf], ctx, log, Some(&phase_one));
            leaf.assert_ran(false);
            leaf.assert_record(
                log,
                &phase_two,
                TaskStatus::Blocked,
                TaskOutcome::Blocked,
                Some(expected_reason),
            );
            phase_one.merge(phase_two);
            assert_eq!(phase_one.failure_count(), expected_failures);
            phase_one
        });
    }
}

#[test]
fn scheduled_phase_rejects_mismatched_graph_and_unknown_seeds() {
    let first = TestTask::new("first");
    let second = TestTask::new("second");
    let third = TestTask::new("third");
    let graph_first = ResolvedTaskGraph::resolve(&[&first]).unwrap();
    let graph_reordered = ResolvedTaskGraph::resolve(&[&second, &first]).unwrap();
    let graph_both = ResolvedTaskGraph::resolve(&[&first, &second]).unwrap();

    // Graph task count mismatch.
    assert!(
        ScheduledPhase::new(
            &[&first, &second],
            graph_first,
            HashMap::new(),
            HashMap::new(),
            None,
        )
        .is_err()
    );
    // Graph task order mismatch.
    assert!(
        ScheduledPhase::new(
            &[&first, &second],
            graph_reordered,
            HashMap::new(),
            HashMap::new(),
            None,
        )
        .is_err()
    );
    // Seed targeting a task absent from the phase.
    let unknown_seed = HashMap::from([(third.task_id(), TaskSeed::Failed("orphan seed"))]);
    assert!(
        ScheduledPhase::new(
            &[&first, &second],
            graph_both,
            HashMap::new(),
            unknown_seed,
            None,
        )
        .is_err()
    );
}
