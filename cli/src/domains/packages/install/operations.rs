//! Convergence operations for package installation and paru bootstrapping.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::domains::packages::config::packages::Package;
use crate::domains::packages::resources::package::{
    PackageManager, PackageResource, install_missing_packages,
};
use crate::engine::Resource as _;
use crate::engine::{
    BatchCompletion, BatchReport, Context, Operation, OperationState, TaskResult, TaskStats,
    process_operation,
};
use crate::infra::exec::ExecError;
use crate::infra::logging::OutputExt as _;

use super::cache::{InventoryPhase, PacmanInventoryCache, check_paru_health_with_cache};
use super::paru::{ParuHealth, build_paru, check_prerequisites, clone_paru_from_aur};
use super::planning::{PackageInstallPlan, build_install_plan};

#[cfg(test)]
pub(super) fn run_paru_install(ctx: &Context, build_root: &Path) -> Result<TaskResult> {
    run_paru_install_with_cache(ctx, build_root, None)
}

pub(super) fn run_paru_install_with_cache(
    ctx: &Context,
    build_root: &Path,
    inventory_cache: Option<&PacmanInventoryCache>,
) -> Result<TaskResult> {
    process_operation(
        ctx,
        &ParuInstallOperation {
            build_root,
            inventory_cache,
        },
    )
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ParuInstallOperation<'a> {
    pub(super) build_root: &'a Path,
    pub(super) inventory_cache: Option<&'a PacmanInventoryCache>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParuInstallPlan {
    Install {
        reason: String,
    },
    Rebuild {
        path: std::path::PathBuf,
        reason: String,
    },
}

impl ParuInstallPlan {
    const fn action(&self) -> &'static str {
        match self {
            Self::Install { .. } => "install",
            Self::Rebuild { .. } => "rebuild",
        }
    }

    const fn completed_action(&self) -> &'static str {
        match self {
            Self::Install { .. } => "installed",
            Self::Rebuild { .. } => "rebuilt",
        }
    }
}

impl Operation for ParuInstallOperation<'_> {
    type Plan = ParuInstallPlan;

    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>> {
        match check_paru_health_with_cache(
            self.inventory_cache,
            InventoryPhase::Execution,
            ctx.executor(),
        )? {
            ParuHealth::Missing { reason } => {
                ctx.log().debug(format!("paru status: missing · {reason}"));
                Ok(OperationState::needs_run(ParuInstallPlan::Install {
                    reason,
                }))
            }
            ParuHealth::Healthy {
                path,
                package,
                version,
            } => {
                ctx.log().debug(format!(
                    "paru status: healthy · target package {package} · executable {} · {version}",
                    path.display()
                ));
                Ok(OperationState::Complete)
            }
            ParuHealth::Broken { path, reason } => {
                ctx.log().warn(format!(
                    "paru status: broken · executable {} · {reason}",
                    path.display()
                ));
                Ok(OperationState::needs_run(ParuInstallPlan::Rebuild {
                    path,
                    reason,
                }))
            }
        }
    }

    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        match plan {
            ParuInstallPlan::Install { reason } => ctx.log().action(
                "install",
                "missing paru from AUR source",
                true,
                &format!("install missing paru from AUR source · {reason}"),
            ),
            ParuInstallPlan::Rebuild { path, reason } => ctx.log().action(
                "rebuild",
                "broken paru from AUR source",
                true,
                &format!(
                    "rebuild broken paru from AUR source · executable {} · {reason}",
                    path.display()
                ),
            ),
        }
        Ok(TaskStats::changed().finish())
    }

    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        match plan {
            ParuInstallPlan::Install { reason } => ctx.log().debug(format!(
                "paru install attempted · missing from target · {reason}"
            )),
            ParuInstallPlan::Rebuild { path, reason } => ctx.log().debug(format!(
                "paru rebuild attempted · executable {} · {reason}",
                path.display()
            )),
        }
        check_prerequisites(ctx)?;
        let guard = crate::infra::fs::PrivateTempDir::create(self.build_root, "paru-build")
            .context("reserving paru build directory")?;
        clone_paru_from_aur(ctx, guard.path())?;
        if let Some(cache) = self.inventory_cache {
            cache.invalidate();
        }
        build_paru(ctx, guard.path())
            .with_context(|| format!("paru {} attempt failed", plan.action()))?;

        match check_paru_health_with_cache(
            self.inventory_cache,
            InventoryPhase::Execution,
            ctx.executor(),
        )? {
            ParuHealth::Healthy {
                path,
                package,
                version,
            } => ctx.log().action(
                plan.action(),
                "paru",
                false,
                &format!(
                    "{} paru · target validated · package {package} · executable {} · {version}",
                    plan.action(),
                    path.display()
                ),
            ),
            ParuHealth::Missing { reason } => anyhow::bail!(
                "paru {} completed but the target package was not found during validation: {reason}",
                plan.action()
            ),
            ParuHealth::Broken { path, reason } => anyhow::bail!(
                "paru {} completed but target executable {} failed validation: {reason}",
                plan.action(),
                path.display()
            ),
        }

        // Run log only: the status row already reports the completed action.
        ctx.log().trace(format!(
            "paru {} and validated successfully",
            plan.completed_action()
        ));
        Ok(TaskStats::changed_with_message(format!("{} paru", plan.completed_action())).finish())
    }
}

#[derive(Debug)]
pub(super) struct PackageInstallOperation {
    pub(super) packages: Vec<Package>,
    pub(super) manager: PackageManager,
    pub(super) inventory_cache: Option<PacmanInventoryCache>,
}

impl PackageInstallOperation {
    pub(super) const fn new(packages: Vec<Package>, manager: PackageManager) -> Self {
        Self {
            packages,
            manager,
            inventory_cache: None,
        }
    }

    pub(super) fn with_inventory_cache(
        mut self,
        inventory_cache: Option<PacmanInventoryCache>,
    ) -> Self {
        self.inventory_cache = inventory_cache;
        self
    }

    fn plan(&self, ctx: &Context) -> Result<PackageInstallPlan> {
        build_install_plan(
            ctx,
            &self.packages,
            self.manager,
            self.inventory_cache.as_ref(),
        )
    }
}

impl Operation for PackageInstallOperation {
    type Plan = PackageInstallPlan;

    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>> {
        let plan = self.plan(ctx)?;
        if plan.missing.is_empty() && plan.unavailable.is_empty() {
            Ok(OperationState::Complete)
        } else {
            Ok(OperationState::needs_run(plan))
        }
    }

    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        plan.report_unavailable(ctx);
        if self.manager == PackageManager::Pacman && !plan.missing.is_empty() {
            ctx.log().warn(
                "Installing missing packages with pacman -Syu will sync package databases and may upgrade other installed packages.",
            );
        }
        for resource in &plan.missing {
            let description = resource.description();
            ctx.log().action(
                "install",
                &description,
                true,
                &format!("install {description}"),
            );
        }
        Ok(plan.preview_stats().finish())
    }

    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        plan.report_unavailable(ctx);
        if plan.missing.is_empty() {
            return Ok(plan.base_stats().finish());
        }
        ctx.log().debug(format!(
            "installing {} missing packages",
            plan.missing.len()
        ));
        let missing_refs: Vec<&PackageResource> = plan.missing.iter().collect();
        // Name packages before their batch or individual install starts;
        // slow installs and Windows UAC prompts otherwise hide the active work.
        let progress = |package: &str| {
            ctx.log()
                .action("install", package, false, &format!("install {package}"));
        };
        if let Some(cache) = &self.inventory_cache
            && matches!(self.manager, PackageManager::Pacman | PackageManager::Paru)
        {
            cache.invalidate();
        }
        let report = match install_missing_packages(
            self.manager,
            &missing_refs,
            ctx.executor(),
            &progress,
        ) {
            Ok(report) => report,
            Err(mut e) => {
                if let Some(report) = e.downcast_mut::<BatchReport>() {
                    report.merge_stats(&plan.base_stats());
                    return Err(e);
                }
                if e.downcast_ref::<ExecError>()
                    .is_some_and(ExecError::is_cancelled)
                {
                    let base_stats = plan.base_stats();
                    let completion = if base_stats.failed_count() > 0 {
                        BatchCompletion::Failed
                    } else {
                        BatchCompletion::Interrupted
                    };
                    return Err(e.context(BatchReport::new(
                        base_stats,
                        completion,
                        u32::try_from(plan.missing.len()).unwrap_or(u32::MAX),
                        0,
                    )));
                }
                ctx.log()
                    .debug(format!("{} install error details: {e:#}", self.manager));
                let reason = format!(
                    "{} install failed: {}",
                    self.manager,
                    crate::engine::concise_failure(&e)
                );
                ctx.log().warn(&reason);
                let stats = TaskStats::from_counts(
                    0,
                    plan.base_stats().already_ok_count(),
                    0,
                    u32::try_from(plan.missing.len() + plan.unavailable.len()).unwrap_or(u32::MAX),
                );
                return Ok(stats.finish());
            }
        };

        for package in report.pending_reboot() {
            ctx.log().warn(format!(
                "{package} requires a reboot to finish installing; reboot before retrying dependent tasks"
            ));
        }
        for failure in report.failures() {
            ctx.log().warn(format!(
                "failed to install {} with {}: {}",
                failure.package, self.manager, failure.reason
            ));
        }

        let mut stats = plan.base_stats();
        stats.merge(&report.stats());

        if report.has_failures() {
            ctx.log().warn(format!(
                "{} package install(s) failed",
                report.failures().len()
            ));
        }

        Ok(stats.finish())
    }
}
