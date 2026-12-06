//! Compact unified line-diff formatting for verbose `--dry-run` previews.

const CONTEXT_LINES: usize = 1;
const MAX_PREVIEW_LINES: usize = 40;
const MAX_LCS_CELLS: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp<'a> {
    Context(&'a str),
    Remove(&'a str),
    Add(&'a str),
}

/// Produce a bounded unified diff between `before` and `after` for dry-run previews.
///
/// Returns an empty vector when the line contents are identical.
#[must_use]
pub(crate) fn preview_diff(before: &str, after: &str) -> Vec<String> {
    let old_lines: Vec<&str> = before.lines().collect();
    let new_lines: Vec<&str> = after.lines().collect();
    if old_lines == new_lines {
        return Vec::new();
    }

    let ops = diff_lines(&old_lines, &new_lines);
    format_hunks(&ops)
}

fn diff_lines<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> Vec<DiffOp<'a>> {
    let prefix = old_lines
        .iter()
        .zip(new_lines.iter())
        .take_while(|(left, right)| left == right)
        .count();

    let remaining_old = old_lines.len().saturating_sub(prefix);
    let remaining_new = new_lines.len().saturating_sub(prefix);
    let suffix = old_lines
        .iter()
        .rev()
        .zip(new_lines.iter().rev())
        .take(remaining_old.min(remaining_new))
        .take_while(|(left, right)| left == right)
        .count();

    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    let old_mid = old_lines.get(prefix..old_end).unwrap_or_default();
    let new_mid = new_lines.get(prefix..new_end).unwrap_or_default();

    let mut ops = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    for line in old_lines.get(..prefix).unwrap_or_default() {
        ops.push(DiffOp::Context(line));
    }

    if old_mid.len().saturating_mul(new_mid.len()) <= MAX_LCS_CELLS {
        lcs_diff(old_mid, new_mid, &mut ops);
    } else {
        for line in old_mid {
            ops.push(DiffOp::Remove(line));
        }
        for line in new_mid {
            ops.push(DiffOp::Add(line));
        }
    }

    for line in old_lines.get(old_end..).unwrap_or_default() {
        ops.push(DiffOp::Context(line));
    }
    ops
}

fn lcs_diff<'a>(old_lines: &[&'a str], new_lines: &[&'a str], out: &mut Vec<DiffOp<'a>>) {
    let rows = old_lines.len();
    let cols = new_lines.len();
    let stride = cols.saturating_add(1);
    let index = |row: usize, col: usize| (row * stride).saturating_add(col);
    let mut table = vec![0usize; index(rows, cols).saturating_add(1)];

    for i in (0..rows).rev() {
        for j in (0..cols).rev() {
            let next_row = i.saturating_add(1);
            let next_col = j.saturating_add(1);
            let value = if old_lines.get(i) == new_lines.get(j) {
                table
                    .get(index(next_row, next_col))
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(1)
            } else {
                let down = table.get(index(next_row, j)).copied().unwrap_or(0);
                let right = table.get(index(i, next_col)).copied().unwrap_or(0);
                down.max(right)
            };
            if let Some(cell) = table.get_mut(index(i, j)) {
                *cell = value;
            }
        }
    }

    let mut i = 0;
    let mut j = 0;
    while let (Some(&old_line), Some(&new_line)) = (old_lines.get(i), new_lines.get(j)) {
        if old_line == new_line {
            out.push(DiffOp::Context(old_line));
            i = i.saturating_add(1);
            j = j.saturating_add(1);
        } else {
            let down = table
                .get(index(i.saturating_add(1), j))
                .copied()
                .unwrap_or(0);
            let right = table
                .get(index(i, j.saturating_add(1)))
                .copied()
                .unwrap_or(0);
            if down >= right {
                out.push(DiffOp::Remove(old_line));
                i = i.saturating_add(1);
            } else {
                out.push(DiffOp::Add(new_line));
                j = j.saturating_add(1);
            }
        }
    }
    out.extend(old_lines.iter().skip(i).map(|line| DiffOp::Remove(line)));
    out.extend(new_lines.iter().skip(j).map(|line| DiffOp::Add(line)));
}

fn format_hunks(ops: &[DiffOp<'_>]) -> Vec<String> {
    let mut old_pos = Vec::with_capacity(ops.len());
    let mut new_pos = Vec::with_capacity(ops.len());
    let mut old_line = 1usize;
    let mut new_line = 1usize;
    for op in ops {
        old_pos.push(old_line);
        new_pos.push(new_line);
        match op {
            DiffOp::Context(_) => {
                old_line += 1;
                new_line += 1;
            }
            DiffOp::Remove(_) => old_line += 1,
            DiffOp::Add(_) => new_line += 1,
        }
    }

    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if matches!(op, DiffOp::Context(_)) {
            continue;
        }
        let start = index.saturating_sub(CONTEXT_LINES);
        let end = (index + CONTEXT_LINES + 1).min(ops.len());
        if let Some(last) = ranges.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        ranges.push((start, end));
    }

    let mut all_lines = Vec::new();
    for (start, end) in ranges {
        let slice = ops.get(start..end).unwrap_or_default();
        let old_count = slice
            .iter()
            .filter(|op| !matches!(op, DiffOp::Add(_)))
            .count();
        let new_count = slice
            .iter()
            .filter(|op| !matches!(op, DiffOp::Remove(_)))
            .count();
        let old_start = if old_count == 0 {
            old_pos.get(start).copied().unwrap_or(1).saturating_sub(1)
        } else {
            old_pos.get(start).copied().unwrap_or(1)
        };
        let new_start = if new_count == 0 {
            new_pos.get(start).copied().unwrap_or(1).saturating_sub(1)
        } else {
            new_pos.get(start).copied().unwrap_or(1)
        };
        all_lines.push(format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        ));
        for op in slice {
            match op {
                DiffOp::Context(line) => all_lines.push(format!(" {line}")),
                DiffOp::Remove(line) => all_lines.push(format!("-{line}")),
                DiffOp::Add(line) => all_lines.push(format!("+{line}")),
            }
        }
    }

    if all_lines.len() > MAX_PREVIEW_LINES {
        let omitted = all_lines.len().saturating_sub(MAX_PREVIEW_LINES);
        all_lines.truncate(MAX_PREVIEW_LINES);
        all_lines.push(format!("... ({omitted} more diff lines)"));
    }
    all_lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_inputs_produce_no_preview() {
        assert!(preview_diff("a\nb\n", "a\nb\n").is_empty());
    }

    #[test]
    fn localized_change_emits_compact_unified_hunk() {
        let before = "line1\nline2\nold = 1\nline4\nline5\n";
        let after = "line1\nline2\nold = 2\nline4\nline5\n";
        assert_eq!(
            preview_diff(before, after),
            vec![
                "@@ -2,3 +2,3 @@",
                " line2",
                "-old = 1",
                "+old = 2",
                " line4",
            ]
        );
    }

    #[test]
    fn keeps_internal_common_lines_across_insertions_and_removals() {
        let before = "first\nold\nkeep1\nkeep2\nkeep3\nremove\nlast\n";
        let after = "first\nnew1\nnew2\nkeep1\nkeep2\nkeep3\nlast\n";
        assert_eq!(
            preview_diff(before, after),
            [
                "@@ -1,3 +1,4 @@",
                " first",
                "-old",
                "+new1",
                "+new2",
                " keep1",
                "@@ -5,3 +6,2 @@",
                " keep3",
                "-remove",
                " last",
            ]
        );
        assert_eq!(
            preview_diff(after, before),
            [
                "@@ -1,4 +1,3 @@",
                " first",
                "-new1",
                "-new2",
                "+old",
                " keep1",
                "@@ -6,2 +5,3 @@",
                " keep3",
                "+remove",
                " last",
            ]
        );
    }

    #[test]
    fn uses_the_lcs_at_the_cell_limit_and_falls_back_above_it() {
        let before = format!("{}shared\n{}", "old\n".repeat(399), "old\n".repeat(100));
        let at_limit = format!("new\nshared\n{}", "new\n".repeat(398));
        let above_limit = format!("{at_limit}new\n");
        assert_eq!(
            diff_lines(
                &before.lines().collect::<Vec<_>>(),
                &at_limit.lines().collect::<Vec<_>>()
            )
            .iter()
            .filter(|op| matches!(op, DiffOp::Context(_)))
            .count(),
            1
        );
        assert!(
            diff_lines(
                &before.lines().collect::<Vec<_>>(),
                &above_limit.lines().collect::<Vec<_>>()
            )
            .iter()
            .all(|op| !matches!(op, DiffOp::Context(_)))
        );
    }

    #[test]
    fn new_file_preview_starts_at_zero_and_truncates_large_diffs() {
        let new_small = preview_diff("", "alpha\nbeta\n");
        assert_eq!(new_small, vec!["@@ -0,0 +1,2 @@", "+alpha", "+beta"]);

        let many = (0..60)
            .map(|n| format!("line-{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let exact = "line\n".repeat(MAX_PREVIEW_LINES - 1);
        assert_eq!(preview_diff("", &exact).len(), MAX_PREVIEW_LINES);
        let truncated = preview_diff("", &many);
        assert_eq!(truncated.len(), MAX_PREVIEW_LINES + 1);
        assert_eq!(
            truncated.last().map(String::as_str),
            Some("... (21 more diff lines)")
        );
    }
}
