//! Compact unified line-diff formatting for verbose `--dry-run` previews.
#![expect(
    clippy::indexing_slicing,
    reason = "ranges come from the input slices and the LCS table has a sentinel row and column"
)]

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

    let (common, old) = old_lines.split_at(prefix);
    let new = &new_lines[prefix..];
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(left, right)| left == right)
        .count();

    let (old_mid, tail) = old.split_at(old.len() - suffix);
    let new_mid = &new[..new.len() - suffix];

    let mut ops = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    ops.extend(common.iter().copied().map(DiffOp::Context));

    let cells = old_mid.len().saturating_mul(new_mid.len());
    if (1..=MAX_LCS_CELLS).contains(&cells) {
        lcs_diff(old_mid, new_mid, &mut ops);
    } else {
        ops.extend(old_mid.iter().copied().map(DiffOp::Remove));
        ops.extend(new_mid.iter().copied().map(DiffOp::Add));
    }

    ops.extend(tail.iter().copied().map(DiffOp::Context));
    ops
}

fn lcs_diff<'a>(old_lines: &[&'a str], new_lines: &[&'a str], out: &mut Vec<DiffOp<'a>>) {
    let rows = old_lines.len();
    let cols = new_lines.len();
    let stride = cols + 1;
    let index = |row: usize, col: usize| row * stride + col;
    let mut table = vec![0usize; (rows + 1) * stride];

    for (i, old) in old_lines.iter().enumerate().rev() {
        for (j, new) in new_lines.iter().enumerate().rev() {
            table[index(i, j)] = if old == new {
                table[index(i + 1, j + 1)] + 1
            } else {
                table[index(i + 1, j)].max(table[index(i, j + 1)])
            };
        }
    }

    let mut i = 0;
    let mut j = 0;
    while i < rows && j < cols {
        if old_lines[i] == new_lines[j] {
            out.push(DiffOp::Context(old_lines[i]));
            i += 1;
            j += 1;
        } else if table[index(i + 1, j)] >= table[index(i, j + 1)] {
            out.push(DiffOp::Remove(old_lines[i]));
            i += 1;
        } else {
            out.push(DiffOp::Add(new_lines[j]));
            j += 1;
        }
    }
    out.extend(old_lines[i..].iter().copied().map(DiffOp::Remove));
    out.extend(new_lines[j..].iter().copied().map(DiffOp::Add));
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
        let slice = &ops[start..end];
        let old_count = slice
            .iter()
            .filter(|op| !matches!(op, DiffOp::Add(_)))
            .count();
        let new_count = slice
            .iter()
            .filter(|op| !matches!(op, DiffOp::Remove(_)))
            .count();
        let old_start = old_pos[start] - usize::from(old_count == 0);
        let new_start = new_pos[start] - usize::from(new_count == 0);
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
    fn one_sided_changes_keep_prefix_and_suffix_disjoint() {
        assert_eq!(
            preview_diff("a\na\n", "a\na\na\n"),
            ["@@ -2,1 +2,2 @@", " a", "+a"]
        );
        assert_eq!(
            preview_diff("a\nb\nc\n", "a\nc\n"),
            ["@@ -1,3 +1,2 @@", " a", "-b", " c"]
        );
        assert_eq!(preview_diff("a\n", ""), ["@@ -1,1 +0,0 @@", "-a"]);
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
