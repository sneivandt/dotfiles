use super::*;
use crate::infra::config::category_matcher::Category;
use crate::infra::config::test_helpers::{
    assert_mentions, assert_messages, rejects_toml, write_temp_toml,
};
use crate::infra::config::test_load_missing_returns_empty;
use crate::test_helpers::symlink;

rejects_toml! {
    "test.toml", |path| load(path, &[Category::Base]);
    unknown_key_in_symlink_table_is_rejected: r#"[base]
symlinks = [{ source = "bashrc", targett = ".bashrc" }]
"# => "targett";
    unknown_section_field_is_rejected: r#"[base]
symlink = ["bashrc"]
"# => "symlink";
    load_returns_error_on_malformed_toml: "[base\nsymlinks = [\"bashrc\"";
    load_returns_error_on_type_mismatch: "[base]\nsymlinks = \"not-an-array\"\n";
}

#[test]
fn load_base_symlinks() {
    let (_dir, path) = write_temp_toml(
        r#"[base]
symlinks = ["bashrc", "config/git/config"]

[desktop]
symlinks = ["config/i3"]
"#,
    );
    let symlinks: Vec<Symlink> = load(&path, &[Category::Base]).unwrap();
    assert_eq!(symlinks.len(), 2);
    assert_eq!(symlinks[0].source, "bashrc");
    assert_eq!(symlinks[1].source, "config/git/config");
}

#[test]
fn load_multi_category() {
    let (_dir, path) = write_temp_toml(
        r#"[base]
symlinks = ["bashrc"]

["arch-desktop"]
symlinks = ["config/i3"]
"#,
    );
    let symlinks: Vec<Symlink> =
        load(&path, &[Category::Base, Category::Arch, Category::Desktop]).unwrap();
    assert_eq!(symlinks.len(), 2);
}

#[test]
fn load_explicit_target_override() {
    let (_dir, path) = write_temp_toml(
        r#"[base]
symlinks = [
  "bashrc",
  { source = "config/something", target = ".custom-name" },
]
"#,
    );
    let symlinks: Vec<Symlink> = load(&path, &[Category::Base]).unwrap();
    assert_eq!(symlinks.len(), 2);
    assert_eq!(symlinks[0].source, "bashrc");
    assert!(symlinks[0].target.is_none());
    assert_eq!(symlinks[1].source, "config/something");
    assert_eq!(symlinks[1].target.as_deref(), Some(".custom-name"));
}

#[test]
fn load_allows_canonical_source_with_distinct_targets() {
    let (_dir, path) = write_temp_toml(
        r#"[base]
symlinks = ["config/shared"]

[windows]
symlinks = [
  { source = "config/shared", target = "AppData/Example/config" },
  { source = "config/shared", target = "Documents/Example/config" },
]
"#,
    );

    let symlinks = load(&path, &[Category::Base, Category::Windows]).unwrap();

    assert_eq!(symlinks.len(), 3);
    validate_unique_targets(&symlinks).unwrap();
}

#[test]
fn load_all_ignores_category_filters() {
    let (_dir, path) = write_temp_toml(
        r#"[base]
symlinks = ["bashrc"]

[desktop]
symlinks = ["config/i3"]

[windows]
symlinks = [{ source = "Documents/pwsh", target = "Documents/pwsh" }]
"#,
    );

    let symlinks = load_all(&path).unwrap();

    assert_eq!(symlinks.len(), 3);
    assert_eq!(symlinks[0].source, "bashrc");
    assert_eq!(symlinks[1].source, "config/i3");
    assert_eq!(symlinks[2].source, "Documents/pwsh");
}

test_load_missing_returns_empty!(load);

#[test]
fn validate_reports_missing_absolute_and_traversing_sources() {
    for (source, count, messages) in [
        ("nonexistent.txt", Some(1), &["does not exist"][..]),
        (
            "/absolute/path",
            Some(2),
            &["should be relative", "does not exist"],
        ),
        ("../outside", None, &["'..'"]),
    ] {
        let root = tempfile::tempdir().unwrap();
        let diagnostics = validate(&[symlink(source, None)], root.path());
        assert_messages(&diagnostics, count, messages);
    }
}

#[test]
fn validation_rejects_paths_that_only_name_their_root() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("symlinks")).unwrap();
    std::fs::write(root.path().join("symlinks/file"), "content").unwrap();

    for path in ["", ".", "./", "././"] {
        for (source, target, code) in [
            (path, ".safe", "symlink.root-source"),
            ("file", path, "symlink.root-target"),
        ] {
            let entry = symlink(source, Some(target));
            assert!(validate_paths(&entry).is_err(), "{entry:?}");
            let diagnostics = validate(&[entry], root.path());
            assert_eq!(diagnostics.len(), 1, "{path:?}: {diagnostics:?}");
            assert_eq!(diagnostics[0].code.to_string(), code);
            assert_eq!(diagnostics[0].source, SYMLINKS_TOML);
            assert_eq!(diagnostics[0].item, source);
            assert_eq!(
                diagnostics[0].severity,
                crate::infra::config::Severity::Error
            );
            assert!(diagnostics[0].message.contains("must name"));
        }
    }
}

#[test]
fn source_and_target_require_relative_paths_without_parent_components() {
    for path in [
        "a",
        "./bashrc",
        "./config/./git/config",
        ".hidden",
        "..hidden",
    ] {
        validate_paths(&symlink(path, Some(path))).unwrap();
    }
    for (path, reason) in [
        ("/abs/path", "must be relative"),
        (r"\win\path", "must be relative"),
        (r"C:\drive\path", "must be relative"),
        ("D:rel", "must be relative"),
        ("./../outside", "must not contain '..'"),
        (r".\..\outside", "must not contain '..'"),
        (r"config/..\outside", "must not contain '..'"),
    ] {
        for (kind, entry) in [
            ("source", symlink(path, None)),
            ("target", symlink("file", Some(path))),
        ] {
            let error = validate_paths(&entry).unwrap_err();
            assert_mentions(&error.to_string(), &[kind, path, reason]);
        }
    }
}

#[test]
fn optional_and_required_globs_reject_the_same_invalid_patterns() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    for (source, target, fragment) in [
        ("../*", "../../outside", "must not contain '..'"),
        ("skills/*", "../*", "must not contain '..'"),
        ("file", ".config/*", "source 'file' is not a glob"),
        ("skills/*", ".copilot/skills", "wildcard"),
        ("skills/**", ".copilot/skills/*", "recursive wildcard"),
        (
            "skill*s",
            ".copilot/skills/*",
            "unsupported wildcard segment",
        ),
        (
            "skills/*",
            ".copilot/sk*lls/*",
            "unsupported wildcard segment",
        ),
        (
            "skills/*",
            ".copilot/*/*",
            "target pattern '.copilot/*/*' has 2",
        ),
    ] {
        let entries = [symlink(source, Some(target))];
        let err = expand_glob_patterns(&entries, fixture.path()).unwrap_err();
        assert!(
            err.to_string().contains(fragment),
            "{source} -> {target}: {err}"
        );
        let optional = expand_optional_glob_patterns(&entries, fixture.path()).unwrap_err();
        assert_eq!(optional.to_string(), err.to_string());
    }
}

#[test]
fn multiple_glob_captures_preserve_order_sorting_and_origin() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let origin = fixture.path().join("origin");
    let fallback = fixture.path().join("fallback");
    for (root, relative) in [
        (&origin, "zeta/b.conf"),
        (&origin, "alpha/z.conf"),
        (&origin, "alpha/a.conf"),
        (&origin, "alpha-extra/c.conf"),
        (&fallback, "wrong/ignored.conf"),
    ] {
        let path = root.join("symlinks").join("apps").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "fixture").unwrap();
    }
    let pattern = Symlink {
        source: "apps/*/*".into(),
        target: Some(".config/*/managed/*".into()),
        allow_external_target: true,
        origin: Some(origin.clone()),
    };

    let expanded = expand_glob_patterns(&[pattern], &fallback).unwrap();

    assert_eq!(
        expanded
            .iter()
            .map(|entry| (entry.source.as_str(), entry.target.as_deref()))
            .collect::<Vec<_>>(),
        [
            (
                "apps/alpha-extra/c.conf",
                Some(".config/alpha-extra/managed/c.conf")
            ),
            ("apps/alpha/a.conf", Some(".config/alpha/managed/a.conf")),
            ("apps/alpha/z.conf", Some(".config/alpha/managed/z.conf")),
            ("apps/zeta/b.conf", Some(".config/zeta/managed/b.conf")),
        ],
    );
    assert!(
        expanded
            .iter()
            .all(|entry| entry.origin.as_ref() == Some(&origin))
    );
    assert!(expanded.iter().all(|entry| entry.allow_external_target));
}

#[test]
fn only_optional_globs_allow_unmatched_patterns() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    std::fs::create_dir_all(fixture.path().join("symlinks/empty")).unwrap();
    let absent = fixture.path().join("absent-overlay");
    for (root, pattern) in [
        (absent.as_path(), "missing/*"),
        (fixture.path(), "missing/*"),
        (fixture.path(), "empty/*"),
    ] {
        let entries = [symlink(pattern, None)];
        let error = expand_glob_patterns(&entries, root).unwrap_err();
        assert_mentions(&error.to_string(), &[pattern, "matched no entries"]);
        assert!(
            expand_optional_glob_patterns(&entries, root)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn validate_rejects_absolute_and_traversing_targets() {
    for (target, fragment) in [
        ("/etc/passwd", "should be relative to $HOME directory"),
        ("../../etc/passwd", "'..'"),
        (r".\", "target must name a file or directory below $HOME"),
        (r".\.", "target must name a file or directory below $HOME"),
    ] {
        let root = tempfile::tempdir_in(".").unwrap();
        let sources = root.path().join("symlinks");
        std::fs::create_dir_all(&sources).unwrap();
        std::fs::write(sources.join("bashrc"), "").unwrap();
        let warnings = validate(&[symlink("bashrc", Some(target))], root.path());
        assert_messages(&warnings, Some(1), &[fragment]);
    }
}

#[cfg(unix)]
#[test]
fn validate_detects_source_symlink_outside_root() {
    let temp_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let symlinks_dir = temp_dir.path().join("symlinks");
    std::fs::create_dir_all(&symlinks_dir).unwrap();
    let outside = outside_dir.path().join("outside");
    std::fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, symlinks_dir.join("escaped")).unwrap();
    let symlink = symlink("escaped", None);

    let diagnostics = validate(std::slice::from_ref(&symlink), temp_dir.path());

    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].code.to_string(),
        "symlink.source-outside-root"
    );
    assert!(diagnostics[0].message.contains("outside"));
}

#[cfg(unix)]
#[test]
fn inaccessible_source_is_not_reported_as_missing_and_recovers_after_access_is_restored() {
    use crate::infra::config::Severity;
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = tempfile::tempdir().unwrap();
    let dir = fixture.path().join("symlinks/locked");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("config");
    std::fs::write(&source, "custom").unwrap();
    let entries = [symlink("locked/config", None)];
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let diagnostics = validate(&entries, fixture.path());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("expected one source inspection error, got {diagnostics:?}");
    };
    assert_eq!(diagnostic.code, SYMLINK_SOURCE_INSPECTION);
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!(diagnostic.source, "symlinks.toml");
    assert_eq!(diagnostic.item, "locked/config");
    assert!(diagnostic.message.contains(&source.display().to_string()));
    assert!(validate(&entries, fixture.path()).is_empty());
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "custom");
    std::fs::remove_file(source).unwrap();
    assert_eq!(
        validate(&entries, fixture.path())[0].code,
        SYMLINK_SOURCE_MISSING
    );
}

#[cfg(unix)]
#[test]
fn validate_allows_source_symlink_inside_root() {
    let temp_dir = tempfile::tempdir().unwrap();
    let symlinks_dir = temp_dir.path().join("symlinks");
    std::fs::create_dir_all(&symlinks_dir).unwrap();
    let canonical = symlinks_dir.join("canonical");
    std::fs::write(&canonical, "inside").unwrap();
    std::os::unix::fs::symlink(&canonical, symlinks_dir.join("alias")).unwrap();
    let symlink = symlink("alias", None);

    assert!(validate(&[symlink], temp_dir.path()).is_empty());
}

#[test]
fn directory_globs_conflict_with_literal_aliases_of_expanded_targets() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let names = ["alpha", "bravo"];
    for name in names {
        std::fs::create_dir_all(fixture.path().join("symlinks/skills").join(name)).unwrap();
    }
    for (target, prefix) in [
        (None, ".skills"),
        (Some(".copilot/skills/*"), ".copilot/skills"),
    ] {
        let entries = [symlink("skills/*", target)];
        let mut expanded = expand_glob_patterns(&entries, fixture.path()).unwrap();
        assert_eq!(expanded.len(), names.len());
        for (entry, name) in expanded.iter().zip(names) {
            assert_eq!(entry.source, format!("skills/{name}"));
            assert_eq!(entry.target, target.map(|_| format!("{prefix}/{name}")));
        }
        validate_unique_targets(&expanded).unwrap();
        expanded.push(symlink("other", Some(&format!("{prefix}/./alpha"))));
        let error = validate_unique_targets(&expanded).unwrap_err();
        assert_mentions(&error.to_string(), &["collision", "skills/alpha", "other"]);
    }
}

#[cfg(unix)]
#[test]
fn path_segments_does_not_split_backslashes_on_unix() {
    assert_eq!(
        path_segments(r"dir\with\slash/file").collect::<Vec<_>>(),
        vec![r"dir\with\slash", "file"]
    );
}

#[test]
fn declaring_section_matches_exact_source_and_target_within_selected_categories() {
    let dir = tempfile::tempdir_in(".").unwrap();
    std::fs::create_dir_all(dir.path().join("conf")).unwrap();
    std::fs::write(
        dir.path().join("conf").join(SYMLINKS_TOML),
        r#"[base]
symlinks = [
  "bashrc",
  { source = "shared", target = ".first" },
]

[desktop]
symlinks = [
  { source = "shared", target = ".second" },
]
"#,
    )
    .unwrap();

    let selected: Option<&[Category]> = Some(&[Category::Base, Category::Desktop]);
    let base: Option<&[Category]> = Some(&[Category::Base]);
    for (source, target, categories, expected) in [
        ("bashrc", None, selected, Some("base")),
        ("bashrc", Some("./.bashrc"), selected, Some("base")),
        ("shared", Some(".second"), selected, Some("desktop")),
        ("shared", Some(".third"), selected, None),
        ("other", Some(".first"), selected, None),
        ("shared", Some(".second"), base, None),
        ("shared", Some(".second"), None, Some("desktop")),
    ] {
        let entry = symlink(source, target);
        let section = declaring_section(&entry, dir.path(), categories).unwrap();
        assert_eq!(section.as_deref(), expected, "{entry:?}, {categories:?}");
    }
}
