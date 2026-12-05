//! Ctrl-C handling: cooperative cancellation, then a confirmed force quit.
//!
//! Interrupts escalate rather than repeat. The first one flips the cancellation
//! token so the engine stops dispatching work and lets in-flight operations
//! finish, and it is reported exactly once no matter how long that takes. A
//! second one means the user is no longer willing to wait, so it asks whether
//! to abandon the run; a further interrupt while that question is open quits
//! immediately, which is also what happens when nothing can answer it.
//!
//! Force quitting skips the cooperative shutdown that normally terminates
//! spawned children, so it is deliberately gated behind that confirmation.

use std::io::{IsTerminal as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::engine::CancellationToken;
use crate::infra::elevation;
use crate::infra::logging::{Output, OutputExt as _};

/// Exit code reported for a force quit (`128 + SIGINT`).
const FORCE_QUIT_EXIT_CODE: i32 = 130;

/// No interrupt has been received yet.
const STAGE_RUNNING: u8 = 0;
/// Cooperative cancellation has been requested.
const STAGE_CANCELLING: u8 = 1;
/// A force-quit confirmation is pending.
const STAGE_CONFIRMING: u8 = 2;
/// A force quit has been decided and cannot be taken back.
const STAGE_QUITTING: u8 = 3;
/// The waiting parent no longer owns terminal interrupts or stdin.
const STAGE_RESTART_PARENT: u8 = 4;
static HANDLER_STATE: std::sync::OnceLock<Arc<Escalation>> = std::sync::OnceLock::new();

/// Reported once, when cancellation is first requested.
const CANCEL_MESSAGE: &str =
    "interrupt received \u{00b7} finishing in-flight operations (press Ctrl-C again to force quit)";
/// Reported when the user confirms, or when nothing can be asked.
const FORCE_QUIT_MESSAGE: &str = "force quit \u{00b7} in-flight operations abandoned";
/// Reported when the user declines the force quit.
const DECLINED_MESSAGE: &str = "still finishing in-flight operations";
/// The confirmation question, written without a trailing newline.
const PROMPT: &str = "Force quit? in-flight operations will be abandoned [y/N]: ";

/// What a single interrupt should do, given the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterruptAction {
    /// The replacement child owns terminal interrupts and stdin.
    Ignore,
    /// Request cooperative cancellation and say so once.
    Cancel,
    /// Ask whether to abandon the run.
    Confirm,
    /// Quit now, without asking again.
    ForceQuit,
}

/// Escalation state shared by the signal handler and the confirmation prompt.
#[derive(Debug, Default)]
struct Escalation {
    stage: AtomicU8,
}

impl Escalation {
    /// Record an interrupt and return the action it should take.
    fn advance(&self) -> InterruptAction {
        loop {
            let current = self.stage.load(Ordering::Acquire);
            let (next, action) = match current {
                STAGE_RESTART_PARENT | STAGE_QUITTING => return InterruptAction::Ignore,
                STAGE_RUNNING => (STAGE_CANCELLING, InterruptAction::Cancel),
                STAGE_CANCELLING => (STAGE_CONFIRMING, InterruptAction::Confirm),
                _ => (STAGE_QUITTING, InterruptAction::ForceQuit),
            };
            if self
                .stage
                .compare_exchange(current, next, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return action;
            }
        }
    }

    /// Claim exclusive ownership of the terminal force-quit transition.
    ///
    /// Returns `true` only for the first caller that moves the escalation state
    /// into [`STAGE_QUITTING`], preventing re-entrant force-quit execution.
    fn claim_force_quit(&self) -> bool {
        self.stage.swap(STAGE_QUITTING, Ordering::AcqRel) != STAGE_QUITTING
    }

    fn suspend_for_restart(&self) -> bool {
        self.stage
            .compare_exchange(
                STAGE_RUNNING,
                STAGE_RESTART_PARENT,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Record that a declined confirmation is no longer pending.
    ///
    /// Returning to [`STAGE_CANCELLING`] means the next interrupt asks again
    /// instead of quitting on the strength of an answer already given. The
    /// swap is conditional because a concurrent interrupt may already have
    /// latched [`STAGE_QUITTING`], which a decline must not undo.
    ///
    /// Returns `true` only when the state actually left [`STAGE_CONFIRMING`].
    fn confirmation_declined(&self) -> bool {
        self.stage
            .compare_exchange(
                STAGE_CONFIRMING,
                STAGE_CANCELLING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
}

/// Install the Ctrl-C handler for a run.
///
/// Losing the handler is not fatal — the run simply cannot be interrupted
/// gracefully — so a registration failure is reported as a warning.
pub(crate) fn install<L: Output + 'static>(
    token: &CancellationToken,
    log: &Arc<L>,
    non_interactive: bool,
) {
    let state = Arc::new(Escalation::default());
    if HANDLER_STATE.set(Arc::clone(&state)).is_err() {
        log.warn("signal handler state was already initialized");
        return;
    }
    let handler_token = token.clone();
    let handler_log = Arc::clone(log);
    if ctrlc::set_handler(move || {
        handle_interrupt(&state, &handler_token, &handler_log, non_interactive);
    })
    .is_err()
    {
        log.warn("failed to register signal handler");
    }
}

/// Hand terminal ownership to a replacement child, never to a cancelled run.
pub(crate) fn suspend_for_restart() -> bool {
    HANDLER_STATE
        .get()
        .is_none_or(|state| state.suspend_for_restart())
}

/// Handle one interrupt.
///
/// This runs on the signal handler thread, which cannot process the next
/// interrupt until it returns, so it never blocks on input itself.
fn handle_interrupt<L: Output + 'static>(
    state: &Arc<Escalation>,
    token: &CancellationToken,
    log: &Arc<L>,
    non_interactive: bool,
) {
    match state.advance() {
        InterruptAction::Ignore => {}
        InterruptAction::Cancel => {
            token.cancel();
            log.warn(CANCEL_MESSAGE);
        }
        InterruptAction::Confirm
            if can_prompt(
                non_interactive,
                std::io::stdin().is_terminal(),
                std::io::stderr().is_terminal(),
            ) =>
        {
            spawn_confirmation(state, log);
        }
        // Nothing can answer the question, so honour the second interrupt.
        InterruptAction::Confirm => {
            if state.claim_force_quit() {
                force_quit(&**log, non_interactive);
            }
        }
        InterruptAction::ForceQuit => {
            end_prompt_line();
            force_quit(&**log, non_interactive);
        }
    }
}

/// Ask for confirmation on a dedicated thread.
///
/// The prompt blocks on stdin, so it must not run on the signal handler
/// thread: that thread has to return promptly for a further interrupt to be
/// seen at all.
fn spawn_confirmation<L: Output + 'static>(state: &Arc<Escalation>, log: &Arc<L>) {
    let state = Arc::clone(state);
    let log = Arc::clone(log);
    drop(
        std::thread::Builder::new()
            .name("interrupt-confirm".to_owned())
            .spawn(move || {
                if confirm_force_quit(&*log) {
                    if state.claim_force_quit() {
                        force_quit(&*log, false);
                    }
                    return;
                }
                if state.confirmation_declined() {
                    log.warn(DECLINED_MESSAGE);
                }
            }),
    );
}

/// Return whether a confirmation can be asked and answered.
const fn can_prompt(non_interactive: bool, stdin_terminal: bool, stderr_terminal: bool) -> bool {
    !non_interactive && stdin_terminal && stderr_terminal
}

/// Read one confirmation answer, ending the prompt line on EOF.
fn read_confirmation_answer(reader: &mut impl std::io::BufRead, on_eof: impl FnOnce()) -> bool {
    let mut answer = String::new();
    match reader.read_line(&mut answer) {
        Ok(0) => {
            on_eof();
            false
        }
        Ok(_) => is_affirmative(&answer),
        Err(_) => false,
    }
}

/// Ask the user whether to abandon the run.
#[expect(
    clippy::print_stderr,
    reason = "the prompt is interactive output that must bypass the logger to stay on one line"
)]
fn confirm_force_quit(log: &dyn Output) -> bool {
    log.clear_status_line();
    eprint!("\n{PROMPT}");
    drop(std::io::stderr().flush());

    read_confirmation_answer(&mut std::io::stdin().lock(), end_prompt_line)
}

/// Return whether an answer to [`PROMPT`] confirms the force quit.
///
/// Anything else — including an empty line — declines, so an accidental Enter
/// never abandons a run.
fn is_affirmative(answer: &str) -> bool {
    let answer = answer.trim();
    answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
}

/// Move off an unanswered prompt line so the next message starts clean.
#[expect(
    clippy::print_stderr,
    reason = "terminates the raw prompt written by confirm_force_quit"
)]
fn end_prompt_line() {
    eprintln!();
}

/// Abandon the run immediately.
///
/// In-flight children are not reaped, which is the cost the confirmation buys.
fn force_quit(log: &dyn Output, non_interactive: bool) -> ! {
    log.clear_status_line();
    log.error(FORCE_QUIT_MESSAGE);
    crate::app::run::recovery_hint(log);
    elevation::wait_if_elevated(non_interactive);
    log.finish_run(FORCE_QUIT_EXIT_CODE);
    std::process::exit(FORCE_QUIT_EXIT_CODE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::exec::{CommandSpec, Executor as _, ProcessExecutor};
    use crate::infra::logging::records::{Record, RunOutcome, StoredRecord};

    #[test]
    fn restart_parent_ignores_interrupts_and_cannot_suspend_a_pending_prompt() {
        let parent = Escalation::default();
        assert!(parent.suspend_for_restart());
        for _ in 0..4 {
            assert_eq!(parent.advance(), InterruptAction::Ignore);
        }
        for (count, next_action) in [
            (1, InterruptAction::Confirm),
            (2, InterruptAction::ForceQuit),
            (3, InterruptAction::Ignore),
        ] {
            let state = Escalation::default();
            for _ in 0..count {
                state.advance();
            }
            assert!(!state.suspend_for_restart());
            assert_eq!(state.advance(), next_action);
        }
    }
    const CHILD_TEST: &str = "app::interrupt::tests::interrupt_child";
    const CHILD_ROOT: &str = "DOTFILES_INTERRUPT_TEST_ROOT";

    #[test]
    #[ignore = "subprocess fixture launched by the interrupt lifecycle test"]
    fn interrupt_child() {
        let root = std::path::PathBuf::from(std::env::var_os(CHILD_ROOT).unwrap());
        let log = Arc::new(crate::infra::logging::Logger::new_in("update", &root));
        let run = log.run_log().unwrap();
        run.start_run("update", None);
        std::fs::write(root.join("run-path"), run.path().to_str().unwrap()).unwrap();
        let token = CancellationToken::new();
        #[cfg(unix)]
        install(&token, &log, true);
        #[cfg(not(unix))]
        let state = Arc::new(Escalation::default());

        for interrupt in 0..2 {
            #[cfg(unix)]
            rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::INT)
                .unwrap();
            #[cfg(not(unix))]
            handle_interrupt(&state, &token, &log, true);

            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            if interrupt == 0 {
                while !token.is_cancelled() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "first interrupt was not handled"
                    );
                    std::thread::yield_now();
                }
                // In-flight work may finish after cooperative cancellation.
                std::fs::write(root.join("completed-work"), "preserved content").unwrap();
            } else {
                while std::time::Instant::now() < deadline {
                    std::thread::yield_now();
                }
                panic!("second non-interactive interrupt must exit the process");
            }
        }
    }

    #[test]
    fn cooperative_interrupt_then_force_quit_preserves_work_and_records_interrupted_exit() {
        let fixture = tempfile::tempdir().unwrap();
        let result = ProcessExecutor::system()
            .execute(
                CommandSpec::new(std::env::current_exe().unwrap())
                    .args(&["--ignored", "--exact", CHILD_TEST, "--nocapture"])
                    .env(CHILD_ROOT, fixture.path().as_os_str())
                    .timeout(std::time::Duration::from_secs(20))
                    .unchecked(),
            )
            .unwrap();
        assert_eq!(result.code, Some(130), "{result:?}");
        assert_eq!(
            std::fs::read_to_string(fixture.path().join("completed-work")).unwrap(),
            "preserved content",
            "the first interrupt must let in-flight work finish"
        );
        let path = std::fs::read_to_string(fixture.path().join("run-path")).unwrap();
        let contents = std::fs::read_to_string(path).unwrap();
        let records = contents
            .lines()
            .filter_map(StoredRecord::from_line)
            .collect::<Vec<_>>();
        let finishes = records
            .iter()
            .filter_map(|stored| {
                if let Record::RunFinish {
                    outcome, exit_code, ..
                } = &stored.record
                {
                    Some((*outcome, *exit_code))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(finishes, [(RunOutcome::Interrupted, 130)], "{contents}");
        let run_id = records
            .iter()
            .find_map(|stored| {
                if let Record::RunStart { run_id, .. } = &stored.record {
                    Some(run_id)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(
            contents
                .matches(&format!("Run 'dotfiles log --id {run_id} -v' for details."))
                .count(),
            1,
            "force quit must retain a stable recovery command for its own healthy run"
        );
        for message in [CANCEL_MESSAGE, FORCE_QUIT_MESSAGE] {
            let count = contents
                .lines()
                .filter(|line| line.ends_with(message))
                .count();
            assert_eq!(count, 1, "{message}: {contents}");
        }
        assert!(
            !contents.contains(PROMPT),
            "non-interactive runs must not prompt"
        );
    }

    #[test]
    fn non_interactive_interrupts_never_prompt_even_with_terminals() {
        for stdin in [false, true] {
            for stderr in [false, true] {
                assert!(!can_prompt(true, stdin, stderr));
                assert_eq!(can_prompt(false, stdin, stderr), stdin && stderr);
            }
        }
    }

    #[test]
    fn first_interrupt_requests_cancellation() {
        let state = Escalation::default();

        assert_eq!(
            state.advance(),
            InterruptAction::Cancel,
            "the first interrupt should request cooperative cancellation"
        );
    }

    #[test]
    fn second_interrupt_asks_before_quitting() {
        let state = Escalation::default();
        state.advance();

        assert_eq!(
            state.advance(),
            InterruptAction::Confirm,
            "a repeated interrupt should escalate to a confirmation instead of repeating the warning"
        );
    }

    #[test]
    fn interrupt_during_confirmation_quits_without_asking_again() {
        let state = Escalation::default();
        state.advance();
        state.advance();

        assert_eq!(
            state.advance(),
            InterruptAction::ForceQuit,
            "interrupting an open confirmation should be taken as the answer"
        );
    }

    #[test]
    fn declining_makes_the_next_interrupt_ask_again() {
        let state = Escalation::default();
        state.advance();
        state.advance();
        assert!(state.confirmation_declined());

        assert_eq!(
            state.advance(),
            InterruptAction::Confirm,
            "declining should not leave the next interrupt quitting unprompted"
        );
    }

    #[test]
    fn declining_after_a_force_quit_stage_does_not_reopen_the_prompt() {
        let state = Escalation::default();
        state.advance();
        state.advance();
        assert_eq!(state.advance(), InterruptAction::ForceQuit);
        assert!(
            !state.confirmation_declined(),
            "a decline after force quit has already latched must report false"
        );

        assert_eq!(
            state.advance(),
            InterruptAction::Ignore,
            "subsequent interrupts while quitting must be ignored rather than re-entering force quit"
        );
    }

    #[test]
    fn claim_force_quit_is_idempotent_and_blocks_reentry() {
        let state = Escalation::default();
        state.advance();
        assert_eq!(state.advance(), InterruptAction::Confirm);
        assert!(state.claim_force_quit());
        assert!(!state.claim_force_quit());
        assert_eq!(state.advance(), InterruptAction::Ignore);
        assert!(!state.confirmation_declined());
    }

    #[test]
    fn eof_while_confirming_force_quit_ends_prompt_line_and_declines() {
        let mut eof_handled = false;
        let mut empty = std::io::Cursor::new(&b""[..]);
        assert!(!read_confirmation_answer(&mut empty, || {
            eof_handled = true;
        }));
        assert!(eof_handled, "EOF must terminate the open prompt line");

        let mut line_eof = false;
        let mut yes = std::io::Cursor::new(&b"y\n"[..]);
        assert!(read_confirmation_answer(&mut yes, || {
            line_eof = true;
        }));
        assert!(!line_eof, "normal input must not invoke EOF cleanup");
    }

    #[test]
    fn affirmative_answers_are_accepted_case_insensitively() {
        for answer in ["y\n", "Y\r\n", " yes ", "YES\n"] {
            assert!(
                is_affirmative(answer),
                "{answer:?} should confirm the force quit"
            );
        }
    }

    #[test]
    fn anything_else_declines() {
        for answer in ["", "\n", "n\n", "no", "yep", "1"] {
            assert!(
                !is_affirmative(answer),
                "{answer:?} should not confirm the force quit"
            );
        }
    }
}
