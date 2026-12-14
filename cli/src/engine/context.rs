use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context as _, Result};

use crate::infra::env::Env;
use crate::infra::exec::Executor;
use crate::infra::github::{HttpClient, UreqClient};
use crate::infra::logging::Log;
use crate::infra::platform::Platform;

use super::access::{AccessGuard, ConcurrencyScope};
use super::{AccessClaim, CancellationToken};
use crate::infra::logging::OutputExt as _;

#[derive(Debug, Clone, PartialEq, Eq)]
struct RepoPaths {
    root: PathBuf,
    symlinks_dir: PathBuf,
    hooks_dir: PathBuf,
}

impl RepoPaths {
    fn new(root: PathBuf) -> Self {
        Self {
            symlinks_dir: root.join("symlinks"),
            hooks_dir: root.join("hooks"),
            root,
        }
    }
}

#[derive(Clone)]
enum HttpSlot {
    Lazy(Arc<OnceLock<Arc<dyn HttpClient>>>),
    #[cfg(test)]
    Injected(Arc<dyn HttpClient>),
}

impl HttpSlot {
    fn lazy() -> Self {
        Self::Lazy(Arc::new(OnceLock::new()))
    }

    fn get(&self) -> &Arc<dyn HttpClient> {
        match self {
            Self::Lazy(cell) => {
                cell.get_or_init(|| Arc::new(UreqClient::new(Duration::from_secs(60))))
            }
            #[cfg(test)]
            Self::Injected(client) => client,
        }
    }
}

#[derive(Clone)]
struct SharedRuntime {
    paths: RepoPaths,
    /// Optional path to a private overlay repository.
    ///
    /// Path state fixed at construction time, resolved by the application layer
    /// from CLI arguments, environment, or persisted git config.
    overlay: Option<PathBuf>,
    home: PathBuf,
    platform: Platform,
    executor: Arc<dyn Executor>,
    /// Read-only access to the process environment.
    ///
    /// Injected rather than read inline so that resources depending on
    /// environment variables (`PATH`, `SHELL`, `DOTFILES_WRAPPER`) can be
    /// tested deterministically without `unsafe` process-global mutation.
    env: Arc<dyn Env>,
    http: HttpSlot,
}

impl SharedRuntime {
    fn new(
        root: PathBuf,
        overlay: Option<PathBuf>,
        home: PathBuf,
        platform: Platform,
        executor: Arc<dyn Executor>,
        env: Arc<dyn Env>,
    ) -> Self {
        Self {
            paths: RepoPaths::new(root),
            overlay,
            home,
            platform,
            executor,
            env,
            http: HttpSlot::lazy(),
        }
    }
}

/// Boolean flags for context construction.
///
/// Passed to [`Context::new`] to avoid positional `bool` confusion.
#[derive(Debug, Clone, Copy, Default)]
pub struct ContextOpts {
    /// Whether to perform a dry run (preview changes without applying).
    pub dry_run: bool,
    /// Whether to process resources in parallel.
    pub parallel: bool,
    /// Whether the process is running inside a CI environment.
    ///
    /// When `None` (the default), [`Context::new`] reads the `CI` environment
    /// variable through the injected [`Env`].  Tests can set this explicitly
    /// to pin the value regardless of the environment handle.
    pub is_ci: Option<bool>,
}

/// Resolved execution decisions, shared unchanged by startup and task execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExecutionPolicy {
    pub dry_run: bool,
    pub parallel: bool,
    pub is_ci: bool,
    pub require_complete: bool,
    pub non_interactive: bool,
}

impl ExecutionPolicy {
    const fn from_options(opts: ContextOpts, is_ci: bool) -> Self {
        Self {
            dry_run: opts.dry_run,
            parallel: opts.parallel,
            is_ci,
            require_complete: is_ci,
            non_interactive: is_ci,
        }
    }
}

/// Shared context for task execution.
#[derive(Clone)]
pub struct Context {
    shared: Arc<SharedRuntime>,
    log: Arc<dyn Log>,
    policy: ExecutionPolicy,
    /// Cooperative cancellation and scoped exclusive access ownership.
    concurrency: ConcurrencyScope,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("paths", &self.shared.paths)
            .field("overlay", &self.shared.overlay)
            .field("platform", &self.shared.platform)
            .field("log", &"<dyn Log>")
            .field("home", &self.shared.home)
            .field("executor", &"<dyn Executor>")
            .field("http", &"<dyn HttpClient>")
            .field("execution_policy", &self.policy)
            .field("env", &"<dyn Env>")
            .field("concurrency", &self.concurrency)
            .finish()
    }
}

impl Context {
    pub(crate) fn scoped_access(&self, claims: Vec<AccessClaim>) -> Result<(Self, AccessGuard)> {
        let (concurrency, guard) = self.concurrency.enter_access(claims)?;
        let scoped = self.clone_with(|ctx| ctx.concurrency = concurrency);
        Ok((scoped, guard))
    }

    pub(crate) fn validate_access(&self, claims: &[AccessClaim]) -> Result<()> {
        self.concurrency.validate_access(claims)
    }

    pub(crate) fn try_access(&self, claims: &[AccessClaim]) -> Result<Option<AccessGuard>> {
        self.concurrency.try_access(claims)
    }

    pub(crate) fn wait_for_access(&self) -> Result<()> {
        self.concurrency.wait_for_access()
    }

    fn clone_with(&self, update: impl FnOnce(&mut Self)) -> Self {
        let mut cloned = self.clone();
        update(&mut cloned);
        cloned
    }

    fn from_parts(
        shared: SharedRuntime,
        log: Arc<dyn Log>,
        policy: ExecutionPolicy,
        cancelled: CancellationToken,
    ) -> Self {
        Self {
            shared: Arc::new(shared),
            log,
            policy,
            concurrency: ConcurrencyScope::new(cancelled),
        }
    }

    /// Creates a new context for task execution.
    ///
    /// `env` supplies the process environment; production callers pass
    /// `crate::infra::env::system` while tests pass a
    /// [`MapEnv`](crate::infra::env::MapEnv) handle.
    ///
    /// # Errors
    ///
    /// Returns an error if the HOME (or USERPROFILE on Windows) environment variable
    /// is not set.
    pub fn new(
        root: PathBuf,
        overlay: Option<PathBuf>,
        platform: Platform,
        log: Arc<dyn Log>,
        executor: Arc<dyn Executor>,
        env: Arc<dyn Env>,
        opts: ContextOpts,
    ) -> Result<Self> {
        let is_ci = opts.is_ci.unwrap_or_else(|| env.var_os("CI").is_some());
        Self::new_with_policy(
            root,
            overlay,
            platform,
            log,
            executor,
            env,
            ExecutionPolicy::from_options(opts, is_ci),
            CancellationToken::new(),
        )
    }

    /// Build a context without reinterpreting the application's runtime policy.
    #[expect(
        clippy::too_many_arguments,
        reason = "constructs an execution context directly from resolved startup inputs"
    )]
    pub(crate) fn new_with_policy(
        root: PathBuf,
        overlay: Option<PathBuf>,
        platform: Platform,
        log: Arc<dyn Log>,
        executor: Arc<dyn Executor>,
        env: Arc<dyn Env>,
        policy: ExecutionPolicy,
        cancelled: CancellationToken,
    ) -> Result<Self> {
        let home = home_directory(env.as_ref(), platform)?;
        let shared = SharedRuntime::new(root, overlay, home, platform, executor, env);
        Ok(Self::from_parts(shared, log, policy, cancelled))
    }

    /// Create a [`Context`] directly from its constituent parts.
    ///
    /// Intended for test helpers and unit-test scaffolding that supply
    /// fully-constructed components rather than deriving them from the
    /// environment.  Prefer [`Context::new`] in production code.
    ///
    /// The environment defaults to the real process environment; call
    /// [`Context::with_env`] to inject a test double.
    #[cfg(test)]
    pub(crate) fn from_raw(
        root: PathBuf,
        overlay: Option<PathBuf>,
        platform: Platform,
        log: Arc<dyn Log>,
        executor: Arc<dyn Executor>,
        home: PathBuf,
        opts: ContextOpts,
    ) -> Self {
        let shared = SharedRuntime::new(
            root,
            overlay,
            home,
            platform,
            executor,
            crate::infra::env::system(),
        );
        Self::from_parts(
            shared,
            log,
            ExecutionPolicy::from_options(opts, opts.is_ci.unwrap_or(false)),
            CancellationToken::new(),
        )
    }

    /// Return a copy of this context that reads environment variables from
    /// `env`.
    #[must_use]
    pub fn with_env(&self, env: Arc<dyn Env>) -> Self {
        self.clone_with(|ctx| Arc::make_mut(&mut ctx.shared).env = env)
    }

    /// Read-only access to the process environment.
    ///
    /// Task and resource code must go through this rather than `std::env` so
    /// that behaviour is injectable under test.
    #[must_use]
    pub fn env(&self) -> &Arc<dyn Env> {
        &self.shared.env
    }

    pub(crate) fn http(&self) -> &dyn HttpClient {
        &**self.shared.http.get()
    }

    #[cfg(test)]
    pub(crate) fn with_http(&self, http: Arc<dyn HttpClient>) -> Self {
        self.clone_with(|ctx| Arc::make_mut(&mut ctx.shared).http = HttpSlot::Injected(http))
    }

    /// Path to the optional overlay repository, if one is configured.
    #[must_use]
    pub fn overlay(&self) -> Option<&Path> {
        self.shared.overlay.as_deref()
    }

    /// Root directory of the dotfiles repository.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.shared.paths.root
    }

    /// Symlink source directory inside the repository.
    #[must_use]
    pub(crate) fn symlinks_dir(&self) -> &Path {
        &self.shared.paths.symlinks_dir
    }

    /// Git hook source directory inside the repository.
    #[must_use]
    pub(crate) fn hooks_dir(&self) -> &Path {
        &self.shared.paths.hooks_dir
    }

    /// Detected platform information.
    #[must_use]
    pub fn platform(&self) -> Platform {
        self.shared.platform
    }

    /// Logger used for output and task recording.
    #[must_use]
    pub fn log(&self) -> &dyn Log {
        &*self.log
    }

    /// Whether mutations are being previewed rather than applied.
    #[must_use]
    pub const fn dry_run(&self) -> bool {
        self.policy.dry_run
    }

    /// User home directory.
    #[must_use]
    pub fn home(&self) -> &Path {
        self.shared.home.as_path()
    }

    /// Command executor.
    #[must_use]
    pub fn executor(&self) -> &dyn Executor {
        &*self.shared.executor
    }

    /// Clone the shared command executor for resource construction.
    #[must_use]
    pub fn executor_arc(&self) -> Arc<dyn Executor> {
        Arc::clone(&self.shared.executor)
    }

    /// Return whether the process is running in CI.
    #[must_use]
    pub(crate) const fn is_ci(&self) -> bool {
        self.policy.is_ci
    }

    /// Return whether `program` is available on PATH.
    #[must_use]
    pub(crate) fn which(&self, program: &str) -> bool {
        self.shared.executor.which(program)
    }

    /// Return whether the current process holds administrator/root privileges.
    ///
    /// Always `false` off Windows. Unix elevation is per-command through
    /// `sudo`, so tasks express their needs through `needs_elevation`.
    #[must_use]
    #[expect(
        clippy::unused_self,
        reason = "the Windows implementation inspects process state"
    )]
    #[cfg_attr(
        not(windows),
        expect(
            clippy::missing_const_for_fn,
            reason = "the Windows implementation inspects the process token"
        )
    )]
    pub(crate) fn is_elevated(&self) -> bool {
        crate::infra::elevation::is_elevated()
    }

    /// Return whether symlinks can be created without elevation.
    #[must_use]
    pub(crate) fn can_create_symlinks(&self) -> bool {
        if self.shared.platform.is_windows() {
            windows_can_create_symlinks(
                crate::infra::platform::developer_mode_enabled(),
                self.is_elevated(),
            )
        } else {
            true
        }
    }

    /// Whether task and resource parallelism is enabled.
    #[must_use]
    pub const fn parallel(&self) -> bool {
        self.policy.parallel
    }

    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "Windows UAC prompting policy")
    )]
    pub(crate) const fn execution_policy(&self) -> &ExecutionPolicy {
        &self.policy
    }

    /// Whether unmet work must make the command fail.
    #[must_use]
    pub const fn require_complete(&self) -> bool {
        self.policy.require_complete
    }

    /// Whether interactive prompts are disabled.
    #[must_use]
    pub const fn non_interactive(&self) -> bool {
        self.policy.non_interactive
    }

    /// Clone the cooperative cancellation token.
    #[must_use]
    pub fn cancellation_token(&self) -> CancellationToken {
        self.concurrency.cancellation_token()
    }

    /// Create a copy of this context with a different logger.
    ///
    /// Shared dependencies and immutable paths are cloned by reference (via
    /// `Arc`). This is used by the parallel scheduler to give each task its own
    /// buffered logger while sharing the rest of the context.
    #[must_use]
    pub fn with_log(&self, log: Arc<dyn Log>) -> Self {
        self.clone_with(|ctx| ctx.log = log)
    }

    /// Create a copy of this context with dry-run mode set.
    #[must_use]
    pub fn with_dry_run(&self, dry_run: bool) -> Self {
        self.clone_with(|ctx| ctx.policy.dry_run = dry_run)
    }

    /// Create a copy of this context with parallel mode set.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_parallel(&self, parallel: bool) -> Self {
        self.clone_with(|ctx| ctx.policy.parallel = parallel)
    }

    /// Create a copy of this context with strict completion policy set.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_require_complete(&self, require_complete: bool) -> Self {
        self.clone_with(|ctx| ctx.policy.require_complete = require_complete)
    }

    /// Create a copy of this context with prompt policy set.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_non_interactive(&self, non_interactive: bool) -> Self {
        self.clone_with(|ctx| ctx.policy.non_interactive = non_interactive)
    }

    /// Create a copy of this context with a different home directory.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_home(&self, home: PathBuf) -> Self {
        self.clone_with(|ctx| Arc::make_mut(&mut ctx.shared).home = home)
    }

    /// Create a copy of this context with the CI flag overridden.
    ///
    /// Used in tests to validate CI-gated task behaviour without mutating
    /// process-global environment variables.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_ci(&self, is_ci: bool) -> Self {
        self.clone_with(|ctx| ctx.policy.is_ci = is_ci)
    }

    /// Create a copy of this context with the given cancellation token.
    ///
    /// Used in tests to wire a controllable token into the execution context.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_cancellation(&self, cancelled: CancellationToken) -> Self {
        self.clone_with(|ctx| ctx.concurrency = ctx.concurrency.with_cancellation(cancelled))
    }

    /// Returns `true` if the process has been asked to shut down.
    ///
    /// Convenience wrapper around `self.concurrency.is_cancelled()`.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.concurrency.is_cancelled()
    }

    /// Log a debug message, evaluating the format string lazily.
    ///
    /// The closure `f` is only evaluated when debug logging is active for the
    /// current thread, avoiding needless string allocations on true no-op
    /// paths while still keeping hot-path call sites clean.
    ///
    /// # Note on `tracing::enabled!`
    ///
    /// A previous implementation guarded this method with
    /// `tracing::enabled!(Level::DEBUG)` to skip the allocation when the
    /// debug level was disabled.  That check goes through the tracing
    /// per-layer `FilterState` machinery and leaves stale filter-pass bits
    /// on the calling thread.  Those bits interfere with the subsequent
    /// `tracing::info!(target: "dotfiles::task_result", …)` call in
    /// `flush_and_complete`, causing task statuses to be silently dropped
    /// from the console for any task that called `debug_fmt` during its
    /// `run()`.  The guard has therefore been removed.
    #[inline]
    pub fn debug_fmt(&self, f: impl FnOnce() -> String) {
        if self.log().debug_enabled() {
            self.log().debug(f());
        }
    }

    /// Log a trace message, evaluating the format string lazily.
    ///
    /// Trace messages reach the run log only, never the console, even under
    /// `--verbose`. Use this for internal plumbing detail (batching, parallel
    /// fan-out) that helps when reading a run log but is noise on screen.
    ///
    /// The same `tracing::enabled!` caveat documented on [`Self::debug_fmt`]
    /// applies here: do not add a level guard.
    #[inline]
    pub fn trace_fmt(&self, f: impl FnOnce() -> String) {
        if self.log().debug_enabled() {
            self.log().trace(f());
        }
    }
}

#[cfg(test)]
#[path = "tests/context.rs"]
mod tests;

pub(crate) const fn windows_can_create_symlinks(dev_mode: bool, elevated: bool) -> bool {
    dev_mode || elevated
}

pub(crate) fn home_directory(env: &dyn Env, platform: Platform) -> Result<PathBuf> {
    let home = if platform.is_windows() {
        env.var_os("USERPROFILE")
            .or_else(|| env.var_os("HOME"))
            .context("neither USERPROFILE nor HOME environment variable is set")?
    } else {
        env.var_os("HOME")
            .context("HOME environment variable is not set")?
    };
    Ok(home.into())
}
