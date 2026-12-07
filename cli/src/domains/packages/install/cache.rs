//! Shared per-run pacman inventory and paru health cache.

use std::sync::{Arc, Mutex};

use anyhow::Result;

use crate::domains::packages::config::packages::Package;
use crate::domains::packages::resources::package::{
    InstalledPackages, PackageManager, get_installed_packages,
};
use crate::engine::{Context, Requirement, RequirementState};
use crate::infra::ConfigHandle;
use crate::infra::exec::Executor;

use super::paru::{
    ParuHealth, check_paru_health, check_paru_health_with_cache as probe_paru_health,
};

/// Execution phase owning a cached `pacman -Q` snapshot.
///
/// Assessment probes share one snapshot; entering task execution refreshes
/// once so external package changes made between assessment and execution are
/// observed while sibling execution tasks still share a single query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InventoryPhase {
    /// Pre-execution elevation and ordering-requirement probes.
    Assessment,
    /// Task execution planning (`InstallPackages` / `InstallAurPackages`).
    Execution,
}

#[derive(Debug, Default)]
struct PacmanInventoryState {
    installed: Option<(InventoryPhase, InstalledPackages)>,
    paru_health: Option<(InventoryPhase, ParuHealth)>,
}

/// Shared per-run cache for `pacman -Q` installed-package snapshots and `paru`
/// health probes.
///
/// Shared across `InstallPackages`, `InstallParu`, `InstallAurPackages`, and
/// package-stability requirements within one command run. Assessment probes
/// share one snapshot; entering execution refreshes once so external changes
/// made after assessment are visible, and any package mutation invalidates
/// both snapshots immediately before running.
#[derive(Debug, Default, Clone)]
pub(crate) struct PacmanInventoryCache(Arc<Mutex<PacmanInventoryState>>);

impl PacmanInventoryCache {
    /// Create an empty cache for a single command run.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Return the cached `pacman -Q` snapshot for `phase`, querying once on a
    /// miss or phase transition without holding the mutex across subprocess
    /// execution.
    pub(super) fn query(
        &self,
        phase: InventoryPhase,
        manager: PackageManager,
        executor: &dyn Executor,
    ) -> Result<InstalledPackages> {
        if !matches!(manager, PackageManager::Pacman | PackageManager::Paru) {
            return get_installed_packages(manager, executor);
        }
        let cached = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .installed
            .as_ref()
            .filter(|(cached_phase, _)| *cached_phase == phase)
            .map(|(_, installed)| installed.clone());
        if let Some(cached) = cached {
            return Ok(cached);
        }
        let queried = get_installed_packages(PackageManager::Pacman, executor)?;
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .installed = Some((phase, queried.clone()));
        Ok(queried)
    }

    /// Return the cached `paru` health status for `phase`, probing once on a
    /// miss or phase transition without holding the mutex across subprocess
    /// execution. Probe errors are never cached.
    fn paru_health(&self, phase: InventoryPhase, executor: &dyn Executor) -> Result<ParuHealth> {
        let cached = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .paru_health
            .as_ref()
            .filter(|(cached_phase, _)| *cached_phase == phase)
            .map(|(_, health)| health.clone());
        if let Some(cached) = cached {
            return Ok(cached);
        }
        let probed = probe_paru_health(executor, Some(self), phase)?;
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .paru_health = Some((phase, probed.clone()));
        Ok(probed)
    }

    /// Drop cached snapshots so the next query reads live pacman and `paru` state.
    pub(crate) fn invalidate(&self) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.installed = None;
        state.paru_health = None;
    }
}

pub(super) fn query_installed_with_cache(
    cache: Option<&PacmanInventoryCache>,
    phase: InventoryPhase,
    manager: PackageManager,
    executor: &dyn Executor,
) -> Result<InstalledPackages> {
    cache.map_or_else(
        || get_installed_packages(manager, executor),
        |cache| cache.query(phase, manager, executor),
    )
}

pub(super) fn check_paru_health_with_cache(
    cache: Option<&PacmanInventoryCache>,
    phase: InventoryPhase,
    executor: &dyn Executor,
) -> Result<ParuHealth> {
    cache.map_or_else(
        || check_paru_health(executor),
        |cache| cache.paru_health(phase, executor),
    )
}

/// Prove selected package work cannot invalidate a consumer's observed inputs.
#[cfg(test)]
pub(crate) fn package_stability_requirement(
    packages: ConfigHandle<Vec<Package>>,
) -> Requirement<'static> {
    package_stability_requirement_with_cache(packages, None)
}

/// Prove selected package work cannot invalidate a consumer's observed inputs,
/// reusing a shared per-run pacman inventory cache when provided.
pub(crate) fn package_stability_requirement_with_cache(
    packages: ConfigHandle<Vec<Package>>,
    inventory_cache: Option<PacmanInventoryCache>,
) -> Requirement<'static> {
    Requirement::new("package-inputs-stable", move |ctx, _| {
        check_package_stability(ctx, packages.get(), inventory_cache.as_ref())
    })
}

fn check_package_stability(
    ctx: &Context,
    packages: &[Package],
    inventory_cache: Option<&PacmanInventoryCache>,
) -> Result<RequirementState<()>> {
    if !ctx.platform().uses_pacman() || !ctx.which("pacman") {
        return Ok(RequirementState::unsatisfied(
            "package stability requires a supported pacman inventory",
        ));
    }
    let installed = query_installed_with_cache(
        inventory_cache,
        InventoryPhase::Assessment,
        PackageManager::Pacman,
        ctx.executor(),
    )?;
    if packages
        .iter()
        .any(|package| !installed.contains_package(&package.name))
    {
        return Ok(RequirementState::unsatisfied(
            "configured packages still need installation",
        ));
    }
    Ok(
        match check_paru_health_with_cache(
            inventory_cache,
            InventoryPhase::Assessment,
            ctx.executor(),
        )? {
            ParuHealth::Healthy { .. } => RequirementState::Satisfied(()),
            ParuHealth::Missing { reason } | ParuHealth::Broken { reason, .. } => {
                RequirementState::unsatisfied(reason)
            }
        },
    )
}
