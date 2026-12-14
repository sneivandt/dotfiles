//! Task: configure systemd units.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};

use crate::domains::system::config::systemd_units::{SystemdUnit, UnitScope};
use crate::domains::system::resources::systemd_unit::{
    BatchUnitProbe, ScopeBatchCache, SystemdUnitPlan, SystemdUnitResource,
    batch_probe_scope_resources,
};
use crate::engine::{
    Context, PlannedResource as _, PlannedState, ProcessOpts, Requirement, RequirementState,
    ResourceResult, Task, TaskMeta, TaskResult, process_planned_resources_with_cache,
    process_requirement,
};
use crate::infra::exec::{CommandSpec, Executor, OutputLog};
use crate::infra::logging::OutputExt as _;

#[derive(Debug)]
struct AssessedSystemBatch {
    executor: Arc<dyn Executor>,
    batch: HashMap<String, BatchUnitProbe>,
}

/// Converge configured systemd unit enablement states.
#[derive(Debug)]
pub struct ConfigureSystemd {
    config: crate::infra::ConfigHandle<Vec<SystemdUnit>>,
    /// Single-use system-scope batch probe shared between `needs_elevation()`
    /// and `ordering_requirements()` during one phase assessment. Never read by
    /// `run()`.
    assessed_system_batch: Mutex<Option<AssessedSystemBatch>>,
}

impl ConfigureSystemd {
    /// Create the task with a handle to its configuration slice.
    #[must_use]
    pub const fn new(config: crate::infra::ConfigHandle<Vec<SystemdUnit>>) -> Self {
        Self {
            config,
            assessed_system_batch: Mutex::new(None),
        }
    }

    pub(crate) const fn is_applicable(
        platform: crate::infra::platform::Platform,
        has_declarations: bool,
        is_ci: bool,
    ) -> bool {
        platform.supports_systemd() && has_declarations && !is_ci
    }

    fn take_assessed_system_batch(
        &self,
        executor: &Arc<dyn Executor>,
    ) -> Option<HashMap<String, BatchUnitProbe>> {
        let mut slot = self
            .assessed_system_batch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.take()
            .filter(|cached| Arc::ptr_eq(&cached.executor, executor))
            .map(|cached| cached.batch)
    }

    fn store_assessed_system_batch(
        &self,
        executor: Arc<dyn Executor>,
        batch: HashMap<String, BatchUnitProbe>,
    ) {
        let mut slot = self
            .assessed_system_batch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = (!batch.is_empty()).then_some(AssessedSystemBatch { executor, batch });
    }
}

impl Task for ConfigureSystemd {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Systemd units").with_selector("systemd")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        Self::is_applicable(ctx.platform(), !self.config.get().is_empty(), ctx.is_ci())
    }

    fn needs_elevation(&self, ctx: &Context) -> bool {
        let (needs_change, batch) = system_unit_needs_change(ctx, self.config.get());
        self.store_assessed_system_batch(ctx.executor_arc(), batch.unwrap_or_default());
        needs_change
    }

    fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
        vec![
            systemctl_requirement(),
            Requirement::new("systemd-units-current", |ctx, _| {
                if !systemd_available(ctx)? {
                    return Ok(RequirementState::unsatisfied("systemd unavailable"));
                }
                let units = self.config.get();
                let executor = ctx.executor_arc();
                let cached_system_batch = self.take_assessed_system_batch(&executor);
                let non_user_resources: Vec<_> = units
                    .iter()
                    .filter(|entry| entry.scope != UnitScope::User)
                    .map(|entry| {
                        SystemdUnitResource::from_entry(
                            entry,
                            Arc::clone(&executor),
                            ctx.home(),
                            target_manager_available(ctx, &entry.scope, false),
                            false,
                        )
                    })
                    .collect();
                let system_batch = match cached_system_batch {
                    Some(batch) => batch,
                    None => batch_probe_scope_resources(
                        executor.as_ref(),
                        &UnitScope::System,
                        &non_user_resources,
                    )?,
                };
                // Check system and invalid units before probing the user manager
                // so a non-current system unit skips unnecessary user queries.
                if let Some(state) = check_units_current(&non_user_resources, Some(&system_batch))?
                {
                    return Ok(state);
                }

                if !units.iter().any(|entry| entry.scope == UnitScope::User) {
                    return Ok(RequirementState::Satisfied(()));
                }
                let user_manager = user_manager_available(ctx, units)?;
                let graphical_session = graphical_session_active(ctx, units, user_manager)?;
                let user_resources: Vec<_> = units
                    .iter()
                    .filter(|entry| entry.scope == UnitScope::User)
                    .map(|entry| {
                        SystemdUnitResource::from_entry(
                            entry,
                            Arc::clone(&executor),
                            ctx.home(),
                            target_manager_available(ctx, &entry.scope, user_manager),
                            graphical_session,
                        )
                    })
                    .collect();
                let user_batch = batch_probe_scope_resources(
                    executor.as_ref(),
                    &UnitScope::User,
                    &user_resources,
                )?;
                if let Some(state) = check_units_current(&user_resources, Some(&user_batch))? {
                    return Ok(state);
                }
                Ok(RequirementState::Satisfied(()))
            }),
        ]
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let units = self.config.get();
        anyhow::ensure!(
            super::config::systemd_units::validate_conflicts(units).is_empty(),
            "conflicting systemd enablement declarations; keep one desired state per scope and unit"
        );
        anyhow::ensure!(
            units
                .iter()
                .all(|unit| !unit.graphical || unit.scope == UnitScope::User),
            "graphical units require scope = 'user'"
        );
        if units.is_empty() {
            return Ok(TaskResult::NotApplicable("nothing configured".to_string()));
        }
        process_requirement(ctx, &systemctl_requirement(), |()| {
            if !systemd_available(ctx)? {
                return Ok(TaskResult::NotApplicable("systemd unavailable".to_string()));
            }

            let user_manager_available = user_manager_available(ctx, units)?;
            let graphical_session = graphical_session_active(ctx, units, user_manager_available)?;
            let executor = ctx.executor_arc();
            let resources: Vec<_> = units
                .iter()
                .map(|entry| {
                    SystemdUnitResource::from_entry(
                        entry,
                        Arc::clone(&executor),
                        ctx.home(),
                        target_manager_available(ctx, &entry.scope, user_manager_available),
                        graphical_session,
                    )
                })
                .collect();
            let inspect_system_units =
                !ctx.dry_run() && !crate::infra::provisioning::is_arch_chroot(ctx.env().as_ref());
            let (system_units_current, system_reload_required) =
                probe_system_reload_state(executor.as_ref(), &resources, inspect_system_units)?;
            reload_daemons(ctx, user_manager_available, system_reload_required)?;
            // Reinspect the whole system scope after a reload or when any unit
            // was unconfirmed. Changes to one unit can affect another.
            let batch_cache =
                ScopeBatchCache::prepare(executor.as_ref(), &resources, system_units_current)?;
            process_planned_resources_with_cache(
                ctx,
                resources,
                &batch_cache,
                |resource, cache| resolve_cached_unit_plan(ctx, resource, cache),
                &ProcessOpts::lenient("configure").sequential(),
            )
        })
    }
}

fn systemctl_requirement() -> Requirement<'static> {
    Requirement::command("systemctl", "systemctl", "systemctl unavailable")
}

fn target_manager_available(ctx: &Context, scope: &UnitScope, user_manager: bool) -> bool {
    match scope {
        UnitScope::System => !crate::infra::provisioning::is_arch_chroot(ctx.env().as_ref()),
        UnitScope::User => user_manager,
        UnitScope::Invalid(_) => false,
    }
}

fn probe_system_reload_state(
    executor: &dyn Executor,
    resources: &[SystemdUnitResource],
    inspect_system_units: bool,
) -> ResourceResult<(bool, bool)> {
    if !inspect_system_units {
        return Ok((false, false));
    }
    let mut system_units_current = true;
    let pre_reload_system_batch =
        batch_probe_scope_resources(executor, &UnitScope::System, resources)?;
    for resource in resources
        .iter()
        .filter(|resource| resource.scope == UnitScope::System)
    {
        match resource_plan_with_batch(resource, Some(&pre_reload_system_batch)) {
            Ok(PlannedState::Correct) => {}
            Ok(PlannedState::Missing(_) | PlannedState::Incorrect { .. }) => {
                return Ok((false, true));
            }
            Err(error) if error.is_cancelled() => return Err(error),
            Ok(PlannedState::Invalid { .. } | PlannedState::Unknown { .. }) | Err(_) => {
                system_units_current = false;
            }
        }
    }
    Ok((system_units_current, false))
}

fn resolve_cached_unit_plan(
    ctx: &Context,
    resource: &SystemdUnitResource,
    cache: &ScopeBatchCache,
) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
    let state = resource.discover_with_cache(cache)?;
    if !ctx.dry_run()
        && matches!(
            state,
            PlannedState::Missing(_) | PlannedState::Incorrect { .. }
        )
    {
        cache.invalidate_scope(&resource.scope);
    }
    Ok(state)
}

fn resource_plan_with_batch(
    resource: &SystemdUnitResource,
    batch: Option<&HashMap<String, BatchUnitProbe>>,
) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
    if let Some(probe) = batch.and_then(|batch| batch.get(&resource.name))
        && let Some(state) = resource.discover_from_batch_probe(probe)?
    {
        return Ok(state);
    }
    resource.discover()
}

fn check_units_current(
    resources: &[SystemdUnitResource],
    batch: Option<&HashMap<String, BatchUnitProbe>>,
) -> Result<Option<RequirementState<()>>> {
    // Non-current units may still need package-provided inputs.
    for resource in resources {
        let resource_batch = match resource.scope {
            UnitScope::System | UnitScope::User => batch,
            UnitScope::Invalid(_) => None,
        };
        match resource_plan_with_batch(resource, resource_batch)
            .with_context(|| format!("checking systemd unit {}", resource.name))?
        {
            PlannedState::Correct => {}
            PlannedState::Unknown { reason } => {
                anyhow::bail!("{}: {reason}", resource.name)
            }
            state @ (PlannedState::Missing(_)
            | PlannedState::Incorrect { .. }
            | PlannedState::Invalid { .. }) => {
                return Ok(Some(RequirementState::unsatisfied(format!(
                    "{} is {state}",
                    resource.name
                ))));
            }
        }
    }
    Ok(None)
}

fn system_unit_needs_change(
    ctx: &Context,
    units: &[SystemdUnit],
) -> (bool, Option<HashMap<String, BatchUnitProbe>>) {
    let executor = ctx.executor_arc();
    let resources: Vec<_> = units
        .iter()
        .filter(|unit| unit.scope == UnitScope::System)
        .map(|unit| {
            SystemdUnitResource::from_entry(
                unit,
                Arc::clone(&executor),
                ctx.home(),
                target_manager_available(ctx, &unit.scope, false),
                false,
            )
        })
        .collect();
    let Ok(batch) = batch_probe_scope_resources(executor.as_ref(), &UnitScope::System, &resources)
    else {
        return (false, None);
    };
    let needs_change = resources.iter().any(|resource| {
        matches!(
            resource_plan_with_batch(resource, Some(&batch)),
            Ok(PlannedState::Missing(_) | PlannedState::Incorrect { .. })
        )
    });
    (needs_change, Some(batch))
}

fn systemd_available(ctx: &Context) -> Result<bool> {
    if ctx.platform().is_wsl() {
        let result = ctx.executor().execute(
            CommandSpec::new("systemctl")
                .arg("is-system-running")
                .unchecked(),
        )?;
        let code = result
            .code
            .context("systemd availability probe terminated without an exit code")?;
        match (code, result.stdout.trim()) {
            (0, "running") | (1.., "degraded") => Ok(true),
            (1.., "offline" | "initializing" | "starting" | "maintenance" | "stopping") => {
                Ok(false)
            }
            (0, state) => anyhow::bail!("unexpected systemctl is-system-running state: {state:?}"),
            // Failed bus or property queries may print "unknown" or no state.
            _ => Err(crate::infra::exec::ExecError::non_zero(
                "systemctl is-system-running",
                result,
            ))
            .context("checking WSL systemd state"),
        }
    } else {
        Ok(true)
    }
}

fn user_manager_available(ctx: &Context, units: &[SystemdUnit]) -> Result<bool> {
    if !units.iter().any(|unit| unit.scope == UnitScope::User) {
        return Ok(false);
    }
    if crate::infra::provisioning::is_arch_chroot(ctx.env().as_ref()) {
        ctx.log().debug(
            "Arch chroot provisioning has no user session; enabling user units offline for the next login",
        );
        return Ok(false);
    }
    let result = ctx.executor().execute(
        CommandSpec::new("systemctl")
            .args(&["--user", "show-environment"])
            .env("LC_ALL", "C")
            .output_log(OutputLog::Omit)
            .unchecked(),
    )?;
    anyhow::ensure!(
        result.code.is_some(),
        "user systemd manager probe terminated without an exit code"
    );
    if result.success {
        return Ok(true);
    }
    let error = result.stderr.trim();
    // Offline links cannot stop or start a running service. Only fall back
    // when the local bus is absent, not when it rejects or times out a query.
    let no_bus = error.split_once(": ").is_some_and(|(operation, reason)| {
        operation.starts_with("Failed to connect to ")
            && (matches!(reason, "No medium found" | "No such file or directory")
                || reason.starts_with("$DBUS_SESSION_BUS_ADDRESS and $XDG_RUNTIME_DIR not defined"))
    });
    anyhow::ensure!(no_bus, "cannot inspect the user systemd manager: {error}");
    ctx.log()
        .debug("user systemd manager unavailable; enabling user units offline for the next login");
    Ok(false)
}

fn graphical_session_active(
    ctx: &Context,
    units: &[SystemdUnit],
    user_manager_available: bool,
) -> Result<bool> {
    if !user_manager_available || !units.iter().any(|unit| unit.enabled && unit.graphical) {
        return Ok(false);
    }
    let result = ctx
        .executor()
        .execute(CommandSpec::new("systemctl").args(&[
            "--user",
            "show",
            "--property=ActiveState",
            "--value",
            "graphical-session.target",
        ]))
        .context("checking graphical session state")?;
    match result.stdout.trim() {
        "active" => Ok(true),
        "inactive" | "activating" | "deactivating" | "failed" => Ok(false),
        state => anyhow::bail!("unexpected graphical-session.target ActiveState: {state:?}"),
    }
}

fn reload_daemons(
    ctx: &Context,
    user_manager_available: bool,
    system_reload_required: bool,
) -> Result<()> {
    if ctx.dry_run() {
        return Ok(());
    }

    if user_manager_available {
        ctx.log().debug("running systemctl --user daemon-reload");
        ctx.executor()
            .execute(CommandSpec::new("systemctl").args(&["--user", "daemon-reload"]))
            .context("reloading user systemd daemon")?;
        ctx.log().debug("user daemon-reload succeeded");
    }

    if system_reload_required {
        ctx.log().debug("running sudo systemctl daemon-reload");
        ctx.executor()
            .execute(CommandSpec::new("sudo").args(&["systemctl", "daemon-reload"]))
            .context("reloading system systemd daemon")?;
        ctx.log().debug("system daemon-reload succeeded");
    }

    Ok(())
}

#[cfg(test)]
#[path = "tests/systemd_units.rs"]
mod tests;
