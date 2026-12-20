use anyhow::Result;

use crate::domains::packages::resources::package::PackageManager;
use crate::engine::{Context, Requirement, RequirementState, TaskStats};
use crate::infra::logging::OutputExt as _;

use super::{InventoryPhase, PacmanInventoryCache, query_installed_with_cache};

#[derive(Debug, Clone)]
pub(super) struct PackageInstallPlan<'a> {
    pub(super) missing: Vec<&'a str>,
    pub(super) already_ok: usize,
    pub(super) unavailable: Vec<(&'a str, String)>,
}

impl PackageInstallPlan<'_> {
    pub(super) fn report_unavailable(&self, ctx: &Context) {
        for (name, reason) in &self.unavailable {
            ctx.log().warn(format!(
                "custom package {name} unavailable; refusing AUR fallback: {reason}"
            ));
        }
    }

    pub(super) fn base_stats(&self) -> TaskStats {
        TaskStats::new()
            .with_already_ok(u32::try_from(self.already_ok).unwrap_or(u32::MAX))
            .with_failed(u32::try_from(self.unavailable.len()).unwrap_or(u32::MAX))
    }

    pub(super) fn preview_stats(&self) -> TaskStats {
        self.base_stats()
            .with_changed(u32::try_from(self.missing.len()).unwrap_or(u32::MAX))
    }
}

/// Resolve the package manager for native (non-AUR) installs based on platform
/// and tool availability.
///
/// The resolved manager is passed to installation without a second lookup.
pub(super) fn native_manager_requirement() -> Requirement<'static, PackageManager> {
    Requirement::new("native-package-manager", |ctx, _| {
        let manager = if ctx.platform().uses_pacman() {
            PackageManager::Pacman
        } else if ctx.platform().is_windows() {
            PackageManager::Winget
        } else {
            return Ok(RequirementState::unsatisfied(
                "native package installation requires Arch Linux or Windows",
            ));
        };
        ctx.log().debug(format!("using {manager} package manager"));
        Ok(if ctx.which(manager.name()) {
            RequirementState::Satisfied(manager)
        } else {
            RequirementState::unsatisfied(format!("{manager} not found"))
        })
    })
}

/// Predict whether an install of `packages` via `manager` will require sudo.
///
/// Returns `false` (no sudo prompt) when:
/// - the manager tool is missing,
/// - the package list is empty, or
/// - the installed-packages query fails (we cannot prove anything is missing).
///
/// Otherwise returns `true` iff at least one configured package is not yet
/// installed — i.e. a sudo-using install command will actually run.
pub(super) fn predict_sudo(
    ctx: &Context,
    manager: PackageManager,
    packages: &[&str],
    inventory_cache: Option<&PacmanInventoryCache>,
) -> bool {
    if !ctx.which(manager.name()) || packages.is_empty() {
        return false;
    }
    let Ok(installed) = query_installed_with_cache(
        inventory_cache,
        InventoryPhase::Assessment,
        manager,
        ctx.executor(),
    ) else {
        return false;
    };
    packages
        .iter()
        .any(|name| !installed.contains_package(name))
}

pub(super) fn build_install_plan<'a>(
    ctx: &Context,
    packages: &[&'a str],
    manager: PackageManager,
    inventory_cache: Option<&PacmanInventoryCache>,
) -> Result<PackageInstallPlan<'a>> {
    ctx.trace_fmt(|| {
        format!(
            "batch-checking {} packages with a single query",
            packages.len()
        )
    });

    let installed = query_installed_with_cache(
        inventory_cache,
        InventoryPhase::Execution,
        manager,
        ctx.executor(),
    )?;
    let unavailable_custom = if manager == PackageManager::Paru {
        super::super::arch_recipes::unavailable_packages(ctx, |name| {
            !installed.contains_package(name) && packages.contains(&name)
        })?
    } else {
        std::collections::BTreeMap::new()
    };
    let mut unavailable = Vec::new();
    let mut missing = Vec::new();
    let mut already_ok = 0usize;

    for &name in packages {
        // Use the package manager's host configuration, including repository
        // selection and policies such as IgnorePkg, for the whole transaction.
        if installed.contains_package(name) {
            ctx.debug_fmt(|| format!("ok {}", manager.description(name)));
            already_ok = already_ok.saturating_add(1);
        } else if let Some(reason) = unavailable_custom.get(name) {
            unavailable.push((name, reason.clone()));
        } else {
            missing.push(name);
        }
    }

    Ok(PackageInstallPlan {
        missing,
        already_ok,
        unavailable,
    })
}
