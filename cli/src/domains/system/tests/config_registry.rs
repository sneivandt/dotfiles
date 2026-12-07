use super::*;
use crate::infra::config::test_helpers::{
    assert_conflict, assert_mentions, assert_messages, rejects_toml, write_named_toml,
    write_temp_toml,
};
use crate::infra::config::test_load_missing_unfiltered_returns_empty;

#[test]
fn parse_dword_preserves_unsigned_signed_and_hex_boundaries() {
    for (input, expected) in [
        ("0", 0),
        ("+14", 14),
        (&u32::MAX.to_string(), u32::MAX),
        (&i32::MAX.to_string(), 0x7fff_ffff),
        (&i32::MIN.to_string(), 0x8000_0000),
        ("-1", u32::MAX),
        ("0x0E", 14),
        ("0Xffffffff", u32::MAX),
    ] {
        assert_eq!(parse_dword(input).unwrap(), expected, "{input}");
    }
}

#[test]
fn parse_dword_rejects_invalid_values_with_context() {
    let unsigned_overflow = u64::from(u32::MAX).saturating_add(1);
    let signed_underflow = i64::from(i32::MIN).saturating_sub(1);
    let hex_parse_overflow = u128::from(u64::MAX).saturating_add(1);
    for (input, expected_error) in [
        ("", "invalid decimal DWORD"),
        (" 14", "invalid decimal DWORD"),
        ("14 ", "invalid decimal DWORD"),
        (&unsigned_overflow.to_string(), "invalid decimal DWORD"),
        (&signed_underflow.to_string(), "invalid decimal DWORD"),
        ("0x", "invalid hex DWORD"),
        ("0xGG", "invalid hex DWORD"),
        (
            &format!("{unsigned_overflow:#x}"),
            "hex DWORD exceeds u32 range",
        ),
        (&format!("{hex_parse_overflow:#x}"), "invalid hex DWORD"),
    ] {
        let error = parse_dword(input).unwrap_err().to_string();
        assert_eq!(error, format!("{expected_error}: {input}"));
    }
}

rejects_toml! {
    "test.toml", load;
    unknown_key_in_registry_section_is_rejected:
        "[console]\npath = \"HKCU:\\\\Console\"\npaths = \"typo\"\n[console.values]\nFontSize = 14\n" => "paths";
}

rejects_toml! {
    "registry.toml", load;
    load_returns_error_on_malformed_toml: "[console\npath = \"HKCU:\\\\Test\"";
    load_returns_error_on_missing_path_field: "[console]\n[console.values]\nKey = \"Value\"\n";
}

#[test]
fn load_registry_from_file() {
    let (_dir, path) = write_named_toml(
        "registry.toml",
        "[console]\npath = \"HKCU:\\\\Console\"\n[console.values]\nFontSize = 14\nCursorSize = 100\n",
    );

    let entries = load(&path).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| e.key_path == "HKCU:\\Console"));
    let font_size = entries
        .iter()
        .find(|e| e.value_name == "FontSize")
        .expect("FontSize entry");
    assert_eq!(font_size.value_data, "14");
    let cursor_size = entries
        .iter()
        .find(|e| e.value_name == "CursorSize")
        .expect("CursorSize entry");
    assert_eq!(cursor_size.value_data, "100");
}

#[test]
fn load_multiple_sections() {
    let (_dir, path) = write_named_toml(
        "registry.toml",
        "[console]\npath = \"HKCU:\\\\Console\"\n[console.values]\nFontSize = 14\n\n[explorer]\npath = \"HKCU:\\\\Explorer\"\n[explorer.values]\nShowHidden = 1\n",
    );

    let entries = load(&path).unwrap();
    assert_eq!(entries.len(), 2);

    // Check that both entries exist (order is not guaranteed with HashMap)
    let console_entry = entries.iter().find(|e| e.key_path == "HKCU:\\Console");
    let explorer_entry = entries.iter().find(|e| e.key_path == "HKCU:\\Explorer");

    assert!(console_entry.is_some(), "should have console entry");
    assert!(explorer_entry.is_some(), "should have explorer entry");

    let console = console_entry.unwrap();
    assert_eq!(console.value_name, "FontSize");
    assert_eq!(console.value_data, "14");

    let explorer = explorer_entry.unwrap();
    assert_eq!(explorer.value_name, "ShowHidden");
    assert_eq!(explorer.value_data, "1");
}

#[test]
fn load_empty_file_returns_empty() {
    let (_dir, path) = write_named_toml("registry.toml", "");
    let entries = load(&path).unwrap();
    assert!(entries.is_empty(), "empty file should produce empty list");
}

test_load_missing_unfiltered_returns_empty!(load);

#[test]
fn conflicting_values_respect_registry_identity_and_native_types() {
    let cases = [
        ("identical", "14", "14", false),
        ("different DWORDs", "14", "15", true),
        ("decimal and hex", "14", "\"0x0E\"", false),
        ("boolean and integer", "true", "1", false),
        ("signed and unsigned", "-1", "4_294_967_295", false),
        ("signed and hex", "-1", "\"0xFFFFFFFF\"", false),
        ("same data different type", "14", "\"14\"", true),
        ("identical strings", "\"text\"", "\"text\"", false),
        ("case-sensitive strings", "\"text\"", "\"Text\"", true),
    ];
    for (name, first, second, conflict) in cases {
        let (_dir, path) = write_temp_toml(&format!(
            "[first]\npath = 'HKCU:\\Console'\n[first.values]\nFontSize = {first}\n\
             [second]\npath = 'hkcu:\\console\\'\n[second.values]\nfontsize = {second}\n"
        ));
        let entries = load(&path).expect("load registry declarations");
        let diagnostics = validate_conflicts(&entries);
        if let Some(diagnostic) =
            assert_conflict(name, &diagnostics, conflict, REGISTRY_CONFLICTING_VALUES)
        {
            assert_mentions(
                &diagnostic.message,
                &[
                    &path.display().to_string(),
                    "[first.values] \"FontSize\"",
                    "[second.values] \"fontsize\"",
                ],
            );
        }
    }
}

#[test]
fn registry_identity_keeps_distinct_names_on_every_platform() {
    let (_dir, path) = write_temp_toml(
        "[console]\npath = 'HKCU:\\Console'\n[console.values]\nFontSize = 14\nHistorySize = 20\n",
    );
    let entries = load(&path).unwrap();
    assert_eq!(entries.len(), 2);
    assert_ne!(target_key(&entries[0]), target_key(&entries[1]));
    assert!(validate_conflicts(&entries).is_empty());
}

#[test]
fn distinct_registry_targets_do_not_conflict() {
    let (_dir, path) = write_temp_toml(
        r#"
[first]
path = 'HKCU:\A'
[first.values]
'B\C' = 1
C = 2
'foo"bar' = 4
[second]
path = 'HKCU:\A\B'
[second.values]
C = 3
[third]
path = 'HKCU:\A\"foo'
[third.values]
bar = 5
"#,
    );
    assert!(validate_conflicts(&load(&path).unwrap()).is_empty());
}

#[cfg(windows)]
#[test]
fn unicode_registry_identity_uses_native_case_mapping() {
    let cases = [
        // Contextual Greek lowercasing must not decide native name identity.
        ("\u{039f}\u{03a3}", "\u{03bf}\u{03c3}", true),
        ("\u{03c2}", "\u{03c3}", false),
        // Kelvin sign and sharp S must not be folded into distinct ASCII names.
        ("K", "\u{212a}", false),
        ("\u{00df}", "SS", false),
    ];
    for (first, second, conflict) in cases {
        for in_path in [false, true] {
            let entries: Vec<_> = [(first, "1"), (second, "2")]
                .into_iter()
                .map(|(name, value)| RegistryEntry {
                    key_path: if in_path {
                        format!("HKCU:\\{name}")
                    } else {
                        "HKCU:\\Console".to_string()
                    },
                    value_name: if in_path { "Setting" } else { name }.to_string(),
                    value_data: value.to_string(),
                    value_type: RegistryValueType::Dword,
                    origin: None,
                })
                .collect();
            assert_eq!(
                validate_conflicts(&entries).len(),
                usize::from(conflict),
                "{first:?} versus {second:?}, in_path={in_path}"
            );
        }
    }
}

fn dword(path: &str, name: &str, data: &str) -> RegistryEntry {
    RegistryEntry {
        key_path: path.into(),
        value_name: name.into(),
        value_data: data.into(),
        value_type: RegistryValueType::Dword,
        origin: None,
    }
}

#[test]
fn validate_rejects_invalid_registry_targets() {
    for (path, name, count, message) in [
        (r"INVALID:\Key", "Test", Some(1), "must start with HKCU"),
        ("  ", "Test", None, "path is empty"),
        (r"HKCU:\", "Test", Some(1), "must include a subkey"),
        (r"HKCU:\\\", "Test", Some(1), "must include a subkey"),
        (r"HKCU:\Console", "  ", None, "value name is empty"),
        (
            r"HKLM:\Software\Test",
            "Setting",
            None,
            "other registry hives are not supported",
        ),
    ] {
        assert_messages(&validate(&[dword(path, name, "1")]), count, &[message]);
    }
}

#[test]
fn oversized_hex_literals_are_rejected_as_invalid_dwords() {
    let (_dir, path) = write_temp_toml(
        "[console]\npath = 'HKCU:\\Console'\n[console.values]\n\
         TooLargeU32 = '0x100000000'\n\
         TooLargeU64 = '0x10000000000000000'\n",
    );
    let entries = load(&path).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .all(|e| e.value_type == RegistryValueType::Dword)
    );
    let diagnostics = validate(&entries);
    assert_eq!(diagnostics.len(), 2);
    assert!(diagnostics.iter().all(|d| d.code == REGISTRY_INVALID_DWORD));
}

#[test]
fn validate_accepts_empty_input_and_case_insensitive_hkcu() {
    assert!(validate(&[]).is_empty());
    for path in [r"HKCU:\Console", r"hkcu:\Console"] {
        assert!(
            validate(&[dword(path, "FontSize", "14")]).is_empty(),
            "{path}"
        );
    }
}

#[test]
fn classify_value_covers_types() {
    use toml::Value;
    for (input, data, kind) in [
        (
            Value::String("hello".into()),
            "hello",
            RegistryValueType::String,
        ),
        (Value::Integer(42), "42", RegistryValueType::Dword),
        (Value::Boolean(true), "1", RegistryValueType::Dword),
        (Value::Boolean(false), "0", RegistryValueType::Dword),
        (
            Value::String("0x0E".into()),
            "0x0E",
            RegistryValueType::Dword,
        ),
        // Decimal strings remain REG_SZ; use TOML integers for DWORDs.
        (Value::String("42".into()), "42", RegistryValueType::String),
    ] {
        assert_eq!(classify_value(&input), (data.to_string(), kind), "{input}");
    }
}
