//! CLI startup wiring: argument parsing, logging setup, cancellation,
//! and command dispatch.
//!
//! Elevation is deliberately *not* handled here. Privilege is planned per task
//! during execution so a run stays unelevated unless a specific task needs
//! otherwise; see `app::commands::execution::prepare_elevation`.

use std::io::Write as _;
use std::process::ExitCode;

use crate::infra::{elevation, logging};

use super::{cli, commands, interrupt};
use crate::infra::logging::OutputExt as _;

/// Run the dotfiles CLI and return the process exit code.
///
/// This is the only supported public entry point for the library crate.  The
/// binary target delegates here so argument parsing, logging setup, graceful
/// cancellation, elevation handling, and command dispatch live in one place.
#[must_use = "return the CLI exit code from main"]
pub(crate) fn run() -> ExitCode {
    clap_complete::CompleteEnv::with_factory(super::completion::command)
        .var(super::completion::environment_variable())
        .complete();
    #[cfg(windows)]
    logging::enable_console_ansi();
    let args = cli::Cli::parse();
    let color = args.color.into_color_mode();

    // Meta commands run standalone and exit before the logging subsystem,
    // elevation, and task engine are initialised. Narrowing to `EngineCommand`
    // here keeps the engine dispatch in `run_engine` total.
    let command = match args.command {
        cli::Command::SystemFileHelper(opts) => {
            return standalone(
                crate::domains::system::resources::system_file::privileged_prepare(
                    &opts.target,
                    &opts.fragment,
                    &opts.fragment_hash,
                    &opts.merge,
                    &opts.stage,
                )
                .and_then(|result| {
                    writeln!(std::io::stdout().lock(), "{result}").map_err(Into::into)
                }),
                color,
            );
        }
        cli::Command::Completions(opts) => {
            return standalone(
                write_completions(opts.shell, &mut std::io::stdout().lock()),
                color,
            );
        }
        // Log viewing is read-only: do not initialize the tracing subscriber or
        // create a new log file just to display an existing log.
        cli::Command::Log(opts) => {
            return standalone(commands::log::run(&opts, opts.verbose, color), color);
        }
        cli::Command::List(opts) => {
            return standalone(commands::list::run(&opts, color), color);
        }
        cli::Command::Graph(opts) => {
            let listing = cli::ListOpts {
                graph: Some(opts.graph),
                all: false,
                options: opts.options,
            };
            return standalone(commands::list::run(&listing, color), color);
        }
        cli::Command::Explain(opts) => {
            return standalone(commands::explain::run(&opts, color), color);
        }
        cli::Command::Update(opts) => update_command(opts, color),
        cli::Command::Remove(opts) => {
            let (global, opts, verbose) = opts.into_engine_parts(color);
            cli::EngineCommand::Remove {
                global,
                opts,
                verbose,
            }
        }
        cli::Command::Check(opts) => {
            let (global, opts, verbose) = opts.into_engine_parts(color);
            cli::EngineCommand::Check {
                global,
                opts,
                verbose,
            }
        }
    };

    run_engine(&command, args.parent_run_id.as_deref())
}

fn update_command(opts: cli::UpdateCommandOpts, color: logging::ColorMode) -> cli::EngineCommand {
    let (global, opts, verbose) = opts.into_engine_parts(color);
    cli::EngineCommand::Update {
        global,
        opts,
        verbose,
    }
}

fn write_completions(
    shell: clap_complete::Shell,
    out: &mut dyn std::io::Write,
) -> anyhow::Result<()> {
    use anyhow::Context as _;

    let script = super::completion::registration(shell);
    out.write_all(script.as_bytes())
        .context("writing shell completions")?;
    out.flush().context("flushing shell completions")
}

fn standalone(result: anyhow::Result<()>, color: logging::ColorMode) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error)
            if error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io_error| io_error.kind() == std::io::ErrorKind::BrokenPipe)
                    || cause
                        .downcast_ref::<serde_json::Error>()
                        .is_some_and(|json_error| {
                            json_error.io_error_kind() == Some(std::io::ErrorKind::BrokenPipe)
                        })
            }) =>
        {
            ExitCode::SUCCESS
        }
        Err(error) => {
            let style = logging::stderr_style_for(color);
            drop(writeln!(
                std::io::stderr().lock(),
                "{} {error:#}",
                style.paint(logging::TextStyle::Red, "error")
            ));
            ExitCode::FAILURE
        }
    }
}

/// Initialise the runtime and dispatch a command through the task engine.
fn run_engine(command: &cli::EngineCommand, parent_run_id: Option<&str>) -> ExitCode {
    let global = command.global();
    let runtime = commands::RuntimePolicy::detect(global, command.verbose());
    if let Err(error) = commands::validate_elevated_child_command(command, &runtime) {
        return standalone(Err(error), global.color);
    }
    if runtime.elevation.elevated_child {
        elevation::mark_elevated_child();
    }
    let mut raw_log = logging::init(
        runtime.verbose,
        !runtime.global.no_symbols,
        command.name(),
        runtime.global.output_mode,
        runtime.global.color,
    );
    raw_log.set_dry_run(runtime.execution.dry_run);
    raw_log.start_run(parent_run_id.map(str::to_string));
    if let Err(error) = runtime.restore_output(&mut raw_log) {
        return finish_engine_run(&Err(error), false, &raw_log);
    }
    let log = std::sync::Arc::new(raw_log);

    // Defer cooperative Ctrl-C handler installation until interactive startup
    // prompts complete so a second Ctrl-C never spawns a confirmation thread
    // competing with startup prompts for stdin.
    let token = crate::engine::CancellationToken::new();
    let non_interactive = runtime.execution.non_interactive;
    let mut interrupts = commands::InterruptInstaller::new(|| {
        interrupt::install(&token, &log, non_interactive);
    });

    let progress = log.start_progress();
    let result = match command {
        cli::EngineCommand::Update { opts, .. } => {
            commands::update::run(&runtime, opts, &log, &token, &mut interrupts)
        }
        cli::EngineCommand::Remove { opts, .. } => {
            commands::remove::run(&runtime, opts, &log, &token, &mut interrupts)
        }
        cli::EngineCommand::Check { opts, .. } => {
            commands::check::run(&runtime, opts, &log, &token, &mut interrupts)
        }
    };

    drop(progress);
    if result.is_err() {
        log.separate_from_startup();
    }
    let exit_code = finish_engine_run(&result, token.is_cancelled(), &*log);
    elevation::wait_if_elevated(runtime.execution.non_interactive);
    exit_code
}

fn finish_engine_run(
    result: &anyhow::Result<()>,
    cancelled: bool,
    log: &dyn logging::Output,
) -> ExitCode {
    let code = match result {
        Err(error) if error.is::<commands::error::CommandInterrupted>() => 130_u8,
        Err(_) => 1,
        Ok(()) if cancelled => 130,
        Ok(()) => 0,
    };
    if let Err(error) = result {
        report_failure(error, log);
    }
    ExitCode::from(u8::try_from(log.finish_run(i32::from(code))).unwrap_or(1))
}

fn report_failure(error: &anyhow::Error, log: &dyn logging::Output) {
    if error.is::<commands::error::CommandInterrupted>() {
        return;
    }
    if error
        .downcast_ref::<commands::error::TaskFailures>()
        .is_none()
    {
        log.error(format!("{error:#}"));
    }
    recovery_hint(log);
}

pub(crate) fn recovery_hint(log: &dyn logging::Output) {
    if let Some(run) = log.run_log().filter(|run| run.is_healthy()) {
        log.recovery_hint(format!("dotfiles log --id {} -v", run.id()));
    }
}

#[cfg(test)]
mod tests {
    use crate::infra::logging::records::RunOutcome;
    use crate::infra::logging::{MsgKind, Output as _};

    use super::*;

    #[test]
    fn completions_preserve_generated_content() {
        let mut output = Vec::new();
        let result = write_completions(clap_complete::Shell::Zsh, &mut output);

        assert_eq!(
            standalone(result, logging::ColorMode::Auto),
            ExitCode::SUCCESS
        );
        assert_eq!(
            String::from_utf8(output).unwrap(),
            super::super::completion::registration(clap_complete::Shell::Zsh)
        );
    }

    #[test]
    fn completion_output_handles_broken_pipes_and_other_errors() {
        struct BrokenOutput {
            fail_write: bool,
            kind: std::io::ErrorKind,
        }

        impl std::io::Write for BrokenOutput {
            fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
                if self.fail_write {
                    Err(std::io::Error::from(self.kind))
                } else {
                    Ok(buffer.len())
                }
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::from(self.kind))
            }
        }

        for (kind, expected) in [
            (std::io::ErrorKind::BrokenPipe, ExitCode::SUCCESS),
            (std::io::ErrorKind::PermissionDenied, ExitCode::FAILURE),
        ] {
            for fail_write in [false, true] {
                let result = write_completions(
                    clap_complete::Shell::Zsh,
                    &mut BrokenOutput { fail_write, kind },
                );
                assert_eq!(
                    standalone(result, logging::ColorMode::Auto),
                    expected,
                    "{kind:?}, write={fail_write}"
                );
            }
        }
    }

    #[test]
    fn default_and_explicit_update_select_the_same_pipeline() {
        for args in [vec!["dotfiles"], vec!["dotfiles", "update"]] {
            let mut invocation = args.clone();
            invocation.extend(["--only", "apm", "--with-deps", "--dry-run", "--no-git-sync"]);
            let command = match cli::Cli::parse_from(invocation).command {
                cli::Command::Update(opts) => update_command(opts, logging::ColorMode::Auto),
                cli::Command::Remove(_)
                | cli::Command::Check(_)
                | cli::Command::List(_)
                | cli::Command::Graph(_)
                | cli::Command::Explain(_)
                | cli::Command::Log(_)
                | cli::Command::SystemFileHelper(_)
                | cli::Command::Completions(_) => panic!("expected update"),
            };
            assert_eq!(command.name(), "update");
            let cli::EngineCommand::Update { global, opts, .. } = command else {
                panic!("expected shared update pipeline");
            };
            assert!(global.dry_run, "{args:?}");
            assert!(global.no_repo_update, "{args:?}");
            assert_eq!(opts.filters.only, ["apm"], "{args:?}");
            assert!(opts.with_deps, "{args:?}");
        }
    }

    use crate::test_helpers::CapturingOutput;

    #[test]
    fn default_output_identity_uses_the_retained_log_for_child_linkage() {
        let tmp = tempfile::tempdir().unwrap();
        let logger = logging::Logger::new_in("update", tmp.path());
        let id = logger.run_log().unwrap().id();
        let log = CapturingOutput::with_logger(logger);
        assert_eq!(log.run_id(), Some(id));
        assert_eq!(CapturingOutput::default().run_id(), None);
    }

    #[test]
    fn aggregate_task_failure_only_prints_recovery_hint() {
        let tmp = tempfile::tempdir().unwrap();
        let logger = logging::Logger::new_in("update", tmp.path());
        let id = logger.run_log().unwrap().id();
        let log = CapturingOutput::with_logger(logger);
        let error = anyhow::Error::from(commands::error::TaskFailures::new(2));

        report_failure(&error, &log);

        assert!(
            log.messages_of(MsgKind::Error).is_empty(),
            "aggregate task failure should not repeat the failed task count"
        );
        assert_eq!(
            log.messages_of(MsgKind::RecoveryHint),
            [format!("Run 'dotfiles log --id {id} -v' for details.")],
            "log hint should use the dedicated always-visible recovery intent"
        );
    }

    #[test]
    fn unexpected_failure_still_prints_error_and_recovery_hint() {
        let tmp = tempfile::tempdir().unwrap();
        let logger = logging::Logger::new_in("update", tmp.path());
        let id = logger.run_log().unwrap().id();
        let log = CapturingOutput::with_logger(logger);
        let error = anyhow::anyhow!("configuration failed");

        report_failure(&error, &log);

        assert_eq!(
            log.messages_of(MsgKind::Error),
            ["configuration failed"],
            "unexpected command failures should remain visible as errors"
        );
        assert_eq!(
            log.messages_of(MsgKind::RecoveryHint),
            [format!("Run 'dotfiles log --id {id} -v' for details.")],
            "log hint should use the dedicated always-visible recovery intent"
        );
    }
    #[test]
    fn unavailable_log_never_offers_a_misleading_failure_hint() {
        let log = CapturingOutput::default();
        report_failure(&anyhow::anyhow!("configuration failed"), &log);
        assert!(log.messages_of(MsgKind::RecoveryHint).is_empty());
        assert_eq!(log.messages_of(MsgKind::Error), ["configuration failed"]);
    }

    #[test]
    fn an_unlogged_run_id_does_not_authorize_a_recovery_hint() {
        let log = logging::Logger::test();
        log.start_run(None);
        assert!(log.run_id().is_some());
        recovery_hint(&log);
        assert!(log.captured_lines().is_empty());
    }

    #[test]
    fn exit_code_and_persistent_run_outcome_agree() {
        use crate::infra::logging::records::{Record, StoredRecord};

        for (name, result, cancelled, outcome, code) in [
            ("success", Ok(()), false, RunOutcome::Succeeded, 0_u8),
            (
                "late cancellation",
                Ok(()),
                true,
                RunOutcome::Interrupted,
                130,
            ),
            (
                "typed interruption",
                Err(anyhow::Error::new(commands::error::CommandInterrupted)
                    .context("install did not complete")),
                false,
                RunOutcome::Interrupted,
                130,
            ),
            (
                "typed interruption with token",
                Err(commands::error::CommandInterrupted.into()),
                true,
                RunOutcome::Interrupted,
                130,
            ),
            (
                "task failure",
                Err(commands::error::TaskFailures::new(1).into()),
                false,
                RunOutcome::Failed,
                1,
            ),
            (
                "task failure with cancellation",
                Err(commands::error::TaskFailures::new(1).into()),
                true,
                RunOutcome::Failed,
                1,
            ),
            (
                "unexpected failure with cancellation",
                Err(anyhow::anyhow!("configuration failed")),
                true,
                RunOutcome::Failed,
                1,
            ),
        ] {
            let root = tempfile::tempdir_in(".").unwrap();
            let log = CapturingOutput::with_logger(logging::Logger::new_in("update", root.path()));
            let run = log.run_log().unwrap();
            run.start_run("update", None);

            let actual = finish_engine_run(&result, cancelled, &log);

            assert_eq!(actual, ExitCode::from(code), "{name}: process exit code");
            let contents = std::fs::read_to_string(run.path()).unwrap();
            let finishes = contents
                .lines()
                .filter_map(StoredRecord::from_line)
                .filter_map(|record| {
                    if let Record::RunFinish {
                        outcome: recorded_outcome,
                        exit_code,
                        ..
                    } = record.record
                    {
                        Some((recorded_outcome, exit_code))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(
                finishes,
                [(outcome, i32::from(code))],
                "{name}: persistent finish must match process exit"
            );
            if outcome == RunOutcome::Interrupted {
                assert!(
                    log.messages_of(MsgKind::Error).is_empty(),
                    "{name}: interruption is not a failure-shaped error"
                );
                assert!(
                    log.messages_of(MsgKind::RecoveryHint).is_empty(),
                    "{name}: interruption must not offer a failure-log hint"
                );
            }
        }
    }

    #[test]
    fn interruption_exit_does_not_require_a_persistent_log() {
        let log = CapturingOutput::default();

        let exit_code = finish_engine_run(
            &Err(commands::error::CommandInterrupted.into()),
            false,
            &log,
        );

        assert_eq!(exit_code, ExitCode::from(130));
        assert!(log.messages_of(MsgKind::Error).is_empty());
        assert!(log.messages_of(MsgKind::RecoveryHint).is_empty());
    }
}
