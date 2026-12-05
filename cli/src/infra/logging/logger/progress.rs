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
#[path = "tests/progress.rs"]
mod tests;
