use super::*;

#[test]
fn an_opening_pass_prices_the_next_opening_at_once_and_forgets_slowly() {
    let mut p = WalkPricer::default();
    let area = 4_000u64;
    let budget = WALK_PASS_MS * 1.0e6;
    // Unmeasured: the prior, one pass's wall at 1.5 ns a pixel-step.
    assert_eq!(p.open(area), (budget / 1.5 / area as f64) as u32);
    // Measured dearer: the next opening takes the dearer price at once.
    p.observe_open(area, 100, 3.0 * 100.0 * area as f64 / 1.0e6);
    assert_eq!(p.open(area), (budget / 3.0 / area as f64) as u32);
    // Cheaper: a fifth of the way per walk, never the whole way at once.
    p.observe_open(area, 100, 1.0 * 100.0 * area as f64 / 1.0e6);
    let ns = 3.0 + 0.2 * (1.0 - 3.0);
    assert_eq!(p.open(area), (budget / ns / area as f64) as u32);
    // A cheap card's opening is bounded by pixel-steps; a big frame's is floored at 256.
    assert_eq!(WalkPricer { open_ns: 1.0e-6, pass_ms: WALK_PASS_MS, ..WalkPricer::default() }.open(1), WALK_OPEN_MAX_PX_STEPS as u32);
    assert_eq!(WalkPricer::default().open(4_000_000), WALK_MIN_ITERS);
}

#[test]
fn a_window_follows_its_wall_grows_at_most_twofold_and_stays_under_the_ceiling() {
    let p = WalkPricer::default();
    let area = 400_000u64;
    // On target: unchanged. Hot: shrinks in proportion. Cheap: at most doubles.
    assert_eq!(p.next(area, 4000, WALK_PASS_MS), 4000);
    assert_eq!(p.next(area, 4000, 4.0 * WALK_PASS_MS), 1000);
    assert_eq!(p.next(area, 4000, 1.0), 8000);
    // Never below the floor, never above the nominal ceiling.
    assert_eq!(p.next(area, 300, 100.0 * WALK_PASS_MS), WALK_MIN_ITERS);
    assert_eq!(p.next(area, 140_000, 1.0), (WALK_MAX_PX_STEPS / area as f64) as u32);
    // A garbage wall keeps the window.
    assert_eq!(p.next(area, 1000, f64::NAN), 1000);
    // A shorter pass target sizes both the opening and the steps for it.
    let short = WalkPricer::default().with_pass_ms(10.0);
    assert_eq!(short.open(4_000), (10.0e6 / 1.5 / 4_000.0) as u32);
    assert_eq!(short.next(area, 4000, 10.0), 4000);
    assert_eq!(short.next(area, 4000, 40.0), 1000);
}

#[test]
fn a_step_bounded_walk_is_priced_under_the_pass_target_and_follows_its_last_wall() {
    // A worker's mode-2 walks run the export's step-bounded passes, priced by its `StepPricer`
    // under the worker's pass target (`LiveTwin::walk_steps`).
    let area = 1_000_000u64;
    let p = WalkPricer::default();
    // Unmeasured, a walk's first pass runs every sample at the export's prior, 1.5 ns a step…
    assert_eq!(p.steps.cap_for(area, area, true), (WALK_PASS_MS * 1.0e6 / 1.5 / area as f64) as u32);
    // …sized for the target the worker sets.
    let wide = WalkPricer::default().with_pass_ms(4.0 * WALK_PASS_MS);
    assert_eq!(wide.steps.cap_for(area, area, true), (4.0 * WALK_PASS_MS * 1.0e6 / 1.5 / area as f64) as u32);
    // A later pass follows the last one's wall, at most doubling: the pixels still running ran
    // the whole last cap, so it does at most twice their work however dear their iterations.
    let mut q = WalkPricer::default();
    q.steps.observe(1.0, area, 100);
    assert_eq!(q.steps.cap_for(area, 1_000, false), 200);
    q.steps.observe(4.0 * WALK_PASS_MS, 1_000, 200);
    assert_eq!(q.steps.cap_for(area, 900, false), 50);
}

/// `headless` must drop EVERY sink a frame's params carry: a twin (the second GPU's motion
/// refreshes, `gpu_worker::render_live`) runs the window's own `prepare`, so a sink left in place
/// lands the twin's passes in the window's readings. Found 2026-10-16 in a field session with a
/// worker GPU: W6's `iterate_prov`, `live_prov` and `ran_out` were kept, so the twin overwrote the
/// window's record of the passes its GPU ran and the provenance its readings carry (78 provenance
/// mismatches in 7 minutes; `--motiontest --worker-gpu same` RED on A7). The struct is read from
/// the source, so a sink added later is held to this without editing the test.
#[test]
fn headless_drops_every_sink_the_params_carry() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let lib = std::fs::read_to_string(root.join("src/params.rs")).expect("src/params.rs");
    let mut sinks = Vec::new();
    let mut inside = false;
    for line in lib.lines() {
        if line.starts_with("pub struct MandelbrotParams {") {
            inside = true;
            continue;
        }
        if inside && line.trim_end() == "}" {
            break;
        }
        let Some((name, ty)) = (if inside { line.trim().strip_prefix("pub ").and_then(|r| r.split_once(": ")) } else { None }) else {
            continue;
        };
        if ty.starts_with("Option<") && (ty.contains("Atomic") || ty.contains("Sink")) {
            sinks.push(name.to_string());
        }
    }
    assert!(sinks.len() >= 20, "the scan found only {} sinks — it has stopped reading the struct: {sinks:?}", sinks.len());
    let twin = std::fs::read_to_string(root.join("src/twin.rs")).expect("src/twin.rs");
    let body: String = twin
        .lines()
        .skip_while(|l| !l.contains("pub fn headless(&self) -> Self {"))
        .take_while(|l| l.trim_end() != "    }")
        .collect::<Vec<_>>()
        .join("\n");
    assert!(body.contains("self.clone()"), "headless() was not found in src/twin.rs");
    let kept: Vec<_> = sinks.iter().filter(|n| !body.contains(&format!("p.{n} = None;"))).collect();
    assert!(kept.is_empty(), "headless() keeps the window's sink(s) {kept:?}: a twin's passes would land in the window's readings");
}

#[test]
fn a_gbuffers_escape_range_spans_its_escaped_texels_only() {
    // r: 0 = cleared, -1 interior, -2 glitched, positive = the smooth iteration it escaped at.
    let texel = |r: f32| [r, 0.0, 0.0, 0.0];
    let g = |rs: &[f32]| GBuffer {
        width: rs.len() as u32,
        height: 1,
        ss: 1,
        count_base: 0,
        iter: rs.iter().flat_map(|&r| texel(r)).collect(),
        aux: Vec::new(),
    };
    assert_eq!(g(&[-1.0, 1_778.5, 2_747.25, -2.0, 2_001.0]).escape_range(), Some((1_778.5, 2_747.25)));
    // Nothing escaped (all interior, or a cleared texture): no range to normalize to.
    assert_eq!(g(&[-1.0, -1.0, 0.0]).escape_range(), None);
    // A non-finite value is no escape.
    assert_eq!(g(&[f32::NAN, 5.0, f32::INFINITY]).escape_range(), Some((5.0, 5.0)));
    // A G-buffer stored at a count base (coloring plan D2) hands on the counts themselves, and its
    // fine histogram buckets them, not the stored values.
    let at = GBuffer { count_base: 5_111_808, ..g(&[-1.0, 66_632.5, 66_781.5]) };
    assert_eq!(at.escape_range(), Some((5_178_440.5, 5_178_589.5)));
    let plain = g(&[-1.0, 5_178_440.5, 5_178_589.5]);
    assert_eq!(at.escape_hist(5_178_000.0).counts, plain.escape_hist(5_178_000.0).counts);
}

#[test]
fn a_gbuffers_escaped_share_counts_only_escaped_texels() {
    let texel = |r: f32| [r, 0.0, 0.0, 0.0];
    let g = |rs: &[f32]| GBuffer {
        width: rs.len() as u32,
        height: 1,
        ss: 1,
        count_base: 0,
        iter: rs.iter().flat_map(|&r| texel(r)).collect(),
        aux: Vec::new(),
    };
    // Interior (-1), glitched (-2), cleared (0) and non-finite are not escapes.
    assert_eq!(g(&[-1.0, 1_778.5, -2.0, 0.0, f32::NAN, 2_001.0, -1.0, 5.0]).escaped_share(), 3.0 / 8.0);
    assert_eq!(g(&[]).escaped_share(), 0.0);
}

/// ⭐A family the chunk passes do not implement never walks on the twin (2026-11-29): they drew it
/// with Mandelbrot's step around its own reference, and the window showed the result while it
/// zoomed. The same capability the window and the exports ask, for every family there is.
#[test]
fn only_a_family_the_chunk_passes_implement_walks() {
    use fractadyne_core::coloring::ColorMethod;
    use fractadyne_core::formula::{caps, BURNING_SHIP, COUNT, MANDELBROT};
    let of = |formula| MandelbrotParams { formula, color_method: ColorMethod::Smooth.gpu_id(), ..MandelbrotParams::default() };
    for f in 0..COUNT {
        assert_eq!(walkable(&of(f), true), caps(f).resumable_passes, "formula {f}");
    }
    assert!(walkable(&of(MANDELBROT), true) && !walkable(&of(BURNING_SHIP), true), "both kinds are there");
}

/// ⭐A frame that accumulates orbit statistics as the orbit runs walks on the twin only where its
/// passes carry them (2026-11-19): a walk's resolve writes `AUX_NONE` into lanes its state does not
/// keep, and the window adopted the result — stripe-average coloring of an empty aux plane is one
/// flat color, which a deep zoom showed for most of its frames with the default same-card worker.
/// Smooth coloring walks wherever the device can; nothing walks without the resumable pipelines; a
/// statistic asked for directly counts as much as the method's own. Decomposition's final angle
/// alone walks (coloring plan B8: the resolve writes it from the state's z). ⭐Since 2026-12-08 a trap
/// that draws the outline walks too (`MandelbrotParams::trap_walks`: its running values ride in the
/// fourth state target), but not with its tail, the stripe or triangle sums beside it, or the period's
/// walk; any other shape keeps its tiles.
#[test]
fn a_frame_that_accumulates_orbit_statistics_walks_only_where_its_passes_carry_them() {
    use fractadyne_core::coloring::{ColorMethod, InteriorShading, Stat, StatSet};
    let smooth = MandelbrotParams { color_method: ColorMethod::Smooth.gpu_id(), ..MandelbrotParams::default() };
    assert!(walkable(&smooth, true), "smooth coloring walks");
    assert!(!walkable(&smooth, false), "no resumable pipelines, no walk");
    for m in [ColorMethod::Stripe, ColorMethod::TriangleIneq] {
        let p = MandelbrotParams { color_method: m.gpu_id(), ..MandelbrotParams::default() };
        assert!(p.iter_stats().accumulates(), "{m:?} accumulates statistics");
        assert!(!walkable(&p, true), "{m:?} must not walk");
    }
    let point = MandelbrotParams {
        color_method: ColorMethod::OrbitTrap.gpu_id(),
        ..MandelbrotParams::default()
    };
    assert!(
        point.iter_stats().accumulates() && !point.trap_walks(),
        "a point trap keeps its tiles"
    );
    assert!(!walkable(&point, true), "a point trap does not walk");
    let ring: Vec<[f64; 2]> = (0..=40)
        .map(|i| {
            let t = std::f64::consts::TAU * f64::from(i) / 40.0;
            [t.cos(), t.sin()]
        })
        .collect();
    let outline = fractadyne_core::outline::Outline::from_paths(&[ring]).unwrap();
    let trap = MandelbrotParams {
        trap_type: fractadyne_core::coloring::TrapType::Outline.gpu_id(),
        outline: Some(std::sync::Arc::new(crate::OutlineGpu::of(&outline))),
        ..point.clone()
    };
    assert!(
        trap.iter_stats().accumulates() && trap.trap_walks(),
        "the outline trap alone accumulates, and its walk carries it"
    );
    assert!(walkable(&trap, true), "the trap walks");
    assert!(!walkable(&trap, false));
    assert!(!walkable(&MandelbrotParams { trap_tail: 64, ..trap.clone() }, true), "not with its tail");
    assert!(!walkable(&MandelbrotParams { orbit_stats: StatSet::of(Stat::Stripe), ..trap.clone() }, true), "not with the stripe beside it");
    let mut period = trap.clone();
    period.interior.shading = InteriorShading::Period;
    assert!(period.period_walk() && !walkable(&period, true), "not with the period's walk");
    let decomposition = MandelbrotParams { color_method: ColorMethod::Decomposition.gpu_id(), ..MandelbrotParams::default() };
    assert_eq!(decomposition.iter_stats(), StatSet::of(Stat::Angle));
    assert!(walkable(&decomposition, true), "the final angle alone walks");
    assert!(!walkable(&decomposition, false));
    // A statistic asked for apart from the method (an interior coloring, say) counts as the method's:
    // the outline trap walks beside Smooth or the angle, the stripe does not, and a point trap beside
    // Smooth keeps its tiles.
    let point_inside = MandelbrotParams {
        orbit_stats: StatSet::of(Stat::Trap),
        ..smooth.clone()
    };
    assert!(
        !walkable(&point_inside, true),
        "a point trap beside Smooth keeps its tiles"
    );
    let trap_inside = MandelbrotParams {
        outline: trap.outline.clone(),
        ..point_inside
    };
    assert!(walkable(&trap_inside, true));
    let trap_inside = MandelbrotParams {
        orbit_stats: StatSet::of(Stat::Trap),
        outline: trap.outline.clone(),
        ..decomposition.clone()
    };
    assert!(walkable(&trap_inside, true), "the angle beside the trap");
    let stripe_inside = MandelbrotParams { orbit_stats: StatSet::of(Stat::Stripe), ..decomposition };
    assert!(!walkable(&stripe_inside, true), "the angle beside the stripe");
}
