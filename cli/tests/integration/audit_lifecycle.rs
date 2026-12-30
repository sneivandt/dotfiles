//! Existing user state must survive preview, convergence, conflicts and removal.

use crate::common::{self, LifecycleCli, checked_output as output};

use std::path::Path;
#[cfg(unix)]
use std::process::Command;

#[path = "audit_lifecycle/git_config.rs"]
mod git_config;
#[path = "audit_lifecycle/managed_files.rs"]
mod managed_files;
#[path = "audit_lifecycle/overlay.rs"]
mod overlay;
#[path = "audit_lifecycle/session.rs"]
mod session;
