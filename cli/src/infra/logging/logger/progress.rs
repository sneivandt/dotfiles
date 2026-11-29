//! In-progress status line rendering for [`Logger`].

use std::time::{Duration, Instant};

use unicode_width::{UnicodeWidthChar as _, UnicodeWidthStr as _};

use super::{ActiveTask, Logger, PhaseStatus};
use crate::infra::logging::style::{StyleChoice, TextStyle};
use crate::infra::logging::utils::{strip_ansi, terminal_columns};

/// Keeps a fallback phase label across a prefix-to-remaining boundary.
pub(crate) struct NextPhaseGuard<'a> {
    log: &'a Logger,
    active: bool,
}

impl NextPhaseGuard<'_> {
    /// Release the fallback without erasing the visible row as the next phase begins.
    pub(crate) fn handoff(mut self) {
        self.active = false;
        let _guard = self.log.lock_flush();
        self.log.lock_phase_progress().next = None;
    }
}

impl Drop for NextPhaseGuard<'_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let _guard = self.log.lock_flush();
        let mut phase = self.log.lock_phase_progress();
        phase.next = None;
        phase.current = None;
        drop(phase);
        if self.log.lock_active_tasks().is_empty() {
            self.log.clear_progress();
        }
    }
}

const PROGRESS_ELLIPSIS: &str = " …";
/// Live progress rows show elapsed seconds once an operation has been running this long.
const LIVE_ELAPSED_THRESHOLD: Duration = Duration::from_secs(2);

/// Format live spinner elapsed time in whole seconds to avoid tick flicker.
fn format_live_elapsed(elapsed: Duration) -> Option<String> {
    if elapsed < LIVE_ELAPSED_THRESHOLD {
        return None;
    }
    let secs = elapsed.as_secs();
    if secs < 60 {
        Some(format!("{secs}s"))
    } else {
        Some(format!("{}m {}s", secs / 60, secs % 60))
    }
}

/// Fit a transient row to the terminal, then apply its presentation.
/// Applying styles last keeps ANSI escapes out of terminal-width calculations.
fn transient_display_line_with_style(line: &str, cols: usize, style: StyleChoice) -> String {
    let plain = strip_ansi(line);
    let display = if plain.width() <= cols {
        plain
    } else {
        if cols == 0 {
            return String::new();
        }
        let ellipsis = if cols >= PROGRESS_ELLIPSIS.width() {
            PROGRESS_ELLIPSIS
        } else {
            PROGRESS_ELLIPSIS.trim()
        };
        let text_width = cols.saturating_sub(ellipsis.width());
        let truncated: String = plain
            .chars()
            .scan(0_usize, |width, ch| {
                *width = (*width).saturating_add(ch.width().unwrap_or(0));
                (*width <= text_width).then_some(ch)
            })
            .collect();
        format!("{truncated}{ellipsis}")
    };

    style.clean(&display)
}

/// Fit active names while reserving room for the overflow count.
fn active_names(active: &[String], limit: usize, cols: usize) -> (String, usize) {
    let shown = active.len().min(limit);
    for count in (1..=shown).rev() {
        let hidden = active.len() - count;
        let suffix = if hidden > 0 {
            format!(" +{hidden}")
        } else {
            String::new()
        };
        let names = active
            .iter()
            .take(count)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if names.width() + suffix.width() <= cols {
            return (names, hidden);
        }
    }
    let hidden = active.len().saturating_sub(1);
    let suffix_width = if hidden > 0 {
        format!(" +{hidden}").width()
    } else {
        0
    };
    let names = transient_display_line_with_style(
        active.first().map_or("", String::as_str),
        cols.saturating_sub(suffix_width),
        StyleChoice::auto(false, true),
    );
    (names, hidden)
}

#[derive(Clone, Copy)]
struct ActiveLineOpts {
    frame: usize,
    symbols: bool,
    verbose: bool,
    cols: usize,
    appearance: ProgressStyle,
}

fn active_display_line(
    active: &[String],
    progress: Option<(usize, usize)>,
    elapsed: Option<Duration>,
    opts: ActiveLineOpts,
) -> String {
    let active: Vec<String> = active.iter().map(|name| strip_ansi(name)).collect();
    let spinner = spinner(opts.frame, opts.symbols);
    let count = progress.map_or_else(String::new, |(done, total)| {
        let count = total.saturating_sub(done);
        let width = total.to_string().len();
        format!("{count:>width$} left")
    });
    let separator = if progress.is_some() { " · " } else { "" };
    let prefix = format!("{spinner} {count}{separator}");
    let timer = elapsed
        .and_then(format_live_elapsed)
        .map_or_else(String::new, |text| format!(" \u{00b7} {text}"));
    // Very narrow terminals still get a bounded line, even without room for names.
    let line = if prefix.width() >= opts.cols || active.is_empty() {
        prefix
    } else {
        let shown_timer = if prefix.width() + timer.width() < opts.cols {
            timer.as_str()
        } else {
            ""
        };
        let (names, hidden) = active_names(
            &active,
            if opts.verbose { active.len() } else { 3 },
            opts.cols - prefix.width() - shown_timer.width(),
        );
        let suffix = if hidden > 0 {
            format!(" +{hidden}")
        } else {
            String::new()
        };
        format!("{prefix}{names}{suffix}{shown_timer}")
    };
    styled_progress_line(&line, opts.cols, opts.appearance)
}

#[derive(Clone, Copy)]
struct ProgressStyle {
    style: StyleChoice,
    dry_run: bool,
}

fn spinner(frame: usize, symbols: bool) -> &'static str {
    if symbols {
        ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
            .get(frame % 10)
            .copied()
            .unwrap_or("⠋")
    } else {
        ["|", "/", "-", "\\"].get(frame % 4).copied().unwrap_or("|")
    }
}

fn styled_progress_line(line: &str, cols: usize, appearance: ProgressStyle) -> String {
    let plain = transient_display_line_with_style(line, cols, StyleChoice::auto(false, true));
    let Some(first) = plain.chars().next() else {
        return plain;
    };
    let (glyph, rest) = plain.split_at(first.len_utf8());
    format!(
        "{}{}",
        appearance.style.paint(
            if appearance.dry_run {
                TextStyle::Magenta
            } else {
                TextStyle::Cyan
            },
            glyph,
        ),
        appearance.style.paint(TextStyle::Dim, rest),
    )
}

const fn transient_budget(columns: usize) -> usize {
    columns.saturating_sub(1)
}

/// Keeps animation scoped to the command and wakes immediately on shutdown.
struct ProgressTicker {
    stop: std::sync::mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
    log: std::sync::Weak<Logger>,
}

impl Drop for ProgressTicker {
    fn drop(&mut self) {
        let _stop_sent = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
        if let Some(log) = self.log.upgrade() {
            log.clear_status();
        }
    }
}

impl Logger {
    pub(in crate::infra::logging) fn clear_progress(&self) {
        self.console.lock().clear_progress();
    }

    pub(in crate::infra::logging) fn replace_status_line(&self, line: &str) {
        let mut state = self.console.lock();
        if state.mode != crate::infra::logging::OutputMode::Human {
            return;
        }
        let plain = strip_ansi(line);
        let started = match &state.custom_progress {
            Some((existing, started)) if existing == &plain => *started,
            _ => Instant::now(),
        };
        let display = self.custom_display_line(&plain, Some(started.elapsed()));
        state.custom_status(&display);
        state.custom_progress = Some((plain, started));
    }

    fn custom_display_line(&self, line: &str, elapsed: Option<Duration>) -> String {
        let plain = strip_ansi(line);
        let timer = elapsed
            .and_then(format_live_elapsed)
            .map_or_else(String::new, |text| format!(" \u{00b7} {text}"));
        styled_progress_line(
            &format!(
                "{} {plain}{timer}",
                spinner(
                    self.progress_frame
                        .load(std::sync::atomic::Ordering::Relaxed),
                    self.symbols
                ),
            ),
            transient_budget(terminal_columns()),
            ProgressStyle {
                style: self.console.stdout_style,
                dry_run: self.dry_run,
            },
        )
    }

    pub(in crate::infra::logging) fn draw_active_status(&self, active: &[ActiveTask]) {
        let line = self.active_display_line(active, self.is_verbose());
        self.console.lock().active_status(&line);
    }

    pub(in crate::infra::logging) fn draw_phase_status(&self, phase: &PhaseStatus) {
        let line = self.phase_display_line(phase, self.is_verbose());
        self.console.lock().active_status(&line);
    }

    /// Update the transient in-graph preparation status line.
    pub(crate) fn set_phase_status(&self, label: &str) {
        self.set_phase_status_with_progress(label, self.progress_terminal);
    }

    pub(in crate::infra::logging) fn set_phase_status_with_progress(
        &self,
        label: &str,
        show_progress: bool,
    ) {
        let _guard = self.lock_flush();
        let plain = strip_ansi(label);
        let mut phase = self.lock_phase_progress();
        let started = match &phase.current {
            Some(existing) if existing.label == plain => existing.started,
            _ => Instant::now(),
        };
        let status = PhaseStatus {
            label: plain,
            started,
        };
        phase.current = Some(status.clone());
        drop(phase);
        if show_progress && self.lock_active_tasks().is_empty() {
            self.draw_phase_status(&status);
        }
    }

    /// Clear the current preparation status, erasing the row if nothing else is active.
    pub(crate) fn clear_phase_status(&self) {
        let _guard = self.lock_flush();
        self.lock_phase_progress().current = None;
        if self.lock_active_tasks().is_empty() {
            self.clear_progress();
        }
    }

    /// Hold a phase label to show immediately if active tasks finish before the next phase starts.
    #[must_use]
    pub(crate) fn hold_next_phase_status(&self, label: &str) -> NextPhaseGuard<'_> {
        let _guard = self.lock_flush();
        self.lock_phase_progress().next = Some(strip_ansi(label));
        NextPhaseGuard {
            log: self,
            active: true,
        }
    }

    fn active_display_line(&self, active: &[ActiveTask], verbose: bool) -> String {
        let names: Vec<String> = active.iter().map(|task| task.name.clone()).collect();
        let elapsed = active.first().map(|task| task.started.elapsed());
        self.render_active_line(&names, elapsed, verbose)
    }

    fn phase_display_line(&self, phase: &PhaseStatus, verbose: bool) -> String {
        self.render_active_line(
            std::slice::from_ref(&phase.label),
            Some(phase.started.elapsed()),
            verbose,
        )
    }

    fn render_active_line(
        &self,
        names: &[String],
        elapsed: Option<Duration>,
        verbose: bool,
    ) -> String {
        active_display_line(
            names,
            self.task_progress(),
            elapsed,
            ActiveLineOpts {
                frame: self
                    .progress_frame
                    .load(std::sync::atomic::Ordering::Relaxed),
                symbols: self.symbols,
                verbose,
                cols: transient_budget(terminal_columns()),
                appearance: ProgressStyle {
                    style: self.console.stdout_style,
                    dry_run: self.dry_run,
                },
            },
        )
    }

    /// Animate only a live transient; durable output and clearing suspend it.
    fn tick_progress(&self) {
        let _guard = self.lock_flush();
        let active = self.lock_active_tasks();
        let phase = self.lock_phase_progress();
        let mut state = self.console.lock();
        if !state.active_progress && state.custom_progress.is_none() {
            return;
        }
        self.progress_frame
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some((custom, started)) = state.custom_progress.clone() {
            state.replace_status(&self.custom_display_line(&custom, Some(started.elapsed())));
        } else if !active.is_empty() {
            let line = self.active_display_line(&active, state.verbose);
            state.active_status(&line);
        } else if let Some(current) = &phase.current {
            let line = self.phase_display_line(current, state.verbose);
            state.active_status(&line);
        } else {
            state.clear_progress();
        }
    }

    pub(crate) fn start_progress(self: &std::sync::Arc<Self>) -> impl Drop {
        self.start_progress_with_terminal(self.progress_terminal)
    }

    fn start_progress_with_terminal(self: &std::sync::Arc<Self>, terminal: bool) -> ProgressTicker {
        let (stop, receiver) = std::sync::mpsc::channel();
        let weak = std::sync::Arc::downgrade(self);
        let worker_log = std::sync::Weak::clone(&weak);
        let thread =
            if terminal && self.console.lock().mode == crate::infra::logging::OutputMode::Human {
                std::thread::Builder::new()
                    .name("cli-progress".into())
                    .spawn(move || {
                        while matches!(
                            receiver.recv_timeout(Duration::from_millis(100)),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                        ) {
                            let Some(log) = worker_log.upgrade() else {
                                break;
                            };
                            log.tick_progress();
                        }
                    })
                    .ok()
            } else {
                None
            };
        ProgressTicker {
            stop,
            thread,
            log: weak,
        }
    }

    pub(in crate::infra::logging) fn has_task_console_output(&self) -> bool {
        self.console.lock().task_output_emitted
    }

    #[cfg(test)]
    pub(in crate::infra::logging) fn console_ends_with_blank_line(&self) -> bool {
        self.console.lock().ends_with_blank_line
    }

    #[cfg(test)]
    pub(in crate::infra::logging) fn mark_task_console_output(&self) {
        self.console.lock().task_output_emitted = true;
    }

    pub(in crate::infra::logging) fn clear_status(&self) {
        let _guard = self.lock_flush();
        let mut phase = self.lock_phase_progress();
        phase.current = None;
        phase.next = None;
        drop(phase);
        self.clear_progress();
    }
}

#[cfg(test)]
mod tests {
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
            super::active_display_line(
                &names,
                Some((1, 4)),
                Some(Duration::from_secs(7)),
                opts(80),
            ),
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
}
