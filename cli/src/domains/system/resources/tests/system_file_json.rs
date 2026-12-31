use super::*;

fn merge_json(current: &str, fragment: &str) -> String {
    let merged = plan_json(Some(current), fragment)
        .unwrap()
        .expect("expected a JSON replacement");
    assert!(
        plan_json(Some(&merged), fragment).unwrap().is_none(),
        "{merged}"
    );
    merged
}

#[test]
fn json_merge_preserves_numbers_and_null_with_their_original_types() {
    let merged = merge_json(
        r#"{"fraction": 1.25, "text": "old"}"#,
        r#"{"negative": -12, "empty": null, "text": "escaped\ntext"}"#,
    );
    let parsed: serde_json::Value = serde_json::from_str(&merged).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({"fraction": 1.25, "negative": -12, "empty": null, "text": "escaped\ntext"})
    );
}

#[test]
fn json_merge_preserves_precise_numbers_and_distinguishes_adjacent_ids() {
    let original = r#"{"policy":18446744073709551616,"keep":[1.000000000000000001,{"id":18446744073709551617}]}"#;
    let fragment = r#"{"policy":18446744073709551617,"ratio":0.1234567890123456789}"#;
    let merged = merge_json(original, fragment);
    assert_eq!(
        merged,
        r#"{
  "keep": [
    1.000000000000000001,
    {
      "id": 18446744073709551617
    }
  ],
  "policy": 18446744073709551617,
  "ratio": 0.1234567890123456789
}
"#
    );
    assert!(
        plan_json(Some(original), r#"{"policy":18446744073709551617}"#)
            .unwrap()
            .is_some()
    );
    assert!(
        plan_json(Some(r#"{"x":1.00}"#), r#"{"x":1.0}"#)
            .unwrap()
            .is_some()
    );
}

#[test]
fn json_plan_preserves_equivalent_escapes_and_empty_containers() {
    let fragment = r#"{"a\"b":[{}, [], "\u0061", "},]\n", true, null]}"#;
    let current = r#"{"a\u0022b":[{},[],"a","},]\n",true,null]}"#;
    assert!(plan_json(Some(current), fragment).unwrap().is_none());
    let fresh = plan_json(None, fragment).unwrap().unwrap();
    assert!(plan_json(Some(&fresh), fragment).unwrap().is_none());
    assert_eq!(plan_json(None, "{}").unwrap().as_deref(), Some("{}\n"));
    assert!(plan_json(Some("{}"), "{}").unwrap().is_none());
}

#[test]
fn json_merge_merges_objects_recursively_and_preserves_unmanaged_keys() {
    let original = "{\n\
        \"Unmanaged\": \"keep\",\n\
        \"Managed\": false,\n\
        \"Nested\": {\n\
            \"Keep\": 1,\n\
            \"Override\": \"old\"\n\
        }\n\
    }\n";
    let fragment = "{\n\
        \"Managed\": true,\n\
        \"Added\": [1, 2],\n\
        \"Nested\": {\n\
            \"Override\": \"new\",\n\
            \"Extra\": true\n\
        }\n\
    }\n";
    let merged = merge_json(original, fragment);
    assert!(merged.ends_with('\n'));
    let parsed: serde_json::Value = serde_json::from_str(&merged).unwrap();
    assert_eq!(parsed["Unmanaged"], serde_json::json!("keep"));
    assert_eq!(parsed["Managed"], serde_json::json!(true));
    assert_eq!(parsed["Added"], serde_json::json!([1, 2]));
    assert_eq!(parsed["Nested"]["Keep"], serde_json::json!(1));
    assert_eq!(parsed["Nested"]["Override"], serde_json::json!("new"));
    assert_eq!(parsed["Nested"]["Extra"], serde_json::json!(true));
}

#[test]
fn json_convergence_owns_arrays_as_a_whole_and_accepts_empty_current() {
    let fragment = r#"{
        "Enabled": true,
        "Rules": [{ "name": "a" }, { "name": "b" }]
    }"#;
    let fresh = merge_json("   \n", fragment);

    let current = r#"{
        "Enabled": true,
        "Sibling": "kept",
        "Rules": [{ "name": "a" }, { "name": "b" }]
    }"#;
    assert!(plan_json(Some(current), fragment).unwrap().is_none());

    for changed in [
        r#"{ "Enabled": true, "Rules": [{ "name": "a", "extra": 1 }, { "name": "b" }] }"#,
        r#"{ "Enabled": true, "Rules": [{ "name": "b" }, { "name": "a" }] }"#,
        r#"{ "Enabled": true, "Rules": [{ "name": "a" }] }"#,
        r#"{ "Enabled": "true", "Rules": [{ "name": "a" }, { "name": "b" }] }"#,
    ] {
        assert_eq!(merge_json(changed, fragment), fresh, "{changed}");
    }

    let replaced = merge_json(
        r#"{ "Nested": "scalar", "Keep": 1 }"#,
        r#"{ "Nested": { "k": true } }"#,
    );
    let parsed: serde_json::Value = serde_json::from_str(&replaced).unwrap();
    assert_eq!(parsed["Keep"], serde_json::json!(1));
    assert_eq!(parsed["Nested"], serde_json::json!({ "k": true }));
}

#[test]
fn json_validation_rejects_malformed_empty_non_object_and_duplicate_keys() {
    for invalid in [
        "",
        "   \n",
        "[]",
        "true",
        "\"text\"",
        "{broken",
        "{} trailing",
        r#"{ "a": 1, "a": 2 }"#,
        r#"{ "nested": { "k": 1, "k": 1 } }"#,
        r#"{ "items": [{ "k": 1, "k": 2 }] }"#,
        r#"{ "items": [{ "k": 1, "\u006b": 2 }] }"#,
        r#"{ "items": [1,] }"#,
        r#"{ "items": ["\uD800"] }"#,
    ] {
        assert!(
            validate_fragment(MergeStrategy::Json, invalid).is_err(),
            "fragment should fail: {invalid}"
        );
    }

    for invalid_target in [
        "[]",
        "{broken",
        "{} trailing",
        r#"{ "a": 1, "a": 2 }"#,
        r#"{ "unmanaged": [{ "k": 1, "\u006b": 2 }] }"#,
    ] {
        assert!(
            plan_json(Some(invalid_target), r#"{ "a": 1 }"#).is_err(),
            "target should fail merge: {invalid_target}"
        );
    }
}

#[test]
fn json_resource_assesses_missing_matching_and_invalid_targets() {
    let dir = tempfile::tempdir().unwrap();
    let source_dir = dir.path().join("system/chromium/policies/managed");
    fs::create_dir_all(&source_dir).unwrap();
    let fragment = "{\n  \"PromotionsEnabled\": false\n}\n";
    fs::write(source_dir.join("dotfiles.json"), fragment).unwrap();
    let target = dir.path().join("etc-dotfiles.json");
    let res = fixture_resource(
        entry(
            dir.path(),
            &target,
            "chromium/policies/managed/dotfiles.json",
            MergeStrategy::Json,
        ),
        Arc::new(MockExecutor::new()),
    );

    assert!(matches!(res.discover().unwrap(), PlannedState::Missing(_)));

    fs::write(
        &target,
        "{\n  \"PromotionsEnabled\": false,\n  \"AdminOnly\": true\n}\n",
    )
    .unwrap();
    assert!(matches!(res.discover().unwrap(), PlannedState::Correct));

    fs::write(&target, "[]\n").unwrap();
    assert!(matches!(
        res.discover().unwrap(),
        PlannedState::Invalid { .. }
    ));
}

#[cfg(unix)]
#[test]
fn private_json_preparation_merges_and_detects_convergence() {
    let fixture = PrivateStage::new("target");
    let original = "{\n  \"Unmanaged\": \"keep\",\n  \"Nested\": {\n    \"Sibling\": 7,\n    \"Managed\": false\n  }\n}\n";
    let fragment = "{\n  \"Nested\": {\n    \"Managed\": true\n  }\n}\n";
    fixture.write_target(original);

    assert_eq!(fixture.prepare(fragment, "json").unwrap(), "prepared");
    let staged = fixture.staged_contents("input");
    assert!(
        plan_json(Some(&staged), fragment).unwrap().is_none(),
        "{staged}"
    );
    let parsed: serde_json::Value = serde_json::from_str(&staged).unwrap();
    assert_eq!(parsed["Unmanaged"], serde_json::json!("keep"));
    assert_eq!(parsed["Nested"]["Sibling"], serde_json::json!(7));
    assert_eq!(parsed["Nested"]["Managed"], serde_json::json!(true));
    assert_eq!(fixture.staged_contents("original"), original);
    assert_eq!(fixture.target_contents(), original);

    fs::rename(fixture.stage.join("input"), &fixture.target).unwrap();
    fs::remove_file(fixture.stage.join("original")).unwrap();
    assert_eq!(
        fixture.prepare(fragment, "json").unwrap(),
        "already-correct"
    );
    assert!(fixture.stage_is_empty());
}

#[test]
fn json_merge_replaces_nested_objects_with_scalars_and_detects_type_mismatches() {
    let object_current = r#"{ "Nested": { "k": 1 }, "Keep": 1 }"#;
    let scalar_fragment = r#"{ "Nested": "scalar" }"#;
    let merged_to_scalar = merge_json(object_current, scalar_fragment);
    let parsed: serde_json::Value = serde_json::from_str(&merged_to_scalar).unwrap();
    assert_eq!(parsed["Keep"], serde_json::json!(1));
    assert_eq!(parsed["Nested"], serde_json::json!("scalar"));

    let scalar_current = r#"{ "Nested": "scalar", "Keep": 1 }"#;
    let object_fragment = r#"{ "Nested": { "k": true } }"#;
    let merged_to_object = merge_json(scalar_current, object_fragment);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&merged_to_object).unwrap(),
        serde_json::json!({"Keep": 1, "Nested": {"k": true}})
    );
}
