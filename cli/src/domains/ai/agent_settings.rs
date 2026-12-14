//! Task: configure supported agent harness settings.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::domains::ai::config::agent_settings::{AgentHarness, AgentSetting, validate};
use crate::domains::ai::resources::agent_settings::{
    AgentSettingResource, AgentSettingsDocument, SettingsFormat,
};
use crate::engine::{Context, ProcessOpts, Task, TaskMeta, TaskResult, run_planned_resource_task};
use crate::infra::ConfigHandle;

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
        let resources = settings
            .iter()
            .map(|setting| Self::resource(setting, ctx))
            .collect::<Result<Vec<_>>>()?;
        run_planned_resource_task(
            ctx,
            AgentSettingsDocument::group(resources)?,
            &ProcessOpts::strict("configure"),
        )
    }
}

#[cfg(test)]
#[path = "tests/agent_settings.rs"]
mod tests;
