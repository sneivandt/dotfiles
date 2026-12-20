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
    let mut known_owned = crate::app::catalog::update_tasks(runner.store(), &repository_update);
    let accepted = select_update_tasks(
        &mut known_owned,
        &repository_task,
        opts,
        runtime.global.no_repo_update,
        log,
    )?;

    runner.run_with_reload(
        known_owned,
        &repository_task,
        checkout_snapshot,
        || match repository_update.was_updated() {
            _ if repository_update.recovery_required() => BoundaryAction::Stop,
            updated if runtime.reload_after_repository_update(updated) => BoundaryAction::Reload,
            _ => BoundaryAction::Continue,
        },
        &repository_update,
        |tasks| reloaded_selection(tasks, accepted, opts.with_deps, &repository_task, log),
    )
}

fn select_update_tasks(
    known_owned: &mut Vec<RegisteredTask>,
    repository_task: &TaskId,
    opts: &UpOpts,
    no_repo_update: bool,
    log: &Logger,
) -> Result<TaskFilters> {
    let (selection, accepted) = {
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
        let accepted = TaskFilters {
            only: selectors_for(&selection.requested),
            skip: selectors_for(&selection.excluded),
        };
        log_selection(
            &known,
            &selection.selected,
            !opts.filters.only.is_empty() || !opts.filters.skip.is_empty() || no_repo_update,
            log,
        );
        (selection, accepted)
    };
    known_owned.retain(|task| selection.selected.contains(&task.task_id()));
    Ok(accepted)
}

fn reloaded_selection(
    mut tasks: Vec<RegisteredTask>,
    mut filters: TaskFilters,
    with_deps: bool,
    repository_task: &TaskId,
    log: &Logger,
) -> Result<Vec<RegisteredTask>> {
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
    selected.remove(repository_task);
    tasks.retain(|task| selected.contains(&task.task_id()));
    Ok(tasks)
}

fn is_repository_only_selected(opts: &UpOpts, repository_only: &RegisteredTask) -> bool {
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
        anyhow::bail!("--only cannot select 'repo' when --no-git-sync is set");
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
            "--only cannot select 'repo' when --no-git-sync is set"
        );
    }

    #[test]
    fn only_an_unqualified_repository_selection_can_bypass_configuration() {
        let repo = RegisteredTask::new(UpdateRepository::standalone(RepositoryUpdateSignal::new()));
        let mut opts = UpOpts::default();
        assert!(!is_repository_only_selected(&opts, &repo));
        opts.filters.only.push("repo".into());
        assert!(is_repository_only_selected(&opts, &repo));
        opts.filters.skip.push("symlinks".into());
        assert!(!is_repository_only_selected(&opts, &repo));
        opts.filters.skip.clear();
        opts.filters.only.push("symlinks".into());
        assert!(!is_repository_only_selected(&opts, &repo));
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
            let mut tasks = vec![
                RegisteredTask::new(UpdateRepository::new(RepositoryUpdateSignal::new())),
                RegisteredTask::new(StubTask("symlinks")),
            ];
            let opts = UpOpts {
                filters: TaskFilters { skip, only },
                with_deps: false,
            };
            select_update_tasks(
                &mut tasks,
                &TaskId::of::<UpdateRepository>(),
                &opts,
                disabled,
                &log,
            )
            .unwrap();
            let lines = log.captured_lines();
            let names = lines
                .iter()
                .find_map(|line| line.split_once("selected tasks: ").map(|(_, names)| names));
            assert_eq!(names, expected, "{opts:?}, disabled={disabled}");
        }
    }

    #[test]
    fn reloaded_selection_does_not_widen_when_every_only_target_is_skipped_and_retired() {
        let reload = |only, skip| {
            let tasks = vec![
                RegisteredTask::new(UpdateRepository::new(RepositoryUpdateSignal::new())),
                RegisteredTask::new(StubTask("symlinks")),
            ];
            reloaded_selection(
                tasks,
                TaskFilters { skip, only },
                false,
                &TaskId::of::<UpdateRepository>(),
                &Logger::test(),
            )
            .map(|tasks| {
                tasks
                    .iter()
                    .map(|task| task.selector().to_owned())
                    .collect::<Vec<_>>()
            })
        };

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
