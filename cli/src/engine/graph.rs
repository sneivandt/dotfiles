//! Task dependency graph utilities.
#![expect(
    clippy::indexing_slicing,
    reason = "resolved graph indices and topological in-degrees are validated by graph construction"
)]

use std::collections::{HashMap, HashSet, VecDeque};

use crate::engine::{RegisteredTask, TaskAssessment, TaskId};

/// Reason a task dependency graph failed validation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    /// Two or more tasks share the same [`TaskId`], so dependencies cannot be
    /// resolved unambiguously.
    #[error("duplicate task identifier {} used by '{first}' and '{second}'", .id.record_key())]
    DuplicateId {
        /// Colliding scheduler identity.
        id: TaskId,
        /// First task using the identity.
        first: String,
        /// Second task using the identity.
        second: String,
    },
    /// The dependency graph contains at least one cycle.
    #[error("dependency cycle: {}", .path.join(" -> "))]
    Cycle {
        /// Closed task-name path, including the first node again at the end.
        path: Vec<String>,
    },
}

/// Validate a task dependency graph.
///
/// # Errors
///
/// Returns [`GraphError::DuplicateId`] if two tasks share a task ID,
/// or [`GraphError::Cycle`] if the graph contains a cycle.
pub fn validate(tasks: &[&RegisteredTask]) -> Result<(), GraphError> {
    ResolvedTaskGraph::resolve(tasks).map(|_| ())
}

/// Return the ordering-only dependencies of `task` that have not been waived
/// by `assessment`. Blocking dependencies are never waived.
pub(crate) fn active_ordering_dependencies<'a>(
    task: &'a RegisteredTask,
    assessment: Option<&'a TaskAssessment>,
) -> impl Iterator<Item = &'a TaskId> + 'a {
    task.ordering_dependencies()
        .iter()
        .filter(move |id| !assessment.is_some_and(|state| state.ordering_satisfied(id)))
}

/// Dependency graph resolved against one filtered task slice.
///
/// Missing dependencies are intentionally ignored: command filters can remove a
/// dependency from the active task list, and the remaining tasks should be
/// scheduled relative to the tasks that are still present.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedTaskGraph {
    ids: Vec<TaskId>,
    id_to_idx: HashMap<TaskId, usize>,
    // Blocking edges precede ordering-only edges in each dependency list.
    blocking_count: Vec<usize>,
    dependencies: Vec<Vec<usize>>,
    dependents: Vec<Vec<usize>>,
    execution_order: Vec<usize>,
}

impl ResolvedTaskGraph {
    /// Build and validate the graph for `tasks`.
    ///
    /// # Errors
    ///
    /// Returns [`GraphError::DuplicateId`] if two tasks share a [`TaskId`], or
    /// [`GraphError::Cycle`] if the graph contains at least one dependency cycle.
    pub(crate) fn resolve(tasks: &[&RegisteredTask]) -> Result<Self, GraphError> {
        Self::resolve_assessed(tasks, &HashMap::new())
    }

    /// Resolve execution edges from immutable phase assessments. Static graph
    /// discovery and selection continue to include every declared dependency.
    pub(crate) fn resolve_assessed(
        tasks: &[&RegisteredTask],
        assessments: &HashMap<TaskId, TaskAssessment>,
    ) -> Result<Self, GraphError> {
        let mut id_to_idx: HashMap<TaskId, usize> = HashMap::new();
        let mut ids = Vec::with_capacity(tasks.len());
        for (idx, task) in tasks.iter().enumerate() {
            let id = task.task_id();
            if let Some(&first_idx) = id_to_idx.get(&id) {
                return Err(GraphError::DuplicateId {
                    id,
                    first: tasks[first_idx].name().to_string(),
                    second: task.name().to_string(),
                });
            }
            id_to_idx.insert(id.clone(), idx);
            ids.push(id);
        }

        let mut dependencies = Vec::with_capacity(tasks.len());
        let mut blocking_count = Vec::with_capacity(tasks.len());
        let mut dependents = vec![Vec::new(); tasks.len()];
        for (task_idx, task) in tasks.iter().enumerate() {
            let mut deps = Vec::new();
            extend_resolved_dependencies(&mut deps, task.dependencies(), &id_to_idx);
            blocking_count.push(deps.len());
            extend_resolved_dependencies(
                &mut deps,
                active_ordering_dependencies(task, assessments.get(&ids[task_idx])),
                &id_to_idx,
            );
            for &dep_idx in &deps {
                dependents[dep_idx].push(task_idx);
            }
            dependencies.push(deps);
        }

        let execution_order = topological_order(&dependencies, &dependents, tasks)?;

        Ok(Self {
            ids,
            id_to_idx,
            blocking_count,
            dependencies,
            dependents,
            execution_order,
        })
    }

    /// Whether the active graph contains this scheduler identity.
    #[must_use]
    pub(crate) fn contains(&self, task_id: &TaskId) -> bool {
        self.id_to_idx.contains_key(task_id)
    }

    /// Whether this graph's indexed node table matches `tasks` in order and identity.
    #[must_use]
    pub(crate) fn matches_tasks(&self, tasks: &[&RegisteredTask]) -> bool {
        self.ids.len() == tasks.len()
            && self
                .ids
                .iter()
                .zip(tasks)
                .all(|(id, task)| *id == task.task_id())
    }

    /// Return a graph reflecting any ordering edges waived by `assessments`.
    ///
    /// When `self` already matches `tasks` and no active ordering-only edge is
    /// waived, reuses it without cloning or re-sorting.
    ///
    /// # Errors
    ///
    /// Returns [`GraphError`] if rebuilding the assessed graph detects a
    /// duplicate task identifier or dependency cycle.
    pub(crate) fn apply_waivers(
        self,
        tasks: &[&RegisteredTask],
        assessments: &HashMap<TaskId, TaskAssessment>,
    ) -> Result<Self, GraphError> {
        let waived = |(idx, id): (usize, &TaskId)| {
            let ordering = &self.dependencies[idx][self.blocking_count[idx]..];
            assessments.get(id).is_some_and(|state| {
                ordering
                    .iter()
                    .any(|&dep| state.ordering_satisfied(&self.ids[dep]))
            })
        };
        if !self.matches_tasks(tasks) || self.ids.iter().enumerate().any(waived) {
            return Self::resolve_assessed(tasks, assessments);
        }
        Ok(self)
    }

    /// Add every reachable blocking and ordering dependency of the selected tasks.
    pub(crate) fn extend_dependency_closure(&self, selected: &mut HashSet<TaskId>) {
        let mut pending = selected
            .iter()
            .filter_map(|task_id| self.id_to_idx.get(task_id).copied())
            .collect::<Vec<_>>();

        while let Some(task_idx) = pending.pop() {
            for &dependency_idx in self.dependencies(task_idx) {
                let dependency_id = &self.ids[dependency_idx];
                if selected.insert(dependency_id.clone()) {
                    pending.push(dependency_idx);
                }
            }
        }
    }

    /// Task indices this task depends on.
    #[must_use]
    pub(crate) fn dependencies(&self, task_idx: usize) -> &[usize] {
        &self.dependencies[task_idx]
    }

    /// Task indices that depend on this task.
    #[must_use]
    pub(crate) fn dependents(&self, task_idx: usize) -> &[usize] {
        &self.dependents[task_idx]
    }

    /// Whether failure of `dependency_idx` blocks `task_idx`.
    #[must_use]
    pub(crate) fn blocks_on_failure(&self, task_idx: usize, dependency_idx: usize) -> bool {
        self.dependencies[task_idx][..self.blocking_count[task_idx]].contains(&dependency_idx)
    }

    /// Return task indices in dependency-safe execution order.
    pub(crate) fn execution_order(&self) -> impl Iterator<Item = usize> + '_ {
        self.execution_order.iter().copied()
    }
}

fn extend_resolved_dependencies<'a>(
    resolved: &mut Vec<usize>,
    dependencies: impl IntoIterator<Item = &'a TaskId>,
    id_to_idx: &HashMap<TaskId, usize>,
) {
    for dependency in dependencies {
        if let Some(&dependency_idx) = id_to_idx.get(dependency)
            && !resolved.contains(&dependency_idx)
        {
            resolved.push(dependency_idx);
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "positive in-degree implies a remaining dependency"
)]
fn topological_order(
    dependencies: &[Vec<usize>],
    dependents: &[Vec<usize>],
    tasks: &[&RegisteredTask],
) -> Result<Vec<usize>, GraphError> {
    let mut in_degree: Vec<usize> = dependencies.iter().map(Vec::len).collect();
    let mut queue: VecDeque<usize> = in_degree
        .iter()
        .enumerate()
        .filter_map(|(idx, &degree)| (degree == 0).then_some(idx))
        .collect();
    let mut order = Vec::with_capacity(dependencies.len());

    while let Some(idx) = queue.pop_front() {
        order.push(idx);
        for &dependent_idx in &dependents[idx] {
            let count = &mut in_degree[dependent_idx];
            *count -= 1;
            if *count == 0 {
                queue.push_back(dependent_idx);
            }
        }
    }

    let Some(mut node) = in_degree.iter().position(|&degree| degree != 0) else {
        return Ok(order);
    };
    // Every unscheduled node still depends on another unscheduled node.
    // Follow those edges until a node repeats, discarding any lead-in.
    let mut positions = vec![None; tasks.len()];
    let mut path = Vec::new();
    let start = loop {
        if let Some(start) = positions[node].replace(path.len()) {
            break start;
        }
        path.push(node);
        node = *dependencies[node]
            .iter()
            .find(|&&dep| in_degree[dep] != 0)
            .expect("unscheduled task must have an unscheduled dependency");
    };
    path.push(node);
    Err(GraphError::Cycle {
        path: path[start..]
            .iter()
            .map(|&idx| tasks[idx].name().to_owned())
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::engine::{Context, Task, TaskId, TaskMeta, TaskResult};

    use anyhow::Result;

    crate::test_helpers::test_task! {
        TaskA { name: "a", }
        TaskB { name: "b", }
        TaskC { name: "c", }
        TaskD { name: "d", }
    }

    #[test]
    fn selection_and_execution_respect_every_four_task_dag() {
        // Every subset of the six forward edges, including chains, diamonds,
        // disconnected tasks and redundant paths. Register in reverse order.
        let edges = [(1, 0), (2, 0), (2, 1), (3, 0), (3, 1), (3, 2)];
        for mask in 0..(1 << edges.len()) {
            let mut tasks = Vec::<RegisteredTask>::new();
            let mut closures = Vec::<HashSet<TaskId>>::new();
            for (node, mut task) in [
                RegisteredTask::new(TaskA),
                RegisteredTask::new(TaskB),
                RegisteredTask::new(TaskC),
                RegisteredTask::new(TaskD),
            ]
            .into_iter()
            .enumerate()
            {
                let mut closure = HashSet::from([task.task_id()]);
                for (bit, &(child, parent)) in edges.iter().enumerate() {
                    if child == node && mask & (1 << bit) != 0 {
                        closure.extend(closures[parent].iter().cloned());
                        let id = tasks[parent].task_id();
                        task = if bit % 2 == 0 {
                            task.requires_ids([id])
                        } else {
                            task.after_ids([id])
                        };
                    }
                }
                tasks.push(task);
                closures.push(closure);
            }
            let refs: Vec<_> = tasks.iter().rev().collect();
            let graph = ResolvedTaskGraph::resolve(&refs).unwrap();
            let mut finished = HashSet::new();
            for idx in graph.execution_order() {
                let id = refs[idx].task_id();
                let mut selected = HashSet::from([id.clone()]);
                graph.extend_dependency_closure(&mut selected);
                assert_eq!(selected, closures[refs.len() - 1 - idx], "edges {mask:06b}");
                assert!(finished.insert(id));
                assert!(selected.is_subset(&finished), "edges {mask:06b}");
            }
            assert_eq!(finished.len(), tasks.len());
        }
    }

    #[test]
    fn cycle_detected() {
        // Neither the completed prerequisite nor the blocked consumer is cyclic.
        let tasks = [
            RegisteredTask::new(TaskD).requires::<TaskB>(),
            RegisteredTask::new(TaskA),
            RegisteredTask::new(TaskB)
                .requires::<TaskA>()
                .after::<TaskC>(),
            RegisteredTask::new(TaskC).requires::<TaskB>(),
        ];
        let refs: Vec<&RegisteredTask> = tasks.iter().collect();
        assert!(matches!(
            validate(&refs),
            Err(GraphError::Cycle { ref path })
                if path == &["b", "c", "b"] || path == &["c", "b", "c"]
        ));
    }

    #[test]
    fn missing_dep_not_a_cycle() {
        let tasks = [
            RegisteredTask::new(TaskB).requires::<TaskC>(),
            RegisteredTask::new(TaskA),
        ];
        let refs: Vec<&RegisteredTask> = tasks.iter().collect();
        assert_eq!(validate(&refs), Ok(()));
    }

    crate::test_helpers::test_task! {
        DuplicateIdA { name: "duplicate-a", }
    }

    struct DuplicateIdB;
    impl Task for DuplicateIdB {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("duplicate-b")
        }
        fn task_id(&self) -> TaskId {
            // Deliberately returns DuplicateIdA's TypeId to simulate a collision.
            TaskId::of::<DuplicateIdA>()
        }
        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            Ok(TaskResult::Ok)
        }
    }

    #[test]
    fn duplicate_task_ids_are_treated_as_invalid() {
        let tasks = [
            RegisteredTask::new(DuplicateIdA),
            RegisteredTask::new(DuplicateIdB).requires::<DuplicateIdA>(),
        ];
        let refs: Vec<&RegisteredTask> = tasks.iter().collect();
        assert!(matches!(
            validate(&refs),
            Err(GraphError::DuplicateId {
                ref first,
                ref second,
                ..
            }) if first == "duplicate-a" && second == "duplicate-b"
        ));
    }

    #[test]
    fn assessed_graph_waives_only_selected_ordering_edges() {
        let a = RegisteredTask::new(TaskA);
        let b = RegisteredTask::new(TaskB);
        let task = RegisteredTask::new(TaskC)
            .requires::<TaskA>()
            .after::<TaskA>()
            .after::<TaskB>();
        let tasks: &[&RegisteredTask] = &[&a, &b, &task];
        let static_graph = ResolvedTaskGraph::resolve(tasks).unwrap();
        assert_eq!(static_graph.dependencies(2), &[0, 1]);
        let assessments = HashMap::from([(
            task.task_id(),
            TaskAssessment::applicable().with_satisfied_ordering(&[a.task_id(), b.task_id()]),
        )]);
        let graph = ResolvedTaskGraph::resolve_assessed(tasks, &assessments).unwrap();
        assert_eq!(graph.dependencies(2), &[0]);
        assert!(graph.blocks_on_failure(2, 0));
        // Selection still follows the full static graph.
        let mut selected = HashSet::from([task.task_id()]);
        static_graph.extend_dependency_closure(&mut selected);
        assert!(selected.contains(&b.task_id()));
    }
}
