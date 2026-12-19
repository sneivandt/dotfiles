use crate::engine::stats::ItemOutcome;
use crate::engine::{TaskResult, TaskStats};

fn counts(stats: &TaskStats) -> (u32, u32, u32, u32, u32) {
    (
        stats.changed_count(),
        stats.already_ok_count(),
        stats.skipped_count(),
        stats.unmet_count(),
        stats.failed_count(),
    )
}

#[test]
fn record_increments_and_saturates_each_outcome() {
    let cases = [
        (ItemOutcome::Changed, (1, 0, 0, 0, 0)),
        (ItemOutcome::AlreadyOk, (0, 1, 0, 0, 0)),
        (ItemOutcome::Skipped, (0, 0, 1, 0, 0)),
        (ItemOutcome::Unmet, (0, 0, 0, 1, 0)),
        (ItemOutcome::Failed, (0, 0, 0, 0, 1)),
    ];

    for (outcome, expected) in cases {
        let mut stats = TaskStats::new();
        stats.record(outcome);
        assert_eq!(counts(&stats), expected, "{outcome:?}");
    }

    let mut saturated = TaskStats::new()
        .with_changed(u32::MAX)
        .with_already_ok(u32::MAX)
        .with_skipped(u32::MAX)
        .with_failed(u32::MAX)
        .with_unmet(u32::MAX);
    for (outcome, _) in cases {
        saturated.record(outcome);
    }
    assert_eq!(
        counts(&saturated),
        (u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX)
    );
}

#[test]
fn summary_formats_every_counter_combination() {
    let cases = [
        ((0, 0, 0, 0, 0), false, "0 changed, 0 already ok"),
        ((0, 0, 0, 0, 0), true, "0 would change, 0 already ok"),
        ((0, 0, 0, 2, 0), false, "0 changed, 0 already ok, 2 unmet"),
        (
            (0, 0, 0, 2, 0),
            true,
            "0 would change, 0 already ok, 2 unmet",
        ),
        ((3, 0, 0, 0, 0), false, "3 changed, 0 already ok"),
        ((2, 5, 0, 0, 0), true, "2 would change, 5 already ok"),
        ((0, 10, 0, 0, 0), false, "0 changed, 10 already ok"),
        ((1, 2, 3, 0, 0), false, "1 changed, 2 already ok, 3 skipped"),
        ((1, 0, 0, 2, 0), false, "1 changed, 0 already ok, 2 unmet"),
        ((1, 2, 0, 0, 3), false, "1 changed, 2 already ok, 3 failed"),
        (
            (1, 2, 3, 4, 1),
            true,
            "1 would change, 2 already ok, 3 skipped, 4 unmet, 1 failed",
        ),
    ];

    for ((changed, already_ok, skipped, unmet, failed), dry_run, expected) in cases {
        let stats = TaskStats::new()
            .with_changed(changed)
            .with_already_ok(already_ok)
            .with_skipped(skipped)
            .with_failed(failed)
            .with_unmet(unmet);
        assert_eq!(stats.summary(dry_run), expected);
    }
}

#[test]
fn finish_preserves_all_batch_counts() {
    let TaskResult::Batch(stats) = TaskStats::changed()
        .with_already_ok(2)
        .with_skipped(3)
        .with_unmet(5)
        .with_failed(4)
        .finish()
    else {
        panic!("finish must always return a batch result");
    };
    assert_eq!(counts(&stats), (1, 2, 3, 5, 4));
}

#[test]
fn merge_accumulates_and_zero_is_identity() {
    let mut stats = TaskStats::changed()
        .with_already_ok(2)
        .with_skipped(3)
        .with_failed(4)
        .with_unmet(5);
    stats.merge(
        &TaskStats::new()
            .with_changed(10)
            .with_already_ok(20)
            .with_skipped(30)
            .with_failed(40)
            .with_unmet(50),
    );
    assert_eq!(counts(&stats), (11, 22, 33, 55, 44));

    stats.merge(&TaskStats::new());
    assert_eq!(counts(&stats), (11, 22, 33, 55, 44));
}

#[test]
fn merging_saturates_each_counter_without_overflowing_others() {
    for ((changed, already_ok, skipped, unmet, failed), expected) in [
        ((u32::MAX - 1, 2, 3, 5, 4), (u32::MAX, 12, 13, 15, 14)),
        ((1, u32::MAX - 1, 3, 5, 4), (11, u32::MAX, 13, 15, 14)),
        ((1, 2, u32::MAX - 1, 5, 4), (11, 12, u32::MAX, 15, 14)),
        ((1, 2, 3, u32::MAX - 1, 4), (11, 12, 13, u32::MAX, 14)),
        ((1, 2, 3, 5, u32::MAX - 1), (11, 12, 13, 15, u32::MAX)),
    ] {
        let mut stats = TaskStats::new()
            .with_changed(changed)
            .with_already_ok(already_ok)
            .with_skipped(skipped)
            .with_unmet(unmet)
            .with_failed(failed);
        stats.merge(
            &TaskStats::new()
                .with_changed(10)
                .with_already_ok(10)
                .with_skipped(10)
                .with_failed(10)
                .with_unmet(10),
        );
        assert_eq!(counts(&stats), expected);
    }
}
