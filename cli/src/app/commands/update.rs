//! Update command implementation.
use anyhow::Result;
use std::collections::HashSet;
use std::sync::Arc;

use super::execution::BoundaryAction;
use super::{CommandRunner, InterruptInstaller, RuntimePolicy};
use crate::app::cli::UpdateOpts;
use crate::app::filter::{filter_owned_tasks, resolve_filters, task_matches_filter};
use crate::domains::ai::apm::ApmPackageMode;
use crate::domains::repository::update::{RepositoryUpdateSignal, UpdateRepository};
use crate::engine::{Task, TaskId};
use crate::infra::logging::Logger;
use crate::infra::logging::OutputExt as _;

/// Run the update command.
///
/// Converges the system to the declared state and advances eligible locked
/// dependency versions.
///
/// # Errors
///
/// Returns an error if profile resolution, configuration loading, or task execution fails.
pub fn run(
    runtime: &RuntimePolicy<'_>,
    opts: &UpdateOpts,
    log: &Arc<Logger>,
    token: &crate::engine::CancellationToken,
    interrupts: &mut InterruptInstaller<'_>,
) -> Result<()> {
    super::record_scope(
        log,
        &opts.filters,
        opts.with_deps,
        runtime.global.no_repo_update,
    );
    let repository_update = RepositoryUpdateSignal::new();
    let repository_only = UpdateRepository::standalone();
    let repository_task = repository_only.task_id();
    let repository_only_selected = is_repository_only_selected(opts, &repository_only);
    if runtime.global.no_repo_update {
        reject_disabled_repository_selection(
            opts.filters
                .only
                .iter()
                .any(|selector| task_matches_filter(&repository_only, selector)),
        )?;
    }
    if repository_only_selected {
        let startup =
            super::runner::CommandStartup::for_repository_mutation(runtime, log, interrupts)?;
        return CommandRunner::run_repository(runtime, log, token, &repository_only, startup);
    }
    let startup = super::runner::CommandStartup::for_mutation(runtime, log, interrupts)?;

    let checkout_snapshot = startup.checkout_snapshot()?;
    let mut runner = CommandRunner::from_startup(runtime, log, token, startup, interrupts)?;
    let all_tasks = runner.update_tasks_for_run(&repository_update, ApmPackageMode::UpdatePins);
    let mut effective_skip = opts.filters.skip.clone();
    let startup_overlay_tasks = runner.overlay_script_tasks();
    let (accepted_inclusions, accepted_exclusions) = {
        let known: Vec<&dyn Task> = all_tasks
            .iter()
            .chain(&startup_overlay_tasks)
            .map(Box::as_ref)
            .collect();
        let excluded_ids = resolve_filters(&known, &effective_skip, "--skip")?;
        let included_ids = resolve_filters(&known, &opts.filters.only, "--only")?;
        if runtime.global.no_repo_update {
            reject_disabled_repository_selection(included_ids.contains(&repository_task))?;
            effective_skip.push(repository_only.selector().to_string());
            log.debug("repository update disabled — using the current checkout");
        }
        let selectors_for = |ids: &HashSet<TaskId>| {
            known
                .iter()
                .filter(|task| ids.contains(&task.task_id()))
                .map(|task| task.selector().to_string())
                .collect::<Vec<_>>()
        };
        (selectors_for(&included_ids), selectors_for(&excluded_ids))
    };
    let filtered = filter_owned_tasks(
        all_tasks,
        startup_overlay_tasks,
        &opts.filters.only,
        &effective_skip,
        opts.with_deps,
        log,
    )?;

    let reload_signal = repository_update.clone();
    let reload_boundary = repository_task.clone();
    runner.run_with_reload(
        filtered,
        &reload_boundary,
        checkout_snapshot,
        move || match repository_update.was_updated() {
            _ if repository_update.recovery_required() => BoundaryAction::Stop,
            updated if runtime.reload_after_repository_update(updated) => BoundaryAction::Reload,
            _ => BoundaryAction::Continue,
        },
        move |target| {
            target.warn_missing_managed_sources();
            log.transition("Repository synced · reloading configuration");
            target.reload_config()?;
            let reloaded_tasks =
                target.update_tasks_for_run(&reload_signal, ApmPackageMode::UpdatePins);
            let reloaded_overlay_tasks = target.overlay_script_tasks();
            let (post_sync_only, post_sync_skip) = reloaded_selection(
                reloaded_tasks
                    .iter()
                    .chain(&reloaded_overlay_tasks)
                    .map(Box::as_ref),
                accepted_inclusions,
                accepted_exclusions,
            )?;
            let mut reloaded = filter_owned_tasks(
                reloaded_tasks,
                reloaded_overlay_tasks,
                &post_sync_only,
                &post_sync_skip,
                opts.with_deps,
                log,
            )?;
            reloaded.retain(|task| task.task_id() != repository_task);
            Ok(reloaded)
        },
    )
}

fn reloaded_selection<'a>(
    tasks: impl Iterator<Item = &'a dyn Task>,
    mut inclusions: Vec<String>,
    mut exclusions: Vec<String>,
) -> Result<(Vec<String>, Vec<String>)> {
    let known_selectors: HashSet<&str> = tasks
        .filter(|task| task.visibility().is_visible())
        .map(Task::selector)
        .collect();
    // A retired selector could now match another task's display name.
    for selector in &inclusions {
        anyhow::ensure!(
            known_selectors.contains(selector.as_str()) || exclusions.contains(selector),
            "--only task '{selector}' is no longer available after repository sync"
        );
    }
    inclusions.retain(|selector| known_selectors.contains(selector.as_str()));
    exclusions.retain(|selector| known_selectors.contains(selector.as_str()));
    Ok((inclusions, exclusions))
}

fn is_repository_only_selected(opts: &UpdateOpts, repository_only: &UpdateRepository) -> bool {
    !opts.filters.only.is_empty()
        && opts.filters.skip.is_empty()
        && opts
            .filters
            .only
            .iter()
            .all(|selector| task_matches_filter(repository_only, selector))
}

fn reject_disabled_repository_selection(selected: bool) -> Result<()> {
    if selected {
        anyhow::bail!("--only cannot select 'repository' when --no-repo-update is set");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_repository_update_rejects_selecting_the_repository_task() {
        let error = reject_disabled_repository_selection(true)
            .expect_err("disabled repository task should not look like an unknown selector");
        assert_eq!(
            error.to_string(),
            "--only cannot select 'repository' when --no-repo-update is set"
        );
    }
}
