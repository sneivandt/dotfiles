//! APM install task: merge fragments, write the generated manifest, and
//! delegate user-scope convergence to APM.

use std::path::PathBuf;

use anyhow::Result;

use super::commands::{ApmCommand, ApmCommandResult, run_apm_invocation};
use super::cowork::needs_legacy_cowork_cleanup;
use super::fragments::{discover_effective_fragment_files, merge_fragments};
use super::managed_targets::ManagedTargets;
use super::manifest::{
    describe_lock_changes, merged_manifest_needs_write, read_lock_snapshot, write_merged_manifest,
};
use super::skip;
use super::targets::missing_apm_reason;
use super::update::describe_update_plan;
use super::{ApmFragmentSource, InactiveApmFragments};
use crate::engine::{
    Context, ItemOutcome, Requirement, RequirementStage, RequirementState, Task, TaskMeta,
    TaskResult, TaskStats, process_requirement,
};
use crate::infra::ConfigHandle;
use crate::infra::logging::OutputExt as _;

/// Select the native APM operation for an install command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApmPackageMode {
    /// Converge the locked dependency graph without advancing refs.
    Install,
    /// Advance eligible refs and converge the resulting dependency graph.
    UpdatePins,
}

impl ApmPackageMode {
    const fn command(self) -> ApmCommand {
        match self {
            Self::Install => ApmCommand::Install,
            Self::UpdatePins => ApmCommand::Update,
        }
    }
}

/// Converge AI plugin manifests via Microsoft APM.
///
/// The generated manifest remains dotfiles-owned because public and private
/// fragments must be merged. APM owns dependency resolution, local-source
/// integrity, deployment convergence, and stale/orphan cleanup.
#[derive(Debug)]
pub(crate) struct InstallApmPackages {
    fragments: ConfigHandle<Vec<ApmFragmentSource>>,
    inactive: Option<ConfigHandle<InactiveApmFragments>>,
    mode: ApmPackageMode,
}

impl InstallApmPackages {
    /// Create the task with the managed symlink configuration that supplies APM
    /// fragments.
    #[must_use]
    pub(crate) const fn new(
        fragments: ConfigHandle<Vec<ApmFragmentSource>>,
        mode: ApmPackageMode,
    ) -> Self {
        Self {
            fragments,
            mode,
            inactive: None,
        }
    }

    pub(crate) fn with_inactive_fragments(
        mut self,
        fragments: ConfigHandle<InactiveApmFragments>,
    ) -> Self {
        self.inactive = Some(fragments);
        self
    }

    fn inactive_fragments(&self) -> Result<&[ApmFragmentSource]> {
        self.inactive
            .as_ref()
            .map_or(Ok(&[]), |handle| handle.get().sources())
    }
}

impl Task for InstallApmPackages {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("APM packages").with_selector("apm")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        apm_task_should_run(ctx, self.fragments.get(), self.inactive_fragments())
    }

    fn ordering_requirements(&self) -> Vec<Requirement<'_>> {
        vec![environment_requirement(self.mode).without_evidence()]
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let inactive = self.inactive_fragments()?;
        process_requirement(ctx, &environment_requirement(self.mode), |targets| {
            let _lock = if ctx.dry_run() {
                None
            } else {
                Some(crate::infra::run_lock::RunLock::acquire_path(
                    &ctx.home().join(".apm").join(".dotfiles-run.lock"),
                    "APM packages",
                )?)
            };
            let fragments =
                discover_effective_fragment_files(ctx.home(), self.fragments.get(), inactive)?;
            if fragments.is_empty() {
                return Ok(skip("no manifest fragments found under ~/.apm/config/"));
            }

            let plan = ApmInstallPlan::build(ctx, &fragments, self.mode, targets)?;
            if ctx.dry_run() {
                return plan.preview(ctx);
            }
            plan.apply(ctx)
        })
    }
}

fn environment_requirement(mode: ApmPackageMode) -> Requirement<'static, ManagedTargets> {
    Requirement::new("apm-environment", move |ctx, stage| {
        // Install previews render a local plan without invoking APM. Ordering
        // proof and pin-update previews still require the executable.
        if (stage != RequirementStage::Preview || mode == ApmPackageMode::UpdatePins)
            && !ctx.which("apm")
        {
            return Ok(RequirementState::unsatisfied(missing_apm_reason(ctx)));
        }
        Ok(RequirementState::Satisfied(ManagedTargets::detect(ctx)?))
    })
}

#[derive(Debug)]
struct ApmInstallPlan {
    targets: ManagedTargets,
    fragment_count: usize,
    manifest_path: PathBuf,
    lock_path: PathBuf,
    merged: String,
    manifest_needs_write: bool,
    mode: ApmPackageMode,
}

impl ApmInstallPlan {
    fn build(
        ctx: &Context,
        fragments: &[PathBuf],
        mode: ApmPackageMode,
        targets: ManagedTargets,
    ) -> Result<Self> {
        let apm_dir = ctx.home().join(".apm");
        let manifest_path = apm_dir.join("apm.yml");
        let lock_path = apm_dir.join("apm.lock.yaml");
        let merged = merge_fragments(fragments)?;
        let manifest_needs_write = merged_manifest_needs_write(&manifest_path, &merged)?;
        Ok(Self {
            targets,
            fragment_count: fragments.len(),
            manifest_path,
            lock_path,
            merged,
            manifest_needs_write,
            mode,
        })
    }

    fn preview(&self, ctx: &Context) -> Result<TaskResult> {
        let mut stats = TaskStats::new();
        if needs_legacy_cowork_cleanup(&self.lock_path)? {
            ctx.log().action(
                "remove",
                "legacy Cowork deployment records",
                true,
                "remove legacy Cowork deployment records from ~/.apm/apm.lock.yaml",
            );
            stats.record(ItemOutcome::Changed);
        }
        if self.manifest_needs_write {
            let subject = format!("{} APM manifest fragment(s)", self.fragment_count);
            ctx.log().action(
                "merge",
                &subject,
                true,
                &format!("merge {subject} into {}", self.manifest_path.display()),
            );
            stats.record(ItemOutcome::Changed);
        } else if self.mode == ApmPackageMode::UpdatePins {
            let result = match run_apm_invocation(
                ctx,
                ApmCommand::Update,
                &["update", "-g", "--dry-run"],
            )? {
                ApmCommandResult::Success(result) => result,
                ApmCommandResult::AuthSkipped(reason) => return Ok(TaskResult::unmet(reason)),
            };
            let Some(plan) = describe_update_plan(&result.stdout) else {
                return Ok(TaskResult::unmet(
                    "could not interpret the APM update plan; rerun with --verbose for details",
                ));
            };
            for (verb, subject) in plan {
                ctx.log()
                    .action(verb, &subject, true, &format!("{verb} {subject}"));
                stats.record(ItemOutcome::Changed);
            }
        }
        if stats.changed_count() == 0 {
            return Ok(TaskResult::Ok);
        }
        Ok(stats.finish())
    }

    fn apply(&self, ctx: &Context) -> Result<TaskResult> {
        let lock_before = read_lock_snapshot(&self.lock_path)?;
        let target_snapshot = self.targets.snapshot(ctx);

        if self.manifest_needs_write {
            write_merged_manifest(&self.manifest_path, &self.merged)?;
        }

        let command = self.targets.run_apm_command(ctx, self.mode.command());
        // A later target can fail after APM reset Copilot App workflows.
        // Restore retained policy before propagating any convergence failure.
        let repair = target_snapshot.finish(ctx);
        if (command.is_err()
            || matches!(&command, Ok(result) if matches!(&result.outcome, ApmCommandResult::AuthSkipped(_))))
            && let Err(error) = &repair
        {
            ctx.log()
                .warn(format!("workflow repair also failed: {error:#}"));
        }
        let command = command?;
        if let ApmCommandResult::AuthSkipped(reason) = command.outcome {
            return Ok(TaskResult::unmet(reason));
        }
        let repair = repair?;
        if let super::autopilot::WorkflowRepair::Unmet(reason) = repair {
            return Ok(TaskResult::unmet(reason));
        }
        let autopilot_changed = repair == super::autopilot::WorkflowRepair::Changed;

        let lock_after = read_lock_snapshot(&self.lock_path)?;
        let lock_changed = lock_before != lock_after;
        let dependency_changes =
            describe_lock_changes(lock_before.as_deref(), lock_after.as_deref());
        for (verb, subject) in &dependency_changes {
            ctx.log()
                .action(verb, subject, false, &format!("{verb} {subject}"));
        }
        if self.manifest_needs_write {
            ctx.log().action(
                "update",
                "generated APM manifest",
                false,
                "update generated APM manifest",
            );
        }
        if lock_changed && dependency_changes.is_empty() {
            ctx.log()
                .action("update", "APM lock state", false, "update APM lock state");
        }

        let changed =
            self.manifest_needs_write || lock_changed || autopilot_changed || command.changed;
        if changed {
            let message = match (
                dependency_changes.is_empty(),
                self.mode,
                self.manifest_needs_write,
            ) {
                (true, ApmPackageMode::UpdatePins, false) => "updated APM deployments".to_string(),
                (true, _, _) => "updated APM configuration".to_string(),
                (false, mode, _) => {
                    let verb = match mode {
                        ApmPackageMode::Install => "changed",
                        ApmPackageMode::UpdatePins => "updated",
                    };
                    dependency_summary(verb, dependency_changes.len())
                }
            };
            let summary = match self.mode {
                ApmPackageMode::Install => "APM change summary",
                ApmPackageMode::UpdatePins => "APM update summary",
            };
            ctx.log().trace(format!("{summary}: {message}"));
            Ok(TaskStats::changed_with_message(message).finish())
        } else {
            ctx.log()
                .debug("agent packages and deployments already current");
            Ok(TaskResult::Ok)
        }
    }
}

fn dependency_summary(verb: &str, count: usize) -> String {
    let noun = if count == 1 { "package" } else { "packages" };
    format!("{verb} {count} agent {noun}")
}

/// Whether an APM task should run on this machine.
fn apm_task_should_run(
    ctx: &Context,
    fragments: &[ApmFragmentSource],
    inactive: Result<&[ApmFragmentSource]>,
) -> bool {
    let discovered = inactive.and_then(|inactive_sources| {
        discover_effective_fragment_files(ctx.home(), fragments, inactive_sources)
    });
    match discovered {
        Ok(effective_fragments) => !effective_fragments.is_empty(),
        Err(err) => {
            ctx.log().warn(format!(
                "could not inspect APM fragments; task will run: {err:#}"
            ));
            true
        }
    }
}
