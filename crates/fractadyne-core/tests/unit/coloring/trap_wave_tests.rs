//! The standing-wave shapes' settings (coloring plan §12): `TrapWaves` on the trap's placement, and
//! the shapes that read them.

use super::*;

/// Settings far from the defaults in every field.
fn odd_waves() -> TrapWaves {
    TrapWaves {
        wave: RingWave::Running,
        lobes: 11,
        amplitude: 0.7,
        rings: 9,
        drum: DrumShape::Square,
        mode: [5, 1],
        mode2: Some([2, 3]),
        sides: 4,
        edge_mode: 3,
        edges: EdgeMotion::InTurn,
    }
}

#[test]
fn a_shape_that_reads_no_wave_settings_keeps_them_at_their_defaults_and_its_words_are_zeros() {
    // Step 2 of the plan: the settings exist and travel, and no picture or key of a shape that does
    // not read them changes. Carried from another shape, they are reset, so they never iterate a frame
    // again or move a bit.
    let mut seen = 0;
    for t in TrapType::ALL.into_iter().filter(|t| !t.reads_waves()) {
        let place = TrapPlace {
            waves: odd_waves(),
            ..TrapPlace::DEFAULT
        }
        .for_shape(t);
        assert_eq!(place, TrapPlace::DEFAULT.for_shape(t), "{t:?}");
        assert_eq!(odd_waves().words(t), [0; 4], "{t:?}");
        assert_eq!(place.bits(t)[7..], [0; 4], "{t:?}");
        seen += 1;
    }
    assert!(seen >= 12, "the shapes before the plan's: {seen}");
}

/// The vibrating ring `n`, `a` (standing, phase 0) at its default placement otherwise.
fn ring(n: u32, a: f32, wave: RingWave, phase: f32) -> TrapPlace {
    TrapPlace {
        phase,
        waves: TrapWaves {
            wave,
            lobes: n,
            amplitude: a,
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
}

/// The nearest point of the curve r(t) = 1 + amp cos(n t), sampled finely: the true distance.
fn brute(x: f64, y: f64, n: u32, amp: f64) -> f64 {
    (0..40_000)
        .map(|k| {
            let t = std::f64::consts::TAU * f64::from(k) / 40_000.0;
            let r = 1.0 + amp * (f64::from(n) * t).cos();
            (x - r * t.cos()).hypot(y - r * t.sin())
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn the_vibrating_rings_distance_follows_the_curve() {
    // A pseudo-random spread over the escape disk, and a cluster about the center, where the
    // first-order form alone fell to 0 (`ring_wave`).
    let mut s = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    for (n, a) in [(6, 0.3), (3, 0.3), (12, 0.3), (2, 0.15), (24, 0.5)] {
        let mut rel = Vec::new();
        for k in 0..400 {
            let span = if k < 300 { 2.2 } else { 0.3 };
            let (x, y) = ((2.0 * next() - 1.0) * span, (2.0 * next() - 1.0) * span);
            let d = ring_wave(x, y, n, a);
            let truth = brute(x, y, n, a);
            let rho = x.hypot(y);
            // Never farther than along its own ray, nor nearer than the band the ring lies in.
            let r = 1.0 + a * (f64::from(n) * y.atan2(x)).cos();
            assert!(
                d <= (rho - r).abs() + 1e-12,
                "n={n} a={a} ({x}, {y}): {d} past the ray's {}",
                (rho - r).abs()
            );
            assert!(
                d >= (1.0 - a - rho).max(rho - 1.0 - a) - 1e-12,
                "n={n} a={a} ({x}, {y}): {d} inside the band's bound"
            );
            rel.push((d - truth).abs() / truth.max(1e-3));
        }
        rel.sort_by(f64::total_cmp);
        let median = rel[rel.len() / 2];
        assert!(median < 0.1, "n={n} a={a}: median relative error {median}");
    }
    // On the curve the distance is 0, to first order exactly.
    for k in 0..24 {
        let t = std::f64::consts::TAU * f64::from(k) / 24.0 + 0.1;
        let r = 1.0 + 0.3 * (6.0 * t).cos();
        assert!(ring_wave(r * t.cos(), r * t.sin(), 6, 0.3) < 1e-12);
    }
    // At the very center, the band's inner edge.
    assert_eq!(ring_wave(0.0, 0.0, 6, 0.3), 0.7);
    assert_eq!(ring_wave(0.0, 0.0, 6, -0.3), 0.7);
}

#[test]
fn the_vibrating_ring_has_its_lobes_symmetry_and_its_phase_swings_it() {
    let place = ring(5, 0.4, RingWave::Standing, 0.0).for_shape(TrapType::RingWave);
    let turn = |x: f64, y: f64, deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        (c * x - s * y, s * x + c * y)
    };
    for (x, y) in [(0.9, 0.2), (1.3, -0.4), (0.1, 0.05), (-0.6, 0.7)] {
        let d = place.dist(TrapType::RingWave, x, y);
        let (tx, ty) = turn(x, y, 72.0);
        assert!(
            (place.dist(TrapType::RingWave, tx, ty) - d).abs() < 1e-12,
            "five-fold at ({x}, {y})"
        );
        // Mirror-symmetric about the real axis (a lobe on it).
        assert!((place.dist(TrapType::RingWave, x, -y) - d).abs() < 1e-12);
    }
    // Standing at 90°: the plain circle; at 180°, the lobes swapped (the ring turned half a lobe).
    let at = |phase: f32| ring(5, 0.4, RingWave::Standing, phase).for_shape(TrapType::RingWave);
    for (x, y) in [(0.9, 0.2), (1.3, -0.4), (0.4, 0.3)] {
        let circle = (f64::hypot(x, y) - 1.0).abs();
        assert!(
            (at(90.0).dist(TrapType::RingWave, x, y) - circle).abs() < 1e-9,
            "the circle at 90°"
        );
        let (hx, hy) = turn(x, y, 36.0);
        assert!(
            (at(180.0).dist(TrapType::RingWave, x, y) - at(0.0).dist(TrapType::RingWave, hx, hy))
                .abs()
                < 1e-9,
            "half a lobe at 180°"
        );
    }
    // A standing ring keeps its phase for its wave: the phase is the trap's, not a turn.
    assert_eq!((at(50.0).phase, at(50.0).rotation), (50.0, 0.0));
}

#[test]
fn a_running_ring_is_the_ring_turned_a_lobe_every_full_wave() {
    let running = |phase: f32| ring(6, 0.3, RingWave::Running, phase).for_shape(TrapType::RingWave);
    // Its phase is folded into the turn (`TrapType::phase_rule`): 360°/n of turn every 360° of phase.
    assert_eq!(running(90.0).phase, 0.0);
    assert!(
        (running(90.0).rotation - 15.0).abs() < 1e-4,
        "{}",
        running(90.0).rotation
    );
    let standing = ring(6, 0.3, RingWave::Standing, 0.0).for_shape(TrapType::RingWave);
    for (x, y) in [(0.9, 0.2), (1.3, -0.4), (0.4, 0.3)] {
        // r = 1 + a cos(n t - phase): the standing ring at phase 0, turned by phase / n.
        let (s, c) = (-15.0f64).to_radians().sin_cos();
        let (ux, uy) = (c * x - s * y, s * x + c * y);
        assert!(
            (running(90.0).dist(TrapType::RingWave, x, y)
                - standing.dist(TrapType::RingWave, ux, uy))
            .abs()
                < 1e-6
        );
        // A full wave turns it one lobe: the same picture.
        assert!(
            (running(179.9).dist(TrapType::RingWave, x, y)
                - running(-180.1).dist(TrapType::RingWave, x, y))
            .abs()
                < 1e-6
        );
    }
    assert!(TrapType::RingWave.takes_phase());
}

#[test]
fn the_rings_settings_are_kept_in_their_ranges_and_packed_for_the_shader() {
    let p = TrapPlace {
        waves: odd_waves(),
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::RingWave);
    // The ring keeps its own three settings; the others go back to their defaults.
    let d = TrapWaves::DEFAULT;
    assert_eq!(
        p.waves,
        TrapWaves {
            wave: RingWave::Running,
            lobes: 11,
            amplitude: 0.7,
            ..d
        }
    );
    let clamped = TrapPlace {
        waves: TrapWaves {
            lobes: 99,
            amplitude: 5.0,
            ..d
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::RingWave);
    assert_eq!(
        (clamped.waves.lobes, clamped.waves.amplitude),
        (RING_LOBES_MAX, WAVE_AMPLITUDE_MAX)
    );
    let low = TrapPlace {
        waves: TrapWaves {
            lobes: 0,
            amplitude: -1.0,
            ..d
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::RingWave);
    assert_eq!(
        (low.waves.lobes, low.waves.amplitude.to_bits()),
        (RING_LOBES_MIN, 0.0f32.to_bits())
    );
    let nan = TrapPlace {
        waves: TrapWaves {
            amplitude: f32::NAN,
            ..d
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::RingWave);
    assert_eq!(nan.waves.amplitude, d.amplitude);
    // The shader's words: the amplitude's bits, the lobes and a running wave in the counts.
    assert_eq!(
        p.waves.words(TrapType::RingWave),
        [0.7f32.to_bits(), 11 | 1 << 14, 0, 0]
    );
    assert_eq!(
        TrapPlace::DEFAULT
            .for_shape(TrapType::RingWave)
            .waves
            .words(TrapType::RingWave),
        [0.3f32.to_bits(), 6, 0, 0]
    );
    // The lobes are the count the shader's `trap_harm` carries.
    assert_eq!(p.count(TrapType::RingWave), 11);
    // A setting changes the key.
    let more = TrapPlace {
        waves: TrapWaves {
            lobes: 12,
            ..p.waves
        },
        ..p
    };
    assert_ne!(p.bits(TrapType::RingWave), more.bits(TrapType::RingWave));
}

#[test]
fn the_rings_outline_radius_is_on_the_ring_and_place_on_the_cycle_reaches_a_point() {
    let place = ring(4, 0.35, RingWave::Standing, 30.0).for_shape(TrapType::RingWave);
    for k in 0..16 {
        let angle = std::f64::consts::TAU * f64::from(k) / 16.0;
        let r = TrapType::RingWave
            .unit_radius_waves(angle, place.phase_radians(), place.waves)
            .unwrap();
        assert!(
            place.dist(TrapType::RingWave, r * angle.cos(), r * angle.sin()) < 1e-9,
            "angle {angle}"
        );
    }
    // Closed: scaled through a cycle point, which then lies on it.
    let cycle = [[0.4, 0.3], [-0.2, 0.5]];
    let (placed, k) = place.on_cycle(TrapType::RingWave, &cycle);
    assert!(
        placed.dist(TrapType::RingWave, cycle[k][0], cycle[k][1]) < 1e-5,
        "{}",
        placed.dist(TrapType::RingWave, cycle[k][0], cycle[k][1])
    );
}

/// The ripples `n` at `phase` (degrees), sized and centered, as a placement.
fn rippled(n: u32, phase: f32, center: [f32; 2], size: f32) -> TrapPlace {
    TrapPlace {
        phase,
        center,
        size,
        waves: TrapWaves {
            rings: n,
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Ripples)
}

#[test]
fn the_ripples_distance_is_the_nearest_ring_out_to_the_escape_circle() {
    // Four rings within the size, at phase 0: radii 0, 0.25, ..., 2 (the escape circle), nine of them.
    let p = rippled(4, 0.0, [0.0, 0.0], 1.0);
    assert_eq!(
        p.wave_words(TrapType::Ripples),
        [0, 4, 8, 0],
        "the last ring is the ninth, radius 2"
    );
    let radii: Vec<f64> = (0..=8).map(|k| f64::from(k) / 4.0).collect();
    for k in 0..400 {
        let rho = 3.0 * f64::from(k) / 400.0;
        let t = 0.7 + f64::from(k);
        let (x, y) = (rho * t.cos(), rho * t.sin());
        let truth = radii
            .iter()
            .map(|r| (rho - r).abs())
            .fold(f64::INFINITY, f64::min);
        assert!(
            (p.dist(TrapType::Ripples, x, y) - truth).abs() < 1e-12,
            "at radius {rho}"
        );
    }
    // Past the escape circle no more rings: the last one's distance grows.
    assert!((p.dist(TrapType::Ripples, 2.9, 0.0) - 0.9).abs() < 1e-12);
    // The default placement measures as the unit shape, and as this placement does.
    assert_eq!(
        TrapPlace::DEFAULT
            .dist(TrapType::Ripples, 0.6, 0.3)
            .to_bits(),
        TrapType::Ripples.unit_dist(0.6, 0.3).to_bits()
    );
    assert!(
        (p.dist(TrapType::Ripples, 0.6, 0.3) - TrapType::Ripples.unit_dist(0.6, 0.3)).abs() < 1e-15
    );
}

#[test]
fn the_ripples_phase_moves_them_out_a_spacing_every_full_wave() {
    // At 90°, a quarter of a spacing out: rings at 1/16, 5/16, ... (four within the size).
    let q = rippled(4, 90.0, [0.0, 0.0], 1.0);
    for k in 0..8 {
        let r = (f64::from(k) + 0.25) / 4.0;
        assert!(q.dist(TrapType::Ripples, r, 0.0) < 1e-12, "ring {k} at {r}");
    }
    // A full wave: the rings where they started (the phase wraps), and the picture the same.
    let (a, b) = (
        rippled(4, 179.0, [0.0, 0.0], 1.0),
        rippled(4, -181.0, [0.0, 0.0], 1.0),
    );
    assert!(
        (a.dist(TrapType::Ripples, 0.7, 0.2) - b.dist(TrapType::Ripples, 0.7, 0.2)).abs() < 1e-9
    );
    // The phase is the trap's (the ripples are phased), never a turn; they do not turn.
    assert_eq!((q.phase, q.rotation), (90.0, 0.0));
    assert!(TrapType::Ripples.takes_phase() && !TrapType::Ripples.spec().turns);
}

#[test]
fn the_ripples_last_ring_follows_where_the_trap_sits_and_its_size() {
    // Moved to (0.6, 0.8) (|c| = 1) at size 0.5, four rings within it: the escape circle reaches
    // (2 + 1) / 0.5 = 6 of its own units from there, 24 spacings.
    let p = rippled(4, 0.0, [0.6, 0.8], 0.5);
    assert!((p.ripples_reach() - 6.0).abs() < 1e-6);
    assert_eq!(p.wave_words(TrapType::Ripples)[2], 24);
    // A phase moves the last ring in under the reach: at 180° the rings are at (k + 0.5) / 4.
    assert_eq!(
        rippled(4, 180.0, [0.6, 0.8], 0.5).wave_words(TrapType::Ripples)[2],
        23
    );
    // Rings and their count clamped; the count is the shader's `trap_harm`.
    assert_eq!(
        rippled(0, 0.0, [0.0, 0.0], 1.0).waves.rings,
        RIPPLE_RINGS_MIN
    );
    assert_eq!(
        rippled(99, 0.0, [0.0, 0.0], 1.0).waves.rings,
        RIPPLE_RINGS_MAX
    );
    assert_eq!(rippled(9, 0.0, [0.0, 0.0], 1.0).count(TrapType::Ripples), 9);
    // A tiny size cannot ask for rings without end.
    assert!(
        rippled(32, 0.0, [0.0, 0.0], TrapPlace::SIZE_MIN).wave_words(TrapType::Ripples)[2] <= 4095
    );
    // Closed: its size is its outline, so Place on the cycle scales through the point.
    assert_eq!(TrapType::Ripples.unit_radius(1.3), Some(1.0));
    let (placed, k) = rippled(4, 0.0, [0.0, 0.0], 1.0).on_cycle(TrapType::Ripples, &[[0.3, 0.4]]);
    assert!(
        (f64::from(placed.size) - 0.5).abs() < 1e-6,
        "scaled to |z| = 0.5: {}",
        placed.size
    );
    assert!(placed.dist(TrapType::Ripples, 0.3, 0.4) < 1e-6, "{k}");
}

/// The vibrating polygon placed with these settings at `phase` (degrees).
fn polygon(n: u32, k: u32, a: f32, edges: EdgeMotion, phase: f32) -> TrapPlace {
    TrapPlace {
        phase,
        waves: TrapWaves {
            sides: n,
            edge_mode: k,
            amplitude: a,
            edges,
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::PolygonWave)
}

/// Every edge of the polygon sampled finely: the nearest point of its outline, the true distance.
fn polygon_brute(x: f64, y: f64, p: TrapPlace) -> f64 {
    use std::f64::consts::{PI, TAU};
    let w = p.waves;
    let n = f64::from(w.sides);
    let first = -0.5 * PI - PI / n;
    let len = 2.0 * (PI / n).sin();
    let mut best = f64::INFINITY;
    for j in 0..w.sides {
        let jf = f64::from(j);
        let (p0, p1) = (
            (first + jf * TAU / n).sin_cos(),
            (first + (jf + 1.0) * TAU / n).sin_cos(),
        );
        let (p0, p1) = ((p0.1, p0.0), (p1.1, p1.0));
        let e = ((p1.0 - p0.0) / len, (p1.1 - p0.1) / len);
        let nrm = (e.1, -e.0);
        let phase = p.phase_radians();
        let swing = match w.edges {
            EdgeMotion::Together => phase.cos(),
            EdgeMotion::Alternate => phase.cos() * if j % 2 == 0 { 1.0 } else { -1.0 },
            EdgeMotion::InTurn => (phase - TAU * jf / n).cos(),
        };
        let amp = f64::from(w.amplitude) * len * swing;
        for s in 0..=4000 {
            let t = f64::from(s) / 4000.0;
            let off = amp * (f64::from(w.edge_mode) * PI * t).sin();
            let (cx, cy) = (
                p0.0 + e.0 * len * t + nrm.0 * off,
                p0.1 + e.1 * len * t + nrm.1 * off,
            );
            best = best.min((x - cx).hypot(y - cy));
        }
    }
    best
}

#[test]
fn the_vibrating_polygons_distance_follows_its_edges() {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    for p in [
        polygon(5, 1, 0.3, EdgeMotion::Together, 0.0),
        polygon(5, 1, 0.3, EdgeMotion::Together, 180.0),
        polygon(3, 1, 0.3, EdgeMotion::Together, 0.0),
        polygon(4, 2, 0.15, EdgeMotion::Together, 30.0),
        polygon(6, 3, 0.12, EdgeMotion::Together, 0.0),
        polygon(6, 1, 0.25, EdgeMotion::Alternate, 0.0),
        polygon(4, 1, 0.22, EdgeMotion::InTurn, 45.0),
    ] {
        let mut rel = Vec::new();
        for _ in 0..200 {
            let (x, y) = ((2.0 * next() - 1.0) * 1.8, (2.0 * next() - 1.0) * 1.8);
            let truth = polygon_brute(x, y, p);
            rel.push((p.dist(TrapType::PolygonWave, x, y) - truth).abs() / truth.max(1e-3));
        }
        rel.sort_by(f64::total_cmp);
        // First order, as the ring's (its test allows 0.1 too): a bowed edge's curvature.
        let (median, p90) = (rel[rel.len() / 2], rel[rel.len() * 9 / 10]);
        assert!(
            median < 0.1 && p90 < 0.4,
            "{:?}: median {median}, 90% {p90}",
            p.waves
        );
    }
}

#[test]
fn the_vibrating_polygons_corners_stay_put_and_its_motions_have_their_symmetry() {
    use std::f64::consts::{PI, TAU};
    // The corners are pinned: on the outline at every phase and every motion.
    for edges in [
        EdgeMotion::Together,
        EdgeMotion::Alternate,
        EdgeMotion::InTurn,
    ] {
        for phase in [0.0, 70.0, 180.0, -120.0] {
            let p = polygon(6, 2, 0.3, edges, phase);
            for j in 0..6 {
                let (sn, cs) = (-0.5 * PI - PI / 6.0 + TAU * f64::from(j) / 6.0).sin_cos();
                assert!(
                    p.dist(TrapType::PolygonWave, cs, sn) < 1e-9,
                    "{edges:?} at {phase}: corner {j}"
                );
            }
        }
    }
    let turn = |x: f64, y: f64, deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        (c * x - s * y, s * x + c * y)
    };
    let pts = [(0.5, 0.3), (-0.8, 0.4), (0.2, -0.9), (1.1, 0.1)];
    // Together: n-fold. Alternately: n/2-fold (a turn of two edges), and one edge's turn flips it.
    let together = polygon(5, 1, 0.3, EdgeMotion::Together, 40.0);
    let alternate = polygon(6, 1, 0.3, EdgeMotion::Alternate, 40.0);
    for (x, y) in pts {
        let (tx, ty) = turn(x, y, 72.0);
        assert!(
            (together.dist(TrapType::PolygonWave, tx, ty)
                - together.dist(TrapType::PolygonWave, x, y))
            .abs()
                < 1e-9
        );
        let (ax, ay) = turn(x, y, 120.0);
        let (u, v) = (
            alternate.dist(TrapType::PolygonWave, ax, ay),
            alternate.dist(TrapType::PolygonWave, x, y),
        );
        assert!(
            (u - v).abs() < 1e-9,
            "alternately, two edges' turn at ({x}, {y}): {u} against {v}"
        );
        let (bx, by) = turn(x, y, 60.0);
        let flipped = polygon(6, 1, 0.3, EdgeMotion::Alternate, 220.0);
        assert!(
            (alternate.dist(TrapType::PolygonWave, bx, by)
                - flipped.dist(TrapType::PolygonWave, x, y))
            .abs()
                < 1e-9
        );
    }
    // In turn: 360°/n further on, the shape turned one edge.
    let at = |phase: f32| polygon(4, 1, 0.25, EdgeMotion::InTurn, phase);
    for (x, y) in pts {
        let (tx, ty) = turn(x, y, 90.0);
        assert!(
            (at(100.0).dist(TrapType::PolygonWave, tx, ty)
                - at(10.0).dist(TrapType::PolygonWave, x, y))
            .abs()
                < 1e-9
        );
    }
}

#[test]
fn the_vibrating_polygons_settings_are_kept_in_their_ranges() {
    // Alternately needs even sides: five sides swing together.
    assert_eq!(
        polygon(5, 1, 0.3, EdgeMotion::Alternate, 0.0).waves.edges,
        EdgeMotion::Together
    );
    assert_eq!(
        polygon(6, 1, 0.3, EdgeMotion::Alternate, 0.0).waves.edges,
        EdgeMotion::Alternate
    );
    // The amplitude under the polygon's own bound: three quarters of where bowed-in edges meet.
    let tri = polygon(3, 1, 0.9, EdgeMotion::Together, 0.0);
    assert!(
        (f64::from(tri.waves.amplitude) - 0.75 / (2.0 * (std::f64::consts::PI / 3.0).tan())).abs()
            < 1e-6
    );
    assert_eq!(
        polygon(5, 1, 0.3, EdgeMotion::Together, 0.0)
            .waves
            .amplitude,
        0.3
    );
    // Sides and mode clamped; the sides are the shader's count; the words carry mode and motion.
    let p = polygon(40, 0, 0.3, EdgeMotion::InTurn, 0.0);
    assert_eq!(
        (p.waves.sides, p.waves.edge_mode),
        (POLYGON_SIDES_MAX, EDGE_MODE_MIN)
    );
    assert_eq!(p.count(TrapType::PolygonWave), POLYGON_SIDES_MAX);
    assert_eq!(
        p.wave_words(TrapType::PolygonWave),
        [0.3f32.to_bits(), 12 | 1 << 8 | 2 << 12, 0, 0]
    );
    // Closed: its outline radius is on it, and Place on the cycle scales it through a point.
    let q = polygon(5, 1, 0.3, EdgeMotion::Together, 180.0);
    for k in 0..10 {
        let angle = 0.3 + std::f64::consts::TAU * f64::from(k) / 10.0;
        let r = TrapType::PolygonWave
            .unit_radius_waves(angle, q.phase_radians(), q.waves)
            .unwrap();
        assert!(
            q.dist(TrapType::PolygonWave, r * angle.cos(), r * angle.sin()) < 1e-6,
            "angle {angle}: radius {r}"
        );
    }
    let (placed, k) = q.on_cycle(TrapType::PolygonWave, &[[0.2, 0.35]]);
    assert!(
        placed.dist(TrapType::PolygonWave, 0.2, 0.35) < 1e-5,
        "{k}: {}",
        placed.dist(TrapType::PolygonWave, 0.2, 0.35)
    );
}
