//! Task filter matching helpers for command `--only` and `--skip` options.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};

use crate::engine::graph::{DependencyEdges, ResolvedTaskGraph};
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
        ResolvedTaskGraph::resolve(tasks)?
            .extend_dependency_closure(&mut selected, DependencyEdges::All);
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
pub fn task_matches_filter(task: &dyn Task, filter: &str) -> bool {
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
        "permissions" => &["file-permissions"],
        "git" => &["git-settings", "global-git-settings"],
        "packages" => &["system-packages"],
        "paru" => &["paru-package-manager"],
        "aur" => &["aur-packages"],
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
mod tests {
    use super::*;
    use crate::engine::TaskVisibility;
    use crate::infra::logging::MsgKind;

    crate::test_helpers::test_task! {
        SampleTask {
            name: "Home symlinks",
            selector: "symlinks",
        }
        OtherTask {
            name: "System packages",
            selector: "packages",
        }
        InternalTask {
            name: "Reload configuration",
            selector: "reload-configuration",
            visibility: TaskVisibility::Internal,
        }
        DependentTask {
            name: "Dependent",
            selector: "dependent",
            deps: [SampleTask],
        }
        OrderingDependentTask {
            name: "Ordering dependent",
            selector: "ordering-dependent",
            ordering: [SampleTask],
        }
        OverlayCollisionTask {
            name: "Symlinks",
            selector: "script-symlinks",
        }
    }

    use crate::test_helpers::CapturingOutput;

    #[test]
    fn canonical_selector_wins_for_both_includes_and_exclusions() {
        let tasks: [&dyn Task; 2] = [&SampleTask, &OverlayCollisionTask];
        let selector = ["symlinks".to_string()];
        assert_eq!(
            selected_task_ids(&tasks, &selector, &[], false).unwrap(),
            HashSet::from([SampleTask.task_id()])
        );
        assert_eq!(
            selected_task_ids(&tasks, &[], &selector, false).unwrap(),
            HashSet::from([OverlayCollisionTask.task_id()])
        );
    }

    #[test]
    fn task_matches_filter_uses_explicit_selector() {
        let task = SampleTask;
        assert!(task_matches_filter(&task, "symlinks"));
        assert!(task_matches_filter(&task, "Home symlinks"));
        assert!(!task_matches_filter(&task, "home"));
        assert!(!task_matches_filter(&task, "install-symlinks"));
    }

    #[test]
    fn selector_matching_normalizes_punctuation_and_case() {
        let task = SampleTask;
        assert!(task_matches_filter(&task, "HOME_SYMLINKS"));
    }

    #[test]
    fn renamed_check_labels_remain_accepted_as_filters() {
        use crate::app::validation::{
            ValidateApmPlugins, ValidateConfigFiles, ValidateSymlinkSources,
        };
        let sources = ValidateSymlinkSources::new(crate::infra::ConfigHandle::new(
            crate::test_helpers::empty_config(std::path::PathBuf::from("/fixture")),
        ));
        let cases: [(&dyn Task, &str); 3] = [
            (&ValidateConfigFiles, "Validate config files"),
            (&ValidateApmPlugins, "Validate APM plugins"),
            (&sources, "Validate symlink sources"),
        ];
        for (task, old_label) in cases {
            assert!(task_matches_filter(task, old_label), "{old_label}");
            assert!(task_matches_filter(task, task.name()), "{}", task.name());
        }
    }

    #[test]
    fn internal_tasks_cannot_match_user_filters() {
        let task = InternalTask;
        assert!(!task_matches_filter(&task, "reload-configuration"));
        assert!(!task_matches_filter(&task, "Reload configuration"));
        assert!(
            task_passes_filters(&task, &[], &["reload-configuration".to_string()]),
            "--skip must not remove an internal orchestration boundary"
        );
        assert!(
            !task_passes_filters(&task, &["reload-configuration".to_string()], &[]),
            "--only must not select an internal orchestration task"
        );
    }

    #[test]
    fn blank_filters_never_match() {
        let task = SampleTask;
        for filter in ["", "   ", "--", "//"] {
            assert!(
                !task_matches_filter(&task, filter),
                "filter {filter:?} normalizes to nothing and must not match"
            );
        }
    }

    #[test]
    fn task_passes_filters_combines_only_and_skip() {
        let only = vec!["symlinks".to_string()];
        let task = SampleTask;
        assert!(task_passes_filters(&task, &only, &[]));

        let skip = vec!["symlinks".to_string()];
        assert!(!task_passes_filters(&task, &only, &skip));
    }

    #[test]
    fn explicit_filters_cannot_select_an_empty_task_set() {
        let all: Vec<Box<dyn Task>> = vec![Box::new(SampleTask)];
        let error = apply_task_filters(
            &all,
            &[],
            &["symlinks".to_string()],
            &["symlinks".to_string()],
            false,
            &Logger::test(),
        )
        .err()
        .expect("contradictory filters should fail");

        assert!(error.to_string().contains("selected no tasks"));
    }

    #[test]
    fn empty_unfiltered_catalog_is_allowed_but_skipping_the_only_task_fails() {
        assert!(selected_task_ids(&[], &[], &[], false).unwrap().is_empty());
        let error =
            selected_task_ids(&[&SampleTask], &[], &["symlinks".into()], false).unwrap_err();
        assert!(error.to_string().contains("selected no tasks"));
    }

    #[test]
    fn debug_output_names_the_selected_tasks_when_either_filter_is_used() {
        let tasks: Vec<Box<dyn Task>> = vec![Box::new(SampleTask), Box::new(OtherTask)];
        for (only, skip, expected) in [
            (vec![], vec![], false),
            (vec!["symlinks".into()], vec![], true),
            (vec![], vec!["packages".into()], true),
            (vec!["symlinks".into()], vec!["packages".into()], true),
        ] {
            let mut log = Logger::test();
            log.set_verbose(true);
            apply_task_filters(&tasks, &[], &only, &skip, false, &log).unwrap();
            let lines = log.captured_lines();
            assert_eq!(
                lines
                    .iter()
                    .any(|line| line.contains("selected tasks: Home symlinks")),
                expected,
                "--only={only:?}, --skip={skip:?}: {lines:?}"
            );
            assert!(lines.iter().all(|line| !line.contains("System packages")));
        }
    }

    #[test]
    fn omitted_dependency_warnings_collapse_duplicate_edges() {
        crate::test_helpers::test_task! {
            DuplicateEdge {
                name: "Duplicate edge",
                deps: [SampleTask, SampleTask],
            }
        }
        assert_eq!(
            omitted_blocking_dependencies(&[&SampleTask, &DuplicateEdge], &[&DuplicateEdge]),
            vec![("Duplicate edge", "Home symlinks")]
        );
        assert!(
            omitted_blocking_dependencies(
                &[&SampleTask, &DuplicateEdge],
                &[&SampleTask, &DuplicateEdge]
            )
            .is_empty()
        );
    }

    #[test]
    fn empty_only_includes_every_task_not_skipped() {
        assert!(
            task_passes_filters(&SampleTask, &[], &[]),
            "no filters should keep every task"
        );
        assert!(
            task_passes_filters(&SampleTask, &[], &["packages".to_string()]),
            "skipping another task must not exclude this one"
        );
        assert!(
            !task_passes_filters(&SampleTask, &["packages".to_string()], &[]),
            "an --only filter naming another task must exclude this one"
        );
    }

    #[test]
    fn unmatched_filters_returns_only_unknown_selectors() {
        let tasks: [&dyn Task; 2] = [&SampleTask, &OtherTask];
        assert_eq!(
            unmatched_filters(&tasks, &["symlinks".to_string(), "packages".to_string()]),
            Vec::<&str>::new(),
            "known selectors should not be returned"
        );
        assert_eq!(
            unmatched_filters(&tasks, &["symlinks".to_string(), "typo".to_string()]),
            vec!["typo"],
            "only unknown selectors should be returned"
        );
        assert_eq!(
            unmatched_filters(&tasks, &[]),
            Vec::<&str>::new(),
            "an empty filter list has nothing to mismatch"
        );
    }

    #[test]
    fn unmatched_filters_fail_with_a_selector_suggestion() {
        let tasks: [&dyn Task; 2] = [&SampleTask, &OtherTask];
        let filters = ["symlink".to_string()];
        let unmatched = unmatched_filters(&tasks, &filters);
        let error = reject_unmatched_filters(&tasks, &unmatched, "--only")
            .expect_err("unknown selector should fail");

        assert!(error.to_string().contains("did you mean 'symlinks'?"));
    }

    #[test]
    fn selector_suggestions_never_recommend_internal_tasks() {
        let tasks: [&dyn Task; 2] = [&SampleTask, &InternalTask];
        for filter in ["reload-configuration", "reload-configuratio"] {
            let filters = [filter.to_string()];
            let error =
                selected_task_ids(&tasks, &filters, &[], false).expect_err("internal selector");
            assert!(
                !error.to_string().contains("did you mean"),
                "unselectable tasks must not be suggested: {error}"
            );
        }
        assert_eq!(closest_selector(&tasks, "symlink"), Some("symlinks"));
    }

    #[test]
    fn omitted_dependencies_are_reported_without_expanding_the_filter() {
        let all: Vec<Box<dyn Task>> = vec![Box::new(SampleTask), Box::new(DependentTask)];
        let log = CapturingOutput::default();

        let filtered = apply_task_filters(
            &all,
            &[],
            &["dependent".to_string()],
            &[],
            false,
            &Logger::test(),
        )
        .expect("valid filter");
        assert_eq!(
            filtered.iter().map(|task| task.name()).collect::<Vec<_>>(),
            vec!["Dependent"],
            "targeted execution should retain its existing non-expanding semantics"
        );

        let dependencies = omitted_blocking_dependencies(
            &all.iter().map(Box::as_ref).collect::<Vec<_>>(),
            &filtered,
        );
        warn_omitted_dependencies(&dependencies, &log);
        assert_eq!(
            log.messages_of(MsgKind::Warn),
            vec![
                "task 'Dependent' will run without filtered prerequisite 'Home symlinks'; assuming it is already satisfied"
                    .to_string()
            ]
        );
    }

    #[test]
    fn omitted_ordering_dependencies_do_not_warn() {
        let all: Vec<Box<dyn Task>> = vec![Box::new(SampleTask), Box::new(OrderingDependentTask)];
        let filtered = apply_task_filters(
            &all,
            &[],
            &["ordering-dependent".to_string()],
            &[],
            false,
            &Logger::test(),
        )
        .expect("valid filter");

        let dependencies = omitted_blocking_dependencies(
            &all.iter().map(Box::as_ref).collect::<Vec<_>>(),
            &filtered,
        );

        assert!(
            dependencies.is_empty(),
            "an ordering-only edge should not be treated as an omitted prerequisite"
        );
    }

    #[test]
    fn filter_warnings_add_a_separator_only_for_non_verbose_output() {
        let all: Vec<Box<dyn Task>> = vec![Box::new(SampleTask), Box::new(DependentTask)];
        for (verbose, omitted) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut log = Logger::test();
            log.set_verbose(verbose);
            log.startup("Update fixture");
            let selected = if omitted { "dependent" } else { "symlinks" };
            apply_task_filters(&all, &[], &[selected.into()], &[], false, &log).unwrap();
            let lines = log.captured_lines();
            assert_eq!(
                lines.iter().any(String::is_empty),
                omitted && !verbose,
                "{lines:?}"
            );
        }
    }

    #[test]
    fn with_dependencies_adds_the_transitive_closure() {
        use crate::engine::TaskWithExtraDeps;

        let all: Vec<Box<dyn Task>> = vec![
            Box::new(OrderingDependentTask),
            TaskWithExtraDeps::boxed(
                Box::new(OtherTask),
                &[InternalTask.task_id()],
                &[DependentTask.task_id()],
            ),
            Box::new(DependentTask),
            Box::new(SampleTask),
        ];
        let additional: Vec<Box<dyn Task>> = vec![Box::new(InternalTask)];
        for (with_deps, skip, expected) in [
            (false, vec![], vec!["packages"]),
            (
                true,
                vec![],
                vec!["packages", "dependent", "symlinks", "reload-configuration"],
            ),
            (
                true,
                vec!["symlinks".to_string()],
                vec!["packages", "dependent", "reload-configuration"],
            ),
            (
                true,
                vec!["dependent".to_string()],
                vec!["packages", "symlinks", "reload-configuration"],
            ),
        ] {
            let filtered = apply_task_filters(
                &all,
                &additional,
                &["packages".to_string()],
                &skip,
                with_deps,
                &Logger::test(),
            )
            .expect("valid filter");
            assert_eq!(
                filtered
                    .iter()
                    .map(|task| task.selector())
                    .collect::<Vec<_>>(),
                expected,
                "with_deps={with_deps}, skip={skip:?}: expand blocking and ordering predecessors transitively, then apply skips"
            );
        }
    }

    #[test]
    fn selector_validation_rejects_unknown_skip_and_internal_selectors() {
        let tasks: [&dyn Task; 3] = [&SampleTask, &OtherTask, &InternalTask];
        for (only, skip, flag, selector) in [
            (vec![], vec!["packges".into()], "--skip", "packges"),
            (
                vec!["reload-configuration".into()],
                vec![],
                "--only",
                "reload-configuration",
            ),
            (
                vec![],
                vec!["reload-configuration".into()],
                "--skip",
                "reload-configuration",
            ),
        ] {
            let error = selected_task_ids(&tasks, &only, &skip, false).unwrap_err();
            let message = error.to_string();
            assert!(
                message.starts_with(&format!(
                    "{flag} did not match a task selector: '{selector}'"
                )),
                "{message}"
            );
            assert!(message.ends_with("Run 'dotfiles list' to list selectors"));
        }
    }

    #[test]
    fn selection_does_not_rescan_every_identity_for_each_task() {
        use crate::engine::{Context, TaskMeta, TaskResult};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountedTask {
            selector: String,
            calls: Arc<AtomicUsize>,
        }
        impl Task for CountedTask {
            fn meta(&self) -> TaskMeta<'_> {
                TaskMeta::new(&self.selector).with_selector(&self.selector)
            }

            fn task_id(&self) -> TaskId {
                self.calls.fetch_add(1, Ordering::Relaxed);
                TaskId::dynamic::<Self>(self.selector.as_str())
            }

            fn run(&self, _: &Context) -> Result<TaskResult> {
                panic!("selection must not execute tasks");
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let tasks = (0..128)
            .map(|index| CountedTask {
                selector: format!("task-{index}"),
                calls: Arc::clone(&calls),
            })
            .collect::<Vec<_>>();
        let refs = tasks
            .iter()
            .map(|task| -> &dyn Task { task })
            .collect::<Vec<_>>();
        for skip in [vec![], vec!["task-0".into()]] {
            calls.store(0, Ordering::Relaxed);
            let selected = selected_task_ids(&refs, &[], &skip, false).unwrap();
            let count = calls.load(Ordering::Relaxed);
            assert_eq!(selected.len(), tasks.len() - skip.len());
            assert_eq!(
                selected.contains(&TaskId::dynamic::<CountedTask>("task-0")),
                skip.is_empty()
            );
            assert!(
                count <= 2 * tasks.len(),
                "task selection should inspect identities linearly, not {count} times for {} tasks",
                tasks.len()
            );
        }
    }
}
