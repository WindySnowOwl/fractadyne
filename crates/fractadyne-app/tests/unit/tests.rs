use super::*;
use crate::harness::banner::test_banner_on;

// Reference-length collapse trigger (crash-1786506241): a long orbit collapsing to a short
// ESCAPED one must derate the budget; the smooth paths must never trip it. Pure-predicate
// pin — the interactive wheel-jump that produces a collapse has no scripted repro.
#[test]
fn install_collapse_trigger() {
    use crate::render::install_collapse;
    // The crash: millions → 90, escaped. MUST fire.
    assert!(install_collapse(3_730_527, 90, false));
    // Escaped→escaped big shrink (fast interactive zoom-out): fires.
    assert!(install_collapse(20_000, 5_000, false));
    // Smooth zoom-out re-pick (~×0.85): must NOT fire (inside the ×1.5 margin).
    assert!(!install_collapse(5_000, 4_200, false));
    // Exactly at the boundary (new = old/1.5): not a collapse (strict inequality).
    assert!(!install_collapse(3_000, 2_000, false));
    // Shrinking PARTIAL: exempt (the pixel clamp scales cost down with it).
    assert!(!install_collapse(1_000_000, 90, true));
    // Growth of any size: never a collapse (the jump trigger owns that direction).
    assert!(!install_collapse(90, 3_730_527, false));
    // Cold start (no previous orbit): never.
    assert!(!install_collapse(0, 90, false));
}

// FRACTADYNE_REF_ESCAPE_AT (design §6.7): which references the instrument cuts, and whether their
// series skip survives the cut. It must also be exactly the shape `install_collapse` fires on —
// which is WHY the install exempts its own truncations from the derate.
#[test]
fn escape_instrument_cuts_long_references_and_keeps_only_a_skip_inside_the_cut() {
    use crate::render::{escape_instrument_plan, install_collapse};
    // Off (0) or degenerate (1): never touches anything.
    assert_eq!(escape_instrument_plan(37_936, 9, 0), None);
    assert_eq!(escape_instrument_plan(37_936, 9, 1), None);
    // The field shape: a 37,936-sample orbit cut to 655; a 9-iteration skip survives.
    assert_eq!(escape_instrument_plan(37_936, 9, 655), Some(true));
    // A skip that would land past the cut is dropped.
    assert_eq!(escape_instrument_plan(37_936, 700, 655), Some(false));
    assert_eq!(escape_instrument_plan(37_936, 654, 655), Some(false));
    // An orbit already ending by N (a genuinely escaped one) is left alone.
    assert_eq!(escape_instrument_plan(655, 9, 655), None);
    assert_eq!(escape_instrument_plan(90, 9, 655), None);
    // The cut IS a collapse by the picker's rule — the derate must be skipped explicitly.
    assert!(install_collapse(37_936, 655, false));
}

// Multi-machine sharding correctness: for any (frames, segments), the N ranges must be
// contiguous, disjoint, and cover [0, F) exactly — a missing or duplicated frame at a shard
// boundary silently corrupts a video assembled from several machines' output.
#[test]
fn segment_ranges_tile_exactly() {
    use crate::scripting::segment_range;
    for &(frames, n) in &[
        (0u64, 1u64),
        (1, 1),
        (1, 4),
        (7, 3),
        (100, 7),
        (9931, 4),
        (9931, 16),
        (233, 233),
        (233, 500),
        (1_000_000, 13),
    ] {
        let mut expected_start = 0u64;
        for k in 0..n {
            let (s, e) = segment_range(frames, n, k);
            assert_eq!(
                s, expected_start,
                "F={frames} N={n} k={k}: gap or overlap at start"
            );
            assert!(e >= s, "F={frames} N={n} k={k}: negative range");
            expected_start = e;
        }
        assert_eq!(
            expected_start, frames,
            "F={frames} N={n}: union does not cover [0, F)"
        );
    }
}

// The go-to / metadata zoom string must round-trip through log2(magnification) at any
// depth — including past f64's 1e308× range, where a plain f64 zoom would be ∞.
#[test]
fn zoom_field_log2_roundtrip() {
    for &log2mag in &[0.0_f64, 8.0, 49.83, 100.0, 1019.0, 1100.0, 5000.0, 1.0e5] {
        let s = fmt_zoom_field(log2mag);
        let back = parse_zoom_to_log2(&s).expect("parse failed");
        assert!((back - log2mag).abs() < 1e-3, "{log2mag} → {s} → {back}");
    }
    // Plain and grouped human input parses too.
    assert!((parse_zoom_to_log2("256").unwrap() - 8.0).abs() < 1e-9);
    assert!((parse_zoom_to_log2("1,024").unwrap() - 10.0).abs() < 1e-9);
    assert!(parse_zoom_to_log2("1e400").unwrap() > 1300.0); // past f64 range, no overflow
                                                            // A FRACTIONAL exponent is legal and load-bearing: a zoom ladder places its rungs at
                                                            // |lambda|^n, which is never a whole power of ten. `f64::from_str` rejects "1.0e23.9"
                                                            // outright, and the CLI used to swallow that failure and render at 1x with exit 0 --
                                                            // the benchmark kit measured a whole-set frame that way. Pin the value, not just
                                                            // "parses": a ladder that lands one decade off looks entirely plausible.
    let l2 = parse_zoom_to_log2("1.0e23.900008").expect("fractional exponent rejected");
    assert!(
        (l2 / std::f64::consts::LOG2_10 - 23.900008).abs() < 1e-9,
        "got {l2}"
    );
    assert!(
        (parse_zoom_to_log2("2.5e3.5").unwrap() / std::f64::consts::LOG2_10
            - (2.5_f64.log10() + 3.5))
            .abs()
            < 1e-9
    );
    // Garbage rejected, no panic.
    for g in ["", "abc", "-5", "0", "e", "1e", "nan", "inf"] {
        assert!(parse_zoom_to_log2(g).is_none(), "accepted {g:?}");
    }
}

// Phase 5.1: fuzz the view-metadata parser chain (untrusted: loaded from PNG tEXt
// chunks / pasted). `meta_get` + the downstream numeric parsers must never panic and
// must produce bounded output on arbitrary input.
#[test]
fn fuzz_metadata_parser_panic_free() {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let charset = b"=\n\r key value-+0.123eE\t\0[]\"";
    for _ in 0..20_000 {
        let len = (next() % 96) as usize;
        let mut buf = String::with_capacity(len);
        for _ in 0..len {
            buf.push(charset[(next() as usize) % charset.len()] as char);
        }
        for k in [
            "center_re",
            "center_im",
            "zoom",
            "fractal",
            "julia",
            "max_iter",
            "missing",
        ] {
            let v = meta_get(&buf, k);
            assert!(v.len() <= buf.len(), "meta_get returned oversized value");
        }
        // The real downstream parsers applied to extracted values must not panic.
        let _ = fractadyne_core::parse_bf(&meta_get(&buf, "center_re"));
        let _ = fractadyne_core::parse_bf(&meta_get(&buf, "center_im"));
        let _ = meta_get(&buf, "zoom").parse::<f64>();
        let _ = meta_get(&buf, "max_iter").parse::<u32>();
        let _ = FractalKind::from_name(&meta_get(&buf, "fractal"));
    }
    // Adversarial explicit metadata blobs.
    for m in [
        "",
        "=",
        "\n\n\n",
        "center_re=",
        "=value",
        "zoom=NaN",
        "max_iter=-1",
        "center_re=1e999999999",
        "fractal=\0\0\0",
        "a=b=c=d",
        "zoom=  inf  ",
    ] {
        let _ = fractadyne_core::parse_bf(&meta_get(m, "center_re"));
        let _ = meta_get(m, "zoom").parse::<f64>();
    }
}

// ---------------------------------------------------------------- navigation (steps 18, 21)

/// Checklist step 18, "the toolbar magnifier buttons zoom in and out, centered on the view".
/// Two claims worth pinning: the center does not move, and the two buttons are exact
/// inverses - if they were not, a user alternating them would creep deeper (or shallower)
/// with every pair of clicks and could never get back to where they started.
#[test]
fn toolbar_zoom_actions() {
    let digits = "0.35634774601304382214593134944855658665333542382319826904819524052878";
    for log2mag in [0.0f64, 40.0, 300.0] {
        let mut vp = fractadyne_core::Viewport::new(1600.0, 900.0);
        vp.set_center_log2mag(
            fractadyne_core::parse_bf_prec(digits, 512).expect("parses"),
            fractadyne_core::parse_bf_prec(digits, 512).expect("parses"),
            log2mag,
        );
        let (cx0, cy0) = (vp.center_x.clone(), vp.center_y.clone());
        let start = vp.log2_magnification();

        // `zoom_center` is `zoom_at` at the middle pixel; the constants are the ones the
        // two toolbar buttons pass, so a rewired button changes what this measures.
        vp.zoom_at(800.0, 450.0, TOOLBAR_ZOOM_IN_FACTOR);
        assert!(
            vp.log2_magnification() > start,
            "2^{log2mag}: the zoom-IN button did not zoom in"
        );
        vp.zoom_at(800.0, 450.0, TOOLBAR_ZOOM_OUT_FACTOR);

        assert!(
            (vp.log2_magnification() - start).abs() < 1.0e-9,
            "2^{log2mag}: in-then-out landed at 2^{}, not 2^{start}",
            vp.log2_magnification()
        );
        // Drift measured in PIXELS, not complex units: at 2^300 the whole view is ~1e-93
        // wide, so an absolute coordinate threshold would be satisfied by a center that had
        // slid clean off the screen.
        let (bx, by) = vp.complex_to_pixel(&cx0, &cy0);
        assert!(
            (bx - 800.0).abs() < 0.01 && (by - 450.0).abs() < 0.01,
            "2^{log2mag}: the center drifted to ({bx:.3}, {by:.3})"
        );
    }
}

/// A history snapshot of a view at `log2mag` on a distinguishable center.
fn snap_at(x: f64, log2mag: f64) -> ViewSnapshot {
    let mut vp = fractadyne_core::Viewport::new(1600.0, 900.0);
    vp.set_center_log2mag(
        fractadyne_core::BigFloat::from_f64(x, 64),
        fractadyne_core::BigFloat::from_f64(0.0, 64),
        log2mag,
    );
    ViewSnapshot {
        cx: vp.center_x,
        cy: vp.center_y,
        upp: vp.units_per_pixel,
        prec: vp.precision,
        rot: 0.0,
    }
}

/// Checklist step 21, "undo steps back through the previous views; redo returns forward, and
/// the coordinates match what you visited". Pins the stack arithmetic: the round trip, the
/// dedupe that keeps a settling view from filling the stack, and the redo branch being
/// dropped the moment you navigate somewhere new.
#[test]
fn undo_redo_round_trip() {
    let mut nav = NavHistory::default();
    let visited: Vec<ViewSnapshot> = (0..4)
        .map(|i| snap_at(-0.5 + i as f64 * 0.01, 10.0 * i as f64))
        .collect();
    for s in &visited {
        assert!(nav.record(s.clone()), "a new location was refused");
    }

    // Back to the start, one step at a time. The CURRENT view is the top of the stack, so
    // three steps back from four visited locations.
    for want in visited.iter().rev().skip(1) {
        let got = nav.undo().expect("undo ran out early");
        assert_eq!(got.cx, want.cx, "undo returned the wrong location");
        assert_eq!(got.upp.e, want.upp.e, "undo returned the wrong depth");
    }
    assert!(
        nav.undo().is_none(),
        "undo stepped past the first location visited"
    );

    // Forward again, in order, ending where we started.
    for want in visited.iter().skip(1) {
        let got = nav.redo().expect("redo ran out early");
        assert_eq!(got.cx, want.cx, "redo returned the wrong location");
        assert_eq!(got.upp.e, want.upp.e, "redo returned the wrong depth");
    }
    assert!(
        nav.redo().is_none(),
        "redo invented a location past the newest"
    );

    // Dedupe: recording the view you are already on must not push a second copy, or
    // Backspace would appear dead after a view sat still through several settles.
    let top = visited.last().unwrap().clone();
    assert!(
        !nav.record(top.clone()),
        "an identical location was recorded twice"
    );
    assert!(!nav.record(top), "an identical location was recorded twice");

    // Navigating somewhere new abandons the redo branch (the standard history rule).
    nav.undo().expect("undo");
    assert!(
        !nav.redo.is_empty(),
        "nothing to abandon - the rest of this check is vacuous"
    );
    nav.record(snap_at(0.25, 55.0));
    assert!(
        nav.redo.is_empty(),
        "a new location left the old redo branch in place"
    );

    // The stack is bounded: snapshots carry full-precision centers, so an unbounded one is
    // a slow leak at depth. Oldest entries fall off; the newest is always reachable.
    let mut deep = NavHistory::default();
    for i in 0..(NavHistory::LIMIT + 50) {
        deep.record(snap_at(-0.5 + i as f64 * 1.0e-6, 1.0));
    }
    assert_eq!(
        deep.undo.len(),
        NavHistory::LIMIT,
        "history grew past its bound"
    );
}

// ---------------------------------------------------------------- locations (steps 70-72, 75)

/// A representative location blob, in exactly the shape `view_metadata` writes.
///
/// WARNING: a literal here could drift away from what the app actually writes, so it is
/// checked against `KNOWN_VIEW_KEYS` below - add or rename a field and the test says so.
///
/// It carries a custom gradient (`palette_custom`) deliberately, even though that field is
/// optional in real files: the sample is the fullest shape the reader must accept, and a sample
/// that omitted the one variable-length field would leave the parser's hardest input untested.
const SAMPLE_LOCATION: &str = "app=Fractadyne\nversion=0.2.40\nformat_version=1\n\
saved_unix=1787401025\nsaved=2026-08-22 10:57:05 UTC\nnotes=hero\nfractal=Mandelbrot\n\
julia=0\njulia_c_re=0.00000000000000000e0\njulia_c_im=0.00000000000000000e0\n\
center_re=-1.7688142728350613080035161139012583033818929344327473679816125832\n\
center_im=0.0000505988919638538088127175518550855307415194377517168044839680\n\
upp=1.00000000000000000e-45\nupp_log2=-1.49500000000000000e2\nzoom=6.60e43\n\
max_iter=60000\nauto_iter=1\npalette=0\npalette_id=ember\ncycle=0.27\noffset=0.1\naa=1\n\
palette_custom=0,0.25,0.5,0,0,0,1,1,0.2,0.1,1,0,0,0,0,0,0;\
0.5,0.75,1,1,0.2,0.1,1,1,1,1,1,5,1,0.17,0.67,0.83,0.33\n";

/// The sample above must stay in step with the reader's own key list: every key the reader
/// knows appears in it, and it carries no key the reader would report as unknown.
/// Keys the sample deliberately does NOT carry, each for a stated reason. ⭐An explicit list rather
/// than a loose rule: adding a key to the reader still forces a decision here, which is the whole
/// job of the test below.
///
/// - `thumb` is a base64 PNG of tens of kilobytes — a source literal is the wrong place for it, and
///   it is exercised by its own round-trip tests instead.
/// - `checksum` is DERIVED from the other fields, so a hand-written one would be wrong the moment
///   anything else in the sample changed. `view_text.rs` covers it against a computed value.
/// - `center_re_expr` / `center_im_expr` / `center_re_offset` / `center_im_offset` appear ONLY when
///   the center was entered as a re-derivable expression (see `center_expr_metadata`); an ordinary
///   view — which the sample is — carries none of them, and their round-trip has its own selftest.
/// - `formula` / `formula_params` appear ONLY in a Custom view (see `custom_formula_metadata`); the
///   sample is a built-in view, and their round trip is `a_custom_view_round_trips_its_formula`.
///   `formula_slice` appears ONLY where that formula is sliced (format 8); its round trip is the
///   selftest group `formula-slice`.
/// - `rule` / `pattern` / `pattern_origin` / `pattern_generation` / `generation` / `pattern_name`
///   appear ONLY in a Life view (see `life_metadata`); their round trip is
///   `a_life_view_round_trips_its_universe`.
/// - `lsystem` / `lsystem_order` / `lsystem_angle` / `lsystem_width` / `lsystem_colour` appear ONLY
///   in an L-system view (see `lsystem_lines`); their round trip is
///   `an_lsystem_view_round_trips_its_system`.
/// - `iter_div` ("Divide iterations") appears ONLY when it is not 1, so that an ordinary view —
///   the sample is one — is written exactly as before the key existed; its round trip is the
///   selftest `a view carries its iteration divisor`.
/// - `method` … `log_scale` (the coloring beyond the palette, `view_coloring::KEYS`) appear ONLY
///   when the picture depends on them and they are not the default, so the sample (a default Smooth
///   view) carries none; their round trip is `tests/unit/view_coloring/round_trip.rs` and the
///   selftest `view-coloring`.
/// - `dual` … `julia_view_upp_log2` (the dual view's layout and Julia pane camera) appear ONLY in a
///   dual view, which the sample is not; their round trip is the selftest `a dual view carries both
///   panes` (review 2026-11-16, finding 8).
// Grouped by hand, a comment for each group: rustfmt would put every key on its own line.
#[rustfmt::skip]
const SAMPLE_OPTIONAL_KEYS: &[&str] = &[
    "dual", "dual_split", "julia_view_center_re", "julia_view_center_im", "julia_view_upp_log2",
    // Written only by a turned view (format 7); their round trip is the selftest group
    // `view-rotation` ("a turned view's file carries its rotation").
    "rotation", "julia_view_rotation",
    "thumb", "checksum",
    "center_re_expr", "center_im_expr", "center_re_offset", "center_im_offset",
    "formula", "formula_params", "formula_slice",
    // The masses, written only by a view with masses (format 9, design/masses.md §15), their
    // momentum (format 10, §17) and their motion's time (format 11, §18).
    "mass1", "mass2", "mass3", "mass4", "masses_falloff", "masses_momentum", "masses_time",
    // The mirrors and lenses, written only by a view with elements (format 12, design/optics.md §14).
    "element1", "element2", "element3", "element4", "elements_softness",
    "rule", "pattern", "pattern_origin", "pattern_generation", "generation", "pattern_name",
    // A Life view's coloring, written only when it is not State (design/automata.md §12).
    "life_coloring", "life_coloring_setting",
    "lsystem", "lsystem_order", "lsystem_angle", "lsystem_width", "lsystem_colour",
    "iter_div",
    "method", "stripe_freq", "stripe_tail", "stripe_tail_len", "interior", "interior_palette", "interior_fit", "trap",
    // Written only for a view colored by the orbit's shape (F3).
    "orbit_shape",
    "shape_tail",
    "shape_tail_len",
    // Written only when the period colors the inside (D3).
    "interior_period_shade",
    "interior_period_strength",
    // Written only with a trap moved, turned or sized (F4).
    "trap_x", "trap_y", "trap_rotation", "trap_size", "trap_phase", "trap_harmonics", "trap_sine_harmonics",
    "trap_pivot_x", "trap_pivot_y", "interior_trap_pivot_x", "interior_trap_pivot_y",
    "interior_trap", "interior_trap_x", "interior_trap_y", "interior_trap_rotation", "interior_trap_size", "interior_trap_phase",
    "interior_trap_harmonics", "interior_trap_sine_harmonics",
    // Written only when a trap the picture uses is the vibrating ring (coloring plan §12).
    "trap_wave", "trap_lobes", "trap_amplitude", "interior_trap_wave", "interior_trap_lobes", "interior_trap_amplitude",
    // ...or the ripples.
    "trap_rings",
    "interior_trap_rings",
    // ...or the vibrating polygon.
    "trap_sides",
    "trap_edge_mode",
    "trap_edges",
    "interior_trap_sides",
    "interior_trap_edge_mode",
    "interior_trap_edges",
    // ...or the drum.
    "trap_drum",
    "trap_mode_m",
    "trap_mode_n",
    "trap_mode2",
    "trap_mode2_m",
    "trap_mode2_n",
    "interior_trap_drum",
    "interior_trap_mode_m",
    "interior_trap_mode_n",
    "interior_trap_mode2",
    "interior_trap_mode2_m",
    "interior_trap_mode2_n",
    // Written only when a trap the picture uses is the outline (F4, part 4).
    "trap_outline", "trap_outline_name",
    // Written only with the trap's tail on (F4, part 5).
    "trap_tail", "trap_tail_len",
    // Written only for a Smooth view with a band texture (E1).
    "band_texture", "band_texture_amount", "band_texture_near",
    // ...and only with a statistic layer (E3).
    "stat_layer", "stat_layer_blend", "stat_layer_contrast", "stat_layer_opacity",
    // ...and only with a statistic bump (E4).
    "stat_bump", "stat_bump_height",
    // ...and only with a gloss (E5).
    "stat_gloss", "stat_gloss_amount",
    // Written only with an angle coloring on (D1).
    "angle_phase", "binary_decomposition", "binary_decomposition_strength",
    "light", "light_angle", "light_height", "glow", "glow_strength", "glow_width",
    // Written only with the relief light on, and its slope from the distance (C5).
    "light_steep", "light_steep_px", "light_highlight", "light_shininess", "light_highlight_color",
    "palette_mode", "palette_lo", "palette_hi", "interior_color",
    "normalize_live", "normalize_fit", "log_scale", "palette_aa",
    "palette_brightness", "palette_contrast", "palette_saturation", "palette_oklab", "julia_linked",
    // Written only for a view colored through a coloring hook (format 5).
    "coloring_hook", "coloring_hook_params",
    // Written only away from their defaults (C2), and Equalize colors (C6).
    "transfer", "wrap", "steps", "equalize",
    // Written only with the edge shading on (C3).
    "edge", "edge_inside", "edge_width", "edge_strength", "edge_curve", "edge_color",
    // Written only with the equipotential lines on (C10).
    "equipotentials", "equipotential_spacing", "equipotential_width", "equipotential_strength", "equipotential_color",
    // ...or the rays (D1).
    "equipotential_rays",
];

#[test]
fn the_sample_location_covers_every_view_key() {
    for k in crate::export::KNOWN_VIEW_KEYS {
        if SAMPLE_OPTIONAL_KEYS.contains(k) {
            continue;
        }
        // ⭐A legacy alias is READ-ONLY compatibility — the writer never emits it, so the sample
        // (which mirrors what the writer produces) must not carry it. Derived from the alias table
        // rather than listed by hand, so adding a future alias needs no edit here.
        if crate::export::LEGACY_VIEW_KEYS.iter().any(|(old, _)| old == k) {
            continue;
        }
        // `julia=0` is the one legitimately-empty-looking value (a flag, not a string).
        assert!(
            !meta_get(SAMPLE_LOCATION, k).is_empty() || *k == "julia",
            "the sample location is missing {k:?} - view_metadata's fields have moved"
        );
    }
    for line in SAMPLE_LOCATION.lines().filter(|l| !l.is_empty()) {
        let k = line.split_once('=').expect("key=value").0;
        assert!(
            crate::export::KNOWN_VIEW_KEYS.contains(&k),
            "the sample location carries {k:?}, which the reader does not know"
        );
    }
}

/// Checklist step 72, "Share location produces a shareable string for the current view".
/// The failure that matters is asymmetry - the app writing a location its own Apply button
/// then refuses - so this runs our own output back through the gate every paste goes
/// through, and confirms the gate still refuses what it exists to refuse.
#[test]
fn share_string_round_trip() {
    assert_eq!(
        location_text_verdict(SAMPLE_LOCATION),
        Ok(()),
        "our own location was refused"
    );
    // Whitespace a clipboard round trip adds must not change the verdict.
    let padded = format!("\r\n  {SAMPLE_LOCATION}  \n\n");
    assert_eq!(
        location_text_verdict(&padded),
        Ok(()),
        "refused after a clipboard round trip"
    );
    // A hand-trimmed location - coordinates only, no app tag - is still a location.
    assert_eq!(
        location_text_verdict("center_re=-0.75\ncenter_im=0.1\nupp_log2=-40\n"),
        Ok(())
    );
    // And the refusals, each for its own reason.
    assert!(location_text_verdict("").is_err(), "empty text accepted");
    assert!(
        location_text_verdict("   \n\t ").is_err(),
        "whitespace accepted"
    );
    assert!(
        location_text_verdict("the quick brown fox\njumped=over\n").is_err(),
        "arbitrary text accepted as a location"
    );
    // Oversized. It must be refused for its SIZE, so the text is a perfectly good location
    // repeated past the bound - `x=1` padding would be refused as "not a location" whether
    // the size bound existed or not, and would prove nothing about it.
    let huge = SAMPLE_LOCATION.repeat(SHARE_MAX / SAMPLE_LOCATION.len() + 2);
    assert!(
        huge.len() > SHARE_MAX,
        "the oversize case is not actually oversized"
    );
    assert_eq!(
        location_text_verdict(&huge),
        Err("Nothing to load (or text too large).".to_string()),
        "oversized text accepted"
    );
    // ...and the two refusals stay distinguishable, so a caller can say which happened.
    assert_eq!(
        location_text_verdict("hello"),
        Err("Not a Fractadyne location.".to_string())
    );
    // The center survives the trip at full precision - a share string that rounded the
    // coordinate to f64 would still parse, look right, and land somewhere else entirely.
    let digits = meta_get(SAMPLE_LOCATION, "center_re");
    let back = fractadyne_core::parse_bf(&digits).expect("center parses");
    let round = fractadyne_core::to_decimal_string(&back);
    assert!(
        round.starts_with(&digits[..40]),
        "the shared center lost digits: {digits} -> {round}"
    );
}

/// Checklist step 70, "a bookmark is saved with a usable name and restores the exact view".
/// A bookmark is a name plus a location blob, persisted as TOML, so what can silently break
/// is the file round trip - and the coordinate is exactly the part a lossy round trip would
/// damage invisibly, since a truncated deep center still renders a picture.
#[test]
fn bookmark_round_trip() {
    let saved = BookmarkFile {
        bookmark: vec![
            Bookmark {
                name: "Hero 6.6e43x".into(),
                meta: SAMPLE_LOCATION.to_string(),
                thumb: "1787401025-0".into(),
            },
            // An auto-named bookmark with no thumbnail yet: the shape `add_bookmark`
            // creates before the preview screenshot is harvested.
            Bookmark {
                name: "Mandelbrot 1.00x".into(),
                meta: SAMPLE_LOCATION.to_string(),
                thumb: String::new(),
            },
        ],
    };
    let text = toml::to_string_pretty(&saved).expect("bookmarks serialize");
    let read: BookmarkFile = toml::from_str(&text).expect("bookmarks parse back");

    assert_eq!(
        read.bookmark.len(),
        2,
        "a bookmark was lost in the file round trip"
    );
    for (a, b) in saved.bookmark.iter().zip(&read.bookmark) {
        assert_eq!(a.name, b.name, "the name changed");
        assert_eq!(a.meta, b.meta, "the location blob changed");
        assert_eq!(a.thumb, b.thumb, "the thumbnail id changed");
    }
    // The restored blob is still an acceptable location, and still carries every digit.
    let restored = &read.bookmark[0].meta;
    assert_eq!(location_text_verdict(restored), Ok(()));
    assert_eq!(
        meta_get(restored, "center_re"),
        meta_get(SAMPLE_LOCATION, "center_re"),
        "the bookmarked center did not survive the file"
    );
    // A file written by an older build (no `thumb` field) must still load.
    let old = "[[bookmark]]\nname = \"Old\"\nmeta = \"center_re=-0.5\\n\"\n";
    let read: BookmarkFile = toml::from_str(old).expect("a pre-thumbnail bookmarks file");
    assert_eq!(read.bookmark.len(), 1);
    assert!(read.bookmark[0].thumb.is_empty());
}

/// Checklist step 71, "delete a bookmark; the list stays consistent". Deletion is by INDEX
/// from a drawn row, which is the part that goes wrong: delete the wrong one, or leave the
/// thumbnail id of a deleted entry behind, and the list and the thumbnail folder disagree.
///
/// WARNING: the row also asked for a RENAME. There is no rename control - the Bookmarks
/// dialog offers Add, Go and Delete only - so that half was not enforceable and the row has
/// been corrected to what the app can actually do.
#[test]
fn bookmark_delete_keeps_the_list_consistent() {
    let make = || -> Vec<Bookmark> {
        (0..4)
            .map(|i| Bookmark {
                name: format!("view {i}"),
                meta: SAMPLE_LOCATION.to_string(),
                thumb: if i == 2 {
                    String::new()
                } else {
                    format!("thumb-{i}")
                },
            })
            .collect()
    };

    // Deleting the middle entry removes that one, keeps the rest in order, and hands back
    // the thumbnail whose file the caller must now unlink.
    let mut list = make();
    assert_eq!(
        take_bookmark(&mut list, 1).as_deref(),
        Some("thumb-1"),
        "wrong thumbnail id"
    );
    let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["view 0", "view 2", "view 3"],
        "the list is not consistent after a delete"
    );
    assert!(
        !list.iter().any(|b| b.thumb == "thumb-1"),
        "the deleted thumbnail id lingers"
    );

    // The last entry - the index a drawn list is most likely to get wrong.
    let mut list = make();
    let last = list.len() - 1;
    assert_eq!(take_bookmark(&mut list, last).as_deref(), Some("thumb-3"));
    assert_eq!(list.last().unwrap().name, "view 2");

    // A bookmark with no thumbnail yet (added, screenshot not yet harvested) deletes
    // cleanly and asks for no file to be removed.
    let mut list = make();
    assert_eq!(
        take_bookmark(&mut list, 2),
        None,
        "asked to delete a file that never existed"
    );
    assert_eq!(list.len(), 3);
    assert!(!list.iter().any(|b| b.name == "view 2"));

    // A stale row index is ignored rather than panicking or deleting the wrong entry.
    let mut list = make();
    assert_eq!(
        take_bookmark(&mut list, 4),
        None,
        "a stale index removed something"
    );
    assert_eq!(take_bookmark(&mut list, usize::MAX), None);
    assert_eq!(list.len(), 4, "a stale index changed the list");

    // Emptying it is not a special case: the file round trip of an empty list must work,
    // or clearing the last bookmark would leave the old one on disk.
    let mut list = make();
    for _ in 0..4 {
        take_bookmark(&mut list, 0);
    }
    let text = toml::to_string_pretty(&BookmarkFile { bookmark: list }).expect("serialize");
    let read: BookmarkFile = toml::from_str(&text).expect("parse");
    assert!(
        read.bookmark.is_empty(),
        "an emptied list did not persist as empty"
    );
}

/// Checklist step 75, "the Gallery browses exported images and lists them". Exercised
/// against real files: what the scan must do is skip everything that is not one of our
/// exports and order the rest newest-first, and both halves are silent when wrong - a
/// gallery listing another app's PNG only fails when someone clicks it.
///
/// Partial: this covers the scan, not the click that loads the entry into the view.
#[test]
fn gallery_scan_and_load() {
    let dir = std::env::temp_dir().join(format!("fractadyne-gallery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let px = vec![0u8; 4 * 4 * 4];
    let write = |name: &str, meta: Option<&str>| {
        fractadyne_export::write_png_rgba8(&dir.join(name), 4, 4, &px, meta).expect("write png");
    };
    // Two of ours, saved a day apart, deliberately written oldest-name-first so a scan
    // that just returned directory order would fail.
    let older = SAMPLE_LOCATION.replace("saved_unix=1787401025", "saved_unix=1787300000");
    write("a-older.png", Some(&older));
    write("b-newer.png", Some(SAMPLE_LOCATION));
    // Another app's export, an export whose metadata never wrote, and a plain file.
    write(
        "c-other-app.png",
        Some("app=SomethingElse\ncenter_re=-0.5\n"),
    );
    write("d-no-metadata.png", None);
    std::fs::write(dir.join("e-notes.txt"), b"not an image").expect("write txt");

    let found = scan_gallery_dir(&dir);
    let names: Vec<String> = found
        .iter()
        .map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        names,
        ["b-newer.png", "a-older.png"],
        "the gallery listed the wrong files, or in the wrong order"
    );
    // The blob comes back whole, so opening the entry gets the same location that was saved.
    assert_eq!(found[0].1.trim_end(), SAMPLE_LOCATION.trim_end());
    assert_eq!(location_text_verdict(&found[0].1), Ok(()));

    // A folder that does not exist is empty, not a panic (the gallery folder is a
    // remembered path and may have been deleted between runs).
    assert!(scan_gallery_dir(&dir.join("gone")).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- launch (steps 2, 3)

/// Checklist step 2, "the title bar shows Fractadyne v<version> (build <n>, g<commit>) and the version
/// matches the release being tested". The second clause is the one a machine can hold: the
/// title must carry the CRATE's version, so a release built from a tree whose Cargo.toml was
/// never bumped cannot present itself as the version on the tin.
#[test]
fn title_string_matches_version() {
    let t = window_title();
    assert!(t.starts_with("Fractadyne v"), "title is {t:?}");
    assert!(
        t.contains(env!("CARGO_PKG_VERSION")),
        "the title {t:?} does not carry the crate version {}",
        env!("CARGO_PKG_VERSION")
    );
    // `(build N, g<sha>)` with a real number: the build counter is what distinguishes two
    // binaries of the same version, and it is the first thing an issue report is read for.
    let (build, git) = t
        .rsplit_once("(build ")
        .and_then(|(_, r)| r.strip_suffix(')'))
        .and_then(|r| r.split_once(", "))
        .expect("title has no (build N, <commit>) suffix");
    assert!(
        !build.is_empty() && build.chars().all(|c| c.is_ascii_digit()),
        "build counter is {build:?}"
    );
    // The commit field's PRESENCE AND SHAPE, and no further. It must not fail on `-dirty`: this
    // is an ordinary unit test, run on dirty trees by construction during development. The
    // refusal of a dirty build lives where a dirty build is genuinely wrong — publish-share.ps1.
    assert!(git_field_well_formed(git), "commit field is {git:?}");
}

/// `g<7-40 hex>` with an optional `-dirty` / `-archive`, or `git unknown`.
fn git_field_well_formed(git: &str) -> bool {
    if git == "git unknown" {
        return true;
    }
    let Some(rest) = git.strip_prefix('g') else {
        return false;
    };
    let sha = rest
        .strip_suffix("-dirty")
        .or_else(|| rest.strip_suffix("-archive"))
        .unwrap_or(rest);
    (7..=40).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit())
}

/// The shape check must be able to go red — a check that accepts everything is not one.
#[test]
fn git_field_shape_rejects_malformed() {
    for ok in ["g4e86e0e", "g4e86e0e0a-dirty", "g4e86e0e-archive", "git unknown"] {
        assert!(git_field_well_formed(ok), "{ok:?} should be accepted");
    }
    for bad in ["", "4e86e0e", "g", "g4e86", "gXYZ1234", "g4e86e0e-wip", "unknown", "g4e86e0e-dirty-dirty"] {
        assert!(!git_field_well_formed(bad), "{bad:?} should be rejected");
    }
}

/// Checklist step 3, "the welcome dialog appears on first run and closes without reappearing".
/// Also pins the harness rule: a modal in front of `--livetest` blocked its tour for a whole
/// session once, and it looked like a hang rather than a dialog.
#[test]
fn welcome_shows_once() {
    assert!(
        welcome_should_open(false, false),
        "no welcome on a fresh profile"
    );
    assert!(
        !welcome_should_open(true, false),
        "the welcome came back after being dismissed"
    );
    assert!(
        !welcome_should_open(false, true),
        "a modal in front of a harness run"
    );
    assert!(!welcome_should_open(true, true));
    // And the dismissal has to SURVIVE, or "once" means once per launch. The session field is
    // written as the negation of the dialog being open (`welcome_seen = !welcome_open`).
    let seen = fractadyne_state::SessionState {
        welcome_seen: true,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&seen).expect("serialize");
    let back: fractadyne_state::SessionState = toml::from_str(&text).expect("parse");
    assert!(
        back.welcome_seen,
        "welcome_seen did not survive a save/load"
    );
    assert!(!welcome_should_open(back.welcome_seen, false));
}

/// The LIVE TEST banner: on by default for a windowed harness run, forcibly on or off by flag,
/// and — the safety property — `--no-test-banner` wins when both flags are present, so it can only
/// ever end up hidden by accident, never shown over a capture that wanted it clean.
#[test]
fn test_banner_defaults_on_for_harness_and_off_wins() {
    // Default: follows launched_for_a_task.
    assert!(test_banner_on(true, false, false), "a harness window is unlabeled");
    assert!(!test_banner_on(false, false, false), "an interactive window wears a test banner");
    // Explicit overrides.
    assert!(test_banner_on(false, true, false), "--test-banner did not force it on");
    assert!(!test_banner_on(true, false, true), "--no-test-banner did not hide it");
    // Both flags → OFF is the safe resolution (a clean --uitest bundle is never accidentally banded).
    assert!(!test_banner_on(true, true, true), "--no-test-banner must win over --test-banner");
    assert!(!test_banner_on(false, true, true));
}

// ---------------------------------------------------------------- dual view (steps 45-47)

/// Checklist step 45, "the window splits; left is the parameter set, right is the Julia".
/// The split is a fraction the viewer drags, so the invariants are: the two panels never
/// overlap, both stay inside the window, neither collapses to nothing, and the divider stays
/// where the clamp allows even when a script or a corrupt session asks for something absurd.
#[test]
fn dual_view_splits_the_viewports() {
    use crate::ui::central::{dual_panel_at, dual_panel_rects};
    let full = egui::Rect::from_min_max(egui::pos2(20.0, 30.0), egui::pos2(1300.0, 830.0));
    for split in [
        -5.0f32,
        0.0,
        DUAL_SPLIT_MIN,
        0.34,
        0.5,
        0.7,
        DUAL_SPLIT_MAX,
        1.0,
        99.0,
    ] {
        let (l, r) = dual_panel_rects(full, split);
        assert!(
            l.width() > 0.0 && r.width() > 0.0,
            "split {split}: a panel collapsed"
        );
        assert!(l.max.x <= r.min.x, "split {split}: the panels overlap");
        assert!(
            l.min.x == full.min.x && r.max.x == full.max.x,
            "split {split}: outside the window"
        );
        assert!(
            l.min.y == full.min.y && l.max.y == full.max.y,
            "split {split}: wrong height"
        );
        // The gap between them is the drag handle, and it must stay grabbable.
        let gap = r.min.x - l.max.x;
        assert!(gap >= 4.0, "split {split}: the separator is {gap}px wide");
        // A point in each panel belongs to that panel, and the separator belongs to neither.
        assert_eq!(
            dual_panel_at(full, split, egui::pos2(l.center().x, l.center().y)),
            Some(false)
        );
        assert_eq!(
            dual_panel_at(full, split, egui::pos2(r.center().x, r.center().y)),
            Some(true)
        );
        assert_eq!(
            dual_panel_at(full, split, egui::pos2(l.max.x + gap * 0.5, l.center().y)),
            None
        );
        assert_eq!(
            dual_panel_at(full, split, egui::pos2(full.max.x + 50.0, l.center().y)),
            None
        );
    }
    // An out-of-range split is CLAMPED, not honored: the divider must stay somewhere the
    // viewer can drag it back from.
    let (wide_l, _) = dual_panel_rects(full, 99.0);
    let (max_l, _) = dual_panel_rects(full, DUAL_SPLIT_MAX);
    assert_eq!(
        wide_l.width(),
        max_l.width(),
        "an absurd split was not clamped"
    );
}

/// Checklist step 46, "the Julia side zooms independently". Every gesture in the dual view is
/// routed by which panel the pointer is in, so what makes the two sides independent is that
/// no point is ever claimed by both — sweep the whole width and check exactly that.
#[test]
fn julia_viewport_zooms_independently() {
    use crate::ui::central::dual_panel_at;
    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1280.0, 720.0));
    let split = 0.5f32;
    let (mut param, mut julia, mut neither) = (0, 0, 0);
    let mut last = None;
    for i in 0..=1280 {
        let at = dual_panel_at(full, split, egui::pos2(i as f32, 360.0));
        match at {
            Some(false) => param += 1,
            Some(true) => julia += 1,
            None => neither += 1,
        }
        // The panels are contiguous: the answer changes at most twice across the sweep
        // (parameter → separator → Julia), never flickering back and forth.
        if let Some(prev) = last {
            if prev != at {
                assert!(
                    matches!((prev, at), (Some(false), None) | (None, Some(true))),
                    "the panel assignment jumped {prev:?} -> {at:?} at x={i}"
                );
            }
        }
        last = Some(at);
    }
    assert!(
        param > 500 && julia > 500,
        "panels are lopsided: {param} vs {julia}"
    );
    assert!(
        (1..=8).contains(&neither),
        "the separator covers {neither}px"
    );
}

/// The picker's "Show" axis is three states over two booleans, and only three of the four
/// combinations are legal. The illegal fourth used to be prevented only by GRAY — a disabled
/// checkbox — which is a promise the state machine now has to keep on its own, because
/// scripts, session loads and the toolbar all reach the same two flags.
///
/// Both directions, over the real functions the picker uses.
#[test]
fn show_mode_round_trips_the_three_states() {
    for m in [ShowMode::Set, ShowMode::Julia, ShowMode::Both] {
        let (dual, julia) = show_mode_flags(m);
        assert_eq!(
            show_mode_of(dual, julia),
            m,
            "{m:?} did not survive flags -> mode"
        );
    }
    // Each mode maps to a DIFFERENT pair — without this, a mapping that returned the same
    // flags for everything would satisfy the round trip above.
    let flags: Vec<(bool, bool)> = [ShowMode::Set, ShowMode::Julia, ShowMode::Both]
        .iter()
        .map(|m| show_mode_flags(*m))
        .collect();
    assert_eq!(flags, [(false, false), (false, true), (true, false)]);

    // Entering the dual view must CLEAR `julia_mode`, not leave it set underneath: that flag
    // is what a session and an exported view record, so a stale `true` would reload a dual
    // view as a full-window Julia.
    assert_eq!(
        show_mode_flags(ShowMode::Both).1,
        false,
        "dual must not carry julia_mode"
    );

    // ...but a pair written by an older build, or by hand, still has to read as what the
    // renderer actually draws — the dual path paints both panes whatever `julia_mode` says.
    assert_eq!(show_mode_of(true, true), ShowMode::Both);
}

/// Checklist step 47, "turn off dual view and Julia mode; returns cleanly to the single
/// Mandelbrot view". The part that can silently go wrong is the formula guard: dual pairs a
/// formula with its Julia, so a formula with no Julia must not be able to enter it — Newton
/// has no free parameter, and a dual view of it would render an empty right panel.
#[test]
fn leaving_dual_restores_the_single_view() {
    // Every formula agrees with itself about whether it has a Julia.
    for f in FractalKind::ALL {
        assert_eq!(
            f.supports_julia(),
            f != FractalKind::Newton,
            "{} disagrees about having a Julia",
            f.name()
        );
    }
    // Leaving dual restores the single view's own framing: `reset_to` puts the parameter
    // panel back at the formula's default center and 1x, whatever the Julia panel was doing.
    let mut vp = fractadyne_core::Viewport::new(1280.0, 720.0);
    vp.set_center_log2mag(
        fractadyne_core::BigFloat::from_f64(-0.743, 64),
        fractadyne_core::BigFloat::from_f64(0.131, 64),
        60.0,
    );
    let (cx, cy) = FractalKind::Mandelbrot.default_center();
    vp.reset_to(cx, cy);
    assert!((vp.magnification() - 1.0).abs() < 1.0e-9);
    let (x, y) = vp.center_f64();
    assert!((x - cx).abs() < 1.0e-15 && (y - cy).abs() < 1.0e-15);
}

/// The offline dual render splits the same way the live divider does, and the two panel
/// widths must SUM to the requested frame width — rounding both independently loses or gains
/// a column, so a rendered tour would not be the size that was asked for.
#[test]
fn dual_panel_widths_sum_to_the_frame() {
    for width in [2u32, 3, 16, 17, 640, 1281, 1920, 3841] {
        for split in [-1.0f32, 0.0, 0.15, 0.34, 0.5, 0.85, 1.0, 7.0] {
            let (l, r) = dual_panel_widths(width, split);
            assert_eq!(l + r, width, "{width}px at split {split}: {l} + {r}");
            assert!(
                l >= 1 && r >= 1,
                "{width}px at split {split}: a panel collapsed"
            );
        }
    }
}

// ---------------------------------------------------------------- coloring (step 59)

/// Checklist step 59, "the palette animates smoothly at the set speed and stops cleanly when
/// disabled". Simulated over many frames rather than asserted on one step, because the
/// failures are cumulative: a phase that creeps out of 0..1, a ping-pong that sticks at an
/// end stop, or an "Off" that still moves.
#[test]
fn palette_animation_advances_and_stops() {
    let step = 0.35_f32 * (1.0 / 60.0); // speed 0.35 at 60 fps

    // Forward and reverse both wrap, and both keep the phase in range.
    for mode in [PaletteAnim::Forward, PaletteAnim::Reverse] {
        let (mut o, mut d) = (0.5_f32, 1.0_f32);
        let start = o;
        let mut moved = false;
        for _ in 0..600 {
            let (no, nd) = palette_anim_step(mode, o, d, step);
            assert!(
                (0.0..=1.0).contains(&no),
                "{mode:?}: phase left the palette at {no}"
            );
            moved |= (no - start).abs() > 1.0e-6;
            o = no;
            d = nd;
        }
        assert!(moved, "{mode:?}: the palette never moved");
    }

    // Ping-pong reverses at both ends and visits both of them.
    let (mut o, mut d) = (0.5_f32, 1.0_f32);
    let (mut hi, mut lo) = (false, false);
    for _ in 0..600 {
        let (no, nd) = palette_anim_step(PaletteAnim::PingPong, o, d, step);
        assert!(
            (0.0..=1.0).contains(&no),
            "ping-pong left the palette at {no}"
        );
        hi |= no >= 1.0;
        lo |= no <= 0.0;
        o = no;
        d = nd;
    }
    assert!(
        hi && lo,
        "ping-pong did not reach both ends (hi {hi}, lo {lo})"
    );

    // Off holds still — including at a nonzero step, which is the case that matters: the
    // caller keeps ticking, so "stops cleanly" has to be true of the step itself.
    let (o, d) = palette_anim_step(PaletteAnim::Off, 0.42, 1.0, step);
    assert_eq!(
        (o, d),
        (0.42, 1.0),
        "the palette moved while animation was off"
    );
}

// ---------------------------------------------------------------- export (step 76)

/// Checklist step 76, "press Ctrl+S and an image is written ... the app reports where it
/// went". The name is the part that goes wrong silently: two formulas have a space in their
/// name, and a snapshot called `fractadyne_Burning Ship_….png` is awkward everywhere a path
/// is pasted unquoted. Partial — that the write happens and is reported is a human check.
#[test]
fn snapshot_writes_a_file() {
    for f in FractalKind::ALL {
        let n = export_file_name(f.name(), 1_787_401_025, "png");
        assert!(!n.contains(' '), "{}: {n:?} has a space in it", f.name());
        assert!(n.starts_with("fractadyne_") && n.ends_with(".png"), "{n:?}");
        assert!(
            !n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']),
            "{n:?} is not a legal filename"
        );
    }
    // The stamp sorts chronologically, so a folder of snapshots reads in the order taken.
    let a = export_file_name("Mandelbrot", 1_787_401_025, "png");
    let b = export_file_name("Mandelbrot", 1_787_401_026, "png");
    let c = export_file_name("Mandelbrot", 1_787_500_000, "png");
    assert!(
        a < b && b < c,
        "snapshot names do not sort by time: {a} {b} {c}"
    );
    // The extension follows the chosen format rather than being assumed.
    assert!(export_file_name("Mandelbrot", 0, "exr").ends_with(".exr"));
}

// ---------------------------------------------------------------- help & settings (89-92)

/// Checklist steps 89 and 95, "the About panel's Deep-zoom arithmetic line names the
/// arithmetic that has actually run and what the build contains".
#[test]
fn about_names_the_running_backend() {
    // ⚠The two halves are different questions. The build's CONTENTS are compile-time; what has
    // RUN is stamped by orbits finishing — a line that named a backend nothing had run would be
    // reading configuration, the failure the observation mask exists to prevent. The mask is
    // PROCESS-WIDE and other tests in this binary build orbits concurrently, so "no orbit here,
    // so it must say none" held only when this test won the race (it failed ~half of full runs,
    // 2026-09-27). The invariant that holds in any process: the line names exactly what has run.
    // The mask only gains bits, so bracket the line between two reads of it.
    let before = fractadyne_core::observed_backends();
    let line = crate::help::about_arithmetic_line();
    let after = fractadyne_core::observed_backends();
    assert!(line.starts_with("Deep-zoom arithmetic: "), "{line:?}");
    assert!(line.contains("this build contains: "), "{line:?}");
    // The carrier is in every build, accelerated or not.
    assert!(line.contains("astro-float"), "{line:?}");
    let ran = line["Deep-zoom arithmetic: ".len()..].split(" (this build contains").next().unwrap_or_default();
    let named: Vec<&str> = if ran.starts_with("none") {
        vec![]
    } else {
        ran.trim_start_matches("MIXED — ").split(" + ").collect()
    };
    assert!(
        named.iter().all(|n| after.contains(n)),
        "the About line claims a backend that never ran: {line:?} (observed {after:?})"
    );
    assert!(
        before.iter().all(|b| named.contains(b)),
        "the About line hides a backend that has run: {line:?} (observed {before:?})"
    );
    // Which build this is, asked of the RUNTIME rather than of a cargo feature: `rug` is a
    // feature of the core crate, so a `cfg` here would be a guess about someone else's build
    // — and one that silently reads false, turning the accelerated case into no test at all.
    let contents = line
        .split("this build contains: ")
        .nth(1)
        .unwrap_or_default();
    if contents.contains("rug") {
        // The accelerated build must report the C libraries that did the arithmetic, not
        // just the wrapper: MPFR and GMP versions are the whole point of the line there.
        assert!(
            line.contains("MPFR") && line.contains("GMP"),
            "the accelerated build names rug but no library versions: {line:?}"
        );
    } else {
        assert!(
            contents.trim_end_matches(").").trim() == "astro-float",
            "the standard build should contain astro-float alone: {contents:?}"
        );
    }
}

/// The Go-to dialog's polar entry composes `x0 + r·cos θ`, `y0 + r·sin θ` as EXPRESSIONS and hands
/// them to the same coordinate evaluator `apply_goto` uses (`parse_bf_prec`). This pins that the
/// composed strings evaluate to the right point, in all three angle units, and that empty fields
/// read as 0 — the math that makes the feature correct, and the part the UI can't show.
#[test]
fn compose_polar_evaluates_to_the_offset_polar_point() {
    let prec = 160usize;
    let ev = |s: &str| fractadyne_core::to_f64(&fractadyne_core::parse_bf_prec(s, prec).expect(s));
    let inv_root2 = std::f64::consts::FRAC_1_SQRT_2; // cos 45° = sin 45° = 1/√2

    // Offset (-0.5, 0.1) + 0.25 at 45°.
    let (re, im) = crate::compose_polar("-0.5", "0.1", "0.25", "45", crate::AngleUnit::Degrees);
    assert!((ev(&re) - (-0.5 + 0.25 * inv_root2)).abs() < 1e-12, "re={re}");
    assert!((ev(&im) - (0.1 + 0.25 * inv_root2)).abs() < 1e-12, "im={im}");

    // Radians: cos π ≈ -1.
    let (re_r, _) = crate::compose_polar("0", "0", "1", "3.14159265358979", crate::AngleUnit::Radians);
    assert!((ev(&re_r) - (-1.0)).abs() < 1e-9, "re={re_r}");

    // Turns: a quarter turn is 90°, so sin = 1.
    let (_, im_t) = crate::compose_polar("0", "0", "1", "1/4", crate::AngleUnit::Turns);
    assert!((ev(&im_t) - 1.0).abs() < 1e-9, "im={im_t}");

    // Empty fields read as 0 and still compose to a valid, evaluable expression (the origin).
    let (re_e, im_e) = crate::compose_polar("", "", "", "", crate::AngleUnit::Degrees);
    assert!(ev(&re_e).abs() < 1e-12 && ev(&im_e).abs() < 1e-12, "re={re_e} im={im_e}");
}

/// A failed Go-to names the FIELD and quotes the evaluator's reason with its character position,
/// one line per failed input — the replacement for the old "Invalid input — check the coordinates
/// and zoom.", which told the user nothing about which box or what was wrong.
#[test]
fn goto_error_names_the_field_and_the_position() {
    let re = fractadyne_core::parse_real_expr("−0.5", 64).unwrap_err(); // typographic minus
    let im = fractadyne_core::parse_real_expr("0.25i", 64).unwrap_err(); // imaginary in a real field
    let msg = crate::goto_error_message(Some(&re), Some(&im), Some("abc"));
    let lines: Vec<&str> = msg.lines().collect();
    assert_eq!(lines.len(), 3, "{msg}");
    assert!(lines[0].starts_with("Re: unexpected '−'") && lines[0].contains("(at character 1)"), "{}", lines[0]);
    assert!(lines[1].starts_with("Im: ") && lines[1].contains("without the i"), "{}", lines[1]);
    assert!(lines[2].starts_with("Zoom: cannot read \"abc\""), "{}", lines[2]);
    // Only the failed inputs are mentioned.
    assert_eq!(crate::goto_error_message(None, None, Some("")).lines().count(), 1);
    assert!(crate::goto_error_message(None, Some(&im), None).starts_with("Im: "));
}

/// Polar entry is checked field by field BEFORE composition, so the message points into the
/// text the user typed ("r: … at character 2") — never into the composed `(x0) + (r)*cos(…)`.
#[test]
fn polar_fields_are_validated_by_name_before_composition() {
    assert_eq!(crate::polar_field_error("", "", "", ""), None, "empty fields read as 0");
    assert_eq!(crate::polar_field_error("-0.5", "0", "1/4", "45"), None);
    let msg = crate::polar_field_error("-0.5", "0", "1//4", "45°").unwrap();
    let lines: Vec<&str> = msg.lines().collect();
    assert_eq!(lines.len(), 2, "{msg}");
    assert!(lines[0].starts_with("r: ") && lines[0].contains("(at character 3)"), "{}", lines[0]);
    assert!(lines[1].starts_with("θ: ") && lines[1].contains("radians"), "{}", lines[1]);
}

/// The synchronous (main-thread, glitch-corrected) export path is gated on estimated WORK, not on
/// depth alone. The 2026-09-12 field case — 5120×4035, ss 4, 5,223,168 iterations at 4.4e21×,
/// below the depth threshold — must read as heavy; an ordinary quick save must not.
#[test]
fn export_work_gate_separates_the_field_case_from_a_quick_save() {
    use crate::export::{export_is_heavy, export_nominal_steps, SYNC_EXPORT_MAX_STEPS};
    let field = export_nominal_steps(5120, 4035, 4, 5_223_168);
    assert!(field > 1_000 * SYNC_EXPORT_MAX_STEPS, "field case {field} is not overwhelmingly heavy");
    assert!(export_is_heavy(field));
    // A 1080p PNG at a shallow view's iteration count is the quick save the sync path exists for.
    assert!(!export_is_heavy(export_nominal_steps(1920, 1080, 1, 5_000)));
    // 4K at 2× supersampling turns heavy past ~15,000 iterations — a deep view's ordinary count.
    assert!(!export_is_heavy(export_nominal_steps(3840, 2160, 2, 10_000)));
    assert!(export_is_heavy(export_nominal_steps(3840, 2160, 2, 20_000)));
    // Saturating: an absurd request cannot wrap around to "cheap".
    assert!(export_is_heavy(export_nominal_steps(u32::MAX, u32::MAX, u32::MAX, u32::MAX)));
}

/// The Snapshot mode round-trips through the session file's string, and anything unrecognized
/// falls back to ASKING — the only value that cannot silently start the expensive render.
#[test]
fn snapshot_mode_round_trips_and_unknown_means_ask() {
    for m in crate::SnapshotMode::ALL {
        assert_eq!(crate::SnapshotMode::from_str(m.as_str()), m);
        assert!(!m.label().is_empty());
    }
    assert_eq!(crate::SnapshotMode::from_str(""), crate::SnapshotMode::Ask);
    assert_eq!(crate::SnapshotMode::from_str("quick"), crate::SnapshotMode::Ask);
    // A fresh session file asks.
    let s: fractadyne_state::SessionState = toml::from_str("").unwrap_or_default();
    assert_eq!(crate::SnapshotMode::from_str(&s.snapshot_mode), crate::SnapshotMode::Ask);
}

/// The center expression is preserved only when it can actually gain precision: a pair of plain
/// decimals is capped at the digits typed, so nothing a deeper zoom could recover, while a rational
/// or a transcendental is re-derivable. And re-deriving a kept expression deeper genuinely narrows
/// the error toward the true value — which is the whole reason the expression, not the resolved
/// decimal, is the anchor. See `CenterExpr`, `FractadyneApp::refresh_center_expr`.
#[test]
fn center_expr_kept_only_when_re_derivable() {
    let z = fractadyne_core::parse_bf("0").unwrap();
    // Two plain decimals: nothing a deeper zoom could recover, so not kept.
    assert!(crate::CenterExpr::capture("-0.5", "0.0", z.clone(), z.clone(), 64).is_none());
    // A rational or transcendental in EITHER field is re-derivable and kept.
    assert!(crate::CenterExpr::capture("1/3", "0", z.clone(), z.clone(), 64).is_some());
    assert!(crate::CenterExpr::capture("-0.5", "0.25*cos(1)", z.clone(), z.clone(), 64).is_some());

    // Re-deriving `1/3` deeper drives the gap to the true value far below a shallow derivation's —
    // the concrete precision win a deeper zoom of a preserved expression gets.
    let truth = fractadyne_core::parse_bf_prec("1/3", 2000).unwrap();
    let err = |bits| {
        let v = fractadyne_core::parse_bf_prec("1/3", bits).unwrap();
        fractadyne_core::to_f64(&fractadyne_core::bf_sub(&v, &truth, 2000)).abs()
    };
    let (shallow, deep) = (err(64), err(600));
    assert!(deep < shallow * 1e-40, "shallow={shallow:.3e} deep={deep:.3e}");
}

/// Checklist step 91, "Help > Report an issue opens the issue reporting path correctly with
/// the app's details". Both doors, because the mailto is the fallback for anyone without a
/// GitHub account, and a broken URL there is silent — the browser simply opens nothing useful.
#[test]
fn issue_url_is_well_formed() {
    let subject = "Fractadyne issue: Rendering / image quality";
    let gh = issue_new_url(subject);
    assert!(gh.starts_with(&format!("{ISSUES_URL}/new?")), "{gh}");
    assert!(gh.contains("title=") && gh.contains("&body="), "{gh}");
    let mt = issue_mailto_url(subject);
    assert!(mt.starts_with(&format!("mailto:{REPORT_EMAIL}?")), "{mt}");
    assert!(mt.contains("subject=") && mt.contains("&body="), "{mt}");
    // Nothing that would end the URL early or split a query parameter may survive unencoded.
    for url in [&gh, &mt] {
        let query = url.split_once('?').expect("no query").1;
        for (i, part) in query.split('&').enumerate() {
            let v = part.split_once('=').expect("no key=value").1;
            assert!(
                !v.contains([' ', '#', '&', '?', '\n', '"']),
                "parameter {i} of {url} carries an unencoded reserved character: {v:?}"
            );
        }
        // The subject must be recognizable once decoded, not empty or mangled away.
        assert!(
            url.contains("Fractadyne%20issue%3A"),
            "the subject did not survive: {url}"
        );
    }
}

/// Checklist step 92, "Check for updates performs a check and reports a clear result. No
/// hang." The network half is not a unit test's business; the DECISION is, and it is where
/// a wrong answer is invisible: the check must say "up to date" only when the running version
/// really is at least the newest on the track, in both directions and across pre-releases.
#[test]
fn update_check_reaches_a_verdict() {
    use crate::update::{running_version, version_gt};
    // Newer / older / equal, including the prerelease ordering a beta track depends on.
    assert!(
        version_gt("0.2.41", "0.2.40"),
        "a newer release was not offered"
    );
    assert!(
        version_gt("0.2.40", "0.2.40-beta.1"),
        "a stable was not offered over its beta"
    );
    assert!(version_gt("0.2.40-beta.2", "0.2.40-beta.1"));
    assert!(
        !version_gt("0.2.40", "0.2.40"),
        "the running version was offered to itself"
    );
    assert!(
        !version_gt("0.2.39", "0.2.40"),
        "an OLDER release was offered as an update"
    );
    assert!(
        !version_gt("0.2.40-beta.1", "0.2.40"),
        "a beta was offered over the stable"
    );
    // The comparison basis is overridable, which is how the "update available" path is
    // exercised on a machine already running the newest build.
    assert_eq!(running_version(), env!("CARGO_PKG_VERSION"));
    std::env::set_var("FRACTADYNE_FAKE_VERSION", "0.0.1");
    let faked = running_version();
    std::env::remove_var("FRACTADYNE_FAKE_VERSION");
    assert_eq!(
        faked, "0.0.1",
        "FRACTADYNE_FAKE_VERSION did not reach the check"
    );
    assert!(
        version_gt(env!("CARGO_PKG_VERSION"), "0.0.1"),
        "the faked version verdict is wrong"
    );
}

// ---------------------------------------------------------------- tools

#[test]
fn the_battery_ships_and_declares_what_it_expects_of_every_step() {
    // gpu-validate.ps1 judges its own bundle against gpu-validate-expected.json beside it (W8):
    // a package that ships the battery without the file judges nothing, and a step the file does not
    // declare is held to exit 0 by default, which would turn a known-failing step red on every card.
    let publish = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1"));
    assert!(
        publish.contains("scripts\\gpu-validate-expected.json"),
        "publish-share.ps1 ships gpu-validate.ps1 but not gpu-validate-expected.json"
    );
    let battery = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/gpu-validate.ps1"));
    let exp: serde_json::Value =
        serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/gpu-validate-expected.json"))).expect("the file parses");
    // Every step the battery records: `Invoke-Step "name"` and the two recorded by hand (`Step = "name"`).
    let mut steps: Vec<String> = Vec::new();
    for marker in ["Invoke-Step \"", "Step = \""] {
        for (i, _) in battery.match_indices(marker) {
            let rest = &battery[i + marker.len()..];
            if let Some(end) = rest.find('"') {
                let name = &rest[..end];
                if !name.is_empty() && !name.contains('$') && !steps.iter().any(|s| s == name) {
                    steps.push(name.to_string());
                }
            }
        }
    }
    assert!(steps.len() >= 9, "read {steps:?} from gpu-validate.ps1: the scan is not finding its steps");
    for s in &steps {
        let rule = &exp["default"][s.as_str()];
        assert!(rule["exit"].as_array().is_some_and(|a| !a.is_empty()), "no default expectation for step {s}");
    }
    // The Linux battery judges itself the same way (W8): it reads the same file, every step it
    // records is declared, and its exit is the verdict's.
    let linux = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/gpu-validate.sh"));
    assert!(linux.contains("\"$HERE/gpu-validate-expected.json\""), "gpu-validate.sh does not read the expected file");
    assert!(linux.trim_end().ends_with("exit \"$VERDICT_CODE\""), "gpu-validate.sh does not exit with its verdict");
    let mut linux_steps: Vec<&str> = vec!["build-id"];
    for (i, _) in linux.match_indices("\nstep \"").chain(linux.match_indices("  step \"")) {
        let rest = &linux[i..];
        let rest = &rest[rest.find('"').unwrap() + 1..];
        let name = &rest[..rest.find('"').unwrap()];
        if !linux_steps.contains(&name) {
            linux_steps.push(name);
        }
    }
    assert!(linux_steps.len() >= 8, "read {linux_steps:?} from gpu-validate.sh: the scan is not finding its steps");
    for s in &linux_steps {
        assert!(steps.iter().any(|w| w == s), "gpu-validate.sh runs {s}, which gpu-validate.ps1 does not");
    }
    // Card keys are what the battery derives from the adapter line (the app's own slug), and every
    // rule names a step the battery runs.
    for (card, rules) in exp["adapters"].as_object().expect("adapters") {
        assert_eq!(&crate::calibration::slug(card), card, "{card} is not an adapter slug");
        for (step, rule) in rules.as_object().expect("a card's rules") {
            assert!(steps.contains(step), "{card} declares {step}, which the battery does not run");
            assert!(rule["exit"].as_array().is_some_and(|a| !a.is_empty()), "{card}/{step} declares no exit");
        }
    }
}

#[test]
fn every_package_ships_every_cards_bench_matrix_baseline() {
    // `--bench-matrix` and the self-test judge a card against its OWN baseline,
    // `benchmarks/bench-matrix-baseline-<slug>.json`, when it has one (W8). A package that copies
    // only the reference card's file leaves every other card with nothing to go red against.
    for (recipe, text, jobs) in [
        (".github/workflows/release.yml", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml")), 2), // windows + linux
        ("scripts/publish-share.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1")), 1),
        ("scripts/build-accelerated.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.ps1")), 1),
        ("scripts/build-accelerated.sh", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.sh")), 1),
    ] {
        let n = text.matches("benchmarks/bench-matrix-baseline*.json").count()
            + text.matches("benchmarks\\bench-matrix-baseline*.json").count();
        assert_eq!(n, jobs, "{recipe} copies every card's baseline {n} time(s), expected {jobs}");
    }
}

#[test]
fn only_the_share_package_ships_every_cards_golden_set() {
    // The field battery runs from the share's package and compares a card against its own golden
    // set, validation/golden/<card>/ (W8): that package must carry every card's set. A release
    // package ships the reference set alone — each set is ~90 MB and a user's card has none.
    let publish = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1"));
    assert!(
        publish.contains("Get-ChildItem (Join-Path $root \"validation\\golden\") -Directory"),
        "publish-share.ps1 does not copy the per-card golden sets"
    );
    for (recipe, text) in [
        (".github/workflows/release.yml", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml"))),
        ("scripts/build-accelerated.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.ps1"))),
        ("scripts/build-accelerated.sh", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.sh"))),
    ] {
        for line in text.lines().filter(|l| l.contains("validation/golden") || l.contains("validation\\golden")) {
            assert!(
                !line.contains("-Recurse") && !line.contains("cp -r") && !line.contains("-Directory"),
                "{recipe} copies golden subfolders into a release package: {line}"
            );
        }
    }
}

#[test]
fn the_share_package_ships_the_field_views_the_regime_rungs_soak() {
    // W9's regime rungs soak `validation/field/*.fdn` (torture.rs, live/regime/*). They run on the
    // card that fails, through the field agent and the share package, so that package must carry
    // every view a rung names.
    let publish = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1"));
    assert!(publish.contains("validation\\field\\*.fdn"), "publish-share.ps1 does not ship validation/field");
    for r in crate::harness::torture::LADDER {
        let args: &[&str] = match &r.cmd {
            crate::harness::torture::Cmd::SelfExe(a) | crate::harness::torture::Cmd::Instrumented(_, a) => a,
            crate::harness::torture::Cmd::External(..) => continue,
        };
        for w in args.windows(2).filter(|w| w[0] == "--soak-location") {
            assert!(w[1].starts_with("validation/field/") && w[1].ends_with(".fdn"), "{}: {} is not a shipped field view", r.id, w[1]);
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(w[1]);
            assert!(file.exists(), "{}: {} is not in the tree", r.id, w[1]);
        }
    }
}

#[test]
fn every_package_ships_the_replay_fixtures() {
    // `--selftest`'s replay group reads `validation/replays/*.jsonl` beside the binary (`anchored`).
    // A package that leaves them out turns three of its checks VACUOUS on every installed copy —
    // which is how W6's field build found it (dev.9, RX 6800 XT, 2026-10-14). Every recipe that
    // builds a package must carry them.
    for (recipe, text) in [
        (".github/workflows/release.yml", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml"))),
        ("scripts/publish-share.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1"))),
        ("scripts/build-accelerated.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.ps1"))),
    ] {
        let n = text.matches("validation/replays/*.jsonl").count() + text.matches("validation\\replays\\*.jsonl").count();
        let jobs = if recipe.ends_with(".yml") { 2 } else { 1 }; // the windows and the linux job
        assert_eq!(n, jobs, "{recipe} copies the replay fixtures {n} time(s), expected {jobs}");
    }
}

#[test]
fn every_package_ships_the_coloring_matrix_views() {
    // `--coloring-matrix` reads `validation/coloring/views.toml` beside the binary (`anchored`), and
    // the set's `fdn` views from `validation/`; a view it cannot read stops the whole run. The field
    // agent runs it from the share package, so every recipe that builds a package carries both.
    for (recipe, text, jobs) in [
        (".github/workflows/release.yml", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml")), 2),
        ("scripts/publish-share.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish-share.ps1")), 1),
        ("scripts/build-accelerated.ps1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.ps1")), 1),
        ("scripts/build-accelerated.sh", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/build-accelerated.sh")), 1),
    ] {
        for pat in ["validation/coloring/*.toml", "validation/*.fdn", "benchmarks/coloring-matrix-baseline*.json"] {
            let n = text.matches(pat).count() + text.matches(pat.replace('/', "\\").as_str()).count();
            assert_eq!(n, jobs, "{recipe} copies {pat} {n} time(s), expected {jobs}");
        }
    }
    let views = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation/coloring/views.toml"));
    for line in views.lines().filter(|l| l.trim_start().starts_with("fdn")) {
        let path = line.split('"').nth(1).expect("fdn = \"path\"");
        let rest = path.strip_prefix("validation/").unwrap_or("");
        assert!(!rest.is_empty() && !rest.contains('/') && rest.ends_with(".fdn"), "{path} is not a shipped validation/*.fdn");
    }
}

/// The pickers translate three size presets by their table label (`size_preset_label`): each must
/// still be in the table, and in English every preset reads exactly as the table writes it.
#[test]
fn the_worded_size_presets_are_the_tables() {
    for l in ["Square — 2048×2048", "Portrait 9:16 — 1080×1920", "Super ultrawide 32:9 — 5120×1440"] {
        assert!(STANDARD_SIZES.iter().any(|(t, _, _)| *t == l), "{l} is no longer in STANDARD_SIZES");
    }
    for (l, _, _) in STANDARD_SIZES {
        assert_eq!(size_preset_label(l), *l);
    }
}

/// "Divide iterations" scales the rate the Cycle slider chose, by the divisor, and nothing else:
/// at the default Cycle (0.27) a palette spans about 50 iterations, and ÷8 makes that about 396,
/// the stretch kaludix asked for on Dinkydau's Flake. A divisor of 0 (never stored) reads as 1.
#[test]
fn dividing_iterations_divides_the_smooth_rate() {
    let r1 = smooth_color_rate(0.27, 1);
    assert!((r1 - (0.004 + 0.27 * 0.06)).abs() < 1.0e-7);
    assert!((smooth_color_rate(0.27, 8) * 8.0 - r1).abs() < 1.0e-7);
    assert_eq!(smooth_color_rate(0.27, 0), r1);
    let per = iterations_per_palette(smooth_color_rate(0.27, 8)).unwrap();
    assert!((per - 396.0).abs() < 1.0, "{per} iterations per palette");
    // Cycle's slowest alone, against the divisor's: 250 and 2.5 million.
    assert!((iterations_per_palette(smooth_color_rate(0.0, 1)).unwrap() - 250.0).abs() < 0.01);
    let slowest = iterations_per_palette(smooth_color_rate(0.0, fractadyne_state::ITER_DIV_MAX)).unwrap();
    assert!((slowest - 2.5e6).abs() < 1.0, "{slowest}");
    assert_eq!(iterations_per_palette(0.0), None);
    assert_eq!(iterations_per_palette(f32::NAN), None);
}

/// `--iter-div` is a known option (harvested from the reference), and the range its entry states
/// is the one the parser, the view reader and the farm enforce.
#[test]
fn the_iter_div_option_is_documented_with_its_range() {
    assert!(crate::cli::known_long_flags().contains("--iter-div"));
    let entry = crate::help::CLI_REFERENCE
        .iter()
        .find_map(|e| match e {
            crate::help::CliRef::Flag(f, d) if f.starts_with("--iter-div") => Some(*d),
            _ => None,
        })
        .expect("--iter-div is in the reference");
    assert!(entry.contains(&format!("1 to {}", fractadyne_state::ITER_DIV_MAX)), "{entry}");
}

/// The coloring sliders' options are known options, and each one's help entry states the range
/// the parser enforces and the panel's slider uses (`slider_range`), so the three cannot drift.
#[test]
fn the_coloring_slider_options_are_documented_with_their_ranges() {
    use crate::slider_range as r;
    let known = crate::cli::known_long_flags();
    for (flag, range) in [
        ("--cycle", r::CYCLE),
        ("--offset", r::OFFSET),
        ("--light-height", r::LIGHT_HEIGHT),
        ("--light-angle", r::LIGHT_ANGLE),
        ("--glow-strength", r::GLOW_STRENGTH),
        ("--glow-width", r::GLOW_WIDTH),
        ("--edge-width", r::EDGE_WIDTH),
        ("--edge-strength", r::EDGE_STRENGTH),
        ("--equipotential-spacing", r::GRID_SPACING),
        ("--equipotential-width", r::GRID_WIDTH),
        ("--equipotential-strength", r::GRID_STRENGTH),
        ("--angle-phase", r::ANGLE_PHASE),
        ("--binary-decomposition-strength", r::BINARY_STRENGTH),
        ("--light-steep-px", r::RELIEF_STEEP_PX),
        ("--light-highlight", r::RELIEF_HIGHLIGHT),
        ("--light-shininess", r::RELIEF_SHININESS),
    ] {
        assert!(known.contains(flag), "{flag} is not a known option");
        let entry = crate::help::CLI_REFERENCE
            .iter()
            .find_map(|e| match e {
                crate::help::CliRef::Flag(f, d) if f.split_whitespace().next() == Some(flag) => Some(*d),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{flag} is not in the reference"));
        let want = format!("{} to {}", range.start(), range.end());
        assert!(entry.contains(&want), "{flag}: the entry does not say \"{want}\": {entry}");
    }
}

/// ⛔Every method the shader accumulates orbit statistics for must be one the app keeps off the
/// paths that cannot carry them (the chunked walk, the band's BLA, the corrector, strips). The orbit
/// trap was left out until 2026-11-06 — its palette rate and its statistics were decided by one
/// predicate — and the live view drew it as one flat color. Since B2 the app gates on the set it
/// asks for (`ColoringConfig::orbit_stats`, a method's own `orbit_stats`), and the GPU accumulates
/// that set and what the method reads: for every method the two must be the same set.
#[test]
fn the_app_gates_every_method_the_shader_computes_statistics_for() {
    for m in ColorMethod::ALL {
        assert_eq!(fractadyne_gpu::iter_stats(m.orbit_stats(), m.gpu_id()), m.orbit_stats(), "{}", m.key());
        assert_eq!(m.reads_aux(), !m.orbit_stats().is_empty(), "{}", m.key());
    }
    assert!(!ColorMethod::OrbitTrap.orbit_stats().is_empty() && !ColorMethod::OrbitTrap.bounded_value());
}

/// The coloring's part of the app's iteration hash keys what the GPU's iteration key keys (B2):
/// the set, and a statistic's parameters only while it is accumulated.
#[test]
fn the_iteration_hash_keys_what_is_accumulated() {
    use std::hash::Hasher;
    let hash = |orbit_stats: StatSet, freq: f32, tail: bool, trap: TrapType| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        crate::render::iter_coloring_hash(orbit_stats, freq, tail, 16, crate::Trap::of(trap), &mut h);
        h.finish()
    };
    let (none, stripe, trap) = (StatSet::NONE, StatSet::of(Stat::Stripe), StatSet::of(Stat::Trap));
    assert_eq!(hash(none, 1.0, false, TrapType::Point), hash(none, 5.0, true, TrapType::Cross));
    assert_ne!(hash(none, 1.0, false, TrapType::Point), hash(stripe, 1.0, false, TrapType::Point));
    assert_ne!(hash(stripe, 1.0, false, TrapType::Point), hash(stripe, 5.0, false, TrapType::Point));
    assert_ne!(hash(stripe, 1.0, false, TrapType::Point), hash(stripe, 1.0, true, TrapType::Point));
    assert_eq!(hash(stripe, 1.0, false, TrapType::Point), hash(stripe, 1.0, false, TrapType::Circle));
    assert_ne!(hash(trap, 1.0, false, TrapType::Point), hash(trap, 1.0, false, TrapType::Cross));
    assert_eq!(hash(trap, 1.0, false, TrapType::Point), hash(trap, 5.0, true, TrapType::Point));
    // The trap's placement (F4) likewise: keyed while the trap is accumulated, and only what the
    // shape uses (a turned point is the point).
    let placed = |orbit_stats: StatSet, t: crate::Trap| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        crate::render::iter_coloring_hash(orbit_stats, 1.0, false, 16, t, &mut h);
        h.finish()
    };
    let moved = crate::TrapPlace { center: [0.25, 0.0], rotation: 30.0, size: 1.0, phase: 0.0, ..crate::TrapPlace::DEFAULT };
    let unturned = crate::TrapPlace { rotation: 0.0, ..moved };
    assert_ne!(placed(trap, crate::Trap::of(TrapType::Point)), placed(trap, crate::Trap::new(TrapType::Point, moved)));
    assert_eq!(placed(none, crate::Trap::of(TrapType::Point)), placed(none, crate::Trap::new(TrapType::Point, moved)));
    assert_eq!(placed(trap, crate::Trap::new(TrapType::Point, moved)), placed(trap, crate::Trap::new(TrapType::Point, unturned)));
    assert_ne!(placed(trap, crate::Trap::new(TrapType::Cross, moved)), placed(trap, crate::Trap::new(TrapType::Cross, unturned)));
    // The square wave's harmonics (user 2026-11-25): keyed for it, ignored by every other shape.
    let wave = |n: u32| crate::TrapPlace { harmonics: n, ..crate::TrapPlace::DEFAULT };
    assert_ne!(placed(trap, crate::Trap::new(TrapType::SquareWave, wave(3))), placed(trap, crate::Trap::new(TrapType::SquareWave, wave(12))));
    assert_eq!(placed(trap, crate::Trap::new(TrapType::Sinc, wave(3))), placed(trap, crate::Trap::new(TrapType::Sinc, wave(12))));
    // ...and the sine wave's overlaid ones, for it alone.
    let sine = |n: u32| crate::TrapPlace { sine_harmonics: n, ..crate::TrapPlace::DEFAULT };
    assert_ne!(placed(trap, crate::Trap::new(TrapType::Sine, sine(1))), placed(trap, crate::Trap::new(TrapType::Sine, sine(4))));
    assert_eq!(placed(trap, crate::Trap::new(TrapType::SquareWave, sine(1))), placed(trap, crate::Trap::new(TrapType::SquareWave, sine(4))));
}

/// The trap phase animation's pacing (user 2026-11-25, "it seems to be blocky"): a step only once the
/// picture of the phase in force is finished, or after the longest wait; the Speed slider's turn over
/// the time since the last step, never more than the largest step; nothing at Speed 0.
#[test]
fn the_phase_steps_on_finished_pictures() {
    use crate::{trap_phase_step, TRAP_PHASE_STEP_MAX, TRAP_PHASE_WAIT_MAX};
    // Not finished: wait, up to the longest wait.
    assert_eq!(trap_phase_step(false, 0.5, 0.15), None);
    assert_eq!(trap_phase_step(false, TRAP_PHASE_WAIT_MAX - 0.01, 0.15), None);
    assert!(trap_phase_step(false, TRAP_PHASE_WAIT_MAX, 0.15).is_some(), "a view that never finishes still turns");
    // Finished: the turn the Speed asks for over the time since the last step (0.15 cycles a second
    // for 1/30 s: 1.8 degrees).
    let s = trap_phase_step(true, 1.0 / 30.0, 0.15).unwrap();
    assert!((f64::from(s) - 1.8).abs() < 1e-5, "{s}");
    // A slow view turns slowly rather than in jumps.
    assert_eq!(trap_phase_step(true, 3.0, 0.15), Some(TRAP_PHASE_STEP_MAX as f32));
    // Speed 0, or a clock that ran backwards: nothing.
    assert_eq!(trap_phase_step(true, 1.0, 0.0), None);
    assert_eq!(trap_phase_step(true, -1.0, 0.15), None);
    assert_eq!(trap_phase_step(true, f64::NAN, 0.15), None);
}

/// The session's default count of harmonics (fractadyne-state, which does not depend on core) is
/// core's, so a session from before them reads as the default placement.
#[test]
fn the_sessions_default_harmonics_are_cores() {
    assert_eq!(fractadyne_state::DEFAULT_TRAP_HARMONICS, fractadyne_core::coloring::HARMONICS_DEFAULT);
    assert_eq!(fractadyne_state::DEFAULT_BINARY_DECOMPOSITION_STRENGTH, fractadyne_core::coloring::BINARY_STRENGTH_DEFAULT);
    let s = fractadyne_state::ColoringSpec::default();
    assert_eq!(crate::trap_place_of(&s), crate::TrapPlace::DEFAULT);
    assert_eq!(crate::interior_trap_place_of(&s), crate::TrapPlace::DEFAULT);
}

/// Two BLA trees' aggregate lanes, and a tree against the live parameters, are compared only for
/// the statistics a frame accumulates (B2).
#[test]
fn a_tree_is_stale_only_for_what_is_accumulated() {
    use crate::render::same_aux_lanes;
    let (none, stripe, trap) = (StatSet::NONE, StatSet::of(Stat::Stripe), StatSet::of(Stat::Trap));
    assert!(same_aux_lanes(none, (1.0, 0.0), Some(crate::Trap::of(TrapType::Point)), (5.0, 0.0), crate::Trap::of(TrapType::Cross)));
    assert!(!same_aux_lanes(stripe, (1.0, 0.0), Some(crate::Trap::of(TrapType::Point)), (5.0, 0.0), crate::Trap::of(TrapType::Point)));
    assert!(same_aux_lanes(stripe, (1.0, 0.0), Some(crate::Trap::of(TrapType::Point)), (1.0, 0.0), crate::Trap::of(TrapType::Cross)));
    assert!(!same_aux_lanes(trap, (1.0, 0.0), Some(crate::Trap::of(TrapType::Point)), (1.0, 0.0), crate::Trap::of(TrapType::Cross)));
    assert!(!same_aux_lanes(trap, (1.0, 0.0), None, (1.0, 0.0), crate::Trap::of(TrapType::Point)), "a tree built for no trap is not the trap's");
    assert!(same_aux_lanes(trap, (1.0, 0.0), Some(crate::Trap::of(TrapType::Cross)), (5.0, 0.0), crate::Trap::of(TrapType::Cross)));
    // A moved trap's lane (F4) is another trap's, while the trap is accumulated.
    let turned = crate::Trap::new(TrapType::Cross, crate::TrapPlace { rotation: 30.0, ..crate::TrapPlace::DEFAULT });
    assert!(!same_aux_lanes(trap, (1.0, 0.0), Some(crate::Trap::of(TrapType::Cross)), (1.0, 0.0), turned));
    assert!(same_aux_lanes(stripe, (1.0, 0.0), Some(crate::Trap::of(TrapType::Cross)), (1.0, 0.0), turned));
}

/// The exe's own icon (build.rs `link_windows_icon`, scripts/make_windows_icon.py): the icon and both
/// compiled forms of it are in the tree. Without them a Windows build links no icon and only warns,
/// and Explorer and shortcuts go back to "contains no icons".
#[test]
fn the_windows_icon_resources_are_in_the_tree() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    for f in ["fractadyne.ico", "fractadyne-icon.res", "fractadyne-icon.o"] {
        let m = std::fs::metadata(dir.join(f)).unwrap_or_else(|_| panic!("{f} is missing: run scripts/make_windows_icon.py"));
        assert!(m.len() > 1000, "{f} is only {} bytes", m.len());
    }
}

/// Review 2026-11-16 (finding 1): a bookmarks file with ONE entry missing a field read as an empty
/// list, and the next bookmark added replaced the whole file. The entries that read are kept, a
/// copy of the file as it was is kept beside it, and the user is told; a clean file gives no notice.
#[test]
fn a_damaged_bookmarks_file_keeps_what_reads_and_a_copy() {
    let dir = std::env::temp_dir().join(format!("fractadyne_load_library_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bookmarks.toml");
    // TOML literal strings ('…'): the backslashes are the file's own, as a hand edit would leave them.
    let text = r#"[[bookmark]]
name = "good"
meta = '''center_re=-0.75
center_im=0.1
'''

[[bookmark]]
name = "no view"

[[bookmark]]
name = "also good"
meta = 'center_re=0.25'
thumb = '..\..\evil'
"#;
    std::fs::write(&path, text).unwrap();
    let (list, note) = load_library::<Bookmark>(Some(path.clone()), "bookmark", |n| format!("{n} left out."), || "unreadable.".into());
    let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["good", "also good"]);
    let note = note.expect("the user is told");
    assert!(note.starts_with("1 left out."), "{note}");
    let kept = dir.join("bookmarks.unreadable.toml");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), text, "the file as it was is kept");
    // A thumbnail id that could not have come from the app never becomes a path (finding 19).
    assert!(!sane_thumb_id(r"..\..\evil") && !sane_thumb_id("") && sane_thumb_id("1731772800123456789-4"));
    // …and `load_bookmarks` drops it (the entry keeps its view): what this file's reader does to it.
    assert_eq!(list[1].thumb, r"..\..\evil", "load_library itself keeps entries as they read");
    // Not TOML at all: nothing read, the copy kept, the "unreadable" notice.
    std::fs::write(&path, b"\0\0 not toml [[[").unwrap();
    let (list, note) = load_library::<Bookmark>(Some(path.clone()), "bookmark", |n| format!("{n} left out."), || "unreadable.".into());
    assert!(list.is_empty() && note.as_deref().is_some_and(|n| n.starts_with("unreadable.")));
    assert!(dir.join("bookmarks.unreadable-2.toml").is_file());
    // A clean file: everything, no notice, no copy.
    std::fs::write(&path, "[[bookmark]]\nname = \"a\"\nmeta = \"x\"\n").unwrap();
    let (list, note) = load_library::<Bookmark>(Some(path.clone()), "bookmark", |n| format!("{n}"), || String::new());
    assert_eq!((list.len(), note), (1, None));
    assert!(!dir.join("bookmarks.unreadable-3.toml").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
