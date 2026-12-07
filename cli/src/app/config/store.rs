//! Composition of per-domain configuration handles.
//!
//! The application layer loads the aggregate [`Config`] and then splits it into
//! one typed [`ConfigHandle`] per domain slice.  Each concrete task holds a
//! clone of exactly the handle it needs, so no task depends on the aggregate
//! configuration type. Handles remain immutable for the life of the process;
//! repository updates restart the command to publish a fresh snapshot.

use crate::app::config::Config;
use crate::domains::ai::apm::{ApmFragmentSource, InactiveApmFragments};
use crate::domains::files::config::symlinks::{
    Symlink, default_target, expand_optional_glob_patterns, path_identity, resolve_symlinks_dir,
    target_identity,
};
use crate::domains::packages::arch_recipes::ParuBase;
use crate::infra::ConfigHandle;
use std::path::Path;

macro_rules! define_config_store {
    ($($field:ident: $ty:ty, doc: $doc:literal, file: [$($file:path)?], decode: [$($decode:path)?] => $count:expr;)+) => {
        /// Shared immutable configuration split into per-domain handles.
        ///
        /// Cloning is cheap (each field is an `Arc`-backed [`ConfigHandle`]) and
        /// all clones observe the same startup snapshots.
        #[derive(Debug, Clone)]
        pub struct ConfigStore {
            /// Whole configuration, for app-owned validation tasks.
            pub aggregate: ConfigHandle<Config>,
            /// Resolved APM fragment sources derived from managed symlinks.
            pub(crate) apm_fragments: ConfigHandle<Vec<ApmFragmentSource>>,
            pub(crate) inactive_apm_fragments: ConfigHandle<InactiveApmFragments>,
            /// Selected source for the generated Paru configuration.
            pub(crate) paru_base: ConfigHandle<Option<ParuBase>>,
            $(
                #[doc = concat!("Configuration handle for `", stringify!($field), "`.")]
                pub $field: ConfigHandle<$ty>,
            )+
        }

        impl ConfigStore {
            /// Split an aggregate [`Config`] into per-domain handles.
            #[must_use]
            pub fn from_config(config: Config) -> Self {
                let apm_fragments = apm_fragment_sources(&config.symlinks, &config.root);
                let (expanded_validation_apm, inactive_apm_errors) =
                    expand_apm_validation_symlinks(&config.validation_symlinks, &config.root);
                let inactive_sources = apm_fragment_sources(&expanded_validation_apm, &config.root)
                    .into_iter()
                    .filter(|fragment| !apm_fragments.contains(fragment))
                    .collect();
                let inactive_apm_fragments =
                    InactiveApmFragments::new(inactive_sources, inactive_apm_errors);
                let paru_target = path_identity(Path::new(".config/paru/paru.conf.base"));
                let paru_base = config.symlinks.iter().find_map(|link| {
                    (target_identity(link) == paru_target)
                        .then(|| {
                            let root = resolve_symlinks_dir(link, &config.root);
                            ParuBase { path: root.join(&link.source), root }
                        })
                });
                Self {
                    $($field: ConfigHandle::new(config.$field.clone()),)+
                    apm_fragments: ConfigHandle::new(apm_fragments),
                    inactive_apm_fragments: ConfigHandle::new(inactive_apm_fragments),
                    paru_base: ConfigHandle::new(paru_base),
                    aggregate: ConfigHandle::new(config),
                }
            }
        }
    };
}

config_section_inventory!(define_config_store);

fn expand_apm_validation_symlinks(
    symlinks: &[Symlink],
    root: &Path,
) -> (Vec<Symlink>, Vec<String>) {
    let mut expanded = Vec::new();
    let mut errors = Vec::new();
    for symlink in symlinks {
        let is_glob = symlink.source.contains('*')
            || symlink.target.as_deref().is_some_and(|t| t.contains('*'));
        if !is_glob {
            if targets_apm_config(symlink) {
                expanded.push(symlink.clone());
            }
            continue;
        }
        if may_target_apm_config(symlink) {
            match expand_optional_glob_patterns(std::slice::from_ref(symlink), root) {
                Ok(matches) => expanded.extend(matches),
                Err(error) => errors.push(format!("{error:#}")),
            }
        }
    }
    (expanded, errors)
}

fn may_target_apm_config(symlink: &Symlink) -> bool {
    if targets_apm_config(symlink) {
        return true;
    }
    let target = symlink
        .target
        .clone()
        .unwrap_or_else(|| default_target(&symlink.source));
    Path::new(&target)
        .parent()
        .and_then(|parent| parent.to_str())
        .is_some_and(|parent| parent.contains('*'))
}

fn targets_apm_config(symlink: &Symlink) -> bool {
    let target = symlink
        .target
        .clone()
        .unwrap_or_else(|| default_target(&symlink.source));
    Path::new(&target)
        .parent()
        .is_some_and(|parent| path_identity(parent) == path_identity(Path::new(".apm/config")))
}

fn apm_fragment_sources(symlinks: &[Symlink], root: &Path) -> Vec<ApmFragmentSource> {
    symlinks
        .iter()
        .filter_map(|symlink| {
            let target = apm_fragment_target(symlink)?;
            let source = resolve_symlinks_dir(symlink, root).join(&symlink.source);
            Some(ApmFragmentSource::new(source, target))
        })
        .collect()
}

fn apm_fragment_target(symlink: &Symlink) -> Option<std::path::PathBuf> {
    let target = symlink
        .target
        .clone()
        .unwrap_or_else(|| default_target(&symlink.source));
    let path = Path::new(&target);
    if path_identity(path.parent()?) != path_identity(Path::new(".apm/config")) {
        return None;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("yml") || extension.eq_ignore_ascii_case("yaml")
        })
        .then(|| {
            path.components()
                .filter(|part| *part != std::path::Component::CurDir)
                .collect()
        })
}

#[cfg(test)]
#[path = "../tests/config_store.rs"]
mod tests;
