//! Cross-platform child process-tree termination.

use std::io;
use std::process::{ChildStderr, ChildStdout, Command};
use std::time::{Duration, Instant};

use super::POLL_INTERVAL;

pub(super) const TERMINATION_GRACE: Duration = Duration::from_secs(2);

#[cfg(unix)]
pub(super) use std::process::Child;
#[cfg(windows)]
pub(super) type Child = Box<dyn process_wrap::std::ChildWrapper>;

pub(super) fn spawn(command: Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        let mut command = command;
        command.spawn()
    }
    #[cfg(windows)]
    {
        use process_wrap::std::{CommandWrap, JobObject};

        // Assign the suspended leader before it can spawn descendants, so the
        // job still owns their pipes and processes after the leader exits.
        let mut wrapped = CommandWrap::from(command);
        wrapped.wrap(JobObject).spawn()
    }
}

#[cfg(unix)]
pub(super) const fn take_stdout(child: &mut Child) -> Option<ChildStdout> {
    child.stdout.take()
}

#[cfg(windows)]
pub(super) fn take_stdout_windows(child: &mut Child) -> Option<ChildStdout> {
    child.stdout().take()
}

#[cfg(windows)]
pub(super) use take_stdout_windows as take_stdout;

#[cfg(unix)]
pub(super) const fn take_stderr(child: &mut Child) -> Option<ChildStderr> {
    child.stderr.take()
}

#[cfg(windows)]
pub(super) fn take_stderr_windows(child: &mut Child) -> Option<ChildStderr> {
    child.stderr().take()
}

#[cfg(windows)]
pub(super) use take_stderr_windows as take_stderr;

#[cfg(unix)]
pub(super) fn terminate_child(child: &Child) {
    terminate_process_tree(child);
}

#[cfg(windows)]
pub(super) fn terminate_child_windows(child: &mut Child) {
    if let Err(err) = child.start_kill() {
        tracing::debug!(target: "dotfiles::exec", "failed to terminate child job: {err}");
    }
}

#[cfg(windows)]
pub(super) use terminate_child_windows as terminate_child;

#[cfg(unix)]
pub(super) fn wait_after_terminate(child: &mut Child) {
    wait_after_terminate_with_grace(child, TERMINATION_GRACE);
}

#[cfg(unix)]
pub(super) fn wait_after_terminate_with_grace(child: &mut Child, grace: Duration) {
    let started = Instant::now();
    loop {
        match child_exited_without_reaping(child) {
            Ok(true) => break,
            Ok(false) if started.elapsed() >= grace => break,
            Ok(false) => std::thread::sleep(POLL_INTERVAL),
            Err(err) => {
                tracing::debug!(target: "dotfiles::exec", "failed waiting after terminate: {err}");
                break;
            }
        }
    }

    // The leader has not been reaped, so its PID still identifies the original
    // process group and cannot be reused before this final escalation.
    force_kill_child(child);
    if let Err(err) = child.wait() {
        tracing::debug!(target: "dotfiles::exec", "failed waiting after force kill: {err}");
    }
}

#[cfg(any(windows, test))]
fn wait_after_terminate_with<S, E: std::fmt::Display>(
    mut try_wait: impl FnMut() -> Result<Option<S>, E>,
    mut elapsed: impl FnMut() -> Duration,
    mut sleep: impl FnMut(Duration),
    force_kill: impl FnOnce(),
    wait: impl FnOnce() -> Result<S, E>,
) {
    loop {
        match try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if elapsed() >= TERMINATION_GRACE => break,
            Ok(None) => sleep(POLL_INTERVAL),
            Err(err) => {
                tracing::debug!(target: "dotfiles::exec", "failed waiting after terminate: {err}");
                return;
            }
        }
    }
    force_kill();
    if let Err(err) = wait() {
        tracing::debug!(target: "dotfiles::exec", "failed waiting after force kill: {err}");
    }
}

#[cfg(windows)]
pub(super) fn wait_after_terminate_windows(child: &mut Child) {
    let started = Instant::now();
    let child_cell = std::cell::RefCell::new(child);
    wait_after_terminate_with(
        || child_cell.borrow_mut().try_wait(),
        || started.elapsed(),
        std::thread::sleep,
        || force_kill_child(*child_cell.borrow_mut()),
        || child_cell.borrow_mut().wait(),
    );
}

#[cfg(windows)]
pub(super) use wait_after_terminate_windows as wait_after_terminate;

#[cfg(any(
    target_os = "android",
    target_os = "freebsd",
    target_os = "haiku",
    target_os = "linux"
))]
pub(super) fn child_exited_without_reaping(child: &Child) -> rustix::io::Result<bool> {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

    let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) else {
        return Ok(false);
    };
    let status = waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED
            .union(WaitIdOptions::NOHANG)
            .union(WaitIdOptions::NOWAIT),
    )?;
    // EXITED requests only terminal child states, including signal termination.
    Ok(status.is_some())
}

#[cfg(all(
    unix,
    not(any(
        target_os = "android",
        target_os = "freebsd",
        target_os = "haiku",
        target_os = "linux"
    ))
))]
fn child_exited_without_reaping_fallback(_child: &Child) -> rustix::io::Result<bool> {
    Ok(false)
}

#[cfg(all(
    unix,
    not(any(
        target_os = "android",
        target_os = "freebsd",
        target_os = "haiku",
        target_os = "linux"
    ))
))]
use child_exited_without_reaping_fallback as child_exited_without_reaping;

#[cfg(unix)]
fn terminate_process_tree(child: &Child) {
    signal_process_group(child, rustix::process::Signal::TERM);
}

#[cfg(unix)]
fn force_kill_child(child: &mut Child) {
    signal_process_group(child, rustix::process::Signal::KILL);
    if let Err(err) = child.kill() {
        tracing::debug!(target: "dotfiles::exec", "failed to force-kill child: {err}");
    }
}

#[cfg(windows)]
fn force_kill_child_windows(child: &mut Child) {
    terminate_child(child);
}

#[cfg(windows)]
use force_kill_child_windows as force_kill_child;

#[cfg(unix)]
fn signal_process_group(child: &Child, signal: rustix::process::Signal) {
    let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return;
    };
    if let Err(err) = rustix::process::kill_process_group(pid, signal) {
        tracing::debug!(
            target: "dotfiles::exec",
            "failed to signal process group {}: {err}",
            pid.as_raw_nonzero()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_after_terminate_with_exits_early_polls_and_escalates_at_grace_limit() {
        // Exits immediately without sleeping or force-killing.
        wait_after_terminate_with(
            || Ok::<Option<()>, &str>(Some(())),
            || Duration::ZERO,
            |_| panic!("already-exited child must not sleep"),
            || panic!("already-exited child must not be force-killed"),
            || panic!("already-exited child must not call wait"),
        );

        // Exits after one poll before grace period expires.
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        wait_after_terminate_with(
            || {
                polls += 1;
                Ok::<Option<()>, &str>((polls >= 2).then_some(()))
            },
            || Duration::ZERO,
            |d| sleeps.push(d),
            || panic!("child exiting within grace must not be force-killed"),
            || panic!("child exiting within grace must not call wait"),
        );
        assert_eq!(polls, 2);
        assert_eq!(sleeps, vec![POLL_INTERVAL]);

        // try_wait error returns without force-killing or waiting.
        wait_after_terminate_with(
            || Err::<Option<()>, _>("wait error"),
            || Duration::ZERO,
            |_| panic!("try_wait error must not sleep"),
            || panic!("try_wait error must not force-kill"),
            || panic!("try_wait error must not call wait"),
        );

        // Reaching exact TERMINATION_GRACE escalates to force-kill and waits.
        let events = std::cell::RefCell::new(Vec::new());
        let mut tick = 0usize;
        let mut escalated_sleeps = Vec::new();
        wait_after_terminate_with(
            || Ok::<Option<()>, &str>(None),
            || {
                tick += 1;
                match tick {
                    1 => TERMINATION_GRACE
                        .checked_sub(Duration::from_millis(1))
                        .unwrap(),
                    2 => TERMINATION_GRACE,
                    _ => TERMINATION_GRACE + Duration::from_millis(1),
                }
            },
            |d| {
                assert!(
                    escalated_sleeps.len() < 3,
                    "grace loop must terminate without infinite sleep"
                );
                escalated_sleeps.push(d);
            },
            || events.borrow_mut().push("kill"),
            || {
                events.borrow_mut().push("wait");
                Ok(())
            },
        );
        assert_eq!(escalated_sleeps, vec![POLL_INTERVAL]);
        assert_eq!(*events.borrow(), vec!["kill", "wait"]);

        // Exceeding TERMINATION_GRACE also escalates immediately without sleeping.
        let over_events = std::cell::RefCell::new(Vec::new());
        wait_after_terminate_with(
            || Ok::<Option<()>, &str>(None),
            || TERMINATION_GRACE + Duration::from_millis(1),
            |_| panic!("exceeded grace period must not sleep"),
            || over_events.borrow_mut().push("kill"),
            || {
                over_events.borrow_mut().push("wait");
                Ok(())
            },
        );
        assert_eq!(*over_events.borrow(), vec!["kill", "wait"]);
    }
}
