//! Tasks: install system packages.

use anyhow::Result;

use crate::domains::packages::config::packages::Package;
use crate::domains::packages::resources::package::PackageManager;
use crate::engine::{Context, Task, TaskMeta, TaskResult, process_operation, process_requirement};
use crate::infra::ConfigHandle;

mod cache;
mod operations;
mod paru;
mod planning;

#[cfg(test)]
pub(crate) use cache::package_stability_requirement;
use cache::{InventoryPhase, check_paru_health_with_cache, query_installed_with_cache};
pub(crate) use cache::{PacmanInventoryCache, package_stability_requirement_with_cache};
#[cfg(test)]
use operations::run_paru_install;
use operations::{PackageInstallOperation, run_paru_install_with_cache};
use paru::ParuHealth;
use planning::{native_manager_requirement, predict_sudo};

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

// Keep distinct concrete task types for graph identity and persistent log keys.
macro_rules! package_task {
    ($task:ident, $kind:ident, $name:literal, $selector:literal) => {
        #[doc = concat!("Install ", $name, ".")]
        #[derive(Debug)]
        pub struct $task {
            config: ConfigHandle<Vec<Package>>,
            inventory_cache: Option<PacmanInventoryCache>,
        }

        impl $task {
            /// Construct this task with its configuration handle.
            #[must_use]
            pub const fn new(config: ConfigHandle<Vec<Package>>) -> Self {
                Self {
                    config,
                    inventory_cache: None,
                }
            }

            #[must_use]
            pub(crate) fn with_inventory_cache(mut self, cache: PacmanInventoryCache) -> Self {
                self.inventory_cache = Some(cache);
                self
            }
        }

        impl Task for $task {
            fn meta(&self) -> TaskMeta<'_> {
                TaskMeta::new($name).with_selector($selector)
            }

            fn applies_to(&self, platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
                let kind = PackageTaskKind::$kind;
                (!kind.is_aur() || platform.supports_aur())
                    && self
                        .config
                        .get()
                        .iter()
                        .any(|package| kind.includes(package))
            }

            fn needs_elevation(&self, ctx: &Context) -> bool {
                PackageTaskKind::$kind.needs_elevation(
                    ctx,
                    self.config.get(),
                    self.inventory_cache.as_ref(),
                )
            }

            fn run(&self, ctx: &Context) -> Result<TaskResult> {
                PackageTaskKind::$kind.run(ctx, self.config.get(), self.inventory_cache.as_ref())
            }
        }
    };
}

package_task!(InstallPackages, Native, "Packages", "packages");
package_task!(InstallAurPackages, Aur, "AUR packages", "aur");

#[derive(Clone, Copy)]
enum PackageTaskKind {
    Native,
    Aur,
}

impl PackageTaskKind {
    const fn is_aur(self) -> bool {
        matches!(self, Self::Aur)
    }

    const fn includes(self, package: &Package) -> bool {
        package.is_aur == self.is_aur()
    }

    fn select(self, packages: &[Package]) -> Vec<&str> {
        packages
            .iter()
            .filter(|p| self.includes(p))
            .map(|p| p.name.as_str())
            .collect()
    }

    fn needs_elevation(
        self,
        ctx: &Context,
        packages: &[Package],
        inventory_cache: Option<&PacmanInventoryCache>,
    ) -> bool {
        let platform = ctx.platform();
        let (supported, manager) = match self {
            Self::Native => (platform.uses_pacman(), PackageManager::Pacman),
            Self::Aur => (platform.supports_aur(), PackageManager::Paru),
        };
        supported && predict_sudo(ctx, manager, &self.select(packages), inventory_cache)
    }

    fn run(
        self,
        ctx: &Context,
        packages: &[Package],
        inventory_cache: Option<&PacmanInventoryCache>,
    ) -> Result<TaskResult> {
        let selected = self.select(packages);
        if selected.is_empty() {
            let reason = match self {
                Self::Native => "no packages to install",
                Self::Aur => "no AUR packages",
            };
            return Ok(TaskResult::NotApplicable(reason.to_string()));
        }

        let count = selected.len();
        let install = |manager| {
            process_operation(
                ctx,
                &PackageInstallOperation {
                    packages: &selected,
                    manager,
                    inventory_cache,
                },
            )
        };
        if !self.is_aur() {
            ctx.trace_fmt(|| format!("{count} non-AUR packages to process"));
            return process_requirement(ctx, &native_manager_requirement(), install);
        }
        // A preview cannot require a helper that bootstrap only planned to install.
        if !ctx.dry_run() {
            let path = match check_paru_health_with_cache(
                inventory_cache,
                InventoryPhase::Execution,
                ctx.executor(),
            )? {
                ParuHealth::Healthy { path, .. } => path,
                ParuHealth::Missing { reason } => {
                    anyhow::bail!("paru became unavailable after bootstrap validation: {reason}")
                }
                ParuHealth::Broken { path, reason } => anyhow::bail!(
                    "PATH-selected paru executable {} failed after bootstrap validation: {reason}",
                    path.display()
                ),
            };
            ctx.debug_fmt(|| format!("using validated paru executable: {}", path.display()));
            ctx.debug_fmt(|| format!("checking {count} AUR packages"));
        }
        install(PackageManager::Paru)
    }
}

/// Install paru AUR helper.
#[derive(Debug, Default)]
pub(crate) struct InstallParu {
    inventory_cache: Option<PacmanInventoryCache>,
}

impl InstallParu {
    /// Construct the paru installation task.
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            inventory_cache: None,
        }
    }

    /// Share a per-run pacman inventory cache so paru builds invalidate it.
    #[must_use]
    pub(crate) fn with_inventory_cache(mut self, cache: PacmanInventoryCache) -> Self {
        self.inventory_cache = Some(cache);
        self
    }
}

impl Task for InstallParu {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Paru").with_selector("paru")
    }

    fn applies_to(&self, platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
        platform.uses_pacman()
    }

    fn needs_elevation(&self, ctx: &Context) -> bool {
        // makepkg -si calls sudo internally to install the built package
        ctx.platform().uses_pacman()
            && matches!(
                check_paru_health_with_cache(
                    self.inventory_cache.as_ref(),
                    InventoryPhase::Assessment,
                    ctx.executor(),
                ),
                Ok(ParuHealth::Missing { .. } | ParuHealth::Broken { .. })
            )
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        run_paru_install_with_cache(ctx, &std::env::temp_dir(), self.inventory_cache.as_ref())
    }
}

#[cfg(test)]
mod tests;
