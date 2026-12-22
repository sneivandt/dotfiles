//! Log command implementation.

mod history;
mod render;
mod selection;

use history::{discover_runs, read_run_metadata, write_run_list};
#[cfg(test)]
use render::render_record;
use selection::write_selected_log;

use crate::infra::logging::records::{Record, RunOutcome, StoredRecord};
use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Deserialize;

use crate::app::cli::{DiscoveryFormat, LogMode, LogOpts};
use crate::infra::logging::{
    ColorMode, StyleChoice, TaskStatus, TextStyle, parse_run_log_file_name, run_log_sort_stamp,
    stdout_style_for,
};

const NO_LOG_FOUND: &str = "No dotfiles log found yet.";
const NO_MATCHING_LOG: &str = "No retained runs match the requested filters.";
const LIST_HINT: &str = "Run 'dot log --list' to see retained runs.";

/// A retained run log discovered in the log directory.
#[derive(Debug, PartialEq, Eq)]
struct RunEntry {
    /// Compact UTC start stamp, `YYYYMMDDTHHMMSSZ`.
    stamp: String,
    /// Start timestamp with subsecond precision when available in the header.
    sort_stamp: String,
    /// Command that produced the run.
    command: String,
    /// Path to the log file.
    path: PathBuf,
    /// Size of the log file in bytes.
    size: u64,
    outcome: Option<RunOutcome>,
    profile: Option<String>,
    dry_run: Option<bool>,
    elapsed_us: Option<u64>,
    parent_run_id: Option<String>,
    started: bool,
}

impl RunEntry {
    fn mode(&self) -> LogMode {
        match self.dry_run {
            None => LogMode::Unknown,
            Some(true) => LogMode::Preview,
            Some(false) if crate::app::cli::LogCommand::Check.matches(&self.command) => {
                LogMode::Check
            }
            Some(false) => LogMode::Apply,
        }
    }

    fn mode_label(&self) -> &'static str {
        match self.mode() {
            LogMode::Preview => "preview",
            LogMode::Apply => "apply",
            LogMode::Check => "check",
            LogMode::Unknown => "unknown",
        }
    }

    fn id(&self) -> String {
        self.path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn outcome_label(&self) -> &'static str {
        self.outcome.map_or(
            if self.started {
                "unfinished"
            } else {
                "unknown"
            },
            RunOutcome::label,
        )
    }
}

/// Run the log command.
///
/// # Errors
///
/// Returns an error if the log directory or selected log file cannot be read.
pub(crate) fn run(opts: &LogOpts, verbose: bool, color: ColorMode) -> Result<()> {
    let log_dir = crate::infra::logging::dotfiles_log_dir_readonly();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    run_in_dir(&log_dir, opts, verbose, stdout_style_for(color), &mut out)
}

fn run_in_dir(
    log_dir: &Path,
    opts: &LogOpts,
    verbose: bool,
    style: StyleChoice,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let mut runs = discover_runs(log_dir)?;
    let logs_exist = !runs.is_empty();

    if let Some(command) = opts.command {
        runs.retain(|run| command.matches(&run.command));
    }
    if opts.list || opts.tree || opts.mode.is_some() {
        for run in &mut runs {
            read_run_metadata(run)?;
        }
    }
    if let Some(mode) = opts.mode {
        runs.retain(|run| run.mode() == mode);
    }
    if runs.is_empty() && opts.run.is_none() && opts.id.is_none() {
        if opts.list
            && let Some(format @ (DiscoveryFormat::Json | DiscoveryFormat::Tsv)) = opts.format
        {
            return write_run_list(&runs, format, style, out);
        }
        let message = if logs_exist {
            NO_MATCHING_LOG
        } else {
            NO_LOG_FOUND
        };
        writeln!(out, "{}", style.paint(TextStyle::Dim, message)).context("writing log output")?;
        return Ok(());
    }

    if opts.list {
        return write_run_list(
            &runs,
            opts.format.unwrap_or(DiscoveryFormat::Table),
            style,
            out,
        );
    }

    let entry = if let Some(id) = &opts.id {
        runs.iter()
            .find(|run| run.id() == *id)
            .with_context(|| format!("No retained run with ID {id}. {LIST_HINT}"))?
    } else {
        let index = opts.run.unwrap_or(0);
        runs.get(index).with_context(|| {
            format!(
                "No run at index {index} ({} retained). {LIST_HINT}",
                runs.len()
            )
        })?
    };

    if opts.tree {
        let tree = run_tree(entry, &runs)?;
        for (run, depth) in &tree {
            let indent = "  ".repeat(*depth);
            writeln!(
                out,
                "{indent}{}{}{}",
                style.bold(&run.id()),
                style.separator(),
                run.outcome_label()
            )
            .context("writing log output")?;
        }
        for (run, _) in tree {
            writeln!(out).context("writing log output")?;
            write_run_log(run, opts, verbose, style, out)?;
        }
        return Ok(());
    }
    write_run_log(entry, opts, verbose, style, out)
}

fn run_tree<'a>(root: &'a RunEntry, runs: &'a [RunEntry]) -> Result<Vec<(&'a RunEntry, usize)>> {
    let mut children: HashMap<&str, Vec<&RunEntry>> = HashMap::new();
    for run in runs {
        if let Some(parent) = run.parent_run_id.as_deref() {
            children.entry(parent).or_default().push(run);
        }
    }

    let mut tree = Vec::new();
    let mut pending = vec![(root, 0)];
    let mut seen = HashSet::new();
    while let Some((run, depth)) = pending.pop() {
        let id = run.id();
        if !seen.insert(&run.path) {
            anyhow::bail!("Cycle in retained log parent links at {id}");
        }
        tree.push((run, depth));
        // Discovery is newest first, so the stack visits the oldest sibling first.
        if let Some(group) = children.get(id.as_str()) {
            pending.extend(group.iter().map(|child| (*child, depth + 1)));
        }
    }
    Ok(tree)
}

fn write_run_log(
    entry: &RunEntry,
    opts: &LogOpts,
    verbose: bool,
    style: StyleChoice,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let file = std::fs::File::open(&entry.path)
        .with_context(|| format!("reading dotfiles log {}", entry.path.display()))?;
    write_selected_log(
        &mut std::io::BufReader::new(file),
        verbose,
        opts.raw,
        opts.task.as_deref(),
        style,
        out,
    )
    .with_context(|| format!("reading dotfiles log {}", entry.path.display()))
}

#[cfg(test)]
fn write_selected_contents(
    contents: &str,
    verbose: bool,
    raw: bool,
    task: Option<&str>,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    write_selected_log(
        &mut std::io::Cursor::new(contents.as_bytes()),
        verbose,
        raw,
        task,
        StyleChoice::plain(),
        out,
    )
}

// Unlike StoredRecord, this projection skips command/message payloads without
// allocating their strings. It serves both selection indexing and run history.
#[derive(Deserialize)]
struct RecordMetadata {
    schema: u32,
    context: String,
    #[serde(rename = "type")]
    kind: String,
}

impl RecordMetadata {
    fn from_line(line: &str) -> Option<Self> {
        let (_, event) = line.split_once("] [")?;
        let message = event.strip_prefix("record] ")?;
        let metadata: Self = serde_json::from_str(message).ok()?;
        (metadata.schema == 1).then_some(metadata)
    }
}

#[cfg(test)]
mod tests;
