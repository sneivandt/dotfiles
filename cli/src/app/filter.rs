//! Task filter matching helpers for command `--only` and `--skip` options.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};

use crate::engine::graph::ResolvedTaskGraph;
use crate::engine::{Task, TaskId};
use crate::infra::logging::OutputExt as _;
use crate::infra::logging::{Logger, Output};

/// Validate task selectors, then return the tasks that survive them.
pub(crate) fn apply_task_filters<'a>(
    all_tasks: &'a [Box<dyn Task>],
    additional_known_tasks: &'a [Box<dyn Task>],
    only: &[String],
    skip: &[String],
    with_dependencies: bool,
    log: &Logger,
) -> Result<Vec<&'a dyn Task>> {
    let known_task_refs: Vec<&dyn Task> = all_tasks
        .iter()
        .chain(additional_known_tasks)
        .map(Box::as_ref)
        .collect();
    let selected = select_filtered_ids(&known_task_refs, only, skip, with_dependencies, log)?;
    Ok(known_task_refs
        .into_iter()
        .filter(|task| selected.contains(&task.task_id()))
        .collect())
}

/// Validate task selectors, then return the owned tasks that survive them.
pub(crate) fn filter_owned_tasks(
    all_tasks: Vec<Box<dyn Task>>,
    additional_known_tasks: Vec<Box<dyn Task>>,
    only: &[String],
    skip: &[String],
    with_dependencies: bool,
    log: &Logger,
) -> Result<Vec<Box<dyn Task>>> {
    let mut known: Vec<Box<dyn Task>> =
        Vec::with_capacity(all_tasks.len() + additional_known_tasks.len());
    known.extend(all_tasks);
    known.extend(additional_known_tasks);
    let selected = {
        let refs: Vec<&dyn Task> = known.iter().map(Box::as_ref).collect();
        select_filtered_ids(&refs, only, skip, with_dependencies, log)?
    };
    known.retain(|task| selected.contains(&task.task_id()));
    Ok(known)
}

fn select_filtered_ids(
    known_task_refs: &[&dyn Task],
    only: &[String],
    skip: &[String],
    with_dependencies: bool,
    log: &Logger,
) -> Result<HashSet<TaskId>> {
    let selected = selected_task_ids(known_task_refs, only, skip, with_dependencies)?;
    let filtered: Vec<&dyn Task> = known_task_refs
        .iter()
        .copied()
        .filter(|task| selected.contains(&task.task_id()))
        .collect();
    let omitted_dependencies = omitted_blocking_dependencies(known_task_refs, &filtered);

    if !log.is_verbose() && !omitted_dependencies.is_empty() {
        log.separate_from_startup();
    }
    warn_omitted_dependencies(&omitted_dependencies, log);

    if !only.is_empty() || !skip.is_empty() {
        let names: Vec<&str> = filtered
            .iter()
            .filter(|task| task.visibility().is_visible())
            .map(|task| task.name())
            .collect();
        log.debug(format!("selected tasks: {}", names.join(", ")));
    }

    Ok(selected)
}

/// Resolve the same selector set used by executing commands, without logging.
pub(crate) fn selected_task_ids(
    tasks: &[&dyn Task],
    only: &[String],
    skip: &[String],
    with_dependencies: bool,
) -> Result<HashSet<TaskId>> {
    let requested = resolve_filters(tasks, only, "--only")?;
    let excluded = resolve_filters(tasks, skip, "--skip")?;
    let mut selected = if only.is_empty() {
        tasks.iter().map(|task| task.task_id()).collect()
    } else {
        requested
    };
    if with_dependencies {
        ResolvedTaskGraph::resolve(tasks)?.extend_dependency_closure(&mut selected);
    }
    selected.retain(|id| !excluded.contains(id));
    if selected.is_empty() && (!only.is_empty() || !skip.is_empty()) {
        bail!("task filters selected no tasks; adjust --only or --skip");
    }
    Ok(selected)
}

pub(crate) fn resolve_filters(
    tasks: &[&dyn Task],
    filters: &[String],
    flag: &str,
) -> Result<HashSet<TaskId>> {
    let mut selected = HashSet::new();
    let mut unmatched = Vec::new();
    for filter in filters {
        let normalized = normalize_task_filter(filter);
        let mut matches: Vec<_> = tasks
            .iter()
            .filter(|task| {
                task.visibility().is_visible()
                    && !normalized.is_empty()
                    && normalize_task_filter(task.selector()) == normalized
            })
            .collect();
        if matches.is_empty() {
            matches.extend(
                tasks
                    .iter()
                    .filter(|task| task_matches_filter(**task, filter)),
            );
        }
        match matches.as_slice() {
            [task] => {
                selected.insert(task.task_id());
            }
            [] => unmatched.push(filter.as_str()),
            _ => bail!(
                "{flag} selector '{filter}' is ambiguous; use one of: {}",
                matches
                    .iter()
                    .map(|task| task.selector())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
    reject_unmatched_filters(tasks, &unmatched, flag)?;
    Ok(selected)
}

/// Return filters that do not match any known task.
#[cfg(test)]
pub(crate) fn unmatched_filters<'a>(tasks: &[&dyn Task], filters: &'a [String]) -> Vec<&'a str> {
    filters
        .iter()
        .filter(|filter| !tasks.iter().any(|task| task_matches_filter(*task, filter)))
        .map(String::as_str)
        .collect()
}

fn reject_unmatched_filters(tasks: &[&dyn Task], filters: &[&str], flag: &str) -> Result<()> {
    if filters.is_empty() {
        return Ok(());
    }
    let messages = filters
        .iter()
        .map(|filter| {
            closest_selector(tasks, filter).map_or_else(
                || format!("'{filter}'"),
                |selector| format!("'{filter}' (did you mean '{selector}'?)"),
            )
        })
        .collect::<Vec<_>>();
    bail!(
        "{flag} did not match a task selector: {}. Run 'dotfiles list' to list selectors",
        messages.join(", ")
    )
}

fn closest_selector<'a>(tasks: &[&'a dyn Task], filter: &str) -> Option<&'a str> {
    let normalized = normalize_task_filter(filter);
    tasks
        .iter()
        .filter(|task| task.visibility().is_visible())
        .map(|task| {
            (
                task.selector(),
                strsim::jaro_winkler(&normalized, &normalize_task_filter(task.selector())),
            )
        })
        .filter(|(_, score)| *score >= 0.75)
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(selector, _)| selector)
}

/// Return whether a task passes both the inclusion and exclusion filters.
#[must_use]
#[cfg(test)]
pub(crate) fn task_passes_filters(task: &dyn Task, only: &[String], skip: &[String]) -> bool {
    let included = only.is_empty() || only.iter().any(|filter| task_matches_filter(task, filter));
    let excluded = skip.iter().any(|filter| task_matches_filter(task, filter));
    included && !excluded
}

/// Return whether a task matches a user-supplied selector.
///
/// Exact normalized display-name matching is retained for compatibility, but
/// selector IDs are the authoritative interface.
#[must_use]
pub(crate) fn task_matches_filter(task: &dyn Task, filter: &str) -> bool {
    if !task.visibility().is_visible() {
        return false;
    }

    let normalized_filter = normalize_task_filter(filter);
    if normalized_filter.is_empty() {
        return false;
    }

    normalized_filter == normalize_task_filter(task.selector())
        || normalized_filter == normalize_task_filter(task.name())
        || legacy_task_filters(task.selector()).contains(&normalized_filter.as_str())
}

/// Previous public selectors and labels remain accepted by both filter flags.
/// Keep listings and completions on the canonical task metadata.
fn legacy_task_filters(selector: &str) -> &'static [&'static str] {
    match selector {
        "repo" => &["repository", "dotfiles-repository"],
        "launcher" => &["dotfiles-launcher"],
        "path" => &["shell-path"],
        "completions" => &["shell-completions"],
        "login-shell" => &["shell", "default-shell"],
        "symlinks" => &["home-symlinks"],
        "git" => &["git-settings", "global-git-settings"],
        "packages" => &["system-packages"],
        "paru" => &["paru-package-manager"],
        "recipe-versions" => &[
            "custom-package-versions",
            "local-package-versions",
            "local-package-updates",
        ],
        "recipes" => &[
            "custom-package-repository",
            "paru-config",
            "paru-configuration",
            "local-package-repository",
        ],
        "vscode" => &["vscode-extensions"],
        "system-files" => &["system-configuration-files"],
        "registry" => &["windows-registry", "user-registry-settings"],
        "developer-mode" => &["windows-developer-mode"],
        "apm" => &["agent-packages"],
        "config-files" => &["validate-config-files", "required-configuration-files"],
        "diagnostics" => &[
            "config-diagnostics",
            "configuration-diagnostics",
            "config-warnings",
            "validate-config-warnings",
        ],
        "symlink-sources" => &["validate-symlink-sources"],
        "apm-plugins" => &["validate-apm-plugins"],
        _ => &[],
    }
}

fn omitted_blocking_dependencies<'a>(
    all_tasks: &[&'a dyn Task],
    filtered: &[&'a dyn Task],
) -> Vec<(&'a str, &'a str)> {
    let active = filtered
        .iter()
        .map(|task| task.task_id())
        .collect::<HashSet<_>>();
    let known = all_tasks
        .iter()
        .map(|task| (task.task_id(), *task))
        .collect::<HashMap<TaskId, &dyn Task>>();
    let mut omitted = Vec::new();

    for task in filtered {
        for dependency in task.dependencies() {
            let Some(dependency_task) = known.get(dependency) else {
                continue;
            };
            let pair = (task.name(), dependency_task.name());
            if !active.contains(dependency) && !omitted.contains(&pair) {
                omitted.push(pair);
            }
        }
    }

    omitted
}

fn warn_omitted_dependencies(dependencies: &[(&str, &str)], log: &dyn Output) {
    for (task, dependency) in dependencies {
        log.warn(format!(
            "task '{task}' will run without filtered prerequisite '{dependency}'; assuming it is already satisfied"
        ));
    }
}

pub(crate) fn normalize_task_filter(value: &str) -> String {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
#[path = "tests/filter.rs"]
mod tests;
