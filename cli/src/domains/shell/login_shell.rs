//! Task: configure the login shell.

use anyhow::Result;

use crate::domains::shell::resources::shell::{DefaultShellResource, FALLBACK_ZSH, SYSTEM_ZSH};
use crate::engine::{
    Context, ProcessOpts, Requirement, RequirementState, Task, TaskMeta, TaskResult,
    process_requirement, run_resource_task,
};

/// Configure the default shell to zsh.
#[derive(Debug)]
pub(crate) struct ConfigureShell;

const NAME: &str = "Login shell";

impl ConfigureShell {
    /// Whether this task can run on `platform` in the current CI state.
    pub(crate) const fn is_applicable(
        platform: crate::infra::platform::Platform,
        is_ci: bool,
    ) -> bool {
        platform.is_linux() && !is_ci
    }
}

impl Task for ConfigureShell {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("login-shell")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        Self::is_applicable(ctx.platform(), ctx.is_ci())
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        process_requirement(
            ctx,
            &Requirement::new("login-shell", |req_ctx, _| {
                if req_ctx.executor().which(SYSTEM_ZSH) || req_ctx.executor().which(FALLBACK_ZSH) {
                    Ok(RequirementState::Satisfied(()))
                } else {
                    Ok(RequirementState::unsatisfied(
                        "system zsh not found at /usr/bin/zsh or /bin/zsh",
                    ))
                }
            }),
            |()| {
                run_resource_task(
                    ctx,
                    vec![
                        DefaultShellResource::new(
                            "zsh".to_string(),
                            ctx.executor_arc(),
                            std::sync::Arc::clone(ctx.env()),
                        )
                        .with_interaction(!ctx.non_interactive()),
                    ],
                    &ProcessOpts::strict("configure"),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Task;
    use crate::infra::platform::Os;
    use crate::test_helpers::{
        ContextBuilder, make_linux_context, make_platform_context_with_which,
    };
    use std::path::PathBuf;

    #[test]
    fn should_run_false_on_windows() {
        let ctx =
            make_platform_context_with_which(PathBuf::from("/tmp"), None, Os::Windows, false, true);
        assert!(!ConfigureShell.should_run(&ctx));
    }

    #[test]
    fn run_reports_missing_zsh_as_unmet_work() {
        let ctx = make_linux_context(PathBuf::from("/tmp"), None); // which() returns false
        assert!(ConfigureShell.should_run(&ctx));
        assert!(matches!(
            ConfigureShell.run(&ctx).unwrap(),
            TaskResult::Unmet { reason } if reason == "system zsh not found at /usr/bin/zsh or /bin/zsh"
        ));
    }

    #[test]
    fn run_accepts_fallback_bin_zsh_when_usr_bin_zsh_is_missing() {
        use crate::infra::env::MapEnv;
        use crate::infra::exec::{ExecResult, MockExecutor};
        use crate::infra::platform::Platform;
        use std::sync::Arc;

        let mut executor = MockExecutor::new();
        executor
            .expect_which()
            .withf(|program| program == SYSTEM_ZSH)
            .return_const(false);
        executor
            .expect_which()
            .withf(|program| program == FALLBACK_ZSH)
            .return_const(true);
        executor
            .expect_execute()
            .once()
            .withf(|spec| {
                spec.program() == "getent"
                    && spec.arguments() == ["passwd", "test-user"]
                    && !spec.is_checked()
            })
            .returning(|_| {
                Ok(ExecResult::success(
                    "test-user:x:1000:1000::/home/test-user:/bin/zsh",
                ))
            });

        let ctx = crate::test_helpers::make_context(
            PathBuf::from("/tmp"),
            None,
            Platform::new(Os::Linux, false),
            Arc::new(executor),
        )
        .with_env(MapEnv::new().with("USER", "test-user").into_handle());

        assert!(matches!(
            ConfigureShell.run(&ctx).unwrap(),
            TaskResult::Batch(stats) if stats.already_ok_count() == 1
        ));
    }

    #[test]
    fn execution_checks_shell_availability_after_assessment() {
        use crate::infra::env::MapEnv;
        use crate::infra::exec::{ExecResult, MockExecutor};
        use crate::infra::platform::Platform;
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        let ready = Arc::new(AtomicBool::new(false));
        let readiness = Arc::clone(&ready);
        let mut executor = MockExecutor::new();
        executor
            .expect_which()
            .once()
            .withf(|program| program == SYSTEM_ZSH)
            .returning(move |_| {
                assert!(
                    readiness.load(Ordering::SeqCst),
                    "readiness is checked during execution"
                );
                true
            });
        executor
            .expect_which()
            .once()
            .withf(|program| program == SYSTEM_ZSH)
            .return_const(true);
        executor
            .expect_execute()
            .once()
            .withf(|spec| {
                spec.program() == "getent"
                    && spec.arguments() == ["passwd", "test-user"]
                    && !spec.is_checked()
            })
            .returning(|_| {
                Ok(ExecResult::success(
                    "test-user:x:1000:1000::/home/test-user:/usr/bin/zsh",
                ))
            });

        let ctx = crate::test_helpers::make_context(
            PathBuf::from("/tmp"),
            None,
            Platform::new(Os::Linux, false),
            Arc::new(executor),
        )
        .with_env(MapEnv::new().with("USER", "test-user").into_handle());

        let task = crate::engine::RegisteredTask::new(ConfigureShell);
        let assessment = task.assess(&ctx, &mut crate::engine::AssessmentInputs::new(&|_| false));
        assert!(assessment.is_applicable());
        ready.store(true, Ordering::SeqCst);
        let result = crate::engine::task::execute_assessed(&task, &assessment, &ctx);
        assert_eq!(result.status, crate::infra::logging::TaskStatus::Ok);
    }

    #[test]
    fn should_run_false_when_ci() {
        // Use ContextBuilder.ci(true) — no env var mutation required.
        let ctx = ContextBuilder::new(PathBuf::from("/tmp"))
            .overlay(None)
            .os(Os::Linux)
            .which(true)
            .ci(true)
            .build();
        assert!(
            !ConfigureShell.should_run(&ctx),
            "should not configure shell in CI"
        );
    }

    #[test]
    fn should_run_true_on_linux_with_zsh_outside_ci() {
        let ctx = ContextBuilder::new(PathBuf::from("/tmp"))
            .overlay(None)
            .os(Os::Linux)
            .which(true)
            .ci(false)
            .build();
        assert!(
            ConfigureShell.should_run(&ctx),
            "should configure shell on Linux when zsh is available and not in CI"
        );
    }
}
