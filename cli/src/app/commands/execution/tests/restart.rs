use super::*;

// ── run_tasks_to_completion_with_reload ───────────────

#[test]
fn reload_runs_after_the_boundary_closure_and_replaces_remaining_tasks() {
    let fixture = ExecutionFixture::with_parallel(false);
    let before = fixture.task("before-boundary", 1).build();
    let boundary = fixture.task("boundary", 2).depends_on(&[1]).build();
    let boundary_id = boundary.task_id();
    let stale_after = fixture
        .task("stale-after-boundary", 3)
        .depends_on(&[2])
        .build();
    let reloaded = fixture
        .task("reloaded-after-boundary", 4)
        .depends_on(&[2])
        .build();

    fixture
        .run_with_reload(
            vec![
                before.into_registered(),
                boundary.into_registered(),
                stale_after.into_registered(),
            ],
            &boundary_id,
            || true,
            || Ok(vec![reloaded.into_registered()]),
        )
        .expect("reload phase should succeed");

    assert_eq!(
        fixture.entries(),
        ["before-boundary", "boundary", "reloaded-after-boundary"],
        "phase two must run the reloaded tasks instead of the pre-sync graph"
    );
}

#[test]
fn reload_drops_pre_boundary_tasks_before_building_the_next_phase() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct DropObservedTask {
        id: TaskId,
        dropped: Arc<AtomicBool>,
    }

    impl Drop for DropObservedTask {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    impl Task for DropObservedTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("stale")
        }

        fn task_id(&self) -> TaskId {
            self.id.clone()
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }

    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).build();
    let boundary_id = boundary.task_id();
    let stale_dropped = Arc::new(AtomicBool::new(false));
    let stale = RegisteredTask::new(DropObservedTask {
        id: numeric_task_id(2),
        dropped: Arc::clone(&stale_dropped),
    });
    let fresh = fixture.task("fresh", 3).build();

    fixture
        .run_with_reload(
            vec![boundary.into_registered(), stale],
            &boundary_id,
            || true,
            || {
                assert!(
                    stale_dropped.load(Ordering::SeqCst),
                    "pre-sync tasks must be dropped before reloading so stale config handles do not survive"
                );
                Ok(vec![fresh.into_registered()])
            },
        )
        .unwrap();

    assert_eq!(fixture.entries(), ["boundary", "fresh"]);
}

#[test]
fn reload_error_stops_execution_without_running_phase_two() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).build();
    let boundary_id = boundary.task_id();
    let stale = fixture.task("stale", 2).depends_on(&[1]).build();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered(), stale.into_registered()],
            &boundary_id,
            || true,
            || Err(anyhow!("invalid configuration after sync")),
        )
        .expect_err("reload failure must propagate");

    assert_eq!(error.to_string(), "invalid configuration after sync");
    assert_eq!(fixture.entries(), ["boundary"]);
}

#[test]
fn reload_adjusts_progress_total_when_reloaded_task_count_changes() {
    for (stale_count, reloaded_count) in [(1usize, 2usize), (2, 1)] {
        let fixture = ExecutionFixture::with_parallel(false);
        let boundary = fixture.task("boundary", 1).build();
        let boundary_id = boundary.task_id();
        let mut tasks = vec![boundary.into_registered()];
        for index in 0..stale_count {
            let id = u64::try_from(index + 2).unwrap();
            tasks.push(
                fixture
                    .task(&format!("stale-{index}"), id)
                    .depends_on(&[1])
                    .build()
                    .into_registered(),
            );
        }
        let mut reloaded = Vec::with_capacity(reloaded_count);
        for index in 0..reloaded_count {
            let id = u64::try_from(index + 10).unwrap();
            reloaded.push(
                fixture
                    .task(&format!("reloaded-{index}"), id)
                    .depends_on(&[1])
                    .build()
                    .into_registered(),
            );
        }

        fixture
            .run_with_reload(tasks, &boundary_id, || true, || Ok(reloaded))
            .unwrap();

        let expected_total = 1 + reloaded_count;
        assert_eq!(fixture.log.task_entries().len(), expected_total);
        assert_eq!(
            fixture.log.task_progress_counts(),
            Some((expected_total, expected_total)),
            "stale_count={stale_count}, reloaded_count={reloaded_count}"
        );
    }
}

#[test]
fn unsatisfied_reload_condition_runs_the_remaining_graph() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).build();
    let boundary_id = boundary.task_id();
    let remaining = fixture.task("remaining", 2).depends_on(&[1]).build();

    fixture
        .run_with_reload(
            vec![boundary.into_registered(), remaining.into_registered()],
            &boundary_id,
            || false,
            || panic!("reload action must not run"),
        )
        .expect("run should continue without a reload");

    assert_eq!(fixture.entries(), ["boundary", "remaining"]);
}

#[test]
fn missing_boundary_falls_back_to_one_graph_without_reload() {
    for parallel in [false, true] {
        let fixture = ExecutionFixture::with_parallel(parallel);
        let task = fixture.task("static", 1).build();

        fixture
            .run_with_reload(
                vec![task.into_registered()],
                &numeric_task_id(404),
                || true,
                || panic!("a filtered boundary must not trigger reload"),
            )
            .expect("missing boundary should use a single graph");

        assert_eq!(fixture.entries(), ["static"], "parallel={parallel}");
    }
}

#[test]
fn failed_boundary_suppresses_reload() {
    for parallel in [false, true] {
        for failure in [ProbeFailure::Error, ProbeFailure::Result] {
            let fixture = ExecutionFixture::with_parallel(parallel);
            let boundary = fixture.task("boundary", 1).with_failure(failure).build();
            let boundary_id = boundary.task_id();
            let remaining = fixture.task("remaining", 2).depends_on(&[1]).build();

            let error = fixture
                .run_with_reload(
                    vec![boundary.into_registered(), remaining.into_registered()],
                    &boundary_id,
                    || true,
                    || panic!("a failed boundary must not trigger reload"),
                )
                .expect_err("boundary failure must fail the run");

            assert!(
                error.downcast_ref::<TaskFailures>().is_some(),
                "parallel={parallel}, failure={failure:?}: {error:#}"
            );
            assert_eq!(
                fixture.entries(),
                ["boundary"],
                "parallel={parallel}, failure={failure:?}"
            );
        }
    }
}

#[test]
fn failed_boundary_stops_independent_tasks_when_it_changed_reload_inputs() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture
        .task("partially-updated-boundary", 1)
        .failing()
        .build();
    let boundary_id = boundary.task_id();
    let independent = fixture.task("independent", 2).build();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered(), independent.into_registered()],
            &boundary_id,
            || true,
            || panic!("a failed update must be reported before reloading"),
        )
        .expect_err("the boundary failure must fail the run");

    assert!(error.downcast_ref::<TaskFailures>().is_some());
    assert_eq!(
        fixture.entries(),
        ["partially-updated-boundary"],
        "remaining tasks must not use inputs loaded before the partial update"
    );
}

#[test]
fn cancellation_suppresses_reload() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).build();
    let boundary_id = boundary.task_id();
    fixture.ctx.cancellation_token().cancel();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered()],
            &boundary_id,
            || panic!("a cancelled run must not inspect reload inputs"),
            || panic!("a cancelled run must not trigger reload"),
        )
        .expect_err("a cancelled run must be interrupted");

    assert!(error.is::<CommandInterrupted>(), "{error:#}");
    assert!(fixture.entries().is_empty());
}

#[test]
fn typed_interruption_stops_the_next_phase_and_suppresses_reload() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).interrupted().build();
    let boundary_id = boundary.task_id();
    let independent = fixture.task("independent", 2).build();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered(), independent.into_registered()],
            &boundary_id,
            || panic!("an interrupted phase must not inspect reload inputs"),
            || panic!("an interrupted phase must not reload"),
        )
        .unwrap_err();

    assert!(error.is::<CommandInterrupted>(), "{error:#}");
    assert!(!fixture.ctx.is_cancelled());
    assert_eq!(fixture.entries(), ["boundary"]);
}

#[test]
fn cancellation_after_boundary_completion_suppresses_reload() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).cancelling().build();
    let boundary_id = boundary.task_id();
    let independent = fixture.task("independent", 2).build();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered(), independent.into_registered()],
            &boundary_id,
            || panic!("a cancelled phase must not inspect reload inputs"),
            || panic!("a completed boundary must not reload a cancelled command"),
        )
        .unwrap_err();

    assert!(error.is::<CommandInterrupted>(), "{error:#}");
    assert_eq!(fixture.entries(), ["boundary"]);
}

#[test]
fn cancellation_during_reload_check_suppresses_the_action() {
    let fixture = ExecutionFixture::with_parallel(false);
    let boundary = fixture.task("boundary", 1).build();
    let boundary_id = boundary.task_id();

    let error = fixture
        .run_with_reload(
            vec![boundary.into_registered()],
            &boundary_id,
            || {
                fixture.ctx.cancellation_token().cancel();
                true
            },
            || panic!("a late cancellation must still suppress reload"),
        )
        .unwrap_err();

    assert!(error.is::<CommandInterrupted>(), "{error:#}");
    assert_eq!(fixture.entries(), ["boundary"]);
}

#[test]
fn prepared_phase_resolves_conditional_waits_again_for_each_run() {
    struct Consumer {
        trace: Trace,
        ready: bool,
    }
    struct Provider(Trace);
    impl Task for Provider {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("provider")
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            self.0.lock().unwrap().push("provider".into());
            Ok(TaskResult::Ok)
        }
    }
    impl Task for Consumer {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("consumer")
        }
        fn ordering_requirements(&self) -> Vec<crate::engine::Requirement<'_>> {
            vec![crate::engine::Requirement::new("consumer-input", |_, _| {
                Ok(if self.ready {
                    crate::engine::RequirementState::Satisfied(())
                } else {
                    crate::engine::RequirementState::unsatisfied("input missing")
                })
            })]
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            self.trace.lock().unwrap().push("consumer".into());
            Ok(TaskResult::Ok)
        }
    }
    let root = tempfile::tempdir().unwrap();
    let (ctx, log) = make_static_context(root.path().to_path_buf(), None);
    let ctx = ctx.with_parallel(false);
    for ready in [true, false] {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let provider = RegisteredTask::new(Provider(Arc::clone(&trace)));
        let consumer = RegisteredTask::new(Consumer {
            trace: Arc::clone(&trace),
            ready,
        })
        .after::<Provider>()
        .waive_ordering_when(
            &[provider.task_id()],
            crate::engine::Requirement::new("provider-stable", |_, _| {
                Ok(crate::engine::RequirementState::Satisfied(()))
            }),
        );
        let tasks: [&RegisteredTask; 2] = [&consumer, &provider];
        run_tasks_to_completion(tasks, &ctx, &log).unwrap();
        let expected = if ready {
            vec!["consumer", "provider"]
        } else {
            vec!["provider", "consumer"]
        };
        assert_eq!(*trace.lock().unwrap(), expected);
    }
}

#[test]
fn reload_boundary_holds_preparing_tasks_only_for_parallel_continuations() {
    for (parallel, has_remaining, should_reload, expected_next) in [
        (true, true, false, Some("Preparing tasks")),
        (true, true, true, Some("Preparing tasks")),
        (false, true, false, None),
        (true, false, false, None),
    ] {
        let fixture = ExecutionFixture::with_parallel(parallel);
        let boundary = fixture.task("boundary", 1).build();
        let boundary_id = boundary.task_id();
        let remaining = fixture.task("remaining", 2).depends_on(&[1]).build();
        let tasks = if has_remaining {
            vec![boundary.into_registered(), remaining.into_registered()]
        } else {
            vec![boundary.into_registered()]
        };
        let seen_in_decide = std::cell::RefCell::new((None, None));
        let seen_in_reload = std::cell::RefCell::new((None, None));
        fixture
            .run_with_reload(
                tasks,
                &boundary_id,
                || {
                    *seen_in_decide.borrow_mut() = fixture.log.phase_status_labels();
                    should_reload
                },
                || {
                    assert!(should_reload, "unexpected reload");
                    *seen_in_reload.borrow_mut() = fixture.log.phase_status_labels();
                    Ok(vec![fixture.task("reloaded", 3).build().into_registered()])
                },
            )
            .unwrap();
        assert_eq!(
            seen_in_decide.borrow().1.as_deref(),
            expected_next,
            "parallel={parallel}, has_remaining={has_remaining}, should_reload={should_reload}"
        );
        assert_eq!(
            *seen_in_reload.borrow(),
            (None, None),
            "next-phase guard must be dropped before reloading"
        );
        assert_eq!(
            fixture.log.phase_status_labels(),
            (None, None),
            "phase status must be clean after execute_with_reload"
        );
    }
}

#[test]
fn reload_boundary_runs_ordering_predecessors_in_phase_one() {
    let fixture = ExecutionFixture::with_parallel(false);
    let predecessor = fixture.task("predecessor", 1).build();
    let predecessor_id = predecessor.task_id();
    let boundary = fixture
        .task("boundary", 2)
        .ordering(&[1])
        .build()
        .into_registered();
    assert_eq!(boundary.ordering_dependencies(), &[predecessor_id]);
    let boundary_id = boundary.task_id();
    let dependent = fixture.task("dependent", 3).depends_on(&[2]).build();

    fixture
        .run_with_reload(
            vec![
                predecessor.into_registered(),
                boundary,
                dependent.into_registered(),
            ],
            &boundary_id,
            || true,
            || Ok(vec![fixture.task("reloaded", 4).build().into_registered()]),
        )
        .unwrap();

    assert_eq!(
        fixture.entries(),
        vec!["predecessor", "boundary", "reloaded"],
        "ordering predecessor of the reload boundary must run in phase 1 before the boundary and reload"
    );
}
