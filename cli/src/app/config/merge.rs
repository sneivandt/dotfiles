//! Resource-aware main/overlay precedence without changing within-source semantics.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::hash::Hash;
use std::path::{Path, PathBuf};

use crate::infra::platform::{Os, Platform};
use anyhow::{Context as _, Result};

use super::{agent_settings, chmod, error, git_config, packages, registry, symlinks};
use super::{shell, system_files, systemd_units};

pub(super) trait OverlayEntry: Sized {
    type Target: Eq + Hash;

    fn set_origin(_entries: &mut [Self], _root: &Path) {}

    fn target_key(&self, platform: Platform) -> Self::Target;

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        Ok(entries)
    }

    fn merge(mut main: Vec<Self>, overlay: Vec<Self>, platform: Platform) -> Vec<Self> {
        // Only index identities: preserve declaration order and duplicates
        // within each source, and normalize each target just once.
        let replaced: HashSet<_> = overlay
            .iter()
            .map(|entry| entry.target_key(platform))
            .collect();
        main.retain(|entry| !replaced.contains(&entry.target_key(platform)));
        main.extend(overlay);
        main
    }
}

impl OverlayEntry for packages::Package {
    type Target = String;

    fn target_key(&self, platform: Platform) -> Self::Target {
        if platform.os == Os::Windows {
            self.name.to_ascii_lowercase()
        } else {
            self.name.clone()
        }
    }
}

impl OverlayEntry for String {
    type Target = Self;

    fn target_key(&self, _platform: Platform) -> Self::Target {
        self.to_ascii_lowercase()
    }
}

impl OverlayEntry for shell::LoginShell {
    type Target = ();

    fn target_key(&self, _platform: Platform) {}

    fn prepare(mut entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        entries.dedup();
        anyhow::ensure!(
            entries.len() <= 1,
            "conflicting login shells in active sections"
        );
        Ok(entries)
    }
}

impl OverlayEntry for systemd_units::SystemdUnit {
    type Target = (systemd_units::UnitScope, String);

    fn target_key(&self, _platform: Platform) -> Self::Target {
        self.identity()
    }

    fn prepare(mut entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(systemd_units::validate_conflicts(&entries))?;
        let mut seen = HashSet::new();
        entries.retain(|unit| seen.insert(unit.identity()));
        Ok(entries)
    }
}

impl OverlayEntry for chmod::ChmodEntry {
    type Target = PathBuf;

    fn target_key(&self, _platform: Platform) -> Self::Target {
        chmod::target_path(&self.path)
    }
}

impl OverlayEntry for git_config::GitSetting {
    type Target = String;

    fn target_key(&self, _platform: Platform) -> Self::Target {
        git_config::target_key(&self.key)
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(git_config::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for registry::RegistryEntry {
    type Target = (String, String);

    fn target_key(&self, _platform: Platform) -> Self::Target {
        registry::target_identity(&self.key_path, &self.value_name)
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(registry::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for agent_settings::AgentSetting {
    type Target = (agent_settings::AgentHarness, Vec<String>);

    fn target_key(&self, _platform: Platform) -> Self::Target {
        (self.target, self.segments.clone())
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(agent_settings::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for symlinks::Symlink {
    type Target = Vec<OsString>;

    fn set_origin(entries: &mut [Self], root: &Path) {
        symlinks::set_origin(entries, root);
    }

    fn target_key(&self, _platform: Platform) -> Self::Target {
        symlinks::target_identity(self)
    }

    fn prepare(entries: Vec<Self>, root: &Path) -> Result<Vec<Self>> {
        let entries = symlinks::expand_glob_patterns(&entries, root)
            .context("expanding symlink glob patterns")?;
        symlinks::validate_unique_targets(&entries).context("validating symlink targets")?;
        Ok(entries)
    }
}

impl OverlayEntry for system_files::SystemFile {
    type Target = PathBuf;

    fn set_origin(entries: &mut [Self], root: &Path) {
        system_files::set_origin(entries, root);
    }

    fn target_key(&self, _platform: Platform) -> Self::Target {
        self.target.clone()
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        system_files::validate_entries(&entries).context("validating system file targets")?;
        Ok(entries)
    }

    fn merge(mut main: Vec<Self>, overlay: Vec<Self>, platform: Platform) -> Vec<Self> {
        // A later system file may activate an earlier one. Keep a replaced
        // prerequisite in its main declaration's position.
        let mut slots: HashMap<_, _> = main
            .iter_mut()
            .map(|entry| (entry.target_key(platform), entry))
            .collect();
        let mut additions = Vec::new();
        for replacement in overlay {
            if let Some(slot) = slots.remove(&replacement.target) {
                *slot = replacement;
            } else {
                additions.push(replacement);
            }
        }
        main.extend(additions);
        main
    }
}
