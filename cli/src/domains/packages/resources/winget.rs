//! Winget package provider.

use std::collections::HashSet;

use anyhow::{Context as _, Result};

use super::package::{InstalledPackages, PackageManager, PackageProvider};
use crate::engine::ResourceChange;
use crate::infra::exec::{CommandSpec, Executor};

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Inventory {
    sources: Vec<InventorySource>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InventorySource {
    packages: Vec<InventoryPackage>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InventoryPackage {
    package_identifier: String,
}

pub(super) fn parse_winget_ids(json: &str) -> Result<HashSet<String>> {
    let inventory: Inventory = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .context("could not parse winget export inventory")?;
    let mut ids = HashSet::new();
    for package in inventory
        .sources
        .into_iter()
        .flat_map(|source| source.packages)
    {
        anyhow::ensure!(
            !package.package_identifier.trim().is_empty(),
            "winget export inventory contains an empty package identifier"
        );
        ids.insert(package.package_identifier);
    }
    Ok(ids)
}

#[cfg(test)]
pub(crate) fn mock_inventory(spec: &CommandSpec, ids: &[&str]) {
    assert_eq!(spec.program(), "winget");
    let args = spec.arguments();
    assert_eq!(args.len(), 5);
    assert_eq!(args[0], "export");
    assert_eq!(args[1], "--output");
    assert_eq!(args[3], "--accept-source-agreements");
    assert_eq!(args[4], "--disable-interactivity");
    assert!(spec.is_checked());
    let output = std::path::Path::new(&args[2]);
    std::fs::write(
        output,
        serde_json::json!({
            "Sources": [{"Packages": ids.iter().map(|id| {
                serde_json::json!({"PackageIdentifier": id})
            }).collect::<Vec<_>>()}]
        })
        .to_string(),
    )
    .unwrap();
}

/// Winget exit codes this provider reacts to.
///
/// winget reports failures as `HRESULT`s, which arrive here as negative `i32`s.
/// Only the codes that change our behaviour are named; everything else falls
/// through to the generic failure path.
mod exit_code {
    /// `APPINSTALLER_CLI_ERROR_NO_APPLICABLE_INSTALLER` (`0x8A15_0010`).
    ///
    /// The package has no installer matching the requested scope, so a
    /// `--scope user` attempt should be retried without the scope filter.
    pub(super) const NO_APPLICABLE_INSTALLER: i32 = -1_978_335_216;

    /// `APPINSTALLER_CLI_ERROR_COMMAND_REQUIRES_ADMIN` (`0x8A15_0019`).
    pub(super) const COMMAND_REQUIRES_ADMIN: i32 = -1_978_335_207;

    /// `APPINSTALLER_CLI_ERROR_INSTALL_CANCELLED_BY_USER` (`0x8A15_010C`).
    pub(super) const INSTALL_CANCELLED_BY_USER: i32 = -1_978_334_964;

    /// `APPINSTALLER_CLI_ERROR_INSTALL_BLOCKED_BY_POLICY` (`0x8A15_010F`).
    pub(super) const INSTALL_BLOCKED_BY_POLICY: i32 = -1_978_334_961;

    /// `APPINSTALLER_CLI_ERROR_PACKAGE_ALREADY_INSTALLED` (`0x8A15_0061`).
    pub(super) const PACKAGE_ALREADY_INSTALLED: i32 = -1_978_335_135;

    /// `APPINSTALLER_CLI_ERROR_UPDATE_NOT_APPLICABLE` (`0x8A15_002B`).
    ///
    /// `winget install` switches to upgrading when it finds an installed
    /// package. No applicable upgrade still satisfies our presence-only goal.
    pub(super) const UPDATE_NOT_APPLICABLE: i32 = -1_978_335_189;

    /// `APPINSTALLER_CLI_ERROR_INSTALL_ALREADY_INSTALLED` (`0x8A15_010D`).
    pub(super) const INSTALL_ALREADY_INSTALLED: i32 = -1_978_334_963;

    /// `APPINSTALLER_CLI_ERROR_INSTALL_REBOOT_REQUIRED_TO_FINISH` (`0x8A15_0109`).
    pub(super) const INSTALL_REBOOT_REQUIRED_TO_FINISH: i32 = -1_978_334_967;
}

/// How the package task should treat a winget exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstallVerdict {
    /// Installation made progress but requires a reboot to finish.
    PendingReboot,
    /// Winget reports the package was already present despite list discovery.
    AlreadyInstalled,
    /// The requested scope has no installer; retry without `--scope`.
    RetryWithoutScope,
    /// Installer refused by privilege, user cancellation, or system policy;
    /// fails the package item with a specific user-facing diagnostic.
    Refused(&'static str),
    /// Anything else, reported with winget's own output.
    Failed,
}

/// Classify a winget exit code into the action the caller should take.
///
/// Recognising "already installed" as success keeps installs idempotent when
/// inventory discovery under-reports a package, and recognising refusal exit
/// codes attaches actionable diagnostics while still failing the package item.
const fn classify_install(code: Option<i32>) -> InstallVerdict {
    match code {
        Some(exit_code::NO_APPLICABLE_INSTALLER) => InstallVerdict::RetryWithoutScope,
        Some(
            exit_code::PACKAGE_ALREADY_INSTALLED
            | exit_code::INSTALL_ALREADY_INSTALLED
            | exit_code::UPDATE_NOT_APPLICABLE,
        ) => InstallVerdict::AlreadyInstalled,
        Some(exit_code::INSTALL_REBOOT_REQUIRED_TO_FINISH) => InstallVerdict::PendingReboot,
        Some(exit_code::COMMAND_REQUIRES_ADMIN) => InstallVerdict::Refused(
            "requires administrator; re-run `dotfiles update --only packages` from an elevated shell",
        ),
        Some(exit_code::INSTALL_CANCELLED_BY_USER) => {
            InstallVerdict::Refused("installer elevation was declined")
        }
        Some(exit_code::INSTALL_BLOCKED_BY_POLICY) => {
            InstallVerdict::Refused("blocked by system policy")
        }
        _ => InstallVerdict::Failed,
    }
}

/// Build the `winget install` argument list for `name`.
///
/// `--disable-interactivity` suppresses winget's own prompts so a run cannot
/// stall on a hidden question; it does not suppress an installer's UAC prompt.
/// `--no-upgrade` keeps a missed inventory entry or concurrent install from
/// turning this presence-only request into an application upgrade.
fn install_args<'a>(name: &'a str, scope: Option<&'a str>) -> Vec<&'a str> {
    let mut args = vec![
        "install",
        "--id",
        name,
        "--exact",
        "--no-upgrade",
        "--source",
        "winget",
        "--accept-source-agreements",
        "--accept-package-agreements",
        "--disable-interactivity",
    ];
    if let Some(scope) = scope {
        args.push("--scope");
        args.push(scope);
    }
    args
}

/// Winget provider for Windows packages.
#[derive(Debug, Clone, Copy)]
pub(super) struct WingetProvider;

impl PackageProvider for WingetProvider {
    fn name(&self) -> &'static str {
        "winget"
    }

    fn query_installed(&self, executor: &dyn Executor) -> Result<InstalledPackages> {
        let staging = crate::infra::fs::TempGuard::create_unique_dir_with_mode(
            &std::env::temp_dir(),
            "dotfiles-winget",
            "inventory",
            0o700,
        )
        .context("creating temporary winget inventory directory")?;
        let output = staging.path().join("packages.json");
        executor
            .execute(
                CommandSpec::new("winget")
                    .arg("export")
                    .arg("--output")
                    .arg(&output)
                    .args(&["--accept-source-agreements", "--disable-interactivity"]),
            )
            .context("querying installed winget packages")?;
        let json = std::fs::read_to_string(&output).context("reading winget export inventory")?;
        parse_winget_ids(&json).map(|ids| InstalledPackages::new(PackageManager::Winget, ids))
    }

    /// Install `name`, preferring a per-user installer.
    ///
    /// Trying `--scope user` first means the common case installs without any
    /// UAC prompt at all. Packages that only ship a machine-scope installer
    /// report `NO_APPLICABLE_INSTALLER`, and are retried unscoped so winget can
    /// raise its own elevation prompt for just that package.
    fn install(&self, name: &str, executor: &dyn Executor) -> Result<ResourceChange> {
        self.install_with_reboot_status(name, executor)
            .map(|(change, _)| change)
    }

    fn install_with_reboot_status(
        &self,
        name: &str,
        executor: &dyn Executor,
    ) -> Result<(ResourceChange, bool)> {
        let mut result = executor.execute(
            CommandSpec::new("winget")
                .args(&install_args(name, Some("user")))
                .unchecked(),
        )?;

        if !result.success && classify_install(result.code) == InstallVerdict::RetryWithoutScope {
            result = executor.execute(
                CommandSpec::new("winget")
                    .args(&install_args(name, None))
                    .unchecked(),
            )?;
        }

        if result.success {
            return Ok((ResourceChange::Applied, false));
        }

        match classify_install(result.code) {
            InstallVerdict::PendingReboot => Ok((ResourceChange::Applied, true)),
            InstallVerdict::AlreadyInstalled => Ok((ResourceChange::AlreadyCorrect, false)),
            InstallVerdict::Refused(reason) => Err(anyhow::anyhow!(reason)),
            InstallVerdict::RetryWithoutScope | InstallVerdict::Failed => {
                let status = match result.code {
                    Some(code) if code < 0 => format!("exit {code}, {code:#010X}"),
                    Some(code) => format!("exit {code}"),
                    None => "no exit code".to_string(),
                };
                let reason = format!("winget install failed ({status})");
                let reason = match (result.stdout.trim(), result.stderr.trim()) {
                    ("", "") => reason,
                    ("", text) | (text, "") => format!("{reason}: {text}"),
                    (stdout, stderr) => format!("{reason}: {stdout}\n{stderr}"),
                };
                Err(anyhow::anyhow!(reason))
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/winget.rs"]
mod tests;
