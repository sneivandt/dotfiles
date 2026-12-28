//! Agent harness settings resource.
//!
//! Manages individual keys inside JSON or TOML settings documents. Each
//! resource owns one dot-separated key path and writes only that key, preserving
//! unmanaged preferences and integration configuration.

mod toml_document;

use toml_document::{set_editable_toml, toml_value_to_json};

mod json;

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde_json::{Map, Value};

use crate::domains::ai::config::agent_settings::{format_key_path, value_is_finite};
use crate::engine::{
    AccessClaim, IntrinsicState, PlannedResource, PlannedState, Resource, ResourceChange,
    ResourceResult, ResourceState, apply_discovered,
};

/// Serialization format of an agent settings document.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum SettingsFormat {
    /// JSON object, used by GitHub Copilot CLI.
    Json,
    /// TOML table, used by `OpenAI` Codex.
    Toml,
}

/// A single key within an agent settings document.
#[derive(Debug)]
pub(crate) struct AgentSettingResource {
    target: String,
    segments: Vec<String>,
    desired_value: toml::Value,
    format: SettingsFormat,
    path: PathBuf,
}

impl AgentSettingResource {
    /// Create a new agent settings resource.
    #[must_use]
    pub(crate) const fn new(
        target: String,
        segments: Vec<String>,
        desired_value: toml::Value,
        format: SettingsFormat,
        path: PathBuf,
    ) -> Self {
        Self {
            target,
            segments,
            desired_value,
            format,
            path,
        }
    }

    pub(crate) fn display_key(&self) -> String {
        format_key_path(&self.segments)
    }

    fn change_summary<T>(&self, current: Option<&T>, as_bool: fn(&T) -> Option<bool>) -> String {
        // Both the existing document and overlay can contain arbitrary private values.
        let describe = |value| match value {
            Some(true) => "true",
            Some(false) => "false",
            None => "[redacted]",
        };
        let before = current.map_or("<missing>", |value| describe(as_bool(value)));
        let after = describe(self.desired_value.as_bool());
        let key = self.display_key();
        if before == after {
            format!("{}:{key}: updated (values redacted)", self.target)
        } else {
            format!("{}:{key}: {before} -> {after}", self.target)
        }
    }

    fn read_document_contents(&self) -> Result<String> {
        match std::fs::read_to_string(&self.path) {
            Ok(contents) => Ok(contents),
            Err(ref error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(error) => {
                Err(anyhow::Error::from(error).context(format!("reading {}", self.path.display())))
            }
        }
    }

    fn read_json_document(&self) -> Result<Value> {
        let contents = self.read_document_contents()?;
        if contents.trim().is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        serde_json::from_str::<Map<String, Value>>(&contents)
            .map(Value::Object)
            .with_context(|| format!("parsing {}", self.path.display()))
    }

    fn read_toml_document(&self) -> Result<toml::Table> {
        let contents = self.read_document_contents()?;
        if contents.trim().is_empty() {
            return Ok(toml::Table::new());
        }
        toml::from_str(&contents).with_context(|| format!("parsing {}", self.path.display()))
    }

    fn current_json_value<'document>(
        &self,
        document: &'document Value,
    ) -> Option<&'document Value> {
        if self.segments.is_empty() {
            return None;
        }
        self.segments
            .iter()
            .try_fold(document, |node, segment| node.as_object()?.get(segment))
    }

    fn current_toml_value<'document>(
        &self,
        document: &'document toml::Table,
    ) -> Option<&'document toml::Value> {
        let mut segments = self.segments.iter();
        let node = document.get(segments.next()?)?;
        segments.try_fold(node, |node, segment| node.as_table()?.get(segment))
    }

    fn state_from_json_document(&self, document: &Value) -> ResourceState {
        let desired = toml_value_to_json(&self.desired_value);
        match self.current_json_value(document) {
            Some(current) if *current == desired => ResourceState::Correct,
            Some(current) => ResourceState::Incorrect {
                current: current.to_string(),
            },
            None => ResourceState::Missing,
        }
    }

    fn state_from_toml_document(&self, document: &toml::Table) -> ResourceState {
        match self.current_toml_value(document) {
            Some(current) if *current == self.desired_value => ResourceState::Correct,
            Some(current) => ResourceState::Incorrect {
                current: current.to_string(),
            },
            None => ResourceState::Missing,
        }
    }
}

impl Resource for AgentSettingResource {
    fn access_claims(&self) -> Vec<AccessClaim> {
        vec![AccessClaim::exclusive(
            "agent-settings-document",
            self.path.as_os_str(),
        )]
    }

    fn description(&self) -> String {
        format!(
            "{}:{} = {}",
            self.target,
            self.display_key(),
            self.desired_value
        )
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        Ok(apply_document(
            std::slice::from_ref(self),
            &document_path(&self.path)?,
        )?)
    }
}

impl IntrinsicState for AgentSettingResource {
    fn current_state(&self) -> ResourceResult<ResourceState> {
        if !value_is_finite(&self.desired_value) || invalid_key(&self.segments) {
            return Ok(ResourceState::Invalid {
                reason: "settings key is empty/has an empty path segment, or value contains NaN or infinity".into(),
            });
        }
        match self.format {
            SettingsFormat::Json => {
                let document = self.read_json_document()?;
                Ok(self.state_from_json_document(&document))
            }
            SettingsFormat::Toml => {
                let document = self.read_toml_document()?;
                Ok(self.state_from_toml_document(&document))
            }
        }
    }
}

fn invalid_key(segments: &[String]) -> bool {
    segments.is_empty()
        || segments.iter().all(|segment| segment.trim().is_empty())
        || segments.iter().any(String::is_empty)
}

fn document_path(path: &Path) -> Result<PathBuf> {
    if crate::infra::fs::symlink_metadata_optional(path, "inspect settings destination")?.is_some()
    {
        crate::infra::fs::canonicalize(path)
    } else {
        let parent = path.parent().context("settings document has no parent")?;
        Ok(document_path(parent)?.join(path.file_name().context("settings document has no name")?))
    }
}

fn read_baseline(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Immutable convergence plan produced by discovering an [`AgentSettingsDocument`].
///
/// Captures the exact baseline document text observed during discovery along
/// with the merged target document so dry-run preview and apply reuse the
/// planned content without re-reading or re-merging, while apply re-verifies
/// the baseline immediately before atomic publication.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AgentSettingsPlan {
    before: Option<String>,
    serialized: String,
    changes: Vec<String>,
}

fn apply_document(settings: &[AgentSettingResource], path: &Path) -> Result<ResourceChange> {
    let Some(plan) = plan_document(settings, path)? else {
        return Ok(ResourceChange::AlreadyCorrect);
    };
    publish_document(
        settings,
        path,
        plan.before.as_deref().map(str::as_bytes),
        plan.serialized,
    )?;
    Ok(ResourceChange::Applied)
}

fn plan_document(
    settings: &[AgentSettingResource],
    path: &Path,
) -> Result<Option<AgentSettingsPlan>> {
    let before = read_baseline(path)?;
    let first = settings.first().context("settings document has no keys")?;
    for setting in settings {
        anyhow::ensure!(
            !invalid_key(&setting.segments),
            "invalid settings key '{}'",
            setting.display_key()
        );
        anyhow::ensure!(
            value_is_finite(&setting.desired_value),
            "settings value contains NaN or infinity"
        );
    }
    let before = before
        .map(|bytes| {
            String::from_utf8(bytes)
                .with_context(|| format!("decoding {} as UTF-8", path.display()))
        })
        .transpose()?;
    let contents = before.as_deref().unwrap_or_default();
    let mut changes = Vec::new();
    let mut serialized = match first.format {
        SettingsFormat::Json => {
            let Some(serialized) = json::plan(contents, settings, &mut changes)? else {
                return Ok(None);
            };
            serialized
        }
        SettingsFormat::Toml => {
            let current: toml::Table = toml::from_str(contents)?;
            let mut edits = settings
                .iter()
                .filter(|setting| {
                    setting.current_toml_value(&current) != Some(&setting.desired_value)
                })
                .peekable();
            if edits.peek().is_none() {
                return Ok(None);
            }
            let mut document = contents.parse::<toml_edit::DocumentMut>()?;
            for setting in edits {
                set_editable_toml(&mut document, setting)?;
                changes.push(
                    setting
                        .change_summary(setting.current_toml_value(&current), toml::Value::as_bool),
                );
            }
            let serialized = document.to_string();
            let updated: toml::Table = toml::from_str(&serialized)
                .with_context(|| format!("checking serialized settings for {}", path.display()))?;
            for setting in settings {
                anyhow::ensure!(
                    setting.current_toml_value(&updated) == Some(&setting.desired_value),
                    "serialized settings for {} did not preserve the desired value of '{}'",
                    path.display(),
                    setting.display_key()
                );
            }
            serialized
        }
    };
    if !serialized.ends_with('\n') {
        serialized.push('\n');
    }
    Ok(Some(AgentSettingsPlan {
        before,
        serialized,
        changes,
    }))
}

fn publish_document(
    settings: &[AgentSettingResource],
    path: &Path,
    before: Option<&[u8]>,
    serialized: String,
) -> Result<()> {
    crate::infra::fs::write_atomic_checked(path, serialized, || {
        anyhow::ensure!(
            read_baseline(path)?.as_deref() == before,
            "settings document {} changed during update; retry",
            path.display()
        );
        // Recheck each original spelling now, not against group-time evidence.
        let mut checked = HashSet::new();
        for setting in settings {
            if !checked.insert(setting.path.as_os_str()) {
                continue;
            }
            anyhow::ensure!(
                document_path(&setting.path)? == path,
                "settings destination changed during update; retry"
            );
        }
        Ok(())
    })
}

/// One transaction for all managed keys in a resolved settings document.
#[derive(Debug)]
pub(crate) struct AgentSettingsDocument {
    path: PathBuf,
    settings: Vec<AgentSettingResource>,
}

impl AgentSettingsDocument {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Group keys by filesystem destination, rejecting incompatible document formats.
    ///
    /// # Errors
    ///
    /// Returns resolution errors or conflicting format errors before any writes.
    pub(crate) fn group(settings: Vec<AgentSettingResource>) -> Result<Vec<Self>> {
        Self::group_with(settings, document_path)
    }

    fn group_with(
        settings: Vec<AgentSettingResource>,
        mut resolve: impl FnMut(&Path) -> Result<PathBuf>,
    ) -> Result<Vec<Self>> {
        let mut documents = Vec::<Self>::new();
        // Path equality normalizes some spellings; only identical OS strings
        // are guaranteed to request the same filesystem lookup.
        let mut resolved = HashMap::new();
        for setting in settings {
            let path = match resolved.entry(setting.path.as_os_str().to_owned()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(resolve(&setting.path)?),
            };
            if let Some(document) = documents.iter_mut().find(|document| document.path == *path) {
                anyhow::ensure!(
                    document
                        .settings
                        .iter()
                        .all(|other| other.segments != setting.segments
                            || other.desired_value == setting.desired_value),
                    "conflicting values for settings key '{}' in {}",
                    setting.display_key(),
                    path.display()
                );
                anyhow::ensure!(
                    document
                        .settings
                        .iter()
                        .all(|other| other.format == setting.format),
                    "incompatible settings formats share {}",
                    path.display()
                );
                document.settings.push(setting);
            } else {
                documents.push(Self {
                    path: path.clone(),
                    settings: vec![setting],
                });
            }
        }
        // A selected parent may replace an incompatible existing scalar. Apply
        // it before an agreeing descendant regardless of declaration order.
        for document in &mut documents {
            document
                .settings
                .sort_by_key(|setting| setting.segments.len());
        }
        Ok(documents)
    }
}

impl Resource for AgentSettingsDocument {
    fn access_claims(&self) -> Vec<AccessClaim> {
        vec![AccessClaim::exclusive(
            "agent-settings-document",
            self.path.as_os_str(),
        )]
    }

    fn description(&self) -> String {
        format!(
            "{} ({} managed keys)",
            self.path.display(),
            self.settings.len()
        )
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        apply_discovered(self)
    }
}

impl PlannedResource for AgentSettingsDocument {
    type Plan = AgentSettingsPlan;

    fn discover(&self) -> ResourceResult<PlannedState<Self::Plan>> {
        let Some(plan) = plan_document(&self.settings, &self.path)? else {
            return Ok(PlannedState::Correct);
        };
        Ok(if plan.before.is_none() {
            PlannedState::Missing(plan)
        } else {
            PlannedState::Incorrect {
                current: "managed settings differ".into(),
                plan,
            }
        })
    }

    fn dry_run_preview_plan(&self, plan: &Self::Plan) -> Option<Vec<String>> {
        let before_text = plan.before.as_deref().unwrap_or_default();
        let diff = crate::engine::diff::preview_diff(before_text, &plan.serialized);
        (!diff.is_empty()).then_some(diff)
    }

    fn apply_plan(&self, plan: Self::Plan) -> ResourceResult<ResourceChange> {
        publish_document(
            &self.settings,
            &self.path,
            plan.before.as_deref().map(str::as_bytes),
            plan.serialized,
        )?;
        for change in plan.changes {
            tracing::debug!("configured {change}");
        }
        Ok(ResourceChange::Applied)
    }
}

#[cfg(test)]
mod tests;
