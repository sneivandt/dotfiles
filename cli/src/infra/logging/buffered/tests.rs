use super::super::types::{OutputExt as _, TaskStatus};
use super::*;
use crate::infra::logging::isolated_logger;
use crate::infra::logging::{ActionCounts, TaskEntry, TaskVisibility};

#[test]
fn an_unchanged_task_does_not_record_buffered_details() {
    assert!(!entry::should_record_task_details(TaskStatus::Ok));
    assert!(entry::should_record_task_details(TaskStatus::Changed));
}

/// A [`BufferedLog`] wired to a [`Logger`] that writes to a temporary run
/// log, plus the temp dir and dispatch guard that must outlive the test.
fn buffered_fixture() -> (
    BufferedLog,
    Arc<Logger>,
    tempfile::TempDir,
    crate::infra::logging::TestDispatchGuard,
) {
    let (log, tmp, guard) = isolated_logger();
    let log = Arc::new(log);
    let buf = BufferedLog::new(Arc::clone(&log));
    (buf, log, tmp, guard)
}
/// Build a buffered entry of the given kind for replay assertions.
fn entry(kind: MsgKind, msg: &str) -> LogEntry {
    LogEntry::Message {
        kind,
        msg: msg.to_string(),
    }
}

fn task_entry(name: &str, status: TaskStatus, actions: ActionCounts) -> TaskEntry {
    TaskEntry::new(name, name, status, None, actions, TaskVisibility::Visible)
}
use std::fs;
use std::sync::Arc;

#[test]
fn buffered_log_record_task_forwards_to_logger() {
    let (buf, log, _tmp, _guard) = buffered_fixture();
    buf.record_task(task_entry(
        "task-a",
        TaskStatus::Ok,
        ActionCounts::default(),
    ));
    assert_eq!(log.task_entries().len(), 1);
    assert_eq!(log.task_entries()[0].name, "task-a");
}

#[test]
fn buffered_log_record_task_with_actions_forwards_counts() {
    let (buf, log, _tmp, _guard) = buffered_fixture();
    let actions = ActionCounts {
        applied: 2,
        ..ActionCounts::default()
    };

    buf.record_task(task_entry("task-a", TaskStatus::Changed, actions));

    assert_eq!(log.task_entries()[0].actions, actions);
}

#[test]
fn direct_and_buffered_messages_are_persisted_once_in_emission_order() {
    for verbose in [false, true] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_verbose(verbose);
        let log = Arc::new(log);
        let buf = BufferedLog::new(Arc::clone(&log));
        let mut previous = 0;
        for (kind, event) in [
            (MsgKind::Stage, "stage"),
            (MsgKind::Info, "info"),
            (MsgKind::Summary, "summary"),
            (MsgKind::Debug, "debug"),
            (MsgKind::Context, "debug"),
            (MsgKind::Trace, "debug"),
            (MsgKind::Warn, "warn"),
            (MsgKind::Error, "error"),
            (MsgKind::DryRun, "dry_run"),
            (MsgKind::Always, "info"),
            (MsgKind::Startup, "startup"),
        ] {
            let outputs: [(&str, &dyn Output); 2] = [("buffered", &buf), ("direct", log.as_ref())];
            for (sink, output) in outputs {
                let message = format!("{sink} {kind:?}");
                output.emit(kind, message.clone().into());
                let contents = fs::read_to_string(log.log_path().unwrap()).unwrap();
                let position = contents.find(&format!("[{event}] {message}")).unwrap();
                assert!(
                    position > previous,
                    "{message}: must persist immediately and chronologically"
                );
                assert_eq!(
                    contents.matches(&message).count(),
                    1,
                    "{message}: written once"
                );
                previous = position;
            }
        }
        assert_eq!(buf.entries.lock().unwrap().len(), 11);
        let before_flush = fs::read_to_string(log.log_path().unwrap()).unwrap();
        buf.flush();
        buf.flush();
        assert!(buf.entries.lock().unwrap().is_empty());
        assert_eq!(
            fs::read_to_string(log.log_path().unwrap()).unwrap(),
            before_flush,
            "replaying console output must neither reorder nor duplicate persistent events"
        );
    }
}

#[test]
fn completion_order_and_action_barriers_survive_buffered_flush() {
    for verbose in [false, true] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_verbose(verbose);
        let log = Arc::new(log);
        let alpha = BufferedLog::new(Arc::clone(&log));
        let beta = BufferedLog::new(Arc::clone(&log));
        alpha.action("link", "z", false, "link z");
        alpha.action("link", "a", false, "link a");
        alpha.info("context");
        alpha.action("install", "z", false, "install z");
        alpha.action("install", "a", false, "install a");
        beta.action("configure", "b", false, "configure b");

        for (buf, name) in [(&beta, "beta"), (&alpha, "alpha")] {
            buf.record_task(task_entry(
                name,
                TaskStatus::Changed,
                ActionCounts::default(),
            ));
            buf.flush_and_complete(name, name);
        }
        assert_eq!(
            log.task_entries()
                .iter()
                .map(|task| task.name.as_str())
                .collect::<Vec<_>>(),
            ["beta", "alpha"],
            "task results retain completion order rather than task-name order"
        );
        let output = log.captured_lines();
        let actions: Vec<_> = output
            .iter()
            .map(|line| line.trim())
            .filter(|line| {
                line.starts_with("link ")
                    || line.starts_with("install ")
                    || line.starts_with("configure ")
                    || *line == "context"
            })
            .collect();
        assert_eq!(
            actions,
            [
                "configure b",
                "link     a",
                "link     z",
                "context",
                "install  a",
                "install  z"
            ],
            "completion order and action barriers must survive rendering"
        );
        let contents = fs::read_to_string(log.log_path().unwrap()).unwrap();
        assert!(
            contents.find("link z").unwrap() < contents.find("link a").unwrap(),
            "console sorting must not reorder chronological run-log events"
        );
        for message in ["link z", "link a", "install z", "install a", "configure b"] {
            assert_eq!(
                contents.matches(message).count(),
                1,
                "{message}: completed-task replay must not duplicate persistent actions"
            );
        }
    }
}

#[test]
fn only_typed_actions_sort_and_only_typed_summaries_are_hidden() {
    let mut entries = vec![
        LogEntry::action("refresh", "z", false, "refresh z"),
        LogEntry::action("refresh", "a", false, "refresh a"),
        entry(MsgKind::Info, "installed: z"),
        entry(MsgKind::Info, "installed: a"),
        LogEntry::action("link", "z", true, "link z"),
        entry(MsgKind::Warn, "ordering barrier"),
        LogEntry::action("link", "a", true, "link a"),
    ];
    LogEntry::sort_actions(&mut entries);
    assert_eq!(
        entries.iter().map(LogEntry::message).collect::<Vec<_>>(),
        [
            "refresh a",
            "refresh z",
            "installed: z",
            "installed: a",
            "link z",
            "ordering barrier",
            "link a"
        ]
    );
    for message in ["3 changed, 1 already ok", "arbitrary counter wording"] {
        let info = entry(MsgKind::Info, message);
        assert!(info.verbose_detail(None).is_some());
        assert_eq!(info.detail_line(TaskStatus::Changed), Some(message));
        let summary = entry(MsgKind::Summary, message);
        assert!(summary.verbose_detail(None).is_none());
        assert_eq!(summary.detail_line(TaskStatus::Changed), None);
    }
}

#[test]
#[expect(
    clippy::panic,
    reason = "the test intentionally poisons the mutex to verify recovery"
)]
fn buffered_log_recovers_from_a_poisoned_entry_lock() {
    let (buf, _log, _tmp, _dispatch_guard) = buffered_fixture();
    let _poison = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _poison_guard = buf.entries.lock().unwrap();
        panic!("intentional mutex poison");
    }));

    buf.info("recorded after poison");

    let entries = buf
        .entries
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(
        entries.len(),
        1,
        "poison recovery should preserve new entries"
    );
    assert_eq!(
        entries[0].message(),
        "recorded after poison",
        "the post-poison entry should be buffered"
    );
    drop(entries);
}

#[test]
fn flush_and_complete_clears_progress_rows() {
    let (log, _tmp, _guard) = isolated_logger();
    let log = Arc::new(log);
    log.notify_task_start("update");
    let buf = BufferedLog::new(Arc::clone(&log));
    buf.flush_and_complete("update", "update");
    assert_eq!(
        log.progress_rows_count(),
        0,
        "progress_rows should be zero after all tasks complete"
    );
}

#[test]
fn buffered_presentation_golden_matrix() {
    for (kind, verbose, warning, detail) in [
        (MsgKind::Stage, false, false, false),
        (MsgKind::Info, true, false, true),
        (MsgKind::Summary, false, false, false),
        (MsgKind::Debug, true, false, false),
        (MsgKind::Context, true, false, false),
        (MsgKind::Trace, false, false, false),
        (MsgKind::Warn, true, true, false),
        (MsgKind::Error, true, true, false),
        (MsgKind::DryRun, true, false, true),
        (MsgKind::Always, true, false, true),
        (MsgKind::Startup, true, false, false),
    ] {
        let entry = entry(kind, "detail");
        assert_eq!(entry.verbose_detail(None).is_some(), verbose, "{kind:?}");
        assert!(
            entry.verbose_detail(Some("detail")).is_none(),
            "{kind:?}: duplicate reason"
        );
        for status in [
            TaskStatus::Ok,
            TaskStatus::Changed,
            TaskStatus::Passed,
            TaskStatus::NotApplicable,
            TaskStatus::Skipped,
            TaskStatus::Blocked,
            TaskStatus::Interrupted,
            TaskStatus::DryRun,
            TaskStatus::Failed,
        ] {
            assert_eq!(
                entry.detail_line(status),
                (detail || (warning && status == TaskStatus::Failed)).then_some("detail"),
                "{kind:?}, {status:?}: summary detail"
            );
            assert_eq!(
                entry.is_visible_in_non_verbose(status, None),
                warning && status != TaskStatus::Failed,
                "{kind:?}, {status:?}: non-verbose console"
            );
            assert!(
                !entry.is_visible_in_non_verbose(status, Some("detail")),
                "{kind:?}, {status:?}: duplicate reason"
            );
        }
    }
    for message in [
        "skipped: reason",
        "skipping: reason",
        "failed: reason",
        "interrupted: reason",
    ] {
        assert!(
            entry(MsgKind::Info, message)
                .verbose_detail(Some("reason"))
                .is_none(),
            "{message}"
        );
    }
}

#[test]
fn buffered_log_run_log_returns_inner_run_log() {
    let (buf, log, _tmp, _guard) = buffered_fixture();
    assert_eq!(
        buf.run_log().is_some(),
        log.run_log().is_some(),
        "BufferedLog::run_log() should match the logger's run log"
    );
}

#[test]
fn buffered_flush_and_complete_with_remaining_task() {
    let (log, _tmp, _guard) = isolated_logger();
    let log = Arc::new(log);
    log.notify_task_start("task-a");
    log.notify_task_start("task-b");
    let buf = BufferedLog::new(Arc::clone(&log));
    buf.flush_and_complete("task-a", "task-a");
    let active = log.active_tasks.lock().unwrap();
    assert!(
        active.iter().any(|task| task.name == "task-b"),
        "task-b should still be in active tasks"
    );
}

/// Regression test: tasks that produce stats output by calling
/// `ctx.log().info()` inside `run()` — as `process_resources` does via
/// central stats reporting — must have their stage header recorded
/// by `flush_and_complete()`.
///
/// Before this was caught, tasks producing `"0 changed, X already ok"`
/// output were observed without their stage headers in the persistent log.
#[test]
fn flush_and_complete_replays_stage_before_info() {
    let (buf, log, _tmp, _guard) = buffered_fixture();

    // Simulate the order execute() and central stats reporting produce entries:
    // execute() calls ctx.log().stage() first, then run() calls ctx.log().info()
    // via stats.finish() before returning Ok.
    buf.stage("install-task");
    buf.summary("0 changed, 37 already ok");

    buf.flush_and_complete("install-task", "install-task");

    let path = log.log_path().expect("log path");
    let contents = fs::read_to_string(path).unwrap();

    let stage_pos = contents
        .find("[stage] install-task")
        .expect("stage header must appear in log after flush_and_complete");
    let info_pos = contents
        .find("0 changed, 37 already ok")
        .expect("stats info must appear in log after flush_and_complete");

    assert!(
        stage_pos < info_pos,
        "stage header must come before stats info\nlog:\n{contents}"
    );
}

/// Regression test: the stage header must appear even when `notify_task_start`
/// has been called first (i.e., a progress row is active), as happens in the
/// parallel scheduler where `notify_task_start` precedes `execute()`.
#[test]
fn flush_and_complete_replays_stage_after_progress_clear() {
    let (log, _tmp, _guard) = isolated_logger();
    let log = Arc::new(log);

    // Simulate parallel scheduler: notify_task_start before execute().
    log.notify_task_start("parallel-task");

    let buf = BufferedLog::new(Arc::clone(&log));
    buf.stage("parallel-task");
    buf.summary("0 changed, 1 already ok");

    buf.flush_and_complete("parallel-task", "parallel-task");

    let path = log.log_path().expect("log path");
    let contents = fs::read_to_string(path).unwrap();

    assert!(
        contents.contains("[stage] parallel-task"),
        "stage header must appear after flush_and_complete even when progress row was active\nlog:\n{contents}"
    );
    assert!(
        contents.contains("0 changed, 1 already ok"),
        "stats info must appear\nlog:\n{contents}"
    );
}

#[test]
fn verbose_flush_keeps_not_applicable_task_output_off_console() {
    let (mut log, _tmp, _guard) = isolated_logger();
    log.set_verbose(true);
    let log = Arc::new(log);
    let buf = BufferedLog::new(Arc::clone(&log));
    buf.record_task(task_entry(
        "windows-only-task",
        TaskStatus::NotApplicable,
        ActionCounts::default(),
    ));
    buf.stage("windows-only-task");
    buf.debug("not applicable: requires Windows");

    buf.flush_and_complete("windows-only-task", "windows-only-task");

    assert!(!log.task_console_output_emitted());
    let path = log.log_path().expect("log path");
    let contents = fs::read_to_string(path).unwrap();
    assert!(contents.contains("windows-only-task"));
    assert!(contents.contains("not applicable: requires Windows"));
}

#[test]
fn non_verbose_flush_keeps_unchanged_task_output_off_console() {
    let (mut log, _tmp, _guard) = isolated_logger();
    log.set_verbose(false);
    let log = Arc::new(log);
    let buf = BufferedLog::new(Arc::clone(&log));
    buf.record_task(task_entry(
        "current-task",
        TaskStatus::Ok,
        ActionCounts::default(),
    ));
    buf.stage("current-task");
    buf.summary("0 changed, 1 already ok");

    buf.flush_and_complete("current-task", "current-task");

    assert!(!log.task_console_output_emitted());
    let path = log.log_path().expect("log path");
    let contents = fs::read_to_string(path).unwrap();
    assert!(contents.contains("current-task"));
    assert!(contents.contains("0 changed, 1 already ok"));
}

#[test]
fn unchanged_task_warnings_keep_context_even_in_quiet_mode() {
    use crate::infra::logging::OutputMode;

    for mode in [OutputMode::Human, OutputMode::Quiet] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_verbose(false);
        log.set_output_mode(mode);
        let log = Arc::new(log);
        let buf = BufferedLog::new(Arc::clone(&log));
        let mut task = task_entry("Repository", TaskStatus::Ok, ActionCounts::default());
        task.message = Some("fetch retried".into());
        buf.record_task(task);
        buf.info("up to date");
        buf.warn("fetch retried");
        buf.warn_continuation("second attempt succeeded");
        buf.flush_and_complete("Repository", "Repository");

        let console = log.console.lock();
        let diagnostics: Vec<_> = console
            .captured
            .iter()
            .filter(|(err, _)| *err)
            .map(|(_, text)| text.as_str())
            .collect();
        assert_eq!(
            diagnostics,
            [
                "warn  Repository · fetch retried\n",
                "  second attempt succeeded\n"
            ]
        );
        assert!(
            !console
                .captured
                .iter()
                .any(|(_, text)| text.contains("up to date"))
        );
    }
}

#[test]
fn non_verbose_dry_run_flush_keeps_detail_in_persistent_log() {
    let (mut log, _tmp, _guard) = isolated_logger();
    log.set_verbose(false);
    let log = Arc::new(log);
    let buf = BufferedLog::new(Arc::clone(&log));

    buf.record_task(task_entry(
        "Configure Copilot",
        TaskStatus::DryRun,
        ActionCounts::default(),
    ));
    buf.dry_run("would configure beep = true");
    buf.flush_and_complete("Configure Copilot", "Configure Copilot");

    assert_eq!(
        log.captured_lines(),
        [
            "",
            "~ Configure Copilot · planned",
            "  would configure beep = true"
        ]
    );

    let path = log.log_path().expect("log path");
    let contents = fs::read_to_string(path).unwrap();
    assert!(
        contents.contains("would configure beep = true"),
        "dry-run details should still be written to the persistent log"
    );
    assert!(
        contents.contains("[dry_run] would configure beep = true"),
        "dry-run details are recorded under the dry_run event kind\nlog:\n{contents}"
    );
}

#[test]
fn typed_actions_persist_once_before_flush_with_arbitrary_verbs() {
    use crate::infra::logging::records::{Record, StoredRecord};
    let (buf, log, _tmp, _guard) = buffered_fixture();
    buf.action("refresh", "z-item", true, "refresh z-item");
    buf.warn("barrier");
    buf.action("refresh", "b-item", true, "refresh b-item");
    buf.action("refresh", "a-item", true, "refresh a-item");
    let before = fs::read_to_string(log.log_path().unwrap()).unwrap();
    let subjects: Vec<_> = before
        .lines()
        .filter_map(StoredRecord::from_line)
        .filter_map(|entry| {
            if let Record::Action {
                subject, planned, ..
            } = entry.record
            {
                assert!(planned);
                Some(subject)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(subjects, ["z-item", "b-item", "a-item"]);
    buf.flush();
    assert_eq!(fs::read_to_string(log.log_path().unwrap()).unwrap(), before);
}

#[test]
fn restart_notice_suppresses_the_completed_row_but_retains_verbose_details() {
    use crate::infra::logging::TaskResultDisplay;
    for verbose in [false, true] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_verbose(verbose);
        log.set_symbols(false);
        let log = Arc::new(log);
        let buf = BufferedLog::new(Arc::clone(&log));
        buf.stage("repository");
        buf.action("update", "repository", false, "update repository");
        buf.record_task(
            task_entry("repository", TaskStatus::Changed, ActionCounts::default())
                .with_result_display(TaskResultDisplay::TransitionNotice),
        );
        buf.flush_and_complete("repository", "repository");

        let expected = if verbose {
            vec!["  update repository"]
        } else {
            vec![]
        };
        assert_eq!(log.captured_lines(), expected, "verbose={verbose}");
        assert!(
            !log.task_console_output_emitted(),
            "a superseded row is not a task block"
        );
        assert_eq!(log.task_entries()[0].status, TaskStatus::Changed);
        let stored = fs::read_to_string(log.log_path().unwrap()).unwrap();
        assert_eq!(stored.matches("update repository").count(), 1);
        assert!(stored.contains("\"status\":\"changed\""));
    }
}

#[test]
fn completed_task_transcripts_preserve_spacing_and_warning_placement() {
    use crate::infra::logging::{OutputExt as _, isolated_logger_for};
    for command in ["install", "check"] {
        for verbose in [false, true] {
            let (mut log, _tmp, _guard) = isolated_logger_for(command);
            log.set_verbose(verbose);
            log.set_symbols(false);
            log.startup("Run · fixture");
            let log = Arc::new(log);
            for (name, status) in [
                ("first", TaskStatus::Passed),
                ("second", TaskStatus::Passed),
                ("actions", TaskStatus::Changed),
                ("hidden", TaskStatus::NotApplicable),
                ("current", TaskStatus::Ok),
                ("last", TaskStatus::Passed),
            ] {
                let buf = BufferedLog::new(Arc::clone(&log));
                buf.stage(name);
                if name == "actions" {
                    buf.action("link", "z", false, "link z");
                    buf.action("link", "a", false, "link a");
                    buf.warn("check permissions");
                    buf.action("link", "b", false, "link b");
                    buf.summary("3 changed");
                }
                buf.record_task(task_entry(name, status, ActionCounts::default()));
                buf.flush_and_complete(name, name);
            }
            let changed = if command == "check" {
                "PASSED"
            } else {
                "CHANGED"
            };
            let mut expected = vec![
                "Run · fixture".to_string(),
                String::new(),
                "PASSED first".into(),
            ];
            expected.extend([
                "PASSED second".into(),
                String::new(),
                format!("{changed} actions"),
                "  link a".into(),
                "  link z".into(),
                "  warn  check permissions".into(),
                "  link b".into(),
            ]);
            if verbose {
                expected.extend([String::new(), "UNCHANGED current".into()]);
            }
            if !verbose {
                expected.push(String::new());
            }
            expected.push("PASSED last".into());
            assert_eq!(
                log.captured_lines(),
                expected,
                "{command}, verbose={verbose}"
            );
            assert!(
                log.console
                    .lock()
                    .captured
                    .iter()
                    .any(|(stderr, text)| { *stderr && text == "  warn  check permissions\n" }),
                "task warnings must retain stderr in both verbosity modes"
            );
        }
    }
}

#[test]
fn failed_task_transcript_keeps_reason_once_and_preserves_diagnostics() {
    for verbose in [false, true] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_verbose(verbose);
        log.set_symbols(false);
        let log = Arc::new(log);
        let buf = BufferedLog::new(Arc::clone(&log));
        buf.warn("cannot link");
        buf.error("permission denied");
        let mut task = task_entry("links", TaskStatus::Failed, ActionCounts::default());
        task.message = Some("cannot link".into());
        buf.record_task(task);
        buf.flush_and_complete("links", "links");
        let diagnostic = if verbose {
            "  error permission denied"
        } else {
            "  permission denied"
        };
        assert_eq!(
            log.captured_lines(),
            ["", "FAILED links · cannot link", diagnostic]
        );
        let writes = log.console.lock().captured.clone();
        assert_eq!(
            writes.last().unwrap().0,
            verbose,
            "verbose errors use stderr; normal details use stdout"
        );
        let stored = fs::read_to_string(log.log_path().unwrap()).unwrap();
        assert_eq!(stored.matches("[warn] cannot link").count(), 1);
        assert_eq!(stored.matches("[error] permission denied").count(), 1);
    }
}

#[test]
fn typed_action_spans_preserve_opaque_subjects_and_custom_messages() {
    use crate::infra::logging::style::StyleChoice;
    for planned in [false, true] {
        let color = if planned { "35" } else { "36" };
        let subject = "~/target → source (current value)";
        let message = format!("refresh {subject} (extra context)");
        let action = LogEntry::action("refresh", subject, planned, &message);
        assert_eq!(
            action
                .console_line(StyleChoice::colored(), true, true, 1)
                .unwrap(),
            format!(
                "  \x1b[{color}mrefresh\x1b[0m ~/target\x1b[2m → \x1b[0msource (current value)\x1b[2m (extra context)\x1b[0m"
            )
        );
        assert_eq!(
            action
                .console_line(StyleChoice::plain(), true, true, 1)
                .unwrap(),
            format!("  {message}")
        );
        for custom_message in [
            "custom message",
            "refresh ~/target-extra",
            "Refresh ~/target",
            "refresh  ~/target",
            "refresh ~/target\ncontinuation",
        ] {
            let custom_action = LogEntry::action("refresh", "~/target", planned, custom_message);
            let line = custom_action
                .console_line(StyleChoice::colored(), true, true, 1)
                .unwrap();
            assert_eq!(
                crate::infra::logging::utils::strip_ansi(&line),
                format!("  {}", custom_message.replace('\n', "\n  "))
            );
            if !custom_message.contains('\n') {
                assert!(
                    !line.contains('\x1b'),
                    "a mismatched custom message must remain opaque"
                );
            }
        }
        let prose = entry(MsgKind::Info, "refresh ~/target → source");
        assert_eq!(
            prose
                .console_line(StyleChoice::colored(), true, true, 1)
                .unwrap(),
            "  refresh ~/target → source"
        );
    }
}

#[test]
fn typed_actions_preserve_subjects_and_continuations_when_aligned() {
    for planned in [false, true] {
        for verbose in [false, true] {
            let (mut log, _tmp, _guard) = isolated_logger();
            log.set_verbose(verbose);
            let log = Arc::new(log);
            let action = LogEntry::action(
                "refresh",
                "opaque → source",
                planned,
                "refresh opaque → source\nsecond line",
            );
            action.replay(&log);
            let direct = log.captured_lines();
            let buf = BufferedLog::new(Arc::clone(&log));
            buf.action("refresh", "opaque → source", planned, action.message());
            buf.record_task(task_entry(
                "task",
                if planned {
                    TaskStatus::DryRun
                } else {
                    TaskStatus::Changed
                },
                ActionCounts::default(),
            ));
            buf.flush_and_complete("task", "task");
            let completed = log.captured_lines();
            assert!(
                completed.ends_with(&["  refresh opaque → source".into(), "  second line".into()])
            );
            assert_eq!(direct.is_empty(), !planned && !verbose);
            if planned || verbose {
                assert_eq!(direct, ["  refresh opaque → source", "  second line"]);
            }
            let stored = fs::read_to_string(log.log_path().unwrap()).unwrap();
            assert_eq!(
                stored.matches("\"type\":\"action\"").count(),
                1,
                "replay must not persist a second action"
            );
        }
    }
}

#[test]
fn silent_flush_redraws_in_place_and_failed_flush_clears_stdout_before_stderr() {
    let (mut log, _tmp, _guard) = isolated_logger();
    log.set_verbose(false);
    log.set_symbols(false);
    log.progress_terminal = true;
    log.add_task_total(2);
    let log = Arc::new(log);

    log.notify_task_start("task-a");
    log.notify_task_start("task-b");
    let before_silent = log.console.lock().captured.len();

    let silent = BufferedLog::new(Arc::clone(&log));
    silent.record_task(task_entry(
        "task-a",
        TaskStatus::Ok,
        ActionCounts::default(),
    ));
    silent.flush_and_complete("task-a", "task-a");

    let silent_writes = log.console.lock().captured[before_silent..].to_vec();
    assert_eq!(
        silent_writes.len(),
        1,
        "a silent completion must overwrite the footer in place instead of clearing to blank first: {silent_writes:?}"
    );
    assert!(
        silent_writes[0].1.starts_with("\r\x1b[K")
            && silent_writes[0].1.contains("1 left · task-b"),
        "unexpected silent redraw: {silent_writes:?}"
    );

    let before_warn = log.console.lock().captured.len();
    let warned = BufferedLog::new(Arc::clone(&log));
    warned.record_task(task_entry(
        "task-b",
        TaskStatus::Ok,
        ActionCounts::default(),
    ));
    warned.warn("retried fetch");
    warned.flush_and_complete("task-b", "task-b");

    let warn_writes = log.console.lock().captured[before_warn..].to_vec();
    assert!(
        warn_writes.len() >= 2
            && !warn_writes[0].0
            && warn_writes[0].1.contains("\r\x1b[K")
            && warn_writes[1].0
            && warn_writes[1].1.contains("warn  task-b · retried fetch"),
        "stderr warning must clear stdout progress before writing to stderr: {warn_writes:?}"
    );
}
