//! A cached orbit longer than this GPU's buffer holds: written before the length cap was corrected
//! (2026-12-22), by a run on a larger GPU, or under another `ORBIT_LEN_CAP`. It is cut to what a
//! build here would have stored, and nothing extends or stores the cut orbit.
use super::*;
use fractadyne_core::{parse_bf, Viewport};

/// A Mandelbrot build at a Seahorse Valley boundary point at ~1e8x, which survives thousands of
/// iterations: no BLA tree and no series, so a result is its orbit.
fn inputs(gpu_iter: u32, reuse: Option<ReuseRef>) -> RecomputeInputs {
    let mut vp = Viewport::new(256.0, 256.0);
    vp.set_center_log2mag(
        parse_bf("-0.7436438870371587047521915061147707").unwrap(),
        parse_bf("0.131825904205311970493132056385139").unwrap(),
        26.6,
    );
    let scale = vp.gpu_scale();
    RecomputeInputs {
        origin: "test",
        blinken: (crate::blinken::events::NO_PANEL_ROLE, 0),
        center_bf: [vp.center_x.clone(), vp.center_y.clone()],
        span: vp.complex_span_fe(),
        span_mantissa: scale.span_mantissa,
        delta_exp: scale.delta_exp,
        gpu_iter,
        orbit_len_cap: u32::MAX,
        precision: vp.precision,
        julia: false,
        formula: 0,
        custom: None,
        masses: None,
        julia_c: (0.0, 0.0),
        do_sa: false,
        bla_dc_max: None,
        stripe_freq: 1.0,
        stripe_tail_alpha: 0.0,
        trap: crate::Trap::of(crate::TrapType::Point),
        outline: None,
        reuse,
        stop_at: None,
        spawn_orbit_id: 0,
        nucleus: false,
    }
}

const ASK: u32 = 6_000;
const CAP: u32 = 3_000;

fn cached(r: &RecomputeResult) -> ReuseRef {
    ReuseRef {
        point: r.rp.clone(),
        prefix: r.orbit.clone(),
        tail: r.orbit_tail.clone().expect("a build carries its tail"),
        prec: r.prec,
    }
}

/// The long orbit the cache holds, and the one a build at the cap makes.
fn long_and_capped() -> (RecomputeResult, RecomputeResult) {
    let long = recompute_worker(inputs(ASK, None));
    let capped = recompute_worker(inputs(CAP, None));
    assert_eq!(long.orbit_len, ASK + 1, "the point escaped: the cases below would prove nothing");
    assert_eq!(capped.orbit_len, CAP + 1);
    assert_eq!(long.rp, capped.rp, "both builds take the same point");
    (long, capped)
}

#[test]
fn an_orbit_past_the_cap_becomes_the_one_a_build_here_makes() {
    let (long, capped) = long_and_capped();
    let r = try_reuse_within(&inputs(ASK, Some(cached(&long))), CAP).expect("the reference is still reused");
    assert_eq!(r.orbit_len, CAP + 1);
    assert_eq!(r.orbit.as_slice(), capped.orbit.as_slice(), "bit for bit the build at the cap");
    assert!(r.partial, "its pixels must stop where it does");
    assert!(r.orbit_tail.is_none(), "the tail is the old end's: nothing may extend or store it");
}

/// An orbit that escaped, or closed on its period, past the cut has done neither within it. Left as
/// complete, its pixels would run past its end and escape where they should not (`partial_ref_cap`).
#[test]
fn a_complete_orbit_cut_short_is_complete_no_more() {
    let (long, _) = long_and_capped();
    let mut escaped = cached(&long);
    escaped.tail.escaped = true;
    let r = try_reuse_within(&inputs(ASK, Some(escaped.clone())), CAP).expect("reused");
    assert!(r.partial && r.orbit_len == CAP + 1);
    // Within the cap it is reused whole, as before, and stays complete.
    let r = try_reuse_within(&inputs(ASK, Some(escaped)), ASK).expect("reused");
    assert!(!r.partial && r.orbit_len == ASK + 1 && r.orbit_tail.is_some());

    let mut tail = long.orbit_tail.clone().unwrap();
    tail.escaped = true;
    let cut = cut_to_cap(long.orbit.to_vec(), tail, CAP);
    assert!(cut.was_cut && !cut.tail.escaped && cut.tail.period.is_none() && cut.tail.hints.is_empty());
}

#[test]
fn an_orbit_the_buffer_holds_is_left_alone() {
    let (long, capped) = long_and_capped();
    // Exactly at the cap: Z_0 to Z_cap.
    let r = try_reuse_within(&inputs(ASK, Some(cached(&capped))), CAP).expect("reused");
    assert_eq!(r.orbit_len, CAP + 1);
    assert!(r.orbit_tail.is_some(), "not cut, so its tail stands");
    // Under a cap that allows more, it is extended to the ask as ever.
    let r = try_reuse_within(&inputs(ASK, Some(cached(&capped))), u32::MAX).expect("reused");
    assert_eq!(r.orbit.as_slice(), long.orbit.as_slice());
    assert!(!cut_to_cap(long.orbit.to_vec(), long.orbit_tail.clone().unwrap(), ASK).was_cut);
    assert!(!cut_to_cap(long.orbit.to_vec(), long.orbit_tail.clone().unwrap(), u32::MAX).was_cut);
}
