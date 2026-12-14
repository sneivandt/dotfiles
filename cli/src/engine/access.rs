//! Run-local exclusive access, independent of prerequisite ordering.

use std::collections::HashSet;
use std::ffi::OsString;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::Result;

use super::CancellationToken;

/// Exclusive access to shared state for one complete work-item lifecycle.
///
/// Equal namespace/key pairs conflict. Keys must identify the shared state,
/// not the setting being edited. Claims neither order work nor propagate
/// another holder's failure, and do not lock out external processes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AccessClaim {
    namespace: &'static str,
    key: OsString,
}

impl AccessClaim {
    /// Identify state requiring exclusive access within this CLI run.
    #[must_use]
    pub fn exclusive(namespace: &'static str, key: impl Into<OsString>) -> Self {
        Self {
            namespace,
            key: key.into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("cancelled while waiting for exclusive access")]
pub(super) struct AccessCancelled;

#[derive(Debug, Default)]
pub(crate) struct AccessRegistry {
    held: Mutex<HashSet<AccessClaim>>,
    changed: Condvar,
}

impl AccessRegistry {
    pub(crate) fn try_acquire(self: &Arc<Self>, claims: &[AccessClaim]) -> Option<AccessGuard> {
        if claims.is_empty() {
            return Some(AccessGuard::empty());
        }
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if claims.iter().any(|claim| held.contains(claim)) {
            return None;
        }
        held.extend(claims.iter().cloned());
        Some(AccessGuard {
            held: Some((Arc::clone(self), claims.to_vec())),
        })
    }

    pub(crate) fn acquire(
        self: &Arc<Self>,
        claims: &[AccessClaim],
        cancelled: &CancellationToken,
    ) -> std::result::Result<AccessGuard, AccessCancelled> {
        if claims.is_empty() {
            return Ok(AccessGuard::empty());
        }
        loop {
            if cancelled.is_cancelled() {
                return Err(AccessCancelled);
            }
            if let Some(guard) = self.try_acquire(claims) {
                return Ok(guard);
            }
            self.wait(cancelled)?;
        }
    }

    pub(crate) fn wait(
        &self,
        cancelled: &CancellationToken,
    ) -> std::result::Result<(), AccessCancelled> {
        if cancelled.is_cancelled() {
            return Err(AccessCancelled);
        }
        let held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Cancellation is signal-safe and cannot notify this condition variable.
        // A bounded wait also closes the notify-before-wait race.
        let _wait = self
            .changed
            .wait_timeout(held, Duration::from_millis(25))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(())
    }

    fn release(&self, claims: &[AccessClaim]) {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for claim in claims {
            held.remove(claim);
        }
        self.changed.notify_all();
    }
}

#[derive(Debug)]
pub(crate) struct AccessGuard {
    held: Option<(Arc<AccessRegistry>, Vec<AccessClaim>)>,
}

impl AccessGuard {
    pub(crate) const fn empty() -> Self {
        Self { held: None }
    }
}

impl Drop for AccessGuard {
    fn drop(&mut self) {
        if let Some((registry, claims)) = self.held.take() {
            registry.release(&claims);
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AccessScope {
    /// Active registry for acquiring claims in this scope (run-wide at root;
    /// task-local nested registry when inside a claimed task scope).
    registry: Arc<AccessRegistry>,
    /// When `Some`, nested acquisitions must be a subset of these parent-held claims.
    allowed: Option<Arc<[AccessClaim]>>,
}

impl AccessScope {
    pub(crate) fn new() -> Self {
        Self {
            registry: Arc::default(),
            allowed: None,
        }
    }

    pub(crate) fn validate(&self, claims: &[AccessClaim]) -> Result<()> {
        if let Some(allowed) = &self.allowed {
            anyhow::ensure!(
                claims.iter().all(|claim| allowed.contains(claim)),
                "nested work must declare a subset of its task's access claims"
            );
        }
        Ok(())
    }

    pub(crate) fn enter(
        &self,
        claims: Vec<AccessClaim>,
        cancelled: &CancellationToken,
    ) -> Result<(Self, AccessGuard)> {
        self.validate(&claims)?;
        if claims.is_empty() {
            return Ok((self.clone(), AccessGuard::empty()));
        }
        let mut unique = Vec::with_capacity(claims.len());
        for claim in claims {
            if !unique.contains(&claim) {
                unique.push(claim);
            }
        }
        let guard = self.registry.acquire(&unique, cancelled)?;
        let scoped = Self {
            registry: Arc::default(),
            allowed: Some(Arc::from(unique)),
        };
        Ok((scoped, guard))
    }

    pub(crate) fn try_acquire(&self, claims: &[AccessClaim]) -> Result<Option<AccessGuard>> {
        self.validate(claims)?;
        Ok(self.registry.try_acquire(claims))
    }

    pub(crate) fn wait(&self, cancelled: &CancellationToken) -> Result<()> {
        Ok(self.registry.wait(cancelled)?)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ConcurrencyScope {
    cancelled: CancellationToken,
    access: AccessScope,
}

impl ConcurrencyScope {
    pub(crate) fn new(cancelled: CancellationToken) -> Self {
        Self {
            cancelled,
            access: AccessScope::new(),
        }
    }

    #[must_use]
    pub(crate) fn cancellation_token(&self) -> CancellationToken {
        self.cancelled.clone()
    }

    #[must_use]
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.is_cancelled()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_cancellation(&self, cancelled: CancellationToken) -> Self {
        Self {
            cancelled,
            access: self.access.clone(),
        }
    }

    pub(crate) fn validate_access(&self, claims: &[AccessClaim]) -> Result<()> {
        self.access.validate(claims)
    }

    pub(crate) fn try_access(&self, claims: &[AccessClaim]) -> Result<Option<AccessGuard>> {
        self.access.try_acquire(claims)
    }

    pub(crate) fn wait_for_access(&self) -> Result<()> {
        self.access.wait(&self.cancelled)
    }

    pub(crate) fn enter_access(&self, claims: Vec<AccessClaim>) -> Result<(Self, AccessGuard)> {
        let (access, guard) = self.access.enter(claims, &self.cancelled)?;
        Ok((
            Self {
                cancelled: self.cancelled.clone(),
                access,
            },
            guard,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(key: &str) -> AccessClaim {
        AccessClaim::exclusive("fixture", key)
    }

    #[test]
    fn acquisition_is_atomic_deduplicated_and_order_independent() {
        let registry = Arc::new(AccessRegistry::default());
        let holder = registry.try_acquire(&[claim("a"), claim("a")]).unwrap();
        assert!(registry.try_acquire(&[claim("b"), claim("a")]).is_none());
        let independent = registry.try_acquire(&[claim("b")]).unwrap();
        assert!(registry.try_acquire(&[claim("a"), claim("b")]).is_none());
        drop((holder, independent));
        let both = registry.try_acquire(&[claim("b"), claim("a")]).unwrap();
        assert!(registry.try_acquire(&[claim("a")]).is_none());
        drop(both);
        assert!(registry.try_acquire(&[claim("a"), claim("b")]).is_some());
    }

    #[test]
    fn empty_claims_return_zero_cost_guard_while_other_claims_are_held() {
        let registry = Arc::new(AccessRegistry::default());
        let _holder = registry.try_acquire(&[claim("a")]).unwrap();
        let token = CancellationToken::new();

        let tried = registry.try_acquire(&[]).unwrap();
        assert!(tried.held.is_none());
        let acquired = registry.acquire(&[], &token).unwrap();
        assert!(acquired.held.is_none());
        drop((tried, acquired));

        assert!(registry.try_acquire(&[claim("a")]).is_none());
    }

    #[test]
    fn nested_access_scope_enforces_exclusion_and_subset_boundaries() {
        let root = AccessScope::new();
        let token = CancellationToken::new();
        let (parent, _parent_guard) = root.enter(vec![claim("a"), claim("b")], &token).unwrap();

        let (child, child_guard) = parent.enter(vec![claim("a")], &token).unwrap();
        assert!(
            parent.try_acquire(&[claim("a")]).unwrap().is_none(),
            "nested enter must hold claim 'a' in the parent's nested registry"
        );
        assert!(
            parent.try_acquire(&[claim("b")]).unwrap().is_some(),
            "unclaimed sibling 'b' remains available in parent's nested registry"
        );
        assert!(
            child.try_acquire(&[claim("a")]).unwrap().is_some(),
            "child owns its own nested registry for inner resources"
        );
        assert!(
            child.validate(&[claim("b")]).is_err(),
            "child cannot acquire parent claims it did not declare"
        );
        assert!(
            child.try_acquire(&[claim("b")]).is_err(),
            "try_acquire must enforce the active scope's allowed claims"
        );

        drop(child_guard);
        assert!(
            parent.try_acquire(&[claim("a")]).unwrap().is_some(),
            "dropping child guard releases claim 'a' back to the parent scope"
        );
    }

    #[test]
    fn namespaces_and_runs_are_independent() {
        let registry = Arc::new(AccessRegistry::default());
        let _holder = registry.try_acquire(&[claim("document")]).unwrap();
        let other_namespace = AccessClaim::exclusive("another domain", "document");
        assert!(registry.try_acquire(&[other_namespace]).is_some());
        let other_run = Arc::new(AccessRegistry::default());
        assert!(other_run.try_acquire(&[claim("document")]).is_some());
    }

    #[test]
    fn cancelled_waits_fail_without_reserving_access() {
        let registry = Arc::new(AccessRegistry::default());
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(registry.wait(&cancelled).is_err());
        assert!(registry.acquire(&[claim("document")], &cancelled).is_err());
        assert!(registry.try_acquire(&[claim("document")]).is_some());
    }

    #[test]
    fn unwinding_releases_claims() {
        let registry = Arc::new(AccessRegistry::default());
        let result = std::panic::catch_unwind(|| {
            let _guard = registry.try_acquire(&[claim("document")]).unwrap();
            panic!("fixture panic");
        });
        assert!(result.is_err());
        assert!(registry.try_acquire(&[claim("document")]).is_some());
    }
}
