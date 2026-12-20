//! Infrastructure mechanisms: process execution, filesystem access, logging,
//! platform and elevation detection, cancellation, and generic configuration
//! support.
//!
//! This is the lowest layer of the crate. It depends only on `std` and external
//! crates — never on `engine`, `domains`, or `app`.

pub(crate) mod config;
pub(crate) mod elevation;
pub(crate) mod env;
pub(crate) mod exec;
pub(crate) mod fs;
pub(crate) mod github;
pub(crate) mod logging;
pub(crate) mod platform;
pub(crate) mod provisioning;
pub(crate) mod run_lock;
pub(crate) mod yaml;

/// Shared one-shot boolean flag backing cross-thread signalling primitives.
pub(crate) mod atomic_flag;
/// Process-wide cancellation flag for graceful shutdown.
pub(crate) mod cancellation;

pub use config::ConfigHandle;

/// Keep shared state after a caught task panic. Only use when the protected
/// data remains valid if a writer unwinds.
pub(crate) fn lock_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
