//! Login shell declarations.

use crate::infra::config::toml_loader::ConfigDocument;
use anyhow::Result;
use serde::{Deserialize, Deserializer, de::Error as _};

pub(crate) const SHELL_TOML: &str = "shell.toml";

/// The account's login shell, selected by executable name, never by path.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LoginShell {
    /// Executable name under `/usr/bin` or `/bin`.
    #[serde(deserialize_with = "executable_name")]
    pub login: String,
}

fn executable_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    let mut bytes = name.bytes();
    if bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
    {
        Ok(name)
    } else {
        Err(D::Error::custom(
            "login must be a bare shell executable name",
        ))
    }
}

pub(crate) fn decode(document: &ConfigDocument<'_>) -> Result<Vec<(String, Vec<LoginShell>)>> {
    document.section_items(|shell| vec![shell])
}
