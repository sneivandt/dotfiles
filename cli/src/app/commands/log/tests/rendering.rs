use super::*;
fn record(context: &str, record: Record) -> String {
    format!(
        "000001 +          10 2026-09-07T10:00:00.000000Z [{context}] [record] {}\n",
        serde_json::to_string(&StoredRecord::new(context, record)).unwrap()
    )
}

#[test]
fn metadata_skips_payload_shapes_and_incomplete_facts_do_not_hide_legacy_lines() {
    let command = r#"000001 +10 stamp [task-a] [record] {"schema":1,"context":"task-a","type":"command","outcome":"output_limit","stdout":{"ignored":[1,2,3]}}"#;
    let metadata = RecordMetadata::from_line(command).unwrap();
    assert_eq!(metadata.kind, "command");
    assert_eq!(metadata.context, "task-a");
    let mut raw = Vec::new();
    write_selected_contents(command, false, true, Some("task-a"), &mut raw).unwrap();
    assert_eq!(raw, command.as_bytes());

    let content = concat!(
        "000001 +10 stamp [task-a] [task_done] retain this outcome\n",
        "000002 +20 stamp [task-a] [record] {\"schema\":1,\"context\":\"task-a\",\"type\":\"task_result\"}\n",
        "000003 +30 stamp [task-a] [task_timing] retain this timing\n",
        "000004 +40 stamp [task-a] [record] {\"schema\":1,\"context\":\"task-a\",\"type\":\"task_duration\"}\n",
    );
    let mut output = Vec::new();
    write_selected_contents(content, true, false, None, &mut output).unwrap();
    assert_eq!(output, content.as_bytes());
}

#[test]
fn matching_diagnostics_without_a_visible_result_suggest_verbose_output() {
    let content = record(
        "task-a",
        Record::TaskStart {
            selector: "example".into(),
            name: "Example".into(),
        },
    ) + "00:00:00.001 [task-a] [debug] waiting for input\n\
         00:00:00.002 [task-b] [info] unrelated\n";
    let selected = |verbose| {
        let mut output = Vec::new();
        write_selected_contents(&content, verbose, false, Some("example"), &mut output).unwrap();
        String::from_utf8(output).unwrap()
    };
    let hint = selected(false);
    assert!(
        hint.contains("example") && hint.contains("--verbose"),
        "{hint}"
    );
    assert!(
        !hint.contains("waiting for input") && !hint.contains("unrelated"),
        "{hint}"
    );

    let verbose = selected(true);
    assert!(verbose.contains("waiting for input"), "{verbose}");
    assert!(
        !verbose.contains("--verbose") && !verbose.contains("unrelated"),
        "{verbose}"
    );
}

#[test]
fn human_log_escapes_nuls_without_changing_raw_output_or_task_selection() {
    let task_key = "Pause\0new.sh";
    let content = record(
        task_key,
        Record::TaskStart {
            selector: "script-pause".into(),
            name: "Pause".into(),
        },
    ) + &record(
        task_key,
        Record::Message {
            event: "warn".into(),
            text: "one\0two".into(),
        },
    ) + "000003 +30 stamp [Pause\0new.sh] [warn] old\0text\n";
    for verbose in [false, true] {
        let mut out = Vec::new();
        write_selected_contents(&content, verbose, false, Some("script-pause"), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains('\0'));
        assert!(
            text.contains(r"one\0two") && text.contains(r"old\0text"),
            "{text}"
        );
    }
    let mut raw = Vec::new();
    write_selected_contents(&content, false, true, Some("script-pause"), &mut raw).unwrap();
    assert_eq!(raw, content.as_bytes());
}

#[test]
fn streamed_logs_preserve_input_and_output_errors() {
    struct BrokenOutput;
    impl std::io::Write for BrokenOutput {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "fixture output failure",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for raw in [false, true] {
        let error = write_selected_contents("legacy record\n", false, raw, None, &mut BrokenOutput)
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert!(format!("{error:#}").contains("fixture output failure"));
    }
    let mut invalid = std::io::Cursor::new(b"valid\n\xff\n");
    let error = write_selected_log(
        &mut invalid,
        false,
        false,
        None,
        StyleChoice::plain(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "reading log index");
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::InvalidData
    );
}

#[test]
fn history_and_stable_selection_survive_newer_runs_and_missing_finish() {
    let tmp = tempfile::tempdir().unwrap();
    let id = "20260907T100000Z-install-1";
    let content = record(
        "main",
        Record::RunStart {
            run_id: id.into(),
            command: "install".into(),
            parent_run_id: Some("parent-id".into()),
        },
    ) + &record(
        "main",
        Record::RunContext {
            profile: "desktop".into(),
            platform: "Linux".into(),
            dry_run: true,
        },
    ) + &record(
        "main",
        Record::RunFinish {
            outcome: RunOutcome::Failed,
            elapsed_us: 1_200_000,
            exit_code: 1,
        },
    );
    write_run(tmp.path(), &format!("{id}.log"), &content);
    write_run(
        tmp.path(),
        "20260907T100001Z-install-2.log",
        &record(
            "main",
            Record::RunStart {
                run_id: "newer".into(),
                command: "install".into(),
                parent_run_id: None,
            },
        ),
    );
    write_run(tmp.path(), "20260906T100000Z-check-3.log", "legacy log\n");
    let listing = capture(
        tmp.path(),
        &LogOpts {
            list: true,
            ..opts()
        },
        false,
    );
    for expected in [
        "failed",
        "unfinished",
        "unknown",
        "desktop",
        "1.2s",
        id,
        "parent-id",
    ] {
        assert!(listing.contains(expected), "missing {expected}: {listing}");
    }
    let selected = capture(
        tmp.path(),
        &LogOpts {
            id: Some(id.into()),
            raw: true,
            ..opts()
        },
        false,
    );
    assert_eq!(selected, content);
    let invalid = run_in_dir(
        tmp.path(),
        &LogOpts {
            id: Some("../not-a-log".into()),
            ..opts()
        },
        false,
        StyleChoice::plain(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(invalid.to_string().contains("No retained run"));
}

#[test]
fn tree_follows_retained_descendants_in_branch_order_and_rejects_cycles() {
    let tmp = tempfile::tempdir().unwrap();
    let root = "20260907T100000Z-update-1";
    let first = "20260907T100001Z-update-2";
    let second = "20260907T100002Z-update-3";
    let nested = "20260907T100003Z-update-4";
    let unrelated = "20260907T100004Z-update-5";
    let write = |id: &str, parent: &str, message: &str| {
        let content = record(
            "main",
            Record::RunStart {
                run_id: id.into(),
                command: "update".into(),
                parent_run_id: Some(parent.into()),
            },
        ) + message;
        write_run(tmp.path(), &format!("{id}.log"), &content);
    };
    write(root, "expired", "root message\n");
    write(first, root, "first message\n");
    write(second, root, "second message\n");
    write(nested, first, "nested failure\n");
    write(unrelated, "expired", "unrelated message\n");

    let selected = LogOpts {
        id: Some(root.into()),
        tree: true,
        ..opts()
    };
    let output = capture(tmp.path(), &selected, false);
    let (outline, logs) = output.split_once("\n\n").unwrap();
    assert_eq!(
        outline,
        format!(
            "{root} · unfinished\n  {first} · unfinished\n    {nested} · unfinished\n  {second} · unfinished"
        )
    );
    assert_eq!(
        logs.lines()
            .filter(|line| !line.is_empty() && !line.starts_with("Run · "))
            .collect::<Vec<_>>(),
        [
            "root message",
            "first message",
            "nested failure",
            "second message"
        ]
    );
    assert!(!output.contains(unrelated), "{output}");

    write(root, nested, "root message\n");
    let mut out = Vec::new();
    let error =
        run_in_dir(tmp.path(), &selected, false, StyleChoice::plain(), &mut out).unwrap_err();
    assert!(error.to_string().contains("Cycle"), "{error}");
    assert!(out.is_empty());
}

#[test]
fn run_list_aligns_profile_size_and_parent_columns_and_styles_outcomes() {
    let tmp = tempfile::tempdir().unwrap();
    let long_id = "20260907T100001Z-update-2";
    let short_id = "20260907T100000Z-check-1";
    let first = record(
        "main",
        Record::RunStart {
            run_id: long_id.into(),
            command: "update".into(),
            parent_run_id: Some("parent-a".into()),
        },
    ) + &record(
        "main",
        Record::RunContext {
            profile: "workstation".into(),
            platform: "Linux".into(),
            dry_run: false,
        },
    ) + &record(
        "main",
        Record::RunFinish {
            outcome: RunOutcome::Succeeded,
            elapsed_us: 2_500_000,
            exit_code: 0,
        },
    );
    let second = record(
        "main",
        Record::RunStart {
            run_id: short_id.into(),
            command: "check".into(),
            parent_run_id: None,
        },
    ) + &record(
        "main",
        Record::RunContext {
            profile: "base".into(),
            platform: "Linux".into(),
            dry_run: false,
        },
    ) + &record(
        "main",
        Record::RunFinish {
            outcome: RunOutcome::Failed,
            elapsed_us: 400_000,
            exit_code: 1,
        },
    );
    write_run(tmp.path(), &format!("{long_id}.log"), &first);
    write_run(tmp.path(), &format!("{short_id}.log"), &second);

    let list_opts = LogOpts {
        list: true,
        ..opts()
    };
    let plain = capture_with_style(tmp.path(), &list_opts, false, StyleChoice::plain());
    let lines: Vec<&str> = plain.lines().collect();
    assert_eq!(lines.len(), 3, "{plain}");
    let parent_col = lines[0].find("Parent").unwrap();
    assert_eq!(lines[1].find("parent-a"), Some(parent_col), "{plain}");
    assert_eq!(lines[2].rfind('-'), Some(parent_col), "{plain}");

    let colored = capture_with_style(tmp.path(), &list_opts, false, StyleChoice::colored());
    assert!(colored.contains("\x1b[32msucceeded\x1b[0m"), "{colored}");
    assert!(colored.contains("\x1b[31mfailed\x1b[0m"), "{colored}");
    assert!(colored.contains("\x1b[36mupdate\x1b[0m"), "{colored}");
}

#[test]
fn colored_log_styles_task_results_warnings_and_actions() {
    let content = record(
        "main",
        Record::RunFinish {
            outcome: RunOutcome::Failed,
            elapsed_us: 1_200_000,
            exit_code: 1,
        },
    ) + &record(
        "symlinks",
        Record::TaskStart {
            selector: "symlinks".into(),
            name: "Home symlinks".into(),
        },
    ) + &record(
        "symlinks",
        Record::Action {
            verb: "link".into(),
            subject: "~/.bashrc → symlinks/bashrc".into(),
            planned: false,
            message: "link ~/.bashrc → symlinks/bashrc".into(),
        },
    ) + &record(
        "symlinks",
        Record::Message {
            event: "warn".into(),
            text: "backup retained".into(),
        },
    ) + &record(
        "symlinks",
        Record::TaskResult {
            task_id: "symlinks".into(),
            selector: Some("symlinks".into()),
            name: "Home symlinks".into(),
            status: TaskStatus::Changed,
            reason: None,
            actions: crate::infra::logging::ActionCounts::default(),
        },
    );
    let mut out = Vec::new();
    write_selected_log(
        &mut std::io::Cursor::new(content.as_bytes()),
        false,
        false,
        None,
        StyleChoice::colored(),
        &mut out,
    )
    .unwrap();
    let rendered = String::from_utf8(out).unwrap();
    assert!(rendered.contains("\x1b[31mfailed\x1b[0m"), "{rendered}");
    assert!(
        rendered.contains("\x1b[36mlink\x1b[0m ~/.bashrc\x1b[2m → \x1b[0msymlinks/bashrc"),
        "{rendered}"
    );
    assert!(rendered.contains("\x1b[33mWarning\x1b[0m"), "{rendered}");
    assert!(
        rendered.contains("\x1b[1mHome symlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[32mChanged\x1b[0m"),
        "{rendered}"
    );
}

#[test]
fn failed_commands_are_visible_without_verbose_while_successful_stderr_requires_verbose() {
    let command = |outcome: &str, stderr: &str| Record::Command {
        command: "example".into(),
        outcome: outcome.into(),
        exit_code: Some(i32::from(outcome == "failed")),
        elapsed_us: 10,
        stdout: (outcome == "failed").then(|| "first\n  second\n\nlast".into()),
        stderr: Some(stderr.into()),
        stdout_bytes: 20,
        stderr_bytes: stderr.len(),
    };
    let content = record("task-a", command("failed", "cause"))
        + &record(
            "task-b",
            command("succeeded", "POST git-upload-pack (351 bytes)"),
        );

    let mut out = Vec::new();
    write_selected_contents(&content, false, false, None, &mut out).unwrap();
    let output = String::from_utf8(out).unwrap();
    for expected in [
        "task-a · Command · example · failed · exit 1 · ",
        "stdout\nfirst\n  second\n\nlast",
        "stderr\ncause",
    ] {
        assert!(output.contains(expected), "{output}");
    }
    assert!(
        !output.contains("POST git-upload-pack") && !output.contains("task-b"),
        "default log must hide successful command stderr noise: {output}"
    );

    let mut verbose = Vec::new();
    write_selected_contents(&content, true, false, None, &mut verbose).unwrap();
    let verbose = String::from_utf8(verbose).unwrap();
    assert!(
        verbose.contains("POST git-upload-pack (351 bytes)"),
        "{verbose}"
    );
    assert!(verbose.contains("stdout · 20 bytes omitted"), "{verbose}");
    assert!(
        verbose.contains("[command] example · succeeded · exit 0 · "),
        "{verbose}"
    );

    let mut selected = Vec::new();
    write_selected_contents(&content, false, false, Some("task-a"), &mut selected).unwrap();
    let selected = String::from_utf8(selected).unwrap();
    assert!(selected.contains("cause"));
    assert!(!selected.contains("POST git-upload-pack"));
}

#[test]
fn readable_command_output_reports_omitted_bytes_and_hides_empty_streams() {
    let command = |stdout: Option<&str>, stdout_bytes| Record::Command {
        command: "fixture-command".into(),
        outcome: "failed".into(),
        exit_code: Some(1),
        elapsed_us: 10,
        stdout: stdout.map(str::to_string),
        stderr: Some(String::new()),
        stdout_bytes,
        stderr_bytes: 0,
    };
    for (record_value, lines) in [
        (command(Some("a: b"), 4), "\nstdout\na: b"),
        (command(None, 4), "\nstdout · 4 bytes omitted"),
        (command(None, 0), ""),
        (command(Some(""), 0), ""),
    ] {
        let content = record("fixture-task", record_value);
        let mut output = Vec::new();
        write_selected_contents(&content, false, false, None, &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("fixture-command"), "{output}");
        assert!(!output.contains("stderr"), "{output}");
        assert_eq!(
            output.trim_end().split_once('\n').map(|(_, text)| text),
            lines.strip_prefix('\n'),
            "{output}"
        );
    }
}

#[test]
fn task_selector_resolves_diagnostics_before_a_result_is_recorded() {
    let content = record(
        "internal-id",
        Record::TaskStart {
            selector: "repository".into(),
            name: "Dotfiles repository".into(),
        },
    ) + "000002 +10 stamp [internal-id] [debug] fetching upstream\n"
        + "000003 +11 stamp [another-task] [warn] unrelated\n";
    for selector in ["repository", "internal-id"] {
        let mut out = Vec::new();
        write_selected_contents(&content, true, false, Some(selector), &mut out).unwrap();
        let output = String::from_utf8(out).unwrap();
        assert!(
            output.contains("[task_start] Dotfiles repository"),
            "{output}"
        );
        assert!(output.contains("fetching upstream"), "{output}");
        assert!(!output.contains("unrelated"), "{output}");
    }
}

#[test]
fn normal_view_hides_plumbing_and_verbose_deduplicates_legacy_facts() {
    use std::fmt::Write as _;
    let mut content = String::new();
    for event in [
        "stage",
        "task_start",
        "task_wait",
        "resource_check",
        "debug",
        "trace",
        "summary",
    ] {
        writeln!(
            content,
            "000001 +10 stamp [task-a] [{event}] plumbing-{event}"
        )
        .unwrap();
    }
    for event in ["task_done", "task_skip", "task_timing"] {
        writeln!(
            content,
            "000001 +10 stamp [task-a] [{event}] duplicate-{event}"
        )
        .unwrap();
    }
    content.push_str(&record(
        "task-a",
        Record::TaskResult {
            task_id: "task-a".into(),
            selector: Some("demo".into()),
            name: "Demo task".into(),
            status: TaskStatus::Changed,
            reason: Some("changed fixture".into()),
            actions: crate::infra::logging::ActionCounts::default(),
        },
    ));
    content.push_str(&record(
        "task-a",
        Record::TaskDuration {
            task_id: "task-a".into(),
            elapsed_us: 1_000_000,
        },
    ));
    content.push_str("000001 +10 stamp [legacy] [task_done] legacy-outcome\n");
    content.push_str("000001 +10 stamp [main] [record] {\"schema\":99,\"type\":\"future\"}\n");
    for verbose in [false, true] {
        let mut out = Vec::new();
        write_selected_contents(&content, verbose, false, None, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains("Demo task · Changed · changed fixture"));
        assert!(out.contains("legacy-outcome"));
        assert!(out.contains("future"), "unknown records remain readable");
        assert!(!out.contains("duplicate-"));
        assert_eq!(out.contains("plumbing-"), verbose);
        assert_eq!(out.matches("[task_timing]").count(), usize::from(verbose));
    }
    let mut raw = Vec::new();
    write_selected_contents(&content, false, true, None, &mut raw).unwrap();
    assert_eq!(String::from_utf8(raw).unwrap(), content);
    let mut selected = Vec::new();
    write_selected_contents(&content, false, false, Some("demo"), &mut selected).unwrap();
    let selected = String::from_utf8(selected).unwrap();
    assert!(selected.contains("Demo task"));
    assert!(!selected.contains("legacy-outcome"));
}

#[test]
fn nonzero_probe_diagnostics_require_verbose_even_with_stderr() {
    for stderr in ["", "probe warning"] {
        let record = || Record::Command {
            command: "fixture-probe".into(),
            outcome: "nonzero_exit".into(),
            exit_code: Some(1),
            elapsed_us: 100,
            stdout: Some("disabled\n".into()),
            stderr: Some(stderr.into()),
            stdout_bytes: 9,
            stderr_bytes: stderr.len(),
        };
        assert!(
            render_record(record(), false, StyleChoice::plain()).is_none(),
            "unchecked probe should be hidden in default log (stderr={stderr:?})"
        );
        let (_, verbose) = render_record(record(), true, StyleChoice::plain()).unwrap();
        assert!(verbose.contains("nonzero exit (unchecked) · exit 1 · "));
        assert!(verbose.contains("disabled\n"));
        if !stderr.is_empty() {
            assert!(verbose.contains(stderr), "{verbose}");
        }
    }
}

#[test]
fn scope_records_are_readable_with_legacy_context_records() {
    let old = "000001 +10 stamp [main] [record] {\"schema\":1,\"context\":\"main\",\"type\":\"run_context\",\"profile\":\"desktop\",\"platform\":\"Linux\",\"dry_run\":true}\n";
    let content = old.to_owned()
        + &record(
            "main",
            Record::RunScope {
                only: vec!["symlinks".into()],
                skip: vec!["packages".into()],
                with_deps: true,
                no_repo_update: true,
            },
        );
    let mut out = Vec::new();
    write_selected_contents(&content, false, false, None, &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("Configuration · desktop profile · Linux · dry run"),
        "{out}"
    );
    assert!(out.contains("Selection · symlinks · excluding packages · including dependencies · repository sync disabled"), "{out}");
    let mut verbose = Vec::new();
    write_selected_contents(&content, true, false, None, &mut verbose).unwrap();
    let verbose = String::from_utf8(verbose).unwrap();
    assert!(verbose.contains("[run_context] desktop profile · Linux · dry run"));
    assert!(verbose.contains("[run_scope] symlinks · excluding packages · including dependencies · repository sync disabled"));
}

#[test]
fn task_selector_resolves_to_the_stored_stable_identity() {
    let task_id = "dotfiles_cli::domains::files::symlinks::InstallSymlinks";
    let content = record(
        task_id,
        Record::Message {
            event: "info".into(),
            text: "selected detail".into(),
        },
    ) + &record(
        task_id,
        Record::TaskResult {
            task_id: task_id.into(),
            selector: Some("symlinks".into()),
            name: "Home symlinks".into(),
            status: TaskStatus::Changed,
            reason: None,
            actions: crate::infra::logging::ActionCounts::default(),
        },
    ) + &record(
        "other-task",
        Record::Message {
            event: "info".into(),
            text: "other detail".into(),
        },
    );
    let mut selected = Vec::new();
    write_selected_contents(&content, false, false, Some("symlinks"), &mut selected).unwrap();
    let selected = String::from_utf8(selected).unwrap();
    assert!(selected.contains("selected detail"), "{selected}");
    assert!(selected.contains("Home symlinks"), "{selected}");
    assert!(!selected.contains("other detail"), "{selected}");
    assert!(!selected.contains(task_id), "{selected}");
    assert!(!selected.contains("000001 +"), "{selected}");
    assert!(
        selected.contains("Home symlinks · selected detail"),
        "{selected}"
    );

    let mut verbose = Vec::new();
    write_selected_contents(&content, true, false, Some("symlinks"), &mut verbose).unwrap();
    let verbose = String::from_utf8(verbose).unwrap();
    assert!(verbose.contains(task_id), "{verbose}");
    assert!(verbose.contains("000001 +"), "{verbose}");
}

#[test]
fn human_task_states_do_not_rewrite_raw_records() {
    for (status, label) in [
        (TaskStatus::Ok, "Unchanged"),
        (TaskStatus::DryRun, "Planned"),
        (TaskStatus::NotApplicable, "Not applicable"),
        (TaskStatus::Blocked, "Blocked"),
        (TaskStatus::Interrupted, "Interrupted"),
    ] {
        let contents = record(
            "task",
            Record::TaskResult {
                task_id: "task".into(),
                selector: None,
                name: "Example".into(),
                status,
                reason: Some("original reason".into()),
                actions: crate::infra::logging::ActionCounts::default(),
            },
        );
        let mut human = Vec::new();
        write_selected_contents(&contents, false, false, None, &mut human).unwrap();
        assert!(
            String::from_utf8(human)
                .unwrap()
                .contains(&format!("Example · {label} · original reason"))
        );
        let mut raw = Vec::new();
        write_selected_contents(&contents, false, true, None, &mut raw).unwrap();
        assert_eq!(String::from_utf8(raw).unwrap(), contents);
    }
}

#[test]
fn only_bare_results_with_an_already_visible_plan_are_redundant() {
    let result = |task: &str, status, reason: Option<&str>| {
        record(
            task,
            Record::TaskResult {
                task_id: task.into(),
                selector: None,
                name: task.into(),
                status,
                reason: reason.map(str::to_owned),
                actions: crate::infra::logging::ActionCounts::default(),
            },
        )
    };
    let contents = concat!(
        "000001 +10 now [a] [dry_run] link example\n",
        "000002 +20 now [b] [warn] check path: missing\n",
        "000003 +30 now [c] [dry_run] update example\n",
        "000004 +40 now [d] [dry_run] install example\n",
    )
    .to_owned()
        + &result("b", TaskStatus::DryRun, None)
        + &result("c", TaskStatus::DryRun, Some("requires restart"))
        + &result("d", TaskStatus::Failed, None)
        + &result("a", TaskStatus::DryRun, None);
    let mut output = Vec::new();
    write_selected_contents(&contents, false, false, None, &mut output).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        concat!(
            "a · Planned · link example\n",
            "b · Warning · check path: missing\n",
            "c · Planned · update example\n",
            "d · Planned · install example\n",
            "b · Planned\n",
            "c · Planned · requires restart\n",
            "d · Failed\n",
        )
    );
}

#[test]
fn readable_logs_name_unfinished_tasks_and_plans_without_storage_metadata() {
    let task = "dotfiles_cli::example::PendingTask";
    let contents =
        "# Dotfiles test\n# Columns: seq | elapsed_us | wall_utc | context | event | message\n"
            .to_owned()
            + &record(
                task,
                Record::Message {
                    event: "task_start".into(),
                    text: "Pending work".into(),
                },
            )
            + &record(
                task,
                Record::Action {
                    verb: "link".into(),
                    subject: "example".into(),
                    planned: true,
                    message: "link example".into(),
                },
            )
            + &record(
                task,
                Record::Message {
                    event: "warn".into(),
                    text: "fixture warning\nsecond line".into(),
                },
            )
            + &format!(
                "000002 +20 now [{task}] [info] ordinary message\n\
                     000003 +30 now [{task}] [warn] ordinary warning\n  continuation\n"
            );
    let mut output = Vec::new();
    write_selected_contents(&contents, false, false, None, &mut output).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "# Dotfiles test\n\nPending work · Planned · link example\nPending work · Warning · fixture warning\nsecond line\nPending work · ordinary message\nPending work · Warning · ordinary warning\n  continuation\n",
    );
    let mut raw = Vec::new();
    write_selected_contents(&contents, false, true, None, &mut raw).unwrap();
    assert_eq!(raw, contents.as_bytes());
}

fn sample_full_run_log() -> String {
    "# Dotfiles v1 2026-09-07T10:00:00.000000Z\n".to_owned()
        + &record(
            "main",
            Record::RunStart {
                run_id: "run-1".into(),
                command: "update".into(),
                parent_run_id: None,
            },
        )
        + &record(
            "main",
            Record::RunScope {
                only: Vec::new(),
                skip: Vec::new(),
                with_deps: false,
                no_repo_update: false,
            },
        )
        + &record(
            "main",
            Record::Message {
                event: "startup".into(),
                text: "Update · desktop profile · Linux".into(),
            },
        )
        + &record(
            "git",
            Record::TaskResult {
                task_id: "git".into(),
                selector: Some("git".into()),
                name: "Global Git settings".into(),
                status: TaskStatus::NotApplicable,
                reason: Some("no Git settings".into()),
                actions: crate::infra::logging::ActionCounts::default(),
            },
        )
        + &record(
            "symlinks",
            Record::TaskResult {
                task_id: "symlinks".into(),
                selector: Some("symlinks".into()),
                name: "Home symlinks".into(),
                status: TaskStatus::Ok,
                reason: None,
                actions: crate::infra::logging::ActionCounts::default(),
            },
        )
        + &record(
            "perms",
            Record::TaskResult {
                task_id: "perms".into(),
                selector: Some("perms".into()),
                name: "File permissions".into(),
                status: TaskStatus::Changed,
                reason: Some("2 changed".into()),
                actions: crate::infra::logging::ActionCounts::default(),
            },
        )
        + &record(
            "main",
            Record::Message {
                event: "info".into(),
                text: "Tasks · 1 changed · 1 unchanged".into(),
            },
        )
        + &record(
            "main",
            Record::RunFinish {
                outcome: RunOutcome::Succeeded,
                elapsed_us: 1_500_000,
                exit_code: 0,
            },
        )
}

#[test]
fn non_verbose_logs_separate_header_body_and_footer_and_dim_unchanged_rows() {
    let content = sample_full_run_log();

    let mut plain = Vec::new();
    write_selected_contents(&content, false, false, None, &mut plain).unwrap();
    assert_eq!(
        String::from_utf8(plain).unwrap(),
        concat!(
            "# Dotfiles v1 2026-09-07T10:00:00.000000Z\n",
            "Run · update · run-1\n",
            "Selection · all tasks\n",
            "Update · desktop profile · Linux\n",
            "\n",
            "Global Git settings · Not applicable · no Git settings\n",
            "Home symlinks · Unchanged\n",
            "File permissions · Changed · 2 changed\n",
            "\n",
            "Tasks · 1 changed · 1 unchanged\n",
            "Result · succeeded · 1.5s · exit 0\n",
        )
    );

    let mut colored = Vec::new();
    write_selected_log(
        &mut std::io::Cursor::new(content.as_bytes()),
        false,
        false,
        None,
        StyleChoice::colored(),
        &mut colored,
    )
    .unwrap();
    let colored = String::from_utf8(colored).unwrap();
    assert!(
        colored.starts_with("\x1b[2m# Dotfiles v1 2026-09-07T10:00:00.000000Z\x1b[0m\n"),
        "{colored}"
    );
    assert!(
        colored.contains("\x1b[2mGlobal Git settings · Not applicable · no Git settings\x1b[0m\n"),
        "{colored}"
    );
    assert!(
        colored.contains("\x1b[2mHome symlinks · Unchanged\x1b[0m\n"),
        "{colored}"
    );
    assert!(
        colored.contains("\x1b[1mFile permissions\x1b[0m\x1b[2m · \x1b[0m\x1b[32mChanged\x1b[0m"),
        "{colored}"
    );
    assert!(
        colored.contains("\n\n\x1b[2mTasks\x1b[0m\x1b[2m · \x1b[0m\x1b[32m1 changed\x1b[0m\x1b[2m · \x1b[0m\x1b[2m1 unchanged\x1b[0m\n"),
        "{colored}"
    );

    let mut verbose_colored = Vec::new();
    write_selected_log(
        &mut std::io::Cursor::new(content.as_bytes()),
        true,
        false,
        None,
        StyleChoice::colored(),
        &mut verbose_colored,
    )
    .unwrap();
    let verbose_colored = String::from_utf8(verbose_colored).unwrap();
    assert!(
        verbose_colored.starts_with("# Dotfiles v1 2026-09-07T10:00:00.000000Z\n"),
        "{verbose_colored}"
    );
    assert!(
        !verbose_colored.contains("\n\n"),
        "verbose view must stay dense without section blank lines: {verbose_colored}"
    );
}

#[test]
fn section_breaks_handle_legacy_text_and_unrecognized_lines_without_dimming_body() {
    let legacy = concat!(
        "# Dotfiles legacy\n",
        "000001 +10 now [main] [startup] Update · base\n",
        "000002 +20 now [task] [info] did work\n",
        "000003 +30 now [main] [info] Tasks · 1 unchanged\n",
    );
    let mut legacy_out = Vec::new();
    write_selected_contents(legacy, false, false, None, &mut legacy_out).unwrap();
    assert_eq!(
        String::from_utf8(legacy_out).unwrap(),
        "# Dotfiles legacy\nUpdate · base\n\ntask · did work\n\nTasks · 1 unchanged\n"
    );

    let mixed = "# Dotfiles test\nlegacy plain line\n".to_owned()
        + &record(
            "main",
            Record::RunFinish {
                outcome: RunOutcome::Succeeded,
                elapsed_us: 100_000,
                exit_code: 0,
            },
        );
    let mut mixed_colored = Vec::new();
    write_selected_log(
        &mut std::io::Cursor::new(mixed.as_bytes()),
        false,
        false,
        None,
        StyleChoice::colored(),
        &mut mixed_colored,
    )
    .unwrap();
    let mixed_colored = String::from_utf8(mixed_colored).unwrap();
    assert!(
        mixed_colored.starts_with("\x1b[2m# Dotfiles test\x1b[0m\n\nlegacy plain line\n\n"),
        "{mixed_colored}"
    );

    let mut mixed_verbose = Vec::new();
    write_selected_contents(&mixed, true, false, None, &mut mixed_verbose).unwrap();
    assert!(
        !String::from_utf8(mixed_verbose).unwrap().contains("\n\n"),
        "verbose mode must not insert breaks around unrecognized lines"
    );
}

#[test]
fn unknown_schema_and_malformed_records_remain_visible() {
    let content =
        "000001 +10 now [task] [record] {\"schema\":99}\n000002 +20 now [task] [record] {broken\n";
    let mut output = Vec::new();
    write_selected_contents(content, false, false, None, &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), content);
    assert!(
        StoredRecord::from_line("000001 +10 now [task] [info] quoted [record] {\"schema\":1}")
            .is_none()
    );
}
