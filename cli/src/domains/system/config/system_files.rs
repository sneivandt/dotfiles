//! Declarative configuration for privileged files below `/etc`.

use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
use serde::{Deserialize, Deserializer};

use super::super::resources::system_file::validate_fragment;
use crate::infra::config::config_section;

/// How a tracked source fragment is combined with an existing target.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum MergeStrategy {
    /// Recursively merge a TOML table, preserving unmanaged keys.
    Toml,
    /// Recursively merge a JSON object, preserving unmanaged keys.
    Json,
    /// Merge INI keys by section, preserving unmanaged keys and sections.
    Ini,
    /// Insert PAM module rules at the end of their matching facility stacks.
    Pam,
    /// Install a dedicated fragment only if the destination does not already exist.
    CreateOnly,
}

impl MergeStrategy {
    /// Return the configured TOML spelling for this merge strategy.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Toml => "toml",
            Self::Json => "json",
            Self::Ini => "ini",
            Self::Pam => "pam",
            Self::CreateOnly => "create-only",
        }
    }
}

/// One tracked source fragment and its privileged target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFile {
    /// Absolute destination below `/etc`, inferred from `source` when omitted.
    pub target: PathBuf,
    /// Relative path below the declaring repository's `system/` directory.
    pub source: PathBuf,
    /// Content-aware merge behavior.
    pub merge: MergeStrategy,
    /// Repository root that declared this entry.
    pub(crate) origin: Option<PathBuf>,
}

impl<'de> Deserialize<'de> for SystemFile {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Entry {
            target: Option<PathBuf>,
            source: PathBuf,
            merge: MergeStrategy,
        }

        let entry = Entry::deserialize(deserializer)?;
        let target = entry
            .target
            .unwrap_or_else(|| Path::new("/etc").join(&entry.source));
        Ok(Self {
            target,
            source: entry.source,
            merge: entry.merge,
            origin: None,
        })
    }
}

impl SystemFile {
    /// Resolve the tracked fragment path.
    #[must_use]
    pub fn source_path(&self) -> PathBuf {
        self.origin
            .as_deref()
            .unwrap_or_else(|| Path::new("."))
            .join("system")
            .join(&self.source)
    }
}

config_section! {
    field: "files",
    ty: SystemFile,
}

/// Load every configured entry without applying category selectors.
#[cfg(test)]
pub(in crate::domains::system) fn load_all(path: &Path) -> Result<Vec<SystemFile>> {
    Ok(
        crate::infra::config::toml_loader::with_optional_document(path, decode)?
            .into_iter()
            .flat_map(|(_, items)| items)
            .collect(),
    )
}

/// TOML filename that backs this config section.
pub(crate) const SYSTEM_FILES_TOML: &str = "system-files.toml";

/// Find the active declaring section for a system file entry.
pub(crate) fn declaring_section(
    entry: &SystemFile,
    root: &Path,
    categories: &[crate::infra::config::category_matcher::Category],
) -> Result<Option<String>> {
    find_declaring_section(entry, root, Some(categories))
}

/// Find the declaring section for a system file across all categories, including inactive ones.
pub(crate) fn declaring_section_any(entry: &SystemFile, root: &Path) -> Result<Option<String>> {
    find_declaring_section(entry, root, None)
}

fn find_declaring_section(
    entry: &SystemFile,
    root: &Path,
    categories: Option<&[crate::infra::config::category_matcher::Category]>,
) -> Result<Option<String>> {
    use crate::infra::config::toml_loader::{ConfigDocument, read_config};
    let origin = entry.origin.as_deref().unwrap_or(root);
    let path = origin.join("conf").join(SYSTEM_FILES_TOML);
    let content = read_config(&path, false)?;
    let sections = decode(&ConfigDocument::parse(&path, &content)?)?;
    for (name, items) in sections {
        if let Some(categories) = categories {
            let selected = crate::infra::config::toml_loader::filter_by_categories(
                vec![(name.clone(), vec![()])],
                categories,
            );
            if selected.is_empty() {
                continue;
            }
        }
        if items
            .iter()
            .any(|item| item.target == entry.target && item.source == entry.source)
        {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// Attach the repository root that owns a batch of entries.
pub(crate) fn set_origin(files: &mut [SystemFile], root: &Path) {
    for file in files {
        file.origin = Some(root.to_path_buf());
    }
}

/// Reject unsafe paths and duplicate targets before tasks are constructed.
pub(crate) fn validate_entries(files: &[SystemFile]) -> Result<()> {
    let mut targets = std::collections::BTreeSet::new();
    for file in files {
        if !file.target.is_absolute()
            || !file.target.starts_with("/etc")
            || file.target == Path::new("/etc")
            || file
                .target
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            bail!(
                "system file target {} must be an absolute path below /etc without '..' components",
                file.target.display()
            );
        }
        if file.source.as_os_str().is_empty()
            || file.source.is_absolute()
            || file
                .source
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            bail!(
                "system file source {} must stay below the system directory",
                file.source.display()
            );
        }
        if !targets.insert(file.target.clone()) {
            bail!(
                "system file target {} is configured more than once",
                file.target.display()
            );
        }
    }
    Ok(())
}

/// Reject active targets that cannot both exist as regular files.
pub(crate) fn validate_target_overlaps(files: &[SystemFile]) -> Result<()> {
    let targets: std::collections::BTreeSet<_> =
        files.iter().map(|file| file.target.as_path()).collect();
    for file in files {
        if let Some(parent) = file
            .target
            .ancestors()
            .skip(1)
            .find(|path| targets.contains(path))
        {
            bail!(
                "system file target overlap: {} is a parent directory of {}",
                parent.display(),
                file.target.display()
            );
        }
    }
    Ok(())
}

/// Validate tracked fragments without reading their installed destinations.
#[must_use]
pub(crate) fn validate(files: &[SystemFile]) -> Vec<crate::infra::config::Diagnostic> {
    use crate::infra::config::{Diagnostic, DiagnosticCode};

    const MISSING_SOURCE: DiagnosticCode = DiagnosticCode::new("system-file", "missing-source");
    const INVALID_FRAGMENT: DiagnosticCode = DiagnosticCode::new("system-file", "invalid-fragment");
    files
        .iter()
        .filter_map(|file| {
            let source = file.source_path();
            let fragment = std::fs::metadata(&source).and_then(|metadata| {
                if !metadata.is_file() {
                    return Err(std::io::Error::other("expected a regular file"));
                }
                std::fs::read_to_string(&source)
            });
            let (code, reason) = match fragment {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    (MISSING_SOURCE, "does not exist".to_string())
                }
                Err(error) => (INVALID_FRAGMENT, format!("could not be read ({error})")),
                Ok(fragment) => (
                    INVALID_FRAGMENT,
                    format!(
                        "is invalid ({:#})",
                        validate_fragment(file.merge, &fragment).err()?
                    ),
                ),
            };
            Some(Diagnostic::error(
                SYSTEM_FILES_TOML,
                file.target.display().to_string(),
                code,
                format!("tracked fragment {} {reason}", source.display()),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::config::category_matcher::Category;
    use crate::infra::config::test_helpers::{rejects_toml, write_temp_toml};

    fn file(target: &str, source: &str) -> SystemFile {
        SystemFile {
            target: PathBuf::from(target),
            source: PathBuf::from(source),
            merge: MergeStrategy::Toml,
            origin: None,
        }
    }

    #[test]
    fn fragment_diagnostics_distinguish_absence_and_non_regular_sources() {
        let fixture = tempfile::tempdir().unwrap();
        let system = fixture.path().join("system");
        std::fs::create_dir(&system).unwrap();
        let source = system.join("fixture.toml");
        let file = SystemFile {
            origin: Some(fixture.path().to_path_buf()),
            ..file("/etc/fixture.toml", "fixture.toml")
        };
        assert_eq!(
            validate(std::slice::from_ref(&file))[0].code.to_string(),
            "system-file.missing-source"
        );
        std::fs::create_dir(&source).unwrap();
        let diagnostics = validate(std::slice::from_ref(&file));
        assert_eq!(
            diagnostics[0].code.to_string(),
            "system-file.invalid-fragment"
        );
        assert!(diagnostics[0].message.contains("expected a regular file"));
        std::fs::remove_dir(&source).unwrap();
        std::fs::write(source, "configured = true").unwrap();
        assert!(validate(&[file]).is_empty());
    }

    #[test]
    fn filters_profile_and_environment_sections() {
        let (_dir, path) = write_temp_toml(
            "[linux]\nfiles = [{ target = '/etc/base', source = 'base', merge = 'toml' }]\n\
             [arch-desktop]\nfiles = [{ target = '/etc/desktop', source = 'desktop', merge = 'pam' }]\n\
             [wsl]\nfiles = [{ target = '/etc/wsl.conf', source = 'wsl.conf', merge = 'ini' }]\n",
        );
        let files = load(&path, &[Category::Linux, Category::Arch, Category::Desktop]).unwrap();
        assert_eq!(files.len(), 2);
        assert!(
            files
                .iter()
                .any(|file| file.target == Path::new("/etc/base"))
        );
        assert!(
            files
                .iter()
                .any(|file| file.target == Path::new("/etc/desktop"))
        );
    }

    #[test]
    fn finds_declaration_by_both_source_and_target_in_selected_categories() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("conf");
        std::fs::create_dir(&conf).unwrap();
        std::fs::write(
            conf.join(SYSTEM_FILES_TOML),
            r"
[base]
files = [
    { target = '/etc/probe', source = 'other', merge = 'toml' },
    { target = '/etc/other', source = 'probe', merge = 'toml' },
]
[desktop]
files = [{ target = '/etc/probe', source = 'probe', merge = 'toml' }]
",
        )
        .unwrap();
        let entry = file("/etc/probe", "probe");
        assert_eq!(
            declaring_section(&entry, dir.path(), &[Category::Base]).unwrap(),
            None
        );
        assert_eq!(
            declaring_section(&entry, dir.path(), &[Category::Desktop])
                .unwrap()
                .as_deref(),
            Some("desktop")
        );
        assert_eq!(
            declaring_section_any(&entry, dir.path())
                .unwrap()
                .as_deref(),
            Some("desktop")
        );
    }

    rejects_toml! {
        "test.toml", |path| load(path, &[Category::Base]);
        rejects_unknown_entry_keys:
            "[base]\nfiles = [{ target = '/etc/x', source = 'x', merge = 'toml', typo = true }]\n" => "typo";
    }

    #[test]
    fn infers_target_from_source_when_omitted() {
        let (_dir, path) = write_temp_toml(
            "[base]\nfiles = [\
             { source = 'codex/requirements.toml', merge = 'toml' }, \
             { target = '/etc/custom.toml', source = 'source.toml', merge = 'toml' }\
             ]\n",
        );

        let files = load_all(&path).unwrap();
        assert_eq!(
            files[0].target,
            PathBuf::from("/etc/codex/requirements.toml")
        );
        assert_eq!(files[1].target, PathBuf::from("/etc/custom.toml"));
    }

    #[cfg(unix)]
    #[test]
    fn validation_rejects_unsafe_and_duplicate_paths() {
        for target in [
            "relative",
            "/etc",
            "/etc/.",
            "/etc-other/x",
            "/home/user/x",
            "/etc/../home/user/x",
            "/etc/./../home/user/x",
            "/etc/sub/../../home/user/x",
            "/etc/sub/../x",
        ] {
            let error = validate_entries(&[file(target, "x")]).unwrap_err();
            assert!(error.to_string().contains("target"), "{target}: {error}");
            assert!(error.to_string().contains("below /etc"), "{error}");
        }
        for source in ["", "/absolute", "../x", "./../x", "sub/../../x"] {
            let error = validate_entries(&[file("/etc/x", source)]).unwrap_err();
            assert!(error.to_string().contains("source"), "{source}: {error}");
        }
        for target in ["/etc/x", "/etc/sub/x", "/etc/./sub/x"] {
            validate_entries(&[file(target, "sub/x")]).unwrap();
        }
        assert!(validate_entries(&[file("/etc/x", "x"), file("/etc/x", "y")]).is_err());
        assert!(validate_entries(&[file("/etc/sub/x", "x"), file("/etc/./sub/x", "y")]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn validation_does_not_treat_windows_targets_as_linux_etc_paths() {
        for target in ["/etc/x", r"C:\etc\x", r"C:\etc\..\home\x", r"\\host\etc\x"] {
            assert!(validate_entries(&[file(target, "x")]).is_err(), "{target}");
        }
    }
}
