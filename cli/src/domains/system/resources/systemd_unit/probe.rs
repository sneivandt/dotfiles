//! Live `systemctl` probing, batched property parsing, and state interpretation.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use crate::domains::system::config::systemd_units::{UnitScope, safe_unit_name};
use crate::engine::{PlannedState, ResourceResult, ResourceState};
use crate::infra::exec::{CommandSpec, Executor};
use crate::infra::provisioning::{
    DEFERRED_EXTENSIONS_MARKER, DeferredExtensionsState, FIRST_LOGIN_UNIT,
    deferred_extensions_state,
};

use super::{SystemdUnitPlan, SystemdUnitResource};

/// Properties requested together during batched live unit discovery.
pub(crate) const BATCH_SHOW_PROPERTIES: &str = "Id,LoadState,ActiveState,Type,Result,ExecMainStartTimestampMonotonic,ConditionResult,NeedDaemonReload";

/// Batched live probe output for a single systemd unit.
#[derive(Debug, Clone)]
pub(crate) struct BatchUnitProbe {
    /// Authoritative on-disk enablement line from `systemctl is-enabled`.
    pub(crate) is_enabled: String,
    /// Unit properties stanza from `systemctl show`.
    pub(crate) properties: String,
}

#[derive(Debug, Default)]
struct ScopeProbes {
    system_units_current: bool,
    system: HashMap<String, BatchUnitProbe>,
    user: HashMap<String, BatchUnitProbe>,
}

/// Cached batched `systemctl` probes per scope for one convergence pass.
#[derive(Debug)]
pub(crate) struct ScopeBatchCache {
    scopes: Mutex<ScopeProbes>,
}

impl ScopeBatchCache {
    /// Probe live batchable units in each scope and build a cache for discovery.
    ///
    /// Propagates typed cancellation; falls back to empty maps on other batch
    /// errors so one scope's failure does not abort unrelated units.
    pub(crate) fn prepare(
        executor: &dyn Executor,
        resources: &[SystemdUnitResource],
        system_units_current: bool,
    ) -> ResourceResult<Self> {
        let system = if system_units_current {
            HashMap::new()
        } else {
            batch_probe_scope_resources(executor, &UnitScope::System, resources)?
        };
        let user = batch_probe_scope_resources(executor, &UnitScope::User, resources)?;
        Ok(Self::from_probes(system_units_current, system, user))
    }

    /// Construct a cache directly from pre-fetched probe maps.
    #[must_use]
    pub(crate) const fn from_probes(
        system_units_current: bool,
        system: HashMap<String, BatchUnitProbe>,
        user: HashMap<String, BatchUnitProbe>,
    ) -> Self {
        Self {
            scopes: Mutex::new(ScopeProbes {
                system_units_current,
                system,
                user,
            }),
        }
    }

    /// Whether every system-scope unit was already confirmed current before
    /// processing began (so no system daemon reload occurred).
    #[must_use]
    pub(crate) fn system_units_current(&self) -> bool {
        self.scopes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .system_units_current
    }

    /// Look up a cached batch probe for `scope` and unit `name`.
    #[must_use]
    pub(crate) fn get(&self, scope: &UnitScope, name: &str) -> Option<BatchUnitProbe> {
        let guard = self
            .scopes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match scope {
            UnitScope::System => guard.system.get(name).cloned(),
            UnitScope::User => guard.user.get(name).cloned(),
            UnitScope::Invalid(_) => None,
        }
    }

    /// Drop remaining cached probes for `scope` after a unit in that scope is
    /// about to mutate, so later units re-probe live.
    pub(crate) fn invalidate_scope(&self, scope: &UnitScope) {
        let mut guard = self
            .scopes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match scope {
            UnitScope::System => {
                guard.system.clear();
                guard.system_units_current = false;
            }
            UnitScope::User => guard.user.clear(),
            UnitScope::Invalid(_) => {}
        }
    }
}

/// Probe all batchable resources in `scope`, propagating cancellation and
/// falling back to an empty map on other batch errors.
pub(crate) fn batch_probe_scope_resources(
    executor: &dyn Executor,
    scope: &UnitScope,
    resources: &[SystemdUnitResource],
) -> ResourceResult<HashMap<String, BatchUnitProbe>> {
    let names: Vec<&str> = resources
        .iter()
        .filter(|resource| resource.scope == *scope && resource.is_batch_probeable())
        .map(|resource| resource.name.as_str())
        .collect();
    // Propagate typed cancellation; fall back to per-unit discovery on other
    // batch errors so one scope's failure does not abort unrelated units.
    match SystemdUnitResource::batch_probe_scope(executor, scope, &names) {
        Ok(batch) => Ok(batch),
        Err(error) if error.is_cancelled() => Err(error),
        Err(_) => Ok(HashMap::new()),
    }
}

impl SystemdUnitResource {
    /// Whether this resource can participate in a batched live `systemctl show` probe.
    #[must_use]
    pub(crate) fn is_batch_probeable(&self) -> bool {
        self.manager_available
            && !matches!(self.scope, UnitScope::Invalid(_))
            && safe_unit_name(&self.name)
    }

    /// Query multiple live units in one batched `is-enabled` + `show` pair for
    /// a scope.
    ///
    /// Uses `systemctl is-enabled` for authoritative on-disk enablement (rather
    /// than `systemctl show`'s cached `UnitFileState`) and `systemctl show` for
    /// runtime and reload properties. Returns an empty map when fewer than two
    /// units are supplied, when `is-enabled` writes stderr or lacks an exit
    /// code, when `show` fails, or when line/stanza counts do not match
    /// `names`, allowing callers to fall back to individual unit probes.
    pub(crate) fn batch_probe_scope(
        executor: &dyn Executor,
        scope: &UnitScope,
        names: &[&str],
    ) -> ResourceResult<HashMap<String, BatchUnitProbe>> {
        if names.len() < 2 || matches!(scope, UnitScope::Invalid(_)) {
            return Ok(HashMap::new());
        }

        let mut enabled_args = Vec::with_capacity(names.len().saturating_add(2));
        if *scope == UnitScope::User {
            enabled_args.push("--user");
        }
        enabled_args.push("is-enabled");
        enabled_args.extend_from_slice(names);

        // `systemctl is-enabled u1 u2 ...` exits non-zero when all units are
        // disabled/not-found, but still prints one authoritative state per unit.
        let enabled_result = executor.execute(
            CommandSpec::new("systemctl")
                .args(&enabled_args)
                .unchecked(),
        )?;
        if enabled_result.code.is_none() || !enabled_result.stderr.trim().is_empty() {
            return Ok(HashMap::new());
        }
        let enabled_normalized = enabled_result.stdout.replace("\r\n", "\n");
        let enabled_trimmed = enabled_normalized.trim_end_matches('\n');
        if enabled_trimmed.is_empty() {
            return Ok(HashMap::new());
        }
        let enabled_states: Vec<&str> = enabled_trimmed.split('\n').map(str::trim).collect();
        if enabled_states.len() != names.len() {
            return Ok(HashMap::new());
        }

        let property_arg = format!("--property={BATCH_SHOW_PROPERTIES}");
        let mut show_args = Vec::with_capacity(names.len().saturating_add(3));
        if *scope == UnitScope::User {
            show_args.push("--user");
        }
        show_args.push("show");
        show_args.push(&property_arg);
        show_args.extend_from_slice(names);

        let show_result =
            executor.execute(CommandSpec::new("systemctl").args(&show_args).unchecked())?;
        if !show_result.success {
            return Ok(HashMap::new());
        }
        let show_normalized = show_result.stdout.replace("\r\n", "\n");
        let show_trimmed = show_normalized.trim_matches('\n');
        if show_trimmed.is_empty() {
            return Ok(HashMap::new());
        }
        let stanzas: Vec<&str> = show_trimmed.split("\n\n").collect();
        if stanzas.len() != names.len() {
            return Ok(HashMap::new());
        }
        Ok(names
            .iter()
            .zip(enabled_states)
            .zip(stanzas)
            .map(|((name, is_enabled), stanza)| {
                (
                    (*name).to_owned(),
                    BatchUnitProbe {
                        is_enabled: is_enabled.to_owned(),
                        properties: stanza.to_owned(),
                    },
                )
            })
            .collect())
    }

    /// Derive this resource's planned state from a batched `is-enabled` + `show`
    /// probe.
    ///
    /// Returns `Ok(None)` for alias, runtime-only, indirect, or ambiguous states
    /// so callers fall back to individual unit discovery.
    pub(crate) fn discover_from_batch_probe(
        &self,
        probe: &BatchUnitProbe,
    ) -> ResourceResult<Option<PlannedState<SystemdUnitPlan>>> {
        if !self.is_batch_probeable() {
            return Ok(None);
        }
        if systemd_property(&probe.properties, "Id") != Some(self.name.as_str()) {
            return Ok(None);
        }
        let enablement = match probe.is_enabled.as_str() {
            "enabled" => {
                if self.enabled {
                    ResourceState::Correct
                } else {
                    ResourceState::Incorrect {
                        current: "enabled".into(),
                    }
                }
            }
            "disabled" | "linked" | "linked-runtime" | "masked" => {
                if self.enabled {
                    ResourceState::Missing
                } else {
                    ResourceState::Correct
                }
            }
            "static" => {
                if self.enabled {
                    ResourceState::Invalid {
                        reason:
                            "static unit has no [Install] instructions for persistent enablement"
                                .into(),
                    }
                } else {
                    ResourceState::Correct
                }
            }
            "not-found" if !self.enabled => ResourceState::Correct,
            _ => return Ok(None),
        };
        self.finish_live_or_offline_system_discover(
            enablement,
            probe.is_enabled == "not-found",
            Some(&probe.properties),
        )
        .map(Some)
    }

    pub(super) fn state_from_is_enabled(
        &self,
        result: &crate::infra::exec::ExecResult,
    ) -> ResourceState {
        let output = command_output(result);
        if result.code.is_none() {
            return ResourceState::Unknown {
                reason: format!(
                    "systemctl is-enabled {} failed ({}): {}",
                    self.name,
                    exit_status(result),
                    output_if_present(&output)
                ),
            };
        }
        if !self.enabled && result.code == Some(1) && result.stdout.trim() == "masked-runtime" {
            return ResourceState::Unknown {
                reason: "a temporary mask hides persistent enablement; retry after the mask expires or is lifted"
                    .into(),
            };
        }
        if result.success && result.stdout.trim() == "enabled-runtime" {
            // Runtime enablement disappears at reboot; enable without --runtime
            // to establish the persistent links required by desired state.
            return if self.enabled {
                ResourceState::Missing
            } else if !self.manager_available {
                // No live target manager: the runtime links disappear on boot.
                ResourceState::Correct
            } else {
                ResourceState::Incorrect { current: output }
            };
        }
        if result.success {
            return match result.stdout.trim() {
                "enabled" => {
                    if self.enabled {
                        ResourceState::Correct
                    } else {
                        ResourceState::Incorrect {
                            current: "enabled".into(),
                        }
                    }
                }
                // A static unit has no installation instructions, but it can still be stopped.
                "static" => {
                    if self.enabled {
                        ResourceState::Invalid {
                            reason:
                                "static unit has no [Install] instructions for persistent enablement"
                                    .into(),
                        }
                    } else {
                        ResourceState::Correct
                    }
                }
                "indirect" => ResourceState::Invalid {
                    reason:
                        "indirect unit has ambiguous enablement; declare the unit with direct install links"
                            .into(),
                },
                state @ ("generated" | "transient") => ResourceState::Invalid {
                    reason: format!("{state} unit cannot be persistently enabled or disabled"),
                },
                _ => ResourceState::Unknown {
                    reason: format!(
                        "systemctl is-enabled {} returned unrecognized state: {}",
                        self.name,
                        output_if_present(&output)
                    ),
                },
            };
        }

        let disabled = result.code == Some(1)
            && result.stdout.lines().map(str::trim).any(|state| {
                matches!(
                    state,
                    "disabled" | "linked" | "linked-runtime" | "masked" | "masked-runtime"
                )
            });
        if disabled {
            return if self.enabled {
                ResourceState::Missing
            } else {
                ResourceState::Correct
            };
        }

        if !self.enabled && is_not_found_result(result) {
            return ResourceState::Correct;
        }

        ResourceState::Unknown {
            reason: format!(
                "systemctl is-enabled {} failed ({}): {}",
                self.name,
                exit_status(result),
                output_if_present(&output)
            ),
        }
    }

    pub(super) fn alias_state(&self) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
        if !self.manager_available {
            return Ok(PlannedState::Invalid {
                reason: format!("{} is an alias. Declare the canonical unit name", self.name),
            });
        }
        let args = self.check_args(&["show", "--property=Id", "--value"])?;
        let result = self
            .executor
            .execute(CommandSpec::new("systemctl").args(&args).unchecked())?;
        let id = result.stdout.trim();
        let reason = if result.success && safe_unit_name(id) && id != self.name {
            format!("{} is an alias. Declare the canonical unit {id}", self.name)
        } else {
            format!("{} is an alias. Declare the canonical unit name", self.name)
        };
        Ok(PlannedState::Invalid { reason })
    }

    pub(super) fn thunar_settings_state(&self, script: &Path) -> ResourceResult<ResourceState> {
        let result = self.executor.execute(
            CommandSpec::new("/bin/sh")
                .arg(script.as_os_str())
                .arg("check")
                .unchecked(),
        )?;
        Ok(match result.code {
            Some(0) => ResourceState::Correct,
            Some(1) => ResourceState::Incorrect {
                current: "Thunar settings differ from the managed defaults".into(),
            },
            _ => ResourceState::Unknown {
                reason: format!(
                    "reading Thunar settings failed ({}): {}",
                    exit_status(&result),
                    output_if_present(&command_output(&result))
                ),
            },
        })
    }

    pub(super) fn marker_state_if_idle(
        &self,
        properties: &str,
    ) -> ResourceResult<Option<ResourceState>> {
        // Start history can be stale or lost when the user manager restarts.
        if self.enabled
            && self.scope == UnitScope::User
            && self.name == FIRST_LOGIN_UNIT
            && systemd_property(properties, "ActiveState") == Some("inactive")
            && let Some(home) = &self.home
        {
            let marker = home.join(DEFERRED_EXTENSIONS_MARKER);
            return Ok(Some(match deferred_extensions_state(&marker)? {
                DeferredExtensionsState::Absent => ResourceState::Correct,
                DeferredExtensionsState::Pending => ResourceState::Incorrect {
                    current: "VS Code extension provisioning is pending".into(),
                },
                DeferredExtensionsState::Invalid => ResourceState::Invalid {
                    reason: format!("{} is not a regular file", marker.display()),
                },
            }));
        }
        Ok(None)
    }
}

pub(super) fn systemd_property<'a>(properties: &'a str, key: &str) -> Option<&'a str> {
    properties
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
}

pub(super) fn runtime_state(enabled: bool, properties: &str) -> ResourceState {
    let property = |key| systemd_property(properties, key);
    let active = property("ActiveState").unwrap_or("");
    if enabled && active == "inactive" && property("ConditionResult") == Some("no") {
        return ResourceState::Incorrect {
            current: "previous start was skipped by a condition".into(),
        };
    }
    let successful_oneshot = active == "inactive"
        && property("Type") == Some("oneshot")
        && property("Result") == Some("success")
        && property("ExecMainStartTimestampMonotonic")
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|value| value > 0);
    let matches = match active {
        "active" | "reloading" | "refreshing" | "activating" => enabled,
        "inactive" | "failed" => !enabled || successful_oneshot,
        "deactivating" => false,
        _ => {
            return ResourceState::Unknown {
                reason: format!("unrecognized systemd ActiveState: {active:?}"),
            };
        }
    };
    if matches {
        ResourceState::Correct
    } else {
        ResourceState::Incorrect {
            current: format!("runtime state is {active}"),
        }
    }
}

pub(super) fn command_output(result: &crate::infra::exec::ExecResult) -> String {
    let stdout = result.stdout.trim();
    let stderr = result.stderr.trim();
    match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (false, false) => format!("{stdout}; {stderr}"),
    }
}

pub(super) fn is_not_found_result(result: &crate::infra::exec::ExecResult) -> bool {
    matches!(result.code, Some(1 | 4))
        && (result
            .stdout
            .lines()
            .map(str::trim)
            .any(|line| line == "not-found")
            || command_output(result).contains("could not be found"))
}

pub(super) fn exit_status(result: &crate::infra::exec::ExecResult) -> String {
    result.code.map_or_else(
        || "terminated by signal".to_string(),
        |code| format!("exit {code}"),
    )
}

pub(super) const fn output_if_present(output: &str) -> &str {
    if output.is_empty() {
        "no output"
    } else {
        output
    }
}
