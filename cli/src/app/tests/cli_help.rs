use super::*;

#[test]
fn verify_cli() {
    use clap::builder::styling::Style;

    Cli::command().debug_assert();
    let styles = cli_styles();
    assert_eq!(styles.get_header(), &Style::from(Effects::BOLD));
    assert_eq!(styles.get_usage(), &Style::from(Effects::BOLD));
    assert_eq!(styles.get_literal(), &AnsiColor::Cyan.on_default());
    assert_eq!(styles.get_placeholder(), &Style::from(Effects::DIMMED));
    assert_eq!(styles.get_valid(), &AnsiColor::Green.on_default());
    assert_eq!(styles.get_invalid(), &AnsiColor::Yellow.on_default());
    assert_eq!(
        styles.get_error(),
        &AnsiColor::Red.on_default().effects(Effects::BOLD)
    );
}

#[test]
fn top_level_help_fits_one_screen_and_uses_canonical_commands() {
    use unicode_width::UnicodeWidthStr as _;

    let help = display_output(&["dot", "help"], ErrorKind::DisplayHelp);
    for flag in ["-h", "--help"] {
        assert_eq!(display_output(&["dot", flag], ErrorKind::DisplayHelp), help);
    }
    assert!(help.lines().count() <= 24, "{help}");
    assert!(help.lines().all(|line| line.width() < 80), "{help}");

    let normalized = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for text in [
        "Usage: dot [OPTIONS] [COMMAND] Default command: update",
        "update Sync the repository and apply configuration",
        "remove Remove managed links and integrations",
        "check Validate configuration and repository files",
        "list Find task selectors for --only and --skip",
        "graph Show task dependencies for update, remove, or check",
        "explain Show how a home symlink or system file is managed",
        "log Inspect previous runs and task diagnostics",
        "help Print this message or the help of the given subcommand(s)",
        "dot -n Preview an update",
        "dot -n --only symlinks Preview changes to home symlinks only",
        "dot help update Show all update options",
    ] {
        assert!(
            normalized.contains(text),
            "top-level help should contain {text:?}"
        );
    }
    for hidden in [
        "test       ",
        "--profile",
        "system-file-helper",
        "completions",
    ] {
        assert!(
            !help.contains(hidden),
            "top-level help should omit {hidden:?}"
        );
    }
}

#[test]
fn top_level_help_and_version_preserve_global_color_option() {
    for args in [
        &["dotfiles", "--color", "never", "--help"][..],
        &["dotfiles", "--color=never", "-h"][..],
        &["dotfiles", "--help", "--color", "never"][..],
    ] {
        let help = display_output(args, ErrorKind::DisplayHelp);
        assert!(
            help.contains("Usage: dot [OPTIONS] [COMMAND]"),
            "{args:?} should render top-level help, got:\n{help}"
        );
    }

    for args in [
        &["dotfiles", "--color", "never", "--version"][..],
        &["dotfiles", "--color=never", "-V"][..],
    ] {
        let version = display_output(args, ErrorKind::DisplayVersion);
        assert!(
            version.starts_with("dotfiles "),
            "{args:?} should render top-level version, got:\n{version}"
        );
    }

    for args in [
        &["dotfiles", "--dry-run", "--help"][..],
        &["dotfiles", "--help", "--dry-run", "--verbose"][..],
        &["dotfiles", "--help", "--color"][..],
        &["dotfiles", "-n", "-h"][..],
        &["dotfiles", "-nh"][..],
    ] {
        let update_help = display_output(args, ErrorKind::DisplayHelp);
        assert!(
            update_help.contains("Usage: dot update"),
            "subcommand option {args:?} must still route to update:\n{update_help}"
        );
    }

    for args in [
        &["dotfiles", "--", "--help"][..],
        &["dotfiles", "-", "--help"][..],
    ] {
        let err = Cli::try_parse_from(args)
            .expect_err("non-top-level display args must not show top-level help");
        assert_ne!(err.kind(), ErrorKind::DisplayHelp, "{args:?}: {err}");
    }
}

#[test]
fn mutation_help_explains_package_and_file_preservation_scope() {
    let update = display_output(&["dotfiles", "update", "--help"], ErrorKind::DisplayHelp);
    assert!(
        update.contains("On Arch, installing one can also upgrade the system."),
        "{update}"
    );
    assert!(update.contains("Changes and safety:"), "{update}");
    let remove = display_output(&["dotfiles", "remove", "--help"], ErrorKind::DisplayHelp);
    assert!(
        remove.contains("independent copies of their source contents"),
        "{remove}"
    );
    assert!(
        remove.contains("Also copy configuration to missing home paths"),
        "{remove}"
    );
    assert!(!remove.contains("Materialize"), "{remove}");
}

#[test]
fn update_help_documents_equivalence_and_shared_options() {
    let help = display_output(&["dotfiles", "update", "--help"], ErrorKind::DisplayHelp);
    for text in [
        "Usage: dot update",
        "--dry-run",
        "--only",
        "--with-deps",
        "--no-git-sync",
    ] {
        assert!(help.contains(text), "update help should contain {text:?}");
    }
    assert!(!help.contains("--update-pins"));
}

#[test]
fn execution_help_groups_options_and_explains_side_effects() {
    for name in ["update", "remove", "check"] {
        let help = display_output(&["dotfiles", name, "--help"], ErrorKind::DisplayHelp);
        let mut previous = 0;
        for heading in ["Repository:", "Execution and output:", "Task selection:"] {
            let position = help.find(heading).expect("help heading");
            assert!(position > previous, "{name}: {heading}: {help}");
            previous = position;
        }
        for option in [
            "--profile",
            "--root",
            "--overlay",
            "--verbose",
            "--quiet",
            "--format",
            "-o, --only",
            "-s, --skip",
            "--serial",
        ] {
            assert!(help.contains(option), "{name}: {option}: {help}");
        }
        assert!(
            help.contains("logs") && help.contains("selections"),
            "{name}: {help}"
        );
        if name != "check" {
            assert!(
                help.contains("Startup may check for CLI updates before running tasks"),
                "{name}: {help}"
            );
            assert!(
                help.contains("Dry runs may execute overlay scripts"),
                "{name}: {help}"
            );
        }
    }
}

#[test]
fn standalone_short_flags_and_scoped_help_keep_the_explicit_command() {
    let Command::Check(check_opts) = Cli::try_parse_from(["dotfiles", "-v", "check"])
        .expect("valid short flag before check")
        .command
    else {
        panic!("expected check");
    };
    assert!(check_opts.execution.verbose);
    let Command::Remove(remove_opts) = Cli::try_parse_from(["dotfiles", "-n", "remove"])
        .expect("valid short flag before remove")
        .command
    else {
        panic!("expected remove");
    };
    assert!(remove_opts.dry_run);
    let help = display_output(&["dotfiles", "--dry-run", "--help"], ErrorKind::DisplayHelp);
    assert!(help.contains("Usage: dot update [OPTIONS]"), "{help}");
    assert!(help.contains("--dry-run"), "{help}");
}

#[test]
fn remove_help_states_what_remains() {
    let help = display_output(&["dotfiles", "remove", "--help"], ErrorKind::DisplayHelp);
    assert!(help.contains("Preserves packages, services, registry values"));
    assert!(help.contains("-n, --dry-run"));
    assert!(help.contains("--only <SELECTOR>"));
    assert!(help.contains("--copy-missing"));
    assert!(!help.contains("--with-deps"));
    assert!(!help.contains("--no-git-sync"));
}

#[test]
fn log_help_distinguishes_history_index_from_run_id() {
    let help = display_output(&["dotfiles", "log", "--help"], ErrorKind::DisplayHelp);
    assert!(help.contains("log [OPTIONS] [INDEX]"), "{help}");
    assert!(help.contains("--id <ID>"), "{help}");
}

#[test]
fn help_subcommand_uses_conventional_clap_behavior() {
    let help = display_output(&["dotfiles", "help", "update"], ErrorKind::DisplayHelp);
    assert!(help.contains("Usage: dot update [OPTIONS]"));
}

#[test]
fn system_file_helper_keeps_snapshot_and_paths_as_data() {
    let cli = Cli::parse_from([
        "dotfiles",
        "system-file-helper",
        "--target",
        "/etc/example ' $(false)",
        "--fragment",
        "/repo/system/example",
        "--fragment-hash=-snapshot",
        "--merge",
        "toml",
        "--stage",
        "/etc/private-stage",
    ]);
    let Command::SystemFileHelper(opts) = cli.command else {
        panic!("expected standalone system-file helper");
    };
    assert_eq!(opts.target, std::path::Path::new("/etc/example ' $(false)"));
    assert_eq!(opts.fragment_hash, "-snapshot");
    assert_eq!(opts.merge, "toml");
}
