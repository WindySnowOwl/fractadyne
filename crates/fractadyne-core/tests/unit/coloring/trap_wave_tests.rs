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

fn drum(m: u32, n: u32, phase: f32) -> TrapPlace {
    TrapPlace {
        phase,
        waves: TrapWaves {
            mode: [m, n],
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Drum)
}

/// J_m(x) by its power series (good to ~1e-7 absolute for x under 25 in f64: its largest terms are
/// ~1e9 there).
fn bessel_j(m: u32, x: f64) -> f64 {
    let mut term = (0.5 * x).powi(m as i32) / (1..=m).map(f64::from).product::<f64>();
    let mut sum = term;
    for k in 1..80 {
        term *= -(0.25 * x * x) / (f64::from(k) * f64::from(k + m));
        sum += term;
    }
    sum
}

/// The table's zeros are J_m's, in order: J_m changes sign across each one, and the k-th is the k-th
/// sign change from 0.
#[test]
fn the_bessel_zeros_table_is_j_ms_first_four_zeros() {
    for (m, row) in BESSEL_ZEROS.iter().enumerate() {
        let m = m as u32;
        let mut changes = 0;
        let mut last = bessel_j(m, 1e-3);
        let mut x = 1e-3;
        for (k, &z) in row.iter().enumerate() {
            assert!(
                bessel_j(m, z).abs() < 1e-6,
                "J_{m}({z}) = {}",
                bessel_j(m, z)
            );
            assert!(
                bessel_j(m, z - 1e-4) * bessel_j(m, z + 1e-4) < 0.0,
                "J_{m} keeps its sign across {z}"
            );
            // Count the sign changes up to just past it.
            while x < z + 1e-4 {
                x += 1e-3;
                let v = bessel_j(m, x);
                if v * last < 0.0 {
                    changes += 1;
                }
                last = v;
            }
            assert_eq!(changes, k + 1, "J_{m}'s zero {z} is not its {}th", k + 1);
        }
    }
}

/// Every still point of the mode sampled finely: its m diameters, its circles and its rim.
fn drum_brute(x: f64, y: f64, m: u32, n: u32) -> f64 {
    use std::f64::consts::PI;
    let row = BESSEL_ZEROS[m as usize];
    let mut best = f64::INFINITY;
    let rho = x.hypot(y);
    for k in 0..n as usize {
        best = best.min((rho - row[k] / row[n as usize - 1]).abs());
    }
    for j in 0..m {
        let th = PI / (2.0 * f64::from(m)) + f64::from(j) * PI / f64::from(m);
        for s in -4000..=4000 {
            let t = f64::from(s) / 4000.0;
            best = best.min((x - t * th.cos()).hypot(y - t * th.sin()));
        }
    }
    best
}

#[test]
fn the_round_drums_distance_is_exact() {
    let mut s = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    for (m, n) in [
        (3, 2),
        (0, 1),
        (0, 4),
        (1, 2),
        (2, 3),
        (5, 4),
        (8, 1),
        (8, 4),
    ] {
        let p = drum(m, n, 0.0);
        for _ in 0..150 {
            let (x, y) = ((2.0 * next() - 1.0) * 1.6, (2.0 * next() - 1.0) * 1.6);
            let (got, truth) = (p.dist(TrapType::Drum, x, y), drum_brute(x, y, m, n));
            // Exact: the brute force's sampling (1/4000 along a diameter) is the only difference.
            assert!(
                (got - truth).abs() < 3e-4,
                "({m}, {n}) at ({x}, {y}): {got} vs {truth}"
            );
        }
        // On its still set it is 0: the rim, each circle, each diameter.
        let zeros = &BESSEL_ZEROS[m as usize][..n as usize];
        let jmn = zeros[n as usize - 1];
        for (k, &z) in zeros.iter().enumerate() {
            let r = z / jmn;
            for a in [0.1f64, 1.3, 2.9, -2.2] {
                assert!(
                    p.dist(TrapType::Drum, r * a.cos(), r * a.sin()) < 1e-12,
                    "({m}, {n}) circle {k}"
                );
            }
        }
        for j in 0..m {
            let th = std::f64::consts::PI * (0.5 + f64::from(j)) / f64::from(m);
            for t in [-0.9, -0.3, 0.2, 0.7] {
                assert!(
                    p.dist(TrapType::Drum, t * th.cos(), t * th.sin()) < 1e-12,
                    "({m}, {n}) diameter {j}"
                );
            }
        }
        // There the mode itself is still: J_m(j_mn ρ) cos mθ is 0 on each circle and diameter.
        for (k, &z) in zeros.iter().enumerate() {
            let r = z / jmn;
            assert!(
                bessel_j(m, jmn * r).abs() < 1e-6,
                "({m}, {n}) circle {k} is a node"
            );
        }
    }
    // The center: on the diameters when there are any, else the nearest circle's radius away.
    assert_eq!(drum(3, 2, 0.0).dist(TrapType::Drum, 0.0, 0.0), 0.0);
    let r0 = BESSEL_ZEROS[0][0] / BESSEL_ZEROS[0][1];
    assert!((drum(0, 2, 0.0).dist(TrapType::Drum, 0.0, 0.0) - r0).abs() < 1e-12);
    // ⛔Very near a diameter, its distance and not 0: an orbit point 3.4e-9 off the vertical one (the
    // deep Burning Ship's, 2026-12-10), the vertical exactly |x|, and near a slanted one its projection.
    let p = drum(3, 2, 0.0);
    assert_eq!(p.dist(TrapType::Drum, 3.4e-9, 0.5), 3.4e-9);
    assert_eq!(p.dist(TrapType::Drum, -3.4e-9, -0.42), 3.4e-9);
    let th = std::f64::consts::PI / 6.0;
    let (x, y) = (0.6 * th.cos() - 2e-9 * th.sin(), 0.6 * th.sin() + 2e-9 * th.cos());
    assert!((p.dist(TrapType::Drum, x, y) - 2e-9).abs() < 1e-15, "{}", p.dist(TrapType::Drum, x, y));
}

#[test]
fn a_phase_turns_the_round_drum_by_its_symmetry() {
    let pts = [(0.3, 0.2), (-0.5, 0.41), (0.05, -0.77), (0.6, -0.1)];
    for m in 1..=8 {
        let p0 = drum(m, 2, 0.0);
        // A phase is a turn: folded into the rotation, the phase then 0.
        let quarter = drum(m, 2, 90.0);
        assert_eq!(quarter.phase, 0.0);
        assert!(
            (quarter.rotation - 45.0 / m as f32).abs() < 1e-4,
            "m {m}: {}",
            quarter.rotation
        );
        // Just short of +180° and at −180° (the same phase, wrapped) it is the mode turned +90°/m and
        // −90°/m, 180°/m apart, its symmetry: the same picture, so the animation loops with no jump.
        let (before, after) = (drum(m, 2, 179.999), drum(m, 2, -180.0));
        for (x, y) in pts {
            // The quarter turn's picture is the mode turned 45°/m.
            let a = -(45.0 / f64::from(m)).to_radians();
            let (xr, yr) = (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
            let want = p0.dist(TrapType::Drum, xr, yr);
            assert!(
                (quarter.dist(TrapType::Drum, x, y) - want).abs() < 1e-6,
                "m {m} at ({x}, {y})"
            );
            let (b, a) = (
                before.dist(TrapType::Drum, x, y),
                after.dist(TrapType::Drum, x, y),
            );
            assert!(
                (b - a).abs() < 1e-4,
                "m {m} at ({x}, {y}): {b} at +180, {a} at -180"
            );
        }
        assert!(p0.takes_phase(TrapType::Drum));
    }
    // All circles: a phase does nothing, and the panel offers none.
    let circles = drum(0, 3, 120.0);
    assert_eq!((circles.phase, circles.rotation), (0.0, 0.0));
    assert!(!drum(0, 3, 0.0).takes_phase(TrapType::Drum));
    // About a pivot every shape takes one.
    assert!(TrapPlace {
        pivot: [0.2, 0.0],
        ..drum(0, 3, 0.0)
    }
    .takes_phase(TrapType::Drum));
}

#[test]
fn the_round_drums_settings_are_kept_in_their_ranges_and_packed_for_the_shader() {
    // (The odd settings' drum is the square plate: the round one here.)
    let w = TrapWaves {
        mode: [11, 0],
        drum: DrumShape::Round,
        ..odd_waves()
    }
    .for_shape(TrapType::Drum);
    assert_eq!(w.mode, [DRUM_M_MAX, DRUM_N_MIN]);
    // What it ignores, at the defaults; the odd settings' second mode, (2, 3), it keeps (step 8).
    let d = TrapWaves::DEFAULT;
    assert_eq!(
        (
            w.wave,
            w.lobes,
            w.amplitude,
            w.rings,
            w.drum,
            w.mode2,
            w.sides,
            w.edge_mode,
            w.edges
        ),
        (
            d.wave,
            d.lobes,
            d.amplitude,
            d.rings,
            DrumShape::Round,
            Some([2, 3]),
            d.sides,
            d.edge_mode,
            d.edges
        )
    );
    // Its words: the circles' radii as f32 bits round m | n << 8.
    let p = drum(4, 3, 0.0);
    let r = drum_radii(4, 3);
    assert_eq!(
        p.wave_words(TrapType::Drum),
        [
            (r[0] as f32).to_bits(),
            4 | 3 << 8,
            (r[1] as f32).to_bits(),
            1.0f32.to_bits()
        ]
    );
    assert_eq!(p.count(TrapType::Drum), 4);
    assert_eq!(r[2], 1.0, "past the last circle inside the rim, the rim");
    assert_ne!(
        drum(4, 3, 0.0).bits(TrapType::Drum),
        drum(4, 2, 0.0).bits(TrapType::Drum)
    );
    assert_ne!(
        drum(4, 3, 0.0).bits(TrapType::Drum),
        drum(3, 3, 0.0).bits(TrapType::Drum)
    );
    // Its default measures exactly as the unit shape.
    let at = TrapPlace::DEFAULT.for_shape(TrapType::Drum);
    assert_eq!(
        at.dist(TrapType::Drum, 0.31, -0.2).to_bits(),
        TrapType::Drum.unit_dist(0.31, -0.2).to_bits()
    );
    // Closed: its rim, which Place on the cycle scales through a point.
    assert_eq!(TrapType::Drum.unit_radius(0.7), Some(1.0));
    let (placed, _) = drum(3, 2, 0.0).on_cycle(TrapType::Drum, &[[0.2, 0.35]]);
    assert!(placed.dist(TrapType::Drum, 0.2, 0.35) < 1e-6);
}

fn plate(m: u32, n: u32, phase: f32, second: Option<[u32; 2]>) -> TrapPlace {
    TrapPlace {
        phase,
        waves: TrapWaves {
            drum: DrumShape::Square,
            mode: [m, n],
            mode2: second,
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Drum)
}

/// The plate's field f at (x, y) as the shader forms it, for the brute force: its sign changes are its
/// still lines.
fn plate_f(x: f64, y: f64, p: TrapPlace) -> f64 {
    use std::f64::consts::PI;
    let s = PLATE_HALF;
    let (px, py) = ((x / s + 1.0) * 0.5, (y / s + 1.0) * 0.5);
    let fields = |[m, n]: [u32; 2]| {
        let (m, n) = (f64::from(m) * PI, f64::from(n) * PI);
        let (a, b) = (
            (n * px).cos() * (m * py).cos(),
            (m * px).cos() * (n * py).cos(),
        );
        (a - b, a + b)
    };
    let (f1, g1) = fields(p.waves.mode);
    let ph = p.phase_radians();
    match p.waves.mode2 {
        None => ph.cos() * f1 + ph.sin() * g1,
        Some(m2) => ph.cos() * f1 + ph.sin() * fields(m2).0,
    }
}

/// The plate's still lines and its outline sampled finely: the true distance.
fn plate_points(p: TrapPlace) -> Vec<(f64, f64)> {
    let s = PLATE_HALF;
    let k = 700;
    let at = |i: i32| -s + 2.0 * s * f64::from(i) / f64::from(k);
    let mut pts = Vec::new();
    for i in 0..=k {
        for j in 0..=k {
            let (x, y) = (at(i), at(j));
            let f = plate_f(x, y, p);
            // A sign change to the next sample along either axis: the line between them.
            for (x2, y2) in [(at(i + 1), y), (x, at(j + 1))] {
                if x2 <= s && y2 <= s {
                    let f2 = plate_f(x2, y2, p);
                    if f * f2 <= 0.0 && (f != 0.0 || f2 != 0.0) {
                        let t = f / (f - f2);
                        pts.push((x + t * (x2 - x), y + t * (y2 - y)));
                    }
                }
            }
        }
        // The outline.
        let a = at(i);
        pts.extend([(a, -s), (a, s), (-s, a), (s, a)]);
    }
    pts
}

#[test]
fn the_square_plates_distance_follows_its_still_lines() {
    let mut s = 0x6a09_e667_f3bc_c908u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    for p in [
        plate(3, 2, 0.0, None),
        plate(2, 5, 30.0, None),
        plate(1, 4, 120.0, None),
        plate(0, 2, 0.0, None),
        plate(1, 2, 45.0, Some([2, 5])),
    ] {
        let pts = plate_points(p);
        let (mut rel, mut near) = (Vec::new(), Vec::new());
        for _ in 0..150 {
            let (x, y) = ((2.0 * next() - 1.0) * 1.0, (2.0 * next() - 1.0) * 1.0);
            let truth = pts
                .iter()
                .map(|&(a, b)| (x - a).hypot(y - b))
                .fold(f64::INFINITY, f64::min);
            let err = (p.dist(TrapType::Drum, x, y) - truth).abs();
            rel.push(err / truth.max(1e-3));
            if truth < 0.03 {
                near.push(err);
            }
        }
        rel.sort_by(f64::total_cmp);
        near.sort_by(f64::total_cmp);
        // First order: close to its lines, where a trap's picture is sharpest, within a tenth of that
        // band (absolute: the brute force's grid, 0.002 apart, is the rest); far from them, by an
        // antinode where the gradient vanishes, it reads farther than it is (half as far again at 0.1
        // and beyond: `scratchpad b2/plate_err.py`, 2026-12-10; a floor on the gradient cut that only by
        // losing the near lines' accuracy, `plate_floor.py`).
        let (median, near90) = (rel[rel.len() / 2], near[near.len() * 9 / 10]);
        assert!(
            median < 0.1 && near90 < 0.003,
            "{:?}: median {median}, near the lines 90% {near90}",
            p.waves
        );
    }
}

#[test]
fn the_square_plates_figures_have_their_lines_and_cycle() {
    let s = PLATE_HALF;
    // The classic figure, A − B, through the diagonal X = Y, where A = B.
    for t in [-0.6, -0.2, 0.1, 0.5] {
        assert!(
            plate(3, 2, 0.0, None).dist(TrapType::Drum, t, t) < 1e-12,
            "on the diagonal at {t}"
        );
    }
    // Half a turn on, −f: the same lines exactly.
    for (x, y) in [(0.3, -0.1), (-0.52, 0.4), (0.05, 0.66), (1.2, 0.3)] {
        let (a, b) = (plate(2, 5, 30.0, None), plate(2, 5, -150.0, None));
        assert!(
            (a.dist(TrapType::Drum, x, y) - b.dist(TrapType::Drum, x, y)).abs() < 1e-9,
            "({x}, {y})"
        );
    }
    // At 45° A's straight grid: A = cos(nπX) cos(mπY) is 0 on X = 1/(2n).
    let grid = plate(3, 2, 45.0, None);
    let x = (2.0 * (1.0 / 4.0) - 1.0) * s; // n = 2: X = 1/4
    for y in [-0.6, -0.1, 0.3, 0.65] {
        assert!(grid.dist(TrapType::Drum, x, y) < 1e-9, "A's line at y {y}");
    }
    // On the outline 0; outside, the outline.
    assert!(plate(3, 2, 0.0, None).dist(TrapType::Drum, s, 0.2) < 1e-12);
    assert!((plate(3, 2, 0.0, None).dist(TrapType::Drum, s + 0.3, 0.0) - 0.3).abs() < 1e-12);
    // Two modes: at phase 0 the first's figure exactly, the second ignored.
    for (x, y) in [(0.3, -0.1), (-0.52, 0.4), (0.05, 0.66)] {
        assert_eq!(
            plate(1, 2, 0.0, Some([2, 5]))
                .dist(TrapType::Drum, x, y)
                .to_bits(),
            plate(1, 2, 0.0, None).dist(TrapType::Drum, x, y).to_bits()
        );
    }
}

#[test]
fn the_square_plates_settings_are_kept_apart_and_packed_for_the_shader() {
    // m = n is the still plate: n moves up one, or down one from the top; the second mode too.
    assert_eq!(plate(3, 3, 0.0, None).waves.mode, [3, 4]);
    assert_eq!(plate(8, 8, 0.0, None).waves.mode, [8, 7]);
    assert_eq!(
        plate(11, 2, 0.0, Some([5, 5])).waves,
        TrapWaves {
            drum: DrumShape::Square,
            mode: [8, 2],
            mode2: Some([5, 6]),
            ..TrapWaves::DEFAULT
        }
    );
    // A round drum keeps a second mode too (step 8), held to its own range.
    let round = TrapWaves {
        mode2: Some([2, 5]),
        ..TrapWaves::DEFAULT
    }
    .for_shape(TrapType::Drum);
    assert_eq!((round.drum, round.mode2), (DrumShape::Round, Some([2, 4])));
    // Its phase is its own, not a turn.
    let p = plate(2, 5, 70.0, None);
    assert_eq!((p.phase, p.rotation), (70.0, 0.0));
    assert_eq!(TrapType::Drum.phase_rule(p.waves), (true, 0.0));
    assert!(p.takes_phase(TrapType::Drum));
    // Its words: the mode with bit 15, the second mode with bit 16.
    assert_eq!(
        p.wave_words(TrapType::Drum),
        [0, 2 | 5 << 8 | 1 << 15, 0, 0]
    );
    assert_eq!(
        plate(1, 2, 0.0, Some([3, 7])).wave_words(TrapType::Drum),
        [0, 1 | 2 << 8 | 1 << 15, 3 | 7 << 8 | 1 << 16, 0]
    );
    assert_ne!(
        plate(1, 2, 0.0, None).bits(TrapType::Drum),
        plate(2, 1, 0.0, None).bits(TrapType::Drum)
    );
    // Closed: its outline is the square trap's square, which Place on the cycle scales through a point.
    for a in [0.1f64, 0.9, 2.2, -1.3] {
        assert_eq!(
            TrapType::Drum.unit_radius_waves(a, 0.0, p.waves),
            TrapType::Square.unit_radius(a)
        );
    }
    let (placed, _) = p.on_cycle(TrapType::Drum, &[[0.2, 0.35]]);
    assert!(placed.dist(TrapType::Drum, 0.2, 0.35) < 1e-6);
}

fn drum2(mode: [u32; 2], mode2: [u32; 2], phase: f32) -> TrapPlace {
    TrapPlace {
        phase,
        waves: TrapWaves {
            mode,
            mode2: Some(mode2),
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Drum)
}

/// The radial table holds the modes' Bessel profiles: R by its Hermite interpolation to f32's reach, R′
/// linearly to a part in a thousand of its largest.
#[test]
fn the_round_drums_radial_table_follows_its_bessel_functions() {
    for (a, b) in [([3, 2], [1, 3]), ([0, 4], [8, 4]), ([8, 1], [2, 2])] {
        let table = drum_table(a, b);
        assert_eq!(table.len(), DRUM_TABLE_N);
        let exact = |[m, n]: [u32; 2], r: f64| {
            let j = BESSEL_ZEROS[m as usize][n as usize - 1];
            let m = m as i32;
            // Core's J_m (this file's own `bessel_j` takes no negative order).
            (
                super::bessel_j(m, j * r),
                j * 0.5 * (super::bessel_j(m - 1, j * r) - super::bessel_j(m + 1, j * r)),
            )
        };
        let slope_top = (0..=200)
            .map(|k| {
                exact(a, f64::from(k) / 200.0)
                    .1
                    .abs()
                    .max(exact(b, f64::from(k) / 200.0).1.abs())
            })
            .fold(0.0, f64::max);
        for k in 0..=997 {
            let r = f64::from(k) / 997.0;
            let [r1, d1, r2, d2] = drum_table_at(&table, r);
            let ((e1, f1), (e2, f2)) = (exact(a, r), exact(b, r));
            assert!(
                (r1 - e1).abs() < 2e-6 && (r2 - e2).abs() < 2e-6,
                "{a:?} {b:?} at {r}: R {r1} vs {e1}, {r2} vs {e2}"
            );
            assert!(
                (d1 - f1).abs() < 1e-3 * slope_top && (d2 - f2).abs() < 1e-3 * slope_top,
                "{a:?} {b:?} at {r}: R' {d1} vs {f1}, {d2} vs {f2}"
            );
        }
        // Both still on the rim.
        let [r1, _, r2, _] = drum_table_at(&table, 1.0);
        assert!(r1.abs() < 1e-6 && r2.abs() < 1e-6);
    }
}

#[test]
fn the_round_drums_two_modes_blend_and_their_distance_follows_the_still_set() {
    use std::f64::consts::PI;
    // At phase 0 the first mode alone: still on its diameters and circles.
    let p = drum2([3, 2], [1, 3], 0.0);
    let r1 = BESSEL_ZEROS[3][0] / BESSEL_ZEROS[3][1];
    for a in [0.2f64, 1.4, -2.0] {
        assert!(
            p.dist(TrapType::Drum, r1 * a.cos(), r1 * a.sin()) < 1e-5,
            "its circle at {a}"
        );
    }
    let th = PI / 6.0;
    for t in [0.3, 0.75] {
        assert!(
            p.dist(TrapType::Drum, t * th.cos(), t * th.sin()) < 1e-6,
            "its diameter at {t}"
        );
    }
    // At 90° the second alone: (1, 3)'s vertical diameter.
    let q = drum2([3, 2], [1, 3], 90.0);
    for t in [-0.8, -0.35, 0.45] {
        assert!(
            q.dist(TrapType::Drum, 1e-9, t) < 1e-5,
            "the second's diameter at {t}"
        );
    }
    // Beyond the rim, the rim; the rim itself is still.
    let b = drum2([2, 1], [4, 2], 45.0);
    assert!((b.dist(TrapType::Drum, 1.3, 0.0) - 0.3).abs() < 1e-12);
    assert!(b.dist(TrapType::Drum, 0.6, 0.8) < 1e-6);
    // First order against the still set found by brute force (sign changes on a polar grid).
    let mut s = 0x1f83_d9ab_fb41_bd6bu64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    for p in [
        drum2([3, 2], [1, 3], 45.0),
        drum2([2, 1], [4, 2], 30.0),
        drum2([6, 1], [2, 2], 120.0),
    ] {
        let f = |x: f64, y: f64| {
            let (rho, th) = (x.hypot(y), y.atan2(x));
            let ph = p.phase_radians();
            let prof = |[m, n]: [u32; 2]| {
                super::bessel_j(m as i32, BESSEL_ZEROS[m as usize][n as usize - 1] * rho)
                    * (f64::from(m) * th).cos()
            };
            ph.cos() * prof(p.waves.mode) + ph.sin() * prof(p.waves.mode2.unwrap())
        };
        let k = 600;
        let at = |i: i32| -1.0 + 2.0 * f64::from(i) / f64::from(k);
        let mut pts = Vec::new();
        for i in 0..k {
            for j in 0..k {
                let (x, y) = (at(i), at(j));
                if x.hypot(y) > 1.0 {
                    continue;
                }
                let v = f(x, y);
                for (x2, y2) in [(at(i + 1), y), (x, at(j + 1))] {
                    if x2.hypot(y2) <= 1.0 {
                        let v2 = f(x2, y2);
                        if v * v2 <= 0.0 && (v != 0.0 || v2 != 0.0) {
                            let t = v / (v - v2);
                            pts.push((x + t * (x2 - x), y + t * (y2 - y)));
                        }
                    }
                }
            }
        }
        for k in 0..2000 {
            let a = f64::from(k) * std::f64::consts::TAU / 2000.0;
            pts.push((a.cos(), a.sin()));
        }
        let (mut rel, mut near) = (Vec::new(), Vec::new());
        for _ in 0..150 {
            let (x, y) = ((2.0 * next() - 1.0) * 1.1, (2.0 * next() - 1.0) * 1.1);
            let truth = pts
                .iter()
                .map(|&(a, b)| (x - a).hypot(y - b))
                .fold(f64::INFINITY, f64::min);
            let err = (p.dist(TrapType::Drum, x, y) - truth).abs();
            rel.push(err / truth.max(1e-3));
            if truth < 0.03 {
                near.push(err);
            }
        }
        rel.sort_by(f64::total_cmp);
        near.sort_by(f64::total_cmp);
        // First order, as the plate's: close by the lines within a tenth of that band (the grid, 0.0033
        // apart, is the rest), farther than it is by an antinode.
        let (median, near90) = (rel[rel.len() / 2], near[near.len() * 9 / 10]);
        assert!(
            median < 0.1 && near90 < 0.003,
            "{:?}: median {median}, near the lines 90% {near90}",
            p.waves
        );
    }
}

#[test]
fn a_second_mode_is_kept_apart_from_the_first() {
    // The round drum: the same mode moves its n by one.
    assert_eq!(second_mode(DrumShape::Round, [3, 2], [3, 2]), [3, 3]);
    assert_eq!(second_mode(DrumShape::Round, [3, 4], [3, 4]), [3, 3]);
    assert_eq!(second_mode(DrumShape::Round, [3, 2], [11, 0]), [8, 1]);
    // The square plate: neither the first nor the first swapped ((n, m)'s figure is (m, n)'s, negated).
    assert_eq!(second_mode(DrumShape::Square, [3, 2], [3, 2]), [3, 4]);
    assert_eq!(second_mode(DrumShape::Square, [3, 2], [2, 3]), [2, 4]);
    assert_eq!(second_mode(DrumShape::Square, [1, 2], [5, 5]), [5, 6]);
    for (drum, pairs) in [
        (DrumShape::Round, DRUM_PAIRS),
        (DrumShape::Square, PLATE_PAIRS),
    ] {
        for (a, b) in pairs {
            assert_eq!(
                second_mode(drum, a, b),
                b,
                "the suggested {a:?} + {b:?} is drawn as it is"
            );
            let w = TrapWaves {
                drum,
                mode: a,
                mode2: Some(b),
                ..TrapWaves::DEFAULT
            }
            .for_shape(TrapType::Drum);
            assert_eq!((w.mode, w.mode2), (a, Some(b)), "{drum:?} {a:?} + {b:?}");
        }
    }
    // Its words: the second mode first, the first with bit 17; its table's place is the frame's.
    let p = drum2([3, 2], [1, 3], 30.0);
    assert_eq!(
        p.wave_words(TrapType::Drum),
        [1 | 3 << 8, 3 | 2 << 8 | 1 << 17, 0, 0]
    );
    assert_eq!(
        (p.phase, p.rotation),
        (30.0, 0.0),
        "its phase blends, it does not turn"
    );
    assert_eq!(TrapType::Drum.tier_for(p), TrapTier::Chladni);
    assert_eq!(TrapType::Drum.tier_for(drum(3, 2, 0.0)), TrapTier::Drum);
    assert!(
        p.takes_phase(TrapType::Drum) && drum2([0, 2], [0, 3], 0.0).takes_phase(TrapType::Drum)
    );
    assert_ne!(
        drum2([3, 2], [1, 3], 0.0).bits(TrapType::Drum),
        drum2([3, 2], [1, 2], 0.0).bits(TrapType::Drum)
    );
}
