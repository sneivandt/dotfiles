// Shared helpers for integration tests.
//
// Provides a temporary-directory-backed test repository and a fluent builder
// so each integration test can set up an isolated environment without
// repeating filesystem boilerplate.
//
// Used by the consolidated `integration` binary and `docs_contracts`.

use dotfiles_cli::testing as test_api;
use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use test_api::config::Config;
use test_api::config::ConfigStore;
use test_api::config::profiles;
use test_api::exec::{CommandSpec, ExecError, ExecResult, Executor};
use test_api::logging::{Logger, isolated_logger};
use test_api::platform::Platform;
use test_api::tasks::{Context, ContextOpts, RegisteredTask, TaskId, TaskStats};

/// For assertions about diagnostics that may appear on either stream.
pub(crate) fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Check a fixture command's exit status and retain both streams for diagnostics.
pub(crate) fn checked_output(command: &mut Command, success: bool) -> String {
    let result = command.output().expect("run fixture command");
    let text = combined_output(&result);
    assert_eq!(result.status.success(), success, "{text}");
    text
}

/// Keep one isolated home across multiple invocations of the real CLI.
pub(crate) struct LifecycleCli<'a> {
    repo: &'a Path,
    pub(crate) home: tempfile::TempDir,
}

impl<'a> LifecycleCli<'a> {
    pub(crate) fn new(repo: &'a Path) -> Self {
        Self {
            repo,
            home: tempfile::tempdir().expect("create fixture home"),
        }
    }

    pub(crate) fn command(&self, overlay: Option<&Path>, verb: &str, selector: &str) -> Command {
        cli_command(self.repo, self.home.path(), overlay, verb, selector)
    }

    pub(crate) fn run(
        &self,
        overlay: Option<&Path>,
        verb: &str,
        selector: &str,
        success: bool,
    ) -> String {
        checked_output(&mut self.command(overlay, verb, selector), success)
    }
}

/// Enumerate retained logs, excluding lease and directory-coordination files.
pub(crate) fn retained_logs(dir: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .expect("read fixture logs")
        .map(|entry| entry.expect("read fixture log entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
        .collect()
}

/// Build a CLI command with writable state confined to the fixture.
///
/// Callers retain control of presentation, scheduling, and failure-policy flags.
/// An empty selector omits `--only`; `log` has no repository-selection options.
pub(crate) fn cli_command(
    repo: &Path,
    home: &Path,
    overlay: Option<&Path>,
    verb: &str,
    selector: &str,
) -> Command {
    isolated_cli_command(repo, home, overlay, verb, selector, false)
}

pub(crate) fn isolated_cli_command(
    repo: &Path,
    home: &Path,
    overlay: Option<&Path>,
    verb: &str,
    selector: &str,
    sync_repositories: bool,
) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dotfiles"));
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("DOTFILES_") || name.starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
        .arg(verb)
        .current_dir(repo)
        .stdin(Stdio::null())
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("APPDATA", home.join("AppData").join("Roaming"))
        .env("LOCALAPPDATA", home.join("AppData").join("Local"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("DOTFILES_LOG_DIR", home.join("logs"))
        .env("DOTFILES_SKIP_SELF_UPDATE", "1")
        .env_remove("CI");
    if verb != "log" {
        // Fixtures may live below a real checkout; prevent Git discovery from
        // falling through to that checkout's profile, hooks, or run lock.
        initialize_git_repo(repo);
        command.args(["--profile", "base", "--root"]).arg(repo);
        if !matches!(verb, "list" | "graph" | "why") {
            command.arg("--non-interactive");
        }
        if !selector.is_empty() {
            command.args(["--only", selector]);
        }
        if let Some(overlay) = overlay {
            command.arg("--overlay").arg(overlay);
        }
    }
    if verb == "up" && !sync_repositories {
        command.arg("--no-git-sync");
    }
    command
}

pub(crate) fn initialize_git_repo(root: &Path) {
    git2::Repository::init(root)
        .expect("initialize fixture repository")
        .config()
        .expect("repository config")
        .set_str("core.hooksPath", ".git/hooks")
        .expect("override inherited hook path");
}

/// Account for every resource in a batch that expects no skips or unmet work.
#[track_caller]
pub(crate) fn assert_counts(stats: &TaskStats, changed: u32, current: u32, failed: u32) {
    assert_eq!(stats.changed_count(), changed, "changed resources");
    assert_eq!(
        stats.already_ok_count(),
        current,
        "already-correct resources"
    );
    assert_eq!(stats.skipped_count(), 0, "unexpected skipped resources");
    assert_eq!(stats.unmet_count(), 0, "unexpected unmet resources");
    assert_eq!(stats.failed_count(), failed, "failed resources");
}

/// Assert the structural invariants shared by every static task catalog.
pub(crate) fn assert_task_catalog_contract(catalog: &str, tasks: &[RegisteredTask]) {
    assert!(
        !tasks.is_empty(),
        "{catalog} task catalog must not be empty"
    );
    let mut names = HashSet::new();
    let mut selectors = HashSet::new();
    let mut ids = HashSet::new();

    for task in tasks {
        assert!(
            !task.name().is_empty(),
            "{catalog} task has an empty display name"
        );
        assert!(
            names.insert(task.name()),
            "{catalog} task catalog contains duplicate display name '{}'",
            task.name()
        );
        let selector = task.selector();
        assert!(
            !selector.is_empty(),
            "{catalog} task '{}' has an empty selector",
            task.name()
        );
        assert!(
            selectors.insert(selector),
            "{catalog} task catalog contains duplicate selector '{selector}'",
        );
        assert!(
            ids.insert(task.task_id()),
            "{catalog} task catalog contains a duplicate TaskId for '{}'",
            task.name()
        );
    }

    let present: HashSet<TaskId> = tasks.iter().map(RegisteredTask::task_id).collect();
    for task in tasks {
        for dependency in task
            .dependencies()
            .iter()
            .chain(task.ordering_dependencies())
        {
            assert!(
                present.contains(dependency),
                "{catalog} task '{}' depends on a task outside its catalog",
                task.name()
            );
        }
    }

    let task_refs: Vec<&RegisteredTask> = tasks.iter().collect();
    assert_eq!(
        test_api::engine::graph::validate(&task_refs),
        Ok(()),
        "{catalog} task catalog must form a valid DAG"
    );
}

/// Write the minimal set of TOML config files required by the dotfiles engine
/// into `root`.
///
/// Creates:
/// - `conf/symlinks.toml`           — empty symlink list
/// - `conf/packages.toml`           — empty package list
/// - `conf/chmod.toml`              — empty chmod list
/// - `conf/systemd-units.toml`
/// - `conf/vscode-extensions.toml`
/// - `conf/git-config.toml`
/// - `conf/agent-settings.toml`
/// - `conf/shell.toml`
/// - `conf/registry.toml`
/// - `symlinks/`                    — directory expected by validation tasks
/// - `hooks/`                       — directory expected by validation tasks
pub(crate) fn setup_minimal_repo(root: &Path) {
    let conf = root.join("conf");
    std::fs::create_dir_all(&conf).expect("create conf dir");
    std::fs::create_dir_all(root.join("symlinks")).expect("create symlinks dir");
    std::fs::create_dir_all(root.join("hooks")).expect("create hooks dir");

    for file in &[
        "symlinks.toml",
        "packages.toml",
        "chmod.toml",
        "systemd-units.toml",
        "vscode-extensions.toml",
        "git-config.toml",
        "agent-settings.toml",
        "shell.toml",
        "registry.toml",
        "system-files.toml",
    ] {
        std::fs::write(conf.join(file), "").expect("write config file");
    }
}

/// An isolated test repository backed by a [`tempfile::TempDir`].
///
/// The directory is automatically deleted when dropped (via the underlying
/// [`tempfile::TempDir`]).
pub(crate) struct IntegrationTestContext {
    /// Temporary directory containing the test dotfiles repository.
    pub root: tempfile::TempDir,
}

impl IntegrationTestContext {
    /// Create a new context with a minimal but valid repository structure.
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().expect("create temp dir");
        setup_minimal_repo(root.path());
        Self { root }
    }

    /// Path to the repository root.
    pub(crate) fn root_path(&self) -> &Path {
        self.root.path()
    }

    /// Load configuration for the given profile using the current platform.
    pub(crate) fn load_config(&self, profile_name: &str) -> Config {
        self.load_config_for_platform(profile_name, Platform::detect())
    }

    /// Load configuration for the given profile using the provided platform.
    ///
    /// Use this variant in tests that need to control platform-specific behaviour
    /// (e.g. registry loading on Windows, AUR warnings on non-Arch Linux) without
    /// depending on the host OS the test suite runs on.
    pub(crate) fn load_config_for_platform(
        &self,
        profile_name: &str,
        platform: Platform,
    ) -> Config {
        let profile = profiles::resolve(profile_name, platform).expect("resolve profile");
        Config::load(self.root.path(), &profile, platform, None).expect("load config")
    }
}

/// Fluent builder for [`IntegrationTestContext`].
///
/// Allows individual tests to customise the repository before the context
/// is finalised without modifying the shared setup.
pub(crate) struct TestContextBuilder {
    ctx: IntegrationTestContext,
}

impl TestContextBuilder {
    /// Begin building a new context backed by a minimal repository.
    pub(crate) fn new() -> Self {
        Self {
            ctx: IntegrationTestContext::new(),
        }
    }

    /// Write `content` to `conf/<filename>` in the test repository,
    /// overwriting any file written by [`setup_minimal_repo`].
    pub(crate) fn with_config_file(self, filename: &str, content: &str) -> Self {
        let path = self.ctx.root.path().join("conf").join(filename);
        std::fs::write(path, content).expect("write config file");
        self
    }

    /// Create a source file inside the `symlinks/` directory so that
    /// symlink validation does not complain about missing sources.
    pub(crate) fn with_symlink_source(self, source: &str) -> Self {
        self.with_symlink_source_content(source, "")
    }

    /// Create a source file with specific content inside the `symlinks/` directory.
    pub(crate) fn with_symlink_source_content(self, source: &str, content: &str) -> Self {
        let path = self.ctx.root.path().join("symlinks").join(source);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create symlink source parent");
        }
        std::fs::write(&path, content).expect("write symlink source file");
        self
    }

    /// Create a hook file (no extension) inside the `hooks/` directory.
    pub(crate) fn with_hook_source(self, name: &str, content: &str) -> Self {
        let path = self.ctx.root.path().join("hooks").join(name);
        std::fs::write(path, content).expect("write hook source file");
        self
    }

    /// Initialize a repository with its `.git/hooks/` directory.
    pub(crate) fn with_git_hooks_dir(self) -> Self {
        initialize_git_repo(self.ctx.root.path());
        self
    }

    /// Finish building and return the configured context.
    pub(crate) fn build(self) -> IntegrationTestContext {
        self.ctx
    }
}

/// Stub executor for integration tests that don't invoke system commands.
///
/// Returns `false` for `which()` and panics if any command is actually run.
#[derive(Debug)]
pub(crate) struct StubExecutor;

#[expect(clippy::panic, reason = "panicking allowed at this trust boundary")]
impl Executor for StubExecutor {
    fn execute(&self, spec: CommandSpec) -> Result<ExecResult, ExecError> {
        panic!(
            "unexpected executor call in integration test: {} {:?} in {:?}",
            spec.program().to_string_lossy(),
            spec.arguments(),
            spec.working_dir()
        )
    }

    fn which(&self, _: &str) -> bool {
        false
    }

    fn which_path(&self, program: &str) -> anyhow::Result<std::path::PathBuf> {
        anyhow::bail!("{program} not found on PATH")
    }
}

/// A task execution context backed by a temporary home directory.
///
/// Returned by [`IntegrationTestContext::make_context`] to bundle the
/// task [`Context`] with ownership of the temporary home directory.
pub(crate) struct ExecutionContext {
    /// Task execution context.
    pub ctx: Context,
    /// Shared configuration store for building tasks bound to config slices.
    pub store: ConfigStore,
    /// Logger for inspecting task outcomes.
    pub log: Arc<Logger>,
    /// Temporary home directory — dropped when this struct is dropped.
    _home: tempfile::TempDir,
}

impl ExecutionContext {
    /// Return a copy of this context with dry-run mode enabled.
    ///
    /// Uses struct update syntax so the `_home` `TempDir` (held only for its
    /// drop semantics) is moved without requiring direct field access.
    #[must_use]
    pub(crate) fn into_dry_run(self) -> Self {
        let ctx = self.ctx.with_dry_run(true);
        Self { ctx, ..self }
    }
}

impl IntegrationTestContext {
    /// Create a task execution [`Context`] for the given profile.
    ///
    /// Sets up a temporary home directory and a [`StubExecutor`] so that
    /// filesystem-only tasks (symlinks, hooks, chmod) can execute without
    /// invoking external commands.
    pub(crate) fn make_context(&self, profile: &str) -> ExecutionContext {
        self.make_context_with_executor(
            profile,
            Platform::detect(),
            ContextOpts {
                dry_run: false,
                parallel: false,
                is_ci: Some(false),
            },
            Arc::new(StubExecutor),
        )
    }

    /// Create a context with an injected executor, retaining its temporary home.
    pub(crate) fn make_context_with_executor(
        &self,
        profile: &str,
        platform: Platform,
        opts: ContextOpts,
        executor: Arc<dyn Executor>,
    ) -> ExecutionContext {
        let config = self.load_config_for_platform(profile, platform);
        let home = tempfile::tempdir().expect("create home dir");
        let log = Arc::new(isolated_logger("test", &home.path().join("logs")));
        let root = config.root.clone();
        let overlay = config.overlay.clone();
        let store = ConfigStore::from_config(config);
        let env = test_api::env::MapEnv::new()
            .with("HOME", home.path())
            .with("USERPROFILE", home.path())
            .with("XDG_CONFIG_HOME", home.path().join(".config"))
            .with("XDG_STATE_HOME", home.path().join("state"))
            .with("XDG_CACHE_HOME", home.path().join("cache"))
            .into_handle();
        let ctx = Context::new(root, overlay, platform, log.clone(), executor, env, opts)
            .expect("isolated task context");
        ExecutionContext {
            ctx,
            store,
            log,
            _home: home,
        }
    }

    /// Create a dry-run task execution [`Context`] for the given profile.
    pub(crate) fn make_dry_run_context(&self, profile: &str) -> ExecutionContext {
        self.make_context(profile).into_dry_run()
    }
}

/// Run the `up` command in dry-run mode against a fresh minimal repository.
///
/// Builds an isolated Git repository so the profile and repository-scoped run
/// state stay inside the fixture, then invokes the CLI offline with explicit
/// fixture-safe `only` selectors and the given `skip`/`parallel` options. The repository
/// lives only for the duration of the call.
///
/// Returns the command result so callers can assert success or inspect errors.
pub(crate) fn run_update_dry_run(
    skip: &[&str],
    only: &[&str],
    parallel: bool,
) -> anyhow::Result<()> {
    assert!(!only.is_empty(), "select fixture-safe tasks explicitly");
    let repo = TestContextBuilder::new().with_git_hooks_dir().build();
    let home = tempfile::tempdir().expect("create home");
    let mut command = cli_command(repo.root_path(), home.path(), None, "up", &only.join(","));
    command.arg("--dry-run");
    if !parallel {
        command.arg("--no-parallel");
    }
    if !skip.is_empty() {
        command.args(["--skip", &skip.join(",")]);
    }
    let output = command.output().expect("run isolated update");
    anyhow::ensure!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
