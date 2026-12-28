use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use crate::engine::Task;
use crate::infra::exec::{ExecError, ExecResult, MockExecutor};
use crate::test_helpers::{assert_task_changed, assert_task_ok, task_unmet};

use super::super::test_fixture::{
    ApmRun, INSTALL, PREVIEW_UPDATE, UPDATE, make_context_with_home,
    make_home_context_with_executor, make_windows_cowork_context, update_task,
    write_copilot_app_db, write_current_manifest_and_lock, write_home_fragment,
};
use super::DesiredApmWorkflows;
use crate::engine::Context;

use super::lockfile::parse_deployed_workflow_ids;
use super::outcome::{
    FixupExecution, FixupFailure, FixupOutcome, decide_fixup_outcome, interpret_fixup_result,
    report_fixup_execution,
};
use super::scripts::{
    WORKFLOW_AUTOPILOT_SCRIPT, WORKFLOW_DESIRED_IDS_SCRIPT, WORKFLOW_PRESENT_IDS_SCRIPT,
    build_workflow_script_args, parse_autopilot_result, parse_desired_ids,
};

#[test]
fn report_fixup_execution_logs_outcomes_and_failures() {
    use crate::infra::logging::MsgKind;
    use crate::test_helpers::CapturingOutput;
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let log = Arc::new(CapturingOutput::default());
    let log_clone = Arc::clone(&log);
    let log_handle: Arc<dyn crate::infra::logging::Log> = log_clone;
    let ctx = Context::from_raw(
        dir.path().to_path_buf(),
        None,
        crate::infra::platform::Platform::new(crate::infra::platform::Os::Linux, false),
        log_handle,
        Arc::new(MockExecutor::new()),
        dir.path().to_path_buf(),
        crate::engine::ContextOpts::default(),
    );

    report_fixup_execution(
        &ctx,
        FixupExecution::Completed {
            outcome: FixupOutcome::Set(2),
            stdout: "SET 2\n".into(),
        },
    );
    report_fixup_execution(&ctx, FixupExecution::Failed(FixupFailure::DatabaseLocked));
    report_fixup_execution(
        &ctx,
        FixupExecution::Failed(FixupFailure::WorkflowsTableMissing),
    );
    report_fixup_execution(
        &ctx,
        FixupExecution::Failed(FixupFailure::SchemaDrift("bad col".into())),
    );
    report_fixup_execution(
        &ctx,
        FixupExecution::Failed(FixupFailure::Other("boom".into())),
    );

    let infos = log.messages_of(MsgKind::Info);
    assert!(
        infos
            .iter()
            .any(|m| m.contains("restore 2 apm workflow(s)")),
        "{infos:?}"
    );
    let warns = log.messages_of(MsgKind::Warn);
    for expected in [
        "is locked",
        "workflows table is missing",
        "bad col",
        "autopilot fixup failed: boom",
    ] {
        assert!(
            warns.iter().any(|m| m.contains(expected)),
            "missing {expected:?} in {warns:?}"
        );
    }
}

#[test]
fn snapshot_desired_workflows_handles_missing_table_and_query_errors() {
    let dir = tempfile::tempdir().unwrap();
    write_copilot_app_db(dir.path());
    let lock = "dependencies:\n  - name: local\n    deployed_files:\n      - copilot-app-db://workflows/wf-1\n";
    std::fs::create_dir_all(dir.path().join(".apm")).unwrap();
    std::fs::write(dir.path().join(".apm/apm.lock.yaml"), lock).unwrap();

    let mut mock_first = MockExecutor::new();
    expect_python3(&mut mock_first, 1, true);
    mock_first.expect_execute().once().return_once(|_| {
        Ok(ExecResult::failure(
            "wf-1\n",
            "sqlite3.OperationalError: no such table: workflows",
            Some(1),
        ))
    });
    let ctx_first = make_home_context_with_executor(dir.path(), mock_first);
    assert_eq!(
        super::snapshot_desired_apm_workflow_ids(&ctx_first),
        DesiredApmWorkflows::FirstInstall
    );

    let mut mock_err = MockExecutor::new();
    expect_python3(&mut mock_err, 1, true);
    mock_err
        .expect_execute()
        .once()
        .return_once(|_| Ok(ExecResult::failure("wf-1\n", "database is locked", Some(1))));
    let ctx_err = make_home_context_with_executor(dir.path(), mock_err);
    assert_eq!(
        super::snapshot_desired_apm_workflow_ids(&ctx_err),
        DesiredApmWorkflows::Unavailable
    );
}

fn id_set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_string()).collect()
}

fn expect_python3(mock: &mut MockExecutor, times: usize, found: bool) {
    mock.expect_which()
        .with(crate::infra::exec::mock::eq("python3"))
        .times(times)
        .returning(move |_| found);
}

fn expect_python3_without_scope_probe(mock: &mut MockExecutor, times: usize) {
    expect_python3(mock, times, true);
    mock.expect_execute()
        .withf(|spec| {
            spec.arguments()
                .get(1)
                .is_some_and(|script| script == WORKFLOW_PRESENT_IDS_SCRIPT)
        })
        .never();
}

impl<'a> ApmRun<'a> {
    fn snapshot(home: &'a Path, ids: &[&str], result: ExecResult) -> Self {
        let mut run = Self::new(home, 1);
        expect_python3_without_scope_probe(&mut run.mock, 2);
        run.workflow_script(WORKFLOW_DESIRED_IDS_SCRIPT, ids, result);
        run
    }

    fn workflow_script(&mut self, script: &str, ids: &[&str], result: ExecResult) {
        let home = self.home.to_owned();
        let db = home.join(".copilot").join("data.db");
        let args: Vec<_> = ["-c", script, db.to_str().unwrap()]
            .into_iter()
            .chain(ids.iter().copied())
            .map(std::ffi::OsString::from)
            .collect();
        self.mock
            .expect_execute()
            .once()
            .in_sequence(&mut self.seq)
            .return_once(move |spec| {
                assert_eq!(spec.program(), "python3");
                assert_eq!(spec.working_dir(), Some(home.as_path()));
                assert!(!spec.is_checked());
                assert_eq!(spec.arguments(), args);
                Ok(result)
            });
    }
}

type AutopilotResultCase = (&'static str, &'static str, Option<(u64, HashSet<String>)>);

fn python_for_script_tests() -> Option<&'static str> {
    let python = ["python3", "python"].into_iter().find(|candidate| {
        std::process::Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    });
    if python.is_none() {
        assert!(
            std::env::var_os("CI").is_none()
                && std::env::var_os("DOTFILES_CHECK_STRICT").as_deref() != Some("1".as_ref()),
            "APM workflow tests require python3 or python on PATH"
        );
    }
    python
}

fn run_python_script_unchecked(python: &str, script: &str, args: &[&str]) -> std::process::Output {
    std::process::Command::new(python)
        .arg("-c")
        .arg(script)
        .args(args)
        .output()
        .expect("run python script")
}

fn run_python_script(python: &str, script: &str, args: &[&str]) -> std::process::Output {
    let output = run_python_script_unchecked(python, script, args);
    assert!(
        output.status.success(),
        "Python fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn write_local_cron_prompt(prompt: &Path, cron: Option<&str>) {
    let metadata = cron.map_or_else(String::new, |cron| format!("cron_expression: \"{cron}\"\n"));
    std::fs::write(
        prompt,
        format!("---\ninterval: manual\n{metadata}---\nFixture review prompt"),
    )
    .unwrap();
}

struct LocalCron {
    home: tempfile::TempDir,
    python: &'static str,
    prompt: PathBuf,
    db: PathBuf,
}

#[derive(Clone, Copy, Debug)]
enum WorkflowStep {
    Scope,
    Snapshot,
    Repair,
    InvalidRepair,
}

impl LocalCron {
    fn initial_db_bytes(python: &str) -> &'static [u8] {
        static TEMPLATE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        TEMPLATE.get_or_init(|| {
            let dir = tempfile::tempdir().expect("create initial db template dir");
            let db_path = dir.path().join("data.db");
            run_python_script(
                python,
                r#"
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("CREATE TABLE workflows (id TEXT PRIMARY KEY, name TEXT, prompt TEXT, mode TEXT, enabled INTEGER, interval TEXT, schedule_hour INTEGER, schedule_minute INTEGER, schedule_day INTEGER, next_run_at TEXT, cron_expression TEXT)")
con.executemany(
    "INSERT INTO workflows VALUES (?, 'Review', 'prompt', 'interactive', 0, 'manual', 9, 0, 1, NULL, NULL)",
    [("apm--_local--fixture--review",), ("apm--foreign--fixture--review",)],
)
con.commit()
"#,
                &[db_path.to_str().unwrap()],
            );
            std::fs::read(&db_path).expect("read initial db template")
        })
    }

    fn converged_db_bytes(python: &str) -> &'static [u8] {
        static TEMPLATE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        TEMPLATE.get_or_init(|| {
            let dir = tempfile::tempdir().expect("create converged db template dir");
            let db_path = dir.path().join("data.db");
            std::fs::write(&db_path, Self::initial_db_bytes(python)).unwrap();
            run_python_script(
                python,
                WORKFLOW_AUTOPILOT_SCRIPT,
                &[
                    db_path.to_str().unwrap(),
                    "--cron-schedules",
                    r#"{"apm--_local--fixture--review":"15 7,11,15 * * 1-5"}"#,
                    "apm--_local--fixture--review",
                ],
            );
            std::fs::read(&db_path).expect("read converged db template")
        })
    }

    fn with_db_bytes(python: &'static str, db_bytes: &[u8]) -> Self {
        let home = tempfile::tempdir().expect("create cron fixture home");
        let prompts = home
            .path()
            .join(".apm")
            .join("plugins")
            .join("fixture")
            .join(".apm")
            .join("prompts");
        std::fs::create_dir_all(&prompts).unwrap();
        let prompt = prompts.join("review.prompt.md");
        write_local_cron_prompt(&prompt, Some("15 7,11,15 * * 1-5"));
        std::fs::write(
            home.path().join(".apm").join("apm.lock.yaml"),
            "dependencies:\n- local_path: ~/.apm/plugins/fixture\n  deployed_files:\n  \
         - copilot-app-db://workflows/apm--_local--fixture--review\n  \
         - copilot-app-db://workflows/apm--_local--fixture--removed\n",
        )
        .unwrap();
        std::fs::create_dir(home.path().join(".copilot")).unwrap();
        let db_path = home.path().join(".copilot").join("data.db");
        std::fs::write(&db_path, db_bytes).unwrap();

        Self {
            home,
            python,
            prompt,
            db: db_path,
        }
    }

    fn new() -> Option<Self> {
        let python = python_for_script_tests()?;
        Some(Self::with_db_bytes(python, Self::initial_db_bytes(python)))
    }

    fn converged() -> Option<Self> {
        let python = python_for_script_tests()?;
        Some(Self::with_db_bytes(
            python,
            Self::converged_db_bytes(python),
        ))
    }

    fn row(&self) -> serde_json::Value {
        let output = run_python_script(
            self.python,
            r#"
import json, sqlite3, sys
from datetime import datetime
con = sqlite3.connect(sys.argv[1])
row = con.execute(
    "SELECT mode, enabled, interval, cron_expression, next_run_at FROM workflows WHERE id=?",
    ("apm--_local--fixture--review",),
).fetchone()
if row[3]:
    next_local = datetime.fromisoformat(row[4].replace("Z", "+00:00")).astimezone()
    fields = row[3].split()
    assert next_local > datetime.now().astimezone(), row
    assert next_local.minute == int(fields[0]), row
    assert next_local.hour in {int(hour) for hour in fields[1].split(",")}, row
    assert next_local.isoweekday() <= 5, row
print(json.dumps(row))
assert con.execute(
    "SELECT mode, enabled, cron_expression, next_run_at FROM workflows WHERE id=?",
    ("apm--foreign--fixture--review",),
).fetchone() == ("interactive", 0, None, None)
"#,
            &[self.db.to_str().unwrap()],
        );

        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Each operation looks up Python once. With stale sources it also probes
    /// the surviving rows before running the requested snapshot or repair.
    fn context(&self, scope_first: bool, steps: &[WorkflowStep]) -> Context {
        use WorkflowStep::{InvalidRepair, Repair, Scope, Snapshot};
        let mut mock = MockExecutor::new();
        expect_python3(&mut mock, steps.len(), true);
        let mut seq = crate::infra::exec::mock::Sequence::new();
        for &operation in steps {
            for step in scope_first.then_some(Scope).into_iter().chain([operation]) {
                let script = match step {
                    Scope => WORKFLOW_PRESENT_IDS_SCRIPT,
                    Snapshot => WORKFLOW_DESIRED_IDS_SCRIPT,
                    Repair | InvalidRepair => WORKFLOW_AUTOPILOT_SCRIPT,
                };
                let python = self.python;
                let home = self.home.path().to_owned();
                let db = self.db.clone();
                mock.expect_execute()
                    .once()
                    .in_sequence(&mut seq)
                    .return_once(move |spec| {
                        assert_eq!(spec.program(), "python3");
                        assert_eq!(spec.working_dir(), Some(home.as_path()));
                        assert!(!spec.is_checked());
                        let args = spec.arguments();
                        assert_eq!(args[0], "-c");
                        assert_eq!(args[1], script, "unexpected workflow script for {step:?}");
                        assert_eq!(args[2], db.as_os_str());
                        let output = std::process::Command::new(python)
                            .args(args)
                            .output()
                            .unwrap();
                        assert_eq!(
                            output.status.success(),
                            !matches!(step, InvalidRepair),
                            "{step:?}: {output:?}"
                        );
                        let stdout = String::from_utf8(output.stdout).unwrap();
                        let stderr = String::from_utf8(output.stderr).unwrap();
                        Ok(if output.status.success() {
                            ExecResult::success(stdout)
                        } else {
                            ExecResult::failure(stdout, stderr, output.status.code())
                        })
                    });
            }
        }
        make_context_with_home(
            self.home.path(),
            crate::infra::platform::Platform::new(crate::infra::platform::Os::Windows, false),
            mock,
        )
    }
}

mod lock;
mod repair;
mod schedules;
mod scripts;
