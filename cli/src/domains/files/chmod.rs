//! Task: configure file permissions.

use anyhow::Result;

use crate::domains::files::config::chmod::ChmodEntry;
use crate::domains::files::resources::chmod::ChmodResource;
use crate::engine::{Context, ProcessOpts, Task, TaskMeta, TaskResult, run_resource_task};
use crate::infra::ConfigHandle;

/// Configure file permissions from chmod.toml.
#[derive(Debug)]
pub struct ApplyFilePermissions {
    config: ConfigHandle<Vec<ChmodEntry>>,
}

impl ApplyFilePermissions {
    /// Create the task with a handle to its configuration slice.
    #[must_use]
    pub const fn new(config: ConfigHandle<Vec<ChmodEntry>>) -> Self {
        Self { config }
    }
}

const NAME: &str = "File permissions";

impl ApplyFilePermissions {
    pub(crate) const fn is_applicable(
        platform: crate::infra::platform::Platform,
        has_declarations: bool,
    ) -> bool {
        platform.supports_chmod() && has_declarations
    }
}

impl Task for ApplyFilePermissions {
    fn meta(&self) -> TaskMeta<'_> {
        TaskMeta::new(NAME).with_selector("permissions")
    }

    fn should_run(&self, ctx: &Context) -> bool {
        Self::is_applicable(ctx.platform(), !self.config.get().is_empty())
    }

    fn run(&self, ctx: &Context) -> Result<TaskResult> {
        let roots: Vec<_> = std::iter::once(ctx.root())
            .chain(ctx.overlay())
            .map(|root| root.join("symlinks"))
            .collect();
        let resources: Vec<_> = self
            .config
            .get()
            .iter()
            .map(|entry| ChmodResource::from_entry(entry, ctx.home()).with_source_roots(&roots))
            .collect();
        let targets: Vec<_> = resources
            .iter()
            .map(|resource| resource.target.clone())
            .collect();
        let modes: Vec<_> = resources
            .iter()
            .zip(self.config.get())
            .filter_map(|(resource, entry)| {
                entry
                    .parsed_mode()
                    .as_ref()
                    .ok()
                    .map(|mode| (resource.target.clone(), mode.as_u32()))
            })
            .collect();
        let validated = ChmodResource::validate_declared_modes(&modes)?;
        let modes_validated = std::sync::Arc::new(std::sync::Mutex::new(validated));
        let mut resources = resources
            .into_iter()
            .map(|resource| {
                let order = resource.ordering_target()?.components().count();
                Ok((
                    order,
                    resource
                        .excluding(&targets)
                        .with_declared_modes(&modes)
                        .with_modes_validated(std::sync::Arc::clone(&modes_validated)),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        // Parents must restore access before their descendants are inspected.
        resources.sort_by_key(|(order, _)| *order);
        run_resource_task(
            ctx,
            resources
                .into_iter()
                .map(|(_, resource)| resource)
                .collect(),
            &ProcessOpts::fix_existing("configure").sequential(),
        )
    }
}

#[cfg(test)]
#[path = "tests/chmod.rs"]
mod tests;
