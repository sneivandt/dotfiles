//! Startup policy resolved once from arguments and injectable process capabilities.

use std::io::IsTerminal as _;
use std::sync::Arc;

use crate::app::cli::GlobalOpts;
use crate::engine::context::ExecutionPolicy;
use crate::infra::env::Env;

use super::reexec::{
    REEXEC_GUARD_VAR, SELF_UPDATE_HEADER_EMITTED_VAR, SELF_UPDATE_REEXEC_GUARD_VAR,
};

/// Application-layer elevation and terminal prompting policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ElevationPolicy {
    pub(crate) elevated_child: bool,
    pub(crate) stdout_terminal: bool,
}

impl Default for ElevationPolicy {
    fn default() -> Self {
        Self {
            elevated_child: false,
            stdout_terminal: true,
        }
    }
}

impl ElevationPolicy {
    /// Whether a consent dialog can be answered on the interactive desktop.
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "Windows UAC prompting policy")
    )]
    #[must_use]
    pub(crate) const fn can_prompt(self, execution: ExecutionPolicy) -> bool {
        !execution.is_ci && !execution.non_interactive && self.stdout_terminal
    }
}

/// Immutable startup decisions and the environment shared with task execution.
#[derive(Debug)]
pub(crate) struct RuntimePolicy<'a> {
    pub(crate) global: &'a GlobalOpts,
    pub(crate) env: Arc<dyn Env>,
    pub(crate) execution: ExecutionPolicy,
    pub(crate) elevation: ElevationPolicy,
    pub(crate) verbose: bool,
    pub(crate) reexec_guarded: bool,
    pub(crate) self_update_child: bool,
    pub(crate) self_update_header_emitted: bool,
}

impl<'a> RuntimePolicy<'a> {
    /// Capture process capabilities once at the command entry point.
    #[must_use]
    pub(crate) fn detect(global: &'a GlobalOpts, verbose: bool) -> Self {
        Self::new(
            global,
            verbose,
            crate::infra::env::system(),
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
        )
    }

    /// Resolve policy using injected environment and terminal capabilities.
    #[must_use]
    pub(crate) fn new(
        global: &'a GlobalOpts,
        verbose: bool,
        env: Arc<dyn Env>,
        stdin_terminal: bool,
        stdout_terminal: bool,
    ) -> Self {
        // CI uses presence. Restart markers require a value and are verified by the runner.
        let is_ci = env.var_os("CI").is_some();
        let reexec_guarded = env.is_set(REEXEC_GUARD_VAR);
        let elevated_child =
            global.elevated_child || env.is_set(crate::infra::elevation::ELEVATED_CHILD_VAR);
        let self_update_child = reexec_guarded && env.is_set(SELF_UPDATE_REEXEC_GUARD_VAR);
        let self_update_header_emitted =
            self_update_child && !elevated_child && env.is_set(SELF_UPDATE_HEADER_EMITTED_VAR);
        Self {
            global,
            execution: ExecutionPolicy {
                dry_run: global.dry_run,
                parallel: global.parallel,
                is_ci,
                require_complete: global.require_complete || is_ci,
                non_interactive: global.non_interactive
                    || is_ci
                    || !stdin_terminal
                    || global.output_mode == crate::infra::logging::OutputMode::Jsonl,
            },
            elevation: ElevationPolicy {
                elevated_child,
                stdout_terminal,
            },
            verbose,
            reexec_guarded,
            self_update_child,
            self_update_header_emitted,
            env,
        }
    }

    /// Whether an earlier process already emitted the console startup header.
    pub(super) const fn suppress_startup_header(&self) -> bool {
        self.self_update_header_emitted
    }

    /// Reload configuration only for changed checkouts owned by the unelevated command.
    pub(super) const fn reload_after_repository_update(&self, updated: bool) -> bool {
        updated && !self.elevation.elevated_child
    }

    /// Restore presentation state only for a guarded replacement process.
    pub(crate) fn restore_output(
        &self,
        log: &mut crate::infra::logging::Logger,
    ) -> anyhow::Result<()> {
        use super::reexec::{INVOCATION_START_VAR, STARTUP_TRANSITION_VAR};
        use anyhow::Context as _;

        if !self.reexec_guarded || self.elevation.elevated_child {
            return Ok(());
        }
        if self.self_update_header_emitted {
            log.mark_startup_transition_emitted();
        } else if let Some(notice) = self.env.var_os(STARTUP_TRANSITION_VAR) {
            log.queue_startup_transition(
                notice
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("restart transition is not valid Unicode"))?,
            );
        }
        if let Some(timestamp) = self.env.var_os(INVOCATION_START_VAR) {
            let micros = timestamp
                .to_str()
                .context("restart invocation time is not valid Unicode")?
                .parse::<u64>()
                .context("invalid restart invocation time")?;
            let started = std::time::UNIX_EPOCH
                .checked_add(std::time::Duration::from_micros(micros))
                .context("restart invocation time is out of range")?;
            log.set_invocation_start(started)
                .context("restart invocation time is in the future")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::env::MapEnv;

    #[test]
    fn restart_presentation_requires_a_guard_and_preserves_the_invocation_clock() {
        use super::super::reexec::{INVOCATION_START_VAR, STARTUP_TRANSITION_VAR};
        use crate::infra::logging::{Logger, OutputExt as _};
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        let started = SystemTime::now() - Duration::from_secs(60);
        let micros = started
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_micros()
            .to_string();
        for (guarded, elevated) in [(false, false), (true, false), (true, true)] {
            let global =
                super::super::tests::global(if elevated { &["--elevated-child"] } else { &[] });
            let env = MapEnv::new()
                .with(INVOCATION_START_VAR, &micros)
                .with(STARTUP_TRANSITION_VAR, "CLI upgraded · old → new")
                .with(REEXEC_GUARD_VAR, if guarded { "1" } else { "" });
            let runtime = RuntimePolicy::new(&global, false, env.into_handle(), false, false);
            let mut log = Logger::test();
            let original = log.invocation_start();
            runtime.restore_output(&mut log).unwrap();
            log.startup("Update · fixture");
            let restored = guarded && !elevated;
            assert_eq!(
                log.invocation_start(),
                if restored {
                    UNIX_EPOCH + Duration::from_micros(micros.parse().unwrap())
                } else {
                    original
                }
            );
            assert_eq!(
                log.captured_lines()
                    .iter()
                    .filter(|line| line.contains("CLI upgraded"))
                    .count(),
                usize::from(restored)
            );
        }
    }

    #[test]
    fn self_update_header_handoff_restores_transition_spacing_and_suppresses_duplicate_header() {
        use super::super::reexec::{
            SELF_UPDATE_HEADER_EMITTED_VAR, SELF_UPDATE_REEXEC_GUARD_VAR, STARTUP_TRANSITION_VAR,
        };
        use crate::infra::logging::{Logger, OutputExt as _};

        let global = super::super::tests::global(&[]);
        let env = MapEnv::new()
            .with(REEXEC_GUARD_VAR, "1")
            .with(SELF_UPDATE_REEXEC_GUARD_VAR, "1")
            .with(SELF_UPDATE_HEADER_EMITTED_VAR, "1")
            .with(STARTUP_TRANSITION_VAR, "stale notice");
        let runtime = RuntimePolicy::new(&global, false, env.clone().into_handle(), false, false);
        assert!(runtime.self_update_header_emitted);
        assert!(runtime.suppress_startup_header());

        let mut log = Logger::test();
        runtime.restore_output(&mut log).unwrap();
        assert!(log.startup_transition().is_none());
        log.transition("Repository synced · reloading configuration");
        let output: String = log
            .captured_output()
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(output, "Repository synced · reloading configuration\n");

        let elevated_global = super::super::tests::global(&["--elevated-child"]);
        let elevated = RuntimePolicy::new(&elevated_global, false, env.into_handle(), false, false);
        assert!(!elevated.self_update_header_emitted);
        assert!(!elevated.suppress_startup_header());

        for partial_env in [
            MapEnv::new().with(SELF_UPDATE_HEADER_EMITTED_VAR, "1"),
            MapEnv::new()
                .with(REEXEC_GUARD_VAR, "1")
                .with(SELF_UPDATE_REEXEC_GUARD_VAR, "1"),
        ] {
            let partial =
                RuntimePolicy::new(&global, false, partial_env.into_handle(), false, false);
            assert!(!partial.self_update_header_emitted);
            assert!(!partial.suppress_startup_header());
        }
    }

    #[test]
    fn malformed_restart_clock_is_reported_instead_of_resetting_the_duration() {
        for timestamp in ["not-a-time".to_owned(), u64::MAX.to_string()] {
            let global = super::super::tests::global(&[]);
            let env = MapEnv::new()
                .with(REEXEC_GUARD_VAR, "1")
                .with(super::super::reexec::INVOCATION_START_VAR, timestamp);
            let runtime = RuntimePolicy::new(&global, false, env.into_handle(), false, false);
            let error = runtime
                .restore_output(&mut crate::infra::logging::Logger::test())
                .unwrap_err();
            assert!(
                format!("{error:#}").contains("restart invocation time"),
                "{error:#}"
            );
        }
    }

    #[test]
    fn structured_output_disables_prompts_with_terminal_input() {
        let global = super::super::tests::global(&["--format", "jsonl"]);
        let runtime = RuntimePolicy::new(&global, false, MapEnv::new().into_handle(), true, true);
        assert!(runtime.execution.non_interactive);
        assert!(!runtime.elevation.can_prompt(runtime.execution));
    }

    #[test]
    fn elevation_policy_default_and_can_prompt_track_interactive_flags() {
        let default = ElevationPolicy::default();
        assert!(!default.elevated_child);
        assert!(default.stdout_terminal);

        for (is_ci, non_interactive, stdout_terminal) in [
            (false, false, true),
            (false, false, false),
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            let execution = ExecutionPolicy {
                dry_run: false,
                parallel: true,
                is_ci,
                require_complete: is_ci,
                non_interactive,
            };
            let elevation = ElevationPolicy {
                elevated_child: false,
                stdout_terminal,
            };
            assert_eq!(
                elevation.can_prompt(execution),
                !is_ci && !non_interactive && stdout_terminal,
                "is_ci={is_ci}, non_interactive={non_interactive}, stdout_terminal={stdout_terminal}"
            );
        }
    }

    #[test]
    fn ci_and_terminal_policy_is_shared_with_the_context() {
        use crate::engine::Context;
        use crate::infra::platform::{Os, Platform};

        for (ci_value, is_ci) in [(None, false), (Some(""), true), (Some("false"), true)] {
            for (flags, strict, non_interactive) in [
                (vec![], false, false),
                (vec!["--fail-on-skip"], true, false),
                (vec!["--non-interactive"], false, true),
                (vec!["--fail-on-skip", "--non-interactive"], true, true),
            ] {
                let global = super::super::tests::global(&flags);
                for (stdin, stdout) in [(true, true), (true, false), (false, true), (false, false)]
                {
                    let env = MapEnv::new().with("HOME", "/fixture-home");
                    let env = if let Some(value) = ci_value {
                        env.with("CI", value)
                    } else {
                        env
                    };
                    let runtime =
                        RuntimePolicy::new(&global, false, env.into_handle(), stdin, stdout);
                    let ctx = Context::new_with_policy(
                        "/fixture-repo".into(),
                        None,
                        Platform::new(Os::Linux, false),
                        Arc::new(crate::infra::logging::Logger::test()),
                        Arc::new(crate::infra::exec::ProcessExecutor::system()),
                        Arc::clone(&runtime.env),
                        runtime.execution,
                        crate::engine::CancellationToken::new(),
                    )
                    .unwrap();
                    assert!(ctx.parallel(), "parallel execution remains the default");
                    assert!(!ctx.with_parallel(false).parallel(), "sequential override");
                    assert_eq!(ctx.is_ci(), is_ci, "{ci_value:?} {flags:?}");
                    assert_eq!(
                        ctx.require_complete(),
                        strict || is_ci,
                        "{ci_value:?} {flags:?}"
                    );
                    assert_eq!(
                        ctx.non_interactive(),
                        non_interactive || is_ci || !stdin,
                        "{ci_value:?} {flags:?}"
                    );
                    assert_eq!(
                        runtime.elevation.can_prompt(*ctx.execution_policy()),
                        !non_interactive && !is_ci && stdin && stdout,
                        "{ci_value:?} {flags:?} {stdin}/{stdout}",
                    );
                }
            }
        }
    }

    #[test]
    fn elevated_marker_requires_a_value_but_cli_marker_always_wins() {
        for flag in [false, true] {
            let global =
                super::super::tests::global(if flag { &["--elevated-child"] } else { &[] });
            for (value, marked) in [(None, false), (Some(""), false), (Some("0"), true)] {
                let env = value.map_or_else(MapEnv::new, |value| {
                    MapEnv::new().with(crate::infra::elevation::ELEVATED_CHILD_VAR, value)
                });
                let runtime = RuntimePolicy::new(&global, false, env.into_handle(), true, true);
                assert_eq!(runtime.elevation.elevated_child, flag || marked);
                for updated in [false, true] {
                    assert_eq!(
                        runtime.reload_after_repository_update(updated),
                        updated && !flag && !marked,
                        "updated={updated}, flag={flag}, marker={value:?}"
                    );
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_ci_value_counts_as_present() {
        use std::os::unix::ffi::OsStringExt as _;
        let global = super::super::tests::global(&[]);
        let env = MapEnv::new().with("CI", std::ffi::OsString::from_vec(vec![0xff]));
        let runtime = RuntimePolicy::new(&global, false, env.into_handle(), true, true);
        assert!(runtime.execution.is_ci);
        assert!(runtime.execution.require_complete);
        assert!(runtime.execution.non_interactive);
    }
}
