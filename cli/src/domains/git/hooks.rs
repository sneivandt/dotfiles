//! Tasks: install and uninstall Git hooks.
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::domains::git::resources::hook::{
    HookFileResource, OWNERSHIP_EXTENSION, REMOVAL_EXTENSION,
};
use crate::engine::{
    Context, ProcessOpts, Task, TaskMeta, TaskResult, process_resources, process_resources_remove,
};

/// Discover current sources and, for removal, installed copies of retired hooks.
fn discover_hooks(ctx: &Context, installing: bool) -> Result<Vec<HookFileResource>> {
    let hooks_src = ctx.hooks_dir();
    let repository =
        git2::Repository::open(ctx.root()).context("opening repository for Git hooks")?;
    let config = repository.config()?;
    let hooks_dst = hooks_destination(ctx.root(), repository.commondir(), &config)?;

    let mut names = BTreeSet::new();
    for entry in read_hooks_directory(hooks_src, !installing)? {
        let entry = entry?;
        let path = entry.path();
        // Extensionless files are hook entry points; helpers and directories stay out.
        if path.extension().is_none() {
            let metadata = std::fs::metadata(&path)
                .with_context(|| format!("inspecting hook source {}", path.display()))?;
            if metadata.is_file() {
                names.insert(entry.file_name());
            } else if !metadata.is_dir() {
                anyhow::bail!("hook source is not a regular file: {}", path.display());
            }
        }
    }
    if !installing {
        add_recorded_hooks(&hooks_dst, &mut names)?;
    }

    let mut resources = Vec::new();
    for name in names {
        let resource = HookFileResource::new(hooks_src.join(&name), hooks_dst.join(&name));
        // A user-owned hooksPath can execute the tracked sources directly.
        if resource.targets_source()? {
            if installing {
                check_direct_hook(&resource)?;
            }
        } else {
            resources.push(resource);
        }
    }
    Ok(resources)
}

fn hooks_destination(root: &Path, common_dir: &Path, config: &git2::Config) -> Result<PathBuf> {
    match config.get_path("core.hooksPath") {
        Ok(path) => {
            let entry = config.get_entry("core.hooksPath")?;
            anyhow::ensure!(
                matches!(
                    entry.level(),
                    git2::ConfigLevel::Local | git2::ConfigLevel::Worktree
                ),
                "core.hooksPath is inherited from shared Git configuration; set a repository-local hooksPath before installing dotfiles hooks"
            );
            anyhow::ensure!(
                !path.as_os_str().is_empty(),
                "core.hooksPath is empty; unset it or set a valid hook directory"
            );
            Ok(root.join(path))
        }
        Err(error) if error.code() == git2::ErrorCode::NotFound => Ok(common_dir.join("hooks")),
        Err(error) => Err(error).context("reading core.hooksPath"),
    }
}

fn read_hooks_directory(
    path: &Path,
    allow_missing: bool,
) -> Result<impl Iterator<Item = std::io::Result<std::fs::DirEntry>>> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => Some(entries),
        Err(error)
            if allow_missing && error.kind() == ErrorKind::NotFound && !entry_may_exist(path) =>
        {
            None
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading hooks directory: {}", path.display()));
        }
    };
    Ok(entries.into_iter().flatten())
}

// Only an absent entry makes the task inapplicable. Let discovery report
// unreadable entries and dangling links instead of treating them as retired.
fn entry_may_exist(path: &Path) -> bool {
    !matches!(path.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
}

fn add_recorded_hooks(directory: &Path, names: &mut BTreeSet<OsString>) -> Result<()> {
    for entry in read_hooks_directory(directory, true)? {
        let entry = entry?;
        let name = entry.file_name();
        let record = Path::new(&name);
        if let Some(ext) = record.extension()
            && (ext == REMOVAL_EXTENSION
                || (ext == OWNERSHIP_EXTENSION && entry.file_type()?.is_file()))
            && let Some(stem) = record.file_stem()
            && Path::new(stem).file_name() == Some(stem)
            && Path::new(stem).extension().is_none()
        {
            names.insert(stem.to_owned());
        }
    }
    Ok(())
}

#[cfg(unix)]
fn check_direct_hook(resource: &HookFileResource) -> Result<()> {
    rustix::fs::access(&resource.target, rustix::fs::Access::EXEC_OK).with_context(|| {
        format!(
            "Git cannot execute its hook at {}; make it executable (chmod +x) or configure a separate repository-local core.hooksPath",
            resource.target.display()
        )
    })
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "match the Unix hook check signature"
)]
const fn check_direct_hook(_resource: &HookFileResource) -> Result<()> {
    Ok(())
}

/// Install git hooks from hooks/ into .git/hooks/.
#[derive(Debug, Default)]
pub struct InstallGitHooks;

impl InstallGitHooks {
    /// Create a Git-hook task.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Task for InstallGitHooks {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Git hooks").with_selector("git-hooks")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        entry_may_exist(ctx.hooks_dir()) && entry_may_exist(&ctx.root().join(".git"))
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let resources = discover_hooks(ctx, true)?;
        process_resources(ctx, resources, &ProcessOpts::strict("install"))
    }
}

/// Remove git hooks that were installed from hooks/.
#[derive(Debug, Default)]
pub struct UninstallGitHooks;

impl UninstallGitHooks {
    /// Create a Git-hook task.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Task for UninstallGitHooks {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new("Git hooks").with_selector("git-hooks")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        entry_may_exist(&ctx.root().join(".git"))
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let resources = discover_hooks(ctx, false)?;
        process_resources_remove(ctx, resources, "remove")
    }
}

#[cfg(all(test, unix))]
#[path = "tests/template_hooks.rs"]
mod template_hooks;

#[cfg(test)]
#[path = "tests/hooks.rs"]
mod tests;
