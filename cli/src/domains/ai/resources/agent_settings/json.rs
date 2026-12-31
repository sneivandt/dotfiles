//! Edit only objects on the managed path. Unmanaged values must not make a
//! round trip through `serde_json::Number`, which can approximate them as f64.

use std::fmt::Write as _;

use anyhow::Result;
use serde_json::{Map, Value};

use super::{AgentSettingResource, toml_value_to_json};
use crate::infra::config::json::members;

fn edit(contents: &str, setting: &AgentSettingResource) -> Result<Option<String>> {
    let desired = toml_value_to_json(&setting.desired_value);
    let mut parents = Vec::new();
    let mut object = contents;
    let mut segments = setting.segments.iter().peekable();
    while let Some(key) = segments.next() {
        let fields = members(object)?;
        let current = fields.get(key.as_str()).copied();
        parents.push((fields, key.as_str()));
        if segments.peek().is_none() {
            if current
                .map(serde_json::from_str::<Value>)
                .transpose()?
                .as_ref()
                == Some(&desired)
            {
                return Ok(None);
            }
        } else {
            object = current.unwrap_or("{}");
            anyhow::ensure!(
                object.starts_with('{'),
                "cannot set '{}': '{key}' is not a JSON object",
                setting.display_key()
            );
        }
    }

    let mut indent = "  ".repeat(parents.len());
    let mut updated = serde_json::to_string_pretty(&desired)?.replace('\n', &format!("\n{indent}"));
    while let Some((mut fields, key)) = parents.pop() {
        fields.insert(key.to_owned(), &updated);
        indent.truncate(parents.len() * 2);
        let mut rendered = String::from("{");
        for (index, (name, raw)) in fields.into_iter().enumerate() {
            if index != 0 {
                rendered.push(',');
            }
            write!(
                rendered,
                "\n{indent}  {}: {raw}",
                serde_json::to_string(&name)?
            )?;
        }
        write!(rendered, "\n{indent}}}")?;
        updated = rendered;
    }
    Ok(Some(updated))
}

pub(super) fn plan(
    contents: &str,
    settings: &[AgentSettingResource],
    changes: &mut Vec<String>,
) -> Result<Option<String>> {
    let contents = if contents.trim().is_empty() {
        "{}"
    } else {
        contents
    };
    let current = Value::Object(serde_json::from_str::<Map<String, Value>>(contents)?);
    let contents = contents.trim();
    let mut updated = None;
    for setting in settings {
        if let Some(change) = edit(updated.as_deref().unwrap_or(contents), setting)? {
            changes
                .push(setting.change_summary(setting.current_json_value(&current), Value::as_bool));
            updated = Some(change);
        }
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_nested_object_preserves_two_space_indentation() {
        let setting = AgentSettingResource::new(
            "copilot".into(),
            vec!["a".into(), "b".into(), "c".into()],
            toml::Value::Boolean(true),
            super::super::SettingsFormat::Json,
            std::path::PathBuf::from("settings.json"),
        );
        let rendered = edit("{\n  \"a\": {\n    \"b\": {}\n  }\n}", &setting)
            .unwrap()
            .unwrap();
        assert_eq!(
            rendered,
            "{\n  \"a\": {\n    \"b\": {\n      \"c\": true\n    }\n  }\n}"
        );
    }
}
