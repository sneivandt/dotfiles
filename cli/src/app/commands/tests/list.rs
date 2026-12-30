use super::*;
use crate::domains::overlay::config::scripts::ScriptEntry;
use crate::engine::{Context, Task, TaskMeta, TaskResult};
use crate::infra::platform::Os;
use crate::test_helpers::{empty_config, test_task};
use std::collections::HashSet;
use std::path::PathBuf;

test_task! {
    VisibleTask {
        name: "Visible task",
        selector: "visible",
    }
    InternalTask {
        name: "Internal task",
        selector: "internal",
        visibility: TaskVisibility::Internal,
    }
    DependentTask {
        name: "Dependent task",
        selector: "dependent",
    }
}

fn graph_fixture_tasks() -> Vec<RegisteredTask> {
    vec![
        RegisteredTask::new(DependentTask)
            .requires::<VisibleTask>()
            .after::<InternalTask>(),
        RegisteredTask::new(InternalTask),
        RegisteredTask::new(VisibleTask),
    ]
}

#[test]
fn discovery_filters_only_proven_inapplicability() {
    let store = ConfigStore::from_config(empty_config(PathBuf::from("/fixture")));
    for platform in [
        Platform::new(Os::Linux, true),
        Platform::new(Os::Linux, false),
        Platform::new(Os::Windows, false),
    ] {
        let listings = collect_listings(&store, Some((platform, false))).unwrap();
        let visible = |selector: &str| listings.iter().any(|row| row.selector == selector);
        for selector in [
            "registry",
            "permissions",
            "packages",
            "aur",
            "system-files",
            "systemd",
            "login-shell",
            "vscode",
            "agent-settings",
            "symlinks",
            "symlink-sources",
        ] {
            assert!(!visible(selector), "{selector} on {platform}");
        }
        for selector in [
            "apm",
            "repo",
            "git",
            "git-hooks",
            "launcher",
            "path",
            "apm-plugins",
            "config-files",
            "diagnostics",
        ] {
            assert!(
                visible(selector),
                "uncertain or unconditional {selector} on {platform}"
            );
        }
        assert_eq!(visible("developer-mode"), platform.is_windows());
        assert_eq!(visible("paru"), platform.uses_pacman());
        for selector in ["recipes", "recipe-versions"] {
            assert_eq!(
                visible(selector),
                platform.supports_aur(),
                "{selector} requires AUR support on {platform}"
            );
        }
    }
}

#[test]
fn discovery_selects_configured_work_by_platform_and_ci_policy() {
    use crate::domains::files::config::chmod::ChmodEntry;
    use crate::domains::packages::config::packages::Package;
    use crate::domains::shell::config::LoginShell;

    let arch = Platform::new(Os::Linux, true);
    let linux = Platform::new(Os::Linux, false);
    let windows = Platform::new(Os::Windows, false);
    for (platform, kinds, is_ci, expected) in [
        (
            arch,
            &[true][..],
            false,
            &["aur", "login-shell", "permissions"][..],
        ),
        (
            arch,
            &[false],
            false,
            &["login-shell", "packages", "permissions"],
        ),
        (
            arch,
            &[true, false],
            true,
            &["aur", "packages", "permissions"],
        ),
        (
            linux,
            &[false, true],
            false,
            &["login-shell", "packages", "permissions"],
        ),
        (linux, &[true], true, &["permissions"]),
        (windows, &[true, false], false, &["packages"]),
    ] {
        let mut config = empty_config(PathBuf::from("/fixture"));
        config.packages = kinds
            .iter()
            .map(|&is_aur| Package {
                name: if is_aur { "paru-bin" } else { "git" }.into(),
                is_aur,
            })
            .collect();
        config.login_shells.push(LoginShell {
            login: "bash".into(),
        });
        config.chmod.push(ChmodEntry::new("600", "fixture"));
        let store = ConfigStore::from_config(config);
        let listings = collect_listings(&store, Some((platform, is_ci))).unwrap();
        let visible = listings
            .iter()
            .map(|row| row.selector.as_str())
            .filter(|selector| {
                matches!(
                    *selector,
                    "packages" | "aur" | "login-shell" | "permissions"
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            visible, expected,
            "{platform}, AUR flags={kinds:?}, CI={is_ci}"
        );
    }
}

#[test]
fn documented_selectors_match_catalog() {
    let store = ConfigStore::from_config(empty_config(PathBuf::from("/fixture")));
    let actual: HashSet<_> = collect_listings(&store, None)
        .expect("collect static public tasks")
        .into_iter()
        .map(|listing| listing.selector)
        .collect();
    let documented: HashSet<_> =
        include_str!("../../../../../docs/content/reference/task-reference.md")
            .lines()
            .filter_map(|line| {
                line.strip_prefix("| `")?
                    .split_once("` |")
                    .map(|(selector, _)| selector)
                    .filter(|selector| {
                        selector.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                        })
                    })
                    .map(str::to_owned)
            })
            .collect();
    assert_eq!(
        documented, actual,
        "docs/content/reference/task-reference.md must list exactly the public catalog selectors"
    );
}

#[test]
fn task_membership_merges_by_selector() {
    struct Empty;
    impl Task for Empty {
        fn meta(&self) -> TaskMeta<'_> {
            VisibleTask.meta()
        }

        fn applies_to(&self, _platform: Platform, _is_ci: bool) -> bool {
            false
        }

        fn should_run(&self, _ctx: &Context) -> bool {
            panic!("discovery must not assess execution prerequisites")
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("discovery must not execute tasks")
        }
    }
    let scope = Some((Platform::new(Os::Linux, false), false));
    let mut listings = BTreeMap::new();
    let empty = [RegisteredTask::new(Empty)];
    add_tasks(&mut listings, &empty, TaskGraphCommand::Rm, scope).unwrap();
    assert!(!listings["visible"].1);
    add_tasks(
        &mut listings,
        &[RegisteredTask::new(VisibleTask)],
        TaskGraphCommand::Up,
        scope,
    )
    .unwrap();
    add_tasks(&mut listings, &empty, TaskGraphCommand::Rm, scope).unwrap();
    let (listing, applicable) = &listings["visible"];
    assert!(*applicable);
    assert_eq!(command_membership(listing), "up, rm");
}

#[test]
fn apm_lists_install_and_update_membership() {
    let store = ConfigStore::from_config(empty_config(PathBuf::from("/tmp")));
    let listings = collect_listings(&store, None).expect("collect task listings");
    let apm = listings
        .iter()
        .find(|listing| listing.selector == "apm")
        .expect("APM task listing");

    assert_eq!(command_membership(apm), "up");
    let symlinks = listings
        .iter()
        .find(|listing| listing.selector == "symlinks")
        .expect("symlink task listing");
    assert_eq!(command_membership(symlinks), "up, rm");
}

#[test]
fn overlay_script_is_listed_for_uninstall_and_its_graph() {
    let mut config = empty_config(PathBuf::from("/tmp"));
    config.scripts = vec![ScriptEntry {
        name: "Private tools".to_string(),
        path: "scripts/tools.sh".to_string(),
        description: None,
        check_remove: false,
    }];
    config.overlay = Some(PathBuf::from("/tmp/overlay"));
    let store = ConfigStore::from_config(config);
    let listings = collect_listings(&store, None).expect("task discovery");
    let script = listings
        .iter()
        .find(|listing| listing.selector == "script-private-tools")
        .expect("overlay script listing");
    assert_eq!(command_membership(script), "up, rm");
    let defaults = collect_listings(&store, Some((Platform::new(Os::Linux, false), true))).unwrap();
    assert!(
        defaults.contains(script),
        "discovery must not probe the script path"
    );

    assert!(
        listings
            .windows(2)
            .all(|pair| pair[0].selector < pair[1].selector),
        "public selectors must be unique and alphabetical, including overlay scripts"
    );
    for command in [
        TaskGraphCommand::Up,
        TaskGraphCommand::Rm,
        TaskGraphCommand::Check,
    ] {
        let graph = command_tasks(&store, command);
        let expected = graph
            .iter()
            .filter(|task| task.visibility().is_visible())
            .map(RegisteredTask::selector)
            .collect::<HashSet<_>>();
        let listed = listings
            .iter()
            .filter(|listing| listing.commands.contains(&command))
            .map(|listing| listing.selector.as_str())
            .collect::<HashSet<_>>();
        assert_eq!(
            listed, expected,
            "{command:?} membership must match its graph"
        );
    }

    let graph = command_tasks(&store, TaskGraphCommand::Rm);
    assert!(
        graph
            .iter()
            .any(|task| task.selector() == "script-private-tools")
    );
}

#[test]
fn internal_tasks_are_hidden() {
    let tasks = vec![RegisteredTask::new(InternalTask)];
    let mut listings = BTreeMap::new();
    add_tasks(&mut listings, &tasks, TaskGraphCommand::Up, None).expect("task discovery");
    assert!(listings.is_empty());
}

#[test]
fn output_formats_are_stable() {
    let listings = vec![
        TaskListing {
            selector: "git".to_string(),
            task: "Git config".to_string(),
            commands: vec![TaskGraphCommand::Up],
        },
        TaskListing {
            selector: "visible".to_string(),
            task: "Visible task".to_string(),
            commands: vec![TaskGraphCommand::Up],
        },
    ];

    let mut table = Vec::new();
    write_listings(
        &listings,
        DiscoveryFormat::Table,
        StyleChoice::plain(),
        &mut table,
    )
    .expect("table output");
    assert_eq!(
        String::from_utf8(table).unwrap(),
        "Up tasks\nSelector  Task\ngit       Git config\nvisible   Visible task\n"
    );

    let mut colored_table = Vec::new();
    write_listings(
        &listings,
        DiscoveryFormat::Table,
        StyleChoice::colored(),
        &mut colored_table,
    )
    .expect("colored table output");
    assert_eq!(
        String::from_utf8(colored_table).unwrap(),
        "\x1b[1mUp tasks\x1b[0m\n\x1b[2mSelector  Task\x1b[0m\n\x1b[36mgit\x1b[0m       Git config\n\x1b[36mvisible\x1b[0m   Visible task\n"
    );

    let mut plain = Vec::new();
    write_listings(
        &listings,
        DiscoveryFormat::Tsv,
        StyleChoice::plain(),
        &mut plain,
    )
    .expect("plain output");
    assert_eq!(
        String::from_utf8(plain).unwrap(),
        "git\tGit config\tup\nvisible\tVisible task\tup\n"
    );

    let mut json = Vec::new();
    write_listings(
        &listings,
        DiscoveryFormat::Json,
        StyleChoice::plain(),
        &mut json,
    )
    .expect("JSON output");
    let value: serde_json::Value = serde_json::from_slice(&json).expect("valid JSON");
    assert_eq!(
        value,
        serde_json::json!([
            {
                "selector": "git",
                "task": "Git config",
                "commands": ["up"],
            },
            {
                "selector": "visible",
                "task": "Visible task",
                "commands": ["up"],
            },
        ])
    );
}

#[test]
fn table_groups_shared_tasks_under_each_command_alphabetically() {
    let store = ConfigStore::from_config(empty_config(PathBuf::from("/fixture")));
    let listings = collect_listings(&store, None).unwrap();
    let mut output = Vec::new();
    write_table(&listings, StyleChoice::plain(), &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    let mut sections = output.split("\n\n");
    for (command, heading) in [
        (TaskGraphCommand::Up, "Up tasks"),
        (TaskGraphCommand::Rm, "Rm tasks"),
        (TaskGraphCommand::Check, "Check tasks"),
    ] {
        let section = sections.next().unwrap();
        let mut lines = section.lines();
        assert_eq!(lines.next(), Some(heading));
        assert!(lines.next().unwrap().starts_with("Selector"));
        let selectors = lines
            .map(|line| line.split_whitespace().next().unwrap())
            .collect::<Vec<_>>();
        assert!(selectors.windows(2).all(|pair| pair[0] < pair[1]));
        let expected = listings
            .iter()
            .filter(|listing| listing.commands.contains(&command))
            .map(|listing| listing.selector.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            selectors,
            expected,
            "all members of {} must appear",
            command.label()
        );
    }
    assert!(sections.next().is_none());
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("symlinks "))
            .count(),
        2
    );
}

#[test]
fn graph_table_explains_edges_and_keeps_selection_and_internal_nodes_visible() {
    let tasks = graph_fixture_tasks();
    let graph = collect_graph(&tasks, &["dependent".into()], &["visible".into()], false).unwrap();
    let mut output = Vec::new();
    write_graph(
        &graph,
        DiscoveryFormat::Table,
        StyleChoice::plain(),
        &mut output,
    )
    .unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("Dependencies · predecessors first"));
    assert!(output.contains("requires <- must succeed; after <- wait only"));
    assert!(output.contains("dependent [requested]"));
    assert!(output.contains("internal [filtered, internal]"));
    assert!(output.contains("visible [skipped]"));
    assert!(output.contains("\n  requires <- visible\n  after    <- internal\n"));
    assert!(
        !output.contains('\t'),
        "human output must not depend on tab stops"
    );

    let mut colored = Vec::new();
    write_graph(
        &graph,
        DiscoveryFormat::Table,
        StyleChoice::colored(),
        &mut colored,
    )
    .unwrap();
    let colored = String::from_utf8(colored).unwrap();
    assert!(colored.contains("\x1b[36mdependent\x1b[0m"));
    assert!(colored.contains("\x1b[32mrequested\x1b[0m"));
    assert!(colored.contains("\x1b[33mskipped\x1b[0m"));
    assert!(colored.contains("\x1b[2minternal\x1b[0m"));

    let mut plain = Vec::new();
    write_graph(
        &graph,
        DiscoveryFormat::Tsv,
        StyleChoice::plain(),
        &mut plain,
    )
    .unwrap();
    let plain = String::from_utf8(plain).unwrap();
    assert!(plain.lines().all(|line| line.split('\t').count() == 6));
    assert!(plain.contains("visible\tinternal\tfalse\trequested"));
}

#[test]
fn reused_selector_with_a_different_label_is_rejected() {
    struct ConflictingTask;
    impl Task for ConflictingTask {
        fn meta(&self) -> TaskMeta<'_> {
            TaskMeta::new("Different task").with_selector("visible")
        }

        fn run(&self, _ctx: &Context) -> Result<TaskResult> {
            panic!("discovery must not execute tasks");
        }
    }

    let mut listings = BTreeMap::new();
    add_tasks(
        &mut listings,
        &[RegisteredTask::new(VisibleTask)],
        TaskGraphCommand::Up,
        None,
    )
    .unwrap();
    let error = add_tasks(
        &mut listings,
        &[RegisteredTask::new(ConflictingTask)],
        TaskGraphCommand::Check,
        None,
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "task selector 'visible' is shared by 'Visible task' and 'Different task'"
    );
    assert_eq!(listings.len(), 1);
    assert_eq!(listings["visible"].0.commands, [TaskGraphCommand::Up]);
}

#[test]
fn graph_selection_distinguishes_skips_from_filters_and_defaults() {
    let tasks = graph_fixture_tasks();
    for (only, skip, expected) in [
        (
            vec![],
            vec![],
            [
                ("dependent", GraphSelection::Default),
                ("internal", GraphSelection::Default),
                ("visible", GraphSelection::Default),
            ],
        ),
        (
            vec!["dependent".into()],
            vec!["visible".into()],
            [
                ("dependent", GraphSelection::Requested),
                ("internal", GraphSelection::Filtered),
                ("visible", GraphSelection::Skipped),
            ],
        ),
    ] {
        let graph = collect_graph(&tasks, &only, &skip, false).unwrap();
        assert_eq!(graph.len(), expected.len());
        for (selector, selection) in expected {
            assert_eq!(
                graph
                    .iter()
                    .find(|entry| entry.selector == selector)
                    .unwrap()
                    .selection,
                selection,
                "{selector}: only={only:?}, skip={skip:?}"
            );
        }
    }
}

#[test]
fn graph_shows_blocking_and_ordering_edges_in_dependency_order() {
    let tasks = graph_fixture_tasks();
    let graph = collect_graph(&tasks, &["dependent".into()], &[], true).expect("valid task graph");
    let dependent = graph.last().expect("dependent follows its predecessors");
    assert_eq!(dependent.selector, "dependent");
    assert_eq!(dependent.blocking, ["visible"]);
    assert_eq!(dependent.after, ["internal"]);
    assert_eq!(dependent.selection, GraphSelection::Requested);
    assert!(
        graph
            .iter()
            .any(|task| task.selector == "internal" && task.internal)
    );
    assert!(graph.iter().all(|task| {
        task.selector == "dependent" || task.selection == GraphSelection::Dependency
    }));

    let mut output = Vec::new();
    write_graph(
        &graph,
        DiscoveryFormat::Json,
        StyleChoice::plain(),
        &mut output,
    )
    .expect("graph JSON");
    let json: serde_json::Value = serde_json::from_slice(&output).expect("valid JSON");
    assert_eq!(json[2]["blocking"][0], "visible");
}
