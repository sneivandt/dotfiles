//! Update command implementation.
use anyhow::Result;
use std::collections::HashSet;
use std::sync::Arc;

use super::execution::BoundaryAction;
use super::{CommandRunner, InterruptInstaller, RuntimePolicy};
use crate::app::cli::UpdateOpts;
use crate::app::filter::{
    filter_owned_tasks, log_selection, resolve_selection, task_matches_filter,
};
use crate::domains::ai::apm::ApmPackageMode;
use crate::domains::repository::update::{RepositoryUpdateSignal, UpdateRepository};
use crate::engine::{RegisteredTask, TaskId};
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
pub(crate) fn run(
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
    let repository_only =
        RegisteredTask::new(UpdateRepository::standalone(repository_update.clone()));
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
        let startup = super::runner::CommandStartup::for_repository_mutation(
            runtime, log, token, interrupts,
        )?;
        return CommandRunner::run_repository(
            runtime,
            log,
            token,
            &repository_only,
            &repository_update,
            startup,
        );
    }
    let startup = super::runner::CommandStartup::for_mutation(runtime, log, token, interrupts)?;

    let checkout_snapshot = startup.checkout_snapshot()?;
    let mut runner = CommandRunner::from_startup(runtime, log, token, startup, interrupts)?;
    let mut known_owned =
        runner.update_tasks_for_run(&repository_update, ApmPackageMode::UpdatePins);
    known_owned.extend(runner.overlay_script_tasks());
    let (accepted_inclusions, accepted_exclusions) = select_update_tasks(
        &mut known_owned,
        &repository_task,
        opts,
        runtime.global.no_repo_update,
        log,
    )?;

    let reload_signal = repository_update.clone();
    let reload_boundary = repository_task.clone();
    let with_deps = opts.with_deps;
    runner.run_with_reload(
        known_owned,
        &reload_boundary,
        checkout_snapshot,
        move || match repository_update.was_updated() {
            _ if repository_update.recovery_required() => BoundaryAction::Stop,
            updated if runtime.reload_after_repository_update(updated) => BoundaryAction::Reload,
            _ => BoundaryAction::Continue,
        },
        move |target| {
            reload_update_tasks(
                target,
                &reload_signal,
                &repository_task,
                accepted_inclusions,
                accepted_exclusions,
                with_deps,
                log,
            )
        },
    )
}

fn select_update_tasks(
    known_owned: &mut Vec<RegisteredTask>,
    repository_task: &TaskId,
    opts: &UpdateOpts,
    no_repo_update: bool,
    log: &Logger,
) -> Result<(Vec<String>, Vec<String>)> {
    let (selection, accepted_inclusions, accepted_exclusions) = {
        let known: Vec<&RegisteredTask> = known_owned.iter().collect();
        let mut selection = resolve_selection(
            &known,
            &opts.filters.only,
            &opts.filters.skip,
            opts.with_deps,
            None,
        )?;
        if no_repo_update {
            reject_disabled_repository_selection(selection.requested.contains(repository_task))?;
            log.debug("repository update disabled — using the current checkout");
            selection.selected.remove(repository_task);
            if selection.selected.is_empty() {
                anyhow::bail!("task filters selected no tasks; adjust --only or --skip");
            }
        }
        let selectors_for = |ids: &HashSet<TaskId>| {
            known
                .iter()
                .filter(|task| ids.contains(&task.task_id()))
                .map(|task| task.selector().to_string())
                .collect::<Vec<_>>()
        };
        let accepted_inclusions = selectors_for(&selection.requested);
        let accepted_exclusions = selectors_for(&selection.excluded);
        log_selection(
            &known,
            &selection.selected,
            !opts.filters.only.is_empty() || !opts.filters.skip.is_empty() || no_repo_update,
            log,
        );
        (selection, accepted_inclusions, accepted_exclusions)
    };
    known_owned.retain(|task| selection.selected.contains(&task.task_id()));
    Ok((accepted_inclusions, accepted_exclusions))
}

fn reload_update_tasks(
    target: &mut super::runner::ReloadTarget<'_>,
    reload_signal: &RepositoryUpdateSignal,
    repository_task: &TaskId,
    accepted_inclusions: Vec<String>,
    accepted_exclusions: Vec<String>,
    with_deps: bool,
    log: &Arc<Logger>,
) -> Result<Vec<RegisteredTask>> {
    target.warn_missing_managed_sources();
    log.transition("Repository synced · reloading configuration");
    target.reload_config()?;
    let reloaded_tasks = target.update_tasks_for_run(reload_signal, ApmPackageMode::UpdatePins);
    let reloaded_overlay_tasks = target.overlay_script_tasks();
    let mut reloaded = match reloaded_selection(
        reloaded_tasks.iter().chain(&reloaded_overlay_tasks),
        accepted_inclusions,
        accepted_exclusions,
    )? {
        ReloadedSelection::Empty => Vec::new(),
        ReloadedSelection::Select { only, skip } => filter_owned_tasks(
            reloaded_tasks,
            reloaded_overlay_tasks,
            &only,
            &skip,
            with_deps,
            log,
        )?,
    };
    reloaded.retain(|task| task.task_id() != *repository_task);
    Ok(reloaded)
}

#[derive(Debug, PartialEq, Eq)]
enum ReloadedSelection {
    Empty,
    Select {
        only: Vec<String>,
        skip: Vec<String>,
    },
}

fn reloaded_selection<'a>(
    tasks: impl Iterator<Item = &'a RegisteredTask>,
    mut inclusions: Vec<String>,
    mut exclusions: Vec<String>,
) -> Result<ReloadedSelection> {
    let had_inclusions = !inclusions.is_empty();
    let known_selectors: HashSet<&str> = tasks
        .filter(|task| task.visibility().is_visible())
        .map(RegisteredTask::selector)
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
    if had_inclusions && inclusions.is_empty() {
        return Ok(ReloadedSelection::Empty);
    }
    Ok(ReloadedSelection::Select {
        only: inclusions,
        skip: exclusions,
    })
}

fn is_repository_only_selected(opts: &UpdateOpts, repository_only: &RegisteredTask) -> bool {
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
        anyhow::bail!("--only cannot select 'repo' when --no-repo-update is set");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Context, Task, TaskMeta, TaskResult};

    struct StubTask(&'static str);

    impl Task for StubTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new(self.0)
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }

    #[test]
    fn no_repository_update_rejects_selecting_the_repository_task() {
        let error = reject_disabled_repository_selection(true)
            .expect_err("disabled repository task should not look like an unknown selector");
        assert_eq!(
            error.to_string(),
            "--only cannot select 'repo' when --no-repo-update is set"
        );
    }

    #[test]
    fn reloaded_selection_does_not_widen_when_every_only_target_is_skipped_and_retired() {
        let surviving = RegisteredTask::new(StubTask("symlinks"));
        let tasks = [&surviving];

        assert_eq!(
            reloaded_selection(
                tasks.into_iter(),
                vec!["retired-script".into()],
                vec!["retired-script".into()],
            )
            .unwrap(),
            ReloadedSelection::Empty,
        );
        assert_eq!(
            reloaded_selection(tasks.into_iter(), vec![], vec!["retired-script".into()],).unwrap(),
            ReloadedSelection::Select {
                only: vec![],
                skip: vec![],
            },
        );
        assert_eq!(
            reloaded_selection(
                tasks.into_iter(),
                vec!["symlinks".into(), "retired-script".into()],
                vec!["retired-script".into()],
            )
            .unwrap(),
            ReloadedSelection::Select {
                only: vec!["symlinks".into()],
                skip: vec![],
            },
        );
        let error = reloaded_selection(tasks.into_iter(), vec!["retired-script".into()], vec![])
            .expect_err("unskipped retired --only selector must error");
        assert!(
            error
                .to_string()
                .contains("is no longer available after repository sync"),
            "{error}"
        );
    }
}
