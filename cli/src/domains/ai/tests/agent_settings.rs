use super::*;
use crate::domains::ai::config::agent_settings::{AgentHarness, AgentSetting};
use crate::engine::Task;
use crate::infra::ConfigHandle;
use crate::infra::env::MapEnv;
use crate::test_helpers::{empty_config, task_batch};
use std::path::PathBuf;

fn make_linux_context(root: PathBuf, overlay: Option<PathBuf>) -> Context {
    crate::test_helpers::make_linux_context(root, overlay).with_env(MapEnv::new().into_handle())
}

fn app_setting(key: &str, value: impl Into<toml::Value>) -> AgentSetting {
    AgentSetting {
        target: AgentHarness::CopilotApp,
        segments: key.split('.').map(String::from).collect(),
        value: value.into(),
    }
}

#[test]
fn copilot_app_skips_absent_database_and_reports_missing_python_only_when_present() {
    let home = tempfile::tempdir().unwrap();
    let ctx = make_linux_context(home.path().into(), None).with_home(home.path().into());
    let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
        app_setting("updates.autoUpdate", false),
        AgentSetting {
            target: AgentHarness::Codex,
            segments: vec!["desktop".into(), "conversationDetailMode".into()],
            value: "STEPS_PROSE".into(),
        },
    ]));
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).changed_count(), 1);
    let db = home.path().join(".copilot/data.db");
    assert!(!db.exists());
    std::fs::create_dir(db.parent().unwrap()).unwrap();
    std::fs::write(&db, b"unchanged").unwrap();
    let result = task.run(&ctx).unwrap();
    assert_eq!(task_batch(&result).unmet_count(), 1);
    assert_eq!(task_batch(&result).already_ok_count(), 1);
    assert_eq!(std::fs::read(&db).unwrap(), b"unchanged");
}

fn app_test_context(home: &Path) -> Option<(Context, &'static str)> {
    use crate::infra::exec::ProcessExecutor;
    use crate::infra::platform::{Os, Platform};
    use std::sync::Arc;

    let ctx = crate::test_helpers::make_context(
        home.into(),
        None,
        Platform::new(Os::Linux, false),
        Arc::new(ProcessExecutor::system()),
    )
    .with_home(home.into());
    let Some(python) = ["python3", "python"]
        .into_iter()
        .find(|name| ctx.which(name))
    else {
        assert!(
            std::env::var_os("CI").is_none()
                && std::env::var_os("DOTFILES_CHECK_STRICT").as_deref() != Some("1".as_ref())
        );
        return None;
    };
    Some((ctx, python))
}

fn run_app_fixture(python: &str, db: &Path, script: &str) {
    let result = std::process::Command::new(python)
        .args(["-I", "-c", script])
        .arg(db)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

const APP_FIXTURE: &str = r#"
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.executescript("""
    CREATE TABLE user_settings(kind TEXT NOT NULL, name TEXT NOT NULL, value TEXT NOT NULL,
        revision INTEGER NOT NULL, updated_at TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(kind, name));
    INSERT INTO user_settings VALUES
        ('settings','updates.autoUpdate','true',3,'old',0),
        ('settings','appearance.zoom','1.0',7,'old',0),
        ('settings','notifications.sound.enabled','false',4,'old',1),
        ('settings','unknown','unmanaged',9,'old',0),
        ('_meta','updates.autoUpdate','metadata',2,'old',0);
    """)
"#;

#[test]
fn copilot_app_preserves_unmanaged_rows_and_rejects_stale_plans() {
    use crate::engine::{PlannedResource, PlannedState};
    use std::sync::Arc;

    let home = tempfile::tempdir().unwrap();
    let Some((ctx, python)) = app_test_context(home.path()) else {
        return;
    };
    let db = home.path().join(".copilot/data.db");
    std::fs::create_dir(db.parent().unwrap()).unwrap();
    let fixture = |script: &str| run_app_fixture(python, &db, script);
    fixture(APP_FIXTURE);
    let settings = vec![
        app_setting("updates.autoUpdate", false),
        app_setting("appearance.zoom", 1.0),
        app_setting("notifications.sound.enabled", false),
        app_setting("workspace.storageLocation", "~/src"),
    ];
    let task = ConfigureAgentSettings::new(ConfigHandle::new(settings.clone()));
    let original = std::fs::read(&db).unwrap();
    let log = Arc::new(crate::test_helpers::CapturingOutput::default());
    let preview = task
        .run(&ctx.with_dry_run(true).with_log(log.clone()))
        .unwrap();
    assert_eq!(task_batch(&preview).changed_count(), 1);
    assert_eq!(std::fs::read(&db).unwrap(), original);
    let messages = log
        .messages_of(crate::infra::logging::MsgKind::Debug)
        .join("\n");
    assert!(messages.contains("copilot-app:updates.autoUpdate"));
    assert!(!messages.contains("appearance.zoom"));
    assert!(!messages.contains("~/src"));

    let app = CopilotAppSettings::new(
        &ctx,
        python,
        crate::infra::fs::canonicalize(&db).unwrap(),
        &settings.iter().collect::<Vec<_>>(),
    )
    .unwrap();
    let PlannedState::Incorrect { plan, .. } = app.discover().unwrap() else {
        panic!("expected changed preferences");
    };
    fixture(
        r#"
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("UPDATE user_settings SET revision=8 WHERE name='appearance.zoom'")
"#,
    );
    let raced = std::fs::read(&db).unwrap();
    assert!(app.apply_plan(plan).is_err());
    assert_eq!(std::fs::read(&db).unwrap(), raced);
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).changed_count(), 1);
    let applied = std::fs::read(&db).unwrap();
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).already_ok_count(), 1);
    assert_eq!(std::fs::read(&db).unwrap(), applied);
    fixture(
        r#"
import json, pathlib, sqlite3, sys
path = pathlib.Path(sys.argv[1])
with sqlite3.connect(path) as db:
    rows = {(k, n): (v, r, t, d) for k,n,v,r,t,d in db.execute("SELECT * FROM user_settings")}
    assert len(rows) == 6
    assert rows['_meta','updates.autoUpdate'] == ('metadata',2,'old',0)
    assert rows['settings','unknown'] == ('unmanaged',9,'old',0)
    assert rows['settings','appearance.zoom'] == ('1.0',8,'old',0)
    for key, revision in [('updates.autoUpdate',4),('notifications.sound.enabled',5)]:
        v,r,t,d = rows['settings',key]
        assert (v,r,d) == ('false',revision,0) and t.endswith('Z')
    v,r,t,d = rows['settings','workspace.storageLocation']
    assert (json.loads(v),r,d) == (str(path.parent.parent / 'src'),1,0)
"#,
    );
}

fn execute_app_sql(python: &str, db: &Path, sql: &str) {
    run_app_fixture(
        python,
        db,
        &format!(
            "import sqlite3, sys\nwith sqlite3.connect(sys.argv[1]) as db: db.execute({sql:?})"
        ),
    );
}

const FAIL_UPDATE: &str =
    "CREATE TRIGGER fail BEFORE UPDATE ON user_settings BEGIN SELECT RAISE(ABORT, 'stop'); END";

#[test]
fn copilot_app_rolls_back_failed_writes_and_rejects_incompatible_schemas() {
    let home = tempfile::tempdir().unwrap();
    let Some((ctx, python)) = app_test_context(home.path()) else {
        return;
    };
    let db = home.path().join(".copilot/data.db");
    std::fs::create_dir(db.parent().unwrap()).unwrap();
    run_app_fixture(python, &db, APP_FIXTURE);
    let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
        app_setting("appearance.theme.name", "Tokyo Night"),
        app_setting("updates.autoUpdate", false),
    ]));
    for sql in [
        FAIL_UPDATE,
        "ALTER TABLE user_settings RENAME TO previous_settings",
    ] {
        execute_app_sql(python, &db, sql);
        let before = std::fs::read(&db).unwrap();
        assert!(task.run(&ctx).is_err());
        assert_eq!(std::fs::read(&db).unwrap(), before);
    }
}

#[test]
fn retries_after_document_and_database_failures_keep_completed_changes() {
    let home = tempfile::tempdir().unwrap();
    let Some((ctx, python)) = app_test_context(home.path()) else {
        return;
    };
    let db = home.path().join(".copilot/data.db");
    let document = home.path().join(".copilot/settings.json");
    std::fs::create_dir(db.parent().unwrap()).unwrap();
    run_app_fixture(python, &db, APP_FIXTURE);
    execute_app_sql(python, &db, FAIL_UPDATE);
    let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
        AgentSetting {
            target: AgentHarness::Copilot,
            segments: vec!["managed".into()],
            value: true.into(),
        },
        app_setting("updates.autoUpdate", false),
    ]));
    let before = std::fs::read(&db).unwrap();
    let cancelled = ctx.with_cancellation(crate::engine::CancellationToken::new());
    cancelled.cancellation_token().cancel();
    let interruption = task.run(&cancelled).unwrap_err();
    let pending = interruption.downcast_ref::<BatchReport>().unwrap();
    assert_eq!(
        pending.completion(),
        crate::engine::BatchCompletion::Interrupted
    );
    assert_eq!(pending.not_attempted_count(), 2);
    assert!(!document.exists());
    assert_eq!(std::fs::read(&db).unwrap(), before);

    std::fs::write(&document, "{invalid").unwrap();
    for preview in [true, false] {
        let error = task.run(&ctx.with_dry_run(preview)).unwrap_err();
        let report = error.downcast_ref::<BatchReport>().unwrap();
        assert_eq!(report.stats().failed_count(), 1);
        assert_eq!(report.not_attempted_count(), 1);
        assert_eq!(std::fs::read(&document).unwrap(), b"{invalid");
        assert_eq!(std::fs::read(&db).unwrap(), before);
    }
    std::fs::write(&document, r#"{"unmanaged":42}"#).unwrap();
    let error = task.run(&ctx).unwrap_err();
    let report = error.downcast_ref::<BatchReport>().unwrap();
    assert_eq!(report.stats().changed_count(), 1);
    assert_eq!(report.stats().failed_count(), 1);
    assert_eq!(report.not_attempted_count(), 0);
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let applied = std::fs::read(&document).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&applied).unwrap(),
        serde_json::json!({"unmanaged":42, "managed":true})
    );

    execute_app_sql(python, &db, "DROP TRIGGER fail");
    let retry = task.run(&ctx).unwrap();
    assert_eq!(task_batch(&retry).changed_count(), 1);
    assert_eq!(task_batch(&retry).already_ok_count(), 1);
    assert_eq!(std::fs::read(&document).unwrap(), applied);
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).already_ok_count(), 2);
}

#[test]
fn codex_home_override_preserves_default_config_and_converges() {
    let fixture = tempfile::tempdir().unwrap();
    let home = fixture.path().join("home");
    let custom = fixture.path().join("custom codex");
    let default_path = home.join(".codex/config.toml");
    std::fs::create_dir_all(default_path.parent().unwrap()).unwrap();
    std::fs::write(&default_path, "unmanaged = true\n").unwrap();
    let ctx = make_linux_context(fixture.path().into(), None)
        .with_home(home)
        .with_env(MapEnv::new().with("CODEX_HOME", &custom).into_handle());
    let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![AgentSetting {
        target: AgentHarness::Codex,
        segments: vec!["approval_policy".into()],
        value: "on-request".into(),
    }]));
    assert_eq!(
        task_batch(&task.run(&ctx.with_dry_run(true)).unwrap()).changed_count(),
        1
    );
    assert!(!custom.exists());
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).changed_count(), 1);
    let actual: toml::Table =
        toml::from_str(&std::fs::read_to_string(custom.join("config.toml")).unwrap()).unwrap();
    assert_eq!(actual["approval_policy"].as_str(), Some("on-request"));
    assert_eq!(task_batch(&task.run(&ctx).unwrap()).already_ok_count(), 1);
    assert_eq!(
        std::fs::read_to_string(default_path).unwrap(),
        "unmanaged = true\n"
    );
}

#[test]
fn relative_codex_home_fails_before_any_harness_write_and_empty_uses_default() {
    let home = tempfile::tempdir().unwrap();
    let task = ConfigureAgentSettings::new(ConfigHandle::new(
        [AgentHarness::Copilot, AgentHarness::Codex]
            .map(|target| AgentSetting {
                target,
                segments: vec!["model".into()],
                value: "fixture".into(),
            })
            .into(),
    ));
    let ctx = make_linux_context(home.path().into(), None).with_home(home.path().into());
    for dry_run in [false, true] {
        let error = task
            .run(
                &ctx.with_dry_run(dry_run)
                    .with_env(MapEnv::new().with("CODEX_HOME", "relative").into_handle()),
            )
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("CODEX_HOME must be an absolute path")
        );
        assert!(!home.path().join(".copilot").exists());
        assert!(!home.path().join(".codex").exists());
    }
    let result = task
        .run(&ctx.with_env(MapEnv::new().with("CODEX_HOME", "").into_handle()))
        .unwrap();
    assert_eq!(task_batch(&result).changed_count(), 2);
    assert!(home.path().join(".codex/config.toml").is_file());
}

#[test]
fn run_is_not_applicable_without_settings() {
    let ctx = make_linux_context(PathBuf::from("/tmp"), None);
    let result = ConfigureAgentSettings::new(ConfigHandle::new(vec![]))
        .run(&ctx)
        .unwrap();
    assert!(matches!(result, TaskResult::NotApplicable(_)));
}

#[test]
fn run_with_settings_converges() {
    let dir = tempfile::tempdir().unwrap();
    let config = empty_config(dir.path().to_path_buf());
    let ctx = make_linux_context(config.root.clone(), config.overlay)
        .with_home(dir.path().to_path_buf())
        .with_parallel(true);
    let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
        AgentSetting {
            target: AgentHarness::Copilot,
            segments: vec!["model".to_string()],
            value: toml::Value::String("claude-opus-4.8".to_string()),
        },
        AgentSetting {
            target: AgentHarness::Copilot,
            segments: vec!["footer".to_string(), "showBranch".to_string()],
            value: toml::Value::Boolean(true),
        },
        AgentSetting {
            target: AgentHarness::Codex,
            segments: vec!["model_reasoning_effort".to_string()],
            value: toml::Value::String("high".to_string()),
        },
        AgentSetting {
            target: AgentHarness::Codex,
            segments: vec!["tui".to_string(), "theme".to_string()],
            value: toml::Value::String("fixture-theme".to_string()),
        },
    ]));
    let result = task.run(&ctx).unwrap();
    assert_eq!(task_batch(&result).changed_count(), 2);

    let copilot_settings =
        std::fs::read_to_string(dir.path().join(".copilot").join("settings.json")).unwrap();
    let copilot: serde_json::Value = serde_json::from_str(&copilot_settings).unwrap();
    assert_eq!(
        copilot,
        serde_json::json!({
            "model": "claude-opus-4.8", "footer": { "showBranch": true },
        })
    );

    let codex_config =
        std::fs::read_to_string(dir.path().join(".codex").join("config.toml")).unwrap();
    let codex: toml::Table = toml::from_str(&codex_config).unwrap();
    assert_eq!(codex["model_reasoning_effort"].as_str(), Some("high"));
    assert_eq!(codex["tui"]["theme"].as_str(), Some("fixture-theme"));
    let repeated = task.run(&ctx).unwrap();
    assert_eq!(task_batch(&repeated).changed_count(), 0);
    assert_eq!(task_batch(&repeated).already_ok_count(), 2);
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".copilot/settings.json")).unwrap(),
        copilot_settings
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap(),
        codex_config
    );
}

#[test]
fn dry_run_leaves_missing_and_existing_agent_documents_untouched() {
    for existing in [false, true] {
        let home = tempfile::tempdir_in(".").unwrap();
        let json_path = home.path().join(".copilot/settings.json");
        let toml_path = home.path().join(".codex/config.toml");
        let json_before = r#"{"model":"old","unmanaged":true}"#;
        let toml_before = "model = \"old\"\nunmanaged = true\n";
        if existing {
            for (path, content) in [(&json_path, json_before), (&toml_path, toml_before)] {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, content).unwrap();
            }
        }
        let ctx = make_linux_context(home.path().to_path_buf(), None)
            .with_home(home.path().to_path_buf())
            .with_dry_run(true);
        let settings = [AgentHarness::Copilot, AgentHarness::Codex]
            .into_iter()
            .map(|target| AgentSetting {
                target,
                segments: vec!["model".to_string()],
                value: toml::Value::String("new".to_string()),
            })
            .collect();
        let result = ConfigureAgentSettings::new(ConfigHandle::new(settings))
            .run(&ctx)
            .unwrap();
        assert_eq!(task_batch(&result).changed_count(), 2);
        for (path, before) in [(&json_path, json_before), (&toml_path, toml_before)] {
            if existing {
                assert_eq!(std::fs::read_to_string(path).unwrap(), before);
            } else {
                assert!(!path.parent().unwrap().exists());
            }
        }
    }
}

#[test]
fn dry_run_verbose_emits_planned_diff_preview_without_writing() {
    let home = tempfile::tempdir_in(".").unwrap();
    let json_path = home.path().join(".copilot/settings.json");
    let toml_path = home.path().join(".codex/config.toml");
    let json_before = "{\n  \"model\": \"old\",\n  \"unmanaged\": true\n}\n";
    let toml_before = "model = \"old\"\nunmanaged = true\n";
    for (path, content) in [(&json_path, json_before), (&toml_path, toml_before)] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    let output = std::sync::Arc::new(crate::test_helpers::CapturingOutput::default());
    let ctx = make_linux_context(home.path().to_path_buf(), None)
        .with_home(home.path().to_path_buf())
        .with_dry_run(true)
        .with_log(output.clone());
    let settings = [AgentHarness::Copilot, AgentHarness::Codex]
        .into_iter()
        .map(|target| AgentSetting {
            target,
            segments: vec!["model".to_string()],
            value: toml::Value::String("new".to_string()),
        })
        .collect();
    let result = ConfigureAgentSettings::new(ConfigHandle::new(settings))
        .run(&ctx)
        .unwrap();
    assert_eq!(task_batch(&result).changed_count(), 2);

    let debug_lines = output.messages_of(crate::infra::logging::MsgKind::Debug);
    assert!(
        debug_lines
            .iter()
            .any(|line| line.contains("-  \"model\": \"old\"")),
        "{debug_lines:?}"
    );
    assert!(
        debug_lines
            .iter()
            .any(|line| line.contains("+  \"model\": \"new\"")),
        "{debug_lines:?}"
    );
    assert!(
        debug_lines
            .iter()
            .any(|line| line.contains("-model = \"old\"")),
        "{debug_lines:?}"
    );
    assert!(
        debug_lines
            .iter()
            .any(|line| line.contains("+model = \"new\"")),
        "{debug_lines:?}"
    );
    assert_eq!(std::fs::read_to_string(&json_path).unwrap(), json_before);
    assert_eq!(std::fs::read_to_string(&toml_path).unwrap(), toml_before);
}

#[test]
fn conflicting_settings_fail_before_changing_any_document() {
    for target in [AgentHarness::Copilot, AgentHarness::Codex] {
        for dry_run in [false, true] {
            for existing in [false, true] {
                let home = tempfile::tempdir_in(".").unwrap();
                let (format, path) = target_document(target, home.path(), &MapEnv::new()).unwrap();
                let before = match format {
                    SettingsFormat::Json => "{\"model\":\"original\",\"unmanaged\":true}\n",
                    SettingsFormat::Toml => "model = \"original\"\nunmanaged = true\n",
                };
                if existing {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(&path, before).unwrap();
                }
                let ctx = make_linux_context(home.path().to_path_buf(), None)
                    .with_home(home.path().to_path_buf())
                    .with_dry_run(dry_run);
                let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
                    AgentSetting {
                        target,
                        segments: vec!["unmanaged".to_string()],
                        value: toml::Value::Boolean(false),
                    },
                    AgentSetting {
                        target,
                        segments: vec!["model".to_string()],
                        value: toml::Value::String("base".to_string()),
                    },
                    AgentSetting {
                        target,
                        segments: vec!["model".to_string()],
                        value: toml::Value::String("overlay".to_string()),
                    },
                ]));

                let error = task
                    .run(&ctx)
                    .expect_err("conflicting desired state must fail");
                assert!(error.to_string().contains("conflicting desired values"));
                assert!(
                    error
                        .to_string()
                        .contains(&format!("{}:model", target.name()))
                );
                if existing {
                    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
                } else {
                    assert!(!path.parent().unwrap().exists());
                }
            }
        }
    }
}

#[test]
fn failed_setting_preserves_the_entire_document_and_retry_converges() {
    for target in [AgentHarness::Copilot, AgentHarness::Codex] {
        let home = tempfile::tempdir_in(".").unwrap();
        let (format, path) = target_document(target, home.path(), &MapEnv::new()).unwrap();
        let before = match format {
            SettingsFormat::Json => r#"{"model":"old","footer":false,"unmanaged":"keep"}"#,
            SettingsFormat::Toml => "model = \"old\"\nfooter = false\nunmanaged = \"keep\"\n",
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, before).unwrap();
        let ctx = make_linux_context(home.path().into(), None)
            .with_home(home.path().into())
            .with_parallel(false);
        let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
            AgentSetting {
                target,
                segments: vec!["model".into()],
                value: toml::Value::String("new".into()),
            },
            AgentSetting {
                target,
                segments: vec!["footer".into(), "showBranch".into()],
                value: true.into(),
            },
            AgentSetting {
                target,
                segments: vec!["footer".into(), "showQuota".into()],
                value: false.into(),
            },
        ]));

        for dry_run in [true, false] {
            let error = task
                .run(&ctx.with_dry_run(dry_run))
                .expect_err("incompatible parent must stop the batch");
            assert!(
                format!("{error:#}").contains("footer.showBranch"),
                "{error:#}"
            );
            let report = error.downcast_ref::<BatchReport>().unwrap();
            assert_eq!(report.stats().changed_count(), 0);
            assert_eq!(report.stats().failed_count(), 1);
            assert_eq!(report.not_attempted_count(), 0);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }
        let contents = std::fs::read_to_string(&path).unwrap();
        assert_eq!(contents, before);
        match format {
            SettingsFormat::Json => {
                let mut document: serde_json::Value = serde_json::from_str(&contents).unwrap();
                assert_eq!(
                    document,
                    serde_json::json!({"model":"old","footer":false,"unmanaged":"keep"})
                );
                document["footer"] = serde_json::json!({});
                std::fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
            }
            SettingsFormat::Toml => {
                let mut document: toml::Table = toml::from_str(&contents).unwrap();
                assert_eq!(document["model"].as_str(), Some("old"));
                assert_eq!(document["footer"].as_bool(), Some(false));
                assert_eq!(document["unmanaged"].as_str(), Some("keep"));
                assert_eq!(document.len(), 3);
                document.remove("footer");
                std::fs::write(&path, toml::to_string(&document).unwrap()).unwrap();
            }
        }

        let result = task.run(&ctx).expect("retry after repairing parent value");
        assert_eq!(task_batch(&result).changed_count(), 1);
        assert_eq!(task_batch(&result).already_ok_count(), 0);
        let converged = std::fs::read(&path).unwrap();
        let repeated = task.run(&ctx).expect("repeat converged settings");
        assert_eq!(task_batch(&repeated).changed_count(), 0);
        assert_eq!(task_batch(&repeated).already_ok_count(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), converged);
    }
}

#[test]
fn concurrent_batches_preserve_all_keys_in_shared_documents() {
    let home = tempfile::tempdir().unwrap();
    let ctx = make_linux_context(home.path().into(), None)
        .with_home(home.path().into())
        .with_parallel(true);
    let tasks: Vec<_> = (0..2)
        .map(|batch| {
            let settings = (0..16)
                .flat_map(|key| {
                    [AgentHarness::Copilot, AgentHarness::Codex].map(|target| AgentSetting {
                        target,
                        segments: vec![
                            "fixture".into(),
                            format!("batch{batch}"),
                            format!("key{key}"),
                        ],
                        value: toml::Value::Integer(key),
                    })
                })
                .collect();
            ConfigureAgentSettings::new(ConfigHandle::new(settings))
        })
        .collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = tasks
            .iter()
            .map(|task| {
                let ctx = &ctx;
                scope.spawn(move || task.run(ctx))
            })
            .collect();
        for handle in handles {
            assert_eq!(
                task_batch(&handle.join().unwrap().unwrap()).changed_count(),
                2
            );
        }
    });
    for task in tasks {
        let result = task.run(&ctx).unwrap();
        assert_eq!(task_batch(&result).already_ok_count(), 2);
    }
}

#[test]
fn invalid_desired_settings_fail_before_any_document_is_changed() {
    for invalid in [
        AgentSetting {
            target: AgentHarness::Copilot,
            segments: vec!["footer".into()],
            value: toml::from_str::<toml::Table>("showBranch = false")
                .unwrap()
                .into(),
        },
        AgentSetting {
            target: AgentHarness::Copilot,
            segments: vec!["another".into()],
            value: toml::Value::Float(f64::INFINITY),
        },
    ] {
        let home = tempfile::tempdir().unwrap();
        let ctx = make_linux_context(home.path().into(), None).with_home(home.path().into());
        let task = ConfigureAgentSettings::new(ConfigHandle::new(vec![
            AgentSetting {
                target: AgentHarness::Copilot,
                segments: vec!["footer".into(), "showBranch".into()],
                value: true.into(),
            },
            invalid,
        ]));
        assert!(task.run(&ctx).is_err());
        assert!(!home.path().join(".copilot").exists());
    }
}

#[test]
fn malformed_paths_reject_the_whole_batch_in_preview_and_apply() {
    for bad_segments in [
        vec![],
        vec![String::new()],
        vec![" ".into()],
        vec![String::new(), "a".into()],
        vec!["a".into(), String::new()],
        vec!["a".into(), String::new(), "b".into()],
    ] {
        for dry_run in [false, true] {
            let home = tempfile::tempdir().unwrap();
            let path = home.path().join(".copilot/settings.json");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "{\"unmanaged\":true}\n").unwrap();
            let ctx = make_linux_context(home.path().into(), None)
                .with_home(home.path().into())
                .with_dry_run(dry_run);
            let settings = vec![
                AgentSetting {
                    target: AgentHarness::Copilot,
                    segments: vec!["valid".into()],
                    value: true.into(),
                },
                AgentSetting {
                    target: AgentHarness::Copilot,
                    segments: bad_segments.clone(),
                    value: true.into(),
                },
            ];
            assert!(
                ConfigureAgentSettings::new(ConfigHandle::new(settings))
                    .run(&ctx)
                    .is_err()
            );
            assert_eq!(
                std::fs::read_to_string(path).unwrap(),
                "{\"unmanaged\":true}\n"
            );
        }
    }
}
