//! Utility functions for path resolution, ANSI stripping, and time formatting.
use std::fs;
use std::path::{Path, PathBuf};

use crate::infra::env::{Env, SystemEnv};
use crate::infra::platform::Platform;

/// Normalize path separators for concise user-facing display.
pub(crate) fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Abbreviate `path` relative to `home` using `~` when inside `home`.
///
/// Paths outside `home` keep their native display form.
pub(crate) fn abbreviate_home(path: &Path, home: &Path) -> String {
    path.strip_prefix(home).map_or_else(
        |_| path.display().to_string(),
        |relative| {
            let relative = display_path(relative);
            if relative.is_empty() {
                "~".to_string()
            } else {
                format!("~/{relative}")
            }
        },
    )
}

/// Abbreviate `path` relative to a repository `root` first, then `home`.
///
/// Relative repo paths and `~/` paths use `/` separators so output stays
/// consistent across Unix and Windows; paths outside both roots keep their
/// native display form.
pub(crate) fn abbreviate_path(path: &Path, home: Option<&Path>, root: Option<&Path>) -> String {
    if let Some(relative) = root.and_then(|root| path.strip_prefix(root).ok()) {
        let relative = display_path(relative);
        if !relative.is_empty() {
            return relative;
        }
    }
    if let Some(home) = home {
        return abbreviate_home(path, home);
    }
    path.display().to_string()
}

/// Format a duration as a human-readable string (e.g., "1.2s", "2m 5s").
pub(crate) fn format_elapsed(d: std::time::Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{:.1}s", d.as_secs_f64())
    } else {
        let mins = secs / 60;
        let remaining = secs % 60;
        format!("{mins}m {remaining}s")
    }
}

/// Whether a console line says nothing the task's own message does not.
///
/// A task that ends with a reason states that reason on its status row, so a
/// buffered line carrying the same text — bare, or behind one of the prefixes
/// tasks conventionally use — would report the same fact twice.
pub(super) fn duplicates_task_message(line: &str, task_message: Option<&str>) -> bool {
    let Some(message) = task_message else {
        return false;
    };
    if line == message {
        return true;
    }
    ["skipped: ", "skipping: ", "failed: ", "interrupted: "]
        .iter()
        .any(|prefix| line.strip_prefix(prefix) == Some(message))
}

/// Strip ANSI escape sequences from a string.
///
/// Handles CSI sequences, OSC strings terminated by BEL or ST, and
/// character-set designations and single-character escape sequences without
/// consuming visible text.
pub(super) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.next() {
                Some('[') => {
                    for inner in chars.by_ref() {
                        if ('@'..='~').contains(&inner) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let mut escaped = false;
                    for inner in chars.by_ref() {
                        if inner == '\x07' || (escaped && inner == '\\') {
                            break;
                        }
                        escaped = inner == '\x1b';
                    }
                }
                Some(' '..='/') => {
                    // Escape sequences may contain intermediate bytes before
                    // their final byte, e.g. ESC ( B emitted by `tput sgr0`.
                    for inner in chars.by_ref() {
                        if !(' '..='/').contains(&inner) {
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Return the terminal width in columns.
///
/// Queries the actual terminal size via ioctl (Unix) or the console API
/// (Windows), falling back to the `COLUMNS` environment variable, then 80.
pub(super) fn terminal_columns() -> usize {
    super::terminal::columns()
        .unwrap_or_else(|| fallback_columns(std::env::var("COLUMNS").ok().as_deref()))
}

fn fallback_columns(columns_env: Option<&str>) -> usize {
    columns_env
        .and_then(|v| v.parse::<std::num::NonZeroUsize>().ok())
        .map_or(80, std::num::NonZeroUsize::get)
}

/// Return the run-log directory, creating it if needed.
pub(super) fn dotfiles_log_dir() -> Option<PathBuf> {
    let dir = log_dir_path();
    create_log_directory(&dir).ok()?;
    Some(dir)
}

// Set permissions at creation time, including newly created parents. Existing
// directories (including explicit overrides) retain their owner's permissions.
fn create_log_directory(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Return the run-log directory without creating it.
pub(crate) fn dotfiles_log_dir_readonly() -> PathBuf {
    log_dir_path()
}

/// Resolve the run-log directory from the environment.
///
/// Run logs are durable state rather than regenerable cache, so they live in
/// the platform state directory: `%LOCALAPPDATA%\dotfiles\logs` on Windows and
/// `$XDG_STATE_HOME/dotfiles/logs` (default `~/.local/state/dotfiles/logs`)
/// elsewhere. `DOTFILES_LOG_DIR` overrides the whole path.
fn log_dir_path() -> PathBuf {
    log_dir_from(&SystemEnv, Platform::detect().is_windows())
}

/// Resolve native state paths without consulting the other platform's variables.
///
/// Explicit overrides may be relative; standard state/home variables must be
/// absolute. Paths retain their native encoding, including non-Unicode values.
fn log_dir_from(env: &dyn Env, windows: bool) -> PathBuf {
    if let Some(dir) = env
        .var_os("DOTFILES_LOG_DIR")
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(dir);
    }
    let absolute_path = |key| {
        env.var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let (state_key, home_key) = if windows {
        ("LOCALAPPDATA", "USERPROFILE")
    } else {
        ("XDG_STATE_HOME", "HOME")
    };
    absolute_path(state_key)
        .or_else(|| {
            absolute_path(home_key).map(|home| {
                if windows {
                    home.join("AppData").join("Local")
                } else {
                    home.join(".local").join("state")
                }
            })
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dotfiles")
        .join("logs")
}

/// Return `<base>/dotfiles/logs/`, creating it if needed.
///
/// Mirrors the layout produced by [`dotfiles_log_dir`] under an explicit base
/// path so tests can isolate the run log without touching the environment.
pub(super) fn dotfiles_log_subdir(base: &Path) -> Option<PathBuf> {
    let dir = base.join("dotfiles").join("logs");
    create_log_directory(&dir).ok()?;
    Some(dir)
}

/// Decompose seconds since the Unix epoch into `(year, month, day, hour, min, sec)`.
///
/// Uses Howard Hinnant's civil-from-days algorithm.
#[expect(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::as_conversions,
    reason = "Hinnant civil-from-days integer algorithm; all terms bounded for valid epoch seconds"
)]
fn civil_from_epoch_secs(epoch_secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let day_secs = (epoch_secs % 86_400) as u32;
    let hour = day_secs / 3600;
    let min = (day_secs % 3600) / 60;
    let sec = day_secs % 60;

    let z = (epoch_secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = i64::from(yoe) + era * 400 + i64::from(m <= 2);

    (y as i32, m, d, hour, min, sec)
}

/// Format the current UTC time as `YYYY-MM-DDTHH:MM:SS.ffffffZ` (microsecond precision).
pub(super) fn format_utc_datetime_us() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let (y, mo, d, h, mi, s) = civil_from_epoch_secs(dur.as_secs());
    format!(
        "{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{:06}Z",
        dur.subsec_micros()
    )
}

/// Format the current UTC time as `YYYYMMDDTHHMMSSZ` (second precision).
///
/// Used for stable run-log file names. Headers provide the subsecond precision
/// used for ordering runs without depending on file modification times.
pub(super) fn format_utc_compact() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (y, mo, d, h, mi, s) = civil_from_epoch_secs(secs);
    format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z")
}

#[cfg(test)]
#[path = "tests/utils.rs"]
mod tests;
