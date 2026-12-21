//! Scheduler-owned start ordering and result recording (not console styling).

use super::*;
use crate::infra::logging::{MsgKind, TaskResultDisplay, TaskVisibility};

fn with_recording_metadata(task: TestTaskBuilder) -> TestTask {
    task.metadata(
        TaskMeta::new("custom display name")
            .with_selector("custom-selector")
            .with_visibility(TaskVisibility::Internal)
            .with_result_display(TaskResultDisplay::TransitionNotice),
    )
    .build()
}

fn assert_recording_metadata(entry: &TaskEntry, task: &TestTask) {
    assert_eq!(entry.task_id, task.log_key());
    assert_eq!(entry.name, "custom display name");
    assert_eq!(entry.selector.as_deref(), Some("custom-selector"));
    assert_eq!(entry.visibility, TaskVisibility::Internal);
    assert_eq!(entry.result_display, TaskResultDisplay::TransitionNotice);
}

#[test]
fn skipped_batches_preserve_the_reason_for_not_applying_items() {
    for (stats, reason) in [
        (TaskStats::new().with_skipped(1), "1 item skipped"),
        (TaskStats::new().with_skipped(2), "2 items skipped"),
        (
            TaskStats::new().with_skipped(1).with_unmet(2),
            "0 changed, 0 already ok, 1 skipped, 2 unmet",
        ),
        (
            TaskStats::new()
                .with_skipped(2)
                .with_message("optional tools"),
            "optional tools",
        ),
    ] {
        conformance(reason, |mode, ctx, log| {
            let task = TestTask::builder("skips")
                .returning(Behavior::Return(stats.clone().finish()))
                .build();
            let summary = mode.run(&[&task], ctx, log, None);
            let entries = log.task_entries();
            assert_eq!(entries[0].status, TaskStatus::Skipped);
            assert_eq!(entries[0].message.as_deref(), Some(reason));
            assert!(!entries[0].message_is_summary);
            summary
        });
    }
}

#[test]
fn normal_recording_preserves_metadata_and_summary_classification() {
    for (case, stats, status, is_summary) in [
        ("changed", TaskStats::changed(), TaskStatus::Changed, true),
        (
            "custom",
            TaskStats::changed_with_message("custom outcome"),
            TaskStatus::Changed,
            false,
        ),
        (
            "failed",
            TaskStats::changed()
                .with_already_ok(2)
                .with_skipped(3)
                .with_failed(4),
            TaskStatus::Failed,
            true,
        ),
    ] {
        conformance(case, |mode, ctx, log| {
            let task = with_recording_metadata(
                TestTask::builder(case).returning(Behavior::Return(stats.clone().finish())),
            );
            let summary = mode.run(&[&task], ctx, log, None);
            task.assert_ran(true);
            let entries = log.task_entries();
            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_recording_metadata(entry, &task);
            assert_eq!(entry.status, status);
            assert_eq!(entry.message_is_summary, is_summary);
            let message = stats
                .message()
                .map_or_else(|| stats.summary(false), str::to_string);
            assert_eq!(entry.message.as_deref(), Some(message.as_str()));
            assert_eq!(
                entry.actions,
                ActionCounts {
                    applied: stats.changed_count(),
                    skipped: stats.skipped_count(),
                    failed: stats.failed_count(),
                    ..ActionCounts::default()
                }
            );
            assert!(entry.duration.is_some());
            assert_eq!(
                summary.failure_count(),
                usize::from(status == TaskStatus::Failed)
            );
            summary
        });
    }
}

#[test]
fn scheduler_skips_preserve_metadata_without_execution_accounting() {
    for cancelled in [false, true] {
        conformance("metadata on scheduler skip", |mode, ctx, log| {
            let root = TestTask::builder("root").returning(Behavior::Error).build();
            let task = with_recording_metadata(TestTask::builder("skipped").after(&[&root]));
            if cancelled {
                ctx.cancellation_token().cancel();
            }
            let summary = mode.run(&[&task, &root], ctx, log, None);
            task.assert_ran(false);
            let entries = log.task_entries();
            let entry = entries
                .iter()
                .find(|entry| entry.task_id == task.log_key())
                .unwrap();
            assert_recording_metadata(entry, &task);
            assert_eq!(
                entry.status,
                if cancelled {
                    TaskStatus::Interrupted
                } else {
                    TaskStatus::Blocked
                }
            );
            assert_eq!(
                entry.message.as_deref(),
                Some(if cancelled {
                    "cancelled"
                } else {
                    "blocked by failed dependency: root"
                })
            );
            assert!(!entry.message_is_summary);
            assert_eq!(entry.actions, ActionCounts::default());
            assert!(entry.duration.is_none());
            assert_eq!(summary.failure_count(), usize::from(!cancelled));
            summary
        });
    }
}

#[test]
fn panic_recording_preserves_metadata_without_batch_accounting() {
    conformance("metadata on panic", |mode, ctx, log| {
        let task =
            with_recording_metadata(TestTask::builder("panic").returning(Behavior::PanicStr));
        let summary = mode.run(&[&task], ctx, log, None);
        task.assert_ran(true);
        let entries = log.task_entries();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_recording_metadata(entry, &task);
        assert_eq!(entry.status, TaskStatus::Failed);
        assert_eq!(
            entry.message.as_deref(),
            Some("task panicked: simulated panic")
        );
        assert!(!entry.message_is_summary);
        assert_eq!(entry.actions, ActionCounts::default());
        assert!(entry.duration.is_none());
        assert_eq!(summary.failure_count(), 1);
        summary
    });
}

struct DetailTask;

impl Task for DetailTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("detail-task")
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        ctx.log()
            .action("install", "demo-package", false, "install demo-package");
        Ok(TaskStats::changed().finish())
    }
}

fn task_start_positions(contents: &str, task: &RegisteredTask) -> Vec<usize> {
    let task_id = task.log_key();
    contents
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let stored = logging::records::StoredRecord::from_line(line)?;
            (stored.context == task_id
                && matches!(stored.record, logging::records::Record::TaskStart { name, selector }
                    if name == task.name() && selector == task.selector()))
            .then_some(index)
        })
        .collect()
}

fn assert_task_starts_before(contents: &str, task: &RegisteredTask, event: &str) {
    let positions = task_start_positions(contents, task);
    let [position] = positions.as_slice() else {
        panic!("expected one start for {}: {contents}", task.name());
    };
    let event_line = contents.lines().position(|line| line.contains(event));
    assert!(
        event_line.is_some_and(|line| *position < line),
        "{} must start before {event}: {contents}",
        task.name(),
    );
}

#[test]
fn starts_precede_stats_and_results_and_durations_are_recorded_once() {
    for verbose in [false, true] {
        conformance_with_verbosity(
            "start, stats, detail, and timing",
            verbose,
            |mode, ctx, log| {
                let cases = [
                    ("install-symlinks", 37),
                    ("apply-permissions", 3),
                    ("configure-systemd", 2),
                    ("install-hooks", 1),
                ];
                let stats: Vec<_> = cases
                    .iter()
                    .map(|&(name, count)| {
                        TestTask::builder(name)
                            .returning(Behavior::Return(
                                TaskStats::new().with_already_ok(count).finish(),
                            ))
                            .build()
                    })
                    .collect();
                let inapplicable = TestTask::builder("no-stage").applicable(false).build();
                let detail = RegisteredTask::new(DetailTask);
                let mut tasks: Vec<&RegisteredTask> = stats.iter().map(|task| &**task).collect();
                let empty = TestTask::builder("empty-config")
                    .returning(Behavior::Return(TaskResult::NotApplicable(
                        "nothing configured".into(),
                    )))
                    .build();
                tasks.push(&empty);
                tasks.push(&detail);
                tasks.push(&inapplicable);
                let summary = mode.run(&tasks, ctx, log, None);
                log.print_summary(logging::CompletionDisposition::Succeeded);
                let contents = std::fs::read_to_string(log.log_path().expect("run log")).unwrap();
                for (task, &(_, count)) in stats.iter().zip(&cases) {
                    let info = format!("0 changed, {count} already ok");
                    assert_task_starts_before(&contents, task, &info);
                }
                assert_eq!(
                    contents.matches("install demo-package").count(),
                    1,
                    "task details must not repeat in the final file summary: {contents}"
                );
                assert_eq!(
                    contents
                        .lines()
                        .filter_map(logging::records::StoredRecord::from_line)
                        .filter(|stored| matches!(
                            stored.record,
                            logging::records::Record::TaskDuration { .. }
                        ))
                        .count(),
                    6,
                    "each executed task records one duration: {contents}"
                );
                assert!(!contents.contains("[stage]"));
                assert!(!contents.contains("[task_done]"));
                assert!(!contents.contains("[task_skip]"));
                assert!(!contents.contains("[task_timing]"));
                let records: Vec<_> = contents
                    .lines()
                    .filter_map(logging::records::StoredRecord::from_line)
                    .collect();
                for task in &tasks {
                    assert_eq!(
                        records
                            .iter()
                            .filter(|stored| matches!(&stored.record,
                        logging::records::Record::TaskResult { task_id, .. }
                        if task_id == task.log_key()))
                            .count(),
                        1
                    );
                }
                assert_task_starts_before(&contents, &empty, "nothing configured");
                assert!(
                    task_start_positions(&contents, &inapplicable).is_empty(),
                    "inapplicable work has no start"
                );
                assert!(
                    log.task_entries()
                        .iter()
                        .filter(|entry| entry.status != TaskStatus::NotApplicable)
                        .all(|entry| entry.duration.is_some())
                );
                assert_eq!(summary.failure_count(), 0);
                summary
            },
        );
    }
}

#[test]
fn dependency_block_reason_is_owned_by_recorded_task_result() {
    use crate::test_helpers::CapturingOutput;

    let log = CapturingOutput::default();
    let task = TestTask::new("blocked");
    record_scheduler_skip(&task, &log, "dependency failed", TaskStatus::Blocked);
    assert_eq!(
        log.messages(),
        [(MsgKind::Debug, "dependency failed".to_string())],
        "keep the reason in the persistent debug log, not a premature info line"
    );
    {
        let records = log.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, TaskStatus::Blocked);
        assert_eq!(records[0].message.as_deref(), Some("dependency failed"));
    }
    task.assert_ran(false);
}

#[test]
fn full_error_chain_remains_in_diagnostics_after_outcome_deduplication() {
    struct FailureTask;
    impl Task for FailureTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("fixture failure")
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Err(anyhow::Error::new(ExecError::NonZero {
                command: "fixture-command".into(),
                result: ExecResult {
                    stdout: "synthetic extra stdout".into(),
                    stderr: "error: synthetic cause".into(),
                    success: false,
                    code: Some(1),
                },
            })
            .context("fixture operation context"))
        }
    }
    conformance("retained error chain", |mode, ctx, log| {
        let task = RegisteredTask::new(FailureTask);
        let summary = mode.run(&[&task], ctx, log, None);
        let content = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
        assert!(!content.contains("[task_fail]"));
        assert!(content.contains("[debug] fixture operation context"));
        assert!(content.contains("synthetic extra stdout"));
        assert!(content.contains("error: synthetic cause"));
        let records: Vec<_> = content
            .lines()
            .filter_map(logging::records::StoredRecord::from_line)
            .collect();
        assert_eq!(
            records
                .iter()
                .filter(|r| matches!(&r.record, logging::records::Record::TaskResult { .. }))
                .count(),
            1
        );
        let entries = log.task_entries();
        assert_eq!(entries[0].status, TaskStatus::Failed);
        assert!(
            !entries[0]
                .message
                .as_deref()
                .unwrap()
                .contains("synthetic extra stdout")
        );
        summary
    });
}

#[test]
fn dependency_wait_diagnostics_describe_the_resolved_graph() {
    conformance("dependency wait diagnostics", |mode, ctx, log| {
        let root = TestTask::new("root");
        let dependent = TestTask::builder("dependent").after(&[&root]).build();
        let summary = mode.run(&[&dependent, &root], ctx, log, None);
        let contents = std::fs::read_to_string(log.log_path().expect("run log")).unwrap();
        let waits: Vec<_> = contents
            .lines()
            .filter(|line| line.contains("[task_wait] "))
            .collect();
        match mode {
            Mode::Parallel => {
                assert_eq!(waits.len(), 2);
                assert!(
                    waits[0].ends_with(&format!(
                        "[{}] [task_wait] waiting for: root",
                        dependent.log_key()
                    )),
                    "unexpected wait record: {}",
                    waits[0]
                );
                assert!(
                    waits[1].ends_with(&format!("[{}] [task_wait] no deps, ready", root.log_key())),
                    "unexpected wait record: {}",
                    waits[1]
                );
            }
            Mode::Sequential => assert!(waits.is_empty()),
        }
        summary
    });
}
