use std::fmt;

use anyhow::{Context as _, bail};
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

struct UniqueJsonValue;

impl<'de> DeserializeSeed<'de> for UniqueJsonValue {
    type Value = Value;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ValueVisitor;

        impl<'de> Visitor<'de> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any valid JSON value without duplicate object keys")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
                Ok(Value::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
                Ok(Value::Number(value.into()))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
                Ok(Value::Number(value.into()))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Value, E>
            where
                E: serde::de::Error,
            {
                Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or_else(|| E::custom("non-finite JSON number"))
            }

            fn visit_str<E>(self, value: &str) -> Result<Value, E> {
                Ok(Value::String(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Value, E> {
                Ok(Value::String(value))
            }

            fn visit_none<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element_seed(UniqueJsonValue)? {
                    items.push(item);
                }
                Ok(Value::Array(items))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut object = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value_seed(UniqueJsonValue)?;
                    if object.insert(key.clone(), value).is_some() {
                        return Err(A::Error::custom(format!("duplicate JSON key '{key}'")));
                    }
                }
                Ok(Value::Object(object))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

pub(super) fn parse_json(content: &str, allow_empty: bool) -> anyhow::Result<Map<String, Value>> {
    if allow_empty && content.trim().is_empty() {
        return Ok(Map::new());
    }
    let mut deserializer = serde_json::Deserializer::from_str(content);
    let value = UniqueJsonValue
        .deserialize(&mut deserializer)
        .context("parsing JSON system file")?;
    deserializer.end().context("parsing JSON system file")?;
    if let Value::Object(object) = value {
        Ok(object)
    } else {
        bail!("JSON system file must contain a top-level object")
    }
}

fn merge_object(current: &mut Map<String, Value>, desired: &Map<String, Value>) {
    for (key, desired_value) in desired {
        match (current.get_mut(key), desired_value) {
            (Some(Value::Object(current_child)), Value::Object(desired_child)) => {
                merge_object(current_child, desired_child);
            }
            _ => {
                current.insert(key.clone(), desired_value.clone());
            }
        }
    }
}

fn json_object_matches(
    current: &Map<String, Value>,
    desired: &Map<String, Value>,
    allow_extra_keys: bool,
) -> bool {
    (allow_extra_keys || current.len() == desired.len())
        && desired.iter().all(|(key, desired_value)| {
            current
                .get(key)
                .is_some_and(|value| json_value_matches(value, desired_value, allow_extra_keys))
        })
}

fn json_value_matches(current: &Value, desired: &Value, allow_extra_keys: bool) -> bool {
    match (current, desired) {
        (Value::Object(current), Value::Object(desired)) => {
            json_object_matches(current, desired, allow_extra_keys)
        }
        (Value::Array(current), Value::Array(desired)) => {
            // A fragment owns the whole array, including objects inside it.
            current.len() == desired.len()
                && current
                    .iter()
                    .zip(desired)
                    .all(|(current, desired)| json_value_matches(current, desired, false))
        }
        _ => current == desired,
    }
}

pub(super) fn contains_json(current: &str, fragment: &str) -> anyhow::Result<bool> {
    Ok(json_object_matches(
        &parse_json(current, true)?,
        &parse_json(fragment, false)?,
        true,
    ))
}

pub(super) fn merge_json(current: &str, fragment: &str) -> anyhow::Result<String> {
    let mut current = parse_json(current, true)?;
    let desired = parse_json(fragment, false)?;
    merge_object(&mut current, &desired);
    let mut rendered = serde_json::to_string_pretty(&Value::Object(current))
        .context("rendering JSON system file")?;
    rendered.push('\n');
    Ok(rendered)
}
