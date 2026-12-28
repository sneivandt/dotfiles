//! Converge only declared Copilot App preferences, never the database file itself.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde::Deserialize;

use crate::domains::ai::config::agent_settings::AgentSetting;
use crate::domains::ai::copilot_app::copilot_app_db_path;
use crate::engine::{
    AccessClaim, Context, PlannedResource, PlannedState, Resource, ResourceChange, ResourceResult,
    apply_discovered,
};
use crate::infra::exec::{CommandSpec, Executor};

#[derive(Debug)]
pub(crate) struct CopilotAppSettings {
    destination: PathBuf,
    path: PathBuf,
    python: &'static str,
    executor: Arc<dyn Executor>,
    desired: BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
pub(crate) struct AppPlan {
    baseline: String,
    changes: Vec<String>,
}

impl CopilotAppSettings {
    pub(crate) fn new(
        ctx: &Context,
        python: &'static str,
        path: PathBuf,
        settings: &[&AgentSetting],
    ) -> Result<Self> {
        let mut desired = BTreeMap::new();
        for setting in settings {
            let key = setting.display_key();
            let mut value = setting.value.clone();
            if key == "workspace.storageLocation"
                && let Some(relative) = value.as_str().and_then(|s| s.strip_prefix("~/"))
            {
                let location = ctx.home().join(relative);
                value = location
                    .to_str()
                    .context("workspace path is not UTF-8")?
                    .into();
            }
            desired.insert(key, value);
        }
        Ok(Self {
            destination: copilot_app_db_path(ctx),
            path,
            python,
            executor: ctx.executor_arc(),
            desired,
        })
    }

    fn run(&self, baseline: Option<&str>) -> ResourceResult<AppPlan> {
        if crate::infra::fs::canonicalize(&self.destination)? != self.path {
            return Err(anyhow::anyhow!("Copilot App database destination changed; retry").into());
        }
        let mut command = CommandSpec::new(self.python)
            .args(&["-I", "-c", include_str!("copilot_app.py")])
            .arg(&self.path)
            .arg(serde_json::to_string(&self.desired).context("encoding app preferences")?)
            .redact_arguments();
        if let Some(baseline) = baseline {
            command = command.arg(baseline);
        }
        let result = self.executor.execute(command)?;
        Ok(serde_json::from_str(&result.stdout).context("invalid Copilot App settings result")?)
    }
}

impl Resource for CopilotAppSettings {
    fn access_claims(&self) -> Vec<AccessClaim> {
        vec![AccessClaim::exclusive(
            "agent-settings-document",
            self.path.as_os_str(),
        )]
    }

    fn description(&self) -> String {
        format!(
            "{} ({} managed preferences)",
            self.path.display(),
            self.desired.len()
        )
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        apply_discovered(self)
    }
}

impl PlannedResource for CopilotAppSettings {
    type Plan = AppPlan;

    fn discover(&self) -> ResourceResult<PlannedState<Self::Plan>> {
        let plan = self.run(None)?;
        Ok(if plan.changes.is_empty() {
            PlannedState::Correct
        } else {
            PlannedState::Incorrect {
                current: "managed Copilot App preferences differ".into(),
                plan,
            }
        })
    }

    fn dry_run_preview_plan(&self, plan: &Self::Plan) -> Option<Vec<String>> {
        Some(
            plan.changes
                .iter()
                .map(|key| format!("copilot-app:{key}"))
                .collect(),
        )
    }

    fn pre_apply_warning_plan(&self, plan: &Self::Plan) -> ResourceResult<Option<String>> {
        let sensitive = plan.changes.iter().any(|key| {
            key == "sessions.permissionMode"
                || key.starts_with("sessions.lifecycle.")
                || key.starts_with("confirmations.")
        });
        Ok(sensitive.then(|| {
            "Changing Copilot App permissions, confirmations or session retention. \
             These preferences can allow unattended actions or automatic deletion."
                .into()
        }))
    }

    fn apply_plan(&self, plan: Self::Plan) -> ResourceResult<ResourceChange> {
        self.run(Some(&plan.baseline))?;
        for key in plan.changes {
            tracing::debug!("configured copilot-app:{key}");
        }
        Ok(ResourceChange::Applied)
    }
}
