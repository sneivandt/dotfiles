//! Systemd unit resource.
mod install_targets;
mod offline;
mod probe;

#[cfg(test)]
use install_targets::{has_install_directives, install_targets};
use offline::LiveUserLinkAssessment;
#[cfg(test)]
pub(crate) use probe::BATCH_SHOW_PROPERTIES;
pub(crate) use probe::{BatchUnitProbe, ScopeBatchCache, batch_probe_scope_resources};
use probe::{
    command_output, exit_status, is_not_found_result, output_if_present, runtime_state,
    systemd_property,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::domains::system::config::systemd_units::{UnitScope, safe_unit_name};
use crate::engine::resource::ResourceError;
use crate::engine::{
    PlannedResource, PlannedState, Resource, ResourceChange, ResourceResult, ResourceState,
    apply_discovered,
};
use crate::infra::exec::{CommandSpec, Executor};
use crate::infra::provisioning::FIRST_LOGIN_UNIT;

const THUNAR_SETTINGS_UNIT: &str = "thunar-view-settings.service";
const THUNAR_SETTINGS_SCRIPT: &str = ".config/Thunar/managed-view-settings.sh";

/// Concrete live `systemctl` enablement action computed during discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LiveEnableAction {
    /// `systemctl enable <unit>` (without starting — e.g. inactive graphical session).
    Enable,
    /// `systemctl enable --now <unit>`.
    EnableNow,
    /// `systemctl enable --now --no-block <unit>` (first-login service).
    EnableNowNoBlock,
    /// `systemctl enable <unit>` followed by `systemctl restart <unit>`.
    EnableAndRestart,
}

/// Concrete live `systemctl` follow-up after reconciling user enablement links.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LiveLinkFollowUp {
    /// Reconcile links and reload the user daemon without starting the unit.
    None,
    /// `systemctl --user start <unit>`.
    Start,
    /// `systemctl --user start --no-block <unit>`.
    StartNoBlock,
    /// `systemctl --user restart <unit>`.
    Restart,
}

/// Immutable convergence plan computed once during discovery for a
/// [`SystemdUnitResource`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SystemdUnitPlan {
    /// Offline user-unit enablement: reconcile desired links and remove
    /// obsolete ones without contacting a live user manager.
    OfflineUserEnable {
        /// Desired `(link_path, unit_source)` pairs computed from `[Install]`.
        links: Vec<(PathBuf, PathBuf)>,
        /// Obsolete enablement symlinks to remove after desired links exist.
        obsolete: Vec<PathBuf>,
    },
    /// Offline user-unit enablement where the unit definition was not yet
    /// installed at discovery time (plannable during dry-run preview; applying
    /// re-resolves or fails with a missing-unit error).
    OfflineUserEnableMissingDefinition,
    /// Offline user-unit disablement: remove discovered enablement symlinks.
    OfflineUserDisable {
        /// Existing enablement symlinks discovered for this unit.
        links: Vec<PathBuf>,
    },
    /// Offline system-unit enablement/disablement (`sudo systemctl --root=/`).
    OfflineSystem {
        /// `true` for `enable`, `false` for `disable`.
        enable: bool,
    },
    /// Live user-unit enablement where on-disk `.wants`/`.requires` links must
    /// be reconciled before `daemon-reload` and any start/restart action.
    LiveUserReconcileLinks {
        /// Desired `(link_path, unit_source)` pairs computed from `[Install]`.
        links: Vec<(PathBuf, PathBuf)>,
        /// Obsolete enablement symlinks to remove after desired links exist.
        obsolete: Vec<PathBuf>,
        /// Post-reload start/restart action.
        follow_up: LiveLinkFollowUp,
    },
    /// Live unit enablement via `systemctl`.
    LiveEnable(LiveEnableAction),
    /// Live unit disablement (`disable --runtime` followed by `disable --now`).
    LiveDisable,
}

/// A systemd unit resource that converges its configured enablement state.
#[derive(Debug)]
pub(crate) struct SystemdUnitResource {
    /// Unit name (e.g. "clean-home-tmp.timer").
    pub name: String,
    /// Systemd scope.
    pub scope: UnitScope,
    /// Whether the unit should be enabled and started.
    pub enabled: bool,
    /// Executor for running systemctl commands.
    executor: Arc<dyn Executor>,
    /// Home directory containing user unit files.
    home: Option<PathBuf>,
    /// System-wide user unit directories, in lookup order.
    system_user_unit_dirs: Vec<PathBuf>,
    /// Whether this unit's service manager is available in the target.
    manager_available: bool,
    start: bool,
    thunar_settings_script: Option<PathBuf>,
}

impl SystemdUnitResource {
    /// Create a new systemd unit resource.
    #[must_use]
    pub(crate) fn new(
        name: impl Into<String>,
        scope: UnitScope,
        executor: Arc<dyn Executor>,
    ) -> Self {
        Self {
            name: name.into(),
            scope,
            enabled: true,
            executor,
            home: None,
            system_user_unit_dirs: [
                "/etc/systemd/user",
                "/run/systemd/user",
                "/usr/local/lib/systemd/user",
                "/usr/lib/systemd/user",
                "/lib/systemd/user",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
            manager_available: true,
            start: true,
            thunar_settings_script: None,
        }
    }

    /// Create from a config entry.
    #[must_use]
    pub(crate) fn from_entry(
        entry: &crate::domains::system::config::systemd_units::SystemdUnit,
        executor: Arc<dyn Executor>,
        home: &Path,
        manager_available: bool,
        graphical_session_active: bool,
    ) -> Self {
        let mut resource = Self::new(entry.name.clone(), entry.scope.clone(), executor);
        resource.enabled = entry.enabled;
        resource.home = Some(home.to_path_buf());
        resource.manager_available = manager_available;
        resource.start = !entry.graphical || graphical_session_active;
        if entry.enabled && entry.scope == UnitScope::User && entry.name == THUNAR_SETTINGS_UNIT {
            resource.thunar_settings_script = Some(home.join(THUNAR_SETTINGS_SCRIPT));
        }
        resource
    }

    fn check_args<'a>(&'a self, args: &[&'a str]) -> ResourceResult<Vec<&'a str>> {
        match self.scope {
            UnitScope::User => Ok([&["--user"][..], args, &[&self.name]].concat()),
            UnitScope::System if !self.manager_available => {
                Ok([&["--root=/"][..], args, &[&self.name]].concat())
            }
            UnitScope::System => Ok([args, &[&self.name]].concat()),
            UnitScope::Invalid(ref value) => Err(ResourceError::not_supported(format!(
                "unsupported systemd scope '{value}'"
            ))),
        }
    }

    fn change_invocation<'a>(
        &'a self,
        args: &[&'a str],
    ) -> ResourceResult<(&'static str, Vec<&'a str>)> {
        match self.scope {
            UnitScope::User => Ok(("systemctl", [&["--user"][..], args, &[&self.name]].concat())),
            UnitScope::System if !self.manager_available => Ok((
                "sudo",
                [&["systemctl", "--root=/"][..], args, &[&self.name]].concat(),
            )),
            UnitScope::System => Ok(("sudo", [&["systemctl"][..], args, &[&self.name]].concat())),
            UnitScope::Invalid(ref value) => Err(ResourceError::not_supported(format!(
                "unsupported systemd scope '{value}'"
            ))),
        }
    }

    fn change_live_unit(&self, args: &[&str]) -> ResourceResult<ResourceChange> {
        let (program, command_args) = self.change_invocation(args)?;
        let result = self
            .executor
            .execute(CommandSpec::new(program).args(&command_args).unchecked())?;
        if result.success {
            Ok(ResourceChange::Applied)
        } else {
            Err(ResourceError::command_failed(
                program,
                format!(
                    "{} failed ({}); stdout: {}; stderr: {}",
                    command_args.join(" "),
                    exit_status(&result),
                    output_if_present(result.stdout.trim()),
                    output_if_present(result.stderr.trim())
                ),
            ))
        }
    }
    /// Discover this unit's state and convergence plan using a shared scope
    /// batch cache, falling back to single-unit discovery when no usable batch
    /// entry is available.
    pub(crate) fn discover_with_cache(
        &self,
        cache: &ScopeBatchCache,
    ) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
        if self.scope == UnitScope::System && cache.system_units_current() {
            return Ok(PlannedState::Correct);
        }
        if let Some(probe) = cache.get(&self.scope, &self.name)
            && let Some(state) = self.discover_from_batch_probe(&probe)?
        {
            return Ok(state);
        }
        self.discover()
    }

    fn live_enable_action(&self) -> LiveEnableAction {
        if !self.start {
            LiveEnableAction::Enable
        } else if self.scope == UnitScope::User && self.name == FIRST_LOGIN_UNIT {
            // The service runs Dotfiles and waits for the current update's locks.
            LiveEnableAction::EnableNowNoBlock
        } else if self.thunar_settings_script.is_some() {
            LiveEnableAction::EnableAndRestart
        } else {
            LiveEnableAction::EnableNow
        }
    }

    fn live_link_follow_up(&self) -> LiveLinkFollowUp {
        if !self.start {
            LiveLinkFollowUp::None
        } else if self.name == FIRST_LOGIN_UNIT {
            LiveLinkFollowUp::StartNoBlock
        } else if self.thunar_settings_script.is_some() {
            LiveLinkFollowUp::Restart
        } else {
            LiveLinkFollowUp::Start
        }
    }

    fn default_plan(&self) -> SystemdUnitPlan {
        if !self.manager_available {
            return SystemdUnitPlan::OfflineSystem {
                enable: self.enabled,
            };
        }
        if self.enabled {
            SystemdUnitPlan::LiveEnable(self.live_enable_action())
        } else {
            SystemdUnitPlan::LiveDisable
        }
    }

    fn attach_default_plan(&self, state: ResourceState) -> PlannedState<SystemdUnitPlan> {
        match state {
            ResourceState::Missing => PlannedState::Missing(self.default_plan()),
            ResourceState::Correct => PlannedState::Correct,
            ResourceState::Incorrect { current } => PlannedState::Incorrect {
                current,
                plan: self.default_plan(),
            },
            ResourceState::Invalid { reason } => PlannedState::Invalid { reason },
            ResourceState::Unknown { reason } => PlannedState::Unknown { reason },
        }
    }

    pub(super) fn finish_live_or_offline_system_discover(
        &self,
        enablement: ResourceState,
        is_not_found: bool,
        batch_properties: Option<&str>,
    ) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
        if !self.enabled
            && self.scope == UnitScope::User
            && self.home.is_some()
            && matches!(enablement, ResourceState::Incorrect { .. })
            && let Some(reason) = self.global_enablement_conflict_reason()?
        {
            return Ok(PlannedState::Invalid { reason });
        }
        if self.manager_available && self.enabled {
            match enablement {
                ResourceState::Correct => match self.live_user_link_assessment()? {
                    LiveUserLinkAssessment::Invalid { reason } => {
                        return Ok(PlannedState::Invalid { reason });
                    }
                    LiveUserLinkAssessment::NeedsReconcile {
                        current,
                        links,
                        obsolete,
                    } => {
                        let plan = SystemdUnitPlan::LiveUserReconcileLinks {
                            links,
                            obsolete,
                            follow_up: self.live_link_follow_up(),
                        };
                        return Ok(match current {
                            Some(current) => PlannedState::Incorrect { current, plan },
                            None => PlannedState::Missing(plan),
                        });
                    }
                    LiveUserLinkAssessment::NotApplicable | LiveUserLinkAssessment::Correct => {}
                },
                ResourceState::Missing => {
                    return match self.live_user_link_assessment()? {
                        LiveUserLinkAssessment::Invalid { reason } => {
                            Ok(PlannedState::Invalid { reason })
                        }
                        LiveUserLinkAssessment::NeedsReconcile {
                            links, obsolete, ..
                        } => Ok(PlannedState::Missing(
                            SystemdUnitPlan::LiveUserReconcileLinks {
                                links,
                                obsolete,
                                follow_up: self.live_link_follow_up(),
                            },
                        )),
                        LiveUserLinkAssessment::NotApplicable | LiveUserLinkAssessment::Correct => {
                            Ok(PlannedState::Missing(SystemdUnitPlan::LiveEnable(
                                self.live_enable_action(),
                            )))
                        }
                    };
                }
                ResourceState::Incorrect { current } => {
                    return match self.live_user_link_assessment()? {
                        LiveUserLinkAssessment::Invalid { reason } => {
                            Ok(PlannedState::Invalid { reason })
                        }
                        LiveUserLinkAssessment::NeedsReconcile {
                            links, obsolete, ..
                        } => Ok(PlannedState::Incorrect {
                            current,
                            plan: SystemdUnitPlan::LiveUserReconcileLinks {
                                links,
                                obsolete,
                                follow_up: self.live_link_follow_up(),
                            },
                        }),
                        LiveUserLinkAssessment::NotApplicable | LiveUserLinkAssessment::Correct => {
                            Ok(PlannedState::Incorrect {
                                current,
                                plan: SystemdUnitPlan::LiveEnable(self.live_enable_action()),
                            })
                        }
                    };
                }
                ResourceState::Invalid { .. } | ResourceState::Unknown { .. } => {}
            }
        }
        // Missing disabled units need no runtime probe. Ambiguous enablement
        // must keep its diagnostic instead of being treated as converged.
        if !self.manager_available
            || !matches!(enablement, ResourceState::Correct)
            || (self.enabled && !self.start)
            || (!self.enabled && is_not_found)
        {
            return Ok(self.attach_default_plan(enablement));
        }
        self.discover_live_runtime(batch_properties)
    }

    fn discover_live_runtime(
        &self,
        batch_properties: Option<&str>,
    ) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
        let owned_properties;
        let properties = if let Some(properties) = batch_properties {
            properties
        } else {
            let runtime_args = self.check_args(&[
                "show",
                "--property=ActiveState,Type,Result,ExecMainStartTimestampMonotonic,ConditionResult,NeedDaemonReload",
            ])?;
            let runtime_result = self.executor.execute(
                CommandSpec::new("systemctl")
                    .args(&runtime_args)
                    .unchecked(),
            )?;
            if !runtime_result.success {
                return Ok(PlannedState::Unknown {
                    reason: format!(
                        "systemctl show {} failed ({}): {}",
                        self.name,
                        exit_status(&runtime_result),
                        output_if_present(&command_output(&runtime_result))
                    ),
                });
            }
            owned_properties = runtime_result.stdout;
            &owned_properties
        };
        if self.scope == UnitScope::System
            && systemd_property(properties, "NeedDaemonReload") == Some("yes")
        {
            return Ok(PlannedState::Incorrect {
                current: "systemd has a stale unit definition".into(),
                plan: self.default_plan(),
            });
        }
        if let Some(state) = self.marker_state_if_idle(properties)? {
            return Ok(self.attach_default_plan(state));
        }
        let state = runtime_state(self.enabled, properties);
        if matches!(state, ResourceState::Correct)
            && let Some(script) = &self.thunar_settings_script
        {
            return Ok(self.attach_default_plan(self.thunar_settings_state(script)?));
        }
        let planned = self.attach_default_plan(state);
        if matches!(
            planned,
            PlannedState::Incorrect {
                plan: SystemdUnitPlan::LiveDisable,
                ..
            }
        ) && self.scope == UnitScope::User
            && self.home.is_some()
            && let Some(reason) = self.global_enablement_conflict_reason()?
        {
            return Ok(PlannedState::Invalid { reason });
        }
        Ok(planned)
    }
}

impl Resource for SystemdUnitResource {
    fn description(&self) -> String {
        let desired = if self.enabled { "" } else { " disabled" };
        match self.scope {
            UnitScope::User => format!("{}{desired}", self.name),
            UnitScope::System => format!("{}{desired} (system scope)", self.name),
            UnitScope::Invalid(ref value) => {
                format!("{} (invalid '{value}' scope)", self.name)
            }
        }
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        apply_discovered(self)
    }
}

impl PlannedResource for SystemdUnitResource {
    type Plan = SystemdUnitPlan;

    fn discover(&self) -> ResourceResult<PlannedState<Self::Plan>> {
        if !safe_unit_name(&self.name) {
            return Ok(PlannedState::Invalid {
                reason: "unit name must be a single safe systemd name, not a path or option".into(),
            });
        }
        if self.scope == UnitScope::User && !self.manager_available {
            return self.offline_discover();
        }
        let args = match self.check_args(&["is-enabled"]) {
            Ok(args) => args,
            Err(error) => {
                return Ok(PlannedState::Invalid {
                    reason: error.to_string(),
                });
            }
        };
        let result = self
            .executor
            .execute(CommandSpec::new("systemctl").args(&args).unchecked())?;
        if result.success && result.stdout.trim() == "alias" {
            return self.alias_state();
        }
        let enablement = self.state_from_is_enabled(&result);
        self.finish_live_or_offline_system_discover(enablement, is_not_found_result(&result), None)
    }

    fn apply_plan(&self, plan: Self::Plan) -> ResourceResult<ResourceChange> {
        if !safe_unit_name(&self.name) {
            return Err(ResourceError::not_supported(
                "unit name must be a single safe systemd name, not a path or option",
            ));
        }
        match plan {
            SystemdUnitPlan::OfflineUserEnable { links, obsolete } => {
                self.reconcile_planned_user_links(&links, obsolete, false)
            }
            SystemdUnitPlan::OfflineUserEnableMissingDefinition => self.enable_offline(),
            SystemdUnitPlan::OfflineUserDisable { links } => {
                // Re-check global enablement right before mutation so a newly
                // created global link is not masked by removing per-user links.
                self.ensure_no_global_enablement_conflict()?;
                if links.is_empty() {
                    return Ok(ResourceChange::AlreadyCorrect);
                }
                self.remove_offline_links(links)?;
                Ok(ResourceChange::Applied)
            }
            SystemdUnitPlan::OfflineSystem { enable } => {
                let action = if enable { "enable" } else { "disable" };
                self.change_live_unit(&[action])
            }
            SystemdUnitPlan::LiveUserReconcileLinks {
                links,
                obsolete,
                follow_up,
            } => {
                self.reconcile_planned_user_links(&links, obsolete, true)?;
                self.executor
                    .execute(CommandSpec::new("systemctl").args(&["--user", "daemon-reload"]))?;
                match follow_up {
                    LiveLinkFollowUp::None => Ok(ResourceChange::Applied),
                    LiveLinkFollowUp::Start => self.change_live_unit(&["start"]),
                    LiveLinkFollowUp::StartNoBlock => {
                        self.change_live_unit(&["start", "--no-block"])
                    }
                    LiveLinkFollowUp::Restart => self.change_live_unit(&["restart"]),
                }
            }
            SystemdUnitPlan::LiveEnable(action) => match action {
                LiveEnableAction::Enable => self.change_live_unit(&["enable"]),
                LiveEnableAction::EnableNow => self.change_live_unit(&["enable", "--now"]),
                LiveEnableAction::EnableNowNoBlock => {
                    self.change_live_unit(&["enable", "--now", "--no-block"])
                }
                LiveEnableAction::EnableAndRestart => {
                    let enablement = self.change_live_unit(&["enable"])?;
                    if !matches!(enablement, ResourceChange::Applied) {
                        return Ok(enablement);
                    }
                    self.change_live_unit(&["restart"])
                }
            },
            SystemdUnitPlan::LiveDisable => {
                // Per-user disable succeeds with just a warning when a global link
                // will activate the same unit again at the next login.
                self.ensure_no_global_enablement_conflict()?;
                // systemctl scopes disable to one enablement directory at a time.
                let runtime = self.change_live_unit(&["disable", "--runtime"])?;
                if !matches!(runtime, ResourceChange::Applied) {
                    return Ok(runtime);
                }
                self.change_live_unit(&["disable", "--now"])
            }
        }
    }
}

impl SystemdUnitResource {
    fn ensure_no_global_enablement_conflict(&self) -> ResourceResult<()> {
        if self.scope == UnitScope::User
            && self.home.is_some()
            && let Some(reason) = self.global_enablement_conflict_reason()?
        {
            return Err(ResourceError::conflicting_state(
                self.description(),
                "user-managed unit enablement",
                reason,
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/systemd_unit.rs"]
mod tests;
