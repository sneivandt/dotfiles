//! Agent harness settings loading.
use serde::Deserialize;
#[cfg(test)]
use std::path::Path;

use crate::infra::config::Diagnostic;
#[cfg(test)]
use crate::infra::config::category_matcher::Category;
use crate::infra::config::toml_loader;

crate::infra::config::diagnostic_codes! {
    "agent-settings";
    AGENT_SETTINGS_EMPTY_KEY => "empty-key",
    AGENT_SETTINGS_KEY_EMPTY_SEGMENT => "key-empty-segment",
    AGENT_SETTINGS_CONFLICTING_VALUES => "conflicting-values",
    AGENT_SETTINGS_NONFINITE_VALUE => "nonfinite-value",
    AGENT_SETTINGS_INVALID_APP_SETTING => "invalid-copilot-app-setting",
}

/// An agent harness with a supported user settings document.
#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub enum AgentHarness {
    /// GitHub Copilot CLI.
    Copilot,
    /// GitHub Copilot desktop app.
    CopilotApp,
    /// `OpenAI` Codex CLI, IDE extension, and desktop app agent.
    Codex,
}

impl AgentHarness {
    /// Stable configuration name for the harness.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Copilot => "copilot",
            Self::CopilotApp => "copilot-app",
            Self::Codex => "codex",
        }
    }
}

/// Format a setting key path for display and diagnostics.
///
/// Bare TOML key segments (`[A-Za-z0-9_-]+`) render unquoted; empty segments
/// or segments containing dots, whitespace, quotes, or other punctuation are
/// quoted so literal dotted segments remain distinct from nested paths.
#[must_use]
pub(crate) fn format_key_path(segments: &[String]) -> String {
    segments
        .iter()
        .map(|segment| format_segment(segment))
        .collect::<Vec<_>>()
        .join(".")
}

fn format_segment(segment: &str) -> String {
    if !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        segment.to_string()
    } else {
        toml::Value::String(segment.to_string()).to_string()
    }
}

/// A single agent settings key to converge in one harness's settings document.
///
/// `segments` holds the path segments into the JSON document (for example
/// `["footer", "showBranch"]` or `["editor.tabSize"]`) or TOML document (for
/// example `["projects", "/home/user/.dotfiles", "trust_level"]`). The value is
/// expressed in TOML and converted to JSON when the target uses JSON.
#[derive(Debug, Clone)]
pub struct AgentSetting {
    /// Harness whose user settings document owns this key.
    pub target: AgentHarness,
    /// Path segments into the settings document.
    pub segments: Vec<String>,
    /// Desired value, expressed in TOML and converted to JSON on demand.
    pub value: toml::Value,
}

impl AgentSetting {
    /// Formatted display representation of this setting's key path.
    #[must_use]
    pub fn display_key(&self) -> String {
        format_key_path(&self.segments)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HarnessSection {
    #[serde(default)]
    copilot: toml::Table,
    #[serde(default, rename = "copilot-app")]
    copilot_app: toml::Table,
    #[serde(default)]
    codex: toml::Table,
}

fn flatten_table(
    target: AgentHarness,
    prefix: &mut Vec<String>,
    table: toml::Table,
    out: &mut Vec<AgentSetting>,
) {
    for (segment, value) in table {
        prefix.push(segment);
        if let toml::Value::Table(nested) = value {
            if nested.is_empty() {
                out.push(AgentSetting {
                    target,
                    segments: prefix.clone(),
                    value: toml::Value::Table(nested),
                });
            } else {
                flatten_table(target, prefix, nested, out);
            }
        } else {
            out.push(AgentSetting {
                target,
                segments: prefix.clone(),
                value,
            });
        }
        prefix.pop();
    }
}

/// Load active agent settings for unit tests.
#[cfg(test)]
fn load(path: &Path, active_categories: &[Category]) -> anyhow::Result<Vec<AgentSetting>> {
    Ok(toml_loader::filter_by_categories(
        toml_loader::with_optional_document(path, decode)?,
        active_categories,
    ))
}

/// Decode settings once per source before deriving category views.
pub(crate) fn decode(
    document: &toml_loader::ConfigDocument<'_>,
) -> anyhow::Result<Vec<(String, Vec<AgentSetting>)>> {
    document.section_items(|section: HarnessSection| {
        let mut settings = Vec::new();
        let mut prefix = Vec::new();
        flatten_table(
            AgentHarness::Copilot,
            &mut prefix,
            section.copilot,
            &mut settings,
        );
        flatten_table(
            AgentHarness::CopilotApp,
            &mut prefix,
            section.copilot_app,
            &mut settings,
        );
        flatten_table(
            AgentHarness::Codex,
            &mut prefix,
            section.codex,
            &mut settings,
        );
        settings
    })
}

/// Find settings that cannot converge to a single value in their target document.
pub(crate) fn validate_conflicts(settings: &[AgentSetting]) -> Vec<Diagnostic> {
    let mut diagnostics = crate::infra::config::validation::Validator::new(AGENT_SETTINGS_TOML)
        .check_conflicts(
            settings,
            AGENT_SETTINGS_CONFLICTING_VALUES,
            |setting| format!("{}:{}", setting.target.name(), setting.display_key()),
            |setting| setting.value.clone(),
            |_| None,
        )
        .finish();
    for (index, setting) in settings.iter().enumerate() {
        for (previous_index, previous) in settings.iter().take(index).enumerate() {
            if setting.target == previous.target
                && (conflicting_descendant(previous, setting)
                    || conflicting_descendant(setting, previous))
            {
                let previous_key = previous.display_key();
                let setting_key = setting.display_key();
                diagnostics.push(Diagnostic::error(
                    AGENT_SETTINGS_TOML,
                    format!("{}:{setting_key}", setting.target.name()),
                    AGENT_SETTINGS_CONFLICTING_VALUES,
                    format!(
                        "conflicting parent/child settings at entry {} ({previous_key}) and entry {} ({setting_key}); keep compatible desired values",
                        previous_index.saturating_add(1),
                        index.saturating_add(1),
                    ),
                ));
            }
        }
    }
    diagnostics
}

fn conflicting_descendant(parent: &AgentSetting, child: &AgentSetting) -> bool {
    if parent.segments.is_empty() {
        return false;
    }
    let Some(suffix) = child.segments.strip_prefix(parent.segments.as_slice()) else {
        return false;
    };
    if suffix.is_empty() {
        return false;
    }
    suffix.iter().try_fold(&parent.value, |value, segment| {
        value.as_table()?.get(segment)
    }) != Some(&child.value)
}

/// JSON cannot represent nonfinite numbers, and TOML NaN cannot compare equal
/// to itself during convergence. Check nested values before any document writes.
pub(crate) fn value_is_finite(value: &toml::Value) -> bool {
    match value {
        toml::Value::Float(value) => value.is_finite(),
        toml::Value::Array(values) => values.iter().all(value_is_finite),
        toml::Value::Table(values) => values.values().all(value_is_finite),
        toml::Value::String(_)
        | toml::Value::Integer(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_) => true,
    }
}

// Unlike the public CLI files, the app database has a private, flat schema.
// Only accept known scalar preferences, never arbitrary state or metadata.
fn valid_app_setting(key: &str, value: &toml::Value) -> bool {
    match key {
        "appearance.theme.mode" | "appearance.terminal.mode" => {
            matches!(value.as_str(), Some("light" | "dark" | "system"))
        }
        "appearance.theme.name" | "workspace.storageLocation" | "sessions.permissionMode" => {
            value.as_str().is_some_and(|text| !text.trim().is_empty())
        }
        "appearance.zoom" => {
            value.as_float().is_some_and(|zoom| zoom > 0.0)
                || value.as_integer().is_some_and(|zoom| zoom > 0)
        }
        "sessions.lifecycle.archiveAfterDays" | "sessions.lifecycle.deleteAfterDays" => {
            value.as_integer().is_some_and(|days| days >= 0)
        }
        "notifications.sound.enabled"
        | "sessions.agentMerge.replyByline"
        | "updates.autoUpdate"
        | "confirmations.skipArchiveSession"
        | "confirmations.skipCloseTerminal"
        | "confirmations.skipDeleteChat"
        | "confirmations.skipDeleteSession" => value.is_bool(),
        _ => false,
    }
}

/// Validate agent settings entries and return semantic diagnostics.
#[must_use]
pub(crate) fn validate(settings: &[AgentSetting]) -> Vec<Diagnostic> {
    let mut diagnostics = validate_entries(settings);
    diagnostics.extend(validate_conflicts(settings));
    diagnostics
}

/// Validate per-entry agent settings declarations independent of category activation.
#[must_use]
pub(crate) fn validate_entries(settings: &[AgentSetting]) -> Vec<Diagnostic> {
    use crate::infra::config::validation::{Validator, check_error};

    let labeled: Vec<_> = settings
        .iter()
        .map(|setting| (setting, setting.display_key()))
        .collect();
    Validator::new(AGENT_SETTINGS_TOML)
        .check_each(
            &labeled,
            |(_, label)| label.as_str(),
            |(setting, key)| {
                [
                    check_error(
                        setting.target == AgentHarness::CopilotApp
                            && !valid_app_setting(key, &setting.value),
                        AGENT_SETTINGS_INVALID_APP_SETTING,
                        "unsupported Copilot App preference or invalid value; use an unquoted dotted key and the expected scalar type",
                    ),
                    check_error(
                        !value_is_finite(&setting.value),
                        AGENT_SETTINGS_NONFINITE_VALUE,
                        "settings value contains NaN or infinity; use finite numbers",
                    ),
                    check_error(
                        setting.segments.is_empty()
                            || setting
                                .segments
                                .iter()
                                .all(|segment| segment.trim().is_empty()),
                        AGENT_SETTINGS_EMPTY_KEY,
                        "settings key is empty",
                    ),
                    check_error(
                        setting.segments.iter().any(String::is_empty),
                        AGENT_SETTINGS_KEY_EMPTY_SEGMENT,
                        "settings key has an empty path segment (e.g. 'a..b')",
                    ),
                ]
            },
        )
        .finish()
}

/// TOML filename that backs this config section.
pub(crate) const AGENT_SETTINGS_TOML: &str = "agent-settings.toml";

#[cfg(test)]
#[path = "../tests/config_agent_settings.rs"]
mod tests;
