//! Command option structs and value enums shared across CLI subcommands.

use clap::{Args, ValueEnum};

/// Internal arguments for the scoped system-file installer.
#[derive(Args, Debug)]
pub(crate) struct SystemFileHelperOpts {
    /// Verified destination entry.
    #[arg(long)]
    pub target: std::path::PathBuf,
    /// Fragment path read by the unelevated caller.
    #[arg(long)]
    pub fragment: std::path::PathBuf,
    /// SHA-256 fingerprint of the caller's fragment snapshot.
    #[arg(long)]
    pub fragment_hash: String,
    /// Configured merge strategy.
    #[arg(long)]
    pub merge: String,
    /// Private directory created beside the destination.
    #[arg(long)]
    pub stage: std::path::PathBuf,
}

/// Repository and profile options used by configuration-aware commands.
#[derive(Args, Debug, Clone, Default)]
pub(crate) struct RepositoryOpts {
    /// Select a configuration profile
    #[arg(
        short,
        long,
        value_name = "PROFILE",
        add = clap_complete::ArgValueCandidates::new(crate::app::completion::profile_candidates)
    )]
    pub profile: Option<String>,

    /// Read configuration from this repository
    #[arg(long, value_name = "PATH")]
    pub root: Option<std::path::PathBuf>,

    /// Merge configuration from this overlay
    #[arg(long, value_name = "PATH")]
    pub overlay: Option<std::path::PathBuf>,
}

/// Execution output protocol. JSON Lines supports streamed and restarted runs.
#[derive(Debug, Clone, Copy, Default, ValueEnum, PartialEq, Eq)]
pub(crate) enum ExecutionFormat {
    /// Human-readable task output.
    #[default]
    Human,
    /// Versioned run and task records, one JSON object per line.
    Jsonl,
}

/// Options shared by commands that execute a task graph.
#[derive(Args, Debug, Clone)]
pub(crate) struct ExecutionOpts {
    /// Show additional task diagnostics
    #[arg(short, long, conflicts_with = "quiet")]
    pub verbose: bool,

    /// Show only warnings and failures
    #[arg(short = 'q', long, conflicts_with = "format")]
    pub quiet: bool,

    /// Choose human or jsonl output
    #[arg(
        long,
        value_enum,
        default_value_t,
        hide_possible_values = true,
        conflicts_with = "quiet"
    )]
    pub format: ExecutionFormat,

    /// Run selected tasks sequentially
    #[arg(long = "serial", alias = "no-parallel", action = clap::ArgAction::SetFalse)]
    pub parallel: bool,

    /// Fail if applicable tasks are skipped
    #[arg(long = "fail-on-skip")]
    pub require_complete: bool,

    /// Disable prompts and fail if input is needed
    #[arg(long)]
    pub non_interactive: bool,

    /// Use text labels for task status
    #[arg(long)]
    pub no_symbols: bool,
}

/// Options for the `up` command.
#[derive(Args, Debug, Clone)]
pub(crate) struct UpCommandOpts {
    /// Repository and profile selection.
    #[command(flatten, next_help_heading = "Repository")]
    pub repository: RepositoryOpts,

    /// Task execution policy.
    #[command(flatten, next_help_heading = "Execution and output")]
    pub execution: ExecutionOpts,

    /// Task selection.
    #[command(flatten, next_help_heading = "Task selection")]
    pub tasks: UpOpts,

    /// Preview changes without applying them
    #[arg(short = 'n', long, help_heading = "Changes and safety")]
    pub dry_run: bool,

    /// Skip Git sync for the checkout and overlay
    #[arg(
        long = "no-git-sync",
        alias = "no-repo-update",
        help_heading = "Changes and safety"
    )]
    pub no_repo_update: bool,

    /// Skip CLI update provenance verification
    #[arg(long, help_heading = "Changes and safety")]
    pub skip_attestation: bool,

    /// Internal marker for a child process that performs elevated tasks.
    #[arg(long = "elevated-child", hide = true)]
    pub elevated_child: bool,
}

/// Options for the `check` command.
#[derive(Args, Debug, Clone)]
#[command(group(clap::ArgGroup::new("CheckOpts").args(["skip", "only"]).multiple(true)))]
pub(crate) struct CheckCommandOpts {
    /// Repository and profile selection.
    #[command(flatten, next_help_heading = "Repository")]
    pub repository: RepositoryOpts,

    /// Task execution policy.
    #[command(flatten, next_help_heading = "Execution and output")]
    pub execution: ExecutionOpts,

    /// Check selection.
    #[command(flatten, next_help_heading = "Task selection")]
    pub tasks: CheckOpts,
}

/// Options for the `rm` command.
#[derive(Args, Debug, Clone)]
#[command(group(clap::ArgGroup::new("CheckOpts").args(["skip", "only"]).multiple(true)))]
pub(crate) struct RmCommandOpts {
    /// Repository and profile selection.
    #[command(flatten, next_help_heading = "Repository")]
    pub repository: RepositoryOpts,

    /// Task execution policy.
    #[command(flatten, next_help_heading = "Execution and output")]
    pub execution: ExecutionOpts,

    /// Task selection.
    #[command(flatten, next_help_heading = "Task selection")]
    pub tasks: RmOpts,

    /// Preview changes without applying them
    #[arg(short = 'n', long, help_heading = "Changes and safety")]
    pub dry_run: bool,

    /// Skip CLI update provenance verification
    #[arg(long, help_heading = "Changes and safety")]
    pub skip_attestation: bool,

    /// Internal marker for a child process that performs elevated tasks.
    #[arg(long = "elevated-child", hide = true)]
    pub elevated_child: bool,
}

/// Output format for tabular listing commands.
#[derive(Debug, Clone, Copy, Default, ValueEnum, PartialEq, Eq)]
pub(crate) enum DiscoveryFormat {
    /// Aligned columns with headings.
    #[default]
    Table,
    /// Tab-separated rows without headings.
    #[value(alias = "plain")]
    Tsv,
    /// A JSON array of objects.
    Json,
}

/// Command whose task dependency graph is shown by `graph`.
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TaskGraphCommand {
    /// Configuration and dependency updates.
    Up,
    /// Removal of managed integrations.
    Rm,
    /// Repository validation.
    Check,
}

impl TaskGraphCommand {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Rm => "rm",
            Self::Check => "check",
        }
    }
}

/// Output format for the `why` command.
#[derive(ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum WhyFormat {
    /// Human-readable aligned summary.
    #[default]
    Human,
    /// Structured JSON object for scripting.
    Json,
}

/// Options for inspecting one managed target.
#[derive(Args, Debug, Clone)]
pub(crate) struct WhyOpts {
    /// Repository and profile selection.
    #[command(flatten)]
    pub repository: RepositoryOpts,

    /// Choose human or json output
    #[arg(long, value_enum, default_value_t)]
    pub format: WhyFormat,

    /// Absolute, `/etc`, or home-relative target path.
    pub path: std::path::PathBuf,
}

/// Options for the `list` command.
#[derive(Args, Debug, Clone)]
pub(crate) struct ListOpts {
    /// Include tasks for other platforms or profiles
    #[arg(long, conflicts_with = "graph")]
    pub all: bool,

    /// Show dependencies for a command (same as dot graph)
    #[arg(long, value_enum, value_name = "COMMAND")]
    pub graph: Option<TaskGraphCommand>,

    #[command(flatten)]
    pub options: DiscoveryOpts,
}

/// Options for the `graph` command.
#[derive(Args, Debug, Clone)]
pub(crate) struct GraphOpts {
    /// Command whose dependencies to show
    #[arg(value_enum, value_name = "COMMAND")]
    pub graph: TaskGraphCommand,

    #[command(flatten)]
    pub options: DiscoveryOpts,
}

/// Shared options for task listings and dependency graphs.
#[derive(Args, Debug, Clone)]
pub(crate) struct DiscoveryOpts {
    /// Choose table, tsv, or json output
    #[arg(long, value_enum, default_value_t)]
    pub format: DiscoveryFormat,

    /// Mark selected tasks in the dependency graph
    #[arg(
        short,
        long,
        value_delimiter = ',',
        value_name = "SELECTOR",
        requires = "graph",
        add = clap_complete::ArgValueCandidates::new(crate::app::completion::task_candidates)
    )]
    pub only: Vec<String>,

    /// Mark excluded tasks in the dependency graph
    #[arg(
        short,
        long,
        value_delimiter = ',',
        value_name = "SELECTOR",
        requires = "graph",
        add = clap_complete::ArgValueCandidates::new(crate::app::completion::task_candidates)
    )]
    pub skip: Vec<String>,

    /// Include dependencies of selected tasks (only for the 'up' graph)
    #[arg(long, requires = "only")]
    pub with_deps: bool,

    /// Repository and profile selection.
    #[command(flatten, next_help_heading = "Repository")]
    pub repository: RepositoryOpts,
}

/// Command-specific options kept separate from the shared execution policy.
#[derive(Debug)]
pub(crate) enum EngineCommand {
    Up(UpOpts),
    Rm(RmOpts),
    Check(CheckOpts),
}

impl EngineCommand {
    /// Name used for run logs and progress output.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Up(_) => TaskGraphCommand::Up,
            Self::Rm(_) => TaskGraphCommand::Rm,
            Self::Check(_) => TaskGraphCommand::Check,
        }
        .label()
    }
}

/// Options passed to the task engine after command-specific parsing.
#[derive(Debug, Clone)]
pub(crate) struct GlobalOpts {
    /// Whether diagnostic output is enabled.
    pub verbose: bool,
    /// Selected profile.
    pub profile: Option<String>,
    /// Whether this is a dry run.
    pub dry_run: bool,
    /// Explicit repository root.
    pub root: Option<std::path::PathBuf>,
    /// Explicit overlay repository.
    pub overlay: Option<std::path::PathBuf>,
    /// Whether independent tasks may run in parallel.
    pub parallel: bool,
    /// Whether repository synchronization is disabled.
    pub no_repo_update: bool,
    /// Whether applicable skips fail the command.
    pub require_complete: bool,
    /// Whether prompts are disabled.
    pub non_interactive: bool,
    /// Whether status symbols are disabled.
    pub no_symbols: bool,
    /// Console output policy.
    pub output_mode: crate::infra::logging::OutputMode,
    /// Console ANSI color policy.
    pub color: crate::infra::logging::ColorMode,
    /// Whether self-update attestation verification is disabled.
    pub skip_attestation: bool,
    /// Whether this process is an elevated child.
    pub elevated_child: bool,
}

impl GlobalOpts {
    fn from_execution(
        repository: RepositoryOpts,
        execution: &ExecutionOpts,
        color: crate::infra::logging::ColorMode,
    ) -> Self {
        Self {
            verbose: execution.verbose,
            profile: repository.profile,
            dry_run: false,
            root: repository.root,
            overlay: repository.overlay,
            parallel: execution.parallel,
            no_repo_update: false,
            require_complete: execution.require_complete,
            non_interactive: execution.non_interactive,
            no_symbols: execution.no_symbols,
            output_mode: if execution.quiet {
                crate::infra::logging::OutputMode::Quiet
            } else if execution.format == ExecutionFormat::Jsonl {
                crate::infra::logging::OutputMode::Jsonl
            } else {
                crate::infra::logging::OutputMode::Human
            },
            color,
            skip_attestation: false,
            elevated_child: false,
        }
    }
}

impl UpCommandOpts {
    /// Split parsed options into engine context, task filters, and output policy.
    #[must_use]
    pub(crate) fn into_engine_parts(
        self,
        color: crate::infra::logging::ColorMode,
    ) -> (GlobalOpts, EngineCommand) {
        let global = GlobalOpts {
            dry_run: self.dry_run,
            no_repo_update: self.no_repo_update,
            skip_attestation: self.skip_attestation,
            elevated_child: self.elevated_child,
            ..GlobalOpts::from_execution(self.repository, &self.execution, color)
        };
        (global, EngineCommand::Up(self.tasks))
    }
}

impl CheckCommandOpts {
    /// Split parsed options into engine context, task filters, and output policy.
    #[must_use]
    pub(crate) fn into_engine_parts(
        self,
        color: crate::infra::logging::ColorMode,
    ) -> (GlobalOpts, EngineCommand) {
        let global = GlobalOpts::from_execution(self.repository, &self.execution, color);
        (global, EngineCommand::Check(self.tasks))
    }
}

impl RmCommandOpts {
    /// Split parsed options into engine context and output policy.
    #[must_use]
    pub(crate) fn into_engine_parts(
        self,
        color: crate::infra::logging::ColorMode,
    ) -> (GlobalOpts, EngineCommand) {
        let global = GlobalOpts {
            dry_run: self.dry_run,
            skip_attestation: self.skip_attestation,
            elevated_child: self.elevated_child,
            ..GlobalOpts::from_execution(self.repository, &self.execution, color)
        };
        (global, EngineCommand::Rm(self.tasks))
    }
}

/// Task selection for `up`.
#[derive(Args, Debug, Clone, Default)]
#[group(args = ["skip", "only", "with_deps"])]
pub(crate) struct UpOpts {
    /// Shared task selectors.
    #[command(flatten)]
    pub filters: TaskFilters,

    /// Include dependencies of selected tasks
    #[arg(long, requires = "only")]
    pub with_deps: bool,
}

/// Task filters shared by commands that execute a task graph.
#[derive(Args, Debug, Clone, Default)]
// Command-specific containers retain the existing argument-group identities.
#[group(skip)]
pub(crate) struct TaskFilters {
    /// Skip selected tasks (repeat or use commas)
    #[arg(
        short,
        long,
        value_delimiter = ',',
        value_name = "SELECTOR",
        add = clap_complete::ArgValueCandidates::new(crate::app::completion::task_candidates)
    )]
    pub skip: Vec<String>,

    /// Run selected tasks (repeat or use commas)
    #[arg(
        short,
        long,
        value_delimiter = ',',
        value_name = "SELECTOR",
        add = clap_complete::ArgValueCandidates::new(crate::app::completion::task_candidates)
    )]
    pub only: Vec<String>,
}

/// Options for the `check` task set.
pub(crate) type CheckOpts = TaskFilters;

/// Options for the `rm` task set.
#[derive(Args, Debug, Clone)]
pub(crate) struct RmOpts {
    /// Select removal tasks.
    #[command(flatten)]
    pub filters: TaskFilters,

    /// Also copy configuration to missing home paths
    #[arg(long = "copy-missing", alias = "restore-missing")]
    pub restore_missing: bool,
}

/// Canonical command names accepted by `log --command`.
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub(crate) enum LogCommand {
    /// Installation runs.
    Install,
    /// Configuration and dependency update runs.
    Up,
    /// Managed integration removal runs.
    Rm,
    /// Historical uninstallation runs.
    Uninstall,
    /// Validation runs, including legacy `test` runs.
    Check,
}

impl LogCommand {
    /// Whether a stored command belongs to this canonical command family.
    #[must_use]
    pub(crate) fn matches(self, stored: &str) -> bool {
        match self {
            Self::Install => stored == "install",
            Self::Up => matches!(stored, "up" | "update"),
            Self::Rm => matches!(stored, "rm" | "remove"),
            Self::Uninstall => stored == "uninstall",
            Self::Check => matches!(stored, "check" | "test"),
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub(crate) enum LogMode {
    Preview,
    Apply,
    Check,
    Unknown,
}

/// Options for the `log` subcommand.
#[derive(Args, Debug, Clone)]
pub(crate) struct LogOpts {
    /// Select a run by index (0 is the latest)
    #[arg(value_name = "INDEX", conflicts_with = "list")]
    pub run: Option<usize>,

    /// Select a run by its exact identifier
    #[arg(
        long,
        value_name = "ID",
        conflicts_with_all = ["run", "list", "command", "mode"]
    )]
    pub id: Option<String>,

    /// With --id, show the run and its retained descendants, parent first
    #[arg(long, requires = "id", conflicts_with_all = ["list", "raw", "task"])]
    pub tree: bool,

    /// Filter by task selector or stored identity
    #[arg(long, value_name = "SELECTOR", conflicts_with = "list")]
    pub task: Option<String>,

    /// Show original records and diagnostics
    #[arg(long, conflicts_with = "list")]
    pub raw: bool,

    /// List previous runs and their outcomes
    #[arg(short, long)]
    pub list: bool,

    /// Choose table, tsv, or json list output
    #[arg(long, value_enum, requires = "list")]
    pub format: Option<DiscoveryFormat>,

    /// Filter runs by their command
    #[arg(short, long, value_name = "COMMAND", value_enum)]
    pub command: Option<LogCommand>,

    /// Filter by recorded execution mode before selecting a run
    #[arg(long, value_enum)]
    pub mode: Option<LogMode>,

    /// Show additional task diagnostics
    #[arg(short, long, conflicts_with_all = ["list", "raw"])]
    pub verbose: bool,
}

/// Options for the `completions` subcommand.
#[derive(Args, Debug, Clone)]
pub(crate) struct CompletionsOpts {
    /// Target shell
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
}
