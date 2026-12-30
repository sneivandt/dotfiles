//! GitHub release pin refreshes for tracked Arch package recipes.

use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;

use super::{RecipeReport, ReleaseSource, read_optional, recipes, safe_component};
use crate::engine::{
    Context, Operation, OperationState, Task, TaskMeta, TaskResult, process_operation,
};
use crate::infra::fs::write_atomic;
use crate::infra::github::{CacheWrites, Releases, github_token};

/// Refresh release pins for the tracked Arch package recipe directories.
#[derive(Debug)]
pub(crate) struct UpdateRecipeVersions;

impl Task for UpdateRecipeVersions {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Recipe versions").with_selector("recipe-versions")
    }

    fn applies_to(&self, platform: crate::infra::platform::Platform, _is_ci: bool) -> bool {
        platform.supports_aur()
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        process_operation(ctx, &ReleaseUpdates)
    }
}

pub(super) struct ReleaseUpdates;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

struct ReleasePins {
    recipe: String,
    path: PathBuf,
    content: String,
}

pub(super) struct ReleasePlan {
    files: Vec<ReleasePins>,
    failures: Vec<String>,
    cache: CacheWrites,
}

impl Operation for ReleaseUpdates {
    type Plan = ReleasePlan;

    fn current_state(&self, ctx: &Context) -> Result<OperationState<Self::Plan>> {
        let mut files = Vec::new();
        let mut failures = Vec::new();
        let recipes = recipes(ctx)?;
        if recipes.is_empty() {
            return Ok(OperationState::Complete { already_ok: None });
        }
        let token = github_token(&**ctx.env(), ctx.executor());
        let mut releases = Releases::new(ctx.root(), ctx.http(), token)
            .with_cancellation(ctx.cancellation_token());
        for (directory, source) in recipes {
            let discovered =
                releases.latest(&source.repository, |body| release_pins(&source, body));
            match discovered {
                Ok(pins) => {
                    let path = directory.join("version.sh");
                    match read_optional(&path) {
                        Ok(existing) if existing.as_deref() == Some(&pins) => {}
                        Ok(_) => files.push(ReleasePins {
                            recipe: directory
                                .file_name()
                                .context("missing recipe name")?
                                .to_string_lossy()
                                .into_owned(),
                            path,
                            content: pins,
                        }),
                        Err(error) => failures.push(format!("{}: {error:#}", source.package_base)),
                    }
                }
                Err(error) if crate::infra::exec::ExecError::is_cancellation(&error) => {
                    return Err(error);
                }
                Err(error) => {
                    failures.push(format!(
                        "{} release refresh failed; existing pins retained: {error:#}",
                        source.package_base
                    ));
                }
            }
        }
        let cache = releases.into_cache_writes();
        if files.is_empty() && failures.is_empty() && cache.is_empty() {
            Ok(OperationState::Complete { already_ok: None })
        } else {
            Ok(OperationState::needs_run(ReleasePlan {
                files,
                failures,
                cache,
            }))
        }
    }

    fn preview(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        let mut report = RecipeReport::new(ctx, true);
        for pins in &plan.files {
            report.update(&pins.recipe, &pins.path);
        }
        report.finish(&plan.failures)
    }

    fn apply(&self, ctx: &Context, plan: &Self::Plan) -> Result<TaskResult> {
        let mut failures = plan.failures.clone();
        let mut report = RecipeReport::new(ctx, false);
        report.check_publication(&failures, plan.files.len())?;
        plan.cache.persist();
        for (index, pins) in plan.files.iter().enumerate() {
            report.check_publication(&failures, plan.files.len() - index)?;
            let path = &pins.path;
            match write_atomic(path, &pins.content) {
                Ok(()) => report.update(&pins.recipe, path),
                Err(error) => failures.push(format!("writing {}: {error:#}", path.display())),
            }
        }
        report.finish(&failures)
    }
}

pub(super) fn release_pins(source: &ReleaseSource, raw: &str) -> Result<String> {
    source.validate()?;
    let release: Release = serde_json::from_str(raw).context("parsing GitHub release")?;
    ensure!(
        !release.draft && !release.prerelease,
        "expected a stable published release"
    );
    let version = if let Some(prefix) = &source.tag_prefix {
        release
            .tag_name
            .strip_prefix(prefix)
            .context("release tag does not match configured prefix")?
    } else {
        release
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&release.tag_name)
    };
    ensure!(
        safe_component(version)
            && version.bytes().next().is_some_and(|b| b.is_ascii_digit())
            && !version.contains('-'),
        "unsupported release version"
    );
    let mut content = format!(
        "# Generated by dotfiles recipe-versions; sourced by PKGBUILD.\n# shellcheck shell=bash\n# shellcheck disable=SC2034\npkgver='{version}'\n"
    );
    for (arch, name) in &source.assets {
        #[expect(
            clippy::literal_string_with_formatting_args,
            reason = "release descriptors use a literal version placeholder"
        )]
        let name = name.replace("{version}", version);
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == name)
            .with_context(|| format!("release asset missing: {name}"))?;
        let digest = asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .with_context(|| format!("SHA-256 digest missing for {name}"))?;
        ensure!(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid SHA-256 digest for {name}"
        );
        writeln!(content, "sha256sums_{arch}=('{digest}')")?;
    }
    Ok(content)
}
