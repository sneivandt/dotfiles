//! Task: configure global git settings.

use anyhow::Result;
use std::path::PathBuf;

use crate::domains::git::config::git_config::{GitSetting, target_key};
use crate::domains::git::resources::git_config::{
    GitConfigPlan, GitConfigResource, config_access_claim,
};
use crate::engine::{
    AccessClaim, Context, Operation, OperationState, Resource, Task, TaskMeta, TaskResult,
    TaskStats, process_operation,
};
use crate::infra::ConfigHandle;

/// Configure global git settings.
#[derive(Debug)]
pub struct ConfigureGit {
    config: ConfigHandle<Vec<GitSetting>>,
    config_path: Option<PathBuf>,
}

const NAME: &str = "Git config";

impl ConfigureGit {
    /// Create the task with a handle to its configuration slice.
    #[must_use]
    pub const fn new(config: ConfigHandle<Vec<GitSetting>>) -> Self {
        Self {
            config,
            config_path: None,
        }
    }

    /// Create the task with all settings scoped to one explicit config file.
    #[must_use]
    pub const fn with_config_path(
        config: ConfigHandle<Vec<GitSetting>>,
        config_path: PathBuf,
    ) -> Self {
        Self {
            config,
            config_path: Some(config_path),
        }
    }
}

impl Task for ConfigureGit {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("git")
    }

    fn access_claims(&self, _ctx: &Context) -> Vec<AccessClaim> {
        vec![config_access_claim()]
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let settings = self.config.get();
        let global_override = ctx.env().var_os("GIT_CONFIG_GLOBAL");
        if settings.is_empty() && (self.config_path.is_some() || global_override.is_some()) {
            return Ok(TaskResult::NotApplicable("no Git settings".into()));
        }
        let config_path = self.config_path.clone().map_or_else(
            || {
                if let Some(path) = global_override {
                    anyhow::ensure!(!path.is_empty(), "GIT_CONFIG_GLOBAL is empty");
                    return Ok(std::path::absolute(path)?);
                }
                Ok(ctx.home().join(".gitconfig"))
            },
            Ok,
        )?;
        let settings: Vec<_> = settings
            .iter()
            .map(|setting| GitConfigResource::new(setting.key.clone(), setting.value.clone()))
            .collect();
        let operation = ConfigureGitFile {
            path: config_path,
            settings,
        };
        let result = process_operation(ctx, &operation)?;
        if matches!(result, TaskResult::Ok) {
            return operation.report(ctx, &[], false, ctx.dry_run());
        }
        Ok(result)
    }
}

struct ConfigureGitFile {
    path: PathBuf,
    settings: Vec<GitConfigResource>,
}

impl ConfigureGitFile {
    fn unique_settings(&self) -> Vec<&GitConfigResource> {
        let mut seen = std::collections::HashSet::new();
        self.settings
            .iter()
            .filter(|setting| seen.insert(target_key(&setting.key)))
            .collect()
    }

    fn report(
        &self,
        ctx: &Context,
        changed: &[GitConfigResource],
        creates_file: bool,
        dry_run: bool,
    ) -> Result<TaskResult> {
        if creates_file && changed.is_empty() {
            let subject = self.path.display().to_string();
            ctx.log()
                .action("create", &subject, dry_run, &format!("create {subject}"));
            return Ok(TaskStats::from_counts(1, 0, 0, 0).finish());
        }
        for setting in changed {
            let subject = setting.description();
            ctx.log().action(
                "configure",
                &subject,
                dry_run,
                &format!("configure {subject}"),
            );
        }
        let total = self.unique_settings().len();
        Ok(TaskStats::from_counts(
            u32::try_from(changed.len())?,
            u32::try_from(total.saturating_sub(changed.len()))?,
            0,
            0,
        )
        .finish())
    }
}

impl Operation for ConfigureGitFile {
    type Plan = GitConfigPlan;

    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>> {
        let plan = GitConfigPlan::inspect(&self.path, &self.settings)?;
        let changed_keys: std::collections::HashSet<_> = plan
            .changed()
            .iter()
            .map(|changed| target_key(&changed.key))
            .collect();
        for setting in self.unique_settings() {
            if !changed_keys.contains(&target_key(&setting.key)) {
                ctx.debug_fmt(|| format!("ok {}", setting.description()));
            }
        }
        if plan.has_changes() {
            Ok(OperationState::needs_run(plan))
        } else {
            Ok(OperationState::Complete)
        }
    }

    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        self.report(ctx, plan.changed(), plan.creates_file(), true)
    }

    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        plan.apply(&self.path)?;
        self.report(ctx, plan.changed(), plan.creates_file(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configure_git_declares_access_claim_and_logs_only_unchanged_settings_as_ok() {
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("gitconfig");
        std::fs::write(&config_path, "[core]\n autocrlf = false\n").unwrap();

        let log = Arc::new(crate::test_helpers::CapturingOutput::default());
        let log_clone = Arc::clone(&log);
        let log_handle: Arc<dyn crate::infra::logging::Log> = log_clone;
        let ctx = Context::from_raw(
            dir.path().to_path_buf(),
            None,
            crate::infra::platform::Platform::new(crate::infra::platform::Os::Linux, false),
            log_handle,
            Arc::new(crate::infra::exec::MockExecutor::new()),
            dir.path().to_path_buf(),
            crate::engine::ContextOpts::default(),
        );
        let task = ConfigureGit::new(ConfigHandle::new(vec![]));
        assert_eq!(task.access_claims(&ctx), vec![config_access_claim()]);

        let op = ConfigureGitFile {
            path: config_path,
            settings: vec![
                GitConfigResource::new("core.autocrlf".into(), "false".into()),
                GitConfigResource::new("user.name".into(), "Alice".into()),
            ],
        };
        let state = op.current_state(&ctx).unwrap();
        assert!(matches!(state, OperationState::NeedsRun { .. }));
        let debug = log.messages_of(crate::infra::logging::MsgKind::Debug);
        assert!(
            debug.iter().any(|m| m.contains("ok core.autocrlf = false")),
            "already-correct setting should log ok: {debug:?}"
        );
        assert!(
            !debug.iter().any(|m| m.contains("ok user.name = Alice")),
            "changed setting must not log ok: {debug:?}"
        );

        // ConfigureGitFile::report must subtract changed from total (3 - 1 == 2, != 4, != 3).
        let stats_op = ConfigureGitFile {
            path: dir.path().join("gitconfig-stats"),
            settings: vec![
                GitConfigResource::new("a.b".into(), "1".into()),
                GitConfigResource::new("c.d".into(), "2".into()),
                GitConfigResource::new("e.f".into(), "3".into()),
            ],
        };
        let reported = stats_op
            .report(&ctx, &stats_op.settings[..1], false, false)
            .unwrap();
        let report_stats = crate::test_helpers::task_batch(&reported);
        assert_eq!(report_stats.changed_count(), 1);
        assert_eq!(report_stats.already_ok_count(), 2);
    }

    #[test]
    fn duplicate_and_differently_cased_keys_report_exact_counts_and_no_false_ok_logs() {
        use std::sync::Arc;
        let dir = tempfile::tempdir_in(".").unwrap();
        let config_path = dir.path().join("gitconfig");
        std::fs::write(&config_path, "").unwrap();

        let log = Arc::new(crate::test_helpers::CapturingOutput::default());
        let log_handle: Arc<dyn crate::infra::logging::Log> =
            Arc::<crate::test_helpers::CapturingOutput>::clone(&log);
        let ctx = Context::from_raw(
            dir.path().to_path_buf(),
            None,
            crate::infra::platform::Platform::new(crate::infra::platform::Os::Linux, false),
            log_handle,
            Arc::new(crate::infra::exec::MockExecutor::new()),
            dir.path().to_path_buf(),
            crate::engine::ContextOpts::default(),
        );

        let task = ConfigureGit::with_config_path(
            ConfigHandle::new(vec![
                GitSetting {
                    key: "core.editor".into(),
                    value: "vim".into(),
                    origin: None,
                },
                GitSetting {
                    key: "CORE.EDITOR".into(),
                    value: "vim".into(),
                    origin: None,
                },
            ]),
            config_path,
        );
        let result = task.run(&ctx).unwrap();
        let stats = crate::test_helpers::task_batch(&result);
        assert_eq!(stats.changed_count(), 1);
        assert_eq!(stats.already_ok_count(), 0);
        let debug = log.messages_of(crate::infra::logging::MsgKind::Debug);
        assert!(
            !debug.iter().any(|m| m.contains("ok ")),
            "unapplied duplicate key must not log ok: {debug:?}"
        );

        let repeated = task.run(&ctx).unwrap();
        let repeated_stats = crate::test_helpers::task_batch(&repeated);
        assert_eq!(repeated_stats.changed_count(), 0);
        assert_eq!(repeated_stats.already_ok_count(), 1);
    }

    #[test]
    fn configure_git_previews_creates_and_preserves_an_empty_default_config() {
        use std::sync::Arc;

        use crate::infra::env::MapEnv;
        use crate::test_helpers::{CapturingOutput, make_linux_context, task_batch};

        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(".gitconfig");
        let log = Arc::new(CapturingOutput::default());
        let ctx = make_linux_context(home.path().to_path_buf(), None)
            .with_home(home.path().to_path_buf())
            .with_env(Arc::new(MapEnv::default()))
            .with_log(Arc::<CapturingOutput>::clone(&log));
        let task = ConfigureGit::new(ConfigHandle::new(vec![]));

        let preview = task.run(&ctx.with_dry_run(true)).unwrap();
        assert_eq!(task_batch(&preview).changed_count(), 1);
        assert!(!path.exists());

        let applied = task.run(&ctx).unwrap();
        assert_eq!(task_batch(&applied).changed_count(), 1);
        assert!(std::fs::read(&path).unwrap().is_empty());

        let lock = home.path().join(".gitconfig.lock");
        std::fs::write(&lock, []).unwrap();
        let repeated = task.run(&ctx).unwrap();
        assert_eq!(task_batch(&repeated).changed_count(), 0);
        assert!(lock.exists());
        let actions = log.actions();
        assert_eq!(actions.len(), 2);
        for (action, planned) in actions.iter().zip([true, false]) {
            assert_eq!(action.verb, "create");
            assert_eq!(action.subject, path.display().to_string());
            assert_eq!(action.planned, planned);
        }
    }

    #[test]
    fn configure_git_is_not_applicable_when_empty_and_preserves_unmanaged_keys() {
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let make_platform_ctx = |os: crate::infra::platform::Os, home: &std::path::Path| {
            let log_handle: Arc<dyn crate::infra::logging::Log> =
                Arc::new(crate::test_helpers::CapturingOutput::default());
            Context::from_raw(
                home.to_path_buf(),
                None,
                crate::infra::platform::Platform::new(os, false),
                log_handle,
                Arc::new(crate::infra::exec::MockExecutor::new()),
                home.to_path_buf(),
                crate::engine::ContextOpts::default(),
            )
        };

        for os in [
            crate::infra::platform::Os::Linux,
            crate::infra::platform::Os::Windows,
        ] {
            let home = dir.path().join(format!("{os:?}"));
            std::fs::create_dir(&home).unwrap();
            let cfg = home.join(".gitconfig");
            std::fs::write(&cfg, "[core]\n\tautocrlf = true\n").unwrap();
            let ctx = make_platform_ctx(os, &home);

            let empty_task = ConfigureGit::with_config_path(ConfigHandle::new(vec![]), cfg.clone());
            assert!(
                matches!(empty_task.run(&ctx).unwrap(), TaskResult::NotApplicable(_)),
                "{os:?} with empty settings must be NotApplicable"
            );
            assert!(
                std::fs::read_to_string(&cfg)
                    .unwrap()
                    .contains("autocrlf = true"),
                "{os:?} empty run must preserve unmanaged core.autocrlf"
            );

            let task = ConfigureGit::with_config_path(
                ConfigHandle::new(vec![GitSetting {
                    key: "user.name".into(),
                    value: "Alice".into(),
                    origin: None,
                }]),
                cfg.clone(),
            );
            let res = task.run(&ctx).unwrap();
            crate::test_helpers::assert_task_changed(&res);
            let after = std::fs::read_to_string(&cfg).unwrap();
            assert!(
                after.contains("autocrlf = true"),
                "{os:?} must not remove unmanaged core.autocrlf: {after}"
            );
        }
    }
}
