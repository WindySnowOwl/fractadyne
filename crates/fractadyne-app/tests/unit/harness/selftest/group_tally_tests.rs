use super::{add_tally, gpu_error, incomplete_groups, GroupTally, RENDER_ERRORS};

fn t(tag: &str, refused: u64, reported: u64, skipped: u64) -> GroupTally {
    GroupTally { tag: tag.to_string(), refused, reported, skipped, errors: 0 }
}

/// A tag that opens again (`iter-chunk` gates three blocks; every golden opens `goldens`) adds to
/// its own row, which keeps its first-seen place.
#[test]
fn a_group_that_opens_again_adds_to_its_row() {
    let mut g = Vec::new();
    add_tally(&mut g, t("iter-chunk", 3, 10, 2));
    add_tally(&mut g, t("live-split", 0, 4, 0));
    add_tally(&mut g, t("iter-chunk", 1, 5, 1));
    assert_eq!(g, vec![t("iter-chunk", 4, 15, 3), t("live-split", 0, 4, 0)]);
}

/// Incomplete = the guard refused a pass in it, whether or not a check reported the refusal (a
/// check that reports only on success leaves no row). The goldens report a row each, whatever.
#[test]
fn a_group_is_incomplete_when_a_pass_of_it_was_refused() {
    let g = vec![
        t("numeric", 5, 0, 0),
        t("symmetry", 0, 9, 0),
        t("abs-family", 2, 7, 2),
        t("goldens", 31, 0, 0),
    ];
    assert_eq!(incomplete_groups(&g), vec![t("numeric", 5, 0, 0), t("abs-family", 2, 7, 2)]);
}

/// A group in which a render failed with a GPU error is incomplete too (HRN-14, 2026-12-19): its
/// check reported nothing, and the refusal count alone said the group ran in full.
#[test]
fn a_gpu_error_makes_a_group_incomplete() {
    let mut g = t("numeric", 0, 10, 0);
    assert!(incomplete_groups(std::slice::from_ref(&g)).is_empty());
    g.errors = 1;
    assert_eq!(incomplete_groups(std::slice::from_ref(&g)).len(), 1);
    let mut gold = t("goldens", 0, 37, 0);
    gold.errors = 1;
    assert!(incomplete_groups(std::slice::from_ref(&gold)).is_empty(), "a golden reports its own row");
    let mut rows = vec![t("a", 0, 1, 0)];
    let mut again = t("a", 0, 1, 0);
    again.errors = 2;
    add_tally(&mut rows, again);
    assert_eq!(rows[0].errors, 2, "a tag that opens again adds its errors to its row");
}

/// A GPU error counts; a slow-GPU refusal (`TooSlowForThisGpu`) does not: it is the guard's own
/// count and an INCOMPLETE group, which an uncalibrated card is allowed (HRN-14, 2026-12-19).
#[test]
fn a_refusal_is_not_counted_as_a_render_error() {
    use std::sync::atomic::Ordering::Relaxed;
    let before = RENDER_ERRORS.load(Relaxed);
    gpu_error(&fractadyne_gpu::GpuError::TooSlowForThisGpu { est_ms: 5000.0, limit_ms: 2000.0 }, "test");
    assert_eq!(RENDER_ERRORS.load(Relaxed), before, "a refusal");
    gpu_error(&fractadyne_gpu::GpuError::Readback("test".into()), "test");
    assert_eq!(RENDER_ERRORS.load(Relaxed), before + 1, "a GPU error");
}
