//! Task registration: the complete set of update and remove tasks.
//!
//! All static dependency edges — both intra-domain and cross-domain — are wired
//! centrally here on [`RegisteredTask`] values, while each domain task is
//! constructed with a handle to its configuration slice from [`ConfigStore`].

use std::path::Path;
use std::sync::Arc;

use crate::app::config::store::ConfigStore;
use crate::domains::ai::agent_settings::ConfigureAgentSettings;
use crate::domains::ai::apm::{ApmPackageMode, InstallApmPackages};
use crate::domains::dotfiles::launcher::{InstallLauncher, UninstallLauncher};
use crate::domains::dotfiles::path::ConfigurePath;
use crate::domains::editors::vscode_extensions::InstallVsCodeExtensions;
use crate::domains::files::chmod::ApplyFilePermissions;
use crate::domains::files::symlinks::{InstallSymlinks, UninstallSymlinks};
use crate::domains::git::git_config::ConfigureGit;
use crate::domains::git::hooks::{InstallGitHooks, UninstallGitHooks};
use crate::domains::overlay::scripts::{ScriptTaskMode, overlay_script_tasks};
use crate::domains::packages::arch_recipes::{PreparePackageRecipes, UpdateRecipeVersions};
use crate::domains::packages::install::{
    InstallAurPackages, InstallPackages, InstallParu, PacmanInventoryCache,
};
use crate::domains::repository::update::{RepositoryUpdateSignal, UpdateRepository};
use crate::domains::shell::completions::GenerateCompletions;
use crate::domains::shell::login_shell::ConfigureShell;
use crate::domains::system::config::systemd_units::UnitScope;
use crate::domains::system::developer_mode::EnableDeveloperMode;
use crate::domains::system::registry::ApplyRegistry;
use crate::domains::system::system_files::ConfigureSystemFiles;
use crate::domains::system::systemd_units::ConfigureSystemd;
use crate::engine::{RegisteredTask, TaskId};

/// Build removal tasks from the same snapshot for discovery and execution.
pub(crate) fn remove_tasks(store: &ConfigStore, restore_missing: bool) -> Vec<RegisteredTask> {
    let mut tasks = all_remove_tasks(store, restore_missing);
    if let Some(root) = &store.aggregate.get().overlay {
        tasks.extend(overlay_script_tasks(
            store.scripts.get(),
            root,
            ScriptTaskMode::Remove,
        ));
    }
    tasks
}

/// Rebuild dynamic tasks alongside the static graph after a repository sync.
pub(crate) fn update_tasks(
    store: &ConfigStore,
    signal: &RepositoryUpdateSignal,
) -> Vec<RegisteredTask> {
    let mut tasks = update_tasks_for_run(store, signal, ApmPackageMode::UpdatePins);
    if let Some(root) = &store.aggregate.get().overlay {
        tasks.extend(overlay_script_tasks(
            store.scripts.get(),
            root,
            ScriptTaskMode::Apply,
        ));
    }
    tasks
}

/// The complete set of tasks run by the remove command.
#[must_use]
pub fn all_remove_tasks(store: &ConfigStore, restore_missing: bool) -> Vec<RegisteredTask> {
    vec![
        RegisteredTask::new(UninstallSymlinks::with_restore_missing(
            store.symlinks.clone(),
            restore_missing,
        )),
        RegisteredTask::new(UninstallGitHooks::new()),
        RegisteredTask::new(UninstallLauncher),
    ]
}

/// The complete set of tasks run by the update command.
///
/// Order within the list is arbitrary — the scheduler derives execution order
/// from the blocking and ordering edges registered here.
#[must_use]
pub fn all_update_tasks(store: &ConfigStore) -> Vec<RegisteredTask> {
    let repo_updated = RepositoryUpdateSignal::new();
    update_tasks_for_run(store, &repo_updated, ApmPackageMode::Install)
}

#[must_use]
fn update_tasks_for_run(
    store: &ConfigStore,
    repo_updated: &RepositoryUpdateSignal,
    apm_mode: ApmPackageMode,
) -> Vec<RegisteredTask> {
    use crate::infra::provisioning::{FIRST_LOGIN_UNIT, FIRST_LOGIN_UNIT_PATH};
    let pacman_inventory = PacmanInventoryCache::new();
    let package_stability = Arc::new(
        crate::domains::packages::install::package_stability_requirement_with_cache(
            store.packages.clone(),
            Some(pacman_inventory.clone()),
        ),
    );
    let package_waiver_ids = &[
        TaskId::of::<InstallPackages>(),
        TaskId::of::<InstallAurPackages>(),
    ];
    let mut systemd_ordering = package_waiver_ids.to_vec();
    systemd_ordering.push(TaskId::of::<InstallSymlinks>());
    let enables_first_login =
        store.units.get().iter().any(|unit| {
            unit.enabled && unit.scope == UnitScope::User && unit.name == FIRST_LOGIN_UNIT
        });
    if enables_first_login {
        systemd_ordering.push(TaskId::of::<InstallLauncher>());
    }
    let mut extension_ordering = package_waiver_ids.to_vec();
    let first_login_profile = (enables_first_login
        && store.symlinks.get().iter().any(|link| {
            use crate::domains::files::config::symlinks::{path_identity, target_identity};
            target_identity(link) == path_identity(Path::new(FIRST_LOGIN_UNIT_PATH))
        }))
    .then(|| {
        extension_ordering.push(TaskId::of::<ConfigureSystemd>());
        store.aggregate.get().profile.name.clone()
    });

    vec![
        RegisteredTask::new(EnableDeveloperMode),
        RegisteredTask::new(UpdateRepository::new(repo_updated.clone())),
        RegisteredTask::new(ConfigureGit::new(store.git_settings.clone())),
        RegisteredTask::new(ConfigureAgentSettings::new(store.agent_settings.clone())),
        RegisteredTask::new(InstallGitHooks::new()).after::<UpdateRepository>(),
        RegisteredTask::new(GenerateCompletions::new(
            || crate::app::completion::registration(clap_complete::Shell::Zsh),
            || crate::app::completion::registration(clap_complete::Shell::PowerShell),
        ))
        .after::<UpdateRepository>(),
        RegisteredTask::new(
            InstallPackages::new(store.packages.clone())
                .with_inventory_cache(pacman_inventory.clone()),
        ),
        RegisteredTask::new(InstallParu::new().with_inventory_cache(pacman_inventory.clone()))
            .after::<InstallPackages>(),
        RegisteredTask::new(
            InstallAurPackages::new(store.packages.clone()).with_inventory_cache(pacman_inventory),
        )
        .requires::<InstallParu>()
        .after::<PreparePackageRecipes>(),
        RegisteredTask::new(PreparePackageRecipes::new(store.paru_base.clone()))
            .after::<UpdateRecipeVersions>(),
        RegisteredTask::new(UpdateRecipeVersions).after::<InstallPackages>(),
        RegisteredTask::new(InstallSymlinks::new(store.symlinks.clone()))
            .after::<EnableDeveloperMode>(),
        RegisteredTask::new(ApplyFilePermissions::new(store.chmod.clone()))
            .requires::<InstallSymlinks>(),
        RegisteredTask::new(ConfigureShell::new(store.login_shells.clone()))
            .after::<InstallPackages>(),
        RegisteredTask::new(ConfigureSystemFiles::new(store.system_files.clone()))
            .after::<InstallPackages>(),
        RegisteredTask::new(ConfigureSystemd::new(store.units.clone()))
            .after_ids(systemd_ordering)
            .waive_ordering_when(package_waiver_ids, Arc::clone(&package_stability)),
        RegisteredTask::new(ApplyRegistry::new(store.registry.clone())),
        RegisteredTask::new(
            InstallVsCodeExtensions::new(store.vscode_extensions.clone())
                .with_first_login_profile(first_login_profile),
        )
        .after_ids(extension_ordering)
        .waive_ordering_when(package_waiver_ids, Arc::clone(&package_stability)),
        RegisteredTask::new(
            InstallApmPackages::new(store.apm_fragments.clone(), apm_mode)
                .with_inactive_fragments(store.inactive_apm_fragments.clone()),
        )
        .requires::<InstallSymlinks>()
        .after_ids(package_waiver_ids.iter().cloned())
        .waive_ordering_when(package_waiver_ids, Arc::clone(&package_stability)),
        RegisteredTask::new(InstallLauncher),
        RegisteredTask::new(ConfigurePath).requires::<InstallLauncher>(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::system::config::systemd_units::SystemdUnit;
    use crate::test_helpers::empty_config;
    use std::path::PathBuf;

    fn test_params() -> ConfigStore {
        ConfigStore::from_config(empty_config(PathBuf::from("/tmp")))
    }

    fn assert_exact_edges(
        tasks: &[RegisteredTask],
        kind: &str,
        expected: &[(&str, &[TaskId])],
        extract: impl Fn(&RegisteredTask) -> Vec<TaskId>,
    ) {
        for &(selector, deps) in expected {
            let task = tasks
                .iter()
                .find(|t| t.selector() == selector)
                .unwrap_or_else(|| panic!("missing task '{selector}'"));
            assert_eq!(extract(task), deps, "{kind} dependencies for {selector}");
        }
        for task in tasks {
            if !expected
                .iter()
                .any(|(selector, _)| *selector == task.selector())
            {
                assert!(
                    extract(task).is_empty(),
                    "unexpected {kind} dependency on {}",
                    task.selector()
                );
            }
        }
    }

    #[test]
    fn all_static_blocking_ordering_and_conditional_edges_are_registered() {
        let tasks = all_update_tasks(&test_params());
        let package_waivers = [
            TaskId::of::<InstallPackages>(),
            TaskId::of::<InstallAurPackages>(),
        ];

        assert_exact_edges(
            &tasks,
            "blocking",
            &[
                ("aur", &[TaskId::of::<InstallParu>()]),
                ("permissions", &[TaskId::of::<InstallSymlinks>()]),
                ("apm", &[TaskId::of::<InstallSymlinks>()]),
                ("path", &[TaskId::of::<InstallLauncher>()]),
            ],
            |task| task.dependencies().to_vec(),
        );
        assert_exact_edges(
            &tasks,
            "ordering",
            &[
                ("git-hooks", &[TaskId::of::<UpdateRepository>()]),
                ("completions", &[TaskId::of::<UpdateRepository>()]),
                ("paru", &[TaskId::of::<InstallPackages>()]),
                ("aur", &[TaskId::of::<PreparePackageRecipes>()]),
                ("recipes", &[TaskId::of::<UpdateRecipeVersions>()]),
                ("recipe-versions", &[TaskId::of::<InstallPackages>()]),
                ("symlinks", &[TaskId::of::<EnableDeveloperMode>()]),
                ("login-shell", &[TaskId::of::<InstallPackages>()]),
                ("system-files", &[TaskId::of::<InstallPackages>()]),
                (
                    "systemd",
                    &[
                        TaskId::of::<InstallPackages>(),
                        TaskId::of::<InstallAurPackages>(),
                        TaskId::of::<InstallSymlinks>(),
                    ],
                ),
                ("vscode", &package_waivers),
                ("apm", &package_waivers),
            ],
            |task| task.ordering_dependencies().to_vec(),
        );
        assert_exact_edges(
            &tasks,
            "conditional ordering waiver",
            &[
                ("systemd", &package_waivers),
                ("vscode", &package_waivers),
                ("apm", &package_waivers),
            ],
            RegisteredTask::conditional_ordering_ids,
        );
    }

    #[test]
    fn systemd_waits_for_launcher_only_to_enable_the_first_login_user_service() {
        for (scope, enabled, name, waits) in [
            (UnitScope::User, true, "dotfiles-first-login.service", true),
            (
                UnitScope::User,
                false,
                "dotfiles-first-login.service",
                false,
            ),
            (
                UnitScope::System,
                true,
                "dotfiles-first-login.service",
                false,
            ),
            (UnitScope::User, true, "other.service", false),
        ] {
            let mut config = empty_config(PathBuf::from("/tmp"));
            config.units = vec![SystemdUnit {
                name: name.into(),
                scope: scope.clone(),
                graphical: false,
                enabled,
            }];
            let tasks = all_update_tasks(&ConfigStore::from_config(config));
            let systemd = tasks
                .iter()
                .find(|task| task.selector() == "systemd")
                .unwrap();
            let launcher = TaskId::of::<InstallLauncher>();
            assert_eq!(
                systemd.ordering_dependencies().contains(&launcher),
                waits,
                "{name} ({scope:?}, enabled={enabled})"
            );
            assert!(!systemd.dependencies().contains(&launcher));
        }
    }

    #[test]
    fn custom_package_tasks_precede_aur_without_coupling_apm_to_installation() {
        let tasks = all_update_tasks(&test_params());
        let find = |selector: &str| tasks.iter().find(|t| t.selector() == selector).unwrap();
        assert!(
            find("aur")
                .ordering_dependencies()
                .contains(&TaskId::of::<PreparePackageRecipes>())
        );
        assert!(
            find("recipes")
                .ordering_dependencies()
                .contains(&TaskId::of::<UpdateRecipeVersions>())
        );
        assert!(
            find("recipe-versions")
                .ordering_dependencies()
                .contains(&TaskId::of::<InstallPackages>()),
            "release discovery must wait for packages that supply curl"
        );
        assert!(
            !find("apm")
                .dependencies()
                .contains(&TaskId::of::<UpdateRecipeVersions>())
        );
        assert!(
            !find("apm")
                .dependencies()
                .contains(&TaskId::of::<PreparePackageRecipes>())
        );
    }

    #[test]
    fn extension_deferral_requires_both_the_first_login_service_and_its_managed_link() {
        use crate::domains::files::config::symlinks::Symlink;
        use crate::infra::provisioning::{FIRST_LOGIN_UNIT, FIRST_LOGIN_UNIT_PATH};

        for (enabled, linked) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut config = empty_config(PathBuf::from("/tmp"));
            config.units = vec![SystemdUnit {
                name: FIRST_LOGIN_UNIT.into(),
                scope: UnitScope::User,
                graphical: false,
                enabled,
            }];
            if linked {
                config.symlinks = vec![Symlink {
                    source: "fixture.service".into(),
                    target: Some(FIRST_LOGIN_UNIT_PATH.into()),
                    allow_external_target: false,
                    origin: None,
                }];
            }
            let tasks = all_update_tasks(&ConfigStore::from_config(config));
            let extensions = tasks
                .iter()
                .find(|task| task.selector() == "vscode")
                .unwrap();
            assert_eq!(
                extensions
                    .ordering_dependencies()
                    .contains(&TaskId::of::<ConfigureSystemd>()),
                enabled && linked,
                "enabled={enabled}, linked={linked}"
            );
        }
    }

    #[test]
    fn completion_task_installs_the_registration_for_the_target_shell() {
        use crate::infra::platform::Os;
        use crate::test_helpers::ContextBuilder;
        use clap_complete::Shell;

        let tasks = all_update_tasks(&test_params());
        let task = tasks
            .iter()
            .find(|task| task.selector() == "completions")
            .unwrap();
        for (os, shell, destination) in [
            (
                Os::Windows,
                Shell::PowerShell,
                "home/.config/powershell/profile.d/dotfiles-completions.ps1",
            ),
            (
                Os::Linux,
                Shell::Zsh,
                "repo/symlinks/config/zsh/completions/_dotfiles",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let ctx = ContextBuilder::new(dir.path().join("repo"))
                .os(os)
                .build()
                .with_home(dir.path().join("home"));
            crate::test_helpers::assert_task_changed(&task.run(&ctx).unwrap());
            assert_eq!(
                std::fs::read_to_string(dir.path().join(destination)).unwrap(),
                crate::app::completion::registration(shell)
            );
        }
    }

    #[test]
    fn update_mode_builds_one_apm_task() {
        let store = test_params();
        let repo_updated = RepositoryUpdateSignal::new();
        let tasks = update_tasks_for_run(&store, &repo_updated, ApmPackageMode::UpdatePins);

        assert_eq!(
            tasks.iter().filter(|task| task.selector() == "apm").count(),
            1,
            "update mode should select one mode-aware APM task"
        );
    }
}
