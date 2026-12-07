//! Windows registry entry configuration loading.
use anyhow::{Context as _, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
#[cfg(test)]
use std::path::Path;

use crate::infra::config::Diagnostic;
use crate::infra::config::toml_loader;
use crate::infra::config::validation::Validator;

crate::infra::config::diagnostic_codes! {
    "registry";
    REGISTRY_EMPTY_KEY_PATH => "empty-key-path",
    REGISTRY_EMPTY_VALUE_NAME => "empty-value-name",
    REGISTRY_INVALID_DWORD => "invalid-dword",
    REGISTRY_UNSUPPORTED_HIVE => "unsupported-hive",
    REGISTRY_CONFLICTING_VALUES => "conflicting-values",
}

/// Declared type for a registry value.
///
/// The type is determined at config load time from the TOML value so that
/// writers never have to guess from the string form of `value_data`.  Without
/// this, a plain string like `"42"` would be silently written as `REG_DWORD`
/// and a user could not express a numeric-looking `REG_SZ` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryValueType {
    /// 32-bit unsigned integer (`REG_DWORD`).
    Dword,
    /// Null-terminated Unicode string (`REG_SZ`).
    String,
}

/// A Windows registry entry.
#[derive(Debug, Clone)]
pub struct RegistryEntry {
    /// Registry key path (e.g., "HKCU:\Console").
    pub key_path: String,
    /// Value name.
    pub value_name: String,
    /// Value data as a string (decimal for `DWORD`, literal text for strings).
    pub value_data: String,
    /// Declared registry value type.
    pub value_type: RegistryValueType,
    /// File, section, and value name of the declaration.
    pub(crate) origin: Option<String>,
}

/// TOML registry section with path and values.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistrySection {
    path: String,
    values: BTreeMap<String, toml::Value>,
}

/// Load registry settings from registry.toml.
///
/// Each top-level section contains a `path` field (registry key path)
/// and a `values` table with key-value pairs.  The TOML value's type
/// determines the registry value type:
///
/// - TOML integer / boolean → `REG_DWORD`.
/// - TOML string starting with `0x` (parseable as hex) → `REG_DWORD`.
/// - Any other TOML string → `REG_SZ` (use explicit integers for `DWORD`).
///
/// # Categories
///
/// Unlike symlinks, packages, and units, registry entries are **not**
/// category-filtered: every entry in `registry.toml` is returned regardless of
/// the active profile or platform categories. This is intentional — the file is
/// only applied on Windows, so a platform tag would be redundant, and there is
/// currently no need to scope individual entries by profile. The app still
/// decodes the file on other platforms to reject structural mistakes.
///
/// # Errors
///
/// Returns an error if the file exists but cannot be parsed.
#[cfg(test)]
fn load(path: &Path) -> Result<Vec<RegistryEntry>> {
    toml_loader::with_optional_document(path, decode)
}

/// Decode registry values from the shared parsed document.
pub(crate) fn decode(document: &toml_loader::ConfigDocument<'_>) -> Result<Vec<RegistryEntry>> {
    let path = &document.path;
    let config: BTreeMap<String, RegistrySection> = document.deserialize()?;
    Ok(config
        .into_iter()
        .flat_map(|(section_name, section)| {
            let key_path = section.path;
            section.values.into_iter().map(move |(name, value)| {
                let (value_data, value_type) = classify_value(&value);
                let origin = Some(format!(
                    "{} [{section_name}.values] {name:?}",
                    path.display()
                ));
                RegistryEntry {
                    key_path: key_path.clone(),
                    value_name: name,
                    value_data,
                    value_type,
                    origin,
                }
            })
        })
        .collect())
}

/// Classify a TOML value into its registry representation.
fn classify_value(value: &toml::Value) -> (String, RegistryValueType) {
    match value {
        toml::Value::Integer(i) => (i.to_string(), RegistryValueType::Dword),
        toml::Value::Boolean(b) => {
            let s = if *b { "1" } else { "0" };
            (s.to_string(), RegistryValueType::Dword)
        }
        toml::Value::String(s) => {
            if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
                && !hex.is_empty()
                && hex.chars().all(|c| c.is_ascii_hexdigit())
            {
                (s.clone(), RegistryValueType::Dword)
            } else {
                (s.clone(), RegistryValueType::String)
            }
        }
        toml::Value::Float(f) => (f.to_string(), RegistryValueType::String),
        toml::Value::Datetime(_) | toml::Value::Array(_) | toml::Value::Table(_) => {
            (value.to_string(), RegistryValueType::String)
        }
    }
}

const SUPPORTED_HIVE_PREFIX: &str = r"HKCU:\";

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "registry identity requires the native, infallible UTF-16 uppercase table"
)]
fn uppercase_native_registry_name(name: &str) -> String {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlUpcaseUnicodeChar(source: u16) -> u16;
    }

    let uppercase: Vec<_> = name
        .encode_utf16()
        .map(|unit| {
            // SAFETY: This takes and returns a single code unit, with no pointers
            // or preconditions. Unlike Unicode casing, it matches registry names.
            unsafe { RtlUpcaseUnicodeChar(unit) }
        })
        .collect();
    // Native casing leaves surrogate code units unchanged, preserving valid UTF-16.
    String::from_utf16_lossy(&uppercase)
}

#[cfg(windows)]
use uppercase_native_registry_name as uppercase_registry_name;

#[cfg(not(windows))]
fn uppercase_registry_name(name: &str) -> String {
    // Registry entries are inactive off Windows; retain portable ASCII validation.
    name.to_ascii_uppercase()
}

fn has_supported_hive(key_path: &str) -> bool {
    key_path
        .get(..SUPPORTED_HIVE_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(SUPPORTED_HIVE_PREFIX))
}

/// Extract and normalize the subkey portion of an `HKCU:\...` registry path.
pub(crate) fn parse_hkcu_subkey(key_path: &str) -> Result<String> {
    let (root, subkey) = key_path
        .split_once(r":\")
        .ok_or_else(|| anyhow::anyhow!("invalid registry path: {key_path}"))?;
    if !root.eq_ignore_ascii_case("HKCU") {
        anyhow::bail!("unsupported registry root '{root}': only HKCU is allowed");
    }
    let normalized = subkey
        .split('\\')
        .filter(|component| !component.is_empty())
        .collect::<Vec<_>>()
        .join("\\");
    if normalized.is_empty() {
        anyhow::bail!("registry path has no subkey: {key_path}");
    }
    Ok(normalized)
}

/// Parse an unsigned, signed, or hexadecimal DWORD.
///
/// Signed decimals retain their two's-complement `u32` bit pattern.
pub(crate) fn parse_dword(value: &str) -> Result<u32> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        let number =
            u64::from_str_radix(hex, 16).with_context(|| format!("invalid hex DWORD: {value}"))?;
        return u32::try_from(number)
            .with_context(|| format!("hex DWORD exceeds u32 range: {value}"));
    }
    if let Ok(unsigned) = value.parse::<u32>() {
        return Ok(unsigned);
    }
    if let Ok(signed) = value.parse::<i32>() {
        return Ok(u32::from_ne_bytes(signed.to_ne_bytes()));
    }
    anyhow::bail!("invalid decimal DWORD: {value}")
}

/// Normalize a registry path/value pair using registry identity semantics.
pub(crate) fn target_identity(key_path: &str, value_name: &str) -> (String, String) {
    let path = key_path
        .split('\\')
        .filter(|component| !component.is_empty())
        .collect::<Vec<_>>()
        .join("\\");
    (
        uppercase_registry_name(&path),
        uppercase_registry_name(value_name),
    )
}

/// Normalize a registry path/value pair into a conflict-key string.
pub(crate) fn target_key(entry: &RegistryEntry) -> String {
    format!("{:?}", target_identity(&entry.key_path, &entry.value_name))
}

/// Find contradictory values for case-insensitive registry target identities.
pub(crate) fn validate_conflicts(entries: &[RegistryEntry]) -> Vec<Diagnostic> {
    Validator::new(REGISTRY_TOML)
        .check_conflicts(
            entries,
            REGISTRY_CONFLICTING_VALUES,
            target_key,
            |entry| {
                let data = match entry.value_type {
                    RegistryValueType::Dword => parse_dword(&entry.value_data)
                        .ok()
                        .map_or_else(|| entry.value_data.clone(), |value| value.to_string()),
                    RegistryValueType::String => entry.value_data.clone(),
                };
                (entry.value_type, data)
            },
            |entry| entry.origin.as_deref(),
        )
        .finish()
}

/// Validate the fields and values of each registry declaration.
#[must_use]
pub(crate) fn validate(entries: &[RegistryEntry]) -> Vec<Diagnostic> {
    use crate::infra::config::validation::{check, check_error};

    let mut diagnostics = Validator::new(REGISTRY_TOML)
        .check_each(entries, |e| &e.value_name, |e| {
            let has_hive = has_supported_hive(&e.key_path);
            [
                check(e.key_path.trim().is_empty(), REGISTRY_EMPTY_KEY_PATH, "registry key path is empty"),
                check(e.value_name.trim().is_empty(), REGISTRY_EMPTY_VALUE_NAME, "registry value name is empty"),
                check_error(
                    !has_hive,
                    REGISTRY_UNSUPPORTED_HIVE,
                    r"registry key path must start with HKCU:\; other registry hives are not supported",
                ),
                check_error(
                    has_hive && parse_hkcu_subkey(&e.key_path).is_err(),
                    REGISTRY_EMPTY_KEY_PATH,
                    r"registry key path must include a subkey under HKCU:\",
                ),
                check_error(
                    e.value_type == RegistryValueType::Dword && parse_dword(&e.value_data).is_err(),
                    REGISTRY_INVALID_DWORD,
                    "DWORD must fit an unsigned 32-bit integer or a signed 32-bit bit pattern",
                ),
            ]
        })
        .finish();
    diagnostics.extend(validate_conflicts(entries));
    diagnostics
}

/// TOML filename that backs this config section.
pub(crate) const REGISTRY_TOML: &str = "registry.toml";

#[cfg(test)]
#[path = "../tests/config_registry.rs"]
mod tests;
