//! Shared Copilot App database discovery for preferences and APM workflows.

use crate::engine::Context;

pub(super) fn copilot_app_db_path(ctx: &Context) -> std::path::PathBuf {
    ctx.home().join(".copilot").join("data.db")
}

/// Result of locating the Copilot App `SQLite` database and a Python
/// interpreter to drive it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AppDbProbe {
    /// The database exists and an interpreter is available.
    Ready {
        /// The interpreter to invoke (`python3` preferred, else `python`).
        python: &'static str,
        /// UTF-8 rendering of the database path for the script argv.
        db_str: String,
    },
    /// The database file does not exist yet.
    DbMissing {
        /// Display path of the absent database.
        path: String,
    },
    /// The database path could not be stat'd.
    DbStatError {
        /// Display path of the database.
        path: String,
        /// The stat error, rendered for logging.
        error: String,
    },
    /// The database path is not valid UTF-8 and cannot be passed to the script.
    DbPathNotUtf8 {
        /// Display path of the database.
        path: String,
    },
    /// Neither `python3` nor `python` is on `PATH`.
    PythonMissing,
}

/// Locate the Copilot App database and a Python interpreter.
pub(super) fn probe_app_db(ctx: &Context) -> AppDbProbe {
    let db = copilot_app_db_path(ctx);
    match db.try_exists() {
        Ok(true) => {}
        Ok(false) => {
            return AppDbProbe::DbMissing {
                path: db.display().to_string(),
            };
        }
        Err(e) => {
            return AppDbProbe::DbStatError {
                path: db.display().to_string(),
                error: e.to_string(),
            };
        }
    }

    let Some(db_str) = db.to_str() else {
        return AppDbProbe::DbPathNotUtf8 {
            path: db.display().to_string(),
        };
    };

    let python = if ctx.which("python3") {
        "python3"
    } else if ctx.which("python") {
        "python"
    } else {
        return AppDbProbe::PythonMissing;
    };

    AppDbProbe::Ready {
        python,
        db_str: db_str.to_string(),
    }
}
