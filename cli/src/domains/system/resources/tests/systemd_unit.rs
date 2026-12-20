use std::sync::Arc;

use super::*;
use crate::domains::system::systemd_fixture::{runtime_probe, systemctl, unit_probe};
use crate::infra::exec::{ExecResult, MockExecutor};
use crate::test_helpers::ScriptedExecutor;

#[cfg(unix)]
#[test]
fn batch_probe_eligibility_state_transitions_and_apply_unit_routing() {
    use crate::domains::system::config::systemd_units::SystemdUnit;

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    // is_batch_probeable covers all 3 gates.
    let entry = |name: &str, scope: UnitScope, enabled: bool| SystemdUnit {
        name: name.into(),
        scope,
        graphical: false,
        enabled,
    };
    let live = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert!(live.is_batch_probeable());
    let offline = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        false,
        true,
    );
    assert!(!offline.is_batch_probeable());
    let invalid_scope = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::Invalid("bad".into()), true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert!(!invalid_scope.is_batch_probeable());
    let unsafe_name = SystemdUnitResource::from_entry(
        &entry("../bad.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert!(!unsafe_name.is_batch_probeable());

    // batch_probe_scope rejects non-empty stderr even with exit code 0.
    let mut mock_stderr = MockExecutor::new();
    mock_stderr.expect_execute().once().return_once(|_| {
        Ok(ExecResult {
            stdout: "enabled\nenabled\n".into(),
            stderr: "warning on stderr\n".into(),
            success: true,
            code: Some(0),
        })
    });
    assert!(
        SystemdUnitResource::batch_probe_scope(
            &mock_stderr,
            &UnitScope::User,
            &["a.service", "b.service"],
        )
        .unwrap()
        .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn batch_probe_state_transitions_and_not_found_short_circuits() {
    use crate::domains::system::config::systemd_units::SystemdUnit;

    let entry = |name: &str, scope: UnitScope, enabled: bool| SystemdUnit {
        name: name.into(),
        scope,
        graphical: false,
        enabled,
    };
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let live = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );

    // discover_from_batch_probe: static, not-found, global_enablement_conflict, live_user_link_assessment, runtime short-circuits.
    let probe = |name: &str, is_enabled: &str, active: &str| BatchUnitProbe {
        is_enabled: is_enabled.into(),
        properties: format!(
            "Id={name}\nActiveState={active}\nType=simple\nResult=success\nExecMainStartTimestampMonotonic=1\nConditionResult=yes\nNeedDaemonReload=no\n"
        ),
    };
    let batch_state = |resource: &SystemdUnitResource, batch: &BatchUnitProbe| {
        resource
            .discover_from_batch_probe(batch)
            .unwrap()
            .map(ResourceState::from)
    };
    let disabled_user = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, false),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert!(matches!(
        batch_state(&live, &probe("demo.service", "static", "inactive")),
        Some(ResourceState::Invalid { .. })
    ));
    assert_eq!(
        batch_state(&disabled_user, &probe("demo.service", "static", "inactive")),
        Some(ResourceState::Correct)
    );
    assert_eq!(
        batch_state(&live, &probe("demo.service", "not-found", "inactive")),
        None
    );
    assert_eq!(
        batch_state(
            &disabled_user,
            &probe("demo.service", "not-found", "active")
        ),
        Some(ResourceState::Correct)
    );
    // Disabled but active unit must proceed to runtime_state -> Incorrect.
    assert!(matches!(
        batch_state(&disabled_user, &probe("demo.service", "disabled", "active")),
        Some(ResourceState::Incorrect { .. })
    ));
    // Enabled with start=false skips runtime_state -> Correct.
    let mut no_start = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    no_start.start = false;
    assert_eq!(
        batch_state(&no_start, &probe("demo.service", "enabled", "inactive")),
        Some(ResourceState::Correct)
    );
    // Enabled with start=true and inactive -> proceeds to runtime_state -> Incorrect.
    assert!(matches!(
        batch_state(&live, &probe("demo.service", "enabled", "inactive")),
        Some(ResourceState::Incorrect { .. })
    ));
}

#[cfg(unix)]
#[test]
fn batch_probe_global_conflict_live_link_and_not_found_fallbacks() {
    use crate::domains::system::config::systemd_units::SystemdUnit;

    let entry = |name: &str, scope: UnitScope, enabled: bool| SystemdUnit {
        name: name.into(),
        scope,
        graphical: false,
        enabled,
    };
    let probe = |name: &str, is_enabled: &str, active: &str| BatchUnitProbe {
        is_enabled: is_enabled.into(),
        properties: format!(
            "Id={name}\nActiveState={active}\nType=simple\nResult=success\nExecMainStartTimestampMonotonic=1\nConditionResult=yes\nNeedDaemonReload=no\n"
        ),
    };
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let live = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    let disabled_user = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, false),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );

    // global_enablement_conflict triggers for disabled User unit, NOT for disabled System unit.
    let global_dir = dir.path().join("etc-systemd-user");
    let global_wants = global_dir.join("default.target.wants");
    std::fs::create_dir_all(&global_wants).unwrap();
    let global_unit = global_dir.join("demo.service");
    std::fs::write(&global_unit, "[Unit]\n").unwrap();
    std::os::unix::fs::symlink(&global_unit, global_wants.join("demo.service")).unwrap();

    let mut disabled_with_global = disabled_user;
    disabled_with_global.system_user_unit_dirs = vec![global_dir.clone()];
    assert!(matches!(
        disabled_with_global
            .discover_from_batch_probe(&probe("demo.service", "enabled", "inactive"))
            .unwrap()
            .map(ResourceState::from),
        Some(ResourceState::Invalid { .. })
    ));
    let mut disabled_system = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::System, false),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    disabled_system.system_user_unit_dirs = vec![global_dir];
    assert!(matches!(
        disabled_system
            .discover_from_batch_probe(&probe("demo.service", "enabled", "inactive"))
            .unwrap()
            .map(ResourceState::from),
        Some(ResourceState::Incorrect { .. })
    ));

    // live_user_link_assessment returning Correct must NOT short-circuit an inactive unit.
    let user_dir = home.join(".config/systemd/user");
    let wants_dir = user_dir.join("default.target.wants");
    std::fs::create_dir_all(&wants_dir).unwrap();
    let unit_file = user_dir.join("demo.service");
    std::fs::write(&unit_file, "[Unit]\n[Install]\nWantedBy=default.target\n").unwrap();
    std::os::unix::fs::symlink(&unit_file, wants_dir.join("demo.service")).unwrap();
    assert!(matches!(
        live.discover_from_batch_probe(&probe("demo.service", "enabled", "inactive"))
            .unwrap()
            .map(ResourceState::from),
        Some(ResourceState::Incorrect { .. })
    ));

    // "could not be found" without "not-found" yields Correct and skips runtime show.
    let not_found_unit = queried_unit(
        "absent.service",
        UnitScope::User,
        false,
        ExecResult::failure("", "Unit absent.service could not be found.", Some(1)),
        None,
    );
    assert_eq!(
        discover_state(&not_found_unit).unwrap(),
        ResourceState::Correct
    );
}

#[test]
fn scope_batch_cache_invalidate_system_clears_system_units_current() {
    let mut system_probes = std::collections::HashMap::new();
    system_probes.insert(
        "demo.service".to_string(),
        BatchUnitProbe {
            is_enabled: "enabled".into(),
            properties: "Id=demo.service\nActiveState=active\n".into(),
        },
    );
    let mut user_probes = std::collections::HashMap::new();
    user_probes.insert(
        "user.service".to_string(),
        BatchUnitProbe {
            is_enabled: "enabled".into(),
            properties: "Id=user.service\nActiveState=active\n".into(),
        },
    );
    let cache = ScopeBatchCache::from_probes(true, system_probes, user_probes);
    assert!(cache.system_units_current());

    // Invalidating user scope must not clear system_units_current or system probes.
    cache.invalidate_scope(&UnitScope::User);
    assert!(cache.system_units_current());
    assert!(cache.get(&UnitScope::User, "user.service").is_none());
    assert!(cache.get(&UnitScope::System, "demo.service").is_some());

    // While system_units_current is true, discover_with_cache short-circuits without probing.
    let cached_unit = SystemdUnitResource::new(
        "demo.service",
        UnitScope::System,
        Arc::new(MockExecutor::new()),
    );
    assert_eq!(
        cached_unit.discover_with_cache(&cache).unwrap(),
        PlannedState::Correct
    );

    // Invalidating system scope clears both cached probes and system_units_current,
    // so subsequent discover_with_cache re-probes live.
    cache.invalidate_scope(&UnitScope::System);
    assert!(!cache.system_units_current());
    assert!(cache.get(&UnitScope::System, "demo.service").is_none());

    let live_unit = queried_unit(
        "demo.service",
        UnitScope::System,
        true,
        ExecResult::failure("disabled\n", "", Some(1)),
        None,
    );
    assert!(matches!(
        live_unit.discover_with_cache(&cache).unwrap(),
        PlannedState::Missing(SystemdUnitPlan::LiveEnable(LiveEnableAction::EnableNow))
    ));
}

#[cfg(unix)]
#[test]
fn apply_reconciles_user_links_and_offline_helpers_propagate_errors() {
    use crate::domains::system::config::systemd_units::SystemdUnit;

    let entry = |name: &str, scope: UnitScope, enabled: bool| SystemdUnit {
        name: name.into(),
        scope,
        graphical: false,
        enabled,
    };
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let user_dir = home.join(".config/systemd/user");
    let wants_dir = user_dir.join("default.target.wants");
    let obsolete_wants = user_dir.join("old.target.wants");
    std::fs::create_dir_all(&wants_dir).unwrap();
    std::fs::create_dir_all(&obsolete_wants).unwrap();
    let unit_file = user_dir.join("demo.service");
    std::fs::write(&unit_file, "[Unit]\n[Install]\nWantedBy=default.target\n").unwrap();

    // apply on a non-FIRST_LOGIN_UNIT with incomplete/obsolete user links uses `start`, not `start --no-block`.
    std::os::unix::fs::symlink(&unit_file, obsolete_wants.join("demo.service")).unwrap();
    let script = ScriptedExecutor::new()
        .command(
            systemctl(&["--user", "is-enabled", "demo.service"]),
            Ok(ExecResult::success("enabled")),
        )
        .command(
            CommandSpec::new("systemctl").args(&["--user", "daemon-reload"]),
            Ok(ExecResult::success("")),
        )
        .command(
            systemctl(&["--user", "start", "demo.service"]),
            Ok(ExecResult::success("")),
        );
    let reconciled = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::User, true),
        Arc::new(script),
        &home,
        true,
        true,
    );
    assert_eq!(reconciled.apply().unwrap(), ResourceChange::Applied);

    // install_targets must not treat a line with only one bracket as a section header.
    let parsed = install_targets("[Install]\n[not-a-section\nWantedBy=default.target\n").unwrap();
    assert_eq!(parsed, vec!["default.target.wants"]);

    // offline_unit_path must propagate non-NotFound metadata errors (e.g. ENOTDIR).
    let not_a_dir = dir.path().join("not-a-dir");
    std::fs::write(&not_a_dir, "file").unwrap();
    let mut bad_dir_unit = offline_unit(&home, "missing.service", true);
    bad_dir_unit.system_user_unit_dirs = vec![not_a_dir];
    assert!(bad_dir_unit.offline_unit_path().is_err());

    // live_user_link_assessment: returns NotApplicable for System scope even when enabled and home is Some.
    let mut sys_unit = SystemdUnitResource::from_entry(
        &entry("demo.service", UnitScope::System, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert_eq!(
        sys_unit.live_user_link_assessment().unwrap(),
        LiveUserLinkAssessment::NotApplicable
    );
    // And returns NotApplicable when home is None for an enabled user unit.
    sys_unit.scope = UnitScope::User;
    sys_unit.home = None;
    assert_eq!(
        sys_unit.live_user_link_assessment().unwrap(),
        LiveUserLinkAssessment::NotApplicable
    );

    // live_user_link_assessment: non-file unit path (directory) yields NotApplicable even when
    // an enablement link exists; ELOOP yields Err.
    let dir_unit_path = user_dir.join("dir.service");
    std::fs::create_dir(&dir_unit_path).unwrap();
    std::os::unix::fs::symlink(&dir_unit_path, wants_dir.join("dir.service")).unwrap();
    let dir_unit = SystemdUnitResource::from_entry(
        &entry("dir.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert_eq!(
        dir_unit.live_user_link_assessment().unwrap(),
        LiveUserLinkAssessment::NotApplicable
    );
    let loop_unit_path = user_dir.join("loop.service");
    std::os::unix::fs::symlink(&loop_unit_path, &loop_unit_path).unwrap();
    let loop_unit = SystemdUnitResource::from_entry(
        &entry("loop.service", UnitScope::User, true),
        Arc::new(MockExecutor::new()),
        &home,
        true,
        true,
    );
    assert!(loop_unit.live_user_link_assessment().is_err());
}

#[cfg(unix)]
#[test]
fn offline_enablement_and_reconcile_propagate_filesystem_errors() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let not_a_dir = dir.path().join("not-a-dir");
    std::fs::write(&not_a_dir, "file").unwrap();

    // enablement_link_state: conflicting non-symlink entry yields Invalid, not Incorrect;
    // non-NotFound error (ENOTDIR) propagates as Err.
    let conflict_home = dir.path().join("conflict-home");
    let conflict_user_dir = conflict_home.join(".config/systemd/user");
    let conflict_wants = conflict_user_dir.join("default.target.wants");
    std::fs::create_dir_all(&conflict_wants).unwrap();
    let conflict_unit_file = conflict_user_dir.join("demo.service");
    std::fs::write(
        &conflict_unit_file,
        "[Unit]\n[Install]\nWantedBy=default.target\n",
    )
    .unwrap();
    std::fs::write(conflict_wants.join("demo.service"), "not-a-link").unwrap();
    let conflict_unit = offline_unit(&conflict_home, "demo.service", true);
    assert!(matches!(
        discover_state(&conflict_unit).unwrap(),
        ResourceState::Invalid { .. }
    ));

    let eacces_home = dir.path().join("eacces-home");
    let eacces_user_dir = eacces_home.join(".config/systemd/user");
    let eacces_wants = eacces_user_dir.join("default.target.wants");
    std::fs::create_dir_all(&eacces_wants).unwrap();
    std::fs::write(
        eacces_user_dir.join("demo.service"),
        "[Unit]\n[Install]\nWantedBy=default.target\n",
    )
    .unwrap();
    // Unsearchable wants directory passes checked_directory_chain but makes
    // symlink_metadata on the enablement link fail with PermissionDenied (not NotFound).
    std::fs::set_permissions(&eacces_wants, std::fs::Permissions::from_mode(0o000)).unwrap();
    let eacces_unit = offline_unit(&eacces_home, "demo.service", true);
    let eacces_err = eacces_unit.discover().unwrap_err();
    std::fs::set_permissions(&eacces_wants, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        matches!(
            eacces_err,
            ResourceError::Io { ref source } if source.kind() == std::io::ErrorKind::PermissionDenied
        ),
        "expected PermissionDenied Io error from enablement_link_state, got: {eacces_err:?}"
    );

    // reconcile_planned_user_links: non-NotFound symlink_metadata error (ENAMETOOLONG) propagates as Err.
    let long_name = "x".repeat(300);
    let long_link = conflict_wants.join(&long_name);
    let error = conflict_unit
        .reconcile_planned_user_links(&[(long_link, conflict_unit_file)], Vec::new(), false)
        .unwrap_err();
    assert_eq!(error.category(), "io");
    assert!(error.to_string().contains(&long_name));

    // enablement_links_in: non-NotFound read_dir error (ENOTDIR) and symlink_metadata error
    // (ENAMETOOLONG) both propagate as Err via global_enablement_conflict_reason / apply.
    let mut enotdir_global = offline_unit(&conflict_home, "demo.service", false);
    enotdir_global.system_user_unit_dirs = vec![not_a_dir];
    assert!(enotdir_global.global_enablement_conflict_reason().is_err());

    let mut long_name_unit = offline_unit(&conflict_home, "demo.service", false);
    long_name_unit.name = long_name;
    assert!(long_name_unit.apply().is_err());
}

#[test]
fn batch_probe_rejects_unexpected_is_enabled_exit_codes_despite_complete_output() {
    let names = ["a.service", "b.service"];
    let executor = ScriptedExecutor::new().command(
        systemctl(&["is-enabled", names[0], names[1]]),
        Ok(ExecResult::failure("disabled\ndisabled\n", "", Some(2))),
    );
    assert!(
        SystemdUnitResource::batch_probe_scope(&executor, &UnitScope::System, &names)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn is_enabled_rejects_generated_transient_and_unexpected_exit_zero_states() {
    for enabled in [true, false] {
        for state in ["generated", "transient"] {
            let resource = queried_unit(
                "dynamic.service",
                UnitScope::User,
                enabled,
                ExecResult::success(format!("{state}\n")),
                None,
            );
            assert!(
                matches!(
                    discover_state(&resource).unwrap(),
                    ResourceState::Invalid { ref reason }
                        if reason.contains(state)
                            && reason.contains("cannot be persistently enabled or disabled")
                ),
                "enabled={enabled}, state={state}"
            );
        }

        for (label, stdout) in [("empty", ""), ("unexpected", "mystery-state\n")] {
            let resource = queried_unit(
                "dynamic.service",
                UnitScope::System,
                enabled,
                ExecResult::success(stdout),
                None,
            );
            assert!(
                matches!(
                    discover_state(&resource).unwrap(),
                    ResourceState::Unknown { ref reason }
                        if reason.contains("unrecognized state")
                ),
                "enabled={enabled}, case={label}"
            );
        }
    }

    #[cfg(unix)]
    {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        for enabled in [true, false] {
            let entry = crate::domains::system::config::systemd_units::SystemdUnit {
                name: "dynamic.service".into(),
                scope: UnitScope::User,
                graphical: false,
                enabled,
            };
            let resource = SystemdUnitResource::from_entry(
                &entry,
                Arc::new(MockExecutor::new()),
                &home,
                true,
                true,
            );
            for state in ["generated", "transient", "", "mystery-state"] {
                let probe = BatchUnitProbe {
                    is_enabled: state.into(),
                    properties: "Id=dynamic.service\nActiveState=active\nType=simple\n".into(),
                };
                assert_eq!(
                    resource.discover_from_batch_probe(&probe).unwrap(),
                    None,
                    "batch probe should fall back to single-unit classification for enabled={enabled}, state={state:?}"
                );
            }
        }
    }
}

fn discover_state(resource: &SystemdUnitResource) -> ResourceResult<ResourceState> {
    Ok(resource.discover()?.into())
}

#[cfg(unix)]
fn offline_unit(home: &Path, name: &str, enabled: bool) -> SystemdUnitResource {
    let entry = crate::domains::system::config::systemd_units::SystemdUnit {
        name: name.into(),
        scope: UnitScope::User,
        graphical: false,
        enabled,
    };
    SystemdUnitResource::from_entry(&entry, Arc::new(MockExecutor::new()), home, false, false)
}

fn queried_unit(
    name: &str,
    scope: UnitScope,
    enabled: bool,
    enablement: ExecResult,
    runtime: Option<&str>,
) -> SystemdUnitResource {
    let mut script =
        ScriptedExecutor::new().command(unit_probe(&scope, name, &["is-enabled"]), Ok(enablement));
    if let Some(runtime) = runtime {
        script = script.command(
            runtime_probe(&scope, name),
            Ok(ExecResult::success(runtime)),
        );
    }
    let mut resource = SystemdUnitResource::new(name, scope, Arc::new(script));
    resource.enabled = enabled;
    resource
}

#[path = "systemd_unit_install_targets.rs"]
mod install_targets;
#[path = "systemd_unit_offline.rs"]
mod offline;
#[path = "systemd_unit_runtime.rs"]
mod runtime;
