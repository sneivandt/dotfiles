//! Paru local-repository configuration and snapshot publication.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};

use super::snapshots::Snapshot;
use super::{RecipeReport, ReleaseSource, map_recipes, read_optional, recipes};
use crate::engine::{
    BatchReport, Context, ItemOutcome, Operation, OperationState, Task, TaskMeta, TaskResult,
    process_operation,
};
use crate::infra::ConfigHandle;

/// Prepare package recipe snapshots and Paru local-repository configuration.
#[derive(Debug)]
pub(crate) struct PreparePackageRecipes {
    config: ConfigHandle<Option<ParuBase>>,
}

impl PreparePackageRecipes {
    /// Create the task with a handle to its configuration slice.
    #[must_use]
    pub(crate) const fn new(config: ConfigHandle<Option<ParuBase>>) -> Self {
        Self { config }
    }
}

/// Selected base file and its owning managed source tree.
#[derive(Debug, Clone)]
pub(crate) struct ParuBase {
    /// Source file selected by the symlink declaration.
    pub path: PathBuf,
    /// Owning repository's symlinks directory.
    pub root: PathBuf,
}

impl Task for PreparePackageRecipes {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Package recipes").with_selector("recipes")
    }

    fn applies_to(&self, platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
        platform.supports_aur()
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let base = self
            .config
            .get()
            .as_ref()
            .context("no managed source selected for .config/paru/paru.conf.base")?;
        let root =
            crate::infra::fs::canonicalize(&base.root).context("resolving Paru source tree")?;
        let path =
            crate::infra::fs::canonicalize(&base.path).context("resolving paru.conf.base")?;
        ensure!(
            path.starts_with(root),
            "Paru base source resolves outside its managed source tree"
        );
        process_operation(ctx, &ParuConfig { base: &path })
    }
}

pub(super) struct ParuConfig<'a> {
    pub(super) base: &'a Path,
}

pub(super) struct ParuPlan {
    config: String,
    previous_config: ConfigBaseline,
    snapshots: Vec<SnapshotPlan>,
    config_path: PathBuf,
    failures: Vec<String>,
}

#[derive(PartialEq, Eq)]
struct ConfigBaseline {
    contents: Option<String>,
    link: Option<PathBuf>,
}

impl ConfigBaseline {
    fn read(path: &Path) -> Result<Self> {
        let link = crate::infra::fs::symlink_metadata_optional(path, "inspect Paru configuration")?
            .filter(std::fs::Metadata::is_symlink)
            .map(|_| std::fs::read_link(path))
            .transpose()?;
        Ok(Self {
            contents: read_optional(path)?,
            link,
        })
    }

    fn verify(&self, path: &Path) -> Result<()> {
        ensure!(
            Self::read(path)? == *self,
            "Paru configuration {} changed during preparation; preserve your preferences in paru.conf.base before retrying",
            path.display()
        );
        Ok(())
    }
}

struct SnapshotPlan {
    recipe: String,
    snapshot: Snapshot,
    source: ReleaseSource,
    changed: bool,
}

pub(super) fn build_root(ctx: &Context) -> Result<PathBuf> {
    let root = ctx
        .env()
        .var_os("AURDEST")
        .filter(|v| !v.is_empty())
        .map_or_else(
            || {
                ctx.env()
                    .var_os("XDG_CACHE_HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .unwrap_or_else(|| ctx.home().join(".cache"))
                    .join("paru/clone")
            },
            PathBuf::from,
        );
    ensure!(root.is_absolute(), "Paru build directory must be absolute");
    Ok(root)
}

// Use the same override precedence as Paru. Reject relative or empty overrides
// rather than publish a config whose meaning depends on the caller's cwd.
pub(super) fn paru_config_path(ctx: &Context) -> Result<PathBuf> {
    let path = if let Some(path) = ctx.env().var_os("PARU_CONF") {
        PathBuf::from(path)
    } else if let Some(path) = ctx.env().var_os("XDG_CONFIG_HOME") {
        let path = PathBuf::from(path);
        ensure!(path.is_absolute(), "XDG_CONFIG_HOME must be absolute");
        path.join("paru/paru.conf")
    } else {
        ctx.home().join(".config/paru/paru.conf")
    };
    ensure!(path.is_absolute(), "Paru config path must be absolute");
    Ok(path)
}

pub(super) fn config_path(path: &Path) -> Result<&str> {
    let text = path.to_str().context("Paru path is not UTF-8")?;
    ensure!(
        text.trim() == text && !text.contains(['\n', '\r', '#']),
        "unsupported character in Paru path"
    );
    Ok(text)
}

pub(super) fn repository_name(base: &str) -> String {
    let trimmed = base.strip_prefix("dotfiles-").unwrap_or(base);
    let stem = trimmed.strip_suffix("-dotfiles").unwrap_or(trimmed);
    if stem.is_empty() || stem == "dotfiles" {
        "dotfiles".to_owned()
    } else {
        format!("dotfiles-{stem}")
    }
}

pub(super) fn repository_section(base: &str, path: &Path) -> Result<String> {
    let name = repository_name(base);
    Ok(format!(
        "\n[{name}]\nPath = {}\nGenerateSrcinfo\n",
        config_path(path)?
    ))
}

impl Operation for ParuConfig<'_> {
    type Plan = ParuPlan;

    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>> {
        let base = std::fs::read_to_string(self.base).context("reading paru.conf.base")?;
        let build_root = build_root(ctx)?;
        let mut content = format!(
            "# Generated by dotfiles from paru.conf.base.\n{base}\n[options]\nCloneDir = {}\n",
            config_path(&build_root)?
        );
        let mut snapshots = Vec::new();
        let mut failures = Vec::new();
        for (directory, source) in recipes(ctx)? {
            let prepared =
                Snapshot::plan(&build_root, &source.package_base, &directory, ctx.dry_run())
                    .and_then(|snapshot| {
                        Ok((snapshot.validated_metadata(&source)?.is_none(), snapshot))
                    });
            match prepared {
                Ok((changed, snapshot)) => {
                    content.push_str(&repository_section(&source.package_base, &snapshot.path)?);
                    snapshots.push(SnapshotPlan {
                        recipe: directory
                            .file_name()
                            .context("missing recipe name")?
                            .to_string_lossy()
                            .into_owned(),
                        snapshot,
                        source,
                        changed,
                    });
                }
                Err(error) => {
                    failures.push(format!("{} unavailable: {error:#}", source.package_base));
                }
            }
        }
        let config_path = paru_config_path(ctx)?;
        let previous_config = ConfigBaseline::read(&config_path)?;
        let snapshots_current = snapshots.iter().all(|prepared| !prepared.changed);
        if previous_config.contents.as_deref() == Some(&content)
            && snapshots_current
            && failures.is_empty()
        {
            return Ok(OperationState::Complete { already_ok: None });
        }
        Ok(OperationState::needs_run(ParuPlan {
            config: content,
            config_path,
            previous_config,
            snapshots,
            failures,
        }))
    }

    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        let mut report = RecipeReport::new(ctx, true);
        for prepared in &plan.snapshots {
            if prepared.changed {
                report.refresh(&prepared.recipe, &prepared.snapshot.path);
            }
        }
        if plan.previous_config.contents.as_deref() != Some(&plan.config) {
            report.update("paru configuration", &plan.config_path);
        }
        report.finish(&plan.failures)
    }

    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        let mut content = plan.config.clone();
        let mut report = RecipeReport::new(ctx, false);
        let mut failures = plan.failures.clone();
        let validations = map_recipes(ctx, &plan.snapshots, |prepared| {
            prepared.snapshot.validate_metadata(ctx, &prepared.source)
        });
        // Every validation has finished. An interrupted worker stops publication,
        // including earlier recipes whose validations happened to succeed.
        let validations: Vec<_> = validations
            .into_iter()
            .map(|result| match result {
                Err(error) if crate::infra::exec::ExecError::is_cancellation(&error) => Err(error),
                other => Ok(other),
            })
            .collect::<Result<_>>()?;
        // The final configuration check or write follows every snapshot.
        let publications = plan.snapshots.len() + 1;
        report.check_publication(&failures, publications)?;
        plan.previous_config.verify(&plan.config_path)?;
        for (index, (prepared, validation)) in plan.snapshots.iter().zip(validations).enumerate() {
            report.check_publication(&failures, publications - index)?;
            let snapshot = &prepared.snapshot;
            let result = validation.and_then(|srcinfo| {
                let write_inputs = snapshot.metadata_changed(&srcinfo) || snapshot.needs_write()?;
                if write_inputs {
                    snapshot.apply(&srcinfo)?;
                }
                snapshot.record_validation(&prepared.source, &srcinfo)?;
                Ok(write_inputs || prepared.changed)
            });
            match result {
                Ok(true) => report.refresh(&prepared.recipe, &snapshot.path),
                Ok(false) => {}
                Err(error) => {
                    let base = snapshot
                        .path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .context("invalid snapshot base")?;
                    content = content.replace(&repository_section(base, &snapshot.path)?, "");
                    failures.push(format!("{base} unavailable: {error:#}"));
                }
            }
        }
        report.check_publication(&failures, 1)?;
        let path = &plan.config_path;
        let write_config = plan.previous_config.contents.as_deref() != Some(&content);
        let result = if write_config {
            crate::infra::fs::write_atomic_checked(path, &content, || {
                plan.previous_config.verify(path)
            })
        } else {
            plan.previous_config.verify(path)
        };
        if let Err(error) = result {
            let mut stats = report.report_stats(&failures)?;
            stats.record(ItemOutcome::Failed);
            return Err(BatchReport::with_progress(error, stats, 0));
        }
        if write_config {
            report.update("paru configuration", path);
        }
        if report.changed == 0 && failures.is_empty() {
            return Ok(TaskResult::Ok);
        }
        report.finish(&failures)
    }
}
