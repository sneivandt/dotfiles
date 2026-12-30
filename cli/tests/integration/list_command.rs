//! Read-only command discovery and graph-selection contracts.

use crate::common;

#[test]
fn list_and_graph_display_apm_packages_with_its_selector() {
    let repo = common::IntegrationTestContext::new();
    let home = tempfile::tempdir().unwrap();
    for selector in ["", "apm"] {
        for format in ["json", "tsv", "table"] {
            let mut command =
                common::cli_command(repo.root_path(), home.path(), None, "list", selector);
            if !selector.is_empty() {
                command.args(["--graph", "up"]);
            }
            let output = command.args(["--format", format]).output().unwrap();
            assert!(
                output.status.success(),
                "selector={selector}, format={format}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            if format == "json" {
                let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
                let row = rows.iter().find(|row| row["selector"] == "apm").unwrap();
                assert_eq!(row["task"], "APM packages");
                if !selector.is_empty() {
                    assert_eq!(row["selection"], "requested");
                }
            } else {
                let stdout = String::from_utf8(output.stdout).unwrap();
                assert!(stdout.contains("APM packages"), "{stdout}");
                assert!(
                    stdout
                        .lines()
                        .any(|line| line.split_whitespace().next() == Some("apm")),
                    "{stdout}"
                );
            }
        }
    }
}

#[test]
fn list_hides_empty_configuration_and_all_restores_the_catalog() {
    let repo = common::IntegrationTestContext::new();
    let home = tempfile::tempdir().unwrap();
    for format in ["json", "tsv", "table"] {
        for all in [false, true] {
            let mut command = common::cli_command(repo.root_path(), home.path(), None, "list", "");
            command.args(["--format", format]);
            if all {
                command.arg("--all");
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let selectors: Vec<String> = if format == "json" {
                serde_json::from_slice::<Vec<serde_json::Value>>(&output.stdout)
                    .unwrap()
                    .into_iter()
                    .map(|row| row.get("selector").unwrap().as_str().unwrap().to_owned())
                    .collect()
            } else {
                String::from_utf8(output.stdout)
                    .unwrap()
                    .lines()
                    .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
                    .collect()
            };
            for selector in [
                "packages",
                "symlinks",
                "registry",
                "agent-settings",
                "vscode",
            ] {
                assert_eq!(
                    selectors.iter().any(|value| value == selector),
                    all,
                    "{selector}: {format}, all={all}"
                );
            }
            for selector in ["apm", "launcher", "apm-plugins"] {
                assert!(
                    selectors.iter().any(|value| value == selector),
                    "uncertain or unconditional {selector} must remain visible"
                );
            }
            assert!(!home.path().join("logs").exists());
            assert!(!repo.root_path().join(".git/dotfiles-run.lock").exists());
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn list_hides_system_tasks_in_ci_unless_all_is_requested() {
    let repo = common::TestContextBuilder::new()
        .with_config_file("shell.toml", "[linux]\nlogin = 'bash'\n")
        .with_config_file(
            "systemd-units.toml",
            "[linux]\nunits = ['fixture.service']\n",
        )
        .with_config_file(
            "system-files.toml",
            "[linux]\nfiles = [{ source = 'fixture.toml', merge = 'toml' }]\n",
        )
        .build();
    let home = tempfile::tempdir().unwrap();
    for (is_ci, all) in [(false, false), (true, false), (true, true)] {
        let mut command = common::cli_command(repo.root_path(), home.path(), None, "list", "");
        if is_ci {
            command.env("CI", "");
        } else {
            command.env_remove("CI");
        }
        if all {
            command.arg("--all");
        }
        let output = command.args(["--format", "json"]).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        for selector in ["systemd", "system-files", "login-shell"] {
            assert_eq!(
                rows.iter().any(|row| row["selector"] == selector),
                !is_ci || all,
                "{selector}: CI={is_ci}, all={all}"
            );
        }
    }
}

#[test]
fn list_displays_custom_packages_with_canonical_selectors_and_labels() {
    let repo = common::IntegrationTestContext::new();
    let home = tempfile::tempdir().unwrap();
    let output = common::cli_command(repo.root_path(), home.path(), None, "list", "")
        .args(["--all", "--format", "json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    for (selector, label) in [
        ("recipe-versions", "Recipe versions"),
        ("recipes", "Package recipes"),
    ] {
        let row = rows.iter().find(|row| row["selector"] == selector).unwrap();
        assert_eq!(row["task"], label);
    }
    assert!(!rows.iter().any(|row| {
        row["selector"]
            .as_str()
            .unwrap()
            .starts_with("local-package-")
    }));
}

#[test]
fn list_keeps_configured_work_and_validates_sources_outside_the_profile() {
    let repo = common::TestContextBuilder::new()
        .with_config_file("packages.toml", "[base]\npackages = ['example']\n")
        .with_config_file(
            "vscode-extensions.toml",
            "[base]\nextensions = ['example.extension']\n",
        )
        .with_config_file("symlinks.toml", "[desktop]\nsymlinks = ['example']\n")
        .build();
    let home = tempfile::tempdir().unwrap();
    let output = common::cli_command(repo.root_path(), home.path(), None, "list", "")
        .env("PATH", home.path())
        .args(["--format", "json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let visible = |selector: &str| rows.iter().any(|row| row["selector"] == selector);
    assert!(visible("packages"));
    assert!(!visible("aur"));
    assert!(visible("vscode"));
    assert!(visible("symlink-sources"));
    assert!(!visible("symlinks"));
    assert!(!home.path().join("logs").exists());
}

#[test]
fn graph_dependency_expansion_is_available_only_for_update() {
    let repo = common::IntegrationTestContext::new();
    let home = tempfile::tempdir().unwrap();
    for (graph, selector) in [
        ("up", "symlinks"),
        ("rm", "symlinks"),
        ("check", "diagnostics"),
    ] {
        for with_deps in [false, true] {
            let mut command = common::cli_command(repo.root_path(), home.path(), None, "graph", "");
            command.args([graph, "-o", selector, "--format", "json"]);
            if with_deps {
                command.arg("--with-deps");
            }
            let output = command.output().unwrap();
            let mut legacy =
                common::cli_command(repo.root_path(), home.path(), None, "list", selector);
            legacy.args(["--graph", graph, "--format", "json"]);
            if with_deps {
                legacy.arg("--with-deps");
            }
            let previous = legacy.output().unwrap();
            assert_eq!(output.status, previous.status);
            assert_eq!(output.stdout, previous.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let allowed = graph == "up" || !with_deps;
            assert_eq!(
                output.status.success(),
                allowed,
                "graph={graph}, with_deps={with_deps}: {stderr}"
            );
            if allowed {
                let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
                assert!(
                    rows.iter()
                        .any(|row| row["selector"] == selector && row["selection"] == "requested")
                );
                if graph == "up" && with_deps {
                    assert!(rows.iter().any(|row| row["selection"] == "dependency"));
                }
            } else {
                assert!(
                    stderr.contains("--with-deps is only available for the 'up' graph"),
                    "{stderr}"
                );
            }
            assert!(
                !home.path().join("logs").exists(),
                "listing must not create run logs"
            );
            assert!(
                !repo.root_path().join(".git/dotfiles-run.lock").exists(),
                "listing must not acquire a run lock"
            );
        }
    }
}

#[test]
fn graph_filters_reject_retired_selectors_and_display_names() {
    let repo = common::IntegrationTestContext::new();
    let home = tempfile::tempdir().unwrap();
    for (graph, name) in [
        ("up", "repository"),
        ("up", "file-permissions"),
        ("rm", "Home symlinks"),
        ("check", "config-warnings"),
    ] {
        for flag in ["--only", "--skip"] {
            let output = common::cli_command(repo.root_path(), home.path(), None, "graph", "")
                .args([graph, flag, name])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{graph} {flag} {name}");
            assert!(
                stderr.contains(&format!("{flag} did not match a task selector: '{name}'")),
                "{stderr}"
            );
        }
    }
}

#[test]
fn explain_uses_the_active_overlay_declaration_without_writing_state() {
    let repo = common::TestContextBuilder::new()
        .with_config_file("symlinks.toml", "[base]\nsymlinks = ['other']\n")
        .with_symlink_source_content("other", "public")
        .build();
    let overlay = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(overlay.path().join("conf")).unwrap();
    std::fs::create_dir(overlay.path().join("symlinks")).unwrap();
    let platform = if cfg!(windows) { "windows" } else { "linux" };
    std::fs::write(
        overlay.path().join("conf/symlinks.toml"),
        format!("[base]\nsymlinks = [{{ source = 'fixture', target = '.decoy' }}]\n[base-{platform}]\nsymlinks = [{{ source = 'fixture', target = 'alias/settings' }}]\n"),
    )
    .unwrap();
    std::fs::write(overlay.path().join("symlinks/fixture"), "desired").unwrap();
    let actual = home.path().join("actual");
    let alias = home.path().join("alias");
    std::fs::create_dir(&actual).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&actual, &alias).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    let output = common::cli_command(
        repo.root_path(),
        home.path(),
        Some(overlay.path()),
        "why",
        "",
    )
    .arg(actual.join("settings"))
    .output()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let explain_field = |label: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(label).map(str::trim))
    };
    assert_eq!(explain_field("Profile:"), Some("base"), "{text}");
    assert!(explain_field("Active overlay:").is_some(), "{text}");
    assert!(
        text.contains(&format!("symlinks.toml [base-{platform}]")),
        "{text}"
    );
    assert_eq!(explain_field("Up:"), Some("create managed link"), "{text}");
    assert_eq!(
        explain_field("Rm:"),
        Some("leave target as it is"),
        "{text}"
    );
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 2);
    assert!(!actual.join("settings").exists());
    assert!(!repo.root_path().join(".git/dotfiles-run.lock").exists());
}

#[test]
fn explain_maps_descendants_to_the_overlay_directory_link_before_and_after_install() {
    let repo = common::TestContextBuilder::new()
        .with_config_file("symlinks.toml", "[base]\nsymlinks=['other']\n")
        .with_symlink_source_content("other", "public")
        .build();
    let overlay = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let source = overlay.path().join("symlinks").join("vim");
    let target = home.path().join(".config").join("nvim");
    std::fs::create_dir_all(source.join("lua")).unwrap();
    std::fs::write(source.join("lua/init.lua"), "return {}").unwrap();
    std::fs::create_dir(overlay.path().join("conf")).unwrap();
    std::fs::write(
        overlay.path().join("conf/symlinks.toml"),
        "[base]\nsymlinks=[{source='vim', target='.config/nvim'}]\n",
    )
    .unwrap();
    let explain = |path: &str, format: &str| {
        let output = common::cli_command(
            repo.root_path(),
            home.path(),
            Some(overlay.path()),
            "why",
            "",
        )
        .args(["--format", format, path])
        .output()
        .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let text = explain(".config/nvim/lua/init.lua", "human");
    assert!(
        text.lines()
            .any(|line| line.starts_with("Up/Rm scope:") && line.ends_with("directory link")),
        "{text}"
    );
    assert!(text.contains("create managed link"), "{text}");
    assert!(!target.exists());

    std::fs::create_dir(home.path().join(".config")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &target).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&source, &target).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&explain("~/.config/nvim/lua/init.lua", "json")).unwrap();
    for (key, expected) in [
        ("requested_path", target.join("lua/init.lua")),
        ("requested_source", source.join("lua/init.lua")),
        ("source", source),
        ("target", target),
    ] {
        assert_eq!(std::path::Path::new(json[key].as_str().unwrap()), expected);
    }
    assert_eq!(json["action_scope"], "directory link");
    assert_eq!(json["up"], "already linked");
    assert_eq!(json["rm"], "replace link with an independent copy");
    let exact: serde_json::Value = serde_json::from_str(&explain(".config/nvim", "json")).unwrap();
    assert!(exact.get("requested_source").is_none());
    assert!(exact.get("action_scope").is_none());
}

#[test]
fn explain_limits_descendants_to_directory_components_even_for_inactive_links() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[base]\nsymlinks=['file']\n[desktop]\nsymlinks=['apps/*']\n",
        )
        .with_symlink_source_content("file", "file")
        .with_symlink_source_content("apps/editor/init.lua", "return {}")
        .build();
    let home = tempfile::tempdir().unwrap();
    let explain = |path: &str| {
        common::cli_command(repo.root_path(), home.path(), None, "why", "")
            .args(["--format", "json", path])
            .output()
            .unwrap()
    };
    let inactive = explain(".apps/editor/init.lua");
    assert!(inactive.status.success(), "{inactive:?}");
    let json: serde_json::Value = serde_json::from_slice(&inactive.stdout).unwrap();
    assert_eq!(json["active"], false);
    assert_eq!(json["section"], "desktop");
    assert_eq!(json["action_scope"], "directory link");
    for path in [
        ".apps/editor-old/init.lua",
        ".apps/editor/../unmanaged",
        ".file/child",
    ] {
        let output = explain(path);
        assert!(!output.status.success(), "{path}: {output:?}");
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("no configured symlink manages")
        );
    }
}

#[test]
fn explain_rechecks_aliases_and_rejects_collisions_after_a_match() {
    #[cfg(unix)]
    use std::os::unix::fs::{symlink as link_dir, symlink as link_file};
    #[cfg(windows)]
    use std::os::windows::fs::{symlink_dir as link_dir, symlink_file as link_file};

    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[base]\nsymlinks=['fixture', {source='fixture', target='alias/item'}, \
             {source='fixture', target='second/item'}]\n",
        )
        .with_symlink_source_content("fixture", "desired")
        .build();
    let home = tempfile::tempdir().unwrap();
    let first = home.path().join("first");
    let second = home.path().join("second");
    let alias = home.path().join("alias");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    link_dir(&first, &alias).unwrap();
    let explain = |path: &str| {
        common::cli_command(repo.root_path(), home.path(), None, "why", "")
            .arg(path)
            .output()
            .unwrap()
    };
    let matched = explain("first/item");
    assert!(matched.status.success(), "{matched:?}");
    let text = String::from_utf8(matched.stdout).unwrap();
    let target = text
        .lines()
        .find_map(|line| line.strip_prefix("Target:").map(str::trim));
    assert_eq!(
        target.map(std::path::Path::new),
        Some(alias.join("item").as_path()),
        "{text}"
    );

    // The last component names the entry itself, not the thing it points at.
    std::fs::write(home.path().join(".fixture"), "existing file").unwrap();
    link_file(home.path().join(".fixture"), home.path().join("leaf")).unwrap();
    let unknown = explain("leaf");
    assert!(!unknown.status.success());
    assert!(
        String::from_utf8(unknown.stderr)
            .unwrap()
            .contains("no configured symlink manages")
    );

    std::fs::rename(&alias, home.path().join("old-alias")).unwrap();
    link_dir(&second, &alias).unwrap();
    let collision = explain(".fixture");
    assert!(!collision.status.success());
    assert!(collision.stdout.is_empty(), "{collision:?}");
    assert!(
        String::from_utf8(collision.stderr)
            .unwrap()
            .contains("symlink target collision")
    );
}

#[test]
fn explain_reports_install_config_home_guard_but_still_explains_removal() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[base]\nsymlinks=['config/probe','other']\n",
        )
        .with_symlink_source_content("config/probe", "config")
        .with_symlink_source_content("other", "other")
        .build();
    let home = tempfile::tempdir().unwrap();
    let source = repo.root_path().join("symlinks/other");
    let target = home.path().join(".other");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &target).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&source, &target).unwrap();

    // The guard covers the whole install task, not just paths under .config.
    for (path, removal) in [
        (".other", "replace link with an independent copy"),
        (".config/probe", "leave target as it is"),
    ] {
        let result = common::cli_command(repo.root_path(), home.path(), None, "why", "")
            .env("XDG_CONFIG_HOME", home.path().join("elsewhere"))
            .arg(path)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let text = String::from_utf8(result.stdout).unwrap();
        let field = |label: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(label).map(str::trim))
        };
        assert!(
            field("Up:")
                .is_some_and(|value| value.starts_with("blocked (symlink.unsupported-config-home:")),
            "{text}"
        );
        assert_eq!(field("Rm:"), Some(removal), "{text}");
    }
    assert_eq!(std::fs::read_link(target).unwrap(), source);
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
}

#[test]
fn explain_supports_json_permissions_inactive_symlinks_and_system_files() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[base]\nsymlinks=['secret']\n[desktop]\nsymlinks=['absent/*', 'desktop-only']\n",
        )
        .with_config_file(
            "chmod.toml",
            "[base]\npermissions=[{mode='600', path='.secret'}]\n",
        )
        .with_config_file(
            "system-files.toml",
            "[desktop]\nfiles=[{source='probe.conf', target='/etc/dotfiles-explain-probe.conf', merge='create-only'}]\n",
        )
        .with_symlink_source_content("secret", "top-secret")
        .with_symlink_source_content("desktop-only", "desktop")
        .build();
    let sys_dir = repo.root_path().join("system");
    std::fs::create_dir_all(&sys_dir).unwrap();
    std::fs::write(sys_dir.join("probe.conf"), "probe=1\n").unwrap();
    let home = tempfile::tempdir().unwrap();

    // Active symlink with chmod permission in JSON format
    let active = common::cli_command(repo.root_path(), home.path(), None, "why", "")
        .args(["--format", "json", ".secret"])
        .output()
        .unwrap();
    assert!(active.status.success(), "{active:?}");
    let json: serde_json::Value = serde_json::from_slice(&active.stdout).unwrap();
    assert_eq!(json["kind"], "symlink");
    assert_eq!(json["active"], true);
    assert_eq!(json["section"], "base");
    assert_eq!(json["permissions"], serde_json::json!(["600"]));

    // An unmatched sibling glob must not hide the inactive link's declaration.
    let inactive = common::cli_command(repo.root_path(), home.path(), None, "why", "")
        .args(["--format", "json", ".desktop-only"])
        .output()
        .unwrap();
    assert!(inactive.status.success(), "{inactive:?}");
    let inactive_json: serde_json::Value = serde_json::from_slice(&inactive.stdout).unwrap();
    assert_eq!(inactive_json["kind"], "symlink");
    assert_eq!(inactive_json["active"], false);
    assert_eq!(inactive_json["section"], "desktop");
    assert_eq!(inactive_json["up"], "inactive for this profile");
    assert_eq!(inactive_json["rm"], "inactive for this profile");
    assert!(inactive_json.get("resolved_target").is_none());
    assert!(inactive_json.get("target_blocked").is_none());

    // Inactive /etc system file
    let sys_out = common::cli_command(repo.root_path(), home.path(), None, "why", "")
        .args(["--format", "json", "/etc/dotfiles-explain-probe.conf"])
        .output()
        .unwrap();
    assert!(sys_out.status.success(), "{sys_out:?}");
    let sys_json: serde_json::Value = serde_json::from_slice(&sys_out.stdout).unwrap();
    assert_eq!(sys_json["kind"], "system-file");
    assert_eq!(sys_json["active"], false);
    assert_eq!(sys_json["section"], "desktop");
    assert_eq!(sys_json["merge_strategy"], "create-only");
    assert_eq!(sys_json["up"], "inactive for this profile");
    assert_eq!(sys_json["rm"], "not removed by dot rm");
}

#[cfg(unix)]
#[test]
fn explain_reports_inactive_glob_inspection_errors_instead_of_claiming_no_match() {
    use std::os::unix::ffi::OsStrExt as _;

    let repo = common::TestContextBuilder::new()
        .with_config_file("symlinks.toml", "[desktop]\nsymlinks=['apps/*']\n")
        .with_symlink_source_content("apps/editor", "fixture")
        .build();
    let apps = repo.root_path().join("symlinks/apps");
    std::fs::write(apps.join(std::ffi::OsStr::from_bytes(b"\xff")), "fixture").unwrap();
    let home = tempfile::tempdir().unwrap();
    let result = common::cli_command(repo.root_path(), home.path(), None, "why", "")
        .arg(".apps/unknown")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("expanding symlink glob 'apps/*'"), "{error}");
}

#[cfg(unix)]
#[test]
fn explain_human_output_identifies_status_permissions_and_active_system_declaration() {
    let repo = common::TestContextBuilder::new()
        .with_config_file(
            "symlinks.toml",
            "[base]\nsymlinks=['secret']\n[desktop]\nsymlinks=[{source='secret', target='alias/desktop-only'}]\n",
        )
        .with_config_file("chmod.toml", "[base]\npermissions=[{mode='600', path='.secret'}]\n")
        .with_config_file(
            "system-files.toml",
            "[base]\nfiles=[{source='decoy.conf', target='/etc/dotfiles-explain-decoy.conf', merge='create-only'}, {source='probe.conf', target='/etc/dotfiles-explain-probe.conf', merge='create-only'}]\n",
        )
        .with_symlink_source_content("secret", "content")
        .build();
    let system_dir = repo.root_path().join("system");
    std::fs::create_dir_all(&system_dir).unwrap();
    for source in ["decoy.conf", "probe.conf"] {
        std::fs::write(system_dir.join(source), "probe=1\n").unwrap();
    }
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("real")).unwrap();
    std::os::unix::fs::symlink("real", home.path().join("alias")).unwrap();

    let explain = |path: &str| {
        let output = common::cli_command(repo.root_path(), home.path(), None, "why", "")
            .args(["--color", "never", path])
            .output()
            .unwrap();
        assert!(output.status.success(), "{path}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let active = explain(".secret");
    assert!(
        active.lines().any(|line| line
            .strip_prefix("Permissions:")
            .is_some_and(|value| value.trim() == "600")),
        "{active}"
    );
    assert!(!active.contains("Status:"), "{active}");

    let inactive = explain("real/desktop-only");
    assert!(
        inactive
            .lines()
            .any(|line| line.starts_with("Status:") && line.contains("inactive")),
        "{inactive}"
    );
    assert!(!inactive.contains("Permissions:"), "{inactive}");

    let system = explain("/etc/dotfiles-explain-probe.conf");
    assert!(
        system
            .lines()
            .any(|line| line.starts_with("Source:") && line.ends_with("probe.conf")),
        "{system}"
    );
    assert!(
        system
            .lines()
            .any(|line| line.starts_with("Declaration:") && line.ends_with("[base]")),
        "{system}"
    );
}
