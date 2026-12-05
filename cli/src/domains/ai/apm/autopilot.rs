//! Copilot App workflow autopilot fixup for APM-managed workflows.
//!
//! After `apm install` rewrites workflow rows secure-by-default, this module
//! re-asserts *only the workflows this dotfiles install deployed* to autopilot
//! and enabled, and decides, via a ground-truth pre/post snapshot, whether
//! anything actually changed so that steady-state runs stay quiet.
//!
//! # Scoping to dotfiles-deployed workflows
//!
//! APM's `apm--<owner>--<pkg>--<prompt>` id namespace is shared by *every*
//! apm-deployed workflow on the machine, regardless of which manifest or
//! project deployed it, so a blanket `id GLOB 'apm--*'` update would also flip
//! workflows a user installed through an unrelated `apm install` to autopilot +
//! enabled -- silently arming foreign automations to run on a schedule.  To
//! avoid that, the fixup reads the exact set of workflow ids this install
//! deployed from APM's lockfile (`~/.apm/apm.lock.yaml`), where each deployed
//! workflow is recorded as a `copilot-app-db://workflows/<id>` entry under its
//! dependency's `deployed_files`, and scopes state updates to that id set.
//! Duplicate cleanup additionally recognizes an `unknown`-owner legacy id
//! only when its package/prompt suffix and definition match a managed `_local`
//! workflow. Equal definitions under other ids do not establish ownership. When
//! the lockfile lists no workflows (the common case: the deps ship only
//! agents/skills) or is missing, the fixup does nothing.
//!
//! The global lockfile is authoritative here: this task regenerates
//! `~/.apm/apm.yml` from the repo's fragments and runs `apm install -g`
//! immediately before the fixup, so the lockfile records this task's managed
//! deployments, including any retained state after a partial failure. Workflows
//! dropped from the manifest fall out of the lockfile and are intentionally left
//! untouched rather than disabled.
//!
//! # Retirement criteria
//!
//! This compatibility adapter exists only while upstream APM resets managed
//! Copilot App workflows to `interactive`/`enabled=0`, omits local custom cron
//! schedules, leaves `next_run_at` unarmed, or leaves duplicate rows across
//! reinstalls. Do not remove it on a version bump alone: inspect upstream APM
//! and prove in isolated fixtures that native `apm install -g` preserves
//! autopilot mode, enabled state, custom cron expressions, armed schedules,
//! and duplicate-free workflow rows without touching foreign workflows.

use std::collections::HashSet;

use anyhow::Result;

use crate::engine::Context;
use crate::infra::exec::{CommandSpec, ExecResult};

mod db;
mod lockfile;
mod outcome;
mod schedules;
mod scripts;

use db::{WorkflowDbProbe, probe_workflow_db};
use lockfile::read_deployed_workflow_ids;
use outcome::{FixupExecution, FixupOutcome, interpret_fixup_result, report_fixup_execution};
use schedules::read_source_cron_schedules;
#[cfg(test)]
pub(super) use scripts::{WORKFLOW_AUTOPILOT_SCRIPT, WORKFLOW_DESIRED_IDS_SCRIPT};
#[cfg(not(test))]
use scripts::{WORKFLOW_AUTOPILOT_SCRIPT, WORKFLOW_DESIRED_IDS_SCRIPT};
use scripts::{WORKFLOW_PRESENT_IDS_SCRIPT, build_workflow_script_args, parse_desired_ids};

fn run_workflow_script(
    ctx: &Context,
    python: &str,
    db_str: &str,
    script: &str,
    ids: &[String],
) -> Result<ExecResult> {
    let existing;
    let mut ids = ids;
    let schedules = match read_source_cron_schedules(ctx.home(), ids) {
        Ok(schedules) => schedules,
        Err(error) => {
            // Stale lock entries can outlive deleted prompts and workflow rows.
            // Probe only on source failure, avoiding an extra Python startup
            // for each snapshot/fixup when the sources are readable.
            ctx.debug_fmt(|| {
                format!("apm workflow sources: {error:#}; checking surviving workflow rows")
            });
            let scope_args =
                build_workflow_script_args(WORKFLOW_PRESENT_IDS_SCRIPT, db_str, ids, None);
            let scope = ctx.executor().execute(
                CommandSpec::new(python)
                    .args(&scope_args)
                    .current_dir(ctx.home())
                    .unchecked(),
            )?;
            if !scope.success {
                return Ok(scope);
            }
            let present = parse_desired_ids(&scope.stdout);
            existing = ids
                .iter()
                .filter(|id| present.contains(*id))
                .cloned()
                .collect::<Vec<_>>();
            if existing.len() == ids.len() {
                return Err(error);
            }
            ids = &existing;
            read_source_cron_schedules(ctx.home(), ids)?
        }
    };
    let schedules_json = if schedules.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&schedules)?)
    };
    let args = build_workflow_script_args(script, db_str, ids, schedules_json.as_deref());
    Ok(ctx.executor().execute(
        CommandSpec::new(python)
            .args(&args)
            .current_dir(ctx.home())
            .unchecked(),
    )?)
}

/// Re-assert that the Copilot App workflows *this dotfiles install deployed*
/// run on autopilot.
///
/// APM installs workflow prompts into the Copilot App's `SQLite` database
/// (`~/.copilot/data.db`) secure-by-default: every row arrives
/// `mode='interactive'` and `enabled=0`, so a freshly installed automation
/// will not fire until a human re-enables it in the App's Workflows tab.  For
/// the dotfiles-managed workflows that is undesirable -- they are meant to be
/// hands-off -- so after an `apm install` or `apm update` attempt we
/// flip exactly those rows to `mode='autopilot'` and `enabled=1`, restore
/// local source cron metadata omitted by APM, and arm their schedules.
///
/// The set of dotfiles-managed workflow ids is read fresh from
/// `~/.apm/apm.lock.yaml` (see [`lockfile::read_deployed_workflow_ids`]) -- the
/// lockfile the apm operation just updated or retained -- so workflows belonging
/// to other manifests are never touched.  When the lockfile records no
/// workflows (or is missing), there is nothing to do and the fixup returns
/// quietly.
///
/// This also runs after failed convergence because APM may have already reset the
/// workflows before a later deployment failed. If another connection holds a
/// database lock past SQLite's timeout, the repair reports the lock failure.
/// The update runs through Python's stdlib
/// `sqlite3` module so we do not need a `SQLite` binary on PATH or a Rust
/// `SQLite` dependency.
pub(super) fn apply_workflow_autopilot_fixup(
    ctx: &Context,
    pre: &DesiredApmWorkflows,
) -> Result<WorkflowRepair> {
    let Some(ids) = fixup_workflow_ids(ctx)? else {
        return Ok(WorkflowRepair::NotApplicable);
    };
    let (python, db_str) = match probe_workflow_db(ctx) {
        WorkflowDbProbe::Ready { python, db_str } => (python, db_str),
        WorkflowDbProbe::DbMissing { path } => {
            return Ok(WorkflowRepair::Unmet(format!(
                "workflow database {path} is missing; open the Copilot App to initialize it, then retry"
            )));
        }
        WorkflowDbProbe::PythonMissing => {
            return Ok(WorkflowRepair::Unmet(
                "workflow repair requires python3 or python on PATH; install Python and retry"
                    .into(),
            ));
        }
        WorkflowDbProbe::DbStatError { path, error } => {
            anyhow::bail!("cannot inspect workflow database {path}: {error}")
        }
        WorkflowDbProbe::DbPathNotUtf8 { path } => {
            anyhow::bail!("workflow database path is not valid UTF-8: {path}")
        }
    };

    ctx.debug_fmt(|| {
        format!(
            "apm compatibility adapter [copilot-app-workflow]: reconciling {} managed workflow(s) in {db_str}",
            ids.len()
        )
    });
    let result = run_workflow_script(ctx, python, &db_str, WORKFLOW_AUTOPILOT_SCRIPT, &ids)?;
    let execution = interpret_fixup_result(result, pre);
    let status = match &execution {
                FixupExecution::Completed { outcome: FixupOutcome::Set(_), .. } => Ok(WorkflowRepair::Changed),
                FixupExecution::Completed { outcome: FixupOutcome::Quiet, .. } => Ok(WorkflowRepair::Unchanged),
                FixupExecution::Completed { outcome: FixupOutcome::NoWorkflows, .. } =>
                    Ok(WorkflowRepair::Unmet("managed workflows have not been discovered by the Copilot App; open their project and retry".into())),
                FixupExecution::Completed { outcome: FixupOutcome::Unparsed, .. } => Err(anyhow::anyhow!("workflow repair returned invalid output")),
                FixupExecution::Failed(failure) => Err(anyhow::anyhow!("workflow repair failed: {failure:?}")),
            };
    report_fixup_execution(ctx, execution);
    status
}

/// Completion state of the dotfiles-owned workflow policy repair.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkflowRepair {
    /// No selected target or no deployed workflows.
    NotApplicable,
    /// The managed workflows were already correct.
    Unchanged,
    /// Managed workflow state was repaired.
    Changed,
    /// A prerequisite prevents convergence; strict completion escalates this.
    Unmet(String),
}

impl WorkflowRepair {
    #[cfg(test)]
    fn changed(&self) -> bool {
        *self == Self::Changed
    }
}
/// Read the exact workflow IDs this dotfiles-managed APM install deployed.
fn fixup_workflow_ids(ctx: &Context) -> Result<Option<Vec<String>>> {
    match read_deployed_workflow_ids(ctx)? {
        Some(ids) if !ids.is_empty() => Ok(Some(ids.into_iter().collect())),
        _ => {
            ctx.debug_fmt(|| {
                "autopilot fixup: ~/.apm/apm.lock.yaml lists no dotfiles-managed workflows; \
                 nothing to enable"
                    .to_string()
            });
            Ok(None)
        }
    }
}

/// Ground-truth snapshot of which dotfiles-managed workflows were already in
/// the desired state (`mode='autopilot'`, `enabled=1`, and an armed schedule
/// when applicable) before `apm install` mutated the Copilot App database.
///
/// Scoped to the workflow ids recorded in the *pre-install* lockfile so the
/// post-install fixup can report a real delta instead of the full set APM
/// resets secure-by-default on every run.  In the steady state the pre- and
/// post-install id sets are identical, so the delta is zero and the run stays
/// quiet.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum DesiredApmWorkflows {
    /// The pre-install desired ids were read successfully (possibly empty).
    Known(HashSet<String>),
    /// No `~/.copilot/data.db`, no `workflows` table, or no pre-install
    /// lockfile yet -- a first install, where every workflow the fixup ends up
    /// setting is a genuine change.
    FirstInstall,
    /// The snapshot could not be taken (no Python, locked db, bad UTF-8, ...).
    /// The fixup stays quiet to avoid reporting a change it cannot substantiate.
    Unavailable,
}

/// Read the set of already-desired dotfiles-managed workflow ids before
/// install.
///
/// Scopes to the workflow ids in the pre-install `~/.apm/apm.lock.yaml` so the
/// later delta is computed against the same id space the fixup will manage.
/// Best-effort and read-only: every failure path returns a non-`Known` variant
/// and logs at debug level, never warning, because a missing snapshot must not
/// produce a false "set N workflow(s)" line later.
pub(super) fn snapshot_desired_apm_workflow_ids(ctx: &Context) -> DesiredApmWorkflows {
    let ids: Vec<String> = match read_deployed_workflow_ids(ctx) {
        // No prior lockfile: nothing was managed before, so every workflow the
        // post-install fixup sets is genuinely new.
        Ok(None) => return DesiredApmWorkflows::FirstInstall,
        // A prior lockfile that deployed no workflows: nothing could have been
        // desired, so an empty known set makes any newly added workflow a real
        // change downstream.
        Ok(Some(ids)) if ids.is_empty() => return DesiredApmWorkflows::Known(HashSet::new()),
        Ok(Some(ids)) => ids.into_iter().collect(),
        Err(error) => {
            ctx.debug_fmt(|| format!("apm workflow snapshot: {error:#}"));
            return DesiredApmWorkflows::Unavailable;
        }
    };

    let (python, db_str) = match probe_workflow_db(ctx) {
        WorkflowDbProbe::Ready { python, db_str } => (python, db_str),
        WorkflowDbProbe::DbMissing { .. } => return DesiredApmWorkflows::FirstInstall,
        WorkflowDbProbe::DbStatError { path, error } => {
            ctx.debug_fmt(|| format!("apm workflow snapshot: cannot stat {path}: {error}"));
            return DesiredApmWorkflows::Unavailable;
        }
        WorkflowDbProbe::DbPathNotUtf8 { path } => {
            ctx.debug_fmt(|| {
                format!("apm workflow snapshot: database path {path} is not valid UTF-8")
            });
            return DesiredApmWorkflows::Unavailable;
        }
        WorkflowDbProbe::PythonMissing => {
            ctx.debug_fmt(|| {
                "apm workflow snapshot: neither python3 nor python found in PATH".to_string()
            });
            return DesiredApmWorkflows::Unavailable;
        }
    };

    match run_workflow_script(ctx, python, &db_str, WORKFLOW_DESIRED_IDS_SCRIPT, &ids) {
        Ok(r) if r.success => DesiredApmWorkflows::Known(parse_desired_ids(&r.stdout)),
        Ok(r) => {
            if r.stderr.contains("no such table") {
                DesiredApmWorkflows::FirstInstall
            } else {
                ctx.debug_fmt(|| {
                    format!(
                        "apm workflow snapshot: query failed (continuing): {}",
                        r.stderr.trim()
                    )
                });
                DesiredApmWorkflows::Unavailable
            }
        }
        Err(e) => {
            ctx.debug_fmt(|| format!("apm workflow snapshot: could not run {python}: {e:#}"));
            DesiredApmWorkflows::Unavailable
        }
    }
}

#[cfg(test)]
mod tests;
