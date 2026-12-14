//! Privileged system-file convergence driven by `conf/system-files.toml`.

mod install;
mod merge_ini;
mod merge_json;
mod merge_pam;
mod merge_toml;

use install::ATOMIC_INSTALL;
#[cfg(all(unix, test))]
use install::prepare_in_private_stage;
pub(crate) use install::privileged_prepare;
use install::read_fragment;
#[cfg(all(unix, test))]
use install::validate_privileged_target;
#[cfg(all(unix, test))]
use install::verified_fragment;
use merge_ini::contains_ini;
#[cfg(test)]
use merge_ini::ini_line_key;
use merge_ini::ini_settings;
use merge_ini::merge_ini;
use merge_json::contains_json;
use merge_json::merge_json;
use merge_json::parse_json;
use merge_pam::merge_pam;
#[cfg(test)]
use merge_pam::pam_rule_identity;
#[cfg(all(unix, test))]
use merge_pam::same_pam_rule;
use merge_pam::validate_pam_rules;
use merge_toml::contains_toml;
use merge_toml::merge_toml;
use merge_toml::parse_toml;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, anyhow};

use crate::domains::system::config::system_files::{MergeStrategy, SystemFile};
use crate::engine::{
    PlannedResource, PlannedState, Resource, ResourceChange, ResourceResult, ResourceState,
    apply_discovered,
};
use crate::infra::exec::{CommandSpec, Executor, OutputLog};

const PRIVILEGED_ASSESSMENT_REASON: &str =
    "requires privileged assessment; destination was not read";

/// Converges one system file from a tracked source fragment.
pub(crate) struct SystemFileResource {
    entry: SystemFile,
    target_root: PathBuf,
    executor: Arc<dyn Executor>,
}

/// Immutable convergence plan produced by [`SystemFileResource::discover`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SystemFilePlan {
    target: PathBuf,
    source: PathBuf,
    fragment_hash: String,
    content: PlanContent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PlanContent {
    Observed {
        current: Option<String>,
        desired: String,
        baseline: Option<TargetFingerprint>,
    },
    PrivilegedOnly {
        target_resolved: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TargetFingerprint {
    content_hash: String,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    uid: u32,
    #[cfg(unix)]
    gid: u32,
    #[cfg(unix)]
    mode: u32,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

enum ObservedFile {
    Missing,
    NonRegular,
    Present {
        content: String,
        fingerprint: TargetFingerprint,
    },
}

#[cfg(unix)]
pub(super) enum CurrentFile {
    Missing,
    NonRegular,
    Present(String),
}

#[derive(Clone, Copy)]
pub(super) enum CurrentContent<'a> {
    Missing,
    NonRegular,
    Present(&'a str),
}

pub(super) enum MergeOutcome {
    Correct,
    NeedsWrite { desired: String },
    Invalid { reason: String },
}

#[derive(Debug)]
enum TargetAssessment {
    Missing {
        target: PathBuf,
        desired: String,
    },
    Correct,
    Incorrect {
        target: PathBuf,
        current: String,
        desired: String,
        baseline: TargetFingerprint,
    },
    PrivilegedOnly {
        target: PathBuf,
        target_resolved: bool,
    },
    Invalid {
        reason: String,
    },
}

impl TargetAssessment {
    fn into_resource_state(self) -> ResourceState {
        match self {
            Self::Missing { .. } => ResourceState::Missing,
            Self::Correct => ResourceState::Correct,
            Self::Incorrect { .. } => ResourceState::Incorrect {
                current: "managed content differs".to_string(),
            },
            Self::PrivilegedOnly { .. } => ResourceState::Unknown {
                reason: PRIVILEGED_ASSESSMENT_REASON.to_string(),
            },
            Self::Invalid { reason } => ResourceState::Invalid { reason },
        }
    }
}

impl std::fmt::Debug for SystemFileResource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemFileResource")
            .field("target", &self.entry.target)
            .field("source", &self.entry.source_path())
            .field("merge", &self.entry.merge)
            .finish_non_exhaustive()
    }
}

impl SystemFileResource {
    /// Create a resource from one configured system file.
    #[must_use]
    pub(crate) fn new(entry: SystemFile, executor: Arc<dyn Executor>) -> Self {
        Self {
            entry,
            target_root: PathBuf::from("/etc"),
            executor,
        }
    }

    fn fragment(&self) -> ResourceResult<String> {
        let source = self.entry.source_path();
        read_fragment(&source)
            .and_then(|bytes| String::from_utf8(bytes).map_err(Into::into))
            .with_context(|| format!("reading {}", source.display()))
            .map_err(Into::into)
    }

    fn checked_target(&self) -> anyhow::Result<PathBuf> {
        let root = dunce::canonicalize(&self.target_root)?;
        let target = crate::infra::fs::resolve_target_entry(&self.entry.target)?;
        anyhow::ensure!(
            target != root && target.starts_with(&root),
            "system file target {} resolves outside {} to {}",
            self.entry.target.display(),
            self.target_root.display(),
            target.display()
        );
        Ok(target)
    }

    fn validate_installation_target(&self) -> anyhow::Result<()> {
        let target = &self.entry.target;
        // The private boundary is absolute, so this also excludes relative targets.
        anyhow::ensure!(
            target.starts_with(&self.target_root),
            "unsafe system file target {}: must be inside {}",
            target.display(),
            self.target_root.display()
        );
        anyhow::ensure!(
            target != &self.target_root,
            "unsafe system file target {}: must be a file beneath {}, not the root directory itself",
            target.display(),
            self.target_root.display()
        );
        anyhow::ensure!(
            !target.components().any(|component| matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )),
            "unsafe system file target {}: must not contain '.' or '..' path segments",
            target.display()
        );
        Ok(())
    }

    fn assess_with_target(
        &self,
        fragment: &str,
        resolved: anyhow::Result<PathBuf>,
    ) -> ResourceResult<TargetAssessment> {
        self.validate_installation_target()?;
        let target = match resolved {
            Ok(target) => target,
            Err(error) if permission_denied(&error) => {
                return Ok(TargetAssessment::PrivilegedOnly {
                    target: self.entry.target.clone(),
                    target_resolved: false,
                });
            }
            Err(error) => return Err(error.into()),
        };
        let observed = match Self::observe_target(&target).map_err(anyhow::Error::from) {
            Ok(observed) => observed,
            Err(error) if permission_denied(&error) => {
                return Ok(TargetAssessment::PrivilegedOnly {
                    target,
                    target_resolved: true,
                });
            }
            Err(error) => return Err(error.into()),
        };
        match observed {
            ObservedFile::Missing => match self.evaluate_content(CurrentContent::Missing, fragment)
            {
                MergeOutcome::NeedsWrite { desired } => {
                    Ok(TargetAssessment::Missing { target, desired })
                }
                MergeOutcome::Invalid { reason } => Ok(TargetAssessment::Invalid { reason }),
                MergeOutcome::Correct => Ok(TargetAssessment::Correct),
            },
            ObservedFile::NonRegular => {
                match self.evaluate_content(CurrentContent::NonRegular, fragment) {
                    MergeOutcome::Invalid { reason } => Ok(TargetAssessment::Invalid { reason }),
                    MergeOutcome::Correct => Ok(TargetAssessment::Correct),
                    MergeOutcome::NeedsWrite { desired } => {
                        Ok(TargetAssessment::Missing { target, desired })
                    }
                }
            }
            ObservedFile::Present {
                content,
                fingerprint,
            } => match self.evaluate_content(CurrentContent::Present(&content), fragment) {
                MergeOutcome::Correct => Ok(TargetAssessment::Correct),
                MergeOutcome::NeedsWrite { desired } => Ok(TargetAssessment::Incorrect {
                    target,
                    current: content,
                    desired,
                    baseline: fingerprint,
                }),
                MergeOutcome::Invalid { reason } => Ok(TargetAssessment::Invalid { reason }),
            },
        }
    }

    fn observe_target(target: &std::path::Path) -> ResourceResult<ObservedFile> {
        observe_target_impl(target)
    }

    #[cfg(unix)]
    fn current_content(target: &std::path::Path) -> ResourceResult<CurrentFile> {
        Ok(match Self::observe_target(target)? {
            ObservedFile::Missing => CurrentFile::Missing,
            ObservedFile::NonRegular => CurrentFile::NonRegular,
            ObservedFile::Present { content, .. } => CurrentFile::Present(content),
        })
    }

    fn desired_content(&self, current: &str, fragment: &str) -> anyhow::Result<String> {
        match self.entry.merge {
            MergeStrategy::Toml => merge_toml(current, fragment),
            MergeStrategy::Json => merge_json(current, fragment),
            MergeStrategy::Ini => merge_ini(current, fragment),
            MergeStrategy::Pam => merge_pam(current, fragment),
            MergeStrategy::CreateOnly => Ok(fragment.to_owned()),
        }
    }

    fn content_is_correct(&self, current: &str, fragment: &str) -> anyhow::Result<bool> {
        match self.entry.merge {
            MergeStrategy::Toml => contains_toml(current, fragment),
            MergeStrategy::Json => contains_json(current, fragment),
            MergeStrategy::Ini => contains_ini(current, fragment),
            MergeStrategy::Pam => Ok(merge_pam(current, fragment)? == current),
            MergeStrategy::CreateOnly => Ok(current == fragment),
        }
    }

    pub(super) fn evaluate_content(
        &self,
        current: CurrentContent<'_>,
        fragment: &str,
    ) -> MergeOutcome {
        match current {
            CurrentContent::NonRegular => MergeOutcome::Invalid {
                reason: format!("{} is not a regular file", self.entry.target.display()),
            },
            CurrentContent::Missing if self.entry.merge == MergeStrategy::Pam => {
                MergeOutcome::Invalid {
                    reason: format!(
                        "required PAM service file {} is missing",
                        self.entry.target.display()
                    ),
                }
            }
            CurrentContent::Missing => match self.desired_content("", fragment) {
                Ok(desired) => MergeOutcome::NeedsWrite { desired },
                Err(error) => MergeOutcome::Invalid {
                    reason: error.to_string(),
                },
            },
            CurrentContent::Present(content) => match self.entry.merge {
                MergeStrategy::Pam => match merge_pam(content, fragment) {
                    Err(error) => MergeOutcome::Invalid {
                        reason: error.to_string(),
                    },
                    Ok(desired) if desired == content => MergeOutcome::Correct,
                    Ok(desired) => MergeOutcome::NeedsWrite { desired },
                },
                MergeStrategy::CreateOnly => {
                    if content == fragment {
                        MergeOutcome::Correct
                    } else {
                        MergeOutcome::Invalid {
                            reason: format!(
                                "{} already exists with different content; review the existing file before retrying",
                                self.entry.target.display()
                            ),
                        }
                    }
                }
                MergeStrategy::Toml | MergeStrategy::Json | MergeStrategy::Ini => {
                    match self.content_is_correct(content, fragment) {
                        Err(error) => MergeOutcome::Invalid {
                            reason: error.to_string(),
                        },
                        Ok(true) => MergeOutcome::Correct,
                        Ok(false) => match self.desired_content(content, fragment) {
                            Ok(desired) => MergeOutcome::NeedsWrite { desired },
                            Err(error) => MergeOutcome::Invalid {
                                reason: error.to_string(),
                            },
                        },
                    }
                }
            },
        }
    }

    fn revalidate_plan(&self, plan: &SystemFilePlan) -> ResourceResult<()> {
        self.validate_installation_target()?;

        let source_path = self.entry.source_path();
        let source_bytes = read_fragment(&source_path)
            .with_context(|| format!("reading {}", source_path.display()))?;
        let canonical_source = dunce::canonicalize(&source_path)
            .with_context(|| format!("resolving {}", source_path.display()))?;
        if canonical_source != plan.source
            || crate::infra::fs::content_hash(&source_bytes) != plan.fragment_hash
        {
            return Err(crate::engine::resource::ResourceError::conflicting_state(
                self.description(),
                "unchanged system file fragment",
                "system file fragment changed after discovery; retry the update",
            ));
        }

        match (&plan.content, self.checked_target()) {
            (
                PlanContent::PrivilegedOnly {
                    target_resolved: false,
                },
                Err(error),
            ) if permission_denied(&error) => {}
            (_, Ok(resolved)) if resolved == plan.target => {}
            (_, Ok(resolved)) => {
                return Err(crate::engine::resource::ResourceError::conflicting_state(
                    self.description(),
                    plan.target.display().to_string(),
                    format!(
                        "system file target resolution changed after discovery to {}; retry the update",
                        resolved.display()
                    ),
                ));
            }
            (_, Err(error)) if permission_denied(&error) => {
                return Err(crate::engine::resource::ResourceError::conflicting_state(
                    self.description(),
                    "readable system file target",
                    "system file target permissions changed after discovery; retry the update",
                ));
            }
            (_, Err(error)) => return Err(error.into()),
        }

        if let PlanContent::Observed { baseline, .. } = &plan.content {
            let observed = match Self::observe_target(&plan.target).map_err(anyhow::Error::from) {
                Ok(observed) => observed,
                Err(error) if permission_denied(&error) => {
                    return Err(crate::engine::resource::ResourceError::conflicting_state(
                        self.description(),
                        "readable system file target",
                        "system file target permissions changed after discovery; retry the update",
                    ));
                }
                Err(error) => return Err(error.into()),
            };
            let unchanged = match (baseline, observed) {
                (None, ObservedFile::Missing) => true,
                (Some(expected), ObservedFile::Present { fingerprint, .. }) => {
                    fingerprint == *expected
                }
                (None, ObservedFile::NonRegular | ObservedFile::Present { .. })
                | (Some(_), ObservedFile::Missing | ObservedFile::NonRegular) => false,
            };
            if !unchanged {
                return Err(crate::engine::resource::ResourceError::conflicting_state(
                    self.description(),
                    "unchanged system file target",
                    "system file target changed after discovery; retry the update",
                ));
            }
        }

        Ok(())
    }
}

impl Resource for SystemFileResource {
    fn description(&self) -> String {
        self.entry.target.display().to_string()
    }

    fn apply(&self) -> ResourceResult<ResourceChange> {
        apply_discovered(self)
    }
}

impl PlannedResource for SystemFileResource {
    type Plan = SystemFilePlan;

    fn discover(&self) -> ResourceResult<PlannedState<Self::Plan>> {
        let fragment = self.fragment()?;
        if let Err(error) = validate_fragment(self.entry.merge, &fragment) {
            return Ok(PlannedState::Invalid {
                reason: error.to_string(),
            });
        }
        let assessment = self.assess_with_target(&fragment, self.checked_target())?;
        let make_plan = |target, content| -> ResourceResult<SystemFilePlan> {
            let source = dunce::canonicalize(self.entry.source_path())
                .with_context(|| format!("resolving {}", self.entry.source_path().display()))?;
            Ok(SystemFilePlan {
                target,
                source,
                fragment_hash: crate::infra::fs::content_hash(fragment.as_bytes()),
                content,
            })
        };
        match assessment {
            TargetAssessment::Correct => Ok(PlannedState::Correct),
            TargetAssessment::Missing { target, desired } => Ok(PlannedState::Missing(make_plan(
                target,
                PlanContent::Observed {
                    current: None,
                    desired,
                    baseline: None,
                },
            )?)),
            TargetAssessment::Incorrect {
                target,
                current,
                desired,
                baseline,
            } => Ok(PlannedState::Incorrect {
                current: "managed content differs".to_string(),
                plan: make_plan(
                    target,
                    PlanContent::Observed {
                        current: Some(current),
                        desired,
                        baseline: Some(baseline),
                    },
                )?,
            }),
            TargetAssessment::PrivilegedOnly {
                target,
                target_resolved,
            } => Ok(PlannedState::Incorrect {
                current: PRIVILEGED_ASSESSMENT_REASON.to_string(),
                plan: make_plan(target, PlanContent::PrivilegedOnly { target_resolved })?,
            }),
            TargetAssessment::Invalid { reason }
                if self.entry.merge == MergeStrategy::CreateOnly =>
            {
                // A later declaration may reference this dedicated file. Never
                // publish such a reference when its prerequisite belongs to the
                // administrator.
                Err(crate::engine::resource::ResourceError::conflicting_state(
                    self.description(),
                    "a missing or identical dedicated file",
                    reason,
                ))
            }
            TargetAssessment::Invalid { reason } => Ok(PlannedState::Invalid { reason }),
        }
    }

    fn dry_run_preview_plan(&self, plan: &Self::Plan) -> Option<Vec<String>> {
        let PlanContent::Observed {
            current, desired, ..
        } = &plan.content
        else {
            return None;
        };
        let current = current.as_deref().unwrap_or("");
        let diff = crate::engine::diff::preview_diff(current, desired);
        (!diff.is_empty()).then_some(diff)
    }

    fn apply_plan(&self, plan: Self::Plan) -> ResourceResult<ResourceChange> {
        self.revalidate_plan(&plan)?;
        let result = self
            .executor
            .execute(
                CommandSpec::new("sudo")
                    .args(&[
                        "-n",
                        "--",
                        "sh",
                        "-c",
                        ATOMIC_INSTALL,
                        "dotfiles-system-file",
                    ])
                    .arg(std::env::current_exe()?)
                    .arg(&plan.target)
                    .arg(&plan.source)
                    .arg(&self.target_root)
                    .arg(self.entry.merge.as_str())
                    .arg(&plan.fragment_hash)
                    .redact_arguments()
                    .output_log(OutputLog::Omit),
            )
            .with_context(|| format!("installing {}", self.entry.target.display()))?;
        match result.stdout.trim() {
            "applied" => Ok(ResourceChange::Applied),
            "already-correct" => Ok(ResourceChange::AlreadyCorrect),
            _ => Err(anyhow!("invalid system file installation response").into()),
        }
    }
}

impl SystemFileResource {
    /// Read-only inspection of the target state without escalating privileges.
    ///
    /// Used by `explain` and `ConfigureSystemFiles::needs_elevation`: unreadable
    /// privileged targets report [`ResourceState::Unknown`] and `CreateOnly`
    /// conflicts report [`ResourceState::Invalid`], whereas [`PlannedResource::discover`]
    /// plans privileged convergence or halts sequential batches with a conflict error.
    pub(crate) fn inspect_state(&self) -> ResourceResult<ResourceState> {
        let fragment = self.fragment()?;
        if let Err(error) = validate_fragment(self.entry.merge, &fragment) {
            return Ok(ResourceState::Invalid {
                reason: error.to_string(),
            });
        }
        Ok(self
            .assess_with_target(&fragment, self.checked_target())?
            .into_resource_state())
    }
}

#[cfg(unix)]
fn observe_target_unix(target: &std::path::Path) -> ResourceResult<ObservedFile> {
    use std::io::Read as _;
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};

    let flags = rustix::fs::OFlags::NOFOLLOW
        .union(rustix::fs::OFlags::NONBLOCK)
        .bits()
        .cast_signed();
    let mut file = match fs::File::options()
        .read(true)
        .custom_flags(flags)
        .open(target)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(ObservedFile::Missing);
        }
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(code)
                    if code == rustix::io::Errno::LOOP.raw_os_error()
                        || code == rustix::io::Errno::NXIO.raw_os_error()
            ) =>
        {
            return Ok(ObservedFile::NonRegular);
        }
        Err(error) => {
            return Err(anyhow!(error)
                .context(format!("reading {}", target.display()))
                .into());
        }
    };
    let metadata = file
        .metadata()
        .with_context(|| format!("reading metadata for {}", target.display()))?;
    if !metadata.is_file() {
        return Ok(ObservedFile::NonRegular);
    }
    let mut content = String::new();
    #[expect(
        clippy::verbose_file_reads,
        reason = "read through the O_NOFOLLOW|O_NONBLOCK fstat-verified descriptor instead of reopening the path"
    )]
    file.read_to_string(&mut content)
        .with_context(|| format!("reading {}", target.display()))?;
    let fingerprint = TargetFingerprint {
        content_hash: crate::infra::fs::content_hash(content.as_bytes()),
        dev: metadata.dev(),
        ino: metadata.ino(),
        uid: metadata.uid(),
        gid: metadata.gid(),
        mode: metadata.mode(),
        ctime: metadata.ctime(),
        ctime_nsec: metadata.ctime_nsec(),
    };
    Ok(ObservedFile::Present {
        content,
        fingerprint,
    })
}

#[cfg(not(unix))]
fn observe_target_non_unix(target: &std::path::Path) -> ResourceResult<ObservedFile> {
    let metadata = match fs::symlink_metadata(target) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(ObservedFile::Missing);
        }
        Err(error) => {
            return Err(anyhow!(error)
                .context(format!("reading metadata for {}", target.display()))
                .into());
        }
    };
    if !metadata.is_file() {
        return Ok(ObservedFile::NonRegular);
    }
    let content =
        fs::read_to_string(target).with_context(|| format!("reading {}", target.display()))?;
    let fingerprint = TargetFingerprint {
        content_hash: crate::infra::fs::content_hash(content.as_bytes()),
    };
    Ok(ObservedFile::Present {
        content,
        fingerprint,
    })
}

#[cfg(not(unix))]
use observe_target_non_unix as observe_target_impl;
#[cfg(unix)]
use observe_target_unix as observe_target_impl;

fn permission_denied(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io_error| io_error.kind() == ErrorKind::PermissionDenied)
    })
}

pub(crate) fn validate_fragment(merge: MergeStrategy, fragment: &str) -> anyhow::Result<()> {
    match merge {
        MergeStrategy::Toml => parse_toml(fragment).map(drop),
        MergeStrategy::Json => parse_json(fragment, false).map(drop),
        MergeStrategy::Ini => ini_settings(fragment, true).map(drop),
        MergeStrategy::Pam => validate_pam_rules(fragment),
        MergeStrategy::CreateOnly => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/system_file.rs"]
mod tests;
