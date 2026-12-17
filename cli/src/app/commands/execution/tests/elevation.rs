use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn elevated_child_args_scope_the_run_to_the_elevating_selectors() {
    let built = build_elevated_child_args(
        &args(&["update"]),
        &["developer-mode"],
        std::path::Path::new("fixture-root"),
        None,
        None,
    );

    assert_eq!(
        built,
        args(&[
            "update",
            "--only",
            "developer-mode",
            "--serial",
            "--elevated-child",
            "--root",
            "fixture-root",
        ]),
    );
}

#[test]
fn elevated_child_args_preserve_configuration_flags() {
    let built = build_elevated_child_args(
        &args(&[
            "update",
            "--profile",
            "desktop",
            "--root",
            "relative-repo",
            "--overlay=relative-overlay",
        ]),
        &["developer-mode"],
        std::path::Path::new(r"C:\resolved repo"),
        Some(std::path::Path::new(r"\\server\resolved overlay")),
        Some("desktop"),
    );

    assert_eq!(
        built.iter().filter(|arg| *arg == "--profile").count(),
        1,
        "resolved profile should appear once: {built:?}"
    );
    assert!(
        built
            .windows(2)
            .any(|pair| pair == ["--profile", "desktop"])
    );
    assert!(built.contains(&"--only".to_string()));
    assert_eq!(
        &built[built.len() - 4..],
        &args(&[
            "--root",
            r"C:\resolved repo",
            "--overlay",
            r"\\server\resolved overlay"
        ])
    );
    assert!(!built.iter().any(|arg| arg.contains("relative-")));
}

#[test]
fn elevated_child_args_inject_and_replace_resolved_profile() {
    for (input, expect_dry_run) in [
        (args(&["update"]), false),
        (args(&["update", "-p", "old"]), false),
        (args(&["update", "-p=old"]), false),
        (args(&["update", "-pold"]), false),
        (args(&["update", "-np", "old"]), true),
        (args(&["update", "--profile", "old"]), false),
        (args(&["update", "--profile=old"]), false),
    ] {
        let built = build_elevated_child_args(
            &input,
            &["developer-mode"],
            std::path::Path::new("fixture-root"),
            None,
            Some("resolved"),
        );

        assert_eq!(
            built.iter().filter(|arg| *arg == "--profile").count(),
            1,
            "input={input:?}, built={built:?}"
        );
        assert!(
            built
                .windows(2)
                .any(|pair| pair == ["--profile", "resolved"]),
            "input={input:?}, built={built:?}"
        );
        assert!(
            !built.iter().any(|arg| arg.contains("old")),
            "stale profile must be stripped: input={input:?}, built={built:?}"
        );
        assert_eq!(
            built.iter().any(|arg| arg == "-n"),
            expect_dry_run,
            "short cluster flags before -p must be preserved: input={input:?}, built={built:?}"
        );
    }
}

#[test]
fn elevated_child_args_drop_inherited_task_filters() {
    for filters in [
        args(&["update", "-o", "packages", "-s=registry"]),
        args(&["update", "-opackages", "-s", "registry"]),
        args(&[
            "update",
            "--only",
            "packages",
            "--skip",
            "registry",
            "--root",
            "relative-root",
            "--overlay",
            "relative-overlay",
        ]),
        args(&[
            "update",
            "--only=packages",
            "--skip=registry",
            "--root=relative-root",
            "--overlay=relative-overlay",
        ]),
    ] {
        let built = build_elevated_child_args(
            &filters,
            &["developer-mode"],
            std::path::Path::new("fixture-root"),
            None,
            None,
        );

        assert_eq!(built.iter().filter(|arg| *arg == "--only").count(), 1);
        assert!(!built.iter().any(|arg| arg.contains("packages")));
        assert!(!built.iter().any(|arg| arg.contains("registry")));
        assert!(!built.iter().any(|arg| arg.contains("relative-")));
        assert!(!built.iter().any(|arg| arg == "--overlay"));
    }
}

#[test]
fn elevated_child_preserves_flags_before_short_filters_and_replaces_serial() {
    let built = build_elevated_child_args(
        &args(&[
            "update",
            "-vopackages",
            "-ns",
            "symlinks",
            "-pdesktop",
            "--serial",
        ]),
        &["developer-mode"],
        std::path::Path::new("fixture-root"),
        None,
        Some("base"),
    );
    let parsed =
        crate::app::cli::Cli::parse_from(std::iter::once("dotfiles".to_string()).chain(built));
    let crate::app::cli::Command::Update(opts) = parsed.command else {
        panic!("expected update");
    };
    assert!(opts.dry_run && opts.execution.verbose && !opts.execution.parallel);
    assert_eq!(opts.repository.profile.as_deref(), Some("base"));
    assert_eq!(opts.tasks.filters.only, ["developer-mode"]);
    assert!(opts.tasks.filters.skip.is_empty());
}

#[test]
fn elevated_child_selection_does_not_expand_the_parents_dependency_closure() {
    let built = build_elevated_child_args(
        &args(&[
            "update",
            "--only",
            "developer-mode",
            "--with-deps",
            "--skip",
            "symlinks",
        ]),
        &["developer-mode"],
        std::path::Path::new("fixture-root"),
        None,
        None,
    );
    let parsed =
        crate::app::cli::Cli::try_parse_from(std::iter::once("dotfiles".to_string()).chain(built))
            .expect("elevated arguments must remain valid CLI input");
    let crate::app::cli::Command::Update(opts) = parsed.command else {
        panic!("elevation must preserve the install command");
    };
    assert!(
        !opts.tasks.with_deps,
        "a child must not rediscover or expand the parent's resolved scope"
    );
    let store = crate::app::config::store::ConfigStore::from_config(empty_config(
        std::path::PathBuf::from("fixture-root"),
    ));
    let tasks = crate::app::catalog::all_update_tasks(&store);
    let log = Logger::test();
    let selected = crate::app::filter::apply_task_filters(
        &tasks,
        &[],
        &opts.tasks.filters.only,
        &opts.tasks.filters.skip,
        opts.tasks.with_deps,
        &log,
    )
    .expect("child task selection must succeed");

    assert_eq!(
        selected
            .iter()
            .map(|task| task.selector())
            .collect::<Vec<_>>(),
        ["developer-mode"],
        "only the parent's exact delegated tasks may run elevated"
    );
}

#[test]
fn elevated_child_args_do_not_duplicate_repeated_flags() {
    let built = build_elevated_child_args(
        &args(&["update", "--no-parallel", "--elevated-child"]),
        &["developer-mode"],
        std::path::Path::new("fixture-root"),
        None,
        None,
    );

    assert_eq!(
        built
            .iter()
            .filter(|arg| matches!(arg.as_str(), "--serial" | "--no-parallel"))
            .count(),
        1
    );
    assert_eq!(
        built
            .iter()
            .filter(|arg| *arg == "--elevated-child")
            .count(),
        1
    );
}

#[cfg(unix)]
#[test]
fn unavailable_developer_mode_does_not_block_unprivileged_symlink_work() {
    use crate::app::config::store::ConfigStore;
    use crate::domains::files::config::symlinks::Symlink;
    use crate::infra::logging::TaskStatus;
    use crate::test_helpers::make_windows_context;

    for parallel in [false, true] {
        for (is_file, existing) in [(false, false), (true, true), (true, false)] {
            let fixture = tempfile::tempdir_in(".").unwrap();
            let root = crate::infra::fs::canonicalize(fixture.path()).unwrap();
            let source = root.join("symlinks/example");
            let home = root.join("home");
            std::fs::create_dir_all(root.join("symlinks")).unwrap();
            std::fs::create_dir(&home).unwrap();
            if is_file {
                std::fs::write(&source, "managed content").unwrap();
            } else {
                std::fs::create_dir(&source).unwrap();
            }
            if existing {
                std::os::unix::fs::symlink(&source, home.join(".example")).unwrap();
            }
            let mut config = empty_config(root);
            config.symlinks.push(Symlink {
                source: "example".into(),
                target: None,
                allow_external_target: false,
                origin: None,
            });
            let log = Arc::new(Logger::test());
            let ctx = make_windows_context(config.root.clone(), config.overlay.clone())
                .with_home(home.clone())
                .with_log(log.clone())
                .with_non_interactive(true)
                .with_parallel(parallel);
            let tasks = crate::app::catalog::all_update_tasks(&ConfigStore::from_config(config));
            let selected = tasks
                .iter()
                .filter(|task| matches!(task.selector(), "developer-mode" | "symlinks"))
                .collect::<Vec<_>>();
            let symlinks = selected
                .iter()
                .find(|task| task.selector() == "symlinks")
                .unwrap();
            let unavailable = is_file && !existing;
            assert!(
                !symlinks.needs_elevation(&ctx),
                "home links must never run under a potentially different UAC account"
            );

            run_tasks_to_completion(selected, &ctx, &log).unwrap();

            let entries = log.task_entries();
            let symlink_entry = entries
                .iter()
                .find(|entry| entry.name == "Symlinks")
                .unwrap();
            assert_eq!(
                symlink_entry.status,
                if unavailable {
                    TaskStatus::Skipped
                } else if existing {
                    TaskStatus::Ok
                } else {
                    TaskStatus::Changed
                },
                "parallel={parallel}, is_file={is_file}, existing={existing}"
            );
            assert_eq!(
                home.join(".example").exists(),
                !unavailable,
                "unprivileged links must converge; pending privileged links must remain skipped"
            );
        }
    }
}

#[test]
fn elevating_task_blocked_by_prior_phase_does_not_prompt_for_elevation() {
    let trace = trace();
    let prior_root = ProbeTask::new("Prior root", 1, &trace).build();
    let direct_elevating = ProbeTask::new("Direct elevating", 2, &trace)
        .depends_on(&[1])
        .build();
    let middle = ProbeTask::new("Middle", 3, &trace).depends_on(&[1]).build();
    let transitive_elevating = ProbeTask::new("Transitive elevating", 4, &trace)
        .depends_on(&[3])
        .build();
    let tasks: Vec<&RegisteredTask> = vec![&direct_elevating, &middle, &transitive_elevating];
    let assessments = HashMap::from([
        (
            direct_elevating.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        ),
        (middle.task_id(), TaskAssessment::applicable()),
        (
            transitive_elevating.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        ),
    ]);
    let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
    let mut prior = crate::engine::scheduler::ExecutionSummary::default();
    prior.record_outcome(
        prior_root.task_id(),
        prior_root.name(),
        TaskOutcome::Failed,
        false,
    );
    let (ctx, log) = execution_context(false);

    let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare_with(
        &tasks,
        &assessments,
        &graph,
        Some(&prior),
        |_, _, _, _, _, _| panic!("tasks blocked by prior phase must not trigger elevation"),
    );

    assert!(seeded.is_empty());
    let phase = crate::engine::scheduler::ScheduledPhase::new(
        &tasks,
        graph,
        assessments,
        seeded,
        Some(&prior),
    )
    .expect("valid phase");
    let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);
    assert!(trace.lock().unwrap().is_empty());
    for task in [&direct_elevating, &middle, &transitive_elevating] {
        assert_eq!(summary.outcome(&task.task_id()), Some(TaskOutcome::Blocked));
    }
}

#[test]
fn unavailable_elevation_propagates_through_scheduler_like_unmet_task() {
    use crate::infra::logging::{ActionCounts, TaskStatus};

    for (parallel, require_complete) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let trace = trace();
        let root = ProbeTask::new("Home symlinks", 1, &trace).build();
        let dependent = ProbeTask::new("Agent packages", 2, &trace)
            .depends_on(&[1])
            .build();
        let transitive = ProbeTask::new("APM updates", 3, &trace)
            .depends_on(&[2])
            .build();
        let unrelated = ProbeTask::new("Registry settings", 4, &trace).build();
        let tasks: Vec<&RegisteredTask> = vec![&transitive, &dependent, &root, &unrelated];
        let assessments = HashMap::from([(
            root.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        )]);
        let (ctx, log) = execution_context(parallel);
        let ctx = ctx
            .with_non_interactive(true)
            .with_require_complete(require_complete);

        let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
        let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare(
            &tasks,
            &assessments,
            &graph,
            None,
        );
        assert_eq!(seeded.len(), 1);
        assert!(seeded.contains_key(&root.task_id()));

        let phase =
            crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
                .expect("valid phase");
        let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);

        assert_eq!(*trace.lock().unwrap(), vec!["Registry settings"]);
        assert_eq!(summary.outcome(&root.task_id()), Some(TaskOutcome::Unmet));
        assert_eq!(
            summary.outcome(&dependent.task_id()),
            Some(TaskOutcome::Blocked)
        );
        assert_eq!(
            summary.outcome(&transitive.task_id()),
            Some(TaskOutcome::Blocked)
        );
        assert_eq!(
            summary.outcome(&unrelated.task_id()),
            Some(TaskOutcome::Satisfied)
        );
        assert_eq!(summary.failure_count(), usize::from(require_complete));

        let entries = log.task_entries();
        let root_entry = entries
            .iter()
            .find(|entry| entry.name == "Home symlinks")
            .unwrap();
        assert_eq!(
            root_entry.status,
            if require_complete {
                TaskStatus::Failed
            } else {
                TaskStatus::Skipped
            }
        );
        assert_eq!(
            root_entry.actions,
            ActionCounts {
                unmet: 1,
                ..ActionCounts::default()
            }
        );
        for name in ["Agent packages", "APM updates"] {
            let entry = entries.iter().find(|entry| entry.name == name).unwrap();
            assert_eq!(entry.status, TaskStatus::Blocked);
            assert_eq!(
                entry.message.as_deref(),
                Some("blocked by incomplete dependency: Home symlinks")
            );
        }
    }
}

#[test]
fn multiple_simultaneous_executed_and_seeded_failures_select_deterministic_blocking_cause() {
    use super::super::elevation::ElevationPlan;
    use crate::infra::logging::TaskStatus;

    for (parallel, reversed) in [(false, false), (false, true), (true, false), (true, true)] {
        let trace = trace();
        let executed_fail = ProbeTask::new("Executed failure", 1, &trace)
            .failing()
            .build();
        let seeded_unmet = ProbeTask::new("Seeded unmet", 2, &trace).build();
        let dependent = ProbeTask::new("Combined dependent", 3, &trace)
            .depends_on(&[2, 1])
            .build();
        let mut tasks: Vec<&RegisteredTask> = vec![&executed_fail, &seeded_unmet, &dependent];
        if reversed {
            tasks.reverse();
        }
        let assessments = HashMap::from([(
            seeded_unmet.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        )]);
        let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
        let (ctx, log) = execution_context(parallel);
        let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default())
            .prepare_with(&tasks, &assessments, &graph, None, |_, _, _, _, _, _| {
                ElevationPlan::Unavailable {
                    reason: "elevation unavailable",
                }
            });
        let phase =
            crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
                .expect("valid phase");
        let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);

        assert_eq!(
            summary.outcome(&dependent.task_id()),
            Some(TaskOutcome::Blocked)
        );
        let entry = log
            .task_entries()
            .into_iter()
            .find(|entry| entry.name == "Combined dependent")
            .unwrap();
        assert_eq!(entry.status, TaskStatus::Blocked);
        // Failed outranks Incomplete regardless of slice order or concurrency mode.
        assert_eq!(
            entry.message.as_deref(),
            Some("blocked by failed dependency: Executed failure"),
            "parallel={parallel}, reversed={reversed}"
        );
    }
}

#[test]
fn unavailable_elevation_preserves_task_presentation_metadata() {
    use crate::infra::logging::TaskStatus;

    struct PresentedTask;
    impl Task for PresentedTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("Presented task")
                .with_selector("presented")
                .with_visibility(crate::engine::TaskVisibility::Internal)
                .with_result_display(crate::engine::TaskResultDisplay::TransitionNotice)
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("unavailable elevation must prevent execution");
        }
    }

    for strict in [false, true] {
        let task = RegisteredTask::new(PresentedTask);
        let tasks: Vec<&RegisteredTask> = vec![&task];
        let assessments = HashMap::from([(
            task.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        )]);
        let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
        let (ctx, log) = execution_context(false);
        let ctx = ctx.with_non_interactive(true).with_require_complete(strict);
        let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare(
            &tasks,
            &assessments,
            &graph,
            None,
        );
        let phase =
            crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
                .expect("valid phase");
        let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);

        assert_eq!(summary.outcome(&task.task_id()), Some(TaskOutcome::Unmet));
        let recorded = log.task_entries();
        let entry = recorded.first().expect("elevation result must be recorded");
        assert_eq!(entry.task_id, task.log_key());
        assert_eq!(entry.name, task.name());
        assert_eq!(entry.selector.as_deref(), Some("presented"));
        assert_eq!(entry.visibility, crate::engine::TaskVisibility::Internal);
        assert_eq!(
            entry.result_display,
            crate::engine::TaskResultDisplay::TransitionNotice
        );
        assert_eq!(
            entry.status,
            if strict {
                TaskStatus::Failed
            } else {
                TaskStatus::Skipped
            }
        );
    }
}

fn elevated_child_context() -> (Context, Arc<Logger>, ElevationPolicy) {
    let global = super::super::super::tests::global(&["--elevated-child", "--non-interactive"]);
    let runtime = crate::app::commands::RuntimePolicy::new(
        &global,
        false,
        crate::infra::env::MapEnv::new()
            .with("HOME", "/fixture-home")
            .into_handle(),
        false,
        false,
    );
    let (base, log) = execution_context(false);
    let ctx = Context::new_with_policy(
        base.root().to_path_buf(),
        None,
        base.platform(),
        log.clone(),
        base.executor_arc(),
        Arc::clone(&runtime.env),
        runtime.execution,
        crate::engine::CancellationToken::new(),
    )
    .unwrap();
    (ctx, log, runtime.elevation)
}

#[test]
fn elevated_child_does_not_request_elevation_again() {
    let trace = trace();
    let task = ProbeTask::new("Home symlinks", 1, &trace).build();
    let tasks: Vec<&RegisteredTask> = vec![&task];
    let assessments = HashMap::from([(
        task.task_id(),
        TaskAssessment::applicable().with_elevation(true),
    )]);
    let (ctx, log, elevation) = elevated_child_context();
    let graph = ResolvedTaskGraph::resolve(&tasks).unwrap();
    let seeded = ElevationBroker::new(&ctx, &log, None, elevation).prepare(
        &tasks,
        &assessments,
        &graph,
        None,
    );
    assert!(
        seeded.is_empty(),
        "the child must execute its own elevating task without seeding"
    );
}

#[test]
fn elevated_child_rejects_user_scoped_graphs_before_any_task_runs() {
    struct ScopedTask {
        selector: &'static str,
        ran: Arc<AtomicUsize>,
    }
    impl Task for ScopedTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new(self.selector).with_selector(self.selector)
        }
        fn task_id(&self) -> TaskId {
            TaskId::dynamic::<Self>(self.selector)
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            self.ran.fetch_add(1, Ordering::SeqCst);
            Ok(TaskResult::Ok)
        }
    }

    for parallel in [false, true] {
        for selector in ["developer-mode", "symlinks", "registry"] {
            let ran = Arc::new(AtomicUsize::new(0));
            let machine = RegisteredTask::new(ScopedTask {
                selector: "developer-mode",
                ran: Arc::clone(&ran),
            });
            let selected = RegisteredTask::new(ScopedTask {
                selector,
                ran: Arc::clone(&ran),
            });
            let (ctx, log, elevation) = elevated_child_context();
            let ctx = ctx.with_parallel(parallel);
            let tasks: Vec<&RegisteredTask> = if selector == "developer-mode" {
                vec![&machine]
            } else {
                vec![&machine, &selected]
            };
            let result =
                RunCoordinator::new(&ctx, &log, elevation).execute(&ExecutionPlan::single(tasks));
            assert_eq!(result.is_ok(), selector == "developer-mode", "{selector}");
            assert_eq!(
                ran.load(Ordering::SeqCst),
                usize::from(selector == "developer-mode")
            );
            if selector != "developer-mode" {
                assert!(
                    log.task_entries().is_empty(),
                    "reject the whole graph before scheduling"
                );
            }
        }
    }
}

#[test]
fn windows_broker_does_not_delegate_user_scoped_assessments() {
    let trace = trace();
    let task = ProbeTask::new("Home symlinks", 1, &trace).build();
    let tasks: Vec<&RegisteredTask> = vec![&task];
    let assessments = HashMap::from([(
        task.task_id(),
        TaskAssessment::applicable().with_elevation(true),
    )]);
    let graph = ResolvedTaskGraph::resolve(&tasks).unwrap();
    let (base, log) = execution_context(false);
    let ctx = crate::test_helpers::make_windows_context(base.root().to_path_buf(), None)
        .with_non_interactive(true);
    let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare(
        &tasks,
        &assessments,
        &graph,
        None,
    );
    assert!(
        seeded.is_empty(),
        "user-scoped tasks must remain unseeded in the parent"
    );
}

#[test]
fn strict_completion_counts_unavailable_elevation_as_failure() {
    let trace = trace();
    let root = ProbeTask::new("Home symlinks", 1, &trace).build();
    let tasks: Vec<&RegisteredTask> = vec![&root];
    let assessments = HashMap::from([(
        root.task_id(),
        TaskAssessment::applicable().with_elevation(true),
    )]);
    let (ctx, log) = execution_context(false);
    let ctx = ctx.with_non_interactive(true).with_require_complete(true);

    let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
    let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare(
        &tasks,
        &assessments,
        &graph,
        None,
    );
    let phase =
        crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
            .expect("valid phase");
    let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);

    assert_eq!(summary.failure_count(), 1);
    assert_eq!(summary.outcome(&root.task_id()), Some(TaskOutcome::Unmet));
}

#[test]
fn cancellation_during_assessment_stops_remaining_task_assessments() {
    use crate::app::commands::error::CommandInterrupted;

    struct CancellingAssessTask {
        token: crate::engine::CancellationToken,
    }
    impl Task for CancellingAssessTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("Cancelling assess")
        }
        fn should_run(&self, _ctx: &Context) -> bool {
            self.token.cancel();
            true
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("cancelled task must not run");
        }
    }

    struct MustNotAssessTask {
        assessed: Arc<AtomicUsize>,
    }
    impl Task for MustNotAssessTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("Later task")
        }
        fn should_run(&self, _ctx: &Context) -> bool {
            self.assessed.fetch_add(1, Ordering::SeqCst);
            true
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("cancelled task must not run");
        }
    }

    let token = crate::engine::CancellationToken::new();
    let assessed = Arc::new(AtomicUsize::new(0));
    let first = RegisteredTask::new(CancellingAssessTask {
        token: token.clone(),
    });
    let second = RegisteredTask::new(MustNotAssessTask {
        assessed: Arc::clone(&assessed),
    });
    let (ctx, log) = execution_context(false);
    let ctx = ctx.with_cancellation(token);

    let tasks: Vec<&RegisteredTask> = vec![&first, &second];
    let err = run_tasks_to_completion(tasks, &ctx, &log).unwrap_err();
    assert!(
        err.downcast_ref::<CommandInterrupted>().is_some(),
        "expected CommandInterrupted, got {err:#}"
    );
    assert_eq!(
        assessed.load(Ordering::SeqCst),
        0,
        "remaining tasks must not be assessed once cancelled"
    );
}

#[test]
fn failed_elevated_child_is_preserved_even_when_parent_is_cancelled() {
    use super::super::elevation::ElevationPlan;
    use crate::infra::logging::TaskStatus;

    let trace = trace();
    let root = ProbeTask::new("Developer Mode", 1, &trace).build();
    let dependent = ProbeTask::new("Home symlinks", 2, &trace)
        .depends_on(&[1])
        .build();
    let tasks: Vec<&RegisteredTask> = vec![&root, &dependent];
    let assessments = HashMap::from([(
        root.task_id(),
        TaskAssessment::applicable().with_elevation(true),
    )]);
    let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
    let token = crate::engine::CancellationToken::new();
    let (ctx, log) = execution_context(false);
    let ctx = ctx.with_cancellation(token.clone());

    let seeded = ElevationBroker::new(&ctx, &log, None, ElevationPolicy::default()).prepare_with(
        &tasks,
        &assessments,
        &graph,
        None,
        |_, _, _, _, _, _| {
            token.cancel();
            ElevationPlan::Failed {
                reason: "elevated step failed",
            }
        },
    );
    let phase =
        crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
            .expect("valid phase");
    let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &log);

    assert_eq!(summary.failure_count(), 1);
    assert_eq!(summary.outcome(&root.task_id()), Some(TaskOutcome::Failed));
    assert_eq!(
        summary.outcome(&dependent.task_id()),
        Some(TaskOutcome::Blocked)
    );
    let root_entry = log
        .task_entries()
        .into_iter()
        .find(|entry| entry.name == "Developer Mode")
        .expect("root failure must be logged");
    assert_eq!(root_entry.status, TaskStatus::Failed);
    assert_eq!(root_entry.message.as_deref(), Some("elevated step failed"));
}

#[test]
fn windows_elevation_maps_child_and_parent_interrupts() {
    use super::super::elevation::{ElevationPlan, windows_elevation_result};
    use crate::infra::elevation::ElevationOutcome;
    use crate::infra::exec::{ExecError, ExecResult};

    let log = Logger::test();
    assert_eq!(
        windows_elevation_result(&log, Ok(ElevationOutcome::Failed(130))),
        ElevationPlan::Interrupted
    );
    let parent_cancelled = anyhow::Error::new(ExecError::Cancelled {
        command: "pwsh".into(),
        result: ExecResult::failure("", "", None),
    })
    .context("failed to start elevated process");
    assert_eq!(
        windows_elevation_result(&log, Err(parent_cancelled)),
        ElevationPlan::Interrupted
    );
    let direct_cancelled = anyhow::Error::new(ExecError::Cancelled {
        command: "pwsh".into(),
        result: ExecResult::failure("", "", None),
    });
    assert_eq!(
        windows_elevation_result(&log, Err(direct_cancelled)),
        ElevationPlan::Interrupted
    );
    assert_eq!(
        windows_elevation_result(&log, Ok(ElevationOutcome::Failed(1))),
        ElevationPlan::Failed {
            reason: "elevated step failed",
        }
    );
    let helper_timeout = anyhow::Error::new(ExecError::TimedOut {
        command: "pwsh".into(),
        timeout: std::time::Duration::from_secs(30),
        result: ExecResult::failure("", "", None),
    })
    .context("failed to start elevated process");
    assert_eq!(
        windows_elevation_result(&log, Err(helper_timeout)),
        ElevationPlan::Failed {
            reason: "failed to request elevation",
        }
    );
}

#[test]
fn windows_elevation_broker_distinguishes_parent_cancel_from_failure() {
    use super::super::elevation::windows_elevation_result;
    use crate::infra::exec::{ExecError, ExecResult};
    use crate::infra::logging::TaskStatus;

    for cancelled_err in [true, false] {
        let trace = trace();
        let root = ProbeTask::new("Developer Mode", 1, &trace).build();
        let dependent = ProbeTask::new("Home symlinks", 2, &trace)
            .depends_on(&[1])
            .build();
        let tasks: Vec<&RegisteredTask> = vec![&root, &dependent];
        let assessments = HashMap::from([(
            root.task_id(),
            TaskAssessment::applicable().with_elevation(true),
        )]);
        let graph = ResolvedTaskGraph::resolve(&tasks).expect("valid graph");
        let token = crate::engine::CancellationToken::new();
        let (ctx, broker_log) = execution_context(false);
        let ctx = ctx.with_cancellation(token.clone());

        let seeded = ElevationBroker::new(&ctx, &broker_log, None, ElevationPolicy::default())
            .prepare_with(
                &tasks,
                &assessments,
                &graph,
                None,
                |_, target_log, _, _, _, _| {
                    token.cancel();
                    let result = if cancelled_err {
                        Err(anyhow::Error::new(ExecError::Cancelled {
                            command: "pwsh".into(),
                            result: ExecResult::failure("", "", None),
                        })
                        .context("failed to start elevated process"))
                    } else {
                        Err(anyhow::anyhow!("fixture: helper failed to start"))
                    };
                    windows_elevation_result(target_log, result)
                },
            );
        let phase =
            crate::engine::scheduler::ScheduledPhase::new(&tasks, graph, assessments, seeded, None)
                .expect("valid phase");
        let summary = crate::engine::scheduler::run_phase(&phase, &ctx, &broker_log);

        let root_entry = broker_log
            .task_entries()
            .into_iter()
            .find(|entry| entry.name == "Developer Mode")
            .expect("root result must be logged");
        if cancelled_err {
            assert_eq!(summary.failure_count(), 0);
            assert!(summary.was_interrupted());
            assert_eq!(
                summary.outcome(&root.task_id()),
                Some(TaskOutcome::Cancelled)
            );
            assert_eq!(
                summary.outcome(&dependent.task_id()),
                Some(TaskOutcome::Cancelled)
            );
            assert_eq!(root_entry.status, TaskStatus::Interrupted);
        } else {
            assert_eq!(summary.failure_count(), 1);
            assert_eq!(summary.outcome(&root.task_id()), Some(TaskOutcome::Failed));
            assert_eq!(
                summary.outcome(&dependent.task_id()),
                Some(TaskOutcome::Blocked)
            );
            assert_eq!(root_entry.status, TaskStatus::Failed);
            assert_eq!(
                root_entry.message.as_deref(),
                Some("failed to request elevation")
            );
        }
    }
}

#[test]
fn elevated_child_args_place_injected_flags_before_double_dash_terminator() {
    let built = build_elevated_child_args(
        &args(&["update", "--"]),
        &["developer-mode"],
        std::path::Path::new("fixture-root"),
        Some(std::path::Path::new("fixture-overlay")),
        Some("desktop"),
    );
    let linked = crate::infra::logging::records::child_args(&built, "parent-run");

    let terminator = linked
        .iter()
        .position(|arg| arg == "--")
        .expect("trailing terminator should be preserved");
    let before = &linked[..terminator];
    assert!(
        before
            .windows(2)
            .any(|pair| pair == ["--profile", "desktop"])
    );
    assert!(
        before
            .windows(2)
            .any(|pair| pair == ["--only", "developer-mode"])
    );
    assert!(before.iter().any(|arg| arg == "--serial"));
    assert!(before.iter().any(|arg| arg == "--elevated-child"));
    assert!(
        before
            .windows(2)
            .any(|pair| pair == ["--root", "fixture-root"])
    );
    assert!(
        before
            .windows(2)
            .any(|pair| pair == ["--overlay", "fixture-overlay"])
    );
    assert!(
        before
            .windows(2)
            .any(|pair| pair == ["--parent-run-id", "parent-run"])
    );
    assert_eq!(&linked[terminator..], &["--"]);

    let parsed =
        crate::app::cli::Cli::try_parse_from(std::iter::once("dotfiles".to_string()).chain(linked))
            .expect("elevated child args with trailing `--` must remain valid CLI input");
    assert_eq!(parsed.parent_run_id.as_deref(), Some("parent-run"));
    let crate::app::cli::Command::Update(opts) = parsed.command else {
        panic!("expected Update command");
    };
    assert_eq!(opts.repository.profile.as_deref(), Some("desktop"));
    assert!(opts.elevated_child);
}
