//! CLI argument definitions and top-level argument parsing.

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand, ValueEnum};

pub(crate) use super::cli_opts::{
    CheckCommandOpts, CheckOpts, CompletionsOpts, DiscoveryFormat, EngineCommand, GlobalOpts,
    GraphOpts, ListOpts, LogCommand, LogMode, LogOpts, RepositoryOpts, RmCommandOpts, RmOpts,
    SystemFileHelperOpts, TaskFilters, TaskGraphCommand, UpCommandOpts, UpOpts, WhyFormat, WhyOpts,
};

fn cli_styles() -> Styles {
    Styles::styled()
        .header(Effects::BOLD.into())
        .usage(Effects::BOLD.into())
        .literal(AnsiColor::Cyan.on_default())
        .placeholder(Effects::DIMMED.into())
        .valid(AnsiColor::Green.on_default())
        .invalid(AnsiColor::Yellow.on_default())
        .error(AnsiColor::Red.on_default().effects(Effects::BOLD))
}

/// When to emit ANSI color sequences.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum ColorChoice {
    /// Emit ANSI on terminals or when `CLICOLOR_FORCE` is set, unless `NO_COLOR` is set.
    #[default]
    Auto,
    /// Always emit ANSI styling.
    Always,
    /// Never emit ANSI styling.
    Never,
}

impl ColorChoice {
    #[must_use]
    pub(crate) const fn into_color_mode(self) -> crate::infra::logging::ColorMode {
        match self {
            Self::Auto => crate::infra::logging::ColorMode::Auto,
            Self::Always => crate::infra::logging::ColorMode::Always,
            Self::Never => crate::infra::logging::ColorMode::Never,
        }
    }
}

/// Top-level CLI entry point for the dotfiles management engine.
#[derive(Parser, Debug)]
#[command(
    name = "dot",
    bin_name = "dot",
    // Existing wrappers and self-updaters verify the exact `dotfiles <tag>` output.
    display_name = "dotfiles",
    about = "Manage dotfiles and system configuration",
    version = option_env!("DOTFILES_VERSION").unwrap_or(concat!("dev-", env!("CARGO_PKG_VERSION"))),
    disable_version_flag = true,
    propagate_version = true,
    styles = cli_styles(),
    override_usage = "dot [OPTIONS] [COMMAND]",
    after_help = "\
Examples:
  dot -n                  Preview an update
  dot -n --only symlinks  Preview changes to home symlinks only
  dot help up             Show all update options

Documentation: https://dotfiles.stuartneivandt.com/",
    help_template = "\
{about}
{usage-heading} {usage}    Default command: up

{all-args}{after-help}
"
)]
pub(crate) struct Cli {
    /// Internal linkage for restarted and elevated processes.
    #[arg(long, hide = true, global = true)]
    pub parent_run_id: Option<String>,

    /// Color output: auto, always, never
    #[arg(
        long,
        global = true,
        value_enum,
        default_value_t,
        value_name = "WHEN",
        hide_possible_values = true
    )]
    pub color: ColorChoice,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,

    /// Print version
    #[arg(short = 'V', long, global = true, action = clap::ArgAction::Version)]
    pub version: Option<bool>,
}

impl Cli {
    /// Parse arguments, defaulting to update when the command is omitted.
    pub(crate) fn parse() -> Self {
        Self::parse_from(std::env::args_os())
    }

    /// Parse an explicit argument sequence with the same default command.
    pub(crate) fn parse_from<I, T>(args: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        Self::try_parse_from(args).unwrap_or_else(|error| error.exit())
    }

    /// Parse arguments without exiting on invalid input.
    pub(crate) fn try_parse_from<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let mut args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
        let mut command = Self::command();
        let implicit_short_verbose = normalize_command_position(&mut args, &command);
        let mut matches = command.try_get_matches_from_mut(args)?;
        if implicit_short_verbose {
            return Err(command.error(
                clap::error::ErrorKind::MissingSubcommand,
                "-v requires an explicit command. Use dot --version to show the version or dot up -v to run a verbose update.",
            ));
        }
        Self::from_arg_matches_mut(&mut matches).map_err(|error| error.format(&mut command))
    }
}

/// Move an explicit command ahead of its options, skipping option values.
/// Return whether an implicit update used the ambiguous short flag `-v`.
pub(super) fn normalize_command_position(
    args: &mut Vec<std::ffi::OsString>,
    command: &clap::Command,
) -> bool {
    use super::cli_words::{Word, value_options, words};
    let raw = clap_lex::RawArgs::new(args.iter().skip(1));
    // Recognize -v in clusters without matching --verbose or attached values.
    let short_verbose = clap::Arg::new("verbose")
        .short('v')
        .action(clap::ArgAction::SetTrue);
    let mut options = value_options(command);
    options.push(&short_verbose);
    let mut saw_short_verbose = false;
    for word in words(&raw, options) {
        match word {
            Word::Positional(index, _) => {
                let explicit = args.remove(index + 1);
                args.insert(1, explicit);
                return false;
            }
            Word::Option(arg, _) => saw_short_verbose |= arg.get_short() == Some('v'),
        }
    }
    if !is_top_level_display(args, command) {
        args.insert(1.min(args.len()), "up".into());
    }
    saw_short_verbose
}

/// Return whether every flag in `args[1..]` is either a top-level option on
/// `command` or a help/version display flag (with at least one display flag).
fn is_top_level_display(args: &[std::ffi::OsString], command: &clap::Command) -> bool {
    let top_level: Vec<&clap::Arg> = command.get_arguments().collect();
    let raw = clap_lex::RawArgs::new(args.iter().skip(1));
    let mut cursor = raw.cursor();
    let mut saw_display = false;
    while let Some(word) = raw.next(&mut cursor) {
        if let Some((Ok(name), attached)) = word.to_long() {
            if matches!(name, "help" | "version") && attached.is_none() {
                saw_display = true;
                continue;
            }
            let Some(arg) = top_level
                .iter()
                .copied()
                .find(|arg| arg.get_long() == Some(name))
            else {
                return false;
            };
            if arg.get_action().takes_values()
                && attached.is_none()
                && raw.next(&mut cursor).is_none()
            {
                return false;
            }
        } else if let Some(mut shorts) = word.to_short() {
            while let Some(short) = shorts.next_flag() {
                if !matches!(short, Ok('h' | 'V')) {
                    return false;
                }
                saw_display = true;
            }
        } else {
            return false;
        }
    }
    saw_display
}

/// Available subcommands.
#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// Sync the repository and apply configuration
    #[command(
        after_help = "Installs missing packages. On Arch, installing one can also upgrade the system.
Startup may check for CLI updates before running tasks.
Dry runs may execute overlay scripts and query tools.
They can also save logs, caches, or selections.
Use 'dot list' to find tasks without running them.
JSON Lines output disables prompts."
    )]
    Up(UpCommandOpts),

    /// Remove managed links and integrations
    #[command(after_help = "\
Replaces managed home symlinks with independent copies of their source contents.
Removes Git hooks, the launcher, and overlay script state.
Preserves packages, services, registry values, and shell selection.

Startup may check for CLI updates before running tasks.
Dry runs may execute overlay scripts and query tools.
They can also save logs, caches, or selections.
JSON Lines output disables prompts.")]
    Rm(RmCommandOpts),

    /// Validate configuration and repository files
    #[command(
        after_help = "Checks can write run logs and save configuration selections.
Missing optional tools are skipped; --fail-on-skip makes them fatal.
JSON Lines output disables prompts."
    )]
    Check(CheckCommandOpts),

    /// Find task selectors for --only and --skip
    List(ListOpts),

    /// Show task dependencies for up, rm, or check
    Graph(GraphOpts),

    /// Show how a home symlink or system file is managed
    Why(WhyOpts),

    /// Inspect previous runs and task diagnostics
    Log(LogOpts),

    /// Generate shell completions for the given shell
    #[command(hide = true)]
    Completions(CompletionsOpts),

    /// Prepare a system file inside the scoped privileged installer.
    #[command(hide = true)]
    SystemFileHelper(SystemFileHelperOpts),
}

#[cfg(test)]
#[path = "tests/cli.rs"]
mod tests;
