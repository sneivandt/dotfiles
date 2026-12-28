//! Task: configure supported agent harness settings.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::domains::ai::config::agent_settings::{AgentHarness, AgentSetting, validate};
use crate::domains::ai::copilot_app::{AppDbProbe, probe_app_db};
use crate::domains::ai::resources::agent_settings::{
    AgentSettingResource, AgentSettingsDocument, SettingsFormat,
};
use crate::domains::ai::resources::copilot_app::CopilotAppSettings;
use crate::engine::{
    BatchReport, Context, ProcessOpts, Task, TaskMeta, TaskResult, TaskStats,
    run_planned_resource_task,
};
use crate::infra::ConfigHandle;
use crate::infra::logging::OutputExt as _;

/// Configure agent harness settings from `agent-settings.toml`.
///
/// Managed keys in each user settings document converge in one transaction
/// without disturbing unmanaged keys. Resolved document access claims serialize
/// aliases while independent documents can overlap. Contradictory values
/// for the same harness/key are rejected before any document is changed.
#[derive(Debug)]
pub(crate) struct ConfigureAgentSettings {
    config: ConfigHandle<Vec<AgentSetting>>,
}

impl ConfigureAgentSettings {
    /// Create the task with a handle to its configuration slice.
    #[must_use]
    pub(crate) const fn new(config: ConfigHandle<Vec<AgentSetting>>) -> Self {
        Self { config }
    }
}

const NAME: &str = "Agent settings";

impl ConfigureAgentSettings {
    fn resource(setting: &AgentSetting, ctx: &Context) -> Result<AgentSettingResource> {
        let (format, path) = target_document(setting.target, ctx.home(), ctx.env().as_ref())?;
        Ok(AgentSettingResource::new(
            setting.target.name().to_string(),
            setting.segments.clone(),
            setting.value.clone(),
            format,
            path,
        ))
    }
}

fn target_document(
    target: AgentHarness,
    home: &Path,
    env: &dyn crate::infra::env::Env,
) -> Result<(SettingsFormat, PathBuf)> {
    Ok(match target {
        AgentHarness::Copilot => (
            SettingsFormat::Json,
            home.join(".copilot").join("settings.json"),
        ),
        AgentHarness::CopilotApp => anyhow::bail!("Copilot App preferences require a database"),
        AgentHarness::Codex => {
            let directory = match env.var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
                Some(value) => {
                    let path = PathBuf::from(value);
                    anyhow::ensure!(path.is_absolute(), "CODEX_HOME must be an absolute path");
                    path
                }
                None => home.join(".codex"),
            };
            (SettingsFormat::Toml, directory.join("config.toml"))
        }
    })
}

impl Task for ConfigureAgentSettings {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("agent-settings")
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let settings = self.config.get();
        if let Some(conflict) = validate(settings)
            .iter()
            .find(|diagnostic| diagnostic.severity == crate::infra::config::Severity::Error)
        {
            anyhow::bail!("{}: {}", conflict.item, conflict.message);
        }
        let (app, files): (Vec<_>, Vec<_>) = settings
            .iter()
            .partition(|setting| setting.target == AgentHarness::CopilotApp);
        let resources = files
            .into_iter()
            .map(|setting| Self::resource(setting, ctx))
            .collect::<Result<Vec<_>>>()?;
        let documents = AgentSettingsDocument::group(resources)?;
        let opts = ProcessOpts::strict("configure");
        if app.is_empty() {
            return run_planned_resource_task(ctx, documents, &opts);
        }
        let app = match probe_app_db(ctx) {
            AppDbProbe::Ready { python, db_str } => {
                let path = crate::infra::fs::canonicalize(Path::new(&db_str))?;
                anyhow::ensure!(
                    documents.iter().all(|doc| doc.path() != path),
                    "a settings document aliases the Copilot App database"
                );
                Some(CopilotAppSettings::new(ctx, python, path, &app)?)
            }
            AppDbProbe::DbMissing { path } => {
                ctx.debug_fmt(|| format!("omitting Copilot App preferences: {path} is missing"));
                return run_planned_resource_task(ctx, documents, &opts);
            }
            AppDbProbe::PythonMissing => None,
            AppDbProbe::DbStatError { path, error } => {
                anyhow::bail!("cannot inspect Copilot App database {path}: {error}")
            }
            AppDbProbe::DbPathNotUtf8 { path } => {
                anyhow::bail!("Copilot App database path is not valid UTF-8: {path}")
            }
        };
        let mut stats = if documents.is_empty() {
            TaskStats::new()
        } else {
            let result = run_planned_resource_task(ctx, documents, &opts)?;
            let TaskResult::Batch(stats) = result else {
                return Ok(result);
            };
            stats
        };
        let Some(app) = app else {
            let reason = "Copilot App preferences require python3 or python on PATH";
            ctx.log().warn(reason);
            return Ok(stats.with_unmet(1).with_message(reason).finish());
        };
        match run_planned_resource_task(ctx, vec![app], &opts) {
            Ok(TaskResult::Batch(app_stats)) => {
                stats.merge(&app_stats);
                Ok(stats.finish())
            }
            Err(mut error) => {
                if let Some(report) = error.downcast_mut::<BatchReport>() {
                    report.merge_stats(&stats);
                }
                Err(error)
            }
            other => other,
        }
    }
}

#[cfg(test)]
#[path = "tests/agent_settings.rs"]
mod tests;
