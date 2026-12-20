//! Structural invariants of the resolved task dependency graph.
//!
//! The hand-written cases in `engine::graph` cover the shapes someone thought
//! to write down. These tests instead assert the properties that must hold for
//! *every* graph, checked across a deterministic family of generated shapes, so
//! a scheduling regression cannot hide in a shape nobody enumerated.
//!
//! Generation is seeded and reproducible: a failure names the exact seed and
//! shape that broke.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use crate::engine::graph::{GraphError, ResolvedTaskGraph};
use crate::engine::{Context, RegisteredTask, Task, TaskAssessment, TaskId, TaskMeta, TaskResult};
use crate::test_helpers::numeric_task_id;

/// A task whose identity is supplied at construction time.
///
/// [`TaskId::dynamic`] makes it possible to build arbitrary graph shapes at
/// runtime, which type-derived ids cannot express.
struct GeneratedTask {
    name: String,
    id: TaskId,
}

impl Task for GeneratedTask {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(&self.name)
    }

    fn task_id(&self) -> TaskId {
        self.id.clone()
    }

    fn should_run(&self, _ctx: &Context) -> bool {
        true
    }

    fn run(&self, _ctx: &Context) -> Result<TaskResult> {
        Ok(TaskResult::Ok)
    }
}

fn register_task(
    name: String,
    id: TaskId,
    dependencies: Vec<TaskId>,
    ordering: Vec<TaskId>,
) -> RegisteredTask {
    RegisteredTask::new(GeneratedTask { name, id })
        .requires_ids(dependencies)
        .after_ids(ordering)
}

/// Deterministic linear congruential generator (the numeric constants are the
/// well-known `Numerical Recipes` parameters).
struct Rng(u64);

impl Rng {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 33).unwrap_or(u32::MAX)
    }

    /// Return `true` with probability `numerator / 100`.
    fn chance(&mut self, numerator: u32) -> bool {
        self.next_u32() % 100 < numerator
    }
}

/// Build `size` tasks whose edges always point from a lower index to a higher
/// one, which makes the graph acyclic by construction.
fn generate_dag(seed: u64, size: usize, edge_chance: u32) -> Vec<RegisteredTask> {
    let mut rng = Rng::new(seed);
    let mut tasks: Vec<RegisteredTask> = Vec::with_capacity(size);
    for idx in 0..size {
        let dependencies = (0..idx)
            .filter(|_| rng.chance(edge_chance))
            .map(numeric_task_id)
            .collect();
        tasks.push(register_task(
            format!("task-{idx}"),
            numeric_task_id(idx),
            dependencies,
            Vec::new(),
        ));
    }
    tasks
}

fn as_refs(tasks: &[RegisteredTask]) -> Vec<&RegisteredTask> {
    tasks.iter().collect()
}

/// Seeds and shapes exercised by every invariant below.
const SHAPES: &[(u64, usize, u32)] = &[
    (1, 1, 50),
    (2, 2, 100),
    (3, 8, 10),
    (4, 8, 50),
    (5, 16, 25),
    (6, 32, 5),
    (7, 32, 40),
    (8, 64, 3),
];

#[test]
fn execution_order_is_a_permutation_of_every_task() {
    for &(seed, size, edge_chance) in SHAPES {
        let tasks = generate_dag(seed, size, edge_chance);
        let graph =
            ResolvedTaskGraph::resolve(&as_refs(&tasks)).expect("acyclic graph should resolve");

        let order: Vec<usize> = graph.execution_order().collect();
        assert_eq!(
            order.len(),
            size,
            "execution order dropped tasks (seed {seed}, size {size})"
        );
        let unique: HashSet<usize> = order.iter().copied().collect();
        assert_eq!(
            unique.len(),
            size,
            "execution order repeated a task (seed {seed}, size {size})"
        );
    }
}

#[test]
fn every_dependency_is_scheduled_before_its_dependent() {
    for &(seed, size, edge_chance) in SHAPES {
        let mut tasks = generate_dag(seed, size, edge_chance);
        tasks.reverse();
        let graph =
            ResolvedTaskGraph::resolve(&as_refs(&tasks)).expect("acyclic graph should resolve");

        let mut position = vec![usize::MAX; size];
        for (slot, task_idx) in graph.execution_order().enumerate() {
            position[task_idx] = slot;
        }

        for (task_idx, task) in tasks.iter().enumerate() {
            for dep in task.dependencies() {
                let dep_idx = tasks
                    .iter()
                    .position(|candidate| &candidate.task_id() == dep)
                    .unwrap();
                assert!(
                    position[dep_idx] < position[task_idx],
                    "task {task_idx} scheduled before dependency {dep_idx} \
                     (seed {seed}, size {size})"
                );
            }
        }
    }
}

#[test]
fn dependents_are_the_exact_reverse_of_dependencies() {
    for &(seed, size, edge_chance) in SHAPES {
        let tasks = generate_dag(seed, size, edge_chance);
        let graph =
            ResolvedTaskGraph::resolve(&as_refs(&tasks)).expect("acyclic graph should resolve");

        let mut forward: HashSet<(usize, usize)> = HashSet::new();
        let mut reverse: HashSet<(usize, usize)> = HashSet::new();
        let mut expected: HashSet<(usize, usize)> = HashSet::new();
        for task_idx in 0..size {
            for dep in tasks[task_idx].dependencies() {
                let dep_idx = tasks
                    .iter()
                    .position(|task| &task.task_id() == dep)
                    .unwrap();
                expected.insert((dep_idx, task_idx));
            }
            for &dep_idx in graph.dependencies(task_idx) {
                forward.insert((dep_idx, task_idx));
            }
            for &dependent_idx in graph.dependents(task_idx) {
                reverse.insert((task_idx, dependent_idx));
            }
        }
        assert_eq!(
            forward, expected,
            "resolved dependencies must retain the input edges (seed {seed}, size {size})"
        );
        assert_eq!(
            reverse, expected,
            "resolved dependents must retain the input edges (seed {seed}, size {size})"
        );
    }
}

#[test]
fn adding_a_back_edge_always_produces_a_cycle() {
    for &(seed, size, edge_chance) in SHAPES {
        if size < 2 {
            continue;
        }
        let mut tasks = generate_dag(seed, size, edge_chance);

        // Force a path from the first task to the last, then close it with a
        // back edge from the first task to the last.
        for (idx, slot) in tasks.iter_mut().enumerate().skip(1) {
            let dep = numeric_task_id(idx - 1);
            let task = std::mem::replace(
                slot,
                register_task(String::new(), numeric_task_id(usize::MAX), vec![], vec![]),
            );
            *slot = task.requires_ids([dep]);
        }
        let first = std::mem::replace(
            &mut tasks[0],
            register_task(String::new(), numeric_task_id(usize::MAX), vec![], vec![]),
        );
        tasks[0] = first.requires_ids([numeric_task_id(size - 1)]);

        let GraphError::Cycle { path } = ResolvedTaskGraph::resolve(&as_refs(&tasks)).unwrap_err()
        else {
            panic!("back edge must produce a cycle (seed {seed}, size {size})");
        };
        assert!(path.len() >= 3, "seed {seed}, size {size}");
        assert_eq!(path.first(), path.last(), "cycle must be closed");
        for edge in path.windows(2) {
            let source = tasks.iter().find(|task| task.name() == edge[0]).unwrap();
            let target = tasks.iter().find(|task| task.name() == edge[1]).unwrap();
            assert!(
                source.dependencies().contains(&target.task_id()),
                "diagnostic invented an edge: {edge:?} (seed {seed}, size {size})"
            );
        }
    }
}

#[test]
fn cycle_diagnostic_excludes_a_long_chain_waiting_on_the_cycle() {
    let mut tasks: Vec<_> = (0..4096)
        .map(|i| {
            register_task(
                format!("waiting-{i}"),
                numeric_task_id(i),
                vec![],
                vec![numeric_task_id(i + 1)],
            )
        })
        .collect();
    tasks.push(register_task(
        "a".into(),
        numeric_task_id(4096),
        vec![numeric_task_id(4097)],
        vec![],
    ));
    tasks.push(register_task(
        "b".into(),
        numeric_task_id(4097),
        vec![],
        vec![numeric_task_id(4096)],
    ));
    assert!(matches!(
        ResolvedTaskGraph::resolve(&as_refs(&tasks)),
        Err(GraphError::Cycle { path }) if path == ["a", "b", "a"]
    ));
}

#[test]
fn a_self_dependency_is_a_cycle() {
    let tasks = vec![register_task(
        "self".to_string(),
        numeric_task_id(0),
        vec![numeric_task_id(0)],
        Vec::new(),
    )];
    assert!(matches!(
        ResolvedTaskGraph::resolve(&as_refs(&tasks)).err(),
        Some(GraphError::Cycle { path }) if path == ["self", "self"]
    ));
}

#[test]
fn duplicate_ids_are_rejected_regardless_of_shape() {
    for &(seed, size, edge_chance) in SHAPES {
        if size < 2 {
            continue;
        }
        let mut tasks = generate_dag(seed, size, edge_chance);
        let deps = tasks[size - 1].dependencies().to_vec();
        tasks[size - 1] = register_task(
            format!("task-{}", size - 1),
            numeric_task_id(0),
            deps,
            Vec::new(),
        );

        assert!(
            matches!(
                ResolvedTaskGraph::resolve(&as_refs(&tasks)).err(),
                Some(GraphError::DuplicateId { .. })
            ),
            "duplicate id not rejected (seed {seed}, size {size})"
        );
    }
}

#[test]
fn dependencies_outside_the_filtered_slice_are_ignored() {
    // Command filters can remove a dependency from the active task list; the
    // remaining tasks must still resolve against each other.
    let tasks = vec![
        register_task(
            "present".to_string(),
            numeric_task_id(0),
            vec![numeric_task_id(99)],
            Vec::new(),
        ),
        register_task(
            "dependent".to_string(),
            numeric_task_id(1),
            vec![numeric_task_id(0), numeric_task_id(99)],
            Vec::new(),
        ),
    ];

    let graph =
        ResolvedTaskGraph::resolve(&as_refs(&tasks)).expect("missing deps are not an error");
    assert!(graph.dependencies(0).is_empty());
    assert_eq!(graph.dependencies(1), &[0]);
    assert_eq!(graph.execution_order().collect::<Vec<_>>(), vec![0, 1]);
}

#[test]
fn closures_preserve_edge_kinds_after_deduplication() {
    let make_task = |index, dependencies: &[usize], ordering: &[usize]| {
        register_task(
            format!("task-{index}"),
            numeric_task_id(index),
            dependencies.iter().copied().map(numeric_task_id).collect(),
            ordering.iter().copied().map(numeric_task_id).collect(),
        )
    };
    let mut tasks = vec![
        make_task(0, &[], &[]),
        make_task(1, &[0], &[]),
        make_task(2, &[], &[]),
        make_task(3, &[1, 1], &[1, 2, 2, 99]),
        make_task(4, &[3], &[]),
        make_task(5, &[], &[4]),
    ];
    tasks.reverse();
    let graph = ResolvedTaskGraph::resolve(&as_refs(&tasks)).unwrap();
    let index_of = |id| {
        tasks
            .iter()
            .position(|task| task.task_id() == numeric_task_id(id))
            .unwrap()
    };
    let leaf = index_of(3);
    assert_eq!(graph.dependencies(leaf), &[index_of(1), index_of(2)]);
    assert!(graph.blocks_on_failure(leaf, index_of(1)));
    assert!(!graph.blocks_on_failure(leaf, index_of(2)));
    assert!(graph.contains(&numeric_task_id(3)));
    assert!(!graph.contains(&numeric_task_id(99)));

    let mut selected = HashSet::from([numeric_task_id(3), numeric_task_id(99)]);
    graph.extend_dependency_closure(&mut selected);
    assert_eq!(
        selected,
        [0, 1, 2, 3, 99].into_iter().map(numeric_task_id).collect(),
        "only reachable blocking and ordering dependencies belong in the closure"
    );
    let once = selected.clone();
    graph.extend_dependency_closure(&mut selected);
    assert_eq!(selected, once, "dependency closure must be idempotent");
}

#[test]
fn applying_waivers_reindexes_a_reordered_task_slice() {
    let provider = register_task("provider".into(), numeric_task_id(0), vec![], vec![]);
    let consumer = register_task(
        "consumer".into(),
        numeric_task_id(1),
        vec![numeric_task_id(0)],
        vec![],
    );
    let declared = ResolvedTaskGraph::resolve(&[&provider, &consumer]).unwrap();
    let reordered = declared
        .apply_waivers(&[&consumer, &provider], &HashMap::new())
        .unwrap();
    assert_eq!(reordered.execution_order().collect::<Vec<_>>(), [1, 0]);
    assert!(reordered.blocks_on_failure(0, 1));
}

#[test]
fn apply_waivers_preserves_unwaived_and_blocking_edges_while_dropping_waived_ordering_edges() {
    let provider = register_task("provider".into(), numeric_task_id(0), vec![], vec![]);
    let ordered = register_task(
        "ordered".into(),
        numeric_task_id(1),
        vec![],
        vec![numeric_task_id(0)],
    );
    let both = register_task(
        "both".into(),
        numeric_task_id(2),
        vec![numeric_task_id(0)],
        vec![numeric_task_id(0)],
    );
    let tasks = [provider, ordered, both];
    let refs = as_refs(&tasks);
    let static_graph = ResolvedTaskGraph::resolve(&refs).unwrap();

    // Fast path: no active ordering-only edge is waived (waiving a blocking edge
    // or an absent task does not change the graph).
    let no_op_assessments = HashMap::from([(
        numeric_task_id(2),
        TaskAssessment::applicable()
            .with_satisfied_ordering(&[numeric_task_id(0), numeric_task_id(99)]),
    )]);
    let unchanged = static_graph
        .clone()
        .apply_waivers(&refs, &no_op_assessments)
        .unwrap();
    assert_eq!(unchanged.dependencies(1), &[0]);
    assert_eq!(unchanged.dependencies(2), &[0]);
    assert!(unchanged.blocks_on_failure(2, 0));
    assert_eq!(
        unchanged.execution_order().collect::<Vec<_>>(),
        static_graph.execution_order().collect::<Vec<_>>()
    );

    // Active waiver: only the ordering-only edge on `ordered` is removed.
    let active_assessments = HashMap::from([
        (
            numeric_task_id(1),
            TaskAssessment::applicable().with_satisfied_ordering(&[numeric_task_id(0)]),
        ),
        (
            numeric_task_id(2),
            TaskAssessment::applicable().with_satisfied_ordering(&[numeric_task_id(0)]),
        ),
    ]);
    let waived = static_graph
        .apply_waivers(&refs, &active_assessments)
        .unwrap();
    assert!(waived.dependencies(1).is_empty());
    assert_eq!(waived.dependencies(2), &[0]);
    assert!(waived.blocks_on_failure(2, 0));
    assert_eq!(waived.dependents(0), &[2]);
}
