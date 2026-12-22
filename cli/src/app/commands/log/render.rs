use super::{HashMap, HashSet, Record, Result, StyleChoice, TaskStatus, TextStyle};
use anyhow::Context as _;

// Keep both decoded record payloads and legacy text safe for text tools.
// Raw viewing and task matching use the original bytes and identities.
pub(super) fn write_human_line(out: &mut dyn std::io::Write, line: &str) -> Result<()> {
    if line.contains('\0') {
        writeln!(out, "{}", line.replace('\0', r"\0"))
    } else {
        writeln!(out, "{line}")
    }
    .context("writing log output")
}

pub(super) fn write_rendered_record(
    out: &mut dyn std::io::Write,
    context: &str,
    task_names: &HashMap<String, String>,
    event: &str,
    message: &str,
    original_line: Option<&str>,
    style: StyleChoice,
) -> Result<()> {
    if let Some(line) = original_line {
        let prefix = line
            .split_once(" [record] ")
            .map_or("", |(prefix, _)| prefix);
        let event_badge = style.paint(verbose_event_style(event), &format!("[{event}]"));
        return write_human_line(
            out,
            &format!(
                "{} {event_badge} {message}",
                style.paint(TextStyle::Dim, prefix)
            ),
        );
    }
    let label = match event {
        "run_start" => "Run",
        "run_context" => "Configuration",
        "run_scope" => "Selection",
        "run_finish" | "task_done" | "resource_result" => "Result",
        "warn" | "warn_continuation" => "Warning",
        "error" => "Error",
        "command" => "Command",
        "plan" | "dry_run" => "Planned",
        "task_skip" => "Skipped",
        "info" | "startup" | "action" | "resource_apply" | "resource_remove" | "task_result" => "",
        other => other,
    };
    let mut parts = Vec::new();
    if context != "main" && event != "task_result" {
        let task_name = task_names.get(context).map_or_else(
            || context.rsplit("::").next().unwrap_or(context),
            String::as_str,
        );
        parts.push(style.bold(task_name));
    }
    if !label.is_empty() {
        parts.push(style.paint(label_style(event), label));
    }
    let body = style_record_message(context, event, message, style);
    if parts.is_empty() {
        return write_human_line(out, &body);
    }
    if !body.is_empty() {
        parts.push(body);
    }
    write_human_line(out, &parts.join(&style.separator()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LogSection {
    Header,
    Body,
    Footer,
}

pub(super) fn record_section(context: &str, event: &str, message: &str) -> LogSection {
    match event {
        "run_start" | "run_context" | "run_scope" | "startup" => LogSection::Header,
        "run_finish" => LogSection::Footer,
        "info" if context == "main" && is_summary_totals(message) => LogSection::Footer,
        _ => LogSection::Body,
    }
}

pub(super) fn is_summary_totals(message: &str) -> bool {
    let mut parts = message.split(" · ");
    let head = match parts.next() {
        Some("Failed" | "Interrupted") => parts.next(),
        first => first,
    };
    match head {
        Some("Tasks" | "Checks") => parts.next().is_some(),
        Some("No applicable tasks" | "No checks ran") => true,
        _ => false,
    }
}

fn label_style(event: &str) -> TextStyle {
    match event {
        "warn" | "warn_continuation" | "task_skip" => TextStyle::Yellow,
        "error" => TextStyle::Red,
        "plan" | "dry_run" => TextStyle::Magenta,
        _ => TextStyle::Dim,
    }
}

fn verbose_event_style(event: &str) -> TextStyle {
    match event {
        "action" | "resource_apply" | "resource_remove" => TextStyle::Cyan,
        _ => label_style(event),
    }
}

fn style_record_message(context: &str, event: &str, message: &str, style: StyleChoice) -> String {
    match event {
        "run_finish" => style_run_finish(message, style),
        "startup" | "run_context" => style_dot_separated_header(message, style),
        "action" | "plan" => style_action_message(message, event == "plan", style),
        "info" if context == "main" && is_summary_totals(message) => {
            style_summary_totals(message, style)
        }
        _ => message.to_string(),
    }
}

fn style_summary_totals(message: &str, style: StyleChoice) -> String {
    message
        .split(" · ")
        .map(|part| style_summary_part(part, style))
        .collect::<Vec<_>>()
        .join(&style.separator())
}

fn style_summary_part(part: &str, style: StyleChoice) -> String {
    let tone = match part {
        "Failed" => TextStyle::Red,
        "Interrupted" => TextStyle::Yellow,
        "No applicable tasks" | "No checks ran" => TextStyle::Bold,
        _ => match part.split_once(' ').map(|(_, label)| label) {
            Some("failed") => TextStyle::Red,
            Some("interrupted" | "blocked" | "skipped") => TextStyle::Yellow,
            Some("changed" | "passed") => TextStyle::Green,
            Some("planned") => TextStyle::Magenta,
            _ => TextStyle::Dim,
        },
    };
    style.paint(tone, part)
}

fn style_run_finish(message: &str, style: StyleChoice) -> String {
    let Some((outcome, rest)) = message.split_once(" · ") else {
        return message.to_string();
    };
    let outcome_tone = match outcome {
        "succeeded" => TextStyle::Green,
        "failed" => TextStyle::Red,
        "interrupted" => TextStyle::Yellow,
        _ => TextStyle::Dim,
    };
    format!(
        "{}{}",
        style.paint(outcome_tone, outcome),
        style.paint(TextStyle::Dim, &format!(" · {rest}"))
    )
}

fn style_dot_separated_header(message: &str, style: StyleChoice) -> String {
    let Some((lead, rest)) = message.split_once(" · ") else {
        return message.to_string();
    };
    let mut out = style.bold(lead);
    for part in rest.split(" · ") {
        out.push_str(&style.separator());
        let tone = if part == "dry run" {
            TextStyle::Magenta
        } else {
            TextStyle::Dim
        };
        out.push_str(&style.paint(tone, part));
    }
    out
}

fn style_action_message(message: &str, planned: bool, style: StyleChoice) -> String {
    let Some((verb, rest)) = message.split_once(' ') else {
        return message.to_string();
    };
    let verb_tone = if planned {
        TextStyle::Magenta
    } else {
        TextStyle::Cyan
    };
    let formatted_rest = match rest.split_once(" \u{2192} ") {
        Some((left, right)) => {
            format!("{left}{}{right}", style.paint(TextStyle::Dim, " \u{2192} "))
        }
        None => rest.to_string(),
    };
    format!("{} {formatted_rest}", style.paint(verb_tone, verb))
}

pub(super) fn text_record_parts(line: &str) -> Option<(&str, &str, &str)> {
    let (context, tail) = line.split_once(" [")?.1.split_once("] [")?;
    let (event, message) = tail.split_once("] ")?;
    matches!(
        event,
        "info"
            | "startup"
            | "warn"
            | "warn_continuation"
            | "error"
            | "action"
            | "dry_run"
            | "task_done"
            | "task_skip"
            | "resource_apply"
            | "resource_remove"
            | "resource_result"
    )
    .then_some((context, event, message))
}

/// Plumbing remains available in verbose/raw viewing, including legacy logs.
pub(super) fn diagnostic_event(event: &str) -> bool {
    matches!(
        event,
        "debug"
            | "trace"
            | "stage"
            | "task_wait"
            | "task_start"
            | "task_timing"
            | "resource_check"
            | "summary"
    )
}

pub(super) fn legacy_duplicate(
    line: &str,
    context: Option<&str>,
    results: &HashSet<String>,
    durations: &HashSet<String>,
) -> bool {
    let Some(context) = context else {
        return false;
    };
    match line_event(line) {
        Some("task_done" | "task_skip") => results.contains(context),
        Some("task_timing") => durations.contains(context),
        _ => false,
    }
}

fn style_task_result(
    name: &str,
    status: TaskStatus,
    reason: Option<&str>,
    style: StyleChoice,
) -> String {
    let (label, tone) = match status {
        TaskStatus::Ok => ("Unchanged", TextStyle::Dim),
        TaskStatus::DryRun => ("Planned", TextStyle::Magenta),
        TaskStatus::Changed => ("Changed", TextStyle::Green),
        TaskStatus::Passed => ("Passed", TextStyle::Green),
        TaskStatus::NotApplicable => ("Not applicable", TextStyle::Dim),
        TaskStatus::Skipped => ("Skipped", TextStyle::Yellow),
        TaskStatus::Blocked => ("Blocked", TextStyle::Yellow),
        TaskStatus::Interrupted => ("Interrupted", TextStyle::Yellow),
        TaskStatus::Failed => ("Failed", TextStyle::Red),
    };
    let reason = reason.filter(|text| !text.trim().is_empty());
    if tone == TextStyle::Dim {
        let mut line = format!("{name} · {label}");
        if let Some(reason) = reason {
            line.push_str(" · ");
            line.push_str(reason);
        }
        return style.paint(tone, &line);
    }
    let sep = style.separator();
    let mut line = format!("{}{sep}{}", style.bold(name), style.paint(tone, label));
    if let Some(reason) = reason {
        line.push_str(&sep);
        line.push_str(reason);
    }
    line
}

pub(super) fn render_record(
    record: Record,
    verbose: bool,
    style: StyleChoice,
) -> Option<(String, String)> {
    let rendered = match record {
        Record::RunStart {
            run_id,
            command,
            parent_run_id,
        } => {
            let sep = style.separator();
            let mut line = format!("{command}{sep}{run_id}");
            if let Some(parent) = parent_run_id {
                line.push_str(&sep);
                line.push_str("parent ");
                line.push_str(&parent);
            }
            ("run_start", line)
        }
        Record::RunContext {
            profile,
            platform,
            dry_run,
        } => (
            "run_context",
            format!(
                "{profile} profile · {platform}{}",
                if dry_run { " · dry run" } else { "" }
            ),
        ),
        Record::RunScope {
            only,
            skip,
            with_deps,
            no_repo_update,
        } => (
            "run_scope",
            render_scope(&only, &skip, with_deps, no_repo_update, style),
        ),
        Record::RunFinish {
            outcome,
            elapsed_us,
            exit_code,
        } => (
            "run_finish",
            format!(
                "{} · {} · exit {exit_code}",
                outcome.label(),
                format_duration(elapsed_us)
            ),
        ),
        Record::TaskResult {
            name,
            status,
            reason,
            ..
        } => (
            "task_result",
            style_task_result(&name, status, reason.as_deref(), style),
        ),
        Record::TaskStart { name, .. } if verbose => ("task_start", name),
        Record::TaskDuration { elapsed_us, .. } if verbose => {
            ("task_timing", format_duration(elapsed_us))
        }
        Record::TaskStart { .. } | Record::TaskDuration { .. } => return None,
        Record::Action {
            message, planned, ..
        } => (
            if planned && !verbose {
                "plan"
            } else {
                "action"
            },
            message,
        ),
        Record::Command {
            command,
            outcome,
            exit_code,
            elapsed_us,
            stdout,
            stderr,
            stdout_bytes,
            stderr_bytes,
        } => {
            return render_command(
                &command,
                &outcome,
                exit_code,
                elapsed_us,
                [
                    ("stdout", stdout, stdout_bytes),
                    ("stderr", stderr, stderr_bytes),
                ],
                verbose,
                style,
            );
        }
        Record::Message { event, text } => {
            return (verbose || !diagnostic_event(&event)).then_some((event, text));
        }
    };
    Some((rendered.0.into(), rendered.1))
}

fn render_scope(
    only: &[String],
    skip: &[String],
    with_deps: bool,
    no_repo_update: bool,
    style: StyleChoice,
) -> String {
    let mut scope = vec![selector_list(only, "all tasks")];
    if !skip.is_empty() {
        scope.push(format!("excluding {}", skip.join(", ")));
    }
    if with_deps {
        scope.push("including dependencies".into());
    }
    if no_repo_update {
        scope.push("repository sync disabled".into());
    }
    scope.join(&style.separator())
}

fn selector_list(selectors: &[String], empty: &str) -> String {
    if selectors.is_empty() {
        empty.into()
    } else {
        selectors.join(",")
    }
}

fn render_command(
    command: &str,
    outcome: &str,
    exit_code: Option<i32>,
    elapsed_us: u64,
    streams: [(&str, Option<String>, usize); 2],
    verbose: bool,
    style: StyleChoice,
) -> Option<(String, String)> {
    if !verbose && matches!(outcome, "succeeded" | "nonzero_exit") {
        return None;
    }
    let label = if outcome == "nonzero_exit" {
        "nonzero exit (unchecked)"
    } else {
        outcome
    };
    let code = exit_code.map_or_else(|| "none".into(), |code| code.to_string());
    let sep = style.separator();
    let mut lines = vec![format!(
        "{command}{sep}{label}{sep}exit {code}{sep}{}",
        format_duration(elapsed_us)
    )];
    for (stream, text, bytes) in streams {
        match text {
            Some(text) if !text.is_empty() => {
                lines.push(style.paint(TextStyle::Dim, stream));
                lines.push(text);
            }
            None if bytes > 0 => lines.push(format!("{stream}{sep}{bytes} bytes omitted")),
            _ => {}
        }
    }
    Some(("command".into(), lines.join("\n")))
}

pub(super) fn format_duration(micros: u64) -> String {
    crate::infra::logging::format_elapsed(std::time::Duration::from_micros(micros))
}

pub(super) fn line_context(line: &str) -> Option<&str> {
    line.split_once(" [")?
        .1
        .split_once("] [")
        .map(|(context, _)| context)
}

/// Event delimiters are outside the context, which may itself contain brackets.
pub(super) fn line_event(line: &str) -> Option<&str> {
    line.split_once("] [")?
        .1
        .split_once(']')
        .map(|(event, _)| event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_log_styles_cover_event_labels_and_message_tones() {
        let colored = StyleChoice::colored();

        assert_eq!(colored.paint(label_style("warn"), "x"), "\x1b[33mx\x1b[0m");
        assert_eq!(
            colored.paint(label_style("warn_continuation"), "x"),
            "\x1b[33mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(label_style("task_skip"), "x"),
            "\x1b[33mx\x1b[0m"
        );
        assert_eq!(colored.paint(label_style("error"), "x"), "\x1b[31mx\x1b[0m");
        assert_eq!(colored.paint(label_style("plan"), "x"), "\x1b[35mx\x1b[0m");
        assert_eq!(
            colored.paint(label_style("dry_run"), "x"),
            "\x1b[35mx\x1b[0m"
        );
        assert_eq!(colored.paint(label_style("info"), "x"), "\x1b[2mx\x1b[0m");

        assert_eq!(
            colored.paint(verbose_event_style("warn"), "x"),
            "\x1b[33mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("error"), "x"),
            "\x1b[31mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("action"), "x"),
            "\x1b[36mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("resource_apply"), "x"),
            "\x1b[36mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("resource_remove"), "x"),
            "\x1b[36mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("plan"), "x"),
            "\x1b[35mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("dry_run"), "x"),
            "\x1b[35mx\x1b[0m"
        );
        assert_eq!(
            colored.paint(verbose_event_style("info"), "x"),
            "\x1b[2mx\x1b[0m"
        );
    }

    #[test]
    fn colored_log_styles_task_results_and_headers() {
        let colored = StyleChoice::colored();

        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Changed, None, colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[32mChanged\x1b[0m"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Passed, None, colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[32mPassed\x1b[0m"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::DryRun, Some("2 changes"), colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[35mPlanned\x1b[0m\x1b[2m · \x1b[0m2 changes"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Skipped, Some("clean"), colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[33mSkipped\x1b[0m\x1b[2m · \x1b[0mclean"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Blocked, Some("dep"), colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[33mBlocked\x1b[0m\x1b[2m · \x1b[0mdep"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Interrupted, Some("ctrl-c"), colored),
            "\x1b[1mSymlinks\x1b[0m\x1b[2m · \x1b[0m\x1b[33mInterrupted\x1b[0m\x1b[2m · \x1b[0mctrl-c"
        );
        assert_eq!(
            style_task_result(
                "Links · Home: user",
                TaskStatus::Failed,
                Some("path: a · b"),
                colored
            ),
            "\x1b[1mLinks · Home: user\x1b[0m\x1b[2m · \x1b[0m\x1b[31mFailed\x1b[0m\x1b[2m · \x1b[0mpath: a · b"
        );
        assert_eq!(
            style_task_result("Symlinks", TaskStatus::Ok, None, colored),
            "\x1b[2mSymlinks · Unchanged\x1b[0m"
        );
        assert_eq!(
            style_task_result("Git settings", TaskStatus::NotApplicable, None, colored),
            "\x1b[2mGit settings · Not applicable\x1b[0m"
        );
        assert_eq!(
            style_task_result(
                "Git settings",
                TaskStatus::NotApplicable,
                Some("no Git settings"),
                colored
            ),
            "\x1b[2mGit settings · Not applicable · no Git settings\x1b[0m"
        );

        assert_eq!(
            style_run_finish("succeeded · 1.0s", colored),
            "\x1b[32msucceeded\x1b[0m\x1b[2m · 1.0s\x1b[0m"
        );
        assert_eq!(
            style_run_finish("failed · 1.0s", colored),
            "\x1b[31mfailed\x1b[0m\x1b[2m · 1.0s\x1b[0m"
        );
        assert_eq!(
            style_run_finish("interrupted · 1.0s", colored),
            "\x1b[33minterrupted\x1b[0m\x1b[2m · 1.0s\x1b[0m"
        );

        assert_eq!(
            style_dot_separated_header("Update · desktop · dry run", colored),
            "\x1b[1mUpdate\x1b[0m\x1b[2m · \x1b[0m\x1b[2mdesktop\x1b[0m\x1b[2m · \x1b[0m\x1b[35mdry run\x1b[0m"
        );
    }

    #[test]
    fn summary_totals_classification_sections_and_styling_cover_all_outcomes() {
        let colored = StyleChoice::colored();

        for summary in [
            "Tasks · 1 unchanged",
            "Checks · 2 passed",
            "Failed · Tasks · 1 unchanged",
            "Interrupted · No applicable tasks",
            "No applicable tasks",
            "No checks ran",
            "No checks ran · 0.2s",
        ] {
            assert!(is_summary_totals(summary), "{summary}");
        }
        for non_summary in [
            "Tasks",
            "Checks",
            "Failed",
            "Interrupted",
            "Failed · something else",
            "plain text",
        ] {
            assert!(!is_summary_totals(non_summary), "{non_summary}");
        }

        for header_event in ["run_start", "run_context", "run_scope", "startup"] {
            assert_eq!(
                record_section("main", header_event, "x"),
                LogSection::Header,
                "{header_event}"
            );
        }
        assert_eq!(
            record_section("main", "run_finish", "x"),
            LogSection::Footer
        );
        assert_eq!(
            record_section("main", "info", "Tasks · 1 changed"),
            LogSection::Footer
        );
        assert_eq!(
            record_section("main", "info", "plain message"),
            LogSection::Body
        );
        assert_eq!(
            record_section("task", "info", "Tasks · 1 changed"),
            LogSection::Body
        );
        assert_eq!(
            record_section("task", "task_result", "Symlinks · Changed"),
            LogSection::Body
        );

        assert_eq!(
            style_record_message(
                "main",
                "info",
                "Failed · Tasks · 1 failed · 2 interrupted · 3 blocked · 4 skipped · 5 changed · 6 passed · 7 planned · 8 unchanged · 4.5s",
                colored
            ),
            "\x1b[31mFailed\x1b[0m\x1b[2m · \x1b[0m\x1b[2mTasks\x1b[0m\x1b[2m · \x1b[0m\x1b[31m1 failed\x1b[0m\x1b[2m · \x1b[0m\x1b[33m2 interrupted\x1b[0m\x1b[2m · \x1b[0m\x1b[33m3 blocked\x1b[0m\x1b[2m · \x1b[0m\x1b[33m4 skipped\x1b[0m\x1b[2m · \x1b[0m\x1b[32m5 changed\x1b[0m\x1b[2m · \x1b[0m\x1b[32m6 passed\x1b[0m\x1b[2m · \x1b[0m\x1b[35m7 planned\x1b[0m\x1b[2m · \x1b[0m\x1b[2m8 unchanged\x1b[0m\x1b[2m · \x1b[0m\x1b[2m4.5s\x1b[0m"
        );
        assert_eq!(
            style_record_message("main", "info", "Interrupted · No applicable tasks", colored),
            "\x1b[33mInterrupted\x1b[0m\x1b[2m · \x1b[0m\x1b[1mNo applicable tasks\x1b[0m"
        );
        assert_eq!(
            style_record_message("main", "info", "No checks ran", colored),
            "\x1b[1mNo checks ran\x1b[0m"
        );
        assert_eq!(
            style_record_message("main", "info", "Checks · 2 passed", colored),
            "\x1b[2mChecks\x1b[0m\x1b[2m · \x1b[0m\x1b[32m2 passed\x1b[0m"
        );
        assert_eq!(
            style_record_message("main", "info", "ordinary info", colored),
            "ordinary info"
        );
        assert_eq!(
            style_record_message("task", "info", "No applicable tasks", colored),
            "No applicable tasks"
        );
    }
}
