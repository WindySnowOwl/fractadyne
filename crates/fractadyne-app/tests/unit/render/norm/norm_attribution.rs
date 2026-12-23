use super::*;

/// The signature is what makes "the same view" mean the same thing to the frame that SUBMITS a
/// reading and the frame that drains it, so it must key on everything that changes the escape
/// range: where you are, how deep, how many iterations the pixels run, and how the view is turned.
#[test]
fn the_signature_keys_on_view_and_ask() {
    let base = norm_signature(-0.75, 0.1, 20.0, 4096, 0);
    assert_eq!(base, norm_signature(-0.75, 0.1, 20.0, 4096, 0), "must be a pure function");
    for (what, other) in [
        ("center x", norm_signature(-0.7500001, 0.1, 20.0, 4096, 0)),
        ("center y", norm_signature(-0.75, 0.1000001, 20.0, 4096, 0)),
        ("depth", norm_signature(-0.75, 0.1, 20.5, 4096, 0)),
        ("iterations run", norm_signature(-0.75, 0.1, 20.0, 8192, 0)),
        ("rotation", norm_signature(-0.75, 0.1, 20.0, 4096, 30f64.to_bits())),
    ] {
        assert_ne!(base, other, "{what} did not change the signature");
    }
}

/// ⚠**Never zero**, because zero is the "nothing echoed back yet" sentinel on the readback sink.
/// A real signature that collided with it would read as "no reading" and silently fall back.
#[test]
fn the_signature_is_never_the_no_reading_sentinel() {
    // The XOR of four zero-bit inputs is 0, which is exactly the case that must be remapped.
    assert_eq!(norm_signature(0.0, 0.0, 0.0, 0, 0), 1);
    assert_ne!(norm_signature(0.0, 0.0, 0.0, 0, 0), 0);
}

/// ⭐⭐**The field case, 2026-09-04.** An e10000 Misiurewicz jump: a reading measured at the OLD
/// view lands two frames after the jump. Before the signature traveled with it, it was attributed
/// to the view on screen and a shallow `[6, 191]` range got adopted and LOCKED for a view whose
/// real escapes sit at `[181573, 182297]` — one flat color under the log mapping.
#[test]
fn a_reading_from_the_view_before_a_jump_is_not_current() {
    let before = norm_signature(-0.75, 0.1, 20.0, 4096, 0);
    let after = norm_signature(-1.25, 0.05, 33_000.0, 1_000_000, 0);
    assert_ne!(before, after);
    // Settled at the new view, a reading carrying the OLD signature is not ours.
    assert!(!norm_reading_is_current(before, after, false), "the stale reading was accepted");
    // The reading that actually belongs to this view is.
    assert!(norm_reading_is_current(after, after, false));
}

/// ⭐⭐**Corpus 14 in the window, 2026-12-22.** The view opens on the first 256,001 samples of its
/// reference and gets all 564,915 a second later, under one ask of 588,000. The first walk finishes
/// with no escapes; credited to the view, its reading let the averaging begin at once, the color
/// range then never locked, and every shift of it restarted the average.
#[test]
fn a_reading_of_a_truncated_walk_is_not_the_whole_ones() {
    let sig = |has_ref, partial, ask, orbit_len| {
        norm_signature(-0.75, 0.1, 199.0, pixels_run_to(false, has_ref, partial, ask, orbit_len), 0)
    };
    let first = sig(true, true, 588_000, 256_001);
    let whole = sig(true, false, 588_000, 564_915);
    assert!(!norm_reading_is_current(first, whole, false), "the truncated walk's reading was accepted");
    assert!(norm_reading_is_current(whole, whole, false));
    // Nor is a placeholder's, drawn before any reference: 256 iterations, and just as complete.
    assert!(!norm_reading_is_current(sig(false, false, 588_000, 0), whole, false));
    // Each longer stage of a truncated reference is another picture.
    assert_ne!(first, sig(true, true, 588_000, 508_193));
}

/// A view whose reference stays truncated (at the graphics card's limit) must still settle: one
/// signature, frame after frame, and the same one whatever ask it cannot reach. A complete
/// reference's length is no part of it: its pixels run to the ask either way.
#[test]
fn the_signature_moves_only_with_what_the_pixels_run_to() {
    let sig = |partial, ask, orbit_len| {
        norm_signature(-0.75, 0.1, 199.0, pixels_run_to(false, true, partial, ask, orbit_len), 0)
    };
    assert_eq!(sig(true, 9_000_000, 6_096_710), sig(true, 10_000_000, 6_096_710));
    assert_eq!(sig(true, 100_000, 256_001), sig(true, 100_000, 508_193), "an ask inside both");
    assert_eq!(sig(false, 588_000, 951_095), sig(false, 588_000, 564_915));
    assert_ne!(sig(false, 588_000, 564_915), sig(false, 700_000, 564_915));
}

/// ⭐**The Julia pane beside corpus 14, 2026-12-22.** The opening's last moving frame drew it at
/// 241x311 in one pass of 256 iterations out of 800,000. Its reading, complete because that was the
/// picture on screen, landed on the first still frame of the same view and ask, and was locked on.
#[test]
fn a_moving_previews_reading_is_not_the_still_views() {
    assert!(norm_short_preview(true, Some([0, 256]), 800_000));
    let view = norm_signature(0.0, 0.0, 0.0, 800_000, 0);
    let preview = norm_preview_sig(view);
    assert!(!norm_reading_is_current(preview, view, false), "the preview's reading was accepted");
    // While the view moves it still feeds the colors.
    assert!(norm_reading_is_current(preview, view, true));
    // The still view's own passes, whole or part, are not previews.
    for range in [None, Some([0, 256]), Some([256, 800_000]), Some([800_000, 800_000])] {
        assert!(!norm_short_preview(false, range, 800_000), "{range:?}");
    }
}

/// ⚠A preview that runs the whole walk keeps the view's signature: the still view may have nothing
/// left to draw, and then no other reading comes.
#[test]
fn a_preview_of_the_whole_walk_is_the_views() {
    assert!(!norm_short_preview(true, Some([0, 200]), 200));
    assert!(!norm_short_preview(true, None, 200), "an unchunked frame runs to the ask");
    assert!(norm_short_preview(true, Some([0, 199]), 200));
}

/// A preview's signature is never the view's nor the no-reading sentinel, and says whose it is: the
/// view's own preview keeps its step between neighbors, another's does not.
#[test]
fn a_previews_signature_is_its_views_alone() {
    let view = norm_signature(-0.75, 0.1, 20.0, 4096, 0);
    let other = norm_signature(-0.75, 0.1, 20.5, 4096, 0);
    // The one the mark would cancel to 0 is among them.
    let mark = norm_preview_sig(view) ^ view;
    for v in [view, other, 1, u64::MAX, mark] {
        let sig = norm_preview_sig(v);
        assert!(sig != v && sig != 0, "{v:#x}");
    }
    assert_ne!(norm_preview_sig(view), norm_preview_sig(other));
}

/// ⚠**While interacting every reading counts.** The view changes each frame, so a signature match
/// would essentially never happen and the normalization would starve exactly when it is chasing.
/// Motion already uses an EMA because its readings are approximate by nature.
#[test]
fn interaction_accepts_every_reading() {
    let a = norm_signature(-0.75, 0.1, 20.0, 4096, 0);
    let b = norm_signature(-1.25, 0.05, 33_000.0, 1_000_000, 0);
    assert!(norm_reading_is_current(a, b, true), "motion must not starve the normalization");
    assert!(norm_reading_is_current(0, b, true));
}

/// ⚠A frame that armed no counter readback echoes nothing, and `0` says so. Falling back to
/// accepting is the behavior that shipped before the signature existed — a new mechanism that
/// silently discarded every reading on a path it did not cover would be far worse than the race
/// it replaces.
#[test]
fn nothing_echoed_falls_back_to_accepting() {
    let live = norm_signature(-0.75, 0.1, 20.0, 4096, 0);
    assert!(norm_reading_is_current(0, live, false));
}

/// The attribution fix and the `norm_hold_break` heal are independent, and both stay: one stops
/// the wrong-adopt happening, the other recovers if it ever does. The healing rule is unchanged by
/// this work, and this pins that — the field range pair is the one from the report.
#[test]
fn the_defeasible_hold_still_heals_the_case_it_was_written_for() {
    // Held on the stale shallow reading, the real view's range is wildly disjoint.
    assert!(norm_hold_break((6.0, 191.0), (181_573.0, 182_297.0)));
    // A refinement of the held window is NOT a break — supersampling stages and settle tiles
    // legitimately share the held frame's range.
    assert!(!norm_hold_break((181_573.0, 182_297.0), (181_600.0, 182_200.0)));
}
