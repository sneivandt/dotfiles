//! Paru package provider.

use anyhow::{Context as _, Result};

use super::super::PARU_EXECUTABLE;
use super::package::{InstalledPackages, PackageProvider};
use super::pacman::PacmanProvider;
use crate::engine::ResourceChange;
use crate::infra::exec::{CommandSpec, Executor};

/// Paru provider for AUR packages.
#[derive(Debug, Clone, Copy)]
pub(super) struct ParuProvider;

fn paru_invocation(names: &[&str]) -> CommandSpec {
    CommandSpec::new(PARU_EXECUTABLE)
        .args(&["-S", "--needed", "--noconfirm"])
        .args(names)
}

impl PackageProvider for ParuProvider {
    fn name(&self) -> &'static str {
        "paru"
    }

    fn query_installed(&self, executor: &dyn Executor) -> Result<InstalledPackages> {
        PacmanProvider
            .query_installed(executor)
            .context("querying installed paru packages")
    }

    fn install(&self, name: &str, executor: &dyn Executor) -> Result<ResourceChange> {
        executor.execute(paru_invocation(&[name]))?;
        Ok(ResourceChange::Applied)
    }

    fn batch_invocation(
        &self,
        names: &[&str],
        _executor: &dyn Executor,
    ) -> Result<Option<CommandSpec>> {
        Ok(Some(paru_invocation(names)))
    }
}
