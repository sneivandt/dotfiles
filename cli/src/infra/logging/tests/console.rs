#[test]
fn disabled_or_closed_sinks_are_never_written_again() {
    for error_stream in [false, true] {
        let writes = std::cell::Cell::new(0_u32);
        let mut state = super::ConsoleState::default();
        state.write_using(error_stream, || {
            writes.set(writes.get().saturating_add(1));
            Ok(())
        });
        assert_eq!(writes.get(), 0, "disabled sink");
        state.enabled = true;
        state.write_using(error_stream, || {
            writes.set(writes.get().saturating_add(1));
            Err(std::io::ErrorKind::BrokenPipe.into())
        });
        state.write_using(error_stream, || {
            writes.set(writes.get().saturating_add(1));
            Ok(())
        });
        assert_eq!(writes.get(), 1, "closed sink must not retry");
        assert!(state.output_error.is_none(), "broken pipe is benign");
    }
}

#[test]
fn write_failures_close_only_the_affected_stream_and_retain_the_first_real_error() {
    use std::io::{Error, ErrorKind};

    for error_stream in [false, true] {
        for first_kind in [ErrorKind::BrokenPipe, ErrorKind::WriteZero] {
            let mut state = super::ConsoleState {
                enabled: true,
                ..super::ConsoleState::default()
            };
            state.write_using(error_stream, || {
                Err(Error::new(first_kind, "first failure"))
            });
            state.write_using(error_stream, || {
                panic!("a failed stream must not be retried")
            });
            assert_eq!(state.stderr_closed, error_stream);
            assert_eq!(state.stdout_closed, !error_stream);
            assert_eq!(
                state.output_error.as_ref().map(Error::kind),
                (first_kind != ErrorKind::BrokenPipe).then_some(first_kind)
            );

            let writes = std::cell::Cell::new(0);
            state.write_using(!error_stream, || {
                writes.set(writes.get() + 1);
                Ok(())
            });
            assert_eq!(writes.get(), 1, "the other stream must remain usable");
            state.write_using(!error_stream, || {
                Err(Error::new(ErrorKind::PermissionDenied, "second failure"))
            });
            state.write_using(!error_stream, || {
                panic!("both failed streams must stay closed")
            });
            assert!(state.stdout_closed && state.stderr_closed);
            assert_eq!(
                state
                    .output_error
                    .as_ref()
                    .map(ToString::to_string)
                    .as_deref(),
                Some(if first_kind == ErrorKind::BrokenPipe {
                    "second failure"
                } else {
                    "first failure"
                }),
                "a broken pipe must not mask a later actionable failure"
            );
        }
    }
}

#[test]
fn finishing_a_run_preserves_output_failures_in_exit_status_and_persistent_records() {
    use super::super::records::{Record, RunOutcome, StoredRecord};
    use super::super::{Logger, Output, OutputMode};
    use std::io::{Error, ErrorKind};

    for (error_stream, kind, expected_code, expected_outcome) in [
        (false, ErrorKind::BrokenPipe, 0, RunOutcome::Succeeded),
        (true, ErrorKind::BrokenPipe, 0, RunOutcome::Succeeded),
        (false, ErrorKind::WriteZero, 1, RunOutcome::Failed),
        (true, ErrorKind::PermissionDenied, 1, RunOutcome::Failed),
    ] {
        for mode in [OutputMode::Human, OutputMode::Quiet, OutputMode::Jsonl] {
            let root = tempfile::tempdir_in(".").unwrap();
            let mut log = Logger::new_in("update", root.path());
            log.set_output_mode(mode);
            log.start_run(None);
            {
                let mut state = log.console.lock();
                state.enabled = true;
                state.write_using(error_stream, || {
                    Err(Error::new(kind, "fixture output failure"))
                });
                state.enabled = false;
            }

            assert_eq!(log.finish_run(0), expected_code, "{mode:?}: {kind:?}");
            assert_eq!(log.finish_run(0), expected_code, "repeated completion");
            assert_eq!(
                log.finish_run(42),
                expected_code,
                "repeated completion preserves finalized exit code"
            );
            let content = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
            let lines: Vec<_> = content.lines().collect();
            let finishes: Vec<_> = lines
                .iter()
                .enumerate()
                .filter_map(|(idx, line)| {
                    let stored = StoredRecord::from_line(line)?;
                    if let Record::RunFinish {
                        outcome, exit_code, ..
                    } = stored.record
                    {
                        Some((idx, outcome, exit_code))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                finishes.len(),
                1,
                "{mode:?}: retained completion must appear exactly once"
            );
            let (finish_idx, outcome, exit_code) = finishes[0];
            assert_eq!(
                (outcome, exit_code),
                (expected_outcome, expected_code),
                "{mode:?}: retained completion must describe the effective outcome"
            );
            assert_eq!(
                finish_idx + 1,
                lines.len(),
                "{mode:?}: nothing may be written to the run log after Record::RunFinish"
            );
            let expected_errors = usize::from(kind != ErrorKind::BrokenPipe);
            assert_eq!(
                content
                    .matches("writing command output: fixture output failure")
                    .count(),
                expected_errors,
                "{mode:?}: output failure must be recorded at most once in run log"
            );
            let stderr_reports = log
                .captured_output()
                .iter()
                .filter(|(err, line)| {
                    *err && line.contains("writing command output: fixture output failure")
                })
                .count();
            assert_eq!(
                stderr_reports, expected_errors,
                "{mode:?}: output failure must be reported at most once on stderr"
            );
        }
    }
}

#[test]
fn progress_redraws_replace_the_active_row_only_in_human_mode() {
    for mode in [
        super::super::OutputMode::Human,
        super::super::OutputMode::Quiet,
        super::super::OutputMode::Jsonl,
    ] {
        let mut state = super::ConsoleState {
            mode,
            startup_separator_emitted: true,
            ..super::ConsoleState::default()
        };
        state.active_status("Running old task");
        state.active_status("Running new task");
        if mode == super::super::OutputMode::Human {
            assert_eq!(
                state.captured.last(),
                Some(&(false, "\r\x1b[KRunning new task".into()))
            );
            assert_eq!(state.progress_rows, 2);
        } else {
            assert!(state.captured.is_empty());
            assert_eq!(state.progress_rows, 0);
        }
    }
}

#[test]
fn sync_progress_and_notice_share_the_row_below_the_upgrade_notice() {
    use super::{ColorMode, Console, MsgKind};

    let console = Console::new(false, ColorMode::Auto);
    console.emit(MsgKind::Startup, "Update", false);
    console.emit(MsgKind::Transition, "CLI upgraded", false);
    console.lock().active_status("Syncing repository");
    console.emit(MsgKind::Transition, "Repository synced", false);

    let output: String = console
        .lock()
        .captured
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        output,
        "Update\n\nCLI upgraded\n\r\x1b[KSyncing repository\r\x1b[KRepository synced\n"
    );
}

#[test]
fn post_sync_progress_reuses_the_final_separator_after_a_silent_sync() {
    use super::{Console, MsgKind};

    let console = Console::new(false, super::ColorMode::Auto);
    console.emit(MsgKind::Startup, "Update", false);
    console.emit(MsgKind::Transition, "CLI upgraded", false);
    let mut state = console.lock();
    state.active_status("Syncing repository");
    state.clear_progress();
    state.separate_after_transition();
    state.active_status("Checking files");
    state.active_status("Checking packages");
    state.begin_task_block(false);
    state.line(false, "Task result");

    let output: String = state
        .captured
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        output,
        concat!(
            "Update\n\nCLI upgraded\n",
            "\r\x1b[KSyncing repository\r\x1b[K\n",
            "Checking files\r\x1b[KChecking packages\r\x1b[KTask result\n"
        )
    );
}

#[test]
fn custom_status_below_header_adds_transient_spacer_and_replaces_in_place() {
    use super::{Console, MsgKind};

    let console = Console::new(false, super::ColorMode::Auto);
    console.emit(MsgKind::Startup, "Update · desktop profile", false);
    {
        let mut state = console.lock();
        state.custom_status("Checking for CLI updates");
        state.custom_status("Updating CLI to v2");
    }
    console.emit(MsgKind::Transition, "CLI upgraded · v1 → v2", false);

    let output: String = console
        .lock()
        .captured
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        output,
        concat!(
            "Update · desktop profile\n",
            "\nChecking for CLI updates",
            "\r\x1b[KUpdating CLI to v2",
            "\r\x1b[K\x1b[1A\r\x1b[K\nCLI upgraded · v1 → v2\n",
        )
    );

    for mode in [
        super::super::OutputMode::Quiet,
        super::super::OutputMode::Jsonl,
    ] {
        let mut state = super::ConsoleState {
            mode,
            startup_header_emitted: true,
            ..super::ConsoleState::default()
        };
        state.custom_status("Checking for CLI updates");
        assert!(state.captured.is_empty(), "{mode:?}");
        assert_eq!(state.progress_rows, 0, "{mode:?}");
    }

    for (ends_with_blank_line, last_was_transition) in [(true, false), (false, true)] {
        let mut state = super::ConsoleState {
            startup_header_emitted: true,
            ends_with_blank_line,
            last_was_transition,
            ..super::ConsoleState::default()
        };
        state.custom_status("Checking for CLI updates");
        assert_eq!(
            state.captured,
            vec![(false, "\r\x1b[KChecking for CLI updates".into())],
            "ends_with_blank_line={ends_with_blank_line}, last_was_transition={last_was_transition}"
        );
        assert_eq!(state.progress_rows, 1);
    }
}

#[test]
fn restored_startup_transition_groups_sync_and_separates_non_transition_messages() {
    use super::{Console, MsgKind};

    let synced = Console::new(false, super::ColorMode::Auto);
    synced.lock().mark_startup_transition_emitted();
    synced.lock().active_status("Syncing repository");
    synced.emit(MsgKind::Transition, "Repository synced", false);
    let synced_out: String = synced
        .lock()
        .captured
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        synced_out,
        "\r\x1b[KSyncing repository\r\x1b[KRepository synced\n"
    );

    let warned = Console::new(false, super::ColorMode::Auto);
    warned.lock().mark_startup_transition_emitted();
    warned.emit(MsgKind::Warn, "config warning", true);
    let warned_out: String = warned
        .lock()
        .captured
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(warned_out, "\nwarn  config warning\n");

    for (kind, message, expected) in [
        (MsgKind::Always, "plain line", "plain line\n"),
        (MsgKind::RecoveryHint, "hint", "  hint\n"),
    ] {
        let unseparated = Console::new(false, super::ColorMode::Auto);
        unseparated.lock().mark_startup_transition_emitted();
        unseparated.emit(kind, message, false);
        let out: String = unseparated
            .lock()
            .captured
            .iter()
            .map(|(_, text)| text.as_str())
            .collect();
        assert_eq!(out, expected, "{kind:?}");
    }
}

#[test]
fn report_output_error_writes_formatted_error_to_stderr() {
    let console = super::Console::new(false, super::ColorMode::Auto);
    console.report_output_error("disk full");
    assert_eq!(
        console.lock().captured,
        vec![(true, "error disk full\n".into())]
    );
}

#[test]
fn progress_clear_sequences_cover_each_row_once() {
    for (rows, expected) in [
        (0, ""),
        (1, "\r\x1b[K"),
        (2, "\r\x1b[K\x1b[1A\r\x1b[K"),
        (3, "\r\x1b[K\x1b[1A\r\x1b[K\x1b[1A\r\x1b[K"),
    ] {
        assert_eq!(
            super::progress_clear_sequence(rows),
            expected,
            "{rows} rows"
        );
    }
}
