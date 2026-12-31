//! Borrow exact value tokens from JSON already validated by `serde_json`.
//! In particular, numbers must not round-trip through `f64` during an edit.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use serde::de::IgnoredAny;
use serde_json::Deserializer;

/// Split off one value, leaving the next member or element after the comma.
pub(crate) fn take_value(input: &str) -> Result<(&str, &str)> {
    let mut values = Deserializer::from_str(input).into_iter::<IgnoredAny>();
    values.next().context("missing JSON value")??;
    let (raw, tail) = input.split_at(values.byte_offset());
    let tail = tail.trim_start();
    Ok((raw, tail.strip_prefix(',').unwrap_or(tail).trim_start()))
}

/// Read immediate members, comparing decoded keys rather than their spellings.
pub(crate) fn members(object: &str) -> Result<BTreeMap<String, &str>> {
    let mut fields = BTreeMap::new();
    let mut rest = object
        .strip_prefix('{')
        .context("expected JSON object")?
        .trim_start();
    while !rest.starts_with('}') {
        let mut keys = Deserializer::from_str(rest).into_iter::<String>();
        let key = keys.next().context("missing JSON member name")??;
        let value = rest[keys.byte_offset()..]
            .trim_start()
            .strip_prefix(':')
            .context("missing JSON member separator")?
            .trim_start();
        let (raw, tail) = take_value(value)?;
        anyhow::ensure!(
            fields.insert(key, raw).is_none(),
            "duplicate JSON member in object; resolve the duplicate before updating"
        );
        rest = tail;
    }
    Ok(fields)
}
