//! Task-set construction and command execution orchestration.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;

use crate::app::config::Config;
use crate::app::config::profiles;
use crate::app::config::store::ConfigStore;
use crate::domains::files::config::symlinks::Symlink;
#[cfg(test)]
use crate::domains::overlay::resolution as overlay_resolution;
use crate::domains::repository::update::{
    CheckoutSnapshot, RepositoryUpdateSignal, ensure_recovery_clear,
};
use crate::engine::{Context, RegisteredTask, TaskId};
use crate::infra::ConfigHandle;
use crate::infra::logging::{Log, Logger, OutputExt as _};
use crate::infra::platform::Platform;

use super::execution::{BoundaryAction, ExecutionPlan, RunCoordinator};
pub(crate) use super::startup::resolve_root_path;
pub(super) use super::startup::{CommandStartup, InterruptInstaller};
#[cfg(test)]
use super::startup::{acquire_run_lock, resolve_root_from_dir, root_from_executable};
#[cfg(test)]
pub(super) use super::startup::{emit_config_summary, emit_startup_context, startup_context_line};
use super::startup::{load_config, resolve_profile, save_explicit_overlay};
use super::{ElevationPolicy, RuntimePolicy};

/// Shared orchestration helper that combines setup and task execution.
#[derive(Debug)]
pub(crate) struct CommandRunner {
    _run_lock: Option<crate::infra::run_lock::CommandLocks>,
    ctx: Context,
    log: Arc<Logger>,
    store: ConfigStore,
    elevation: ElevationPolicy,
}

/// Mutable configuration state available at a reload boundary between phases.
pub(super) struct ReloadTarget<'a> {
    ctx: &'a Context,
    log: &'a Logger,
    store: &'a mut ConfigStore,
}

impl ReloadTarget<'_> {
    pub(super) fn warn_missing_managed_sources(&self) {
        warn_missing_managed_sources(self.ctx, self.log, self.store.symlinks.get());
    }

    /// Re-read configuration from the synced checkouts, preserving the resolved profile.
    pub(super) fn reload_config(&mut self) -> Result<()> {
        let root = self.ctx.root();
        let overlay = self.ctx.overlay();
        ensure_recovery_clear(root)?;
        if let Some(overlay) = overlay {
            ensure_recovery_clear(overlay)?;
        }
        let profile = self.store.aggregate.get().profile.clone();
        let config = load_config(root, &profile, self.ctx.platform(), overlay, self.log)?;
        *self.store = ConfigStore::from_config(config);
        Ok(())
    }

    pub(super) fn update_tasks_for_run(
        &self,
        repository_update: &RepositoryUpdateSignal,
        apm_mode: crate::domains::ai::apm::ApmPackageMode,
    ) -> Vec<RegisteredTask> {
        crate::app::catalog::update_tasks_for_run(self.store, repository_update, apm_mode)
    }

    pub(super) fn overlay_script_tasks(&self) -> Vec<RegisteredTask> {
        overlay_script_tasks(self.ctx, self.store)
    }
}

impl CommandRunner {
    /// Initialize application configuration and the task execution context.
    ///
    /// # Errors
    ///
    /// Returns an error if profile resolution, configuration loading, or
    /// context construction fails.
    pub(super) fn for_check(
        runtime: &RuntimePolicy<'_>,
        log: &Arc<Logger>,
        token: &crate::engine::CancellationToken,
        interrupts: &mut InterruptInstaller<'_>,
    ) -> Result<(Self, bool)> {
        let mut startup = CommandStartup::resolve(runtime, log)?;
        startup.protect_overlay(runtime, log)?;
        let recovery_pending = startup.report_checkout_recovery(log)?;
        let runner = Self::from_startup(runtime, log, token, startup, interrupts)?;
        Ok((runner, recovery_pending))
    }

    #[cfg(test)]
    fn acquire_run_lock(
        runtime: &RuntimePolicy<'_>,
        root: &std::path::Path,
        log: &Logger,
    ) -> Result<Option<crate::infra::run_lock::CommandLocks>> {
        acquire_run_lock(runtime, root, log)
    }

    pub(super) fn from_startup(
        runtime: &RuntimePolicy<'_>,
        log: &Arc<Logger>,
        token: &crate::engine::CancellationToken,
        startup: CommandStartup,
        interrupts: &mut InterruptInstaller<'_>,
    ) -> Result<Self> {
        let color = runtime.global.color;
        Self::new_with_profile_prompt(runtime, log, token, startup, interrupts, || {
            profiles::prompt_interactive(color)
        })
    }

    fn new_with_profile_prompt(
        runtime: &RuntimePolicy<'_>,
        log: &Arc<Logger>,
        token: &crate::engine::CancellationToken,
        startup: CommandStartup,
        interrupts: &mut InterruptInstaller<'_>,
        prompt: impl FnOnce() -> Result<String>,
    ) -> Result<Self> {
        let platform = Platform::detect();
        let CommandStartup {
            root,
            overlay,
            run_lock,
            profile,
        } = startup;
        let overlay_path = overlay.as_ref().map(|(path, _)| path.as_path());
        let (profile, source) = match profile {
            Some(resolved) => resolved,
            None => resolve_profile(runtime, &root, platform, overlay_path, log, prompt)?,
        };
        interrupts.install();
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        let config = load_config(&root, &profile, platform, overlay_path, log)?;
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }

        // UAC forwards the parent's resolved overlay as --overlay even when it
        // came from the environment. Only the original invocation may save it.
        let overlay = overlay.map(|selection| {
            if runtime.elevation.elevated_child {
                selection.0
            } else {
                save_explicit_overlay(&root, selection, log)
            }
        });
        if !runtime.elevation.elevated_child
            && source == profiles::ProfileSource::Prompt
            && let Err(e) = profiles::persist(&root, &profile.name)
        {
            log.warn(format!("could not persist profile to git config: {e}"));
        }
        let store = ConfigStore::from_config(config);
        let ctx = Self::context(runtime, log, token, root, overlay, platform)?;
        Ok(Self {
            _run_lock: run_lock,
            ctx,
            log: Arc::clone(log),
            store,
            elevation: runtime.elevation,
        })
    }

    pub(super) fn run_repository(
        runtime: &RuntimePolicy<'_>,
        log: &Arc<Logger>,
        token: &crate::engine::CancellationToken,
        task: &RegisteredTask,
        repo_updated: &RepositoryUpdateSignal,
        startup: CommandStartup,
    ) -> Result<()> {
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        let platform = Platform::detect();
        let CommandStartup {
            root,
            overlay,
            run_lock: _run_lock,
            profile: _,
        } = startup;
        let overlay = overlay.map(|selection| save_explicit_overlay(&root, selection, log));
        let ctx = Self::context(runtime, log, token, root, overlay, platform)?;
        // Read before syncing so retired glob matches and declarations remain available.
        let symlinks = if ctx.dry_run() {
            Vec::new()
        } else {
            repository_symlinks(runtime, &ctx, log)
        };
        let tasks: [&RegisteredTask; 1] = [task];
        let result = RunCoordinator::new(&ctx, log, runtime.elevation)
            .execute(&ExecutionPlan::single(tasks));
        if repo_updated.was_updated() {
            warn_missing_managed_sources(&ctx, log, &symlinks);
        }
        result
    }

    fn context(
        runtime: &RuntimePolicy<'_>,
        log: &Arc<Logger>,
        token: &crate::engine::CancellationToken,
        root: PathBuf,
        overlay: Option<PathBuf>,
        platform: Platform,
    ) -> Result<Context> {
        let executor: Arc<dyn crate::infra::exec::Executor> =
            Arc::new(crate::infra::exec::ProcessExecutor::managed(token.clone()));
        let log_output: Arc<dyn Log> = Arc::<Logger>::clone(log);
        Context::new_with_policy(
            root,
            overlay,
            platform,
            log_output,
            executor,
            Arc::clone(&runtime.env),
            runtime.execution,
            token.clone(),
        )
    }

    /// Build update tasks with repository reload state.
    #[must_use]
    pub(crate) fn update_tasks_for_run(
        &self,
        repository_update: &RepositoryUpdateSignal,
        apm_mode: crate::domains::ai::apm::ApmPackageMode,
    ) -> Vec<RegisteredTask> {
        crate::app::catalog::update_tasks_for_run(&self.store, repository_update, apm_mode)
    }

    /// Build the full set of remove tasks, wired to the shared config store.
    #[must_use]
    pub(crate) fn remove_tasks(&self, restore_missing: bool) -> Vec<RegisteredTask> {
        crate::app::catalog::all_remove_tasks(&self.store, restore_missing)
    }

    /// A handle to the aggregate configuration for app-owned validation tasks.
    #[must_use]
    pub(crate) fn config_handle(&self) -> ConfigHandle<Config> {
        self.store.aggregate.clone()
    }

    /// Create dynamic overlay script tasks from the current configuration.
    #[must_use]
    pub(crate) fn overlay_script_tasks(&self) -> Vec<RegisteredTask> {
        overlay_script_tasks(&self.ctx, &self.store)
    }

    /// Create removal tasks for active overlay scripts.
    #[must_use]
    pub(crate) fn overlay_script_removal_tasks(&self) -> Vec<RegisteredTask> {
        self.ctx.overlay().map_or_else(Vec::new, |root| {
            let scripts = self.store.scripts.get();
            crate::domains::overlay::scripts::overlay_script_removal_tasks(scripts, root)
        })
    }

    /// Execute the given tasks to completion using the stored context.
    ///
    /// # Errors
    ///
    /// Returns an error if one or more tasks fail.
    pub(crate) fn run<'a>(
        &self,
        tasks: impl IntoIterator<Item = &'a RegisteredTask>,
    ) -> Result<()> {
        self.run_with_failure(tasks, None)
    }

    /// Execute the given tasks and optionally mark the run as failed even when
    /// all tasks succeed (for example, pending merge recovery during `check`).
    pub(super) fn run_with_failure<'a>(
        &self,
        tasks: impl IntoIterator<Item = &'a RegisteredTask>,
        command_failure: Option<&str>,
    ) -> Result<()> {
        let config = self.store.aggregate.get();
        let mut coordinator = RunCoordinator::new(&self.ctx, &self.log, self.elevation)
            .with_profile(config.profile.name.as_str());
        if let Some(message) = command_failure {
            coordinator = coordinator.with_command_failure(message);
        }
        coordinator.execute(&ExecutionPlan::single(tasks))
    }

    /// Execute owned tasks and reload configuration after a dependency boundary
    /// when requested.
    ///
    /// # Errors
    ///
    /// Returns an error if graph validation, reload, or task execution fails.
    pub(super) fn run_with_reload(
        &mut self,
        tasks: Vec<RegisteredTask>,
        boundary: &TaskId,
        checkout: CheckoutSnapshot,
        decide: impl FnOnce() -> BoundaryAction,
        reload: impl FnOnce(&mut ReloadTarget<'_>) -> Result<Vec<RegisteredTask>>,
    ) -> Result<()> {
        checkout.ensure_current()?;
        let decide = move || {
            let decision = decide();
            if matches!(decision, BoundaryAction::Continue) {
                checkout.ensure_current()?;
            }
            Ok(decision)
        };
        let profile_name = self.store.aggregate.get().profile.name.clone();
        let Self {
            ctx,
            log,
            store,
            elevation,
            ..
        } = self;
        let coordinator =
            RunCoordinator::new(ctx, log, *elevation).with_profile(profile_name.as_str());
        coordinator.execute_with_reload(tasks, boundary, decide, || {
            let mut target = ReloadTarget { ctx, log, store };
            reload(&mut target)
        })
    }
}

fn repository_symlinks(runtime: &RuntimePolicy<'_>, ctx: &Context, log: &Logger) -> Vec<Symlink> {
    let selected = profiles::resolve_read_only(
        runtime.global.profile.as_deref(),
        ctx.root(),
        ctx.platform(),
        runtime.env.as_ref(),
    );
    // Without a resolved profile, inspect each profile's declarations for links
    // already present in the home. Repository recovery never requires a profile.
    let profiles = selected.map_or_else(
        |_| {
            profiles::available()
                .iter()
                .filter_map(|profile| profiles::resolve(profile.name, ctx.platform()).ok())
                .collect()
        },
        |profile| vec![profile],
    );
    let mut links = Vec::new();
    for profile in profiles {
        match Config::load_symlinks(ctx.root(), &profile, ctx.platform(), ctx.overlay()) {
            Ok(entries) => links.extend(entries),
            Err(error) => log.debug(format!(
                "could not read pre-sync symlink declarations: {error:#}"
            )),
        }
    }
    links
}

fn warn_missing_managed_sources(ctx: &Context, log: &Logger, symlinks: &[Symlink]) {
    let resources = crate::domains::files::symlinks::build_resources(ctx, symlinks);
    let mut warned = HashSet::new();
    for resource in &resources {
        match resource.has_missing_managed_source() {
            Ok(true) if warned.insert((&resource.target, &resource.source)) => log.warn(format!(
                "managed link {} still points to a missing source {}; use the checkout's pre-update revision to recover it",
                resource.target.display(),
                resource.source.display(),
            )),
            Ok(_) => {}
            Err(error) => log.debug(format!(
                "could not check {} for a retired source: {error:#}",
                resource.target.display(),
            )),
        }
    }
}

fn overlay_script_tasks(ctx: &Context, store: &ConfigStore) -> Vec<RegisteredTask> {
    ctx.overlay().map_or_else(Vec::new, |root| {
        let scripts = store.scripts.get();
        crate::domains::overlay::scripts::overlay_script_tasks(scripts, root)
    })
}

#[cfg(test)]
#[path = "tests/runner.rs"]
mod root_tests;
