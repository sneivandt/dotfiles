//! Resource-aware main/overlay precedence without changing within-source semantics.

use std::path::Path;

use crate::infra::platform::{Os, Platform};
use anyhow::{Context as _, Result};

use super::{agent_settings, chmod, error, git_config, packages, registry, symlinks};
use super::{shell, system_files, systemd_units};

pub(super) trait OverlayEntry: Sized {
    fn set_origin(_entries: &mut [Self], _root: &Path) {}

    fn same_target(&self, other: &Self, platform: Platform) -> bool;

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        Ok(entries)
    }

    fn merge(mut main: Vec<Self>, overlay: Vec<Self>, platform: Platform) -> Vec<Self> {
        main.retain(|entry| {
            !overlay
                .iter()
                .any(|replacement| entry.same_target(replacement, platform))
        });
        main.extend(overlay);
        main
    }
}

impl OverlayEntry for packages::Package {
    fn same_target(&self, other: &Self, platform: Platform) -> bool {
        if platform.os == Os::Windows {
            self.name.eq_ignore_ascii_case(&other.name)
        } else {
            self.name == other.name
        }
    }
}

impl OverlayEntry for String {
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        self.eq_ignore_ascii_case(other)
    }
}

impl OverlayEntry for shell::LoginShell {
    fn same_target(&self, _other: &Self, _platform: Platform) -> bool {
        true
    }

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
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        self.name == other.name && self.scope == other.scope
    }

    fn prepare(mut entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(systemd_units::validate_conflicts(&entries))?;
        let mut seen = std::collections::HashSet::new();
        entries.retain(|unit| seen.insert(format!("{:?}:{}", unit.scope, unit.name)));
        Ok(entries)
    }
}

impl OverlayEntry for chmod::ChmodEntry {
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        chmod::target_path(&self.path) == chmod::target_path(&other.path)
    }
}

impl OverlayEntry for git_config::GitSetting {
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        git_config::target_key(&self.key) == git_config::target_key(&other.key)
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(git_config::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for registry::RegistryEntry {
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        registry::target_key(self) == registry::target_key(other)
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(registry::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for agent_settings::AgentSetting {
    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        self.target == other.target && self.segments == other.segments
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        error::reject_conflicts(agent_settings::validate_conflicts(&entries))?;
        Ok(entries)
    }
}

impl OverlayEntry for symlinks::Symlink {
    fn set_origin(entries: &mut [Self], root: &Path) {
        symlinks::set_origin(entries, root);
    }

    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        symlinks::target_identity(self) == symlinks::target_identity(other)
    }

    fn prepare(entries: Vec<Self>, root: &Path) -> Result<Vec<Self>> {
        let entries = symlinks::expand_glob_patterns(&entries, root)
            .context("expanding symlink glob patterns")?;
        symlinks::validate_unique_targets(&entries).context("validating symlink targets")?;
        Ok(entries)
    }
}

impl OverlayEntry for system_files::SystemFile {
    fn set_origin(entries: &mut [Self], root: &Path) {
        system_files::set_origin(entries, root);
    }

    fn same_target(&self, other: &Self, _platform: Platform) -> bool {
        self.target == other.target
    }

    fn prepare(entries: Vec<Self>, _root: &Path) -> Result<Vec<Self>> {
        system_files::validate_entries(&entries).context("validating system file targets")?;
        Ok(entries)
    }

    fn merge(mut main: Vec<Self>, overlay: Vec<Self>, platform: Platform) -> Vec<Self> {
        // A later system file may activate an earlier one. Keep a replaced
        // prerequisite in its main declaration's position.
        for replacement in overlay {
            if let Some(slot) = main
                .iter_mut()
                .find(|e| e.same_target(&replacement, platform))
            {
                *slot = replacement;
            } else {
                main.push(replacement);
            }
        }
        main
    }
}
