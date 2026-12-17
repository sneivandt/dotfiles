//! Configuration loading and validation for all TOML config files.
mod error;
mod merge;
mod preflight;
pub(crate) mod profiles;

// One inventory owns section fields, required files, ordinary loading, handles,
// counts and empty unit fixtures. Special loaders stay explicit in Config::load.
macro_rules! config_section_inventory {
    ($apply:ident) => {
        $apply! {
            packages: Vec<crate::domains::packages::config::packages::Package>,
                doc: "Packages to install via system package managers.",
                file: [packages::PACKAGES_TOML], decode: [packages::decode] =>
                |config: &Config| SectionCount::new("package", "packages", config.packages.len());
            symlinks: Vec<crate::domains::files::config::symlinks::Symlink>,
                doc: "Symlinks to create in the user's home directory.",
                file: [symlinks::SYMLINKS_TOML], decode: [] =>
                |config: &Config| SectionCount::new("symlink", "symlinks", config.symlinks.len());
            registry: Vec<crate::domains::system::config::registry::RegistryEntry>,
                doc: "Windows registry entries to configure.",
                file: [registry::REGISTRY_TOML], decode: [] =>
                |config: &Config| SectionCount::new("registry entry", "registry entries", config.registry.len());
            units: Vec<crate::domains::system::config::systemd_units::SystemdUnit>,
                doc: "Systemd user units to enable.",
                file: [systemd_units::SYSTEMD_UNITS_TOML], decode: [] =>
                |config: &Config| SectionCount::new("systemd unit", "systemd units", config.units.len());
            system_files: Vec<crate::domains::system::config::system_files::SystemFile>,
                doc: "Privileged files to merge below `/etc`.",
                file: [system_files::SYSTEM_FILES_TOML], decode: [] =>
                |config: &Config| SectionCount::new("system file", "system files", config.system_files.len());
            chmod: Vec<crate::domains::files::config::chmod::ChmodEntry>,
                doc: "File permissions to apply (chmod).",
                file: [chmod::CHMOD_TOML], decode: [] =>
                |config: &Config| SectionCount::new("chmod entry", "chmod entries", config.chmod.len());
            vscode_extensions: Vec<String>,
                doc: "VS Code extensions to install.",
                file: [vscode_extensions::VSCODE_EXTENSIONS_TOML], decode: [vscode_extensions::decode] =>
                |config: &Config| SectionCount::new("vscode extension", "vscode extensions", config.vscode_extensions.len());
            git_settings: Vec<crate::domains::git::config::git_config::GitSetting>,
                doc: "Git configuration settings to apply globally.",
                file: [git_config::GIT_CONFIG_TOML], decode: [git_config::decode] =>
                |config: &Config| SectionCount::new("git setting", "git settings", config.git_settings.len());
            agent_settings: Vec<crate::domains::ai::config::agent_settings::AgentSetting>,
                doc: "User settings to converge for supported agent harnesses.",
                file: [agent_settings::AGENT_SETTINGS_TOML], decode: [agent_settings::decode] =>
                |config: &Config| SectionCount::new("agent setting", "agent settings", config.agent_settings.len());
            login_shells: Vec<crate::domains::shell::config::LoginShell>,
                doc: "Login shell for the current account, if managed.",
                file: [shell::SHELL_TOML], decode: [shell::decode] =>
                |config: &Config| SectionCount::new("login shell", "login shells", config.login_shells.len());
            scripts: Vec<crate::domains::overlay::config::scripts::ScriptEntry>,
                doc: "Custom scripts from the overlay repository.",
                file: [], decode: [] =>
                |config: &Config| SectionCount::new("overlay script", "overlay scripts", config.scripts.len());
        }
    };
}

pub(crate) mod store;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::domains::ai::{apm, config::agent_settings};
use crate::domains::editors::config::vscode_extensions;
use crate::domains::files::config::{chmod, symlinks};
use crate::domains::git::config::git_config;
use crate::domains::overlay::config::scripts;
use crate::domains::packages::config::packages;
use crate::domains::shell::config as shell;
use crate::domains::system::config::{registry, system_files, systemd_units};
use crate::infra::config::toml_loader::{ConfigDocument, filter_by_categories, read_config};
use crate::infra::config::{Diagnostic, category_matcher};
use crate::infra::platform::Platform;

macro_rules! required_config_files {
    ($($field:ident: $ty:ty, doc: $doc:literal,
       file: [$($file:path)?], decode: [$($decode:path)?] => $count:expr;)+) => {
        pub(crate) const REQUIRED_CONFIG_FILES: &[&str] = &[$($($file,)?)+];
    };
}

config_section_inventory!(required_config_files);

#[derive(Debug, Clone, Copy)]
enum ConfigSource {
    Main,
    Overlay,
}

#[derive(Debug)]
struct ConfigLoader<'a> {
    root: &'a Path,
    source: ConfigSource,
}

impl ConfigLoader<'_> {
    fn structural<T>(&self, path: &Path, result: Result<T>) -> Result<T> {
        match self.source {
            ConfigSource::Main => result,
            ConfigSource::Overlay => result
                .with_context(|| format!("Invalid configuration in overlay {}", path.display())),
        }
    }

    fn load<T>(
        &self,
        file: &str,
        loader: impl FnOnce(&ConfigDocument<'_>) -> Result<T>,
    ) -> Result<T> {
        let path = self.root.join("conf").join(file);
        let content = self.structural(
            &path,
            read_config(&path, matches!(self.source, ConfigSource::Main)),
        )?;
        let document = self.structural(&path, ConfigDocument::parse(&path, &content))?;
        if file != registry::REGISTRY_TOML {
            self.structural(
                &path,
                preflight::validate_category_sections(&document, profiles::KNOWN_CATEGORIES),
            )?;
        }
        loader(&document).with_context(|| match self.source {
            ConfigSource::Main => format!("Invalid syntax in {}", document.path.display()),
            ConfigSource::Overlay => {
                format!("Invalid syntax in overlay {}", document.path.display())
            }
        })
    }
}

/// Loads config sections from the main `conf/` directory and, when present,
/// merges matching sections from an overlay repository.
///
/// Sections share one resource-aware precedence/provenance path.
/// Overlay-only scripts deliberately bypass the main repository.
struct SectionLoader<'a> {
    main: ConfigLoader<'a>,
    overlay: Option<ConfigLoader<'a>>,
    active: &'a [category_matcher::Category],
    platform: Platform,
}

impl<'a> SectionLoader<'a> {
    fn new(
        root: &'a Path,
        overlay_root: Option<&'a Path>,
        profile: &'a profiles::Profile,
        platform: Platform,
    ) -> Self {
        Self {
            main: ConfigLoader {
                root,
                source: ConfigSource::Main,
            },
            overlay: overlay_root.map(|origin_root| ConfigLoader {
                root: origin_root,
                source: ConfigSource::Overlay,
            }),
            active: &profile.active_categories,
            platform,
        }
    }

    fn merge<T: merge::OverlayEntry>(
        &self,
        file: &str,
        main: Vec<T>,
        overlay: Vec<T>,
    ) -> Result<Vec<T>> {
        let prepare = |items, source: &ConfigLoader<'_>| {
            T::prepare(items, source.root).with_context(|| {
                format!(
                    "Invalid configuration in {}",
                    source.root.join("conf").join(file).display()
                )
            })
        };
        let main = prepare(main, &self.main)?;
        let overlay = prepare(overlay, self.overlay.as_ref().unwrap_or(&self.main))?;
        Ok(T::merge(main, overlay, self.platform))
    }

    fn symlinks(&self) -> Result<(Vec<symlinks::Symlink>, Vec<symlinks::Symlink>)> {
        self.collect_views(
            symlinks::SYMLINKS_TOML,
            symlinks::decode,
            symlinks::set_origin,
        )
    }

    /// Decode once and derive active and validation views with identical origins.
    fn collect_views<T: Clone + merge::OverlayEntry>(
        &self,
        file: &str,
        decode: impl Fn(&ConfigDocument<'_>) -> Result<Vec<(String, Vec<T>)>>,
        post: impl Fn(&mut [T], &Path),
    ) -> Result<(Vec<T>, Vec<T>)> {
        let (main, overlay) = self.collect(file, decode, |sections, root| {
            for (_, items) in sections {
                post(items, root);
            }
        })?;
        let active = self.merge(
            file,
            filter_by_categories(main.clone(), self.active),
            filter_by_categories(overlay.clone(), self.active),
        )?;
        let all = main
            .into_iter()
            .chain(overlay)
            .flat_map(|(_, items)| items)
            .collect();
        Ok((active, all))
    }

    /// Preserve source boundaries until active entries are validated and merged.
    fn collect<T>(
        &self,
        file: &str,
        load: impl Fn(&ConfigDocument<'_>) -> Result<Vec<T>>,
        post: impl Fn(&mut [T], &Path),
    ) -> Result<(Vec<T>, Vec<T>)> {
        let collect = |source: &ConfigLoader<'_>| -> Result<Vec<T>> {
            let mut batch = source.load(file, &load)?;
            post(&mut batch, source.root);
            Ok(batch)
        };
        let main = collect(&self.main)?;
        let overlay = self
            .overlay
            .as_ref()
            .map_or_else(|| Ok(Vec::new()), collect)?;
        Ok((main, overlay))
    }

    /// Load active and unfiltered overlay-only declarations from one decode.
    fn collect_overlay_only_views<T: Clone>(
        &self,
        file: &str,
        decode: impl Fn(&ConfigDocument<'_>) -> Result<Vec<(String, Vec<T>)>>,
    ) -> Result<(Vec<T>, Vec<T>)> {
        self.overlay.as_ref().map_or_else(
            || Ok((Vec::new(), Vec::new())),
            |overlay| {
                overlay.load(file, |document| {
                    let sections = decode(document)?;
                    let active = filter_by_categories(sections.clone(), self.active);
                    let all = sections.into_iter().flat_map(|(_, items)| items).collect();
                    Ok((active, all))
                })
            },
        )
    }
}

/// A configured section's item count, for the verbose configuration summary.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SectionCount {
    /// Label used when exactly one item is configured.
    pub(crate) singular: &'static str,
    /// Label used for every other count.
    pub(crate) plural: &'static str,
    pub(crate) count: usize,
}

impl SectionCount {
    const fn new(singular: &'static str, plural: &'static str, count: usize) -> Self {
        Self {
            singular,
            plural,
            count,
        }
    }

    /// The label that agrees in number with this section's count.
    pub(crate) const fn label(&self) -> &'static str {
        if self.count == 1 {
            self.singular
        } else {
            self.plural
        }
    }
}

macro_rules! define_config {
    ($($field:ident: $ty:ty, doc: $doc:literal,
       file: [$($file:path)?], decode: [$($decode:path)?] => $count:expr;)+) => {
        /// All loaded configuration for a resolved profile.
        #[derive(Debug, Clone)]
        pub struct Config {
            /// Root directory of the dotfiles repository.
            pub root: PathBuf,
            /// Optional path to a private overlay repository.
            pub overlay: Option<PathBuf>,
            /// The resolved profile, used to reload configuration after repository updates.
            pub profile: profiles::Profile,
            /// Main and overlay symlink definitions before category filtering.
            /// Used by repository validation to inspect every declared source.
            pub validation_symlinks: Vec<symlinks::Symlink>,
            /// Main and overlay system-file definitions before category filtering.
            pub validation_system_files: Vec<system_files::SystemFile>,
            /// Main and overlay chmod definitions before category filtering.
            pub validation_chmod: Vec<chmod::ChmodEntry>,
            /// Registry declarations retained per source (main, overlay) for
            /// diagnostics on non-Windows hosts without failing active loads.
            validation_registry: (Vec<registry::RegistryEntry>, Vec<registry::RegistryEntry>),
            /// Main and overlay declarations retained before category filtering
            /// and overlay overrides so semantic diagnostics cover every section.
            validation_packages: Vec<packages::Package>,
            validation_units: Vec<systemd_units::SystemdUnit>,
            validation_vscode_extensions: Vec<String>,
            validation_git_settings: Vec<git_config::GitSetting>,
            validation_agent_settings: Vec<agent_settings::AgentSetting>,
            validation_scripts: Vec<scripts::ScriptEntry>,
            $(#[doc = $doc] pub $field: $ty,)+
        }

        impl Config {
            /// Build an empty configuration for isolated unit fixtures.
            #[cfg(test)]
            pub(crate) const fn empty(root: PathBuf, profile: profiles::Profile) -> Self {
                Self {
                    root,
                    overlay: None,
                    profile,
                    validation_symlinks: Vec::new(),
                    validation_system_files: Vec::new(),
                    validation_chmod: Vec::new(),
                    validation_registry: (Vec::new(), Vec::new()),
                    validation_packages: Vec::new(),
                    validation_units: Vec::new(),
                    validation_vscode_extensions: Vec::new(),
                    validation_git_settings: Vec::new(),
                    validation_agent_settings: Vec::new(),
                    validation_scripts: Vec::new(),
                    $($field: Vec::new(),)+
                }
            }
        }
    };
}

type RegistryValidation = (Vec<registry::RegistryEntry>, Vec<registry::RegistryEntry>);

config_section_inventory!(define_config);

impl Config {
    /// Load only the active symlink declarations for pre-sync link diagnostics.
    pub(crate) fn load_symlinks(
        root: &Path,
        profile: &profiles::Profile,
        platform: Platform,
        overlay: Option<&Path>,
    ) -> Result<Vec<symlinks::Symlink>> {
        let (active, _) = SectionLoader::new(root, overlay, profile, platform).symlinks()?;
        Ok(active)
    }

    /// Load all configuration for the given profile from the conf/ directory,
    /// optionally merging additional configuration from an overlay repository.
    ///
    /// # Errors
    ///
    /// Returns an error if a configuration file cannot be parsed, symlink targets
    /// conflict within a source or overlap after merging, or active settings
    /// specify contradictory values within a source or across merged key hierarchies.
    pub fn load(
        root: &Path,
        profile: &profiles::Profile,
        platform: Platform,
        overlay: Option<&Path>,
    ) -> Result<Self> {
        let sections = SectionLoader::new(root, overlay, profile, platform);

        // Collect each section with its overlay in one call; validation lists
        // retain inactive categories and their source roots.
        let (symlinks, validation_symlinks) = sections.symlinks()?;
        let (chmod, validation_chmod) =
            sections.collect_views(chmod::CHMOD_TOML, chmod::decode, |_, _| {})?;
        let (registry, validation_registry) = Self::load_registry(&sections, platform)?;
        let (packages, validation_packages) =
            sections.collect_views(packages::PACKAGES_TOML, packages::decode, |_, _| {})?;
        let (units, validation_units) = sections.collect_views(
            systemd_units::SYSTEMD_UNITS_TOML,
            systemd_units::decode,
            |_, _| {},
        )?;
        let units = if platform.supports_systemd() {
            units
        } else {
            Vec::new()
        };
        let (system_files, validation_system_files) = sections.collect_views(
            system_files::SYSTEM_FILES_TOML,
            system_files::decode,
            system_files::set_origin,
        )?;
        let (vscode_extensions, validation_vscode_extensions) = sections.collect_views(
            vscode_extensions::VSCODE_EXTENSIONS_TOML,
            vscode_extensions::decode,
            |_, _| {},
        )?;
        let (git_settings, validation_git_settings) =
            sections.collect_views(git_config::GIT_CONFIG_TOML, git_config::decode, |_, _| {})?;
        let (agent_settings, validation_agent_settings) = sections.collect_views(
            agent_settings::AGENT_SETTINGS_TOML,
            agent_settings::decode,
            |_, _| {},
        )?;
        let (login_shells, _) =
            sections.collect_views(shell::SHELL_TOML, shell::decode, |_, _| {})?;
        let (scripts, validation_scripts) =
            sections.collect_overlay_only_views(scripts::SCRIPTS_TOML, scripts::decode)?;
        macro_rules! load_section {
            (packages) => {
                packages
            };
            (symlinks) => {
                symlinks
            };
            (chmod) => {
                chmod
            };
            (system_files) => {
                system_files
            };
            (registry) => {
                registry
            };
            (units) => {
                units
            };
            (vscode_extensions) => {
                vscode_extensions
            };
            (git_settings) => {
                git_settings
            };
            (agent_settings) => {
                agent_settings
            };
            (login_shells) => {
                login_shells
            };
            (scripts) => {
                scripts
            };
        }
        macro_rules! load_config {
            ($($field:ident: $ty:ty, doc: $doc:literal,
               file: [$($file:path)?], decode: [$($decode:path)?] => $count:expr;)+) => {
                Self {
                    root: root.to_path_buf(),
                    overlay: overlay.map(Path::to_path_buf),
                    profile: profile.clone(),
                    validation_symlinks,
                    validation_system_files,
                    validation_chmod,
                    validation_registry,
                    validation_packages,
                    validation_units,
                    validation_vscode_extensions,
                    validation_git_settings,
                    validation_agent_settings,
                    validation_scripts,
                    $($field: load_section!($field),)+
                }
            };
        }
        let config = config_section_inventory!(load_config);
        config.validate_loaded()?;
        Ok(config)
    }

    fn load_registry(
        sections: &SectionLoader<'_>,
        platform: Platform,
    ) -> Result<(Vec<registry::RegistryEntry>, RegistryValidation)> {
        let (main_registry, overlay_registry) =
            sections.collect(registry::REGISTRY_TOML, registry::decode, |_, _| {})?;
        if platform.has_registry() {
            Ok((
                sections.merge(registry::REGISTRY_TOML, main_registry, overlay_registry)?,
                (Vec::new(), Vec::new()),
            ))
        } else {
            Ok((Vec::new(), (main_registry, overlay_registry)))
        }
    }

    fn validate_loaded(&self) -> Result<()> {
        // Exact-target conflicts are rejected per source; ancestor/descendant
        // overlaps can still arise when otherwise valid sources are combined.
        symlinks::validate_unique_targets(&self.symlinks).context("validating symlink targets")?;
        system_files::validate_target_overlaps(&self.system_files)
            .context("validating system file targets")?;
        error::reject_conflicts(agent_settings::validate_conflicts(&self.agent_settings))
    }

    /// Validate the configuration and return any diagnostics.
    ///
    /// This method checks for common configuration issues such as:
    /// - Missing source files for symlinks
    /// - Invalid values (e.g., invalid octal modes for chmod)
    /// - Platform incompatibilities
    #[must_use]
    pub fn validate(&self, platform: Platform) -> Vec<Diagnostic> {
        let mut diagnostics = symlinks::validate(&self.symlinks, &self.root);
        diagnostics.extend(apm::validate(&self.root, self.overlay.as_deref()));
        diagnostics.extend(packages::validate_platform(&self.packages, platform));
        diagnostics.extend(packages::validate_entries(validation_or_active(
            &self.validation_packages,
            &self.packages,
        )));
        diagnostics.extend(registry::validate(&self.registry));
        diagnostics.extend(registry::validate(&self.validation_registry.0));
        diagnostics.extend(registry::validate(&self.validation_registry.1));
        diagnostics.extend(chmod::validate_platform(&self.chmod, platform));
        diagnostics.extend(chmod::validate_entries(validation_or_active(
            &self.validation_chmod,
            &self.chmod,
        )));
        diagnostics.extend(systemd_units::validate_platform(&self.units, platform));
        diagnostics.extend(systemd_units::validate_entries(validation_or_active(
            &self.validation_units,
            &self.units,
        )));
        diagnostics.extend(systemd_units::validate_conflicts(&self.units));
        diagnostics.extend(system_files::validate(&self.validation_system_files));
        diagnostics.extend(vscode_extensions::validate(validation_or_active(
            &self.validation_vscode_extensions,
            &self.vscode_extensions,
        )));
        diagnostics.extend(git_config::validate_entries(validation_or_active(
            &self.validation_git_settings,
            &self.git_settings,
        )));
        diagnostics.extend(git_config::validate_conflicts(&self.git_settings));
        diagnostics.extend(agent_settings::validate_entries(validation_or_active(
            &self.validation_agent_settings,
            &self.agent_settings,
        )));
        diagnostics.extend(agent_settings::validate_conflicts(&self.agent_settings));
        diagnostics.extend(scripts::validate_entries(validation_or_active(
            &self.validation_scripts,
            &self.scripts,
        )));
        diagnostics.extend(scripts::validate_duplicates(&self.scripts));
        diagnostics
    }

    /// Return configured item counts for debug logging.
    #[must_use]
    pub(crate) fn section_counts(&self) -> Vec<SectionCount> {
        macro_rules! collect_section_counts {
            ($($field:ident: $ty:ty, doc: $doc:literal, file: [$($file:path)?], decode: [$($decode:path)?] => $count:expr;)+) => {
                vec![$(($count)(self)),+]
            };
        }

        config_section_inventory!(collect_section_counts)
    }
}

const fn validation_or_active<'a, T>(validation: &'a [T], active: &'a [T]) -> &'a [T] {
    if validation.is_empty() {
        active
    } else {
        validation
    }
}

#[cfg(test)]
mod tests;
