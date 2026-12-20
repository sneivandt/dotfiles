//! Read-only explanation of a configured symlink or `/etc` system file.
use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde::Serialize;

use crate::app::cli::{WhyFormat, WhyOpts};
use crate::app::config::Config;
use crate::domains::files::config::{chmod::ChmodEntry, symlinks as config};
use crate::domains::files::resources::symlink::SymlinkResource;
use crate::domains::files::symlinks;
use crate::domains::system::config::system_files;
use crate::domains::system::resources::system_file::SystemFileResource;
use crate::engine::plan::{ApplyOperation, RemoveOperation};
use crate::engine::{IntrinsicState as _, ProcessOpts, RemovableResource as _, ResourceState};
use crate::infra::env::Env;
use crate::infra::exec::{Executor, ProcessExecutor};
use crate::infra::fs::resolve_target_entry;
use crate::infra::logging::{ColorMode, StyleChoice, TextStyle, stdout_style_for};
use crate::infra::platform::Platform;

#[derive(Debug, Serialize)]
struct Explanation {
    kind: &'static str,
    active: bool,
    profile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlay: Option<String>,
    declaration: String,
    section: String,
    source: String,
    target: String,
    #[serde(flatten)]
    descendant: Option<Descendant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resolved_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_blocked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    merge_strategy: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    permissions: Vec<String>,
    up: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    rm: Option<String>,
}

#[derive(Debug, Serialize)]
struct Descendant {
    requested_path: String,
    requested_source: String,
    action_scope: &'static str,
}

struct LinkMatch<'a> {
    entry: &'a config::Symlink,
    resource: &'a SymlinkResource,
    resolved_identity: Option<Vec<OsString>>,
    descendant: Option<Descendant>,
}

struct RenderedExplanation {
    data: Explanation,
    up_tone: TextStyle,
    rm_tone: TextStyle,
}

pub(crate) fn run(opts: &WhyOpts, color: ColorMode) -> Result<()> {
    let env = crate::infra::env::system();
    let platform = Platform::detect();
    let config = super::list::load_discovery_config(&opts.repository, env.as_ref(), platform)?;
    let executor: Arc<dyn Executor> = Arc::new(ProcessExecutor::system());

    let rendered = if opts.path.starts_with("/etc") {
        explain_system_file(&opts.path, &config, &executor)?
    } else {
        let home = crate::engine::context::home_directory(env.as_ref(), platform)?;
        explain_symlink(
            &opts.path,
            &config,
            &home,
            env.as_ref(),
            platform,
            &executor,
        )?
    };

    let mut output = std::io::stdout().lock();
    match opts.format {
        WhyFormat::Json => {
            writeln!(output, "{}", serde_json::to_string_pretty(&rendered.data)?)?;
            Ok(())
        }
        WhyFormat::Human => {
            let style = stdout_style_for(color);
            let rows = build_human_rows(&rendered, style);
            write_explanation_rows(&rows, style, &mut output)
        }
    }
}

fn explain_symlink(
    raw_path: &Path,
    config: &Config,
    home: &Path,
    env: &dyn Env,
    platform: Platform,
    executor: &Arc<dyn Executor>,
) -> Result<RenderedExplanation> {
    let requested = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        home.join(raw_path.strip_prefix(Path::new("~")).unwrap_or(raw_path))
    };
    let resources = symlinks::resources_for(
        &config.root,
        config.overlay.as_deref(),
        home,
        platform,
        executor,
        &config.symlinks,
    );
    if let Some(owner) = find_link(&requested, &config.symlinks, &resources, true)? {
        return build_active_symlink_explanation(owner, config, home, env);
    }

    if let Some(inactive) = explain_inactive_symlink(config, home, platform, executor, &requested)?
    {
        return Ok(inactive);
    }

    anyhow::bail!("no configured symlink manages {}", requested.display());
}

fn find_link<'a>(
    requested: &Path,
    entries: &'a [config::Symlink],
    resources: &'a [SymlinkResource],
    active: bool,
) -> Result<Option<LinkMatch<'a>>> {
    // Match against the same observations used to check all active collisions.
    let observed: Vec<_> = resources
        .iter()
        .map(|resource| (resource, resource.checked_target().ok()))
        .collect();
    if active {
        symlinks::validate_observed_targets(observed.iter().cloned())?;
    }

    // Resolve each candidate's parents, not the link itself: an installed
    // directory link would otherwise resolve into the checkout.
    for candidate in requested.ancestors() {
        let suffix = requested.strip_prefix(candidate)?;
        if !suffix
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            break;
        }
        let identity = config::path_identity(candidate);
        let resolved_identity = resolve_target_entry(candidate)
            .map(|path| config::path_identity(&path))
            .ok();
        for (entry, (resource, path)) in entries.iter().zip(&observed) {
            if config::path_identity(&resource.target) != identity
                && path.as_ref().zip(resolved_identity.as_ref()).is_none_or(
                    |(path, requested_path)| config::path_identity(path) != *requested_path,
                )
            {
                continue;
            }
            let descendant = if suffix.as_os_str().is_empty() {
                None
            } else {
                let metadata = std::fs::metadata(&resource.source).with_context(|| {
                    format!("inspect symlink source {}", resource.source.display())
                })?;
                if !metadata.is_dir() {
                    continue;
                }
                Some(Descendant {
                    requested_path: requested.display().to_string(),
                    requested_source: resource.source.join(suffix).display().to_string(),
                    action_scope: "directory link",
                })
            };
            return Ok(Some(LinkMatch {
                entry,
                resource,
                resolved_identity,
                descendant,
            }));
        }
    }
    Ok(None)
}

fn build_active_symlink_explanation(
    owner: LinkMatch<'_>,
    config: &Config,
    home: &Path,
    env: &dyn Env,
) -> Result<RenderedExplanation> {
    let LinkMatch {
        entry,
        resource,
        resolved_identity,
        descendant,
    } = owner;
    let origin = entry.origin.as_deref().unwrap_or(&config.root);
    let section =
        config::declaring_section(entry, &config.root, &config.profile.active_categories)?
            .context("could not identify the declaring symlink section")?;
    let declaration: PathBuf = origin.join("conf").join(config::SYMLINKS_TOML);
    let (resolved_target, target_blocked) = match resource.checked_target() {
        Ok(path) => (Some(path.display().to_string()), None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    let (up, up_tone) =
        if let Err(error) = symlinks::check_install_config_home(&config.symlinks, home, env) {
            (format!("blocked ({error})"), TextStyle::Yellow)
        } else {
            format_update_action(resource.current_state())
        };
    let (rm, rm_tone) = match resource.removal_state() {
        Ok(state) => match RemoveOperation::from_state(&state, "copy") {
            RemoveOperation::Remove { .. } => (
                "replace link with an independent copy".into(),
                TextStyle::Cyan,
            ),
            RemoveOperation::Noop => ("leave target as it is".into(), TextStyle::Dim),
            RemoveOperation::Fail { reason } => (format!("blocked ({reason})"), TextStyle::Yellow),
        },
        Err(error) => (format!("blocked ({error:#})"), TextStyle::Yellow),
    };
    let permissions = matching_chmod_modes(
        &config.chmod,
        home,
        &config::path_identity(&resource.target),
        resolved_identity.as_deref(),
    );

    Ok(RenderedExplanation {
        data: Explanation {
            kind: "symlink",
            active: true,
            profile: config.profile.name.clone(),
            overlay: config.overlay.as_deref().map(|p| p.display().to_string()),
            declaration: declaration.display().to_string(),
            section,
            source: resource.source.display().to_string(),
            target: resource.target.display().to_string(),
            descendant,
            resolved_target,
            target_blocked,
            merge_strategy: None,
            permissions,
            up,
            rm: Some(rm),
        },
        up_tone,
        rm_tone,
    })
}

fn explain_inactive_symlink(
    config: &Config,
    home: &Path,
    platform: Platform,
    executor: &Arc<dyn Executor>,
    requested: &Path,
) -> Result<Option<RenderedExplanation>> {
    let expanded =
        config::expand_optional_glob_patterns(&config.validation_symlinks, &config.root)?;
    let resources = symlinks::resources_for(
        &config.root,
        config.overlay.as_deref(),
        home,
        platform,
        executor,
        &expanded,
    );
    let Some(LinkMatch {
        entry,
        resource,
        resolved_identity,
        descendant,
    }) = find_link(requested, &expanded, &resources, false)?
    else {
        return Ok(None);
    };
    let origin = entry.origin.as_deref().unwrap_or(&config.root);
    let section = config::declaring_section_any(entry, &config.root)?
        .context("could not identify the declaring symlink section")?;
    let declaration: PathBuf = origin.join("conf").join(config::SYMLINKS_TOML);
    let permissions = matching_chmod_modes(
        &config.validation_chmod,
        home,
        &config::path_identity(&resource.target),
        resolved_identity.as_deref(),
    );

    Ok(Some(RenderedExplanation {
        data: Explanation {
            kind: "symlink",
            active: false,
            profile: config.profile.name.clone(),
            overlay: config.overlay.as_deref().map(|p| p.display().to_string()),
            declaration: declaration.display().to_string(),
            section,
            source: resource.source.display().to_string(),
            target: resource.target.display().to_string(),
            descendant,
            resolved_target: None,
            target_blocked: None,
            merge_strategy: None,
            permissions,
            up: "inactive for this profile".into(),
            rm: Some("inactive for this profile".into()),
        },
        up_tone: TextStyle::Dim,
        rm_tone: TextStyle::Dim,
    }))
}

fn explain_system_file(
    requested: &Path,
    config: &Config,
    executor: &Arc<dyn Executor>,
) -> Result<RenderedExplanation> {
    let identity = config::path_identity(requested);
    if let Some(entry) = config
        .system_files
        .iter()
        .find(|entry| config::path_identity(&entry.target) == identity)
    {
        let origin = entry.origin.as_deref().unwrap_or(&config.root);
        let section = system_files::declaring_section(
            entry,
            &config.root,
            &config.profile.active_categories,
        )?
        .context("could not identify the declaring system file section")?;
        let declaration = origin.join("conf").join(system_files::SYSTEM_FILES_TOML);
        let resource = SystemFileResource::new(entry.clone(), Arc::clone(executor));
        let (up, up_tone) =
            format_system_file_update_action(resource.inspect_state(), entry.merge.as_str());
        return Ok(RenderedExplanation {
            data: Explanation {
                kind: "system-file",
                active: true,
                profile: config.profile.name.clone(),
                overlay: config.overlay.as_deref().map(|p| p.display().to_string()),
                declaration: declaration.display().to_string(),
                section,
                source: entry.source_path().display().to_string(),
                target: entry.target.display().to_string(),
                descendant: None,
                resolved_target: None,
                target_blocked: None,
                merge_strategy: Some(entry.merge.as_str().to_string()),
                permissions: Vec::new(),
                up,
                rm: Some("not removed by dot rm".into()),
            },
            up_tone,
            rm_tone: TextStyle::Dim,
        });
    }

    if let Some(entry) = config
        .validation_system_files
        .iter()
        .find(|entry| config::path_identity(&entry.target) == identity)
    {
        let origin = entry.origin.as_deref().unwrap_or(&config.root);
        let section = system_files::declaring_section_any(entry, &config.root)?
            .context("could not identify the declaring system file section")?;
        let declaration = origin.join("conf").join(system_files::SYSTEM_FILES_TOML);
        return Ok(RenderedExplanation {
            data: Explanation {
                kind: "system-file",
                active: false,
                profile: config.profile.name.clone(),
                overlay: config.overlay.as_deref().map(|p| p.display().to_string()),
                declaration: declaration.display().to_string(),
                section,
                source: entry.source_path().display().to_string(),
                target: entry.target.display().to_string(),
                descendant: None,
                resolved_target: None,
                target_blocked: None,
                merge_strategy: Some(entry.merge.as_str().to_string()),
                permissions: Vec::new(),
                up: "inactive for this profile".into(),
                rm: Some("not removed by dot rm".into()),
            },
            up_tone: TextStyle::Dim,
            rm_tone: TextStyle::Dim,
        });
    }

    anyhow::bail!("no configured system file manages {}", requested.display());
}

fn matching_chmod_modes(
    entries: &[ChmodEntry],
    home: &Path,
    target_identity: &[OsString],
    resolved_identity: Option<&[OsString]>,
) -> Vec<String> {
    let mut modes = Vec::new();
    for entry in entries {
        let entry_id = config::path_identity(&home.join(&entry.path));
        if (entry_id == target_identity
            || resolved_identity.is_some_and(|resolved| entry_id == resolved))
            && !modes.contains(&entry.mode)
        {
            modes.push(entry.mode.clone());
        }
    }
    modes
}

fn build_human_rows(
    rendered: &RenderedExplanation,
    style: StyleChoice,
) -> Vec<(&'static str, String)> {
    let data = &rendered.data;
    let mut rows: Vec<(&'static str, String)> = Vec::with_capacity(10);
    rows.push(("Profile:", style.bold(&data.profile)));
    if let Some(overlay) = &data.overlay {
        rows.push(("Active overlay:", overlay.clone()));
    }
    if !data.active {
        rows.push((
            "Status:",
            style.paint(
                TextStyle::Yellow,
                "inactive (not selected by current profile)",
            ),
        ));
    }
    rows.push((
        "Declaration:",
        format!(
            "{} {}",
            data.declaration,
            style.paint(TextStyle::Cyan, &format!("[{}]", data.section))
        ),
    ));
    rows.push(("Source:", data.source.clone()));
    rows.push(("Target:", data.target.clone()));
    if let Some(resolved) = &data.resolved_target {
        rows.push(("Resolved target:", resolved.clone()));
    }
    if let Some(blocked) = &data.target_blocked {
        rows.push(("Target blocked:", style.paint(TextStyle::Yellow, blocked)));
    }
    if let Some(strategy) = &data.merge_strategy {
        rows.push(("Merge strategy:", strategy.clone()));
    }
    if !data.permissions.is_empty() {
        rows.push(("Permissions:", data.permissions.join(", ")));
    }
    if let Some(descendant) = &data.descendant {
        rows.push(("Requested path:", descendant.requested_path.clone()));
        rows.push(("Requested source:", descendant.requested_source.clone()));
        rows.push(("Up/Rm scope:", descendant.action_scope.into()));
    }
    rows.push(("Up:", style.paint(rendered.up_tone, &data.up)));
    if let Some(rm) = &data.rm {
        rows.push(("Rm:", style.paint(rendered.rm_tone, rm)));
    }
    rows
}

fn write_explanation_rows(
    rows: &[(&str, String)],
    style: StyleChoice,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let label_width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
    for (label, value) in rows {
        let pad = label_width - label.len();
        writeln!(
            out,
            "{}{:pad$}  {value}",
            style.paint(TextStyle::Dim, label),
            ""
        )?;
    }
    Ok(())
}

fn format_update_action(
    state: crate::engine::ResourceResult<ResourceState>,
) -> (String, TextStyle) {
    match state {
        Ok(state) => match ApplyOperation::from_state(&state, &ProcessOpts::strict("link")) {
            ApplyOperation::Apply { .. } => ("create managed link".into(), TextStyle::Cyan),
            ApplyOperation::Noop => ("already linked".into(), TextStyle::Green),
            ApplyOperation::Skip { reason } | ApplyOperation::Fail { reason } => {
                (format!("blocked ({reason})"), TextStyle::Yellow)
            }
        },
        Err(error) => (format!("blocked ({error:#})"), TextStyle::Yellow),
    }
}

fn format_system_file_update_action(
    state: crate::engine::ResourceResult<ResourceState>,
    strategy: &str,
) -> (String, TextStyle) {
    match state {
        Ok(ResourceState::Correct) => ("already up to date".into(), TextStyle::Green),
        Ok(ResourceState::Missing) => ("create target file".into(), TextStyle::Cyan),
        Ok(ResourceState::Incorrect { .. }) => (format!("apply {strategy} merge"), TextStyle::Cyan),
        Ok(ResourceState::Invalid { reason } | ResourceState::Unknown { reason }) => {
            (format!("blocked ({reason})"), TextStyle::Yellow)
        }
        Err(error) => (format!("blocked ({error:#})"), TextStyle::Yellow),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ResourceState;

    #[test]
    fn update_action_reports_state_errors_as_blocked() {
        let error = anyhow::anyhow!("cannot inspect target").into();
        assert_eq!(
            format_update_action(Err(error)),
            ("blocked (cannot inspect target)".into(), TextStyle::Yellow)
        );
        assert_eq!(
            format_update_action(Ok(ResourceState::Correct)),
            ("already linked".into(), TextStyle::Green)
        );
        assert_eq!(
            format_update_action(Ok(ResourceState::Missing)),
            ("create managed link".into(), TextStyle::Cyan)
        );
    }

    #[test]
    fn system_file_update_action_maps_merge_and_error_states() {
        assert_eq!(
            format_system_file_update_action(Ok(ResourceState::Correct), "toml"),
            ("already up to date".into(), TextStyle::Green)
        );
        assert_eq!(
            format_system_file_update_action(Ok(ResourceState::Missing), "create-only"),
            ("create target file".into(), TextStyle::Cyan)
        );
        assert_eq!(
            format_system_file_update_action(
                Ok(ResourceState::Incorrect {
                    current: "differs".into(),
                }),
                "ini",
            ),
            ("apply ini merge".into(), TextStyle::Cyan)
        );
        assert_eq!(
            format_system_file_update_action(
                Ok(ResourceState::Invalid {
                    reason: "unreadable".into(),
                }),
                "pam",
            ),
            ("blocked (unreadable)".into(), TextStyle::Yellow)
        );
    }

    #[test]
    fn permissions_match_either_path_and_only_show_each_mode_once() {
        let home = Path::new("home");
        let entries = [
            ("alias", "600"),
            ("resolved", "600"),
            ("resolved", "640"),
            ("unrelated", "644"),
        ]
        .map(|(path, mode)| ChmodEntry::new(mode, path));
        let target = config::path_identity(&home.join("alias"));
        let resolved = config::path_identity(&home.join("resolved"));
        assert_eq!(
            matching_chmod_modes(&entries, home, &target, Some(&resolved)),
            ["600", "640"]
        );
    }

    #[test]
    fn explanation_rows_align_labels_in_plain_and_colored_modes() {
        let rows = [
            ("Profile:", "desktop".to_string()),
            ("Resolved target:", "/home/user/.bashrc".to_string()),
        ];
        let mut plain = Vec::new();
        write_explanation_rows(&rows, StyleChoice::plain(), &mut plain).unwrap();
        assert_eq!(
            String::from_utf8(plain).unwrap(),
            "Profile:          desktop\nResolved target:  /home/user/.bashrc\n"
        );
        let mut colored = Vec::new();
        write_explanation_rows(&rows, StyleChoice::colored(), &mut colored).unwrap();
        assert_eq!(
            String::from_utf8(colored).unwrap(),
            "\x1b[2mProfile:\x1b[0m          desktop\n\x1b[2mResolved target:\x1b[0m  /home/user/.bashrc\n"
        );
    }
}
