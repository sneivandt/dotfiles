use super::Symlink;
use anyhow::{Result, bail};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::infra::fs::path_identity;

/// Reject symlink entries that resolve to the same or overlapping targets.
pub(crate) fn validate_unique_targets(symlinks: &[Symlink]) -> Result<()> {
    validate_target_paths(
        symlinks
            .iter()
            .map(|symlink| (symlink.target_path().into_owned(), symlink.source.clone())),
    )
}

pub(crate) fn validate_target_paths(
    paths: impl IntoIterator<Item = (PathBuf, String)>,
) -> Result<()> {
    let mut targets = BTreeMap::<Vec<OsString>, (usize, PathBuf, String)>::new();
    for (index, (target, source)) in paths.into_iter().enumerate() {
        let segments = path_identity(&target);
        // Accepted targets never overlap, so only the nearest predecessor
        // can be an ancestor. Descendants form one contiguous range.
        if let Some((existing_segments, (_, existing_target, existing_source))) =
            targets.range::<Vec<_>, _>(..=&segments).next_back()
            && segments.starts_with(existing_segments)
        {
            let existing_target = existing_target.display();
            let target = target.display();
            if existing_segments == &segments {
                bail!(
                    "symlink target collision for '{target}': '{existing_source}' and '{source}' both map to the same target",
                );
            }

            bail!(
                "symlink target overlap: '{existing_source}' maps to parent target '{existing_target}', which contains target '{target}' for '{source}'",
            );
        }
        // Report the first declared child, not the alphabetically first one.
        if let Some((_, (_, child, child_source))) = targets
            .range::<Vec<_>, _>(&segments..)
            .take_while(|(key, _)| key.starts_with(&segments))
            .min_by_key(|(_, (order, _, _))| *order)
        {
            bail!(
                "symlink target overlap: '{source}' maps to parent target '{}', which contains target '{}' for '{child_source}'",
                target.display(),
                child.display(),
            );
        }
        targets.insert(segments, (index, target, source));
    }
    Ok(())
}

pub(crate) fn target_identity(symlink: &Symlink) -> Vec<OsString> {
    path_identity(&symlink.target_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::config::test_helpers::assert_mentions;
    use crate::test_helpers::symlink;

    #[test]
    fn default_and_explicit_aliases_have_one_target_identity() {
        for (source, target) in [
            ("bashrc", ".bashrc"),
            ("config/example", ".config/example"),
            ("config/git/config", ".config/git/config"),
            (".hidden", "..hidden"),
        ] {
            let dotted = format!("././{}/.", source.replace('/', "//./"));
            let explicit = format!("./{}/.", target.replace('/', "/./"));
            let aliases = [
                symlink(source, None),
                symlink(&dotted, None),
                symlink("one", Some(target)),
                symlink("two", Some(target)),
                symlink("three", Some(&explicit)),
            ];
            let identity = path_identity(std::path::Path::new(target));
            for (index, entry) in aliases.iter().enumerate() {
                if entry.target.is_none() {
                    assert_eq!(entry.target_path().as_os_str(), target, "{entry:?}");
                }
                assert_eq!(target_identity(entry), identity, "{entry:?}");
                for other in &aliases[..index] {
                    let pair = [other.clone(), entry.clone()];
                    let error = validate_unique_targets(&pair).unwrap_err();
                    assert_mentions(
                        &error.to_string(),
                        &["collision", &other.source, &entry.source],
                    );
                }
            }
        }
    }

    #[test]
    fn overlap_identifies_the_parent_and_child_in_either_order() {
        for child in [
            ".config/example/file",
            "./.config/example/settings",
            ".config/./example/settings",
            ".config/example/./settings",
            ".config//example/nested/settings",
        ] {
            let parent = symlink("./config/example", None);
            let mut entries = [parent, symlink("child", Some(child))];
            let error = validate_unique_targets(&entries).unwrap_err().to_string();
            assert_mentions(
                &error,
                &["overlap", "parent target '.config/example'", child],
            );
            entries.reverse();
            assert_eq!(
                validate_unique_targets(&entries).unwrap_err().to_string(),
                error
            );
        }
    }

    #[test]
    fn case_and_separator_aliases_follow_platform_semantics() {
        for (target, kind) in [
            (".CONFIG/EXAMPLE", "collision"),
            (".CONFIG/EXAMPLE/settings", "overlap"),
            (r".config\.\example", "collision"),
            (r".config\.\example\settings", "overlap"),
        ] {
            let parent = symlink("config/example", None);
            let other = symlink("other", Some(target));
            for entries in [[parent.clone(), other.clone()], [other, parent]] {
                let result = validate_unique_targets(&entries);
                if cfg!(windows) {
                    let error = result.unwrap_err();
                    assert!(error.to_string().contains(kind), "{error}");
                } else {
                    result.unwrap();
                }
            }
        }
    }

    #[test]
    fn overlap_reports_the_first_declared_child_across_unrelated_targets() {
        let error = validate_unique_targets(&[
            symlink("unrelated", Some(".config/app-extra/a")),
            symlink("first", Some(".config/app/z")),
            symlink("second", Some(".config/app/a")),
            symlink("parent", Some(".config/app")),
        ])
        .unwrap_err();
        assert_mentions(
            &error.to_string(),
            &[
                "parent target '.config/app'",
                "target '.config/app/z' for 'first'",
            ],
        );
    }

    #[test]
    fn normalized_siblings_and_similar_names_remain_distinct() {
        validate_unique_targets(&[
            symlink("one", Some(".config/./example/one")),
            symlink("two", Some("./.config/example/two")),
            symlink("three", Some(".config/./example-extra")),
            symlink("four", Some(".config/example/one-extra/file")),
        ])
        .unwrap();
    }
}
