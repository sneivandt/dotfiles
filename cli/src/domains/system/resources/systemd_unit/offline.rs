use super::install_targets::{has_install_directives, install_targets};
use super::{
    Path, PathBuf, PlannedState, ResourceChange, ResourceError, ResourceResult, SystemdUnitPlan,
    SystemdUnitResource, UnitScope,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LiveUserLinkAssessment {
    /// Not applicable (not an enabled live user unit with home, unit file
    /// absent, no existing user links, or unsupported `[Install]` directives).
    NotApplicable,
    /// Existing user links already match `[Install]` with no obsolete links.
    Correct,
    /// A desired link path conflicts with a non-symlink or foreign entry.
    Invalid { reason: String },
    /// User links are missing, incomplete, or accompanied by obsolete links.
    NeedsReconcile {
        current: Option<String>,
        links: Vec<(PathBuf, PathBuf)>,
        obsolete: Vec<PathBuf>,
    },
}

pub(super) enum EnablementLinkOutcome {
    Correct,
    Missing {
        obsolete: Vec<PathBuf>,
    },
    Incorrect {
        current: String,
        obsolete: Vec<PathBuf>,
    },
    Invalid {
        reason: String,
    },
}

impl SystemdUnitResource {
    pub(super) fn offline_enablement_links(&self) -> ResourceResult<Vec<(PathBuf, PathBuf)>> {
        if self.name.contains('@') {
            return Err(ResourceError::not_supported(
                "offline enablement of template units requires a live user systemd manager",
            ));
        }
        let unit_path = self.offline_unit_path()?.ok_or_else(|| {
            anyhow::anyhow!(
                "user unit {} was not found in the unit search directories",
                self.name
            )
        })?;
        self.offline_enablement_links_for(&unit_path)
    }

    fn offline_enablement_links_for(
        &self,
        unit_path: &Path,
    ) -> ResourceResult<Vec<(PathBuf, PathBuf)>> {
        if self.name.contains('@') {
            return Err(ResourceError::not_supported(
                "offline enablement of template units requires a live user systemd manager",
            ));
        }
        // Keep the installed path, even when it is a symlink into the checkout.
        // Uninstall materializes that path and may be followed by checkout removal.
        let source = unit_path.to_path_buf();
        let content = self.offline_install_contents(unit_path)?;
        let targets = install_targets(&content)?;
        if targets.is_empty() {
            return Err(ResourceError::not_supported(format!(
                "{} has no WantedBy or RequiredBy entries in [Install]",
                self.name
            )));
        }
        let user_dir = self.offline_user_dir()?;
        targets
            .into_iter()
            .map(|target| {
                let parent =
                    crate::infra::fs::checked_directory_chain(&user_dir, Path::new(&target))?;
                Ok((parent.join(&self.name), source.clone()))
            })
            .collect()
    }

    pub(super) fn offline_user_dir(&self) -> ResourceResult<PathBuf> {
        let home = self.home.as_deref().ok_or_else(|| {
            ResourceError::not_supported("offline user-unit enablement requires a home directory")
        })?;
        Ok(crate::infra::fs::checked_directory_chain(
            home,
            Path::new(".config/systemd/user"),
        )?)
    }

    fn offline_user_data_dir(&self) -> ResourceResult<Option<PathBuf>> {
        let Some(home) = self.home.as_deref() else {
            return Ok(None);
        };
        Ok(Some(crate::infra::fs::checked_directory_chain(
            home,
            Path::new(".local/share/systemd/user"),
        )?))
    }

    fn offline_search_dirs(&self) -> ResourceResult<Vec<PathBuf>> {
        let mut directories = vec![self.offline_user_dir()?];
        let mut user_data_dir = self.offline_user_data_dir()?;
        for dir in &self.system_user_unit_dirs {
            if (dir.starts_with("/usr") || dir.starts_with("/lib"))
                && let Some(data_dir) = user_data_dir.take()
            {
                directories.push(data_dir);
            }
            directories.push(dir.clone());
        }
        if let Some(data_dir) = user_data_dir {
            directories.push(data_dir);
        }
        Ok(directories)
    }

    pub(super) fn offline_unit_path(&self) -> ResourceResult<Option<PathBuf>> {
        for directory in self.offline_search_dirs()? {
            let candidate = directory.join(&self.name);
            // Do not bypass a mask or broken override in a higher-priority directory.
            match std::fs::symlink_metadata(&candidate) {
                Ok(_) => return Ok(Some(candidate)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    // Support unit-specific drop-ins using native filename and search-path
    // precedence. Broader drop-ins with install metadata require native systemd;
    // silently ignoring them could enable a different relationship.
    fn offline_install_contents(&self, unit: &Path) -> ResourceResult<String> {
        let directories = self.offline_search_dirs()?;
        // A mask takes precedence over install directives in all drop-ins.
        // Refuse non-regular inputs before opening them (e.g. /dev/null).
        let metadata = std::fs::metadata(unit)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(ResourceError::conflicting_state(
                unit.display().to_string(),
                "an unmasked unit file",
                "an empty or non-regular file",
            ));
        }
        let mut contents = std::fs::read_to_string(unit)?;
        let mut dropins = std::collections::BTreeMap::new();
        let (stem, suffix) = self
            .name
            .rsplit_once('.')
            .ok_or_else(|| anyhow::anyhow!("unit name has no suffix"))?;
        let mut broader = vec![format!("{suffix}.d")];
        broader.extend(
            stem.match_indices('-')
                .map(|(index, _)| format!("{}.{suffix}.d", stem.get(..=index).unwrap_or(stem))),
        );
        for directory in directories {
            for name in broader
                .iter()
                .chain(std::iter::once(&format!("{}.d", self.name)))
            {
                let entries = match std::fs::read_dir(directory.join(name)) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.into()),
                };
                for entry in entries {
                    let entry = entry?;
                    if entry
                        .path()
                        .extension()
                        .is_none_or(|extension| extension != "conf")
                    {
                        continue;
                    }
                    if name == &format!("{}.d", self.name) {
                        dropins
                            .entry(entry.file_name())
                            .or_insert_with(|| entry.path());
                    } else if has_install_directives(&std::fs::read_to_string(entry.path())?) {
                        return Err(ResourceError::not_supported(format!(
                            "offline enablement cannot interpret [Install] directives in {}; use a live user systemd manager",
                            entry.path().display()
                        )));
                    }
                }
            }
        }
        for path in dropins.into_values() {
            contents.push_str("\n[Unit]\n");
            contents.push_str(&std::fs::read_to_string(path)?);
        }
        Ok(contents)
    }

    pub(super) fn offline_discover(&self) -> ResourceResult<PlannedState<SystemdUnitPlan>> {
        if !self.enabled {
            if let Some(reason) = self.global_enablement_conflict_reason()? {
                return Ok(PlannedState::Invalid { reason });
            }
            let links = self.offline_enabled_links()?;
            return Ok(if links.is_empty() {
                PlannedState::Correct
            } else {
                PlannedState::Incorrect {
                    current: "enabled".to_string(),
                    plan: SystemdUnitPlan::OfflineUserDisable { links },
                }
            });
        }
        let Some(unit_path) = self.offline_unit_path()? else {
            // This is expected during a fresh dry run: the preceding symlink
            // task reports the unit definition it would install but does not
            // create it. The enablement link would therefore also be missing.
            return Ok(PlannedState::Missing(
                SystemdUnitPlan::OfflineUserEnableMissingDefinition,
            ));
        };
        let links = self.offline_enablement_links_for(&unit_path)?;
        Ok(match self.assess_enablement_links(&links, false, None)? {
            EnablementLinkOutcome::Correct => PlannedState::Correct,
            EnablementLinkOutcome::Invalid { reason } => PlannedState::Invalid { reason },
            EnablementLinkOutcome::Missing { obsolete } => {
                PlannedState::Missing(SystemdUnitPlan::OfflineUserEnable { links, obsolete })
            }
            EnablementLinkOutcome::Incorrect { current, obsolete } => PlannedState::Incorrect {
                current,
                plan: SystemdUnitPlan::OfflineUserEnable { links, obsolete },
            },
        })
    }

    pub(super) fn live_user_link_assessment(&self) -> ResourceResult<LiveUserLinkAssessment> {
        if !self.enabled || self.scope != UnitScope::User || self.home.is_none() {
            return Ok(LiveUserLinkAssessment::NotApplicable);
        }
        let unit = self.offline_user_dir()?.join(&self.name);
        match std::fs::metadata(unit) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(LiveUserLinkAssessment::NotApplicable),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LiveUserLinkAssessment::NotApplicable);
            }
            Err(error) => return Err(error.into()),
        }
        let existing_links = self.offline_enabled_links()?;
        if existing_links.is_empty() {
            return Ok(LiveUserLinkAssessment::NotApplicable);
        }
        let links = match self.offline_enablement_links() {
            Ok(links) => links,
            // Keep native enablement for aliases, templates and directives
            // the per-user link reconciler cannot model.
            Err(ResourceError::NotSupported { .. }) => {
                return Ok(LiveUserLinkAssessment::NotApplicable);
            }
            Err(error) => return Err(error),
        };
        Ok(
            match self.assess_enablement_links(&links, true, Some(existing_links))? {
                EnablementLinkOutcome::Correct => LiveUserLinkAssessment::Correct,
                EnablementLinkOutcome::Invalid { reason } => {
                    LiveUserLinkAssessment::Invalid { reason }
                }
                EnablementLinkOutcome::Missing { obsolete } => {
                    LiveUserLinkAssessment::NeedsReconcile {
                        current: None,
                        links,
                        obsolete,
                    }
                }
                EnablementLinkOutcome::Incorrect { current, obsolete } => {
                    LiveUserLinkAssessment::NeedsReconcile {
                        current: Some(current),
                        links,
                        obsolete,
                    }
                }
            },
        )
    }

    pub(super) fn assess_enablement_links(
        &self,
        links: &[(PathBuf, PathBuf)],
        accept_direct_links: bool,
        existing_links: Option<Vec<PathBuf>>,
    ) -> ResourceResult<EnablementLinkOutcome> {
        let mut all_enabled = true;
        let mut any_enabled = false;
        for (link, source) in links {
            match std::fs::symlink_metadata(link) {
                Ok(_)
                    if symlink_references(link, source)
                        || (accept_direct_links && symlink_points_to(link, source)) =>
                {
                    any_enabled = true;
                }
                Ok(_) if symlink_points_to(link, source) => {
                    any_enabled = true;
                    all_enabled = false;
                }
                Ok(_) => {
                    return Ok(EnablementLinkOutcome::Invalid {
                        reason: format!(
                            "{} conflicts with the expected systemd enablement link",
                            link.display()
                        ),
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    all_enabled = false;
                }
                Err(error) => return Err(error.into()),
            }
        }
        let obsolete = match existing_links {
            Some(mut existing) => {
                existing.retain(|link| !links.iter().any(|(wanted, _)| wanted == link));
                existing
            }
            None => self.offline_obsolete_links(links)?,
        };
        Ok(if !obsolete.is_empty() {
            EnablementLinkOutcome::Incorrect {
                current: "obsolete enablement links remain".into(),
                obsolete,
            }
        } else if all_enabled {
            EnablementLinkOutcome::Correct
        } else if any_enabled {
            EnablementLinkOutcome::Incorrect {
                current: "enablement links are incomplete or bypass the installed unit".to_string(),
                obsolete,
            }
        } else {
            EnablementLinkOutcome::Missing { obsolete }
        })
    }

    pub(super) fn enable_offline(&self) -> ResourceResult<ResourceChange> {
        let links = self.offline_enablement_links()?;
        let obsolete = self.offline_obsolete_links(&links)?;
        self.reconcile_planned_user_links(&links, obsolete, false)
    }

    pub(super) fn reconcile_planned_user_links(
        &self,
        links: &[(PathBuf, PathBuf)],
        obsolete: Vec<PathBuf>,
        accept_direct_links: bool,
    ) -> ResourceResult<ResourceChange> {
        for (link, source) in links {
            let parent = link
                .parent()
                .ok_or_else(|| anyhow::anyhow!("enablement link has no parent"))?;
            let user_dir = self.offline_user_dir()?;
            let relative_parent = parent
                .strip_prefix(&user_dir)
                .map_err(anyhow::Error::from)?;
            // Revalidate the entire directory chain from `$HOME` both before
            // and after directory creation so a symlink inserted between
            // discovery and apply cannot redirect `create_dir_all` or
            // `create_symlink` outside the user directory.
            crate::infra::fs::checked_directory_chain(&user_dir, relative_parent)?;
            std::fs::create_dir_all(parent)?;
            let checked_user_dir = self.offline_user_dir()?;
            crate::infra::fs::checked_directory_chain(&checked_user_dir, relative_parent)?;
            match crate::infra::fs::symlink_metadata_optional(
                link,
                "inspect systemd enablement link",
            )? {
                Some(_)
                    if symlink_references(link, source)
                        || (accept_direct_links && symlink_points_to(link, source)) =>
                {
                    continue;
                }
                Some(metadata)
                    if metadata.file_type().is_symlink() && symlink_points_to(link, source) =>
                {
                    std::fs::remove_file(link)?;
                }
                Some(_) => {
                    return Err(ResourceError::conflicting_state(
                        link.display().to_string(),
                        "systemd enablement symlink",
                        "foreign link or non-symlink filesystem entry",
                    ));
                }
                None => {}
            }
            create_symlink(source, link)?;
        }
        self.remove_offline_links(obsolete)?;
        Ok(ResourceChange::Applied)
    }

    pub(super) fn offline_obsolete_links(
        &self,
        desired: &[(PathBuf, PathBuf)],
    ) -> ResourceResult<Vec<PathBuf>> {
        let mut links = self.offline_enabled_links()?;
        links.retain(|link| !desired.iter().any(|(wanted, _)| wanted == link));
        Ok(links)
    }

    pub(super) fn offline_enabled_links(&self) -> ResourceResult<Vec<PathBuf>> {
        self.enablement_links_in(&self.offline_user_dir()?)
    }

    pub(super) fn global_enablement_conflict_reason(&self) -> ResourceResult<Option<String>> {
        for directory in &self.system_user_unit_dirs {
            if let Some(link) = self.enablement_links_in(directory)?.first() {
                return Ok(Some(format!(
                    "{} is enabled for all users by {}; ask an administrator to disable it",
                    self.name,
                    link.display()
                )));
            }
        }
        Ok(None)
    }

    fn enablement_links_in(&self, unit_dir: &Path) -> ResourceResult<Vec<PathBuf>> {
        let directories = match std::fs::read_dir(unit_dir) {
            Ok(directories) => directories,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let user_dir = self.offline_user_dir()?;
        let sources: Vec<_> = std::iter::once(&user_dir)
            .chain(&self.system_user_unit_dirs)
            .map(|directory| directory.join(&self.name))
            .collect();
        let mut links = Vec::new();
        // Discover installed relationships independently of the unit's current
        // [Install] directives. Never traverse user-replaced directories.
        for directory in directories {
            let directory = directory?;
            let name = directory.file_name();
            let name = name.to_string_lossy();
            if !(name.ends_with(".wants") || name.ends_with(".requires")) {
                continue;
            }
            if !directory.file_type()?.is_dir() {
                return Err(ResourceError::conflicting_state(
                    directory.path().display().to_string(),
                    "systemd enablement directory",
                    "non-directory filesystem entry",
                ));
            }
            let link = directory.path().join(&self.name);
            match std::fs::symlink_metadata(&link) {
                Ok(_) => {
                    if sources.iter().any(|source| {
                        symlink_references(&link, source) || symlink_points_to(&link, source)
                    }) {
                        links.push(link);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(links)
    }

    pub(super) fn remove_offline_links(&self, links: Vec<PathBuf>) -> ResourceResult<()> {
        for link in links {
            let user_dir = self.offline_user_dir()?;
            let parent = link
                .parent()
                .ok_or_else(|| anyhow::anyhow!("enablement link has no parent"))?;
            crate::infra::fs::checked_directory_chain(
                &user_dir,
                parent
                    .strip_prefix(&user_dir)
                    .map_err(anyhow::Error::from)?,
            )?;
            if !self.offline_enabled_links()?.contains(&link) {
                return Err(anyhow::anyhow!(
                    "systemd enablement link changed during removal; retry"
                )
                .into());
            }
            std::fs::remove_file(link)?;
        }
        Ok(())
    }
}
fn symlink_points_to(link: &Path, expected: &Path) -> bool {
    let Ok(actual) = std::fs::read_link(link) else {
        return false;
    };
    let resolved = link.parent().unwrap_or_else(|| Path::new(".")).join(actual);
    resolved
        .canonicalize()
        .ok()
        .zip(expected.canonicalize().ok())
        .is_some_and(|(resolved_path, expected_path)| resolved_path == expected_path)
}

// Resolve parent components but preserve the final filename so a link to the
// installed unit differs from a link directly to its repository source.
fn symlink_references(link: &Path, expected: &Path) -> bool {
    fn reference_path(path: &Path) -> Option<PathBuf> {
        Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?))
    }
    let Ok(actual) = std::fs::read_link(link) else {
        return false;
    };
    let resolved = link.parent().unwrap_or_else(|| Path::new(".")).join(actual);
    reference_path(&resolved)
        .zip(reference_path(expected))
        .is_some_and(|(resolved_path, expected_path)| resolved_path == expected_path)
}

fn create_symlink(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, target)
    }
    #[cfg(not(unix))]
    {
        let _ = (source, target);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "offline user-unit enablement requires Unix symlinks",
        ))
    }
}
