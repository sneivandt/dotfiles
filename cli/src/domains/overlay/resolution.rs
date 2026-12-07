//! Private overlay repository resolution and persistence.
//!
//! Overlay repositories contain additional TOML configuration files and
//! custom scripts that extend the main dotfiles configuration.  The overlay
//! path is resolved from CLI args, the `DOTFILES_OVERLAY` environment
//! variable, or the repository's local git config (`dotfiles.overlay`).
use anyhow::{Context as _, Result, bail};
use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};

/// Try to read the overlay path from the `DOTFILES_OVERLAY` environment variable.
#[must_use]
pub(crate) fn read_from_env(env: &dyn crate::infra::env::Env) -> Option<PathBuf> {
    parse_env_overlay(env.var_os("DOTFILES_OVERLAY"))
}

fn parse_env_overlay(raw: Option<std::ffi::OsString>) -> Option<PathBuf> {
    raw.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The git config key used to persist the overlay path.
const OVERLAY_KEY: &str = "dotfiles.overlay";

/// Try to read the persisted overlay path from the repository's local git
/// config (`dotfiles.overlay`).
///
/// # Errors
///
/// Returns an error if the repository or its local configuration cannot be read.
pub(crate) fn read_persisted(root: &Path) -> Result<Option<PathBuf>> {
    crate::infra::config::git_state::read_local(root, OVERLAY_KEY)
        .map(|value| value.map(PathBuf::from))
}

/// Persist the overlay path to the repository's local git config so future
/// runs use the same overlay without requiring the CLI flag.
///
/// # Errors
///
/// Returns an error if the repository cannot be discovered or the config
/// cannot be written, or the path cannot be stored without loss.
pub(crate) fn persist(root: &Path, overlay_path: &Path) -> Result<()> {
    crate::infra::config::git_state::persist_local(
        root,
        OVERLAY_KEY,
        overlay_path
            .to_str()
            .context("cannot save a non-UTF-8 overlay path")?,
    )
}

/// Where a startup overlay selection came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverlaySource {
    Argument,
    Environment,
    Repository,
}

/// Resolve the absolute overlay path and its source without saving it.
/// Non-interactive runs decline explicit linked worktrees without prompting.
pub(crate) fn resolve_from_args(
    cli_overlay: Option<&Path>,
    root: &Path,
    env: &dyn crate::infra::env::Env,
    non_interactive: bool,
) -> Result<Option<(PathBuf, OverlaySource)>> {
    resolve_from_args_with_confirmation(
        cli_overlay,
        root,
        env,
        non_interactive,
        confirm_linked_worktree,
    )
}

/// Resolve an overlay for a read-only discovery command without persisting an
/// explicit path.
///
/// Explicit linked worktrees retain the normal confirmation requirement.
///
/// # Errors
///
/// Returns an error if saved configuration cannot be read, a linked worktree is
/// declined, its confirmation prompt fails, or the selected path cannot be made
/// absolute.
pub(crate) fn resolve_read_only(
    cli_overlay: Option<&Path>,
    root: &Path,
    env: &dyn crate::infra::env::Env,
) -> Result<Option<PathBuf>> {
    resolve_read_only_with_confirmation(cli_overlay, root, env, confirm_linked_worktree)
}

fn resolve_read_only_with_confirmation(
    cli_overlay: Option<&Path>,
    root: &Path,
    env: &dyn crate::infra::env::Env,
    confirm: impl FnOnce(&Path) -> Result<bool>,
) -> Result<Option<PathBuf>> {
    let non_interactive = env.var_os("CI").is_some();
    Ok(
        resolve_from_args_with_confirmation(cli_overlay, root, env, non_interactive, confirm)?
            .map(|(path, _)| path),
    )
}

fn resolve_with_confirmation(
    cli_overlay: Option<&Path>,
    root: &Path,
    env: &dyn crate::infra::env::Env,
    confirm: impl FnOnce(&Path) -> Result<bool>,
) -> Result<Option<(PathBuf, OverlaySource)>> {
    if let Some(path) = cli_overlay {
        let path = absolute_overlay_path(path)?;
        if is_linked_worktree(&path)? && !confirm(&path)? {
            bail!(
                "overlay path {} is a linked Git worktree; selection cancelled",
                path.display()
            );
        }
        return Ok(Some((path, OverlaySource::Argument)));
    }
    if let Some(path) = read_from_env(env) {
        return Ok(Some((
            absolute_overlay_path(&path)?,
            OverlaySource::Environment,
        )));
    }
    if crate::infra::provisioning::resuming_extensions(env)
        && env
            .var_os("DOTFILES_OVERLAY")
            .is_some_and(|path| path.is_empty())
    {
        // The marker explicitly recorded a run without an overlay.
        return Ok(None);
    }
    read_persisted(root)?
        .map(|path| {
            Ok((
                absolute_overlay_path(&root.join(path))?,
                OverlaySource::Repository,
            ))
        })
        .transpose()
}

fn resolve_from_args_with_confirmation(
    cli_overlay: Option<&Path>,
    root: &Path,
    env: &dyn crate::infra::env::Env,
    non_interactive: bool,
    confirm: impl FnOnce(&Path) -> Result<bool>,
) -> Result<Option<(PathBuf, OverlaySource)>> {
    resolve_with_confirmation(cli_overlay, root, env, |path| {
        if non_interactive {
            Ok(false)
        } else {
            confirm(path)
        }
    })
}

fn absolute_overlay_path(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)
        .with_context(|| format!("resolving overlay path: {}", path.display()))?;
    let metadata = std::fs::metadata(&absolute)
        .with_context(|| format!("cannot read overlay directory {}", absolute.display()))?;
    anyhow::ensure!(
        metadata.is_dir(),
        "overlay path is not a directory: {}",
        absolute.display()
    );
    Ok(absolute)
}

fn is_linked_worktree(path: &Path) -> Result<bool> {
    let marker = path.join(".git");
    let Some(metadata) =
        crate::infra::fs::symlink_metadata_optional(&marker, "inspect overlay .git")?
    else {
        return Ok(false);
    };
    if metadata.is_symlink() {
        return Ok(std::fs::metadata(marker)
            .context("resolve overlay .git")?
            .is_file());
    }
    Ok(metadata.is_file())
}

fn prompt_on_terminal(
    input_terminal: bool,
    error_terminal: bool,
    prompt: impl FnOnce() -> Result<bool>,
) -> Result<bool> {
    if !input_terminal || !error_terminal {
        return Ok(false);
    }
    prompt()
}

fn confirm_linked_worktree(path: &Path) -> Result<bool> {
    prompt_on_terminal(
        io::stdin().is_terminal(),
        io::stderr().is_terminal(),
        || read_worktree_confirmation(path),
    )
}

fn read_worktree_confirmation(path: &Path) -> Result<bool> {
    read_worktree_confirmation_with(path, &mut io::stderr(), &mut io::stdin().lock())
}

fn read_worktree_confirmation_with(
    path: &Path,
    output: &mut impl io::Write,
    input: &mut impl io::BufRead,
) -> Result<bool> {
    write!(
        output,
        "Overlay path {} is a linked Git worktree. Use this worktree anyway? [y/N] ",
        path.display()
    )
    .context("writing overlay worktree confirmation")?;
    output
        .flush()
        .context("flushing overlay worktree confirmation")?;

    let mut answer = String::new();
    input
        .read_line(&mut answer)
        .context("reading overlay worktree confirmation")?;
    Ok(is_affirmative(&answer))
}

fn is_affirmative(answer: &str) -> bool {
    let answer = answer.trim();
    answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
}

#[cfg(test)]
#[path = "tests/resolution.rs"]
mod tests;
