use super::*;

fn as_refs(tasks: &[ProbeTask]) -> Vec<&RegisteredTask> {
    tasks.iter().map(|task| &**task).collect()
}

#[test]
fn conditional_readiness_checks_consumers_and_shares_selected_provider_probe_per_phase() {
    use crate::engine::scheduler::ExecutionSummary;
    use crate::engine::{Requirement, RequirementState};

    struct Consumer {
        id: u64,
        probes: Arc<AtomicUsize>,
    }

    impl Task for Consumer {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("consumer")
        }

        fn task_id(&self) -> TaskId {
            numeric_task_id(self.id)
        }

        fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
            vec![Requirement::new("ready", |_, _| {
                self.probes.fetch_add(1, Ordering::SeqCst);
                Ok(RequirementState::Satisfied(()))
            })]
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }

    for (selected, ran_earlier) in [(false, false), (true, false), (false, true)] {
        let fixture = ExecutionFixture::with_parallel(false);
        let provider = fixture.task("provider", 1).build();
        let providers = [numeric_task_id(99), provider.task_id()];
        let probes = Arc::new(AtomicUsize::new(0));
        let provider_probes = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&provider_probes);
        let stability = Arc::new(Requirement::new("stable", move |_, _| {
            observed.fetch_add(1, Ordering::SeqCst);
            Ok(RequirementState::Satisfied(()))
        }));
        let consumers = [2, 3, 4].map(|id| {
            let task = Consumer {
                id,
                probes: Arc::clone(&probes),
            };
            RegisteredTask::new(task)
                .after_ids(providers.clone())
                .waive_ordering_when(&providers, Arc::clone(&stability))
        });
        let mut tasks: Vec<&RegisteredTask> = consumers.iter().collect();
        if selected {
            tasks.push(&provider);
        }
        let mut prior = ExecutionSummary::default();
        if ran_earlier {
            prior.record_outcome(
                provider.task_id(),
                provider.name(),
                TaskOutcome::Cancelled,
                false,
            );
        }
        for phase_count in 1..=2 {
            let summary = run_task_graph(
                &tasks,
                None,
                &fixture.ctx,
                &fixture.log,
                Some(&prior),
                None,
                ElevationPolicy::default(),
            )
            .unwrap();
            let expected = usize::from(selected || ran_earlier) * phase_count;
            assert_eq!(probes.load(Ordering::SeqCst), consumers.len() * expected);
            assert_eq!(provider_probes.load(Ordering::SeqCst), expected);
            for consumer in &consumers {
                assert_eq!(
                    summary.outcome(&consumer.task_id()),
                    Some(TaskOutcome::Satisfied)
                );
            }
        }
    }
}

#[test]
fn prepared_phase_rebuilds_after_elevation_without_reassessing() {
    for parallel in [false, true] {
        let fixture = ExecutionFixture::with_parallel(parallel);
        let ctx = fixture.ctx.with_non_interactive(true);
        let elevated = fixture.task("elevated", 1).elevating().build();
        let tasks = [
            elevated,
            fixture.task("dependent", 4).depends_on(&[3]).build(),
            fixture.task("independent", 3).build(),
            fixture.task("blocked", 2).depends_on(&[1]).build(),
        ];
        let task_refs = as_refs(&tasks);
        let summary = run_task_graph(
            &task_refs,
            None,
            &ctx,
            &fixture.log,
            None,
            None,
            ElevationPolicy::default(),
        )
        .unwrap();

        assert_eq!(fixture.entries(), ["independent", "dependent"]);
        for (task, expected) in tasks.iter().zip([
            TaskOutcome::Unmet,
            TaskOutcome::Satisfied,
            TaskOutcome::Satisfied,
            TaskOutcome::Blocked,
        ]) {
            assert_eq!(summary.outcome(&task.task_id()), Some(expected));
            assert_eq!(task.assessments.load(Ordering::SeqCst), 1, "{}", task.name);
        }
    }
}

// ── dependency_closure ────────────────────────────────

#[test]
fn closure_is_empty_when_boundary_is_not_present() {
    let trace = trace();
    let tasks = vec![ProbeTask::new("a", 1, &trace).build()];
    assert!(
        dependency_closure(&as_refs(&tasks), &numeric_task_id(99))
            .expect("valid graph")
            .is_empty(),
        "a filtered-out boundary must produce an empty closure so the \
             caller falls back to a single graph"
    );
}

#[test]
fn closure_contains_boundary_and_transitive_dependencies() {
    let trace = trace();
    let tasks = vec![
        ProbeTask::new("root", 1, &trace).build(),
        ProbeTask::new("middle", 2, &trace).depends_on(&[1]).build(),
        ProbeTask::new("boundary", 3, &trace)
            .depends_on(&[2])
            .build(),
        ProbeTask::new("after", 4, &trace).depends_on(&[3]).build(),
    ];

    let closure = dependency_closure(&as_refs(&tasks), &numeric_task_id(3)).expect("valid graph");

    assert_eq!(
        closure.len(),
        3,
        "closure should hold root, middle, boundary"
    );
    for id in [1, 2, 3] {
        assert!(
            closure.contains(&numeric_task_id(id)),
            "closure should contain dynamic id {id}"
        );
    }
    assert!(
        !closure.contains(&numeric_task_id(4)),
        "a dependent of the boundary must not be pulled into the prefix"
    );
}

#[test]
fn closure_ignores_dependencies_absent_from_the_task_list() {
    let trace = trace();
    // Depending on a filtered-out task is normal: `--only` can remove a
    // dependency while keeping its dependent.
    let tasks = vec![
        ProbeTask::new("boundary", 3, &trace)
            .depends_on(&[42])
            .build(),
    ];

    let closure = dependency_closure(&as_refs(&tasks), &numeric_task_id(3)).expect("valid graph");

    assert_eq!(
        closure,
        HashSet::from([numeric_task_id(3)]),
        "an unmatched dependency id must not enter the closure"
    );
}

#[test]
fn closure_rejects_self_referential_dependencies() {
    let trace = trace();
    let tasks = vec![
        ProbeTask::new("boundary", 1, &trace)
            .depends_on(&[1])
            .build(),
    ];

    assert!(dependency_closure(&as_refs(&tasks), &numeric_task_id(1)).is_err());
}

#[test]
fn graph_closures_and_blocked_cascades_reach_fixed_points() {
    // One bit per possible edge to an earlier task: every DAG up to five tasks.
    for size in 1..=5 {
        for mask in 0..1_u32 << (size * (size - 1) / 2) {
            check_graph(size, |row, col| {
                mask & (1 << (row * (row - 1) / 2 + col)) != 0
            });
        }
    }
    check_graph(7, |row, col| row == col + 1);
    check_graph(7, |_, _| true);
}

fn check_graph(size: usize, has_edge: impl Fn(usize, usize) -> bool) {
    let trace = trace();
    let tasks = (0..size)
        .map(|row| {
            let id = u64::try_from(row).expect("small graph index") + 1;
            let dependencies = (0..row)
                .filter(|&column| has_edge(row, column))
                .map(|column| u64::try_from(column).expect("small graph index") + 1)
                .collect::<Vec<_>>();
            ProbeTask::new(&format!("task-{id}"), id, &trace)
                .depends_on(&dependencies)
                .build()
        })
        .collect::<Vec<_>>();
    let task_refs = as_refs(&tasks);
    let graph = || {
        tasks
            .iter()
            .map(|task| task.dependencies())
            .collect::<Vec<_>>()
    };

    let mut expected_dependencies = vec![false; size];
    expected_dependencies[size - 1] = true;
    loop {
        let mut changed = false;
        for row in 0..size {
            if !expected_dependencies[row] {
                continue;
            }
            for (column, marked) in expected_dependencies[..row].iter_mut().enumerate() {
                if has_edge(row, column) && !*marked {
                    *marked = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let boundary = numeric_task_id(size);
    let closure = dependency_closure(&task_refs, &boundary).expect("valid generated graph");
    for (index, expected) in expected_dependencies.iter().copied().enumerate() {
        let id = numeric_task_id(index + 1);
        assert_eq!(
            closure.contains(&id),
            expected,
            "dependency {index} in {:?}",
            graph()
        );
    }

    let mut expected_blocked = vec![false; size];
    expected_blocked[0] = true;
    loop {
        let mut changed = false;
        for row in 1..size {
            if expected_blocked[row] {
                continue;
            }
            let blocked = (0..row).any(|column| has_edge(row, column) && expected_blocked[column]);
            if blocked {
                expected_blocked[row] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut prior = crate::engine::scheduler::ExecutionSummary::default();
    prior.record_outcome(numeric_task_id(1), "task-1", TaskOutcome::Failed, false);
    let remaining_refs = &task_refs[1..];
    let remaining_graph =
        ResolvedTaskGraph::resolve(remaining_refs).expect("valid remaining graph");
    let blocked = crate::engine::scheduler::blocked_by_prior(
        remaining_refs,
        &remaining_graph,
        &HashMap::new(),
        Some(&prior),
    );
    for (index, expected) in expected_blocked.iter().copied().enumerate().skip(1) {
        let id = numeric_task_id(index + 1);
        assert_eq!(
            blocked.contains(&id),
            expected,
            "blocked {index} in {:?}",
            graph()
        );
    }
}

struct StatusProbeTask {
    id: u64,
    name: &'static str,
    visibility: crate::engine::TaskVisibility,
    log: Arc<Logger>,
    observed: Arc<Mutex<Vec<Option<String>>>>,
    cancel_on_assess: bool,
}

impl StatusProbeTask {
    fn new(
        id: u64,
        name: &'static str,
        log: &Arc<Logger>,
        observed: &Arc<Mutex<Vec<Option<String>>>>,
    ) -> Self {
        Self {
            id,
            name,
            visibility: crate::engine::TaskVisibility::Visible,
            log: Arc::clone(log),
            observed: Arc::clone(observed),
            cancel_on_assess: false,
        }
    }
}

impl Task for StatusProbeTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(self.name).with_visibility(self.visibility)
    }
    fn task_id(&self) -> TaskId {
        numeric_task_id(self.id)
    }
    fn should_run(&self, ctx: &Context) -> bool {
        self.observed
            .lock()
            .unwrap()
            .push(self.log.phase_status_labels().0);
        if self.cancel_on_assess {
            ctx.cancellation_token().cancel();
        }
        true
    }
    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        Ok(TaskResult::Ok)
    }
}

#[test]
fn prepared_phase_reports_visible_task_checks_and_clears_on_exit_conditions() {
    let fixture = ExecutionFixture::with_parallel(true);
    let observed = Arc::new(Mutex::new(Vec::new()));
    let visible = RegisteredTask::new(StatusProbeTask::new(1, "Packages", &fixture.log, &observed));
    let mut internal_inner = StatusProbeTask::new(2, "Internal step", &fixture.log, &observed);
    internal_inner.visibility = crate::engine::TaskVisibility::Internal;
    let internal = RegisteredTask::new(internal_inner);
    let (ctx, log) = (&fixture.ctx, &fixture.log);
    PreparedPhase::prepare(
        &[&visible, &internal],
        None,
        ctx,
        log,
        None,
        None,
        ElevationPolicy::default(),
    )
    .unwrap();
    assert_eq!(
        *observed.lock().unwrap(),
        vec![
            Some("Checking Packages".into()),
            Some("Checking Packages".into())
        ],
        "internal tasks must not overwrite the visible preparation label"
    );
    assert_eq!(
        log.phase_status_labels().0.as_deref(),
        Some("Checking Packages")
    );

    PreparedPhase::prepare(&[], None, ctx, log, None, None, ElevationPolicy::default()).unwrap();
    assert_eq!(log.phase_status_labels().0, None);

    let seq = ExecutionFixture::with_parallel(false);
    let seq_task = RegisteredTask::new(StatusProbeTask::new(
        1,
        "Symlinks",
        &seq.log,
        &Arc::new(Mutex::new(Vec::new())),
    ));
    PreparedPhase::prepare(
        &[&seq_task],
        None,
        &seq.ctx,
        &seq.log,
        None,
        None,
        ElevationPolicy::default(),
    )
    .unwrap();
    assert_eq!(seq.log.phase_status_labels().0, None);

    let cancelled = ExecutionFixture::with_parallel(true);
    let mut cancel_inner = StatusProbeTask::new(
        1,
        "Packages",
        &cancelled.log,
        &Arc::new(Mutex::new(Vec::new())),
    );
    cancel_inner.cancel_on_assess = true;
    let cancel_task = RegisteredTask::new(cancel_inner);
    PreparedPhase::prepare(
        &[&cancel_task],
        None,
        &cancelled.ctx,
        &cancelled.log,
        None,
        None,
        ElevationPolicy::default(),
    )
    .unwrap();
    assert_eq!(cancelled.log.phase_status_labels().0, None);

    let cyclic = ExecutionFixture::with_parallel(true);
    cyclic.log.set_phase_status("Preparing tasks");
    let sink = Arc::new(Mutex::new(Vec::new()));
    let task_a = RegisteredTask::new(StatusProbeTask::new(1, "Task A", &cyclic.log, &sink))
        .requires_ids([numeric_task_id(2)]);
    let task_b = RegisteredTask::new(StatusProbeTask::new(2, "Task B", &cyclic.log, &sink))
        .requires_ids([numeric_task_id(1)]);
    assert!(
        PreparedPhase::prepare(
            &[&task_a, &task_b],
            None,
            &cyclic.ctx,
            &cyclic.log,
            None,
            None,
            ElevationPolicy::default(),
        )
        .is_err()
    );
    assert_eq!(cyclic.log.phase_status_labels().0, None);
}
