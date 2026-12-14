use super::*;
use crate::engine::{RegisteredTask, Task, TaskVisibility};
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
    }
    OrderingDependentTask {
        name: "Ordering dependent",
        selector: "ordering-dependent",
    }
    OverlayCollisionTask {
        name: "Symlinks",
        selector: "script-symlinks",
    }
}

fn sample_task() -> RegisteredTask {
    RegisteredTask::new(SampleTask)
}

fn other_task() -> RegisteredTask {
    RegisteredTask::new(OtherTask)
}

fn internal_task() -> RegisteredTask {
    RegisteredTask::new(InternalTask)
}

fn dependent_task() -> RegisteredTask {
    RegisteredTask::new(DependentTask).requires::<SampleTask>()
}

fn ordering_dependent_task() -> RegisteredTask {
    RegisteredTask::new(OrderingDependentTask).after::<SampleTask>()
}

fn overlay_collision_task() -> RegisteredTask {
    RegisteredTask::new(OverlayCollisionTask)
}

use crate::test_helpers::CapturingOutput;

#[test]
fn canonical_selector_wins_for_both_includes_and_exclusions() {
    let sample = sample_task();
    let collision = overlay_collision_task();
    let tasks = [&sample, &collision];
    let selector = ["symlinks".to_string()];
    assert_eq!(
        selected_task_ids(&tasks, &selector, &[], false).unwrap(),
        HashSet::from([sample.task_id()])
    );
    assert_eq!(
        selected_task_ids(&tasks, &[], &selector, false).unwrap(),
        HashSet::from([collision.task_id()])
    );
}

#[test]
fn task_matches_filter_uses_explicit_selector() {
    let task = sample_task();
    assert!(task_matches_filter(&task, "symlinks"));
    assert!(task_matches_filter(&task, "Home symlinks"));
    assert!(!task_matches_filter(&task, "home"));
    assert!(!task_matches_filter(&task, "install-symlinks"));
}

#[test]
fn selector_matching_normalizes_punctuation_and_case() {
    let task = sample_task();
    assert!(task_matches_filter(&task, "HOME_SYMLINKS"));
}

#[test]
fn renamed_check_labels_remain_accepted_as_filters() {
    use crate::app::validation::{ValidateApmPlugins, ValidateConfigFiles, ValidateSymlinkSources};
    let config_files = RegisteredTask::new(ValidateConfigFiles);
    let apm_plugins = RegisteredTask::new(ValidateApmPlugins);
    let sources = RegisteredTask::new(ValidateSymlinkSources::new(
        crate::infra::ConfigHandle::new(crate::test_helpers::empty_config(
            std::path::PathBuf::from("/fixture"),
        )),
    ));
    let cases: [(&RegisteredTask, &str); 3] = [
        (&config_files, "Validate config files"),
        (&apm_plugins, "Validate APM plugins"),
        (&sources, "Validate symlink sources"),
    ];
    for (task, old_label) in cases {
        assert!(task_matches_filter(task, old_label), "{old_label}");
        assert!(task_matches_filter(task, task.name()), "{}", task.name());
    }
}

#[test]
fn internal_tasks_cannot_match_user_filters() {
    let task = internal_task();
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
    let task = sample_task();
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
    let task = sample_task();
    assert!(task_passes_filters(&task, &only, &[]));

    let skip = vec!["symlinks".to_string()];
    assert!(!task_passes_filters(&task, &only, &skip));
}

#[test]
fn explicit_filters_cannot_select_an_empty_task_set() {
    let all = vec![sample_task()];
    let error = apply_task_filters(
        &all,
        &[],
        &["symlinks".to_string()],
        &["symlinks".to_string()],
        false,
        &Logger::test(),
    )
    .expect_err("contradictory filters should fail");

    assert!(error.to_string().contains("selected no tasks"));
}

#[test]
fn empty_unfiltered_catalog_is_allowed_but_skipping_the_only_task_fails() {
    assert!(selected_task_ids(&[], &[], &[], false).unwrap().is_empty());
    let sample = sample_task();
    let error = selected_task_ids(&[&sample], &[], &["symlinks".into()], false).unwrap_err();
    assert!(error.to_string().contains("selected no tasks"));
}

#[test]
fn debug_output_names_the_selected_tasks_when_either_filter_is_used() {
    let tasks = vec![sample_task(), other_task()];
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
        }
    }
    let sample = sample_task();
    let duplicate = RegisteredTask::new(DuplicateEdge)
        .requires::<SampleTask>()
        .requires::<SampleTask>();
    assert_eq!(
        omitted_blocking_dependencies(&[&sample, &duplicate], &[&duplicate]),
        vec![("Duplicate edge", "Home symlinks")]
    );
    assert!(
        omitted_blocking_dependencies(&[&sample, &duplicate], &[&sample, &duplicate]).is_empty()
    );
}

#[test]
fn empty_only_includes_every_task_not_skipped() {
    let sample = sample_task();
    assert!(
        task_passes_filters(&sample, &[], &[]),
        "no filters should keep every task"
    );
    assert!(
        task_passes_filters(&sample, &[], &["packages".to_string()]),
        "skipping another task must not exclude this one"
    );
    assert!(
        !task_passes_filters(&sample, &["packages".to_string()], &[]),
        "an --only filter naming another task must exclude this one"
    );
}

#[test]
fn unmatched_filters_returns_only_unknown_selectors() {
    let sample = sample_task();
    let other = other_task();
    let tasks = [&sample, &other];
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
    let sample = sample_task();
    let other = other_task();
    let tasks = [&sample, &other];
    let filters = ["symlink".to_string()];
    let unmatched = unmatched_filters(&tasks, &filters);
    let error = reject_unmatched_filters(&tasks, &unmatched, "--only")
        .expect_err("unknown selector should fail");

    assert!(error.to_string().contains("did you mean 'symlinks'?"));
}

#[test]
fn selector_suggestions_never_recommend_internal_tasks() {
    let sample = sample_task();
    let internal = internal_task();
    let tasks = [&sample, &internal];
    for filter in ["reload-configuration", "reload-configuratio"] {
        let filters = [filter.to_string()];
        let error = selected_task_ids(&tasks, &filters, &[], false).expect_err("internal selector");
        assert!(
            !error.to_string().contains("did you mean"),
            "unselectable tasks must not be suggested: {error}"
        );
    }
    assert_eq!(closest_selector(&tasks, "symlink"), Some("symlinks"));
}

#[test]
fn omitted_dependencies_are_reported_without_expanding_the_filter() {
    let all = vec![sample_task(), dependent_task()];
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

    let dependencies = omitted_blocking_dependencies(&all.iter().collect::<Vec<_>>(), &filtered);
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
    let all = vec![sample_task(), ordering_dependent_task()];
    let filtered = apply_task_filters(
        &all,
        &[],
        &["ordering-dependent".to_string()],
        &[],
        false,
        &Logger::test(),
    )
    .expect("valid filter");

    let dependencies = omitted_blocking_dependencies(&all.iter().collect::<Vec<_>>(), &filtered);

    assert!(
        dependencies.is_empty(),
        "an ordering-only edge should not be treated as an omitted prerequisite"
    );
}

#[test]
fn filter_warnings_add_a_separator_only_for_non_verbose_output() {
    let all = vec![sample_task(), dependent_task()];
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
    let all = vec![
        ordering_dependent_task(),
        other_task()
            .requires::<InternalTask>()
            .after::<DependentTask>(),
        dependent_task(),
        sample_task(),
    ];
    let additional = vec![internal_task()];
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
    let sample = sample_task();
    let other = other_task();
    let internal = internal_task();
    let tasks = [&sample, &other, &internal];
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
        .map(|index| {
            RegisteredTask::new(CountedTask {
                selector: format!("task-{index}"),
                calls: Arc::clone(&calls),
            })
        })
        .collect::<Vec<_>>();
    let refs = tasks.iter().collect::<Vec<_>>();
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
