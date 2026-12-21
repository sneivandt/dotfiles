use anyhow::{Context as _, Result, bail};
use std::path::Path;

use super::target_capture::apply_target_captures;
use super::{Symlink, path_segments, resolve_symlinks_dir, validate_paths};

/// Expand full-segment `*` patterns, substituting each single-segment source
/// capture into the corresponding target wildcard in order. Reject malformed,
/// unmatched, or mismatched patterns.
pub(crate) fn expand_glob_patterns(symlinks: &[Symlink], fallback: &Path) -> Result<Vec<Symlink>> {
    expand_glob_patterns_with_policy(symlinks, fallback, false)
}

/// Allow absent source trees while preserving pattern and inspection errors.
pub(crate) fn expand_optional_glob_patterns(
    symlinks: &[Symlink],
    fallback: &Path,
) -> Result<Vec<Symlink>> {
    expand_glob_patterns_with_policy(symlinks, fallback, true)
}

fn expand_glob_patterns_with_policy(
    symlinks: &[Symlink],
    fallback: &Path,
    allow_empty: bool,
) -> Result<Vec<Symlink>> {
    let mut expanded = Vec::new();
    for symlink in symlinks {
        expanded.extend(expand_one(symlink, fallback, allow_empty)?);
    }
    Ok(expanded)
}

fn expand_one(symlink: &Symlink, fallback: &Path, allow_empty: bool) -> Result<Vec<Symlink>> {
    let source_wildcards = validate_supported_pattern("source", &symlink.source)?;
    let target = symlink.target.as_deref();
    let target_wildcards = match target {
        Some(pattern) => validate_supported_pattern("target", pattern)?,
        None => 0,
    };
    if source_wildcards == 0 {
        if let Some(pattern) = target
            && target_wildcards > 0
        {
            bail!(
                "target pattern '{pattern}' contains '*' but source '{}' is not a glob",
                symlink.source
            );
        }
        return Ok(vec![symlink.clone()]);
    }
    validate_paths(symlink)?;
    if let Some(pattern) = target
        && source_wildcards != target_wildcards
    {
        bail!(
            "source pattern '{}' has {source_wildcards} wildcard(s), but target pattern '{pattern}' has {target_wildcards}",
            symlink.source
        );
    }

    let symlinks_dir = resolve_symlinks_dir(symlink, fallback);
    let mut expanded = Vec::new();
    expand_segments(
        &symlinks_dir,
        path_segments(&symlink.source),
        Path::new(""),
        &mut Vec::with_capacity(source_wildcards),
        &mut |relative, captures| {
            expanded.push(Symlink {
                source: path_to_config_string(relative),
                target: target
                    .map(|target| apply_target_captures(target, captures))
                    .transpose()?,
                allow_external_target: symlink.allow_external_target,
                origin: symlink.origin.clone(),
            });
            Ok(())
        },
    )
    .with_context(|| {
        format!(
            "expanding symlink glob '{}' under {}",
            symlink.source,
            symlinks_dir.display()
        )
    })?;
    if expanded.is_empty() && !allow_empty {
        bail!(
            "symlink glob '{}' matched no entries under {}",
            symlink.source,
            symlinks_dir.display()
        );
    }

    expanded.sort_by(|left, right| left.source.cmp(&right.source));
    Ok(expanded)
}

fn validate_supported_pattern(kind: &str, pattern: &str) -> Result<usize> {
    let mut wildcards = 0;
    for segment in path_segments(pattern) {
        if segment == "**" {
            bail!("{kind} pattern '{pattern}' uses unsupported recursive wildcard '**'");
        }
        if segment == "*" {
            wildcards += 1;
        } else if segment.contains('*') {
            bail!(
                "{kind} pattern '{pattern}' uses unsupported wildcard segment '{segment}'; only a full path segment '*' is supported"
            );
        }
    }
    Ok(wildcards)
}

fn expand_segments<'a>(
    base: &Path,
    mut remaining: impl Iterator<Item = &'a str> + Clone,
    relative: &Path,
    captures: &mut Vec<String>,
    emit: &mut impl FnMut(&Path, &[String]) -> Result<()>,
) -> Result<()> {
    let current = base.join(relative);
    let Some(metadata) =
        crate::infra::fs::symlink_metadata_optional(&current, "inspect glob source")?
    else {
        return Ok(());
    };
    let Some(segment) = remaining.next() else {
        // Include terminal symlinks even when dangling: source validation must
        // report them rather than silently dropping a configured entry.
        return emit(relative, captures);
    };

    // Inspect the entry itself; never descend through directory symlinks.
    if !metadata.file_type().is_dir() {
        return Ok(());
    }

    if segment == "*" {
        let mut entries: Vec<_> = std::fs::read_dir(&current)
            .with_context(|| format!("reading directory {}", current.display()))?
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("reading directory entry in {}", current.display()))?;
        entries.sort_by_key(std::fs::DirEntry::path);

        for entry in entries {
            #[expect(
                clippy::unnecessary_debug_formatting,
                reason = "escape non-UTF-8 bytes so distinct filenames remain distinguishable"
            )]
            let capture = entry.file_name().into_string().map_err(|name| {
                anyhow::anyhow!(
                    "source glob entry name is not valid UTF-8: {:?}",
                    current.join(name)
                )
            })?;
            let next = relative.join(&capture);
            captures.push(capture);
            expand_segments(base, remaining.clone(), &next, captures, emit)?;
            captures.pop();
        }
        return Ok(());
    }

    expand_segments(base, remaining, &relative.join(segment), captures, emit)
}

fn path_to_config_string(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::infra::config::test_helpers::{assert_mentions, assert_messages};
    use crate::test_helpers::symlink;

    #[test]
    fn glob_does_not_descend_through_symlinks_before_literal_segments() {
        let fixture = tempfile::tempdir_in(".").unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let apps = root.join("symlinks/apps");
        let outside = root.join("outside");
        for directory in [apps.join("managed/nested"), outside.join("nested")] {
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("file"), "fixture").unwrap();
        }
        std::os::unix::fs::symlink(&outside, apps.join("escaped")).unwrap();
        for pattern in ["apps/*/nested/file", "apps/*/nested/*"] {
            let entry = symlink(pattern, None);
            let expanded = expand_glob_patterns(&[entry], &root).unwrap();
            assert_eq!(expanded.len(), 1, "{pattern}: {expanded:?}");
            assert_eq!(expanded[0].source, "apps/managed/nested/file");
        }

        let entry = symlink("apps/escaped/nested/*", None);
        let error = expand_glob_patterns(&[entry], &root).unwrap_err();
        assert!(error.to_string().contains("matched no entries"), "{error}");
    }

    #[test]
    fn glob_still_includes_terminal_symlinks() {
        let fixture = tempfile::tempdir_in(".").unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let apps = root.join("symlinks/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(root.join("symlinks/file"), "fixture").unwrap();
        std::os::unix::fs::symlink("../file", apps.join("alias")).unwrap();
        let entry = symlink("apps/*", None);

        let expanded = expand_glob_patterns(&[entry], &root).unwrap();
        assert_eq!(expanded.len(), 1);
        assert_eq!(expanded[0].source, "apps/alias");
    }

    #[test]
    fn glob_retains_dangling_terminal_symlinks_alongside_valid_matches() {
        let fixture = tempfile::tempdir().unwrap();
        let apps = fixture.path().join("symlinks/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("valid"), "fixture").unwrap();
        std::os::unix::fs::symlink("missing", apps.join("dangling")).unwrap();
        for (source, expected) in [
            ("apps/*", vec!["apps/dangling", "apps/valid"]),
            ("*/dangling", vec!["apps/dangling"]),
        ] {
            let entries = expand_glob_patterns(&[symlink(source, None)], fixture.path()).unwrap();
            assert_eq!(
                entries
                    .iter()
                    .map(|entry| entry.source.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            let diagnostics = super::super::validate(&entries, fixture.path());
            assert_messages(&diagnostics, None, &["dangling"]);
        }
    }

    #[test]
    fn glob_reports_metadata_errors_even_when_another_branch_matches() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = tempfile::tempdir().unwrap();
        let apps = fixture.path().join("symlinks/apps");
        let denied = apps.join("denied");
        for directory in [&denied, &apps.join("valid")] {
            std::fs::create_dir_all(directory.join("nested")).unwrap();
            std::fs::write(directory.join("nested/file"), "fixture").unwrap();
        }
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000)).unwrap();
        let probe = std::fs::symlink_metadata(denied.join("nested"));
        let result = expand_glob_patterns(&[symlink("apps/*/nested/*", None)], fixture.path());
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Root can bypass permission bits; the permission-error case requires
        // an unprivileged runner (as used by normal local and CI tests).
        if probe.is_ok() {
            return;
        }
        assert_eq!(
            probe.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        let error = format!("{:#}", result.unwrap_err());
        assert_mentions(&error, &["inspect glob source", "denied/nested"]);
    }

    #[test]
    fn glob_rejects_non_utf8_captures_instead_of_aliasing_another_entry() {
        use std::os::unix::ffi::OsStrExt as _;

        let fixture = tempfile::tempdir_in(".").unwrap();
        let apps = fixture.path().join("symlinks/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join(std::ffi::OsStr::from_bytes(b"\xff")), "invalid").unwrap();
        std::fs::write(apps.join("\u{fffd}"), "valid Unicode").unwrap();
        let entry = symlink("apps/*", Some(".apps/*"));

        let error = expand_glob_patterns(&[entry], fixture.path()).unwrap_err();
        assert!(format!("{error:#}").contains("UTF-8"), "{error:#}");
    }

    #[test]
    fn optional_glob_allows_absent_sources_but_surfaces_non_enumerable_directory_errors() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = tempfile::tempdir().unwrap();
        let absent = fixture.path().join("absent-overlay");
        assert!(
            expand_optional_glob_patterns(&[symlink("apm/config/*", None)], &absent)
                .unwrap()
                .is_empty()
        );

        let root = fixture.path().join("repo");
        let dir = root.join("symlinks/apm/config");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("desktop.yml"), "name: desktop\n").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o111)).unwrap();
        let probe = std::fs::read_dir(&dir);
        let result = expand_optional_glob_patterns(&[symlink("apm/config/*", None)], &root);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        if probe.is_ok() {
            return;
        }
        assert_eq!(
            probe.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        let error = format!("{:#}", result.unwrap_err());
        assert_mentions(&error, &["expanding symlink glob", "reading directory"]);
    }

    #[test]
    fn validate_supported_pattern_rejects_recursive_and_partial_wildcards() {
        validate_supported_pattern("source", "apm/config/*").unwrap();
        assert!(validate_supported_pattern("source", "apm/**/config").is_err());
        assert!(validate_supported_pattern("source", "apm/con*fig").is_err());
    }
}
