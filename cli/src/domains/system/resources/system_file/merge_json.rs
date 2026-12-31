use std::collections::BTreeMap;
use std::fmt::Write as _;

use anyhow::{Context as _, Result, ensure};

use crate::infra::config::json::{members, take_value};

#[derive(PartialEq, Eq)]
enum Json {
    Object(BTreeMap<String, Self>),
    Array(Vec<Self>),
    Literal(String),
}

impl Json {
    fn parse_object(content: &str) -> Result<Self> {
        // Validate syntax, string escapes and nesting depth before walking the
        // original tokens. The parsed numbers may already have lost precision.
        ensure!(
            serde_json::from_str::<serde_json::Value>(content)
                .context("parsing JSON system file")?
                .is_object(),
            "JSON system file must contain a top-level object"
        );
        Self::from_validated(content.trim())
    }

    fn from_validated(raw: &str) -> Result<Self> {
        if raw.starts_with('{') {
            let fields = members(raw)?
                .into_iter()
                .map(|(key, value)| Ok((key, Self::from_validated(value)?)))
                .collect::<Result<_>>()?;
            return Ok(Self::Object(fields));
        }
        if let Some(array) = raw.strip_prefix('[') {
            let mut rest = array.trim_start();
            let mut items = Vec::new();
            while !rest.starts_with(']') {
                let (item, tail) = take_value(rest)?;
                items.push(Self::from_validated(item)?);
                rest = tail;
            }
            return Ok(Self::Array(items));
        }
        // Equivalent escapes must compare equal, including inside owned arrays.
        let literal = if raw.starts_with('"') {
            serde_json::to_string(&serde_json::from_str::<String>(raw)?)?
        } else {
            raw.to_owned()
        };
        Ok(Self::Literal(literal))
    }

    /// Merge objects recursively, replacing arrays and scalars as a whole.
    fn merge(&mut self, desired: Self) -> bool {
        match (self, desired) {
            (Self::Object(current), Self::Object(fields)) => {
                let mut changed = false;
                for (key, value) in fields {
                    if let Some(existing) = current.get_mut(&key) {
                        changed |= existing.merge(value);
                    } else {
                        current.insert(key, value);
                        changed = true;
                    }
                }
                changed
            }
            (current, value) if *current == value => false,
            (current, value) => {
                *current = value;
                true
            }
        }
    }

    fn render(&self, out: &mut String, indent: usize) -> Result<()> {
        match self {
            Self::Literal(raw) => out.push_str(raw),
            Self::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    write_separator(out, index, indent + 2)?;
                    item.render(out, indent + 2)?;
                }
                if !items.is_empty() {
                    write!(out, "\n{:indent$}", "")?;
                }
                out.push(']');
            }
            Self::Object(fields) => {
                out.push('{');
                for (index, (key, value)) in fields.iter().enumerate() {
                    write_separator(out, index, indent + 2)?;
                    write!(out, "{}: ", serde_json::to_string(key)?)?;
                    value.render(out, indent + 2)?;
                }
                if !fields.is_empty() {
                    write!(out, "\n{:indent$}", "")?;
                }
                out.push('}');
            }
        }
        Ok(())
    }
}

fn write_separator(out: &mut String, index: usize, indent: usize) -> Result<()> {
    if index != 0 {
        out.push(',');
    }
    write!(out, "\n{:indent$}", "")?;
    Ok(())
}

pub(super) fn validate_json(fragment: &str) -> Result<()> {
    Json::parse_object(fragment).map(drop)
}

pub(super) fn plan_json(current: Option<&str>, fragment: &str) -> Result<Option<String>> {
    let mut document = match current {
        Some(text) if !text.trim().is_empty() => Json::parse_object(text)?,
        _ => Json::Object(BTreeMap::new()),
    };
    let changed = document.merge(Json::parse_object(fragment)?);
    if !changed && current.is_some() {
        return Ok(None);
    }
    let mut rendered = String::new();
    document.render(&mut rendered, 0)?;
    rendered.push('\n');
    Ok(Some(rendered))
}
