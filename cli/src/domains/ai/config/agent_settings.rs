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
}

/// An agent harness with a supported user settings document.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AgentHarness {
    /// GitHub Copilot CLI.
    Copilot,
    /// `OpenAI` Codex CLI, IDE extension, and desktop app agent.
    Codex,
}

impl AgentHarness {
    /// Stable configuration name for the harness.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Copilot => "copilot",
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

/// Validate agent settings entries and return semantic diagnostics.
#[must_use]
pub(crate) fn validate(settings: &[AgentSetting]) -> Vec<Diagnostic> {
    use crate::infra::config::validation::{Validator, check_error};

    let labeled: Vec<_> = settings
        .iter()
        .map(|setting| (setting, setting.display_key()))
        .collect();
    let mut diagnostics = Validator::new(AGENT_SETTINGS_TOML)
        .check_each(
            &labeled,
            |(_, label)| label.as_str(),
            |(setting, _)| {
                [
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
        .finish();
    diagnostics.extend(validate_conflicts(settings));
    diagnostics
}

/// TOML filename that backs this config section.
pub(crate) const AGENT_SETTINGS_TOML: &str = "agent-settings.toml";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::config::category_matcher::Category;
    use crate::infra::config::test_helpers::{
        assert_conflict, assert_mentions, rejects_toml, write_temp_toml,
    };
    use crate::infra::config::test_load_missing_returns_empty;

    fn segments(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_string()).collect()
    }

    #[test]
    fn load_base_settings() {
        let (_dir, path) = write_temp_toml(
            r#"[base.copilot]
model = "claude-opus-4.8"
beep = false

[base.codex]
model_reasoning_effort = "high"
"#,
        );
        let settings = load(&path, &[Category::Base]).unwrap();
        assert_eq!(settings.len(), 3);
        assert_eq!(settings[0].target, AgentHarness::Copilot);
        assert_eq!(settings[0].segments, ["beep"]);
        assert_eq!(settings[0].value, toml::Value::Boolean(false));
        assert_eq!(settings[1].target, AgentHarness::Copilot);
        assert_eq!(settings[1].segments, ["model"]);
        assert_eq!(
            settings[1].value,
            toml::Value::String("claude-opus-4.8".to_string())
        );
        assert_eq!(settings[2].target, AgentHarness::Codex);
        assert_eq!(settings[2].segments, ["model_reasoning_effort"]);
        assert_eq!(settings[2].value, toml::Value::String("high".to_string()));
    }

    #[test]
    fn load_flattens_nested_tables_and_preserves_empty_tables_and_arrays() {
        let (_dir, path) = write_temp_toml(
            r#"[base.copilot]
empty = {}
items = [{ name = "a" }]
ide.autoConnect = true

[base.copilot.footer]
showBranch = true
showQuota = false
"#,
        );
        let settings = load(&path, &[Category::Base]).unwrap();
        let actual: Vec<_> = settings
            .iter()
            .map(|setting| (setting.display_key(), &setting.value))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("empty".into(), &toml::Value::Table(toml::Table::new())),
                ("footer.showBranch".into(), &toml::Value::Boolean(true)),
                ("footer.showQuota".into(), &toml::Value::Boolean(false)),
                ("ide.autoConnect".into(), &toml::Value::Boolean(true)),
                (
                    "items".into(),
                    &toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([(
                        "name".to_string(),
                        toml::Value::String("a".to_string()),
                    )]))]),
                ),
            ]
        );
    }

    #[test]
    fn load_preserves_empty_key_segments_for_validation() {
        let (_dir, path) = write_temp_toml(
            r#"[base.copilot]
"".showBranch = true
"#,
        );
        let settings = load(&path, &[Category::Base]).unwrap();
        assert_eq!(settings.len(), 1);
        assert_eq!(settings[0].segments, ["", "showBranch"]);
        let diagnostics = validate(&settings);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, AGENT_SETTINGS_KEY_EMPTY_SEGMENT);
    }

    #[test]
    fn load_and_validate_preserve_literal_dots_in_quoted_toml_keys() {
        let (_dir, path) = write_temp_toml(
            r#"[base.copilot]
"editor.tabSize" = 2
editor.tabSize = 4
".dotfiles" = true

[base.codex.projects."/home/user/.dotfiles"]
trust_level = "trusted"
"#,
        );
        let settings = load(&path, &[Category::Base]).unwrap();
        assert!(
            validate(&settings).is_empty(),
            "quoted dotted keys must not trigger empty-segment or conflict diagnostics"
        );
        assert!(settings.iter().any(|s| {
            s.target == AgentHarness::Copilot
                && s.segments == ["editor.tabSize"]
                && s.display_key() == "\"editor.tabSize\""
                && s.value == toml::Value::Integer(2)
        }));
        assert!(settings.iter().any(|s| {
            s.target == AgentHarness::Copilot
                && s.segments == ["editor", "tabSize"]
                && s.display_key() == "editor.tabSize"
                && s.value == toml::Value::Integer(4)
        }));
        assert!(settings.iter().any(|s| {
            s.target == AgentHarness::Copilot
                && s.segments == [".dotfiles"]
                && s.display_key() == "\".dotfiles\""
                && s.value == toml::Value::Boolean(true)
        }));
        assert!(settings.iter().any(|s| {
            s.target == AgentHarness::Codex
                && s.segments == ["projects", "/home/user/.dotfiles", "trust_level"]
                && s.display_key() == "projects.\"/home/user/.dotfiles\".trust_level"
                && s.value == toml::Value::String("trusted".into())
        }));
    }

    #[test]
    fn dotted_quoted_key_does_not_conflict_with_nested_path() {
        let settings = [
            AgentSetting {
                target: AgentHarness::Copilot,
                segments: segments(&["a", "b.c"]),
                value: toml::Value::Integer(1),
            },
            AgentSetting {
                target: AgentHarness::Copilot,
                segments: segments(&["a", "b", "c"]),
                value: toml::Value::Integer(2),
            },
        ];
        assert!(validate(&settings).is_empty());

        let conflicting = [
            AgentSetting {
                target: AgentHarness::Copilot,
                segments: segments(&["a", "b.c"]),
                value: toml::Value::Integer(1),
            },
            AgentSetting {
                target: AgentHarness::Copilot,
                segments: segments(&["a", "b.c", "d"]),
                value: toml::Value::Integer(2),
            },
        ];
        let diagnostics = validate(&conflicting);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, AGENT_SETTINGS_CONFLICTING_VALUES);
    }

    #[test]
    fn load_excludes_unmatched_category() {
        let (_dir, path) = write_temp_toml(
            r#"[desktop.codex]
model = "x"
"#,
        );
        let settings = load(&path, &[Category::Base, Category::Linux]).unwrap();
        assert!(settings.is_empty());
    }

    test_load_missing_returns_empty!(load);

    // ------------------------------------------------------------------
    // validate
    // ------------------------------------------------------------------

    #[test]
    fn validate_valid_setting_produces_no_warnings() {
        let settings = vec![AgentSetting {
            target: AgentHarness::Copilot,
            segments: segments(&["model"]),
            value: toml::Value::String("claude-opus-4.8".to_string()),
        }];
        assert!(validate(&settings).is_empty());
    }

    #[test]
    fn validate_detects_empty_key() {
        let settings = vec![AgentSetting {
            target: AgentHarness::Copilot,
            segments: segments(&["  "]),
            value: toml::Value::Boolean(true),
        }];
        let warnings = validate(&settings);
        assert!(warnings.iter().any(|w| w.message.contains("key is empty")));
        assert!(
            warnings
                .iter()
                .all(|w| w.severity == crate::infra::config::Severity::Error)
        );
    }

    #[test]
    fn validate_detects_empty_path_segment() {
        let settings = vec![AgentSetting {
            target: AgentHarness::Codex,
            segments: segments(&["footer", "", "showBranch"]),
            value: toml::Value::Boolean(true),
        }];
        let warnings = validate(&settings);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].message.contains("empty path segment"));
        assert_eq!(warnings[0].severity, crate::infra::config::Severity::Error);
        assert_eq!(warnings[0].code, AGENT_SETTINGS_KEY_EMPTY_SEGMENT);
        assert_eq!(warnings[0].source, AGENT_SETTINGS_TOML);
        assert_eq!(warnings[0].item, "footer.\"\".showBranch");
    }

    #[test]
    fn validate_empty_settings_produces_no_warnings() {
        assert!(validate(&[]).is_empty());
    }

    #[test]
    fn conflicting_values_are_scoped_to_the_harness_and_exact_key() {
        for (target, key, value, conflicts) in [
            (AgentHarness::Copilot, "model", "other", true),
            (AgentHarness::Copilot, "model", "current", false),
            (AgentHarness::Codex, "model", "other", false),
            (AgentHarness::Copilot, "Model", "other", false),
        ] {
            let settings = [
                AgentSetting {
                    target: AgentHarness::Copilot,
                    segments: segments(&["model"]),
                    value: toml::Value::String("current".to_string()),
                },
                AgentSetting {
                    target,
                    segments: segments(&[key]),
                    value: toml::Value::String(value.to_string()),
                },
            ];
            let diagnostics = validate(&settings);
            if let Some(diagnostic) = assert_conflict(
                (target, key),
                &diagnostics,
                conflicts,
                AGENT_SETTINGS_CONFLICTING_VALUES,
            ) {
                assert_eq!(diagnostic.source, AGENT_SETTINGS_TOML);
                assert_eq!(diagnostic.item, "copilot:model");
                assert_mentions(&diagnostic.message, &["entry 1", "entry 2"]);
            }
        }
    }

    rejects_toml! {
        "test.toml", |path| load(path, &[Category::Base]);
        load_returns_error_on_legacy_settings_array:
            "[base]\nsettings = [{ target = \"copilot\", key = \"model\", value = \"x\" }]\n";
        load_returns_error_on_unknown_target:
            "[base.other]\nmodel = \"x\"\n";
        load_returns_error_on_non_table_target:
            "[base]\ncopilot = \"not-a-table\"\n";
        load_returns_error_on_malformed_toml: "[base.copilot\nmodel = \"x\"";
    }

    #[test]
    fn parent_child_conflicts_are_checked_in_both_orders_without_exposing_values() {
        let footer_value: toml::Value = toml::from_str::<toml::Table>("showBranch = true\n")
            .unwrap()
            .into();
        for (parent_key, parent_value, child_key, child_value, conflict) in [
            (
                &["footer"][..],
                footer_value.clone(),
                &["footer", "showBranch"][..],
                toml::Value::Boolean(false),
                true,
            ),
            (
                &["footer"][..],
                footer_value.clone(),
                &["footer", "showBranch"][..],
                toml::Value::Boolean(true),
                false,
            ),
            (
                &["footer"][..],
                footer_value.clone(),
                &["footer", "showQuota"][..],
                toml::Value::Boolean(true),
                true,
            ),
            (
                &["footer"][..],
                toml::Value::String("private-fixture".into()),
                &["footer", "showBranch"][..],
                toml::Value::Boolean(true),
                true,
            ),
            (
                &["footer"][..],
                toml::from_str::<toml::Table>("[nested]\nshowBranch = true")
                    .unwrap()
                    .into(),
                &["footer", "nested", "showBranch"][..],
                toml::Value::Boolean(false),
                true,
            ),
            (
                &["footer"][..],
                footer_value,
                &["footerOther", "showBranch"][..],
                toml::Value::Boolean(false),
                false,
            ),
        ] {
            for reverse in [false, true] {
                let mut entries = vec![
                    AgentSetting {
                        target: AgentHarness::Copilot,
                        segments: segments(parent_key),
                        value: parent_value.clone(),
                    },
                    AgentSetting {
                        target: AgentHarness::Copilot,
                        segments: segments(child_key),
                        value: child_value.clone(),
                    },
                ];
                if reverse {
                    entries.reverse();
                }
                let diagnostics = validate_conflicts(&entries);
                if let Some(diagnostic) = assert_conflict(
                    (parent_key, child_key, reverse),
                    &diagnostics,
                    conflict,
                    AGENT_SETTINGS_CONFLICTING_VALUES,
                ) {
                    assert_eq!(diagnostic.source, AGENT_SETTINGS_TOML);
                    assert_mentions(&diagnostic.message, &["entry 1", "entry 2"]);
                    assert!(!diagnostic.message.contains("private-fixture"));
                }
                entries[0].target = AgentHarness::Codex;
                assert!(validate_conflicts(&entries).is_empty());
            }
        }
    }

    #[test]
    fn nonfinite_numbers_are_rejected_recursively_for_both_harnesses() {
        for target in [AgentHarness::Copilot, AgentHarness::Codex] {
            for raw in [
                "nan",
                "inf",
                "-inf",
                "[1, nan]",
                "{ nested = [0, { value = inf }] }",
            ] {
                let value = toml::from_str::<toml::Table>(&format!("value = {raw}\n"))
                    .unwrap()
                    .remove("value")
                    .unwrap();
                let entries = [AgentSetting {
                    target,
                    segments: segments(&["fixture"]),
                    value,
                }];
                let diagnostics = validate(&entries);
                assert_eq!(diagnostics.len(), 1, "{target:?}: {raw}");
                let diagnostic = &diagnostics[0];
                assert_eq!(diagnostic.code, AGENT_SETTINGS_NONFINITE_VALUE);
                assert_eq!(diagnostic.severity, crate::infra::config::Severity::Error);
                assert_eq!(diagnostic.source, AGENT_SETTINGS_TOML);
                assert_eq!(diagnostic.item, "fixture");
            }
        }
        for raw in ["1.25", "[1, -2.5]", "{ nested = [true, 0.0] }"] {
            let value = toml::from_str::<toml::Table>(&format!("value = {raw}\n"))
                .unwrap()
                .remove("value")
                .unwrap();
            assert!(value_is_finite(&value));
        }
    }
}
