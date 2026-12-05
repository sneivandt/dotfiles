use crate::infra::logging::isolated_logger;
use crate::infra::logging::style::StyleChoice;

/// Feed remaining-count fixtures through production's total/done accounting.
fn active_display_line(
    active: &[String],
    remaining: Option<usize>,
    frame: usize,
    symbols: bool,
    verbose: bool,
    cols: usize,
    style: StyleChoice,
) -> String {
    super::active_display_line(
        active,
        remaining.map(|total| (0, total)),
        None,
        super::ActiveLineOpts {
            frame,
            symbols,
            verbose,
            cols,
            appearance: super::ProgressStyle {
                style,
                dry_run: false,
            },
        },
    )
}

#[test]
fn progress_rows_zero_initially() {
    let (log, _tmp, _guard) = isolated_logger();
    assert_eq!(log.progress_rows_count(), 0);
}

#[test]
fn progress_reserves_autowrap_column_and_accents_only_the_spinner() {
    let names = ["界界界界", "Fonts", "Git", "Shell"].map(String::from);
    for columns in 0..60 {
        let budget = super::transient_budget(columns);
        assert_eq!(budget, columns.saturating_sub(1));
        for dry_run in [false, true] {
            for symbols in [false, true] {
                let line = super::active_display_line(
                    &names,
                    Some((96, 100)),
                    None,
                    super::ActiveLineOpts {
                        frame: 0,
                        symbols,
                        verbose: false,
                        cols: budget,
                        appearance: super::ProgressStyle {
                            style: StyleChoice::colored(),
                            dry_run,
                        },
                    },
                );
                let clean = crate::infra::logging::utils::strip_ansi(&line);
                assert!(unicode_width::UnicodeWidthStr::width(clean.as_str()) <= budget);
                if budget == 0 {
                    assert_eq!(line, "");
                } else {
                    let color = if dry_run { "35" } else { "36" };
                    assert!(line.starts_with(&format!("\x1b[{color}m")));
                    assert!(
                        line.contains("\x1b[0m\x1b[2m"),
                        "dim rest must survive the accent reset"
                    );
                }
            }
        }
    }
    assert_eq!(
        super::active_display_line(
            &["Packages".into()],
            Some((96, 100)),
            None,
            super::ActiveLineOpts {
                frame: 0,
                symbols: true,
                verbose: false,
                cols: 79,
                appearance: super::ProgressStyle {
                    style: StyleChoice::plain(),
                    dry_run: false,
                },
            },
        ),
        "⠋   4 left · Packages",
    );
}

#[test]
fn preflight_has_no_startup_separator_and_cannot_resume_after_output_or_shutdown() {
    use crate::infra::logging::OutputExt as _;
    let (log, _tmp, _guard) = isolated_logger();
    let log = std::sync::Arc::new(log);
    let ticker = log.start_progress_with_terminal(false);
    log.replace_status_line("Checking for updates");
    assert!(!log.console.lock().startup_separator_emitted);
    assert_eq!(log.progress_rows_count(), 1);
    log.tick_progress();
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("⠙ Checking for updates")
    );
    log.transition("CLI upgraded · old → new");
    let writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), writes);
    log.replace_status_line("Checking again");
    drop(ticker);
    assert_eq!(log.progress_rows_count(), 0);
    let shutdown_writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), shutdown_writes);
    let stored = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
    assert!(!stored.contains("Checking"));
    assert_eq!(stored.matches("[info] CLI upgraded · old → new").count(), 1);
}

#[test]
fn generic_transient_line_uses_normal_contrast_after_truncation() {
    assert_eq!(
        super::transient_display_line_with_style(
            "\x1b[32mabcdefghij\x1b[0m",
            8,
            StyleChoice::colored()
        ),
        "abcdef …"
    );
}

fn render(names: &[&str], remaining: Option<usize>, cols: usize, verbose: bool) -> String {
    let active = names
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    active_display_line(
        &active,
        remaining,
        0,
        true,
        verbose,
        cols,
        StyleChoice::plain(),
    )
}

#[test]
fn footer_counts_tasks_and_limits_names_without_limiting_verbose_output() {
    let names = ["Packages", "Symlinks", "Fonts", "Git", "Shell"];
    assert_eq!(
        render(&names, Some(12), 80, false),
        "⠋ 12 left · Packages, Symlinks, Fonts +2"
    );
    assert_eq!(
        render(&names, Some(12), 80, true),
        "⠋ 12 left · Packages, Symlinks, Fonts, Git, Shell"
    );
    assert_eq!(
        render(&["Packages"], Some(1), 80, false),
        "⠋ 1 left · Packages"
    );
    assert_eq!(render(&["Packages"], None, 80, false), "⠋ Packages");
    assert_eq!(
        render(&["Packages"], Some(0), 80, false),
        "⠋ 0 left · Packages"
    );
}

#[test]
fn footer_accents_spinner_and_dims_count_names_and_overflow() {
    let active = ["Packages", "Symlinks", "Fonts", "Git"].map(String::from);
    assert_eq!(
        active_display_line(&active, Some(4), 0, true, false, 80, StyleChoice::colored()),
        "\x1b[36m⠋\x1b[0m\x1b[2m 4 left · Packages, Symlinks, Fonts +1\x1b[0m"
    );
}

#[test]
fn footer_dims_every_width_and_symbol_mode_without_preserving_embedded_ansi() {
    for active in [
        vec![
            "\x1b[32mLong package task\x1b[0m".to_string(),
            "Fonts".into(),
        ],
        vec![],
    ] {
        for remaining in [None, Some(1), Some(12)] {
            for symbols in [false, true] {
                for cols in 0..60 {
                    let plain = active_display_line(
                        &active,
                        remaining,
                        0,
                        symbols,
                        false,
                        cols,
                        StyleChoice::plain(),
                    );
                    assert_eq!(
                        crate::infra::logging::utils::strip_ansi(&active_display_line(
                            &active,
                            remaining,
                            0,
                            symbols,
                            false,
                            cols,
                            StyleChoice::colored(),
                        )),
                        plain,
                        "active={active:?}, remaining={remaining:?}, symbols={symbols}, cols={cols}"
                    );
                }
            }
        }
    }
}

#[test]
fn exact_width_names_do_not_reserve_space_for_a_zero_overflow_count() {
    let names = ["Packages", "Symlinks", "Fonts"];
    for count in 1..=names.len() {
        let shown = names.get(..count).unwrap();
        let expected = format!("⠋ {}", shown.join(", "));
        let cols = unicode_width::UnicodeWidthStr::width(expected.as_str());
        for verbose in [false, true] {
            assert_eq!(render(shown, None, cols, verbose), expected);
        }
    }
    assert_eq!(
        render(&["Long package task"], None, 14, false),
        "⠋ Long packa …"
    );
}

#[test]
fn exact_width_footer_retains_its_styling() {
    let names = ["Packages", "Symlinks", "Fonts", "Git"].map(String::from);
    let plain = active_display_line(&names, Some(4), 0, true, false, 80, StyleChoice::plain());
    let exact_width = unicode_width::UnicodeWidthStr::width(plain.as_str());
    assert_eq!(
        active_display_line(
            &names,
            Some(4),
            0,
            true,
            false,
            exact_width,
            StyleChoice::colored()
        ),
        active_display_line(&names, Some(4), 0, true, false, 80, StyleChoice::colored()),
        "a footer that fits exactly must stay dim throughout"
    );
}

#[test]
fn narrow_footer_preserves_overflow_and_respects_unicode_cell_width() {
    assert_eq!(
        render(&["Long package task", "Fonts", "Git"], None, 14, false),
        "⠋ Long pa … +2"
    );
    assert_eq!(
        render(&["界界界界", "Fonts"], None, 11, false),
        "⠋ 界界 … +1"
    );
    for cols in 0..60 {
        for verbose in [false, true] {
            let line = render(
                &["界界界界", "Fonts", "Git", "Shell"],
                Some(12),
                cols,
                verbose,
            );
            assert!(
                unicode_width::UnicodeWidthStr::width(line.as_str()) <= cols,
                "width {cols}: {line}"
            );
        }
    }
}

#[test]
fn spinner_frames_advance_with_an_ascii_fallback() {
    let names = ["Packages".to_string()];
    for (symbols, frames) in [
        (true, vec!["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]),
        (false, vec!["|", "/", "-", "\\"]),
    ] {
        for frame in 0..frames.len() * 2 {
            assert_eq!(
                active_display_line(
                    &names,
                    None,
                    frame,
                    symbols,
                    false,
                    80,
                    StyleChoice::plain()
                ),
                format!("{} Packages", frames[frame % frames.len()])
            );
        }
    }
}

#[test]
fn live_elapsed_appears_at_threshold_and_fits_narrow_terminals() {
    use std::time::Duration;

    assert_eq!(
        super::format_live_elapsed(Duration::from_millis(1999)),
        None
    );
    assert_eq!(
        super::format_live_elapsed(Duration::from_secs(2)),
        Some("2s".into())
    );
    assert_eq!(
        super::format_live_elapsed(Duration::from_secs(60)),
        Some("1m 0s".into())
    );
    assert_eq!(
        super::format_live_elapsed(Duration::from_secs(65)),
        Some("1m 5s".into())
    );

    let names = ["Packages".to_string(), "Fonts".to_string()];
    let opts = |cols| super::ActiveLineOpts {
        frame: 0,
        symbols: true,
        verbose: false,
        cols,
        appearance: super::ProgressStyle {
            style: StyleChoice::plain(),
            dry_run: false,
        },
    };
    assert_eq!(
        super::active_display_line(
            &names,
            Some((1, 4)),
            Some(Duration::from_millis(1500)),
            opts(80),
        ),
        "⠋ 3 left · Packages, Fonts"
    );
    assert_eq!(
        super::active_display_line(&names, Some((1, 4)), Some(Duration::from_secs(7)), opts(80),),
        "⠋ 3 left · Packages, Fonts · 7s"
    );
    for cols in 0..45 {
        let line = super::active_display_line(
            &names,
            Some((1, 4)),
            Some(Duration::from_secs(125)),
            opts(cols),
        );
        assert!(
            unicode_width::UnicodeWidthStr::width(line.as_str()) <= cols,
            "width {cols}: {line}"
        );
    }
    // When prefix + timer leave no room for names, drop the timer so the name shows.
    assert_eq!(
        super::active_display_line(
            &["Packages".to_string()],
            Some((1, 4)),
            Some(Duration::from_secs(7)),
            opts(16),
        ),
        "⠋ 3 left · Pac …"
    );
    // When prefix + timer still leave room for a truncated name, keep the timer and
    // reserve its width before fitting names or overflow counts.
    assert_eq!(
        super::active_display_line(
            &["Packages".to_string()],
            Some((1, 4)),
            Some(Duration::from_secs(7)),
            opts(19),
        ),
        "⠋ 3 left · P … · 7s"
    );
    assert_eq!(
        super::active_display_line(
            &["Packages", "Fonts", "Git", "Shell"].map(String::from),
            Some((1, 4)),
            Some(Duration::from_secs(7)),
            opts(40),
        ),
        "⠋ 3 left · Packages, Fonts, Git +1 · 7s"
    );

    let (log, _tmp, _guard) = isolated_logger();
    assert_eq!(
        log.custom_display_line("Syncing repository", Some(Duration::from_secs(4))),
        "⠋ Syncing repository · 4s"
    );
    assert_eq!(
        log.custom_display_line("Syncing repository", Some(Duration::from_secs(1))),
        "⠋ Syncing repository"
    );
}

#[test]
fn replace_status_line_preserves_elapsed_only_while_message_is_unchanged() {
    use std::time::{Duration, Instant};

    let (log, _tmp, _guard) = isolated_logger();
    log.console.lock().custom_progress = Some((
        "Checking for updates".into(),
        Instant::now().checked_sub(Duration::from_secs(5)).unwrap(),
    ));
    log.replace_status_line("Checking for updates");
    let same_message = log.console.lock().captured.last().unwrap().1.clone();
    assert!(
        same_message.contains("Checking for updates · "),
        "expected preserved elapsed timer: {same_message:?}"
    );

    log.replace_status_line("Downloading update");
    let changed_message = log.console.lock().captured.last().unwrap().1.clone();
    assert!(
        changed_message.contains("Downloading update") && !changed_message.contains(" · "),
        "expected reset timer for new status message: {changed_message:?}"
    );
}

#[test]
fn footer_reads_remaining_count_from_task_accounting() {
    use crate::infra::logging::{
        TaskEntry, TaskStatus,
        types::{ActionCounts, TaskVisibility},
    };
    let (log, _tmp, _guard) = isolated_logger();
    log.add_task_total(2);
    log.notify_task_start_with_progress("Packages", true);
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("2 left")
    );
    log.record_task(TaskEntry::new(
        "done",
        "Done",
        TaskStatus::Ok,
        None,
        ActionCounts::default(),
        TaskVisibility::Visible,
    ));
    log.mark_task_completed("done");
    log.tick_progress();
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("1 left")
    );
}

#[test]
fn animation_tracks_live_custom_status_without_reviving_cleared_rows_or_entering_logs() {
    let (log, _tmp, _guard) = isolated_logger();
    log.notify_task_start_with_progress("Packages", true);
    log.tick_progress();
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("⠙ Packages")
    );
    log.clear_status();
    let cleared_custom_writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), cleared_custom_writes);
    log.replace_status_line("Downloading release");
    let custom_writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), custom_writes + 1);
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("Downloading release")
    );
    log.clear_status();
    let writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), writes);
    log.notify_task_done_with_progress("Packages", true);
    let completed_writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), completed_writes);
    let stored = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
    assert!(!stored.contains("⠋") && !stored.contains("⠙"));
}

#[test]
fn animation_shutdown_signals_and_joins_the_worker() {
    let (stop, receiver) = std::sync::mpsc::channel();
    let (completed, completion) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        completed.send(receiver.recv().is_ok()).unwrap();
    });
    let progress = super::ProgressTicker {
        stop,
        thread: Some(worker),
        log: std::sync::Weak::new(),
    };
    drop(progress);
    assert_eq!(
        completion.try_recv(),
        Ok(true),
        "shutdown must signal and join before returning"
    );
}

#[test]
fn durable_output_suspends_animation_until_the_footer_is_redrawn() {
    use crate::infra::logging::OutputExt as _;
    let (log, _tmp, _guard) = isolated_logger();
    log.notify_task_start_with_progress("Packages", true);
    log.always("durable output");
    let writes = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), writes);
    log.notify_task_start_with_progress("Fonts", true);
    log.tick_progress();
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("⠙ Packages, Fonts")
    );
}

#[test]
fn animation_worker_starts_only_for_a_human_terminal_and_releases_the_logger() {
    use crate::infra::logging::OutputMode;
    for mode in [OutputMode::Human, OutputMode::Quiet, OutputMode::Jsonl] {
        for terminal in [false, true] {
            let (mut log, _tmp, _guard) = isolated_logger();
            log.set_output_mode(mode);
            let log = std::sync::Arc::new(log);
            let weak = std::sync::Arc::downgrade(&log);
            let progress = log.start_progress_with_terminal(terminal);
            assert_eq!(
                progress.thread.is_some(),
                terminal && mode == OutputMode::Human,
                "terminal={terminal}, mode={mode:?}"
            );
            drop(progress);
            drop(log);
            assert!(
                weak.upgrade().is_none(),
                "animation must not retain the run logger"
            );
        }
    }
}

#[test]
fn non_human_modes_never_animate() {
    for mode in [
        crate::infra::logging::OutputMode::Quiet,
        crate::infra::logging::OutputMode::Jsonl,
    ] {
        let (mut log, _tmp, _guard) = isolated_logger();
        log.set_output_mode(mode);
        log.notify_task_start_with_progress("Packages", true);
        log.tick_progress();
        assert!(log.console.lock().captured.is_empty());
    }
}

#[test]
fn transient_line_truncates_by_terminal_cell_width() {
    assert_eq!(
        super::transient_display_line_with_style("界界界", 4, StyleChoice::plain()),
        "界 …"
    );
}

#[test]
fn phase_status_renders_animates_preserves_elapsed_and_hands_off_to_tasks() {
    use std::time::{Duration, Instant};

    use crate::infra::logging::OutputExt as _;

    let (log, _tmp, _guard) = isolated_logger();
    log.add_task_total(2);

    log.set_phase_status_with_progress("\x1b[32mChecking Packages\x1b[0m", false);
    assert!(log.console.lock().captured.is_empty());
    assert_eq!(
        log.phase_status_labels(),
        (Some("Checking Packages".into()), None)
    );

    log.set_phase_status_with_progress("\x1b[32mChecking Packages\x1b[0m", true);
    assert_eq!(
        log.console.lock().captured.last().unwrap().1,
        "⠋ 2 left · Checking Packages"
    );

    log.tick_progress();
    assert_eq!(
        log.console.lock().captured.last().unwrap().1,
        "\r\x1b[K⠙ 2 left · Checking Packages"
    );

    log.lock_phase_progress().current.as_mut().unwrap().started =
        Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
    log.set_phase_status_with_progress("Checking Packages", true);
    let same_label = log.console.lock().captured.last().unwrap().1.clone();
    assert!(
        same_label.contains("Checking Packages · "),
        "same label must preserve elapsed timer: {same_label:?}"
    );

    log.set_phase_status_with_progress("Checking privileges", true);
    let new_label = log.console.lock().captured.last().unwrap().1.clone();
    assert!(
        new_label.contains("Checking privileges") && !new_label.contains("5s"),
        "changed label must reset elapsed timer: {new_label:?}"
    );

    // Durable output (like a sudo notice) suspends phase animation so prompts are never overwritten.
    log.sudo_required("Administrator access required · System configuration files");
    let after_notice = log.console.lock().captured.len();
    log.tick_progress();
    assert_eq!(log.console.lock().captured.len(), after_notice);

    // Redraw phase status, then start a task: task start replaces in-place without clearing to blank.
    log.set_phase_status_with_progress("Checking privileges", true);
    let before_start = log.console.lock().captured.len();
    log.notify_task_start_with_progress("Packages", true);
    let after_start = log.console.lock().captured[before_start..].to_vec();
    assert_eq!(after_start.len(), 1);
    assert!(after_start[0].1.starts_with("\r\x1b[K"));
    assert!(after_start[0].1.contains("2 left · Packages"));
    assert_eq!(log.phase_status_labels().0, None);

    // Phase status updates/clears while a task is active must not overwrite or erase active task progress.
    let active_writes = log.console.lock().captured.len();
    log.set_phase_status_with_progress("Checking Fonts", true);
    assert_eq!(log.console.lock().captured.len(), active_writes);
    log.clear_phase_status();
    assert_eq!(log.phase_status_labels().0, None);
    assert_eq!(log.console.lock().captured.len(), active_writes);
    assert!(log.progress_rows_count() > 0);

    // Once active tasks finish, clear_phase_status erases any idle phase row.
    log.notify_task_done_with_progress("Packages", true);
    log.set_phase_status_with_progress("Checking Fonts", true);
    assert!(log.progress_rows_count() > 0);
    log.clear_phase_status();
    assert_eq!(log.phase_status_labels().0, None);
    assert_eq!(log.progress_rows_count(), 0);
}

#[test]
fn next_phase_guard_bridges_task_completion_and_cleans_up_on_drop() {
    let (log, _tmp, _guard) = isolated_logger();
    log.add_task_total(2);

    let guard = log.hold_next_phase_status("\x1b[36mPreparing tasks\x1b[0m");
    assert_eq!(
        log.phase_status_labels(),
        (None, Some("Preparing tasks".into()))
    );

    log.notify_task_start_with_progress("Dotfiles repository", true);
    let before_done = log.console.lock().captured.len();
    log.notify_task_done_with_progress("Dotfiles repository", true);
    let done_writes = log.console.lock().captured[before_done..].to_vec();
    assert_eq!(
        done_writes.len(),
        1,
        "completing the last prefix task must transition directly into the next phase without flashing blank: {done_writes:?}"
    );
    assert!(done_writes[0].1.contains("Preparing tasks"));
    assert_eq!(
        log.phase_status_labels(),
        (
            Some("Preparing tasks".into()),
            Some("Preparing tasks".into())
        )
    );

    // Phase status remains animated across the boundary until handed off.
    log.tick_progress();
    assert!(
        log.console
            .lock()
            .captured
            .last()
            .unwrap()
            .1
            .contains("⠙ 2 left · Preparing tasks")
    );

    // Handoff clears `next` while keeping the visible `current` row on screen.
    let before_handoff = log.console.lock().captured.len();
    guard.handoff();
    assert_eq!(
        log.phase_status_labels(),
        (Some("Preparing tasks".into()), None)
    );
    assert_eq!(log.console.lock().captured.len(), before_handoff);
    assert!(log.progress_rows_count() > 0);

    // Dropping without handoff clears `next`, `current`, and the visible row when idle.
    let abort_guard = log.hold_next_phase_status("Preparing tasks");
    drop(abort_guard);
    assert_eq!(log.phase_status_labels(), (None, None));
    assert_eq!(log.progress_rows_count(), 0);

    // Dropping without handoff while a task is active preserves the active task row.
    log.notify_task_start_with_progress("Packages", true);
    let active_guard = log.hold_next_phase_status("Preparing tasks");
    let writes_before_drop = log.console.lock().captured.len();
    drop(active_guard);
    assert_eq!(log.phase_status_labels(), (None, None));
    assert_eq!(log.console.lock().captured.len(), writes_before_drop);
    assert!(log.progress_rows_count() > 0);

    // clear_status clears both current and queued phase state.
    let _held = log.hold_next_phase_status("Preparing tasks");
    log.set_phase_status_with_progress("Checking Fonts", false);
    log.clear_status();
    assert_eq!(log.phase_status_labels(), (None, None));
    assert_eq!(log.progress_rows_count(), 0);
}
