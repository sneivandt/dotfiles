//! Focused unit tests for [`PlannedState`], [`PlannedResource`],
//! [`apply_discovered`], [`process_planned_resources`],
//! [`process_planned_resources_with_cache`], and [`run_planned_resource_task`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use crate::engine::mode::ProcessOpts;
use crate::engine::resource::ResourceError;
use crate::engine::{
    AccessClaim, BatchCompletion, BatchReport, CancellationToken, PlannedResource, PlannedState,
    Resource, ResourceChange, ResourceResult, ResourceState, TaskResult, apply_discovered,
    process_planned_resources, process_planned_resources_with_cache, run_planned_resource_task,
};
use crate::infra::exec::{ExecError, ExecResult};
use crate::infra::logging::{LogEvent, MsgKind, Output, TaskEntry, TaskRecorder};
use crate::test_helpers::make_linux_context;

use super::{bail_opts, default_opts, test_context};

/// Deliberately non-`Clone` plan payload to prove the engine moves/borrows plans
/// without cloning across discovery, warning, preview, and apply.
#[derive(Debug, PartialEq, Eq)]
struct NonClonePlan {
    id: u64,
    summary: &'static str,
}

#[derive(Debug)]
struct DebugRecordingOutput {
    events: Arc<Mutex<Vec<String>>>,
}

impl Output for DebugRecordingOutput {
    fn debug_enabled(&self) -> bool {
        true
    }

    fn action(&self, verb: &str, subject: &str, planned: bool, message: &str) {
        self.events.lock().unwrap().push(format!(
            "action: {verb} {subject}, planned={planned}: {message}"
        ));
    }

    fn emit(&self, kind: MsgKind, msg: Cow<'_, str>) {
        if kind == MsgKind::Warn {
            self.events.lock().unwrap().push(format!("warn: {msg}"));
        } else if kind == MsgKind::Debug {
            self.events.lock().unwrap().push(format!("debug: {msg}"));
        }
    }

    fn run_event(&self, _event: LogEvent, _msg: &str) {}
}

impl TaskRecorder for DebugRecordingOutput {
    fn record_task(&self, _task: TaskEntry) {}
}

#[derive(Default)]
struct ProbeCounters {
    discover_calls: AtomicUsize,
    preview_calls: AtomicUsize,
    warning_calls: AtomicUsize,
    apply_calls: AtomicUsize,
    previewed_ids: Mutex<Vec<u64>>,
    warned_ids: Mutex<Vec<u64>>,
    applied_ids: Mutex<Vec<u64>>,
}

type VisitLog = Arc<Mutex<Vec<(usize, &'static str, u64)>>>;

struct PlannedProbe {
    name: &'static str,
    state: Mutex<Option<ResourceResult<PlannedState<NonClonePlan>>>>,
    warning: Option<&'static str>,
    warning_fails: bool,
    apply_error: Option<ResourceError>,
    claims: Vec<AccessClaim>,
    counters: Arc<ProbeCounters>,
}

impl PlannedProbe {
    fn with_state(
        name: &'static str,
        state: PlannedState<NonClonePlan>,
        counters: Arc<ProbeCounters>,
    ) -> Self {
        Self {
            name,
            state: Mutex::new(Some(Ok(state))),
            warning: None,
            warning_fails: false,
            apply_error: None,
            claims: Vec::new(),
            counters,
        }
    }

    fn with_discover_error(
        name: &'static str,
        err: ResourceError,
        counters: Arc<ProbeCounters>,
    ) -> Self {
        Self {
            name,
            state: Mutex::new(Some(Err(err))),
            warning: None,
            warning_fails: false,
            apply_error: None,
            claims: Vec::new(),
            counters,
        }
    }

    const fn with_warning(mut self, warning: &'static str) -> Self {
        self.warning = Some(warning);
        self
    }

    const fn with_warning_failure(mut self) -> Self {
        self.warning_fails = true;
        self
    }

    fn with_apply_error(mut self, err: ResourceError) -> Self {
        self.apply_error = Some(err);
        self
    }
}

impl Resource for PlannedProbe {
    fn access_claims(&self) -> Vec<AccessClaim> {
        self.claims.clone()
    }

    fn description(&self) -> String {
        self.name.to_string()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        apply_discovered(self)
    }
}

impl PlannedResource for PlannedProbe {
    type Plan = NonClonePlan;

    fn discover(&self) -> ResourceResult<PlannedState<NonClonePlan>> {
        self.counters.discover_calls.fetch_add(1, Ordering::SeqCst);
        self.state
            .lock()
            .unwrap()
            .take()
            .expect("discover() must not be called more than once per PlannedProbe")
    }

    fn pre_apply_warning_plan(&self, plan: &NonClonePlan) -> ResourceResult<Option<String>> {
        self.counters.warning_calls.fetch_add(1, Ordering::SeqCst);
        self.counters.warned_ids.lock().unwrap().push(plan.id);
        if self.warning_fails {
            return Err(ResourceError::permission_denied("warning probe failed"));
        }
        Ok(self.warning.map(|msg| format!("{msg} (#{})", plan.id)))
    }

    fn dry_run_preview_plan(&self, plan: &NonClonePlan) -> Option<Vec<String>> {
        self.counters.preview_calls.fetch_add(1, Ordering::SeqCst);
        self.counters.previewed_ids.lock().unwrap().push(plan.id);
        Some(vec![format!("plan #{}: {}", plan.id, plan.summary)])
    }

    fn apply_plan(&self, plan: NonClonePlan) -> ResourceResult<ResourceChange> {
        self.counters.apply_calls.fetch_add(1, Ordering::SeqCst);
        self.counters.applied_ids.lock().unwrap().push(plan.id);
        if let Some(err) = &self.apply_error {
            return Err(anyhow::anyhow!("{err}").into());
        }
        Ok(ResourceChange::Applied)
    }
}

#[test]
fn planned_resource_discovers_once_in_dry_run_and_previews_exact_plan() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let output = Arc::new(DebugRecordingOutput {
        events: Arc::clone(&events),
    });
    let ctx = make_linux_context(PathBuf::from("/fixture"), None)
        .with_log(output)
        .with_dry_run(true);

    let counters_missing = Arc::new(ProbeCounters::default());
    let counters_incorrect = Arc::new(ProbeCounters::default());
    let resources = vec![
        PlannedProbe::with_state(
            "create target",
            PlannedState::Missing(NonClonePlan {
                id: 101,
                summary: "create file",
            }),
            Arc::clone(&counters_missing),
        )
        .with_warning("should not warn during dry-run"),
        PlannedProbe::with_state(
            "update target",
            PlannedState::Incorrect {
                current: "stale".to_string(),
                plan: NonClonePlan {
                    id: 202,
                    summary: "rewrite file",
                },
            },
            Arc::clone(&counters_incorrect),
        )
        .with_warning("should not warn during dry-run"),
    ];

    let result = process_planned_resources(&ctx, resources, &bail_opts()).unwrap();
    let TaskResult::Batch(stats) = result else {
        panic!("expected batch result, got {result:?}");
    };
    assert_eq!(stats.changed_count(), 2);
    assert_eq!(stats.failed_count(), 0);

    for (counters, expected_id) in [(counters_missing, 101), (counters_incorrect, 202)] {
        assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counters.preview_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counters.warning_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counters.apply_calls.load(Ordering::SeqCst), 0);
        assert_eq!(*counters.previewed_ids.lock().unwrap(), vec![expected_id]);
    }

    let logged = events.lock().unwrap();
    assert!(
        logged
            .iter()
            .any(|line| line == "debug: plan #101: create file")
    );
    assert!(
        logged
            .iter()
            .any(|line| line == "debug: plan #202: rewrite file")
    );
    assert!(!logged.iter().any(|line| line.starts_with("warn:")));
}

#[test]
fn planned_resource_discovers_once_in_apply_and_forwards_exact_plan() {
    for parallel in [false, true] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let output = Arc::new(DebugRecordingOutput {
            events: Arc::clone(&events),
        });
        let ctx = make_linux_context(PathBuf::from("/fixture"), None)
            .with_log(output)
            .with_parallel(parallel);

        let c1 = Arc::new(ProbeCounters::default());
        let c2 = Arc::new(ProbeCounters::default());
        let resources = vec![
            PlannedProbe::with_state(
                "create target",
                PlannedState::Missing(NonClonePlan {
                    id: 11,
                    summary: "create",
                }),
                Arc::clone(&c1),
            )
            .with_warning("creating"),
            PlannedProbe::with_state(
                "update target",
                PlannedState::Incorrect {
                    current: "old".to_string(),
                    plan: NonClonePlan {
                        id: 22,
                        summary: "update",
                    },
                },
                Arc::clone(&c2),
            )
            .with_warning("updating"),
        ];

        let result = process_planned_resources(&ctx, resources, &bail_opts()).unwrap();
        let TaskResult::Batch(stats) = result else {
            panic!("expected batch result, got {result:?}");
        };
        assert_eq!(stats.changed_count(), 2);

        for (counters, expected_id) in [(c1, 11), (c2, 22)] {
            assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
            assert_eq!(counters.preview_calls.load(Ordering::SeqCst), 0);
            assert_eq!(counters.warning_calls.load(Ordering::SeqCst), 1);
            assert_eq!(counters.apply_calls.load(Ordering::SeqCst), 1);
            assert_eq!(*counters.warned_ids.lock().unwrap(), vec![expected_id]);
            assert_eq!(*counters.applied_ids.lock().unwrap(), vec![expected_id]);
        }

        let logged = events.lock().unwrap();
        assert!(logged.iter().any(|line| line == "warn: creating (#11)"));
        assert!(logged.iter().any(|line| line == "warn: updating (#22)"));
    }
}

#[test]
fn planned_warning_error_blocks_apply_without_rediscovering() {
    let (ctx, _log) = test_context(PathBuf::from("/fixture"), None);
    let counters = Arc::new(ProbeCounters::default());
    let probe = PlannedProbe::with_state(
        "guarded target",
        PlannedState::Missing(NonClonePlan {
            id: 77,
            summary: "guarded",
        }),
        Arc::clone(&counters),
    )
    .with_warning_failure();

    let err = process_planned_resources(&ctx, vec![probe], &bail_opts()).unwrap_err();
    let report = err.downcast_ref::<BatchReport>().unwrap();
    assert_eq!(report.completion(), BatchCompletion::Failed);
    assert_eq!(report.stats().failed_count(), 1);
    assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
    assert_eq!(counters.warning_calls.load(Ordering::SeqCst), 1);
    assert_eq!(counters.apply_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn non_mutating_planned_states_never_invoke_preview_warning_or_apply() {
    let make_cases = || {
        vec![
            (
                "correct",
                PlannedState::Correct,
                default_opts(),
                (0, 1, 0, 0),
            ),
            (
                "invalid",
                PlannedState::Invalid {
                    reason: "target is directory".to_string(),
                },
                default_opts(),
                (0, 0, 0, 1),
            ),
            (
                "unknown",
                PlannedState::Unknown {
                    reason: "probe unavailable".to_string(),
                },
                default_opts(),
                (0, 0, 0, 1),
            ),
            (
                "mode skip missing",
                PlannedState::Missing(NonClonePlan {
                    id: 1,
                    summary: "skip",
                }),
                ProcessOpts::fix_existing("install"),
                (0, 0, 1, 0),
            ),
            (
                "mode skip incorrect",
                PlannedState::Incorrect {
                    current: "old".to_string(),
                    plan: NonClonePlan {
                        id: 2,
                        summary: "skip",
                    },
                },
                ProcessOpts::install_missing("install"),
                (0, 0, 1, 0),
            ),
        ]
    };

    for dry_run in [false, true] {
        for (label, state, opts, expected) in make_cases() {
            let output = Arc::new(DebugRecordingOutput {
                events: Arc::new(Mutex::new(Vec::new())),
            });
            let ctx = make_linux_context(PathBuf::from("/fixture"), None)
                .with_log(output)
                .with_dry_run(dry_run);
            let counters = Arc::new(ProbeCounters::default());
            let probe = PlannedProbe::with_state(label, state, Arc::clone(&counters))
                .with_warning("never emitted");

            let result = process_planned_resources(&ctx, vec![probe], &opts).unwrap();
            let TaskResult::Batch(stats) = result else {
                panic!("{label} (dry_run={dry_run}): expected batch, got {result:?}");
            };
            assert_eq!(
                (
                    stats.changed_count(),
                    stats.already_ok_count(),
                    stats.skipped_count(),
                    stats.failed_count(),
                ),
                expected,
                "{label} (dry_run={dry_run})"
            );
            assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
            assert_eq!(counters.preview_calls.load(Ordering::SeqCst), 0);
            assert_eq!(counters.warning_calls.load(Ordering::SeqCst), 0);
            assert_eq!(counters.apply_calls.load(Ordering::SeqCst), 0);
        }
    }
}

#[test]
fn non_mutating_planned_states_in_strict_mode() {
    for (label, state, expected) in [
        ("strict correct", PlannedState::Correct, (0, 1, 0, 0)),
        (
            "strict invalid",
            PlannedState::Invalid {
                reason: "bad".to_string(),
            },
            (0, 0, 0, 1),
        ),
        (
            "strict unknown",
            PlannedState::Unknown {
                reason: "unclear".to_string(),
            },
            (0, 0, 0, 1),
        ),
    ] {
        let (ctx, _log) = test_context(PathBuf::from("/fixture"), None);
        let counters = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(label, state, Arc::clone(&counters));
        let TaskResult::Batch(stats) =
            process_planned_resources(&ctx, vec![probe], &bail_opts()).unwrap()
        else {
            panic!("{label}: expected batch");
        };
        assert_eq!(
            (
                stats.changed_count(),
                stats.already_ok_count(),
                stats.skipped_count(),
                stats.failed_count(),
            ),
            expected,
            "{label}"
        );
        assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counters.preview_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counters.warning_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counters.apply_calls.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn planned_apply_errors_honor_strict_and_lenient_modes() {
    // Strict mode bails on apply_plan failure and omits remaining items; lenient continues.
    {
        let (ctx, _log) = test_context(PathBuf::from("/fixture"), None);
        let c1 = Arc::new(ProbeCounters::default());
        let c2 = Arc::new(ProbeCounters::default());
        let resources = vec![
            PlannedProbe::with_state(
                "fails",
                PlannedState::Missing(NonClonePlan {
                    id: 1,
                    summary: "fail",
                }),
                Arc::clone(&c1),
            )
            .with_apply_error(ResourceError::command_failed("write", "boom")),
            PlannedProbe::with_state(
                "after-fail",
                PlannedState::Missing(NonClonePlan {
                    id: 2,
                    summary: "omitted",
                }),
                Arc::clone(&c2),
            ),
        ];
        let err =
            process_planned_resources(&ctx, resources, &bail_opts().sequential()).unwrap_err();
        let report = err.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(report.completion(), BatchCompletion::Failed);
        assert_eq!(report.stats().failed_count(), 1);
        assert_eq!(report.not_attempted_count(), 1);
        assert_eq!(c2.discover_calls.load(Ordering::SeqCst), 0);
    }

    {
        let (ctx, _log) = test_context(PathBuf::from("/fixture"), None);
        let c1 = Arc::new(ProbeCounters::default());
        let c2 = Arc::new(ProbeCounters::default());
        let resources = vec![
            PlannedProbe::with_state(
                "fails",
                PlannedState::Missing(NonClonePlan {
                    id: 1,
                    summary: "fail",
                }),
                Arc::clone(&c1),
            )
            .with_apply_error(ResourceError::command_failed("write", "boom")),
            PlannedProbe::with_state(
                "after-fail",
                PlannedState::Missing(NonClonePlan {
                    id: 2,
                    summary: "runs",
                }),
                Arc::clone(&c2),
            ),
        ];
        let TaskResult::Batch(stats) =
            process_planned_resources(&ctx, resources, &default_opts().sequential()).unwrap()
        else {
            panic!("expected lenient batch");
        };
        assert_eq!(stats.failed_count(), 1);
        assert_eq!(stats.changed_count(), 1);
        assert_eq!(c2.apply_calls.load(Ordering::SeqCst), 1);
    }
}

struct CachedPlannedProbe {
    id: usize,
    key: &'static str,
    claim_key: &'static str,
    active: Arc<AtomicUsize>,
    visited: VisitLog,
    cancel_on_apply: Option<CancellationToken>,
    return_cancelled_err: bool,
}

impl Resource for CachedPlannedProbe {
    fn access_claims(&self) -> Vec<AccessClaim> {
        vec![AccessClaim::exclusive("planned-fixture", self.claim_key)]
    }

    fn description(&self) -> String {
        format!("cached planned {}", self.key)
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        panic!("cached planned pipeline must invoke apply_plan directly")
    }
}

impl PlannedResource for CachedPlannedProbe {
    type Plan = NonClonePlan;

    fn discover(&self) -> ResourceResult<PlannedState<NonClonePlan>> {
        panic!("process_planned_resources_with_cache must not call intrinsic discover")
    }

    fn apply_plan(&self, plan: NonClonePlan) -> ResourceResult<ResourceChange> {
        assert_eq!(
            self.active.fetch_sub(1, Ordering::SeqCst),
            1,
            "claim must remain held exclusively from cached discovery through apply_plan"
        );
        self.visited
            .lock()
            .unwrap()
            .push((self.id, "apply", plan.id));
        if let Some(token) = &self.cancel_on_apply {
            token.cancel();
        }
        if self.return_cancelled_err {
            return Err(ExecError::Cancelled {
                command: "planned-op".to_string(),
                result: ExecResult::failure("", "", None),
            }
            .into());
        }
        Ok(ResourceChange::Applied)
    }
}

#[test]
fn cached_planned_resources_forward_plans_and_enforce_claim_order() {
    let cache: HashMap<&'static str, u64> = HashMap::from([("a", 501), ("b", 502), ("c", 503)]);

    // Sequential mode preserves exact input order across conflicting claims and
    // holds claims continuously across cached discovery and apply_plan.
    for (parallel, sequential) in [(false, false), (false, true), (true, true)] {
        let ctx = make_linux_context(PathBuf::from("/fixture"), None).with_parallel(parallel);
        let active = Arc::new(AtomicUsize::new(0));
        let visited = Arc::new(Mutex::new(Vec::new()));
        let resources = [("a", "shared"), ("b", "shared"), ("c", "other")]
            .into_iter()
            .enumerate()
            .map(|(id, (key, claim_key))| CachedPlannedProbe {
                id,
                key,
                claim_key,
                active: Arc::clone(&active),
                visited: Arc::clone(&visited),
                cancel_on_apply: None,
                return_cancelled_err: false,
            });
        let mut opts = ProcessOpts::strict("configure");
        opts.sequential = sequential;

        let result = process_planned_resources_with_cache(
            &ctx,
            resources,
            &cache,
            |resource, map| {
                assert_eq!(
                    resource.active.fetch_add(1, Ordering::SeqCst),
                    0,
                    "discovery must not overlap a conflicting lifecycle"
                );
                let plan_id = *map.get(resource.key).unwrap();
                resource
                    .visited
                    .lock()
                    .unwrap()
                    .push((resource.id, "discover", plan_id));
                Ok(PlannedState::Missing(NonClonePlan {
                    id: plan_id,
                    summary: resource.key,
                }))
            },
            &opts,
        )
        .unwrap();

        let TaskResult::Batch(stats) = result else {
            panic!("expected batch result, got {result:?}");
        };
        assert_eq!(stats.changed_count(), 3);
        assert_eq!(active.load(Ordering::SeqCst), 0);
        assert_eq!(
            *visited.lock().unwrap(),
            vec![
                (0, "discover", 501),
                (0, "apply", 501),
                (1, "discover", 502),
                (1, "apply", 502),
                (2, "discover", 503),
                (2, "apply", 503),
            ]
        );
    }

    // Parallel conflicting claims never overlap between discovery and apply_plan.
    let ctx = make_linux_context(PathBuf::from("/fixture"), None).with_parallel(true);
    let active = Arc::new(AtomicUsize::new(0));
    let visited = Arc::new(Mutex::new(Vec::new()));
    let resources = (0..16).map(|id| CachedPlannedProbe {
        id,
        key: "a",
        claim_key: "shared",
        active: Arc::clone(&active),
        visited: Arc::clone(&visited),
        cancel_on_apply: None,
        return_cancelled_err: false,
    });
    let result = process_planned_resources_with_cache(
        &ctx,
        resources,
        &cache,
        |resource, map| {
            assert_eq!(resource.active.fetch_add(1, Ordering::SeqCst), 0);
            Ok(PlannedState::Missing(NonClonePlan {
                id: *map.get(resource.key).unwrap(),
                summary: "shared",
            }))
        },
        &ProcessOpts::strict("configure"),
    )
    .unwrap();
    assert!(matches!(result, TaskResult::Batch(stats) if stats.changed_count() == 16));
    assert_eq!(active.load(Ordering::SeqCst), 0);
}

#[test]
fn cached_planned_resources_stop_when_pre_cancelled() {
    let cache: HashMap<&'static str, u64> = HashMap::from([("first", 1), ("second", 2)]);
    let token = CancellationToken::new();
    token.cancel();
    let ctx = make_linux_context(PathBuf::from("/fixture"), None).with_cancellation(token);
    let active = Arc::new(AtomicUsize::new(0));
    let visited = Arc::new(Mutex::new(Vec::new()));
    let resources = ["first", "second"]
        .into_iter()
        .enumerate()
        .map(|(id, key)| CachedPlannedProbe {
            id,
            key,
            claim_key: "k",
            active: Arc::clone(&active),
            visited: Arc::clone(&visited),
            cancel_on_apply: None,
            return_cancelled_err: false,
        });
    let err = process_planned_resources_with_cache(
        &ctx,
        resources,
        &cache,
        |_, _| panic!("pre-cancelled batch must not run discovery"),
        &ProcessOpts::strict("configure").sequential(),
    )
    .unwrap_err();
    let report = err.downcast_ref::<BatchReport>().unwrap();
    assert_eq!(report.completion(), BatchCompletion::Interrupted);
    assert_eq!(report.not_attempted_count(), 2);
    assert!(visited.lock().unwrap().is_empty());
}

#[test]
fn cached_planned_resources_propagate_mid_batch_and_exec_cancellation() {
    let cache: HashMap<&'static str, u64> = HashMap::from([("first", 1), ("second", 2)]);

    {
        let token = CancellationToken::new();
        let ctx =
            make_linux_context(PathBuf::from("/fixture"), None).with_cancellation(token.clone());
        let active = Arc::new(AtomicUsize::new(0));
        let visited = Arc::new(Mutex::new(Vec::new()));
        let resources = vec![
            CachedPlannedProbe {
                id: 0,
                key: "first",
                claim_key: "k",
                active: Arc::clone(&active),
                visited: Arc::clone(&visited),
                cancel_on_apply: Some(token),
                return_cancelled_err: false,
            },
            CachedPlannedProbe {
                id: 1,
                key: "second",
                claim_key: "k",
                active: Arc::clone(&active),
                visited: Arc::clone(&visited),
                cancel_on_apply: None,
                return_cancelled_err: false,
            },
        ];
        let err = process_planned_resources_with_cache(
            &ctx,
            resources,
            &cache,
            |resource, map| {
                assert_eq!(resource.active.fetch_add(1, Ordering::SeqCst), 0);
                Ok(PlannedState::Missing(NonClonePlan {
                    id: *map.get(resource.key).unwrap(),
                    summary: resource.key,
                }))
            },
            &ProcessOpts::strict("configure").sequential(),
        )
        .unwrap_err();
        let report = err.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(report.completion(), BatchCompletion::Interrupted);
        assert_eq!(report.stats().changed_count(), 1);
        assert_eq!(report.not_attempted_count(), 1);
        assert_eq!(*visited.lock().unwrap(), vec![(0, "apply", 1)]);
    }

    {
        let ctx = make_linux_context(PathBuf::from("/fixture"), None);
        let active = Arc::new(AtomicUsize::new(0));
        let visited = Arc::new(Mutex::new(Vec::new()));
        let resources = vec![
            CachedPlannedProbe {
                id: 0,
                key: "first",
                claim_key: "k",
                active: Arc::clone(&active),
                visited: Arc::clone(&visited),
                cancel_on_apply: None,
                return_cancelled_err: true,
            },
            CachedPlannedProbe {
                id: 1,
                key: "second",
                claim_key: "k",
                active: Arc::clone(&active),
                visited: Arc::clone(&visited),
                cancel_on_apply: None,
                return_cancelled_err: false,
            },
        ];
        let err = process_planned_resources_with_cache(
            &ctx,
            resources,
            &cache,
            |resource, map| {
                assert_eq!(resource.active.fetch_add(1, Ordering::SeqCst), 0);
                Ok(PlannedState::Missing(NonClonePlan {
                    id: *map.get(resource.key).unwrap(),
                    summary: resource.key,
                }))
            },
            &ProcessOpts::strict("configure").sequential(),
        )
        .unwrap_err();
        let report = err.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(report.completion(), BatchCompletion::Interrupted);
        assert_eq!(report.stats().failed_count(), 0);
        assert_eq!(report.interrupted_count(), 1);
        assert_eq!(report.not_attempted_count(), 1);
    }
}

#[test]
fn planned_state_conversions_and_display_cover_all_five_variants() {
    let variants = [
        (ResourceState::Missing, PlannedState::Missing(()), "missing"),
        (ResourceState::Correct, PlannedState::Correct, "correct"),
        (
            ResourceState::Incorrect {
                current: "stale".to_string(),
            },
            PlannedState::Incorrect {
                current: "stale".to_string(),
                plan: (),
            },
            "incorrect (current: stale)",
        ),
        (
            ResourceState::Invalid {
                reason: "dir exists".to_string(),
            },
            PlannedState::Invalid {
                reason: "dir exists".to_string(),
            },
            "invalid (dir exists)",
        ),
        (
            ResourceState::Unknown {
                reason: "no tool".to_string(),
            },
            PlannedState::Unknown {
                reason: "no tool".to_string(),
            },
            "unknown (no tool)",
        ),
    ];

    for (resource_state, expected_planned, expected_display) in variants {
        let converted = PlannedState::from(resource_state.clone());
        assert_eq!(converted, expected_planned);
        assert_eq!(converted.to_string(), expected_display);
        assert_eq!(ResourceState::from(&converted), resource_state);
        assert_eq!(ResourceState::from(converted), resource_state);
    }
}

#[test]
fn apply_discovered_covers_all_five_variants_and_errors() {
    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(
            "missing",
            PlannedState::Missing(NonClonePlan {
                id: 1,
                summary: "create",
            }),
            Arc::clone(&c),
        );
        assert_eq!(apply_discovered(&probe).unwrap(), ResourceChange::Applied);
        assert_eq!(c.discover_calls.load(Ordering::SeqCst), 1);
        assert_eq!(*c.applied_ids.lock().unwrap(), vec![1]);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(
            "incorrect",
            PlannedState::Incorrect {
                current: "old".to_string(),
                plan: NonClonePlan {
                    id: 2,
                    summary: "update",
                },
            },
            Arc::clone(&c),
        );
        assert_eq!(apply_discovered(&probe).unwrap(), ResourceChange::Applied);
        assert_eq!(c.discover_calls.load(Ordering::SeqCst), 1);
        assert_eq!(*c.applied_ids.lock().unwrap(), vec![2]);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state("correct", PlannedState::Correct, Arc::clone(&c));
        assert_eq!(
            apply_discovered(&probe).unwrap(),
            ResourceChange::AlreadyCorrect
        );
        assert_eq!(c.discover_calls.load(Ordering::SeqCst), 1);
        assert_eq!(c.apply_calls.load(Ordering::SeqCst), 0);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(
            "invalid",
            PlannedState::Invalid {
                reason: "target is a directory".to_string(),
            },
            Arc::clone(&c),
        );
        let err = apply_discovered(&probe).unwrap_err();
        assert!(
            matches!(&err, ResourceError::ConflictingState { actual, .. } if actual == "target is a directory"),
            "unexpected error: {err:?}"
        );
        assert_eq!(c.apply_calls.load(Ordering::SeqCst), 0);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(
            "unknown",
            PlannedState::Unknown {
                reason: "probe unavailable".to_string(),
            },
            Arc::clone(&c),
        );
        let err = apply_discovered(&probe).unwrap_err();
        assert!(
            matches!(&err, ResourceError::ConflictingState { actual, .. } if actual.contains("probe unavailable")),
            "unexpected error: {err:?}"
        );
        assert_eq!(c.apply_calls.load(Ordering::SeqCst), 0);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_discover_error(
            "discover-fail",
            ResourceError::permission_denied("/etc/secret"),
            Arc::clone(&c),
        );
        assert!(matches!(
            apply_discovered(&probe),
            Err(ResourceError::PermissionDenied { .. })
        ));
        assert_eq!(c.apply_calls.load(Ordering::SeqCst), 0);
    }

    {
        let c = Arc::new(ProbeCounters::default());
        let probe = PlannedProbe::with_state(
            "apply-fail",
            PlannedState::Missing(NonClonePlan {
                id: 9,
                summary: "fail",
            }),
            Arc::clone(&c),
        )
        .with_apply_error(ResourceError::command_failed("write", "disk full"));
        assert!(apply_discovered(&probe).is_err());
        assert_eq!(c.apply_calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn run_planned_resource_task_handles_empty_and_non_empty_batches() {
    let (ctx, _log) = test_context(PathBuf::from("/fixture"), None);

    let empty = run_planned_resource_task(&ctx, Vec::<PlannedProbe>::new(), &bail_opts()).unwrap();
    assert!(
        matches!(&empty, TaskResult::NotApplicable(reason) if reason == "nothing configured"),
        "expected NotApplicable, got {empty:?}"
    );

    let counters = Arc::new(ProbeCounters::default());
    let resources = vec![PlannedProbe::with_state(
        "single",
        PlannedState::Missing(NonClonePlan {
            id: 42,
            summary: "run",
        }),
        Arc::clone(&counters),
    )];
    let result = run_planned_resource_task(&ctx, resources, &bail_opts()).unwrap();
    let TaskResult::Batch(stats) = result else {
        panic!("expected batch result, got {result:?}");
    };
    assert_eq!(stats.changed_count(), 1);
    assert_eq!(counters.discover_calls.load(Ordering::SeqCst), 1);
    assert_eq!(*counters.applied_ids.lock().unwrap(), vec![42]);
}
