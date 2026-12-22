//! Verify the deep-dive reference-reuse plumbing end-to-end at the orbit level: `recompute_worker`
//! extends a cached orbit instead of rebuilding, and `try_reuse_reference`'s gates reject any
//! reference that would be invalid to reuse. (The extended orbit's byte-identity to a fresh build,
//! and render invariance to the chosen valid reference, are proven separately in core + selftest.)
use super::*;
use fractadyne_core::{parse_bf, Viewport};

// A Mandelbrot recompute for a view at (cx, cy, log2mag) — no BLA/SA, so the orbit is isolated.
fn inputs_for(cx: &str, cy: &str, log2mag: f64, gpu_iter: u32, reuse: Option<ReuseRef>) -> RecomputeInputs {
    let mut vp = Viewport::new(256.0, 256.0);
    vp.set_center_log2mag(parse_bf(cx).unwrap(), parse_bf(cy).unwrap(), log2mag);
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

// Seahorse boundary point: survives thousands of iters, so a short build is truncated/extendable.
const SX: &str = "-0.7436438870371587047521915061147707";
const SY: &str = "0.131825904205311970493132056385139";
const L2: f64 = 26.6; // ~1e8× (mode-0 df32 perturbation)

/// ⭐The guard the original test never had. `precomputed_matches` compares a
/// `RecomputeResult` against the inputs it was built from, so a fresh build MUST satisfy it —
/// otherwise reference pipelining is silently dead, which is exactly what happened when the
/// predicate compared the derived `prec` (request + 128 headroom) against the request itself.
/// Asserts the real production predicate, not a restatement of it, so the two cannot drift.
#[test]
fn precomputed_matches_a_fresh_build() {
    let inp = inputs_for(SX, SY, L2, 3000, None);
    let (want_iter, want_prec) = (inp.gpu_iter, inp.precision);
    let aux = BlaAux { stripe_freq: inp.stripe_freq, stripe_tail_alpha: inp.stripe_tail_alpha, trap: inp.trap };
    let r = recompute_worker(inp);
    assert!(
        precomputed_matches(&r, want_iter, want_prec, aux, 0, true),
        "a reference built for (iter={want_iter}, prec={want_prec}) must be accepted for that \
         same frame — got iter={} req_prec={} (built at prec={})",
        r.iter, r.req_prec, r.prec,
    );
    // And it must still REJECT a frame it was not built for, or the gate is a rubber stamp.
    assert!(
        !precomputed_matches(&r, want_iter + 1, want_prec, aux, 0, true),
        "a different iter must reject"
    );
    assert!(
        !precomputed_matches(&r, want_iter, want_prec + 1, aux, 0, true),
        "a different prec must reject"
    );
    // ...nor a frame whose BLA tree would fold another trap: a tour whose keyframes turn the wave's
    // phase builds the next frame's reference while this one renders.
    let phased = crate::Trap::new(crate::TrapType::Sine, crate::TrapPlace { phase: 30.0, ..crate::TrapPlace::DEFAULT });
    assert!(!precomputed_matches(&r, want_iter, want_prec, BlaAux { trap: phased, ..aux }, 0, true), "another trap must reject");
    assert!(!precomputed_matches(&r, want_iter, want_prec, BlaAux { stripe_freq: 2.0, ..aux }, 0, true), "another stripe must reject");
    // ...nor a custom formula's, or other values of one: a tour's change from frame to frame.
    assert_eq!(r.custom, 0, "a built-in family's reference has no formula");
    assert!(
        !precomputed_matches(&r, want_iter, want_prec, aux, 7, true),
        "a custom formula must reject"
    );
    // ...nor a frame that may not skip with a reference that skips: a tour's keyframe that switches
    // Smooth to the stripe average (2026-12-08). Built without the series, the skip is 0 and any
    // frame takes it; built with it, only a frame that allows the skip.
    assert!(
        precomputed_matches(&r, want_iter, want_prec, aux, 0, false),
        "no skip serves a frame that blocks one"
    );
    let mut with_sa = inputs_for(SX, SY, L2, 3000, None);
    with_sa.do_sa = true;
    let s = recompute_worker(with_sa);
    assert!(
        s.sa.skip > 0,
        "the series skips nothing at ~1e8x: the case below would prove nothing"
    );
    assert!(
        precomputed_matches(&s, want_iter, want_prec, aux, 0, true),
        "a skip serves a frame that allows one"
    );
    assert!(
        !precomputed_matches(&s, want_iter, want_prec, aux, 0, false),
        "a skip must not serve a frame that blocks one"
    );
    // The headroom is what made the old test unsatisfiable; pin the relationship it broke on.
    assert_eq!(r.prec, r.req_prec + REF_PREC_HEADROOM, "fresh build carries the headroom");
}

#[test]
fn reuse_extends_cached_orbit_in_place() {
    let a = recompute_worker(inputs_for(SX, SY, L2, 3000, None));
    assert!(a.partial, "short seahorse orbit should be truncated (extendable)");
    let tail = a.orbit_tail.clone().expect("a truncated orbit carries a tail");
    let reuse = ReuseRef { point: a.rp.clone(), prefix: a.orbit.clone(), tail, prec: a.prec };
    // A deeper-iter rebuild at the same view must EXTEND a's orbit, not rebuild it.
    let b = recompute_worker(inputs_for(SX, SY, L2, 6000, Some(reuse)));
    assert!(b.orbit_len > a.orbit_len, "reuse should have extended the orbit");
    assert_eq!(b.rp, a.rp, "reuse must keep the cached reference point");
    assert_eq!(b.prec, a.prec, "extend must stay at the cached (headroom) precision");
    // Byte-identical prefix ⇒ it truly extended (a fresh build at this depth would differ).
    assert_eq!(&b.orbit[..a.orbit.len()], &a.orbit[..], "extended orbit must preserve the prefix");
}

#[test]
fn reuse_gates_reject_invalid_references() {
    let a = recompute_worker(inputs_for(SX, SY, L2, 3000, None));
    let tail = a.orbit_tail.clone().expect("tail");
    let mk = |r: ReuseRef| inputs_for(SX, SY, L2, 6000, Some(r));

    // Valid reference → reuse fires.
    let ok = ReuseRef { point: a.rp.clone(), prefix: a.orbit.clone(), tail: tail.clone(), prec: a.prec };
    assert!(try_reuse_reference(&mk(ok)).is_some(), "a valid in-view reference must reuse");

    // Escaped (complete) orbit → reused AS-IS, not extended: there's nothing past the escape,
    // but keeping the same reference avoids a re-pick "jump" on rebuild (deep-dive reuse policy
    // since v0.1.64/65). So reuse fires (Some) and the orbit length is unchanged.
    let mut esc_tail = tail.clone();
    esc_tail.escaped = true;
    let esc = ReuseRef { point: a.rp.clone(), prefix: a.orbit.clone(), tail: esc_tail, prec: a.prec };
    let re = try_reuse_reference(&mk(esc)).expect("an escaped orbit is reused as-is");
    assert_eq!(re.orbit_len, a.orbit_len, "an escaped orbit is reused unchanged, not extended");

    // Cached precision below this depth's need → headroom exhausted.
    let lowp = ReuseRef { point: a.rp.clone(), prefix: a.orbit.clone(), tail: tail.clone(), prec: 8 };
    assert!(try_reuse_reference(&mk(lowp)).is_none(), "insufficient precision must not reuse");

    // Point far off-center (origin is ~0.75 away, ≫ a 1e8× span) → drifted out of validity.
    let far = [parse_bf("0.0").unwrap(), parse_bf("0.0").unwrap()];
    let drift = ReuseRef { point: far, prefix: a.orbit.clone(), tail, prec: a.prec };
    assert!(try_reuse_reference(&mk(drift)).is_none(), "a drifted point must not reuse");
}

/// The longest orbit a binding allows must fit it WITH its BLA tree, as a real build lays them out.
/// ⛔Judged on a built tree, never on a ratio written here: the test before this one multiplied by the
/// same 9 slots a sample the formula divided by, so it went on passing when the tree's nodes grew to
/// make it 11, and every live reference past ~6.1M samples closed the app (2026-11-15 to 12-22).
#[test]
fn an_orbit_at_the_length_cap_fits_its_binding_with_its_tree() {
    // A small binding, so that the orbit builds quickly: the budget is linear in the limit.
    const LIMIT: u64 = 4 << 20;
    let cap = orbit_len_cap_for(LIMIT);
    let mut inp = inputs_for(SX, SY, L2, cap, None);
    inp.bla_dc_max = Some(fractadyne_core::FloatExp::from_f64(1e-8));
    let r = recompute_worker(inp);
    assert_eq!(r.orbit_len, cap + 1, "the point escaped early: this would judge a shorter orbit");
    assert!(r.bla.len() > r.orbit.len(), "no tree was built: this would judge the orbit alone");
    let bytes = (r.orbit.len() + r.bla.len()) as u64 * 16;
    assert!(bytes <= LIMIT, "an orbit at the cap of {cap} takes {bytes} B with its tree, over the binding's {LIMIT}");
    // …and the room is used: the margin is 4,096 samples, not a multiple of the orbit.
    let slots = (r.orbit.len() + r.bla.len()) as u64 / u64::from(r.orbit_len);
    assert!(bytes + (4096 + 1024) * slots * 16 > LIMIT, "the cap of {cap} leaves {} B unused", LIMIT - bytes);
}

/// What the cap is on the bindings devices offer, and what it means for the corpus: at the 1 GiB the
/// app asks for, every reference there fits (loc 15's 918,516 samples are the longest that escapes).
/// At wgpu's 128 MiB default loc 15's does not, and must be truncated rather than overrun.
#[test]
fn orbit_len_cap_clears_the_corpus_at_the_binding_the_app_asks_for() {
    const LIMIT_128MB: u32 = 134_217_728; // wgpu default max_storage_buffer_binding_size
    const LOC15_ORBIT: u32 = 918_516; // deepest escaping corpus reference (v0.2.18 dendrites)
    assert_eq!(orbit_len_cap_for(u64::from(ORBIT_BINDING_WANT)), 6_096_709);
    assert!(orbit_len_cap_for(u64::from(ORBIT_BINDING_WANT)) > LOC15_ORBIT);
    init_orbit_len_cap(LIMIT_128MB);
    assert_eq!(orbit_len_cap(), 758_504, "the process's cap is the device's");
    assert!(orbit_len_cap() < LOC15_ORBIT);
}

/// The 6.3e63× spar "blobs" contract: a SETTLED live build's orbit cap must follow the
/// (boosted) iteration budget, or a non-escaping reference comes back `partial` below the
/// budget and pixels clamp to the short orbit. Motion keeps the cheap `LIVE_REF_CAP`.
#[test]
fn live_orbit_cap_follows_settled_budget() {
    // The reported failure: settled budget 351,606 + headroom > 256k must lift the cap.
    let boosted = 351_606u32 + 32 * 256;
    assert_eq!(live_orbit_cap(false, boosted, 0), boosted);
    // Below the cap, the cap still floors (escaped-short truncation guard, v0.2.26).
    assert_eq!(live_orbit_cap(false, 100_000, 0), crate::LIVE_REF_CAP);
    // Interacting with NOTHING installed: the short cap, so dive builds stay cheap.
    assert_eq!(live_orbit_cap(true, boosted, 0), crate::LIVE_REF_CAP);
    assert_eq!(live_orbit_cap(true, 100_000, 0), crate::LIVE_REF_CAP);
}

/// The 2e82× truncation (measured 2026-08-14, `FRACTADYNE_NO_PREFETCH=1`): a motion-time
/// rebuild whose reuse was refused built a FRESH 256,001-sample orbit and installed it over the
/// live 1,208,193 one, and the hold that followed rendered 100% black. A motion build may
/// decline to GROW the reference; it may never come back SHORTER than the one on screen.
/// A dive holding still for its truncated reference grows it while its view still counts as moving
/// (2026-11-01: letting the view settle instead put the clamped settle render, black, on screen).
#[test]
fn a_holding_dive_grows_its_reference_while_moving() {
    let (installed, ask) = (259_428u32, 469_635u32);
    let holding = holding_for_reference(0, true, true);
    assert!(holding);
    assert_eq!(live_orbit_cap(!holding, ask, installed), ask);
    // Moving without a hold: the motion floor, no growth.
    assert!(!holding_for_reference(0, true, false));
    assert_eq!(live_orbit_cap(!holding_for_reference(0, true, false), ask, installed), installed);
    // Only the dive's own view, and only while the dive runs.
    assert!(!holding_for_reference(1, true, true));
    assert!(!holding_for_reference(0, false, true));
}

#[test]
fn live_orbit_cap_never_truncates_the_installed_orbit() {
    let installed = 1_208_193u32;
    let ask = 2_008_192u32;
    // Motion at a deep view: the cap is the installed length, not `LIVE_REF_CAP`.
    assert_eq!(live_orbit_cap(true, ask, installed), installed);
    // …and it still does not let motion GROW it: `needs_quality` mins the ask with this cap.
    assert_eq!(ask.min(live_orbit_cap(true, ask, installed)), installed);
    // Settled is unchanged — growth is the settled path's job.
    assert_eq!(live_orbit_cap(false, ask, installed), ask);
    // A short installed orbit (the e21000 tip's refused extension) keeps the plain cap.
    assert_eq!(live_orbit_cap(true, ask, 100_000), crate::LIVE_REF_CAP);
    // Zooming OUT: the ask drops below what is installed, and the floor drops with it — a
    // re-anchor on the way out must not rebuild the deepest orbit the session ever held.
    assert_eq!(live_orbit_cap(true, 400_000, 4_000_000), 400_000);
}

/// §5.8 on the field's numbers: the 2026-09-21 RX 6800 XT session reused an orbit that escaped at
/// 655 against an ask of 4,627 (7.06 wraps). Off (0) it is kept; at 7 wraps it is refused; at 8 it is
/// kept. A partial (extendable) or periodic orbit is never refused, whatever the ask.
#[test]
fn reference_fitness_refuses_an_escaped_orbit_the_ask_wraps_past() {
    assert!(reuse_fit(4_627, 655, true, 0.0), "off by default: the escaped orbit is reused as-is");
    assert!(!reuse_fit(4_627, 655, true, 7.0), "7.06 wraps against a limit of 7: refused");
    assert!(reuse_fit(4_627, 655, true, 8.0), "within 8 wraps: kept");
    assert!(reuse_fit(4_585, 655, true, 7.0), "exactly 7 wraps: kept");
    assert!(reuse_fit(1_000_000, 655, false, 7.0), "not escaped (partial or periodic): never refused");
}

/// `try_reuse_reference` judges a real reuse by its own prefix length and escape flag. (The tunable
/// is process-wide, set once at startup, so a unit test cannot switch the refusal on; this checks
/// the predicate on a real reuse's inputs, and `--set REUSE_MAX_WRAPS` exercises the path itself.
/// The gate test above shows the escaped orbit reused as-is while it is off.)
#[test]
fn a_real_escaped_reuse_is_judged_by_its_length_and_escape() {
    let a = recompute_worker(inputs_for(SX, SY, L2, 3000, None));
    let mut tail = a.orbit_tail.clone().expect("tail");
    tail.escaped = true;
    let reuse = ReuseRef { point: a.rp.clone(), prefix: a.orbit.clone(), tail, prec: a.prec };
    let ask = (a.orbit_len as f64 * 7.5) as u32;
    assert!(!reuse_fit(ask, reuse.prefix.len() as u32, reuse.tail.escaped, 7.0), "7.5 wraps past a 7-wrap limit");
    assert!(reuse_fit(ask, reuse.prefix.len() as u32, reuse.tail.escaped, 8.0));
}

/// ⭐Why the disk cache may test `!partial` where the live reuse tests `escaped`: `encode` never
/// writes a periodic orbit, so a complete orbit on disk is an escaped one. If encode ever wrote one,
/// the cache would refuse periodic orbits that wrap by design (§5.8's rule would be wrong there).
#[test]
fn a_cached_complete_orbit_is_an_escaped_one() {
    let a = recompute_worker(inputs_for(SX, SY, L2, 3000, None));
    let key = orbit_blob::OrbitKey { formula_id: 0, julia: false, julia_c: [0.0, 0.0], backend: 0 };
    assert!(orbit_blob::encode(&a, key).is_some(), "a plain orbit is written");
    let mut periodic = a.clone();
    if let Some(t) = periodic.orbit_tail.as_mut() {
        t.period = Some(fractadyne_core::OrbitPeriod { period: 7, log2_z: -60.0, log2_d: 10.0 });
    }
    assert!(orbit_blob::encode(&periodic, key).is_none(), "a periodic orbit must never be written to the cache");
}
