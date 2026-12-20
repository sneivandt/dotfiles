use crate::engine::apply;
use crate::engine::mode::ProcessOpts;
use crate::engine::{Resource, ResourceChange, ResourceResult, ResourceState};
use crate::infra::logging::{MsgKind, Output, TaskEntry, TaskRecorder};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::{
    MockResource, TypedErrorResource, bail_opts, default_opts, dry_run_context, test_context,
};

#[derive(Debug)]
struct OrderedEventLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl Output for OrderedEventLog {
    fn action(&self, verb: &str, subject: &str, planned: bool, message: &str) {
        self.events.lock().unwrap().push(format!(
            "action: {verb} {subject}, planned={planned}: {message}"
        ));
    }

    fn emit(&self, kind: MsgKind, msg: std::borrow::Cow<'_, str>) {
        if kind == MsgKind::Warn {
            self.events.lock().unwrap().push(format!("warn: {msg}"));
        }
    }

    fn run_event(&self, event: crate::infra::logging::LogEvent, msg: &str) {
        if event == crate::infra::logging::LogEvent::ResourceResult {
            self.events.lock().unwrap().push(format!("result: {msg}"));
        }
    }
}

impl TaskRecorder for OrderedEventLog {
    fn record_task(&self, _task: TaskEntry) {}
}

#[derive(Debug)]
struct DestructiveResource {
    events: Arc<Mutex<Vec<String>>>,
    warning_error: bool,
}

impl Resource for DestructiveResource {
    fn description(&self) -> String {
        "destructive resource".to_string()
    }

    fn pre_apply_warning(&self) -> ResourceResult<Option<String>> {
        self.events.lock().unwrap().push("warning check".into());
        if self.warning_error {
            return Err(crate::engine::resource::ResourceError::permission_denied(
                "warning probe",
            ));
        }
        Ok(Some("existing data will be replaced".to_string()))
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        self.events.lock().unwrap().push("apply".to_string());
        Ok(ResourceChange::Applied)
    }
}

fn counts(stats: &crate::engine::TaskStats) -> (u32, u32, u32, u32) {
    (
        stats.changed_count(),
        stats.already_ok_count(),
        stats.skipped_count(),
        stats.failed_count(),
    )
}

#[test]
fn process_single_classifies_resource_states() {
    let cases = [
        (
            "correct",
            ResourceState::Correct,
            default_opts(),
            (0, 1, 0, 0),
        ),
        (
            "invalid",
            ResourceState::Invalid {
                reason: "test".to_string(),
            },
            default_opts(),
            (0, 0, 0, 1),
        ),
        (
            "unknown",
            ResourceState::Unknown {
                reason: "SHELL not set".to_string(),
            },
            default_opts(),
            (0, 0, 0, 1),
        ),
        (
            "missing but only fixing existing",
            ResourceState::Missing,
            ProcessOpts::fix_existing("install"),
            (0, 0, 1, 0),
        ),
        (
            "incorrect but only installing missing",
            ResourceState::Incorrect {
                current: "wrong".to_string(),
            },
            ProcessOpts::install_missing("install"),
            (0, 0, 1, 0),
        ),
        (
            "missing",
            ResourceState::Missing,
            default_opts(),
            (1, 0, 0, 0),
        ),
        (
            "incorrect",
            ResourceState::Incorrect {
                current: "wrong".to_string(),
            },
            default_opts(),
            (1, 0, 0, 0),
        ),
    ];

    for (case, state, opts, expected) in cases {
        let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
        let resource = MockResource::new(state.clone());
        let stats = apply::process_single(&ctx, &resource, &state, &opts).unwrap();
        assert_eq!(counts(&stats), expected, "{case}");
    }
}

#[test]
fn process_single_reports_unmet_work_as_a_warning() {
    let (ctx, _log) = test_context(PathBuf::from("/tmp"), None);
    let events = Arc::new(Mutex::new(Vec::new()));
    let ctx = ctx.with_log(Arc::new(OrderedEventLog {
        events: Arc::clone(&events),
    }));
    let resource = MockResource::new(ResourceState::Unknown {
        reason: "systemctl failed".to_string(),
    });

    let stats = apply::process_single(
        &ctx,
        &resource,
        &ResourceState::Unknown {
            reason: "systemctl failed".to_string(),
        },
        &default_opts(),
    )
    .unwrap();

    assert_eq!(counts(&stats), (0, 0, 0, 1));
    assert_eq!(
        events.lock().unwrap().as_slice(),
        ["warn: cannot install mock resource: state unknown: systemctl failed"]
    );
}

#[test]
fn process_single_dry_run_never_applies() {
    for state in [
        ResourceState::Missing,
        ResourceState::Incorrect {
            current: "old-value".to_string(),
        },
    ] {
        let (ctx, _) = dry_run_context(PathBuf::from("/tmp"), None);
        let resource =
            MockResource::new(state.clone()).with_apply(Err("should not call".to_string()));
        let stats = apply::process_single(&ctx, &resource, &state, &default_opts()).unwrap();
        assert_eq!(counts(&stats), (1, 0, 0, 0), "{state:?}");
    }
}

#[test]
fn process_single_warns_before_destructive_apply() {
    let (ctx, _log) = test_context(PathBuf::from("/tmp"), None);
    let events = Arc::new(Mutex::new(Vec::new()));
    let ctx = ctx.with_log(Arc::new(OrderedEventLog {
        events: Arc::clone(&events),
    }));
    let resource = DestructiveResource {
        events: Arc::clone(&events),
        warning_error: false,
    };

    let stats = apply::process_single(
        &ctx,
        &resource,
        &ResourceState::Incorrect {
            current: "user data".to_string(),
        },
        &default_opts(),
    )
    .unwrap();

    assert_eq!(stats.changed_count(), 1);
    assert_eq!(
        events.lock().unwrap().as_slice(),
        [
            "warning check",
            "warn: existing data will be replaced",
            "apply",
            "action: install destructive resource, planned=false: install destructive resource",
        ]
    );
}

#[test]
fn process_single_dry_run_neither_warns_nor_applies() {
    let (ctx, _log) = dry_run_context(PathBuf::from("/tmp"), None);
    let events = Arc::new(Mutex::new(Vec::new()));
    let ctx = ctx.with_log(Arc::new(OrderedEventLog {
        events: Arc::clone(&events),
    }));
    let resource = DestructiveResource {
        events: Arc::clone(&events),
        warning_error: false,
    };

    let stats = apply::process_single(
        &ctx,
        &resource,
        &ResourceState::Incorrect {
            current: "user data".to_string(),
        },
        &default_opts(),
    )
    .unwrap();

    assert_eq!(stats.changed_count(), 1);
    assert_eq!(
        events.lock().unwrap().as_slice(),
        [
            "action: install destructive resource, planned=true: install destructive resource (currently user data)"
        ],
        "dry-run must emit a plan without querying warnings or entering the mutation boundary"
    );
}

#[test]
fn failed_warning_discovery_prevents_mutation_but_is_not_queried_in_dry_run() {
    for opts in [default_opts(), bail_opts()] {
        for dry_run in [false, true] {
            let (ctx, _) = test_context("/fixture".into(), None);
            let events = Arc::new(Mutex::new(Vec::new()));
            let ctx = ctx
                .with_dry_run(dry_run)
                .with_log(Arc::new(OrderedEventLog {
                    events: Arc::clone(&events),
                }));
            let resource = DestructiveResource {
                events: Arc::clone(&events),
                warning_error: true,
            };
            let result = apply::process_single(&ctx, &resource, &ResourceState::Missing, &opts);

            if dry_run {
                assert_eq!(counts(&result.unwrap()), (1, 0, 0, 0));
                assert_eq!(
                    events.lock().unwrap().as_slice(),
                    [
                        "action: install destructive resource, planned=true: install destructive resource"
                    ]
                );
            } else {
                let error = result.unwrap_err();
                let cause = error
                    .downcast_ref::<crate::engine::resource::ResourceError>()
                    .unwrap();
                assert_eq!(cause.category(), "permission_denied");
                assert!(
                    format!("{error:#}")
                        .contains("failed to check pre-apply warning for destructive resource"),
                    "warning discovery errors must identify the resource: {error:#}"
                );
                assert_eq!(events.lock().unwrap().as_slice(), ["warning check"]);
            }
        }
    }
}

#[test]
fn process_single_classifies_apply_outcomes_in_each_mode() {
    let cases = [
        (
            "applied",
            Ok(ResourceChange::Applied),
            default_opts(),
            (1, 0, 0, 0, 0),
        ),
        (
            "already correct",
            Ok(ResourceChange::AlreadyCorrect),
            default_opts(),
            (0, 1, 0, 0, 0),
        ),
        (
            "unmet",
            Ok(ResourceChange::unmet("not supported")),
            default_opts(),
            (0, 0, 0, 1, 0),
        ),
        (
            "benign skip",
            Ok(ResourceChange::skipped("not supported on this platform")),
            default_opts(),
            (0, 0, 1, 0, 0),
        ),
        (
            "lenient error",
            Err("boom".to_string()),
            default_opts(),
            (0, 0, 0, 0, 1),
        ),
        (
            "strict applied",
            Ok(ResourceChange::Applied),
            bail_opts(),
            (1, 0, 0, 0, 0),
        ),
        (
            "strict already correct",
            Ok(ResourceChange::AlreadyCorrect),
            bail_opts(),
            (0, 1, 0, 0, 0),
        ),
        (
            "strict unmet",
            Ok(ResourceChange::unmet("denied")),
            bail_opts(),
            (0, 0, 0, 1, 0),
        ),
    ];

    for (case, outcome, opts, expected) in cases {
        let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
        let resource = MockResource::new(ResourceState::Missing).with_apply(outcome);
        let stats = apply::process_single(&ctx, &resource, &ResourceState::Missing, &opts).unwrap();
        assert_eq!(
            (
                stats.changed_count(),
                stats.already_ok_count(),
                stats.skipped_count(),
                stats.unmet_count(),
                stats.failed_count(),
            ),
            expected,
            "{case}"
        );
    }
}

#[test]
fn process_single_strict_apply_error_propagates() {
    let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
    let resource =
        MockResource::new(ResourceState::Missing).with_apply(Err("critical".to_string()));
    let error = apply::process_single(&ctx, &resource, &ResourceState::Missing, &bail_opts())
        .expect_err("strict processing must propagate apply failures");
    assert!(format!("{error:#}").contains("critical"));
}

#[test]
fn process_single_apply_error_names_the_failing_resource() {
    let (ctx, _log) = test_context(PathBuf::from("/tmp"), None);
    let resource = MockResource::new(ResourceState::Missing)
        .with_desc("~/.bashrc")
        .with_apply(Err("critical".to_string()));
    let opts = bail_opts();

    let err = apply::process_single(&ctx, &resource, &ResourceState::Missing, &opts)
        .expect_err("bail_on_error must propagate the failure");

    let rendered = format!("{err:#}");
    assert!(
        rendered.contains("~/.bashrc"),
        "propagated error must identify the resource, got: {rendered}"
    );
    assert!(rendered.contains("critical"), "got: {rendered}");
}

#[test]
fn process_single_apply_error_preserves_typed_category() {
    let (ctx, _log) = test_context(PathBuf::from("/tmp"), None);
    let resource = TypedErrorResource {
        error_variant: "command_failed",
    };
    let opts = bail_opts();

    let err = apply::process_single(&ctx, &resource, &ResourceState::Missing, &opts)
        .expect_err("bail_on_error must propagate the failure");

    let category = err
        .downcast_ref::<crate::engine::resource::ResourceError>()
        .map(crate::engine::resource::ResourceError::category);
    assert_eq!(
        category,
        Some("command_failed"),
        "context must not erase the typed error category"
    );
}

#[test]
fn remove_single_classifies_resource_states() {
    let cases = [
        ("correct", ResourceState::Correct, (1, 0, 0, 0)),
        ("missing", ResourceState::Missing, (0, 1, 0, 0)),
        (
            "incorrect",
            ResourceState::Incorrect {
                current: "other".to_string(),
            },
            (0, 1, 0, 0),
        ),
        (
            "invalid",
            ResourceState::Invalid {
                reason: "bad".to_string(),
            },
            (0, 1, 0, 0),
        ),
        (
            "unknown",
            ResourceState::Unknown {
                reason: "detection failed".to_string(),
            },
            (0, 0, 0, 1),
        ),
    ];

    for (case, state, expected) in cases {
        let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
        let resource = MockResource::new(state.clone());
        let stats = apply::remove_single(&ctx, &resource, &state, "unlink").unwrap();
        assert_eq!(counts(&stats), expected, "{case}");
    }
}

#[test]
fn remove_single_dry_run_does_not_call_remove() {
    let (ctx, _log) = dry_run_context(PathBuf::from("/tmp"), None);
    let events = Arc::new(Mutex::new(Vec::new()));
    let ctx = ctx.with_log(Arc::new(OrderedEventLog {
        events: Arc::clone(&events),
    }));
    // remove() would error if called, but dry-run skips it
    let resource =
        MockResource::new(ResourceState::Correct).with_remove(Err("should not call".into()));
    let stats = apply::remove_single(&ctx, &resource, &ResourceState::Correct, "unlink").unwrap();
    assert_eq!(stats.changed_count(), 1);
    assert_eq!(
        *events.lock().unwrap(),
        ["action: unlink mock resource, planned=true: unlink mock resource"]
    );
}

#[test]
fn remove_single_error_propagates() {
    let (ctx, _log) = test_context(PathBuf::from("/tmp"), None);
    let resource =
        MockResource::new(ResourceState::Correct).with_remove(Err("remove failed".into()));
    let result = apply::remove_single(&ctx, &resource, &ResourceState::Correct, "unlink");
    assert!(result.is_err());
    assert!(format!("{:#}", result.unwrap_err()).contains("remove failed"));
}

#[test]
fn typed_resource_errors_are_nonfatal_in_lenient_mode() {
    for variant in [
        "command_failed",
        "permission_denied",
        "conflicting_state",
        "not_supported",
    ] {
        let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
        let resource = TypedErrorResource {
            error_variant: variant,
        };
        let stats =
            apply::process_single(&ctx, &resource, &ResourceState::Missing, &default_opts())
                .unwrap();
        assert_eq!(counts(&stats), (0, 0, 0, 1), "{variant}");
    }
}

#[test]
fn typed_resource_errors_propagate_in_strict_mode() {
    let cases = [
        ("command_failed", "exit code 1"),
        ("permission_denied", "permission denied"),
        ("conflicting_state", "conflicting"),
        ("not_supported", "not supported"),
    ];

    for (variant, expected) in cases {
        let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
        let resource = TypedErrorResource {
            error_variant: variant,
        };
        let error = apply::process_single(&ctx, &resource, &ResourceState::Missing, &bail_opts())
            .expect_err("strict processing must propagate typed resource errors");
        assert!(
            format!("{error:#}").contains(expected),
            "{variant}: {error:#}"
        );
    }
}

#[test]
fn cancellation_propagates_in_lenient_mode() {
    let (ctx, _) = test_context(PathBuf::from("/tmp"), None);
    let resource = TypedErrorResource {
        error_variant: "cancelled",
    };
    let error = apply::process_single(&ctx, &resource, &ResourceState::Missing, &default_opts())
        .expect_err("cancellation must propagate through lenient resource processing");

    assert!(error.chain().any(|cause| {
        cause
            .downcast_ref::<crate::infra::exec::ExecError>()
            .is_some_and(crate::infra::exec::ExecError::is_cancelled)
            || cause
                .downcast_ref::<crate::engine::resource::ResourceError>()
                .is_some_and(crate::engine::resource::ResourceError::is_cancelled)
    }));
}

// -----------------------------------------------------------------------
// Resource description propagation
// -----------------------------------------------------------------------

#[test]
fn process_single_uses_resource_description() {
    for dry_run in [false, true] {
        let (ctx, _) = test_context("/fixture".into(), None);
        let events = Arc::new(Mutex::new(Vec::new()));
        let ctx = ctx
            .with_dry_run(dry_run)
            .with_log(Arc::new(OrderedEventLog {
                events: Arc::clone(&events),
            }));
        let resource = MockResource::new(ResourceState::Missing).with_desc("custom desc");

        let unchanged =
            apply::process_single(&ctx, &resource, &ResourceState::Correct, &default_opts())
                .unwrap();
        assert_eq!(unchanged.already_ok_count(), 1);
        assert!(events.lock().unwrap().is_empty());

        let stats =
            apply::process_single(&ctx, &resource, &ResourceState::Missing, &default_opts())
                .unwrap();

        assert_eq!(counts(&stats), (1, 0, 0, 0));
        assert_eq!(
            *events.lock().unwrap(),
            [format!(
                "action: install custom desc, planned={dry_run}: install custom desc"
            )]
        );
    }
}

#[test]
fn lenient_apply_preserves_cause_chain_and_keeps_exec_warnings_concise() {
    struct CustomErrResource {
        desc: &'static str,
        error: fn() -> crate::engine::resource::ResourceError,
    }

    impl Resource for CustomErrResource {
        fn description(&self) -> String {
            self.desc.to_string()
        }

        fn apply(&self) -> ResourceResult<ResourceChange> {
            Err((self.error)())
        }
    }

    let run_lenient_failure =
        |desc: &'static str, error: fn() -> crate::engine::resource::ResourceError| {
            let (ctx, _) = test_context("/fixture".into(), None);
            let events = Arc::new(Mutex::new(Vec::new()));
            let ctx = ctx.with_log(Arc::new(OrderedEventLog {
                events: Arc::clone(&events),
            }));
            let resource = CustomErrResource { desc, error };
            let stats =
                apply::process_single(&ctx, &resource, &ResourceState::Missing, &default_opts())
                    .unwrap();
            assert_eq!(counts(&stats), (0, 0, 0, 1));
            events.lock().unwrap().clone()
        };

    // 1. Nested anyhow cause chain must survive in both console warning and persistent log.
    let nested_events = run_lenient_failure("~/.config/app.json", || {
        anyhow::anyhow!("permission denied (os error 13)")
            .context("writing managed config")
            .into()
    });
    assert!(
        nested_events.iter().any(|line| {
            line.starts_with("warn: failed to install ~/.config/app.json:")
                && line.contains("writing managed config")
                && line.contains("permission denied (os error 13)")
        }),
        "console warning must preserve full cause chain: {nested_events:?}"
    );
    assert!(
        nested_events.iter().any(|line| {
            line.starts_with("result: ~/.config/app.json error [unknown]:")
                && line.contains("writing managed config")
                && line.contains("permission denied (os error 13)")
        }),
        "persistent resource_result must preserve full cause chain: {nested_events:?}"
    );

    // 2. Multi-line ExecError must stay concise on console while keeping full stderr in log.
    let exec_events = run_lenient_failure("demo.service", || {
        anyhow::Error::new(crate::infra::exec::ExecError::non_zero(
            "systemctl --user enable demo.service",
            crate::infra::exec::ExecResult::failure(
                "",
                "first stderr line\nsecond verbose line\nthird verbose line",
                Some(1),
            ),
        ))
        .context("enabling user unit")
        .into()
    });
    let warn = exec_events
        .iter()
        .find(|line| line.starts_with("warn: "))
        .expect("expected console warning");
    assert!(warn.contains("enabling user unit"), "{warn}");
    assert!(warn.contains("first stderr line"), "{warn}");
    assert!(
        !warn.contains("second verbose line"),
        "console warning must stay concise for multi-line ExecError: {warn}"
    );
    let result_log = exec_events
        .iter()
        .find(|line| line.starts_with("result: "))
        .expect("expected persistent resource_result");
    assert!(
        result_log.contains("second verbose line"),
        "persistent resource_result must keep full stderr: {result_log}"
    );
}
