//! Command startup resolution, run locking, profile/root discovery, and configuration loading.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::app::config::Config;
use crate::app::config::profiles;
use crate::domains::overlay::resolution::{self as overlay_resolution, OverlaySource};
use crate::domains::repository::update::{CheckoutSnapshot, ensure_recovery_clear};
use crate::infra::logging::{LogEvent, Logger, Output as _, OutputExt as _};
use crate::infra::platform::Platform;

use super::RuntimePolicy;

/// Deferred Ctrl-C handler registration activated once interactive startup
/// prompts finish.
pub(crate) struct InterruptInstaller<'a> {
    install: Option<Box<dyn FnOnce() + 'a>>,
}

impl std::fmt::Debug for InterruptInstaller<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InterruptInstaller")
            .field("pending", &self.install.is_some())
            .finish()
    }
}

impl<'a> InterruptInstaller<'a> {
    /// Register a one-shot callback invoked after interactive startup prompts.
    pub(crate) fn new(install: impl FnOnce() + 'a) -> Self {
        Self {
            install: Some(Box::new(install)),
        }
    }

    #[cfg(test)]
    pub(crate) const fn noop() -> Self {
        Self { install: None }
    }

    /// Run the deferred installer if it has not already run.
    pub(crate) fn install(&mut self) {
        if let Some(install) = self.install.take() {
            install();
        }
    }
}

/// Keep the accepted checkout selections and their command lock through startup.
pub(super) struct CommandStartup {
    pub(super) root: PathBuf,
    pub(super) overlay: Option<(PathBuf, OverlaySource)>,
    pub(super) run_lock: Option<crate::infra::run_lock::CommandLocks>,
    pub(super) profile: Option<(profiles::Profile, profiles::ProfileSource)>,
}

impl CommandStartup {
    pub(super) fn resolve(runtime: &RuntimePolicy<'_>, log: &Logger) -> Result<Self> {
        let root = resolve_root(runtime)?;
        let run_lock = acquire_run_lock(runtime, &root, log)?;
        let overlay = overlay_resolution::resolve_from_args(
            runtime.global.overlay.as_deref(),
            &root,
            runtime.env.as_ref(),
            runtime.execution.non_interactive,
        )?;
        Ok(Self {
            root,
            overlay,
            run_lock,
            profile: None,
        })
    }

    pub(super) fn for_mutation(
        runtime: &RuntimePolicy<'_>,
        log: &Logger,
        token: &crate::engine::CancellationToken,
        interrupts: &mut InterruptInstaller<'_>,
    ) -> Result<Self> {
        let color = runtime.global.color;
        Self::for_mutation_with_profile_prompt(runtime, log, token, interrupts, || {
            profiles::prompt_interactive(color)
        })
    }

    pub(super) fn for_mutation_with_profile_prompt(
        runtime: &RuntimePolicy<'_>,
        log: &Logger,
        token: &crate::engine::CancellationToken,
        interrupts: &mut InterruptInstaller<'_>,
        prompt: impl FnOnce() -> Result<String>,
    ) -> Result<Self> {
        let mut startup = Self::resolve(runtime, log)?;
        // Task filters control synchronization, not permission to consume a partial checkout.
        ensure_recovery_clear(&startup.root)?;
        // The preflight can restart before the overlay is needed. Keep the
        // recovery check before any prompt, startup header, or restart, then
        // check again with the overlay lock held.
        startup.ensure_overlay_recovery_clear()?;
        let platform = Platform::detect();
        let overlay_path = startup.overlay.as_ref().map(|(path, _)| path.as_path());
        let (profile, source) =
            resolve_profile(runtime, &startup.root, platform, overlay_path, log, prompt)?;
        interrupts.install();
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        if super::reexec::should_check_self_update(runtime) {
            super::reexec::prepare_self_update(
                runtime,
                &startup.root,
                Some((profile.name.as_str(), source)),
                startup.run_lock.as_ref(),
                log,
                token,
            )?;
        }
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        startup.profile = Some((profile, source));
        startup.protect_overlay(runtime, log)?;
        startup.ensure_overlay_recovery_clear()?;
        Ok(startup)
    }

    pub(super) fn for_repository_mutation(
        runtime: &RuntimePolicy<'_>,
        log: &Logger,
        token: &crate::engine::CancellationToken,
        interrupts: &mut InterruptInstaller<'_>,
    ) -> Result<Self> {
        let mut startup = Self::resolve(runtime, log)?;
        ensure_recovery_clear(&startup.root)?;
        startup.ensure_overlay_recovery_clear()?;
        let platform = Platform::detect();
        let preview = if runtime.execution.dry_run {
            " · dry run"
        } else {
            ""
        };
        emit_startup_context(
            log,
            &format!(
                "{}{preview} · {}",
                log.command_title(),
                platform.description()
            ),
            runtime.suppress_startup_header(),
        );
        interrupts.install();
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        if super::reexec::should_check_self_update(runtime) {
            super::reexec::prepare_self_update(
                runtime,
                &startup.root,
                None,
                startup.run_lock.as_ref(),
                log,
                token,
            )?;
        }
        if token.is_cancelled() {
            return Err(super::error::CommandInterrupted.into());
        }
        startup.protect_overlay(runtime, log)?;
        startup.ensure_overlay_recovery_clear()?;
        Ok(startup)
    }

    fn ensure_overlay_recovery_clear(&self) -> Result<()> {
        if let Some((overlay, _)) = &self.overlay {
            ensure_recovery_clear(overlay)?;
        }
        Ok(())
    }

    pub(super) fn report_checkout_recovery(&self, log: &Logger) -> Result<bool> {
        use crate::domains::repository::update::pending_recovery_marker;

        let mut pending = false;
        for root in std::iter::once(self.root.as_path())
            .chain(self.overlay.as_ref().map(|(path, _)| path.as_path()))
        {
            if let Some(marker) = pending_recovery_marker(root)? {
                log.warn(format!(
                    "Unverified repository merge in {}. Inspect Git status and diffs before clearing the recovery marker {}",
                    root.display(),
                    marker.display()
                ));
                pending = true;
            }
        }
        Ok(pending)
    }

    pub(super) fn checkout_snapshot(&self) -> Result<CheckoutSnapshot> {
        CheckoutSnapshot::capture(
            &self.root,
            self.overlay.as_ref().map(|(path, _)| path.as_path()),
        )
    }

    pub(super) fn protect_overlay(
        &mut self,
        runtime: &RuntimePolicy<'_>,
        log: &Logger,
    ) -> Result<()> {
        if let (Some(locks), Some((overlay, _))) = (&mut self.run_lock, &self.overlay) {
            locks.protect_overlay(
                overlay,
                runtime.env.as_ref(),
                Platform::detect(),
                &log.command_title(),
            )?;
        }
        Ok(())
    }
}

pub(super) fn acquire_run_lock(
    runtime: &RuntimePolicy<'_>,
    root: &Path,
    log: &Logger,
) -> Result<Option<crate::infra::run_lock::CommandLocks>> {
    if runtime.execution.elevated_child {
        return Ok(None);
    }

    let platform = Platform::detect();
    let home = crate::engine::context::home_directory(runtime.env.as_ref(), platform)?;
    if let Some(marker) = runtime
        .env
        .var_os(super::reexec::REEXEC_GUARD_VAR)
        .filter(|marker| !marker.is_empty())
    {
        return crate::infra::run_lock::CommandLocks::restart(
            root,
            &home,
            runtime.env.as_ref(),
            platform,
            &marker,
            &log.command_title(),
        )
        .map(Some);
    }
    crate::infra::run_lock::CommandLocks::acquire(
        root,
        &home,
        runtime.env.as_ref(),
        platform,
        &log.command_title(),
    )
    .map(Some)
}

/// Resolve the dotfiles root directory from CLI arguments or auto-detection.
///
/// # Errors
///
/// Returns an error if the root directory cannot be determined or doesn't exist.
pub(super) fn resolve_root(runtime: &RuntimePolicy<'_>) -> Result<PathBuf> {
    let cwd = std::env::current_dir().ok();
    resolve_root_from_dir(
        runtime.global.root.as_deref(),
        cwd.as_deref(),
        runtime.env.as_ref(),
    )
}

/// Resolve a repository root for standalone discovery commands.
pub(crate) fn resolve_root_path(explicit_root: Option<&Path>) -> Result<PathBuf> {
    let cwd = std::env::current_dir().ok();
    resolve_root_from_dir(explicit_root, cwd.as_deref(), &crate::infra::env::SystemEnv)
}

pub(super) fn resolve_root_from_dir(
    explicit_root: Option<&Path>,
    cwd: Option<&Path>,
    env: &dyn crate::infra::env::Env,
) -> Result<PathBuf> {
    if let Some(root) = explicit_root {
        return crate::infra::fs::canonicalize(root);
    }

    if let Some(root) = env.var_os("DOTFILES_ROOT") {
        return crate::infra::fs::canonicalize(Path::new(&root));
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = root_from_executable(&exe)?
    {
        return Ok(root);
    }

    if let Some(cwd) = cwd
        && cwd.join("conf").exists()
        && cwd.join("symlinks").exists()
    {
        return crate::infra::fs::canonicalize(cwd);
    }

    anyhow::bail!("cannot determine dotfiles root. Use --root or set DOTFILES_ROOT env var");
}

pub(super) fn root_from_executable(exe: &Path) -> Result<Option<PathBuf>> {
    let Some(parent) = exe.parent() else {
        return Ok(None);
    };
    // An installed bin/ can sit in a worktree nested inside another checkout.
    // Look for its own checkout before trying the deeper Cargo build layout.
    for candidate in [parent.join(".."), parent.join("../../..")] {
        if candidate.join("conf").try_exists()? && candidate.join("symlinks").try_exists()? {
            return crate::infra::fs::canonicalize(&candidate).map(Some);
        }
    }
    Ok(None)
}

pub(super) fn save_explicit_overlay(
    root: &Path,
    (path, source): (PathBuf, OverlaySource),
    log: &Logger,
) -> PathBuf {
    if source == OverlaySource::Argument
        && let Err(e) = overlay_resolution::persist(root, &path)
    {
        log.warn(format!("could not persist overlay path to git config: {e}"));
    }
    path
}

pub(super) fn resolve_profile(
    runtime: &RuntimePolicy<'_>,
    root: &Path,
    platform: Platform,
    overlay: Option<&Path>,
    log: &Logger,
    prompt: impl FnOnce() -> Result<String>,
) -> Result<(profiles::Profile, profiles::ProfileSource)> {
    // Run-log only: the startup header must be the first console line.
    log.run_event(LogEvent::Stage, "resolving profile");
    let (restart_profile, prompted_before_restart) =
        if runtime.self_update_child && !runtime.execution.elevated_child {
            (
                runtime.env.var(super::reexec::SELF_UPDATE_PROFILE_VAR),
                runtime
                    .env
                    .is_set(super::reexec::SELF_UPDATE_PROFILE_PROMPTED_VAR),
            )
        } else {
            (None, false)
        };
    let (profile, mut source) = profiles::resolve_from_args(
        restart_profile
            .as_deref()
            .or(runtime.global.profile.as_deref()),
        root,
        platform,
        runtime.env.as_ref(),
        runtime.execution.non_interactive,
        prompt,
    )?;
    if prompted_before_restart && restart_profile.is_some() {
        source = profiles::ProfileSource::Prompt;
    }
    let context = startup_context_line(
        &log.command_title(),
        &profile.name,
        platform,
        runtime.execution.dry_run,
        overlay,
        &crate::engine::context::home_directory(runtime.env.as_ref(), platform)?,
    );
    log.record(crate::infra::logging::records::Record::RunContext {
        profile: profile.name.clone(),
        platform: platform.description().into(),
        dry_run: runtime.execution.dry_run,
    });
    emit_startup_context(log, &context, runtime.suppress_startup_header());
    Ok((profile, source))
}

/// Emit startup context once across self-update restarts.
pub(super) fn emit_startup_context(
    log: &dyn crate::infra::logging::Output,
    context: &str,
    suppress_console_header: bool,
) {
    if suppress_console_header {
        log.run_event(LogEvent::Startup, context);
    } else {
        log.startup(context);
    }
}

/// Build the single startup header line.
///
/// Sections are joined with ` · `; the overlay path, when one is active, is
/// the optional final section.
pub(super) fn startup_context_line(
    command_title: &str,
    profile_name: &str,
    platform: Platform,
    dry_run: bool,
    overlay: Option<&Path>,
    home: &Path,
) -> String {
    let mut platform_label = platform.description().to_string();
    if platform.is_wsl() {
        platform_label.push_str(" \u{00b7} WSL");
    }
    let dry_run = if dry_run { " \u{00b7} dry run" } else { "" };
    let overlay = overlay.map_or_else(String::new, |path| {
        let display = crate::infra::logging::abbreviate_home(path, home);
        format!(" \u{00b7} overlay {display}")
    });
    format!(
        "{command_title}{dry_run} \u{00b7} {profile_name} profile \u{00b7} {platform_label}{overlay}"
    )
}

pub(super) fn load_config(
    root: &Path,
    profile: &profiles::Profile,
    platform: Platform,
    overlay: Option<&Path>,
    log: &Logger,
) -> Result<Config> {
    tracing::debug!("loading configuration");
    let config = Config::load(root, profile, platform, overlay)?;
    emit_config_summary(log, &config);

    let warnings = config.validate(platform);
    crate::app::validation::display_diagnostics(&warnings, log);

    Ok(config)
}

/// Emit the verbose-only configuration header and its non-empty section counts.
pub(super) fn emit_config_summary(log: &dyn crate::infra::logging::Output, config: &Config) {
    log.context("Loaded configuration");
    for section in config
        .section_counts()
        .iter()
        .filter(|section| section.count > 0)
    {
        log.context(format!("  {} {}", section.count, section.label()));
    }
}
