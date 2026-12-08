//! Package configuration loading.
use serde::Deserialize;

use crate::infra::config::Diagnostic;
use crate::infra::config::StringOrTable;
use crate::infra::config::config_section;

crate::infra::config::diagnostic_codes! {
    "package";
    PACKAGE_AUR_NOT_ARCH => "aur-not-arch",
    PACKAGE_EMPTY_NAME => "empty-name",
}

/// A package to install.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    /// Package name or identifier (e.g., "git", "Git.Git" for winget).
    pub name: String,
    /// Whether this is an AUR (Arch User Repository) package.
    #[serde(default, rename = "aur")]
    pub is_aur: bool,
}

/// TOML package entry - can be either a string or a table with metadata.
type PackageEntry = StringOrTable<Package>;

config_section! {
    field: "packages",
    entry: PackageEntry,
    item: Package,
    map: |entry| match entry {
        StringOrTable::Bare(name) => Package {
            name,
            is_aur: false,
        },
        StringOrTable::Table(package) => package,
    },
}

/// Validate package entries and return any warnings.
#[must_use]
#[cfg(test)]
pub(crate) fn validate(
    packages: &[Package],
    platform: crate::infra::platform::Platform,
) -> Vec<Diagnostic> {
    let mut diagnostics = validate_platform(packages, platform);
    diagnostics.extend(validate_entries(packages));
    diagnostics
}

/// Validate platform compatibility for active package entries.
#[must_use]
pub(crate) fn validate_platform(
    packages: &[Package],
    platform: crate::infra::platform::Platform,
) -> Vec<Diagnostic> {
    use crate::infra::config::validation::{Validator, check};

    Validator::new(PACKAGES_TOML)
        .check_each(
            packages,
            |pkg| &pkg.name,
            |pkg| {
                [check(
                    pkg.is_aur && !platform.is_arch_linux(),
                    PACKAGE_AUR_NOT_ARCH,
                    "AUR package specified but platform is not Arch Linux",
                )]
            },
        )
        .finish()
}

/// Validate per-entry package declarations independent of platform activation.
#[must_use]
pub(crate) fn validate_entries(packages: &[Package]) -> Vec<Diagnostic> {
    use crate::infra::config::validation::{Validator, check};

    Validator::new(PACKAGES_TOML)
        .check_each(
            packages,
            |pkg| &pkg.name,
            |pkg| {
                [check(
                    pkg.name.trim().is_empty(),
                    PACKAGE_EMPTY_NAME,
                    "package name is empty",
                )]
            },
        )
        .finish()
}

/// TOML filename that backs this config section.
pub(crate) const PACKAGES_TOML: &str = "packages.toml";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::config::category_matcher::Category;
    use crate::infra::config::test_helpers::{assert_messages, rejects_toml, write_temp_toml};
    use crate::infra::config::test_load_missing_returns_empty;

    rejects_toml! {
        "test.toml", |path| load(path, &[Category::Base]);
        unknown_key_in_package_table_is_rejected: r#"[base]
packages = [{ name = "paru-bin", our = true }]
"# => "our";
        integer_package_entry_is_rejected: "[base]\npackages = [42]\n" => "expected a string or a table";
        load_returns_error_on_malformed_toml: "[base\npackages = [\"git\"";
        load_returns_error_on_type_mismatch: "[base]\npackages = 42\n";
    }

    #[test]
    fn load_filters_by_category() {
        let (_dir, path) = write_temp_toml(
            r#"[arch]
packages = ["git", "vim", { name = "paru-bin", aur = true }]

[windows]
packages = ["winget-pkg"]
"#,
        );
        let packages = load(&path, &[Category::Base, Category::Arch]).unwrap();
        assert_eq!(packages.len(), 3);
        assert!(!packages[0].is_aur);
        assert_eq!(packages[0].name, "git");
        assert!(packages[2].is_aur);
        assert_eq!(packages[2].name, "paru-bin");
    }

    #[test]
    fn table_metadata_defaults_and_explicit_flags_are_preserved() {
        let (_dir, path) = write_temp_toml(
            r#"[arch]
packages = [
  { name = "git" },
  { name = "vim", aur = false },
  { name = "paru-bin", aur = true },
]
"#,
        );
        let packages = load(&path, &[Category::Base, Category::Arch]).unwrap();
        assert_eq!(
            packages
                .iter()
                .map(|package| (package.name.as_str(), package.is_aur))
                .collect::<Vec<_>>(),
            [("git", false), ("vim", false), ("paru-bin", true)]
        );
    }

    test_load_missing_returns_empty!(load);

    #[test]
    fn validate_warns_on_invalid_packages() {
        use crate::infra::platform::{Os, Platform};

        for (name, is_aur, count, message) in [
            ("yay", true, Some(1), "not Arch Linux"),
            ("  ", false, None, "empty"),
        ] {
            let package = Package {
                name: name.into(),
                is_aur,
            };
            let warnings = validate(&[package], Platform::new(Os::Linux, false));
            assert_messages(&warnings, count, &[message]);
        }

        let standard = Package {
            name: "git".into(),
            is_aur: false,
        };
        assert!(
            validate(&[standard], Platform::new(Os::Linux, false)).is_empty(),
            "non-AUR package on non-Arch Linux must not warn"
        );
    }
}
