//! Native APM update-plan parsing.

/// An empty plan requires a positive no-change result, not just a successful exit.
pub(super) fn describe_update_plan(stdout: &str) -> Option<Vec<(&'static str, String)>> {
    let mut in_plan = false;
    let mut current = false;
    let mut details: Vec<(&str, String)> = Vec::new();
    for line in stdout.lines().map(str::trim) {
        if !in_plan {
            in_plan = line == "[i] Update plan for apm.yml";
            let message = line
                .strip_prefix("[+] ")
                .or_else(|| line.strip_prefix("[i] "))
                .unwrap_or(line);
            current |= matches!(
                message,
                "All dependencies already at their latest matching refs."
                    | "No APM dependencies declared in apm.yml -- nothing to update."
            ) || (message.starts_with("No dependencies updated; retained ")
                && message.ends_with(" at the current SHA."));
            continue;
        }

        // APM repeats the action symbols in a legend after the numeric totals.
        if line.starts_with(|c: char| c.is_ascii_digit()) || line.starts_with("[i] ") {
            break;
        }
        if let Some(reference) = line.strip_prefix("ref: ") {
            if let Some((_, detail)) = details.last_mut() {
                detail.push_str(" · ref ");
                detail.push_str(reference);
            }
            continue;
        }

        let action = [("[+] ", "install"), ("[-] ", "remove"), ("[~] ", "update")]
            .into_iter()
            .find_map(|(prefix, action)| line.strip_prefix(prefix).map(|name| (action, name)));
        let Some((action, name)) = action else {
            continue;
        };
        details.push((action, name.to_string()));
    }
    (!details.is_empty() || (current && !in_plan)).then_some(details)
}

#[cfg(test)]
mod tests {
    use super::describe_update_plan;

    #[test]
    fn update_plan_promotes_only_package_actions() {
        let stdout = "\
[>] Checking upstream for revision-pin freshness...
[i] Update plan for apm.yml

  [~] cursor/plugins/pstack/skills/unslop
      ref: - -> main (efa2a53 -> 93b00b8)
      files: .agents/skills/unslop/SKILL.md
  [+] example/new-plugin
  [-] example/old-plugin

  1 updated, 1 added, 1 removed
  [~] updated  [+] added  [-] removed

[i] Dry run: no changes applied.
";

        assert_eq!(
            describe_update_plan(stdout).unwrap(),
            [
                (
                    "update",
                    "cursor/plugins/pstack/skills/unslop · ref - -> main (efa2a53 -> \
                 93b00b8)"
                        .to_string()
                ),
                ("install", "example/new-plugin".to_string()),
                ("remove", "example/old-plugin".to_string()),
            ]
        );
    }

    #[test]
    fn only_explicit_no_change_messages_are_empty_plans() {
        for stdout in [
            "[i] No APM dependencies declared in apm.yml -- nothing to update.",
            "[i] No dependencies updated; retained 2 revision pins at the current SHA.",
            "All dependencies already at their latest matching refs.",
        ] {
            assert_eq!(describe_update_plan(stdout), Some(vec![]));
        }
        for stdout in ["", "[i] Update plan for apm.yml\n  [?] unknown"] {
            assert_eq!(describe_update_plan(stdout), None);
        }
    }
}
