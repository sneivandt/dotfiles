//! Update command implementation.
use anyhow::Result;
use std::collections::HashSet;
use std::sync::Arc;

use super::execution::BoundaryAction;
use super::{CommandRunner, InterruptInstaller, RuntimePolicy};
use crate::app::cli::{TaskFilters, UpOpts};
use crate::app::filter::{
    log_selection, resolve_selection, select_filtered_ids, task_matches_filter,
};
use crate::domains::repository::update::{RepositoryUpdateSignal, UpdateRepository};
use crate::engine::{RegisteredTask, TaskId};
use crate::infra::logging::Logger;
use crate::infra::logging::OutputExt as _;

const REPOSITORY: TaskId = TaskId::of::<UpdateRepository>();

/// Run the up command.
///
/// Converges the system to the declared state and advances eligible locked
/// dependency versions.
///
/// # Errors
///
/// Returns an error if profile resolution, configuration loading, or task execution fails.
pub(crate) fn run(
    runtime: &RuntimePolicy<'_>,
    opts: &UpOpts,
    log: &Arc<Logger>,
    token: &crate::engine::CancellationToken,
    interrupts: &mut InterruptInstaller<'_>,
) -> Result<()> {
    let no_repo_update = runtime.global.no_repo_update;
    super::record_scope(log, &opts.filters, opts.with_deps, no_repo_update);
    let repository_update = RepositoryUpdateSignal::new();
    if let Some(repository) = repository_only(&opts.filters, no_repo_update, &repository_update)? {
        let startup = super::runner::CommandStartup::for_repository_mutation(
            runtime, log, token, interrupts,
        )?;
        return CommandRunner::run_repository(
            runtime,
            log,
            token,
            &repository,
            &repository_update,
            startup,
        );
    }
    let startup = super::runner::CommandStartup::for_mutation(runtime, log, token, interrupts)?;

    let checkout_snapshot = startup.checkout_snapshot()?;
    let mut runner = CommandRunner::from_startup(runtime, log, token, startup, interrupts)?;
    let mut tasks = crate::app::catalog::update_tasks(runner.store(), &repository_update);
    let accepted = select_update_tasks(&mut tasks, opts, no_repo_update, log)?;

    runner.run_with_reload(
        tasks,
        &REPOSITORY,
        checkout_snapshot,
        || match repository_update.was_updated() {
            _ if repository_update.recovery_required() => BoundaryAction::Stop,
            updated if runtime.reload_after_repository_update(updated) => BoundaryAction::Reload,
            _ => BoundaryAction::Continue,
        },
        &repository_update,
        |tasks| reloaded_selection(tasks, accepted, opts.with_deps, log),
    )
}

// Recovery must work before loading a potentially broken configuration.
fn repository_only(
    filters: &TaskFilters,
    disabled: bool,
    signal: &RepositoryUpdateSignal,
) -> Result<Option<RegisteredTask>> {
    if filters.only.is_empty() {
        return Ok(None);
    }
    let repo = RegisteredTask::new(UpdateRepository::standalone(signal.clone()));
    let matches_repo = |selector: &String| task_matches_filter(&repo, selector);
    if disabled {
        anyhow::ensure!(
            !filters.only.iter().any(matches_repo),
            "--only cannot select 'repo' when --no-git-sync is set"
        );
        return Ok(None);
    }
    Ok((filters.skip.is_empty() && filters.only.iter().all(matches_repo)).then_some(repo))
}

fn select_update_tasks(
    tasks: &mut Vec<RegisteredTask>,
    opts: &UpOpts,
    no_repo_update: bool,
    log: &Logger,
) -> Result<TaskFilters> {
    let TaskFilters { only, skip } = &opts.filters;
    let filtered = !only.is_empty() || !skip.is_empty() || no_repo_update;
    if !filtered && !opts.with_deps {
        return Ok(TaskFilters::default());
    }
    let known: Vec<_> = tasks.iter().collect();
    let mut selection = resolve_selection(&known, only, skip, opts.with_deps, None)?;
    if no_repo_update {
        log.debug("repository update disabled — using the current checkout");
        selection.selected.remove(&REPOSITORY);
        anyhow::ensure!(
            !selection.selected.is_empty(),
            "task filters selected no tasks; adjust --only or --skip"
        );
    }
    log_selection(&known, &selection.selected, filtered, log);

    // Carry explicit selectors, not phase-local IDs or expanded dependencies.
    let mut accepted = TaskFilters::default();
    tasks.retain(|task| {
        let id = task.task_id();
        if selection.requested.contains(&id) {
            accepted.only.push(task.selector().to_owned());
        }
        if selection.excluded.contains(&id) {
            accepted.skip.push(task.selector().to_owned());
        }
        selection.selected.contains(&id)
    });
    Ok(accepted)
}

fn reloaded_selection(
    mut tasks: Vec<RegisteredTask>,
    mut filters: TaskFilters,
    with_deps: bool,
    log: &Logger,
) -> Result<Vec<RegisteredTask>> {
    if filters.only.is_empty() && filters.skip.is_empty() && !with_deps {
        tasks.retain(|task| task.task_id() != REPOSITORY);
        return Ok(tasks);
    }
    let had_inclusions = !filters.only.is_empty();
    let known_selectors: HashSet<&str> = tasks
        .iter()
        .filter(|task| task.visibility().is_visible())
        .map(RegisteredTask::selector)
        .collect();
    for selector in &filters.only {
        anyhow::ensure!(
            known_selectors.contains(selector.as_str()) || filters.skip.contains(selector),
            "--only task '{selector}' is no longer available after repository sync"
        );
    }
    filters
        .only
        .retain(|selector| known_selectors.contains(selector.as_str()));
    filters
        .skip
        .retain(|selector| known_selectors.contains(selector.as_str()));
    if had_inclusions && filters.only.is_empty() {
        // An empty --only would otherwise widen the selection to every task.
        return Ok(Vec::new());
    }
    let known: Vec<_> = tasks.iter().collect();
    let mut selected = select_filtered_ids(&known, &filters.only, &filters.skip, with_deps, log)?;
    selected.remove(&REPOSITORY);
    tasks.retain(|task| selected.contains(&task.task_id()));
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::test_helpers::test_task! {
        Symlinks { name: "symlinks", }
    }

    fn repo() -> RegisteredTask {
        RegisteredTask::new(UpdateRepository::new(RepositoryUpdateSignal::new()))
    }

    #[test]
    fn only_an_unqualified_repository_selection_can_bypass_configuration() {
        let signal = RepositoryUpdateSignal::new();
        let mut filters = TaskFilters::default();
        assert!(repository_only(&filters, false, &signal).unwrap().is_none());
        filters.only = vec!["REPO".into(), "repo".into()];
        assert!(repository_only(&filters, false, &signal).unwrap().is_some());
        filters.skip.push("symlinks".into());
        assert!(repository_only(&filters, false, &signal).unwrap().is_none());
        filters.skip.clear();
        filters.only.insert(0, "symlinks".into());
        assert!(repository_only(&filters, false, &signal).unwrap().is_none());
        let error = repository_only(&filters, true, &signal).unwrap_err();
        assert_eq!(
            error.to_string(),
            "--only cannot select 'repo' when --no-git-sync is set"
        );
    }

    #[test]
    fn verbose_selection_names_remaining_tasks_only_when_filtered() {
        for (only, skip, disabled, expected) in [
            (vec![], vec![], false, None),
            (vec!["symlinks".into()], vec![], false, Some("symlinks")),
            (vec![], vec!["symlinks".into()], false, Some("Repository")),
            (vec![], vec![], true, Some("symlinks")),
        ] {
            let mut log = Logger::test();
            log.set_verbose(true);
            let mut tasks = vec![repo(), RegisteredTask::new(Symlinks)];
            let opts = UpOpts {
                filters: TaskFilters { skip, only },
                with_deps: false,
            };
            select_update_tasks(&mut tasks, &opts, disabled, &log).unwrap();
            let lines = log.captured_lines();
            let names = lines
                .iter()
                .find_map(|line| line.split_once("selected tasks: ").map(|(_, names)| names));
            assert_eq!(names, expected, "{opts:?}, disabled={disabled}");
        }
    }

    #[test]
    fn reload_rebinds_explicit_selectors_and_expands_only_fresh_dependencies() {
        crate::test_helpers::test_task! {
            Original { name: "Original", selector: "script-example", }
            Replacement { name: "Replacement", selector: "script-example", }
            Skipped { name: "skipped", }
            Internal {
                name: "Internal",
                visibility: crate::engine::TaskVisibility::Internal,
            }
        }
        let opts = UpOpts {
            filters: TaskFilters {
                only: vec!["SCRIPT_EXAMPLE".into(), "repo".into()],
                skip: vec!["SKIPPED".into()],
            },
            with_deps: true,
        };
        let mut initial = vec![
            repo(),
            RegisteredTask::new(Original).requires::<Internal>(),
            RegisteredTask::new(Internal),
            RegisteredTask::new(Skipped),
        ];
        let accepted = select_update_tasks(&mut initial, &opts, false, &Logger::test()).unwrap();
        let refreshed = vec![
            RegisteredTask::new(Replacement)
                .after::<UpdateRepository>()
                .requires::<Skipped>(),
            repo(),
            RegisteredTask::new(Internal),
            RegisteredTask::new(Skipped).after::<Symlinks>(),
            RegisteredTask::new(Symlinks),
        ];
        let log = Logger::test();
        let selected = reloaded_selection(refreshed, accepted, true, &log).unwrap();
        assert_eq!(
            selected
                .iter()
                .map(RegisteredTask::name)
                .collect::<Vec<_>>(),
            ["Replacement", "symlinks"]
        );
        let lines = log.captured_lines();
        assert!(
            lines
                .iter()
                .any(|line| line.contains("filtered prerequisite 'skipped'")),
            "{lines:?}"
        );
    }

    #[test]
    fn reloaded_selection_does_not_widen_when_every_only_target_is_skipped_and_retired() {
        let reload = |only, skip| {
            let tasks = vec![repo(), RegisteredTask::new(Symlinks)];
            reloaded_selection(tasks, TaskFilters { skip, only }, false, &Logger::test()).map(
                |tasks| {
                    tasks
                        .iter()
                        .map(|task| task.selector().to_owned())
                        .collect::<Vec<_>>()
                },
            )
        };

        assert_eq!(reload(vec![], vec![]).unwrap(), ["symlinks"]);
        assert!(
            reload(vec!["retired-script".into()], vec!["retired-script".into()])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            reload(vec![], vec!["retired-script".into()]).unwrap(),
            ["symlinks"],
        );
        assert_eq!(
            reload(
                vec!["symlinks".into(), "retired-script".into()],
                vec!["retired-script".into()],
            )
            .unwrap(),
            ["symlinks"],
        );
        let error = reload(vec!["retired-script".into()], vec![])
            .expect_err("unskipped retired --only selector must error");
        assert!(
            error
                .to_string()
                .contains("is no longer available after repository sync"),
            "{error}"
        );
    }
}
