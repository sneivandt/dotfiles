use super::*;

#[test]
fn registry_resource_description() {
    let resource = RegistryResource::new(
        "HKCU:\\Console".to_string(),
        "FontSize".to_string(),
        "14".to_string(),
        RegistryValueType::Dword,
    );
    assert_eq!(resource.description(), "HKCU:\\Console\\FontSize = 14");
}

#[test]
fn parse_hkcu_subkey_accepts_current_user_paths_case_insensitively() {
    assert_eq!(parse_hkcu_subkey(r"HKCU:\Console").unwrap(), "Console");
    assert_eq!(parse_hkcu_subkey(r"hkcu:\Console").unwrap(), "Console");
}

#[test]
fn parse_hkcu_subkey_normalizes_leading_duplicate_and_trailing_backslashes() {
    assert_eq!(parse_hkcu_subkey(r"HKCU:\Console\").unwrap(), "Console");
    assert_eq!(parse_hkcu_subkey(r"HKCU:\\Console").unwrap(), "Console");
    assert_eq!(
        parse_hkcu_subkey(r"HKCU:\Software\\App\").unwrap(),
        r"Software\App"
    );
    assert_eq!(
        parse_hkcu_subkey(r"hkcu:\\Software\\\App\\").unwrap(),
        r"Software\App"
    );
}

#[test]
fn parse_hkcu_subkey_rejects_empty_subkeys() {
    for empty in [r"HKCU:\", r"HKCU:\\\"] {
        let error = parse_hkcu_subkey(empty).unwrap_err();
        assert!(
            error.to_string().contains("no subkey"),
            "{empty}: unexpected error: {error}"
        );
    }
}

#[test]
fn parse_hkcu_subkey_rejects_other_hives() {
    let error = parse_hkcu_subkey(r"HKLM:\Software\Test").unwrap_err();
    assert!(
        error.to_string().contains("only HKCU is allowed"),
        "unexpected registry scope error: {error}"
    );
}

#[test]
fn cached_state_preserves_native_types_and_numeric_identity() {
    use RegistryValueType::{Dword, String as Text};

    let max_dword = u32::MAX.to_string();
    for (label, desired, desired_type, current, current_type, correct) in [
        ("decimal", "14", Dword, "14", Some(Dword), true),
        ("hexadecimal", "0x0E", Dword, "14", Some(Dword), true),
        (
            "signed bit pattern",
            "-1",
            Dword,
            max_dword.as_str(),
            Some(Dword),
            true,
        ),
        ("different number", "14", Dword, "20", Some(Dword), false),
        (
            "invalid desired",
            "not-a-number",
            Dword,
            "14",
            Some(Dword),
            false,
        ),
        (
            "invalid current",
            "14",
            Dword,
            "not-a-number",
            Some(Dword),
            false,
        ),
        (
            "two invalid numbers",
            "bad",
            Dword,
            "bad",
            Some(Dword),
            false,
        ),
        ("matching text", "test", Text, "test", Some(Text), true),
        ("different text", "test", Text, "other", Some(Text), false),
        ("text case", "Test", Text, "test", Some(Text), false),
        (
            "numeric text is literal",
            "0x0E",
            Text,
            "14",
            Some(Text),
            false,
        ),
        (
            "string instead of DWORD",
            "14",
            Dword,
            "14",
            Some(Text),
            false,
        ),
        (
            "DWORD instead of string",
            "14",
            Text,
            "14",
            Some(Dword),
            false,
        ),
        ("unsupported native type", "14", Dword, "14", None, false),
    ] {
        let entry = crate::domains::system::config::registry::RegistryEntry {
            key_path: r"HKCU:\Test".into(),
            value_name: "Setting".into(),
            value_data: desired.into(),
            value_type: desired_type,
            origin: None,
        };
        let resource = RegistryResource::from_entry(&entry);
        let observed = CurrentRegistryValue::new(current.into(), current_type);
        let expected = if correct {
            ResourceState::Correct
        } else {
            ResourceState::Incorrect {
                current: current.into(),
            }
        };
        assert_eq!(
            resource.state_from_cached(Some(&observed)),
            expected,
            "{label}"
        );
        assert_eq!(
            resource.state_from_cached(None),
            ResourceState::Missing,
            "{label}"
        );
    }
}

#[test]
fn cache_key_case_folds_and_normalizes_separators() {
    let upper = RegistryResource::new(
        r"HKCU:\Console".to_string(),
        "FontSize".to_string(),
        "14".to_string(),
        RegistryValueType::Dword,
    );
    let mixed = RegistryResource::new(
        r"hkcu:\\console\".to_string(),
        "fontsize".to_string(),
        "14".to_string(),
        RegistryValueType::Dword,
    );
    assert_eq!(upper.cache_key(), mixed.cache_key());
}

#[test]
fn cached_values_distinguish_backslashes_in_value_names_from_subkeys() {
    let resources = [
        RegistryResource::new(
            r"HKCU:\A".to_string(),
            r"B\C".to_string(),
            "1".to_string(),
            RegistryValueType::Dword,
        ),
        RegistryResource::new(
            r"HKCU:\A\B".to_string(),
            "C".to_string(),
            "2".to_string(),
            RegistryValueType::Dword,
        ),
    ];
    let cached: HashMap<_, _> = resources
        .iter()
        .map(|resource| {
            (
                resource.cache_key(),
                Some(CurrentRegistryValue::new(
                    resource.value_data.clone(),
                    Some(resource.value_type),
                )),
            )
        })
        .collect();

    assert_eq!(cached.len(), 2);
    for resource in &resources {
        assert_eq!(
            resource.state_from_cached(cached.get(&resource.cache_key()).and_then(Option::as_ref)),
            ResourceState::Correct,
            "{:?}",
            resource.cache_key()
        );
    }
}

#[test]
fn denied_registry_key_does_not_hide_independent_reads_or_become_missing() {
    let resources = ["Denied", "Pending", "Current"].map(|name| {
        RegistryResource::new(
            r"HKCU:\Example".into(),
            name.into(),
            "1".into(),
            RegistryValueType::Dword,
        )
    });
    let [denied, pending, current] = &resources;
    let mut reads = Vec::new();
    let cached = batch_check_with(&resources, |_, name| {
        reads.push(name.to_owned());
        match name {
            "Denied" => anyhow::bail!("fixture: query denied"),
            "Pending" => Ok(None),
            "Current" => Ok(Some(CurrentRegistryValue::new(
                "1".into(),
                Some(RegistryValueType::Dword),
            ))),
            _ => panic!("unexpected read of {name}"),
        }
    });
    assert_eq!(reads, ["Denied", "Pending", "Current"]);
    assert_eq!(
        cached[&denied.cache_key()],
        ResourceState::Unknown {
            reason: "fixture: query denied".into()
        }
    );
    assert_eq!(cached[&pending.cache_key()], ResourceState::Missing);
    assert_eq!(cached[&current.cache_key()], ResourceState::Correct);
    let retry = batch_check_with(&resources, |_, _| {
        Ok(Some(CurrentRegistryValue::new(
            "1".into(),
            Some(RegistryValueType::Dword),
        )))
    });
    assert_eq!(retry.len(), resources.len());
    assert!(retry.values().all(|state| *state == ResourceState::Correct));
}
