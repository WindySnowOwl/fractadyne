use super::*;

/// The keys are what files store: they never change, whatever the table's order.
#[test]
fn the_keys_are_the_persisted_ones() {
    let keys: Vec<_> = ColorMethod::ALL.iter().map(|m| m.key()).collect();
    assert_eq!(
        keys,
        [
            "smooth",
            "stripe",
            "triangle",
            "trap",
            "distance",
            "fringe",
            "decomposition",
            "orbit-shape"
        ]
    );
    let traps: Vec<_> = TrapType::ALL.iter().map(|t| t.key()).collect();
    assert_eq!(
        traps,
        [
            "point",
            "cross",
            "circle",
            "line",
            "square",
            "hexagon",
            "star",
            "sine",
            "s-curve",
            "sinc",
            "square-wave",
            "outline",
            "ring-wave",
            "ripples",
            "polygon-wave",
            "drum"
        ]
    );
}

/// Each variant's row is its own, and the GPU number is the row's position.
#[test]
fn every_variant_has_its_own_row_and_number() {
    assert_eq!(ColorMethod::ALL.len(), METHODS.len());
    for (i, m) in ColorMethod::ALL.into_iter().enumerate() {
        assert_eq!(m.gpu_id() as usize, i);
        // The row's contents, not its address: `METHODS` is a `const`, so `&METHODS[i]` points at a
        // fresh copy, the same address as `spec()`'s only when the optimizer merges them (it does in
        // release, not in a debug test build).
        assert_eq!((m.spec().key, m.spec().wgsl), (METHODS[i].key, METHODS[i].wgsl));
        assert_eq!(ColorMethod::from_gpu_id(m.gpu_id()), Some(m));
        assert_eq!(ColorMethod::parse_key(m.key()), Some(m));
        assert!(m.spec().wgsl.starts_with("METHOD_"), "{}", m.spec().wgsl);
    }
    assert_eq!(TrapType::ALL.len(), TRAPS.len());
    for (i, t) in TrapType::ALL.into_iter().enumerate() {
        assert_eq!(t.gpu_id() as usize, i);
        assert_eq!(TrapType::from_gpu_id(t.gpu_id()), Some(t));
        assert_eq!(TrapType::parse_key(t.key()), Some(t));
        assert!(t.spec().wgsl.starts_with("TRAP_"), "{}", t.spec().wgsl);
    }
    assert_eq!(ColorMethod::from_gpu_id(ColorMethod::ALL.len() as u32), None);
    assert_eq!(TrapType::from_gpu_id(TrapType::ALL.len() as u32), None);
}

#[test]
fn keys_and_shader_names_are_unique() {
    let mut seen = std::collections::HashSet::new();
    for m in ColorMethod::ALL {
        assert!(seen.insert(m.key()), "key {} twice", m.key());
        assert!(seen.insert(m.spec().wgsl), "shader name {} twice", m.spec().wgsl);
    }
    for t in TrapType::ALL {
        assert!(seen.insert(t.key()), "key {} twice", t.key());
        assert!(seen.insert(t.spec().wgsl), "shader name {} twice", t.spec().wgsl);
    }
    // A statistic's key is for logs only (never stored), so it may share a method's ("trap"); its
    // shader name may not share anything.
    let mut stat_keys = std::collections::HashSet::new();
    for s in Stat::ALL {
        assert!(stat_keys.insert(s.spec().key), "statistic key {} twice", s.spec().key);
        assert!(seen.insert(s.spec().wgsl), "shader name {} twice", s.spec().wgsl);
    }
}

/// Each statistic's row is its own and its bit is its position: one bit each, none shared.
#[test]
fn every_statistic_has_its_own_row_and_bit() {
    assert_eq!(Stat::ALL.len(), STATS.len());
    let mut all = 0u32;
    for (i, s) in Stat::ALL.into_iter().enumerate() {
        assert_eq!((s.spec().key, s.spec().wgsl), (STATS[i].key, STATS[i].wgsl)); // contents: see above
        assert_eq!(s.bit(), 1 << i);
        assert_eq!(all & s.bit(), 0, "{s:?} shares a bit");
        all |= s.bit();
        assert!(s.spec().wgsl.starts_with("STAT_"), "{}", s.spec().wgsl);
    }
}

/// The set's operations, and what it says about the iteration.
#[test]
fn a_set_of_statistics() {
    use Stat::*;
    let st = StatSet::of(Stripe);
    assert!(StatSet::NONE.is_empty() && StatSet::default().is_empty() && !st.is_empty());
    assert!(st.has(Stripe) && !st.has(Trap));
    let both = st.with(Trap);
    assert_eq!(both, StatSet::of(Trap).union(st));
    assert_eq!(both.iter().collect::<Vec<_>>(), [Stripe, Trap]);
    assert_eq!(both.bits(), Stripe.bit() | Trap.bit());
    assert_eq!(both.to_string(), "stripe+trap");
    assert_eq!(StatSet::NONE.to_string(), "none");
    // Every running statistic blocks the series and is folded by BLA; the final angle, read off
    // the final z at escape (B8), does neither and needs neither: it rides both and walks.
    assert!(!StatSet::NONE.blocks_iter_skip() && StatSet::NONE.rides_bla() && !StatSet::NONE.accumulates());
    for s in Stat::ALL {
        let one = StatSet::of(s);
        assert_eq!(one.blocks_iter_skip(), s != Angle, "{s:?}");
        assert!(one.rides_bla(), "{s:?}");
        assert_eq!(one.accumulates(), s != Angle, "{s:?}");
        assert_eq!(s.spec().at_escape, s == Angle, "{s:?}");
        assert_eq!(s.spec().bla_aggregate, s != Angle, "{s:?}: only a running statistic has a node aggregate");
    }
    let every = Stat::ALL.into_iter().fold(StatSet::NONE, StatSet::with);
    assert!(every.blocks_iter_skip() && every.rides_bla() && every.accumulates());
    // The angle beside a running statistic changes none of its rules.
    for s in [Stripe, Triangle, Trap] {
        let with = StatSet::of(s).with(Angle);
        assert_eq!(
            (with.blocks_iter_skip(), with.rides_bla(), with.accumulates()),
            (true, true, true),
            "{s:?} and the angle"
        );
    }
}

/// The full G-buffer (B3) is what BLA folds, and adding it to a frame that accumulates anything
/// changes none of that frame's rules: the series stays off and BLA stays as it was. That is what
/// makes the bundle cost only its operations, and the coloring matrix's `gbuffer` check rests on it
/// (the two renders must then agree channel for channel).
#[test]
fn the_gbuffer_changes_no_rule_of_a_frame_that_accumulates() {
    use Stat::*;
    assert_eq!(
        StatSet::GBUFFER,
        StatSet::of(Stripe).with(Triangle).with(Trap)
    );
    for bits in 1u32..(1 << Stat::ALL.len()) {
        let s = Stat::ALL.into_iter().filter(|x| bits & x.bit() != 0).fold(StatSet::NONE, StatSet::with);
        if !s.accumulates() {
            // The angle alone: the G-buffer would add the running statistics' rules (below).
            continue;
        }
        let g = s.union(StatSet::GBUFFER);
        assert_eq!(g.blocks_iter_skip(), s.blocks_iter_skip(), "{s}");
        assert_eq!(g.rides_bla(), s.rides_bla(), "{s}");
        assert_eq!(g.accumulates(), s.accumulates(), "{s}");
    }
    // Every method that reads a statistic reads one in the G-buffer, or the angle, or the orbit's
    // shape (which takes the stripe's lane, so the bundle holding the stripe cannot hold it: F3).
    for m in ColorMethod::ALL {
        if let Some(r) = m.reads() {
            assert!(StatSet::GBUFFER.has(r) || r == Angle || r == Shape, "{m:?}");
        }
    }
    // For a frame that accumulates nothing as it runs it is not free: it turns the series and the
    // walk off, for the angle alone too (which is why Decomposition does not carry it, B8).
    for s in [StatSet::NONE, StatSet::of(Angle)] {
        assert!(!s.blocks_iter_skip() && !s.accumulates(), "{s}");
        let g = s.union(StatSet::GBUFFER);
        assert!(g.blocks_iter_skip() && g.accumulates(), "{s}");
    }
    assert!(!StatSet::GBUFFER.has(Angle));
}

/// Where a frame carries the G-buffer: in floatexp, for the methods that read one of its
/// statistics; everywhere else, and for every other method, what the method reads. A change here
/// changes what every deep stripe, triangle or trap frame computes, so it should be deliberate.
#[test]
fn a_deep_frame_of_a_gbuffer_method_carries_the_gbuffer() {
    use ColorMethod::*;
    for m in ColorMethod::ALL {
        assert_eq!(m.orbit_stats_at(false), m.orbit_stats(), "{m:?} outside floatexp");
        let deep = m.orbit_stats_at(true);
        match m {
            Stripe | TriangleIneq | OrbitTrap => assert_eq!(deep, StatSet::GBUFFER, "{m:?}"),
            _ => assert_eq!(deep, m.orbit_stats(), "{m:?}"),
        }
        // It changes none of the frame's rules (see the test above).
        assert_eq!(deep.blocks_iter_skip(), m.orbit_stats().blocks_iter_skip(), "{m:?}");
        assert_eq!(deep.rides_bla(), m.orbit_stats().rides_bla(), "{m:?}");
        assert_eq!(deep.accumulates(), m.orbit_stats().accumulates(), "{m:?}");
        assert!(deep.has(m.reads().unwrap_or(Stat::Angle)) || m.reads().is_none(), "{m:?}");
    }
}

/// An unknown key is `None` to the strict reader and the default to the lenient one.
#[test]
fn an_unknown_key_is_none_or_the_default() {
    assert_eq!(ColorMethod::parse_key("Stripe"), None);
    assert_eq!(ColorMethod::parse_key(""), None);
    assert_eq!(ColorMethod::from_key("plasma"), ColorMethod::Smooth);
    assert_eq!(TrapType::parse_key("triangle"), None);
    assert_eq!(TrapType::from_key("triangle"), TrapType::Point);
}

/// The predicate sets as they were when each lived in its own `matches!` (main.rs and the GPU
/// crate before A10), and as the method rows said them before B2 moved the iteration's to
/// [`StatSet`]: through a method's own set they are the same sets. A change here changes what a
/// method computes or which accelerators it keeps, so it should be deliberate.
#[test]
fn the_predicate_sets_are_the_established_ones() {
    use ColorMethod::*;
    let set = |f: fn(ColorMethod) -> bool| -> Vec<ColorMethod> { ColorMethod::ALL.into_iter().filter(|m| f(*m)).collect() };
    // needs_aux
    assert_eq!(
        set(ColorMethod::reads_aux),
        [Stripe, TriangleIneq, OrbitTrap, Decomposition, OrbitShape]
    );
    assert_eq!(
        set(|m| !m.orbit_stats().is_empty()),
        [Stripe, TriangleIneq, OrbitTrap, Decomposition, OrbitShape]
    );
    // blocks_iter_skip: the running statistics (the final angle rides the series since B8)
    assert_eq!(
        set(|m| m.orbit_stats().blocks_iter_skip()),
        [Stripe, TriangleIneq, OrbitTrap, OrbitShape]
    );
    // accumulated as the orbit runs (the aux machinery, no walk in passes)
    assert_eq!(
        set(|m| m.orbit_stats().accumulates()),
        [Stripe, TriangleIneq, OrbitTrap, OrbitShape]
    );
    assert_eq!(
        set(ColorMethod::bounded_value),
        [Stripe, TriangleIneq, Fringe, Decomposition]
    );
    assert_eq!(
        set(ColorMethod::needs_distance_estimate),
        [Distance, Fringe]
    );
    // rides BLA: every method since B8 (the final angle needs no fold)
    assert_eq!(set(|m| m.orbit_stats().rides_bla()), ColorMethod::ALL);
    // Each reads its own statistic, and accumulates exactly it.
    assert_eq!(Stripe.reads(), Some(Stat::Stripe));
    assert_eq!(TriangleIneq.reads(), Some(Stat::Triangle));
    assert_eq!(OrbitTrap.reads(), Some(Stat::Trap));
    assert_eq!(Decomposition.reads(), Some(Stat::Angle));
    assert_eq!(OrbitShape.reads(), Some(Stat::Shape));
    for m in ColorMethod::ALL {
        assert_eq!(m.orbit_stats().iter().collect::<Vec<_>>(), m.reads().into_iter().collect::<Vec<_>>(), "{m:?}");
    }
}

/// A family offers what it computes: Distance only with a distance estimate, the methods that read
/// the orbit's statistics only where the iteration records them (not Newton).
#[test]
fn a_family_offers_what_it_computes() {
    use crate::formula::{caps, BURNING_SHIP, CUSTOM, MANDELBROT, NEWTON, PHOENIX};
    use ColorMethod::*;
    let offered = |f: u32| -> Vec<ColorMethod> { ColorMethod::ALL.into_iter().filter(|m| m.offered_for(caps(f))).collect() };
    assert_eq!(offered(MANDELBROT), ColorMethod::ALL);
    assert_eq!(offered(PHOENIX), ColorMethod::ALL);
    assert_eq!(
        offered(BURNING_SHIP),
        [
            Smooth,
            Stripe,
            TriangleIneq,
            OrbitTrap,
            Decomposition,
            OrbitShape
        ]
    );
    assert_eq!(
        offered(CUSTOM),
        [
            Smooth,
            Stripe,
            TriangleIneq,
            OrbitTrap,
            Decomposition,
            OrbitShape
        ]
    );
    assert_eq!(offered(NEWTON), [Smooth]);
    // Each with its own reason.
    assert_eq!(Distance.lacks(caps(BURNING_SHIP)), Some(Lacks::DistanceEstimate));
    assert_eq!(Stripe.lacks(caps(NEWTON)), Some(Lacks::OrbitStatistics));
    assert_eq!(Decomposition.lacks(caps(NEWTON)), Some(Lacks::OrbitStatistics));
    assert_eq!(Distance.lacks(caps(NEWTON)), Some(Lacks::DistanceEstimate));
    assert_eq!(Fringe.lacks(caps(BURNING_SHIP)), Some(Lacks::DistanceEstimate));
    assert_eq!(Smooth.lacks(caps(NEWTON)), None);
}

/// The shader gets one constant per method and per trap, named as the table says, with the
/// table's number.
#[test]
fn the_shader_constants_are_the_table() {
    let ids = wgsl_ids();
    for m in ColorMethod::ALL {
        let line = format!("const {}: u32 = {}u;", m.spec().wgsl, m.gpu_id());
        assert_eq!(ids.matches(&line).count(), 1, "{line}");
    }
    for t in TrapType::ALL {
        let line = format!("const {}: u32 = {}u;", t.spec().wgsl, t.gpu_id());
        assert_eq!(ids.matches(&line).count(), 1, "{line}");
    }
    for s in Stat::ALL {
        let line = format!("const {}: u32 = {}u;", s.spec().wgsl, s.bit());
        assert_eq!(ids.matches(&line).count(), 1, "{line}");
    }
    // ...and one per interior shading (coloring plan B5).
    for (i, name) in [(InteriorShading::Method, "INTERIOR_METHOD"), (InteriorShading::Solid, "INTERIOR_SOLID"), (InteriorShading::Trap, "INTERIOR_TRAP")] {
        let line = format!("const {name}: u32 = {}u;", i.gpu_id());
        assert_eq!(ids.matches(&line).count(), 1, "{line}");
    }
    let consts = ids.lines().filter(|l| l.starts_with("const ")).count();
    // ...and the trap shapes' five dimensions (F4 part 3, the sinc), as core has them.
    let dims = [("TRAP_STAR_INNER", STAR_INNER), ("TRAP_SINE_AMP", SINE_AMP), ("TRAP_SINE_FREQ", SINE_FREQ), ("TRAP_S_RADIUS", S_RADIUS), ("TRAP_SINC_FREQ", SINC_FREQ)];
    for (name, v) in dims {
        let line = format!("const {name}: f32 = {:?};", v as f32);
        assert_eq!(ids.matches(&line).count(), 1, "{line}");
    }
    // ...and the square wave's most harmonics.
    assert_eq!(ids.matches(&format!("const TRAP_HARMONICS_MAX: u32 = {HARMONICS_MAX}u;")).count(), 1);
    // ...and the outline's grid (F4 part 4): its cells per side and its half-width, and the margin its
    // scan's stops take off every bound.
    assert_eq!(ids.matches(&format!("const OUTLINE_GRID: u32 = {}u;", crate::outline::GRID)).count(), 1);
    assert_eq!(ids.matches(&format!("const OUTLINE_DOMAIN: f32 = {:?};", crate::outline::DOMAIN as f32)).count(), 1);
    assert_eq!(ids.matches(&format!("const OUTLINE_SKIP_MARGIN: f32 = {:?};", crate::outline::SKIP_MARGIN as f32)).count(), 1);
    // ...and the round drum's most diameters and its two modes' table's samples (coloring plan §12).
    assert_eq!(ids.matches(&format!("const TRAP_DRUM_M_MAX: u32 = {DRUM_M_MAX}u;")).count(), 1);
    assert_eq!(ids.matches(&format!("const TRAP_DRUM_TABLE_N: u32 = {DRUM_TABLE_N}u;")).count(), 1);
    assert_eq!(consts, ColorMethod::ALL.len() + TrapType::ALL.len() + Stat::ALL.len() + InteriorShading::ALL.len() + dims.len() + 1 + 3 + 2);
    // Every other line is a comment or blank, so the block can go anywhere at module scope.
    for l in ids.lines().filter(|l| !l.starts_with("const ")) {
        assert!(l.is_empty() || l.starts_with("//"), "{l:?}");
    }
}

/// The capability table as it stands (coloring plan B4): the methods colored from the main lane go
/// everywhere; the running statistics keep BLA but lose the series, the walk, glitch correction,
/// the normalized export and strips; decomposition's final angle, read at escape, keeps BLA, the
/// series and the walk (B8), goes through the corrector too (D1), and through strips, which keep
/// the main lane and the angle (§11, item 4b). The normalized export fits the escape count's range,
/// so it is Smooth's alone
/// (Decomposition came out one flat color with it, and Distance and Fringe lost theirs,
/// 2026-11-29). A change here changes what a menu or a dialog offers, so it should be deliberate.
#[test]
fn the_capability_table_is_the_established_one() {
    use Capability::*;
    use ColorMethod::*;
    for m in ColorMethod::ALL {
        let can: Vec<Capability> = Capability::ALL.into_iter().filter(|c| m.can(*c)).collect();
        let want: &[Capability] = match m {
            Smooth => &Capability::ALL,
            Distance | Fringe => &[GlitchCorrection, Strips, LiveWalk, Series, Bla],
            Stripe | TriangleIneq | OrbitTrap | OrbitShape => &[Bla],
            Decomposition => &[GlitchCorrection, Strips, LiveWalk, Series, Bla],
        };
        assert_eq!(can, want, "{m:?}");
        // The deep G-buffer changes none of it: the iteration's answers read the same off the
        // deep frame's statistics.
        let deep = m.orbit_stats_at(true);
        assert_eq!(m.can(Series), !deep.blocks_iter_skip(), "{m:?}");
        assert_eq!(m.can(Bla), deep.rides_bla(), "{m:?}");
        assert_eq!(m.can(LiveWalk), !deep.accumulates(), "{m:?}");
    }
    let keys: Vec<&str> = Capability::ALL.iter().map(|c| c.key()).collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "two capabilities share a key");
}

/// The method list's headings (coloring plan B6, design 9.1): the grouping the plan settled, every
/// method under exactly one heading, and no heading without a method (the list would show an empty
/// title).
#[test]
fn every_method_is_under_one_heading_and_no_heading_is_empty() {
    let listed: Vec<(MethodGroup, Vec<&str>)> =
        MethodGroup::ALL.iter().map(|g| (*g, g.methods().map(|m| m.key()).collect())).collect();
    assert_eq!(
        listed,
        [
            (MethodGroup::EscapeCount, vec!["smooth"]),
            (MethodGroup::Distance, vec!["distance", "fringe"]),
            (
                MethodGroup::OrbitStatistics,
                vec!["stripe", "triangle", "trap", "orbit-shape"]
            ),
            (MethodGroup::Angle, vec!["decomposition"]),
        ]
    );
    let total: usize = listed.iter().map(|(_, ms)| ms.len()).sum();
    assert_eq!(total, ColorMethod::ALL.len(), "a method is under no heading or under two");
}

/// What each shape takes from its placement (F4): the cross turns, the circle has a size, the
/// point neither.
#[test]
fn each_trap_shape_says_what_it_uses() {
    let uses: Vec<_> = TrapType::ALL.iter().map(|t| (t.key(), t.spec().turns, t.spec().sized, t.spec().closed)).collect();
    assert_eq!(
        uses,
        [
            ("point", false, false, false),
            ("cross", true, false, false),
            ("circle", false, true, true),
            ("line", true, false, false),
            ("square", true, true, true),
            ("hexagon", true, true, true),
            ("star", true, true, true),
            ("sine", true, true, false),
            ("s-curve", true, true, false),
            ("sinc", true, true, false),
            ("square-wave", true, true, false),
            ("outline", true, true, false),
            ("ring-wave", true, true, true),
            ("ripples", false, true, true),
            ("polygon-wave", true, true, true),
            ("drum", true, true, true),
        ]
    );
    // Which pipelines carry each shape's code: the six of F4 part 3 in the Extra ones, the two waves
    // in their own and the outline (F4 part 4) in its own, so adding each left the pipelines below
    // it as they were.
    let tiers: Vec<_> = TrapType::ALL.iter().map(|t| t.spec().tier).collect();
    use TrapTier::{Base, Drum, Extra, Outline, Polygon, Waves};
    // The vibrating ring and the ripples (coloring plan §12) in the waves' pipelines, the drum and the
    // vibrating polygon each in its own, below the outline's.
    assert_eq!(
        tiers,
        [
            Base, Base, Base, Extra, Extra, Extra, Extra, Extra, Extra, Waves, Waves, Outline,
            Waves, Waves, Polygon, Drum
        ]
    );
    assert!(Waves < Drum && Drum < Polygon && Polygon < Outline);
}

/// At the default placement every shape measures exactly as it always did, bit for bit: the
/// views and goldens from before F4 keep every pixel.
#[test]
fn the_default_placement_is_the_unit_shape_exactly() {
    let place = TrapPlace::default();
    assert!(place.is_default());
    for t in TrapType::ALL {
        for (x, y) in [(0.3, -0.7), (-1.9, 0.01), (1.0e-40, 3.0e-41), (0.0, 0.0), (250.0, -12.5)] {
            assert_eq!(place.dist(t, x, y).to_bits(), t.unit_dist(x, y).to_bits(), "{t:?} at ({x}, {y})");
        }
    }
}

/// The placed shapes, measured in the orbit's plane: the point at its center, the cross as the
/// two lines through its center turned counterclockwise, the circle with its size as the radius.
#[test]
fn a_placed_trap_is_measured_in_the_orbits_plane() {
    let c = [0.3f32, -0.2f32];
    let (cx, cy) = (f64::from(c[0]), f64::from(c[1]));
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    // The point: |z - center|, whatever the turn and size, which it does not use.
    let point = TrapPlace { center: c, rotation: 30.0, size: 3.0, phase: 0.0, ..TrapPlace::DEFAULT }.for_shape(TrapType::Point);
    assert_eq!((point.rotation, point.size), (0.0, 1.0));
    assert!(near(point.dist(TrapType::Point, cx + 0.3, cy + 0.4), 0.5));
    // The circle: radius = size, centered; a turn changes nothing.
    let circle = TrapPlace { center: c, rotation: 77.0, size: 0.5, phase: 0.0, ..TrapPlace::DEFAULT }.for_shape(TrapType::Circle);
    assert_eq!(circle.rotation, 0.0);
    for a in [0.0f64, 1.0, 2.5, 4.0] {
        assert!(near(circle.dist(TrapType::Circle, cx + 0.5 * a.cos(), cy + 0.5 * a.sin()), 0.0), "on the rim at {a}");
    }
    assert!(near(circle.dist(TrapType::Circle, cx, cy), 0.5), "the center is a radius away");
    assert!(near(circle.dist(TrapType::Circle, cx + 2.0, cy), 1.5));
    // The cross turned by 30 degrees: its arms run at 30 and 120 degrees through the center, and a
    // point at 75 degrees, between them, is r * sin 45 degrees from either.
    let cross = TrapPlace { center: c, rotation: 30.0, size: 9.0, phase: 0.0, ..TrapPlace::DEFAULT }.for_shape(TrapType::Cross);
    assert_eq!(cross.size, 1.0);
    let at = |deg: f64, r: f64| {
        let a = deg.to_radians();
        cross.dist(TrapType::Cross, cx + r * a.cos(), cy + r * a.sin())
    };
    for deg in [30.0, 120.0, 210.0, 300.0] {
        assert!(near(at(deg, 0.8), 0.0), "on the arm at {deg} degrees");
    }
    assert!(near(at(75.0, 1.0), std::f64::consts::FRAC_1_SQRT_2));
    // Unturned, the cross through the center is the axes moved there.
    let plain = TrapPlace { center: c, rotation: 0.0, size: 1.0, phase: 0.0, ..TrapPlace::DEFAULT };
    assert!(near(plain.dist(TrapType::Cross, cx + 0.25, cy - 0.5), 0.25));
}

/// What reaches the iteration is finite and in range: an unreadable number takes its default, the
/// size is clamped, and a negative zero is a zero (keys hash the bits).
#[test]
fn a_placement_for_a_shape_is_finite_and_clamped() {
    let wild = TrapPlace { center: [f32::NAN, -0.0], rotation: f32::INFINITY, size: 0.0, phase: 0.0, ..TrapPlace::DEFAULT };
    let c = wild.for_shape(TrapType::Circle);
    assert_eq!(c, TrapPlace { center: [0.0, 0.0], rotation: 0.0, size: TrapPlace::SIZE_MIN, phase: 0.0, ..TrapPlace::DEFAULT });
    assert_eq!(c.center[1].to_bits(), 0.0f32.to_bits(), "no negative zero");
    let x = wild.for_shape(TrapType::Cross);
    assert_eq!((x.rotation, x.size), (0.0, 1.0));
    assert_eq!(TrapPlace { size: 1.0e9, ..TrapPlace::DEFAULT }.for_shape(TrapType::Circle).size, TrapPlace::SIZE_MAX);
    // A placement the shape ignores entirely is the default, so it computes as before.
    assert!(TrapPlace { rotation: 45.0, size: 2.0, ..TrapPlace::DEFAULT }.for_shape(TrapType::Point).is_default());
}

/// The inside's own trap (`Trap::with_inside`): as its shape uses it, and none at all when it is the
/// trap itself, so a view whose inside "has its own" equal to the method's computes as one without.
#[test]
fn an_inside_trap_equal_to_the_trap_is_none() {
    let moved = TrapPlace { center: [0.3, -0.2], rotation: 40.0, size: 2.0, phase: 0.0, ..TrapPlace::DEFAULT };
    let t = Trap::new(TrapType::Cross, moved);
    assert_eq!(t.with_inside(TrapType::Cross, moved).inside, None, "the same trap");
    // The point ignores the turn and size, so a point with them is the plain point at that center.
    let p = Trap::new(TrapType::Point, TrapPlace { center: [0.3, -0.2], ..TrapPlace::DEFAULT });
    assert_eq!(p.with_inside(TrapType::Point, moved).inside, None, "the same point, as the point uses it");
    let inside = t.with_inside(TrapType::Circle, moved).inside.expect("a circle inside a cross");
    assert_eq!(inside, (TrapType::Circle, TrapPlace { center: [0.3, -0.2], rotation: 0.0, size: 2.0, phase: 0.0, ..TrapPlace::DEFAULT }));
    assert_ne!(t.with_inside(TrapType::Circle, moved).key_bits(), t.key_bits());
}

/// Placing the trap on a cycle (F4 part 2): its outline through a cycle point, the nearest first,
/// then each next one in orbit order, round the cycle. The period-2 bulb's cycle at the study's
/// view U: z+ near 0, z− at |z−| = 1.0047.
#[test]
fn the_trap_walks_the_cycle_it_is_placed_on() {
    let zp = [-0.02483685875720304, -0.2416742977846682];
    let zm = [-0.975163141242797, 0.2416742977846682];
    let cycle = [zp, zm];
    let f = |z: [f64; 2]| [z[0] as f32, z[1] as f32];
    // The point from the origin: z+ is nearer; then z−; then z+ again.
    let (p1, k1) = TrapPlace::DEFAULT.on_cycle(TrapType::Point, &cycle);
    assert_eq!((k1, p1.center), (0, f(zp)));
    let (p2, k2) = p1.on_cycle(TrapType::Point, &cycle);
    assert_eq!((k2, p2.center), (1, f(zm)));
    let (p3, k3) = p2.on_cycle(TrapType::Point, &cycle);
    assert_eq!((k3, p3.center), (0, f(zp)));
    // The cross is centered the same way and keeps its turn.
    let turned = TrapPlace { rotation: 30.0, ..TrapPlace::DEFAULT };
    let (x, _) = turned.on_cycle(TrapType::Cross, &cycle);
    assert_eq!((x.center, x.rotation), (f(zp), 30.0));
    // The circle keeps its center and passes through a cycle point: the unit circle is nearest z−
    // (|z−| − 1 = 0.0047 against 1 − |z+| = 0.757), then z+.
    let (c1, j1) = TrapPlace::DEFAULT.on_cycle(TrapType::Circle, &cycle);
    assert_eq!((j1, c1.center), (1, [0.0, 0.0]));
    assert!((f64::from(c1.size) - zm[0].hypot(zm[1])).abs() < 1e-6, "{}", c1.size);
    let (c2, j2) = c1.on_cycle(TrapType::Circle, &cycle);
    assert_eq!(j2, 0);
    assert!((f64::from(c2.size) - zp[0].hypot(zp[1])).abs() < 1e-6, "{}", c2.size);
    // Each placed trap passes through the point it took.
    assert!(p1.dist(TrapType::Point, zp[0], zp[1]) < 1e-7);
    assert!(x.dist(TrapType::Cross, zp[0], zp[1]) < 1e-7);
    assert!(c1.dist(TrapType::Circle, zm[0], zm[1]) < 1e-6);
}

/// The shapes of F4 part 3 measure their outlines: points on each outline are at distance 0, and
/// a few off it at their known distance.
#[test]
fn the_new_shapes_measure_their_outlines() {
    use std::f64::consts::{FRAC_1_SQRT_2, PI};
    let on = |t: TrapType, x: f64, y: f64| {
        let d = t.unit_dist(x, y);
        assert!(d.abs() < 1e-9, "{t:?}: ({x}, {y}) is on the outline, distance {d}");
    };
    let at = |t: TrapType, x: f64, y: f64, want: f64| {
        let d = t.unit_dist(x, y);
        assert!((d - want).abs() < 1e-9, "{t:?}: ({x}, {y}) at {d}, want {want}");
    };
    // The line: the real axis.
    on(TrapType::Line, 3.0, 0.0);
    at(TrapType::Line, -1.0, 0.25, 0.25);
    // The square, inscribed in the unit circle, sides along the axes: its corners and side midpoints.
    on(TrapType::Square, FRAC_1_SQRT_2, FRAC_1_SQRT_2);
    on(TrapType::Square, -FRAC_1_SQRT_2, 0.2);
    on(TrapType::Square, 0.1, -FRAC_1_SQRT_2);
    at(TrapType::Square, 0.0, 0.0, FRAC_1_SQRT_2);
    // The hexagon: a corner on the real axis, a side's midpoint at 30 degrees, cos 30 out.
    on(TrapType::Hexagon, 1.0, 0.0);
    on(TrapType::Hexagon, (PI / 6.0).cos() * (PI / 6.0).cos(), (PI / 6.0).cos() * (PI / 6.0).sin());
    // The star: a point up, the inner corners STAR_INNER out halfway between the points.
    on(TrapType::Star, 0.0, 1.0);
    let inner = PI / 2.0 + PI / 5.0;
    on(TrapType::Star, STAR_INNER * inner.cos(), STAR_INNER * inner.sin());
    // The sine wave through the origin.
    for x in [-1.3, -0.4, 0.0, 0.25, 0.9] {
        on(TrapType::Sine, x, SINE_AMP * (SINE_FREQ * x).sin());
    }
    // The S curve: its top, bottom and middle, the bowls' outer sides, and a point in the top bowl's
    // open quarter, nearer the bottom bowl (0.237 from it).
    for (x, y) in [(0.0, 1.0), (0.0, -1.0), (0.0, 0.0), (0.5, 0.5), (-0.5, 0.5), (-0.5, -0.5), (0.5, -0.5)] {
        on(TrapType::SCurve, x, y);
    }
    let q = (0.5 * FRAC_1_SQRT_2, 0.5 - 0.5 * FRAC_1_SQRT_2);
    at(TrapType::SCurve, q.0, q.1, (q.0.hypot(q.1 + 0.5) - 0.5).abs());
    // The sinc: its peak, its zeros at the whole numbers, a point on each side of where its formula
    // changes from the series to the quotient, and the first ripple.
    on(TrapType::Sinc, 0.0, 1.0);
    for x in [-3.0, -1.0, 1.0, 2.0] {
        on(TrapType::Sinc, x, 0.0);
    }
    for x in [0.5 / PI - 1e-9, 0.5 / PI + 1e-9, 0.1, 1.43] {
        on(TrapType::Sinc, x, (PI * x).sin() / (PI * x));
    }
    at(TrapType::Sinc, 0.0, 0.25, 0.75);
    // The square wave: its series summed directly, through the origin and on its plateaus.
    let h = SINE_AMP * 4.0 / PI;
    let series = |x: f64, n: u32| h * (0..n).map(|k| f64::from(2 * k + 1)).map(|m| (m * SINE_FREQ * x).sin() / m).sum::<f64>();
    for x in [-1.3, -0.4, 0.0, 0.2, 0.9] {
        on(TrapType::SquareWave, x, series(x, HARMONICS_DEFAULT));
    }
}

/// The sine wave's harmonics overlaid (user 2026-11-25): one is the wave alone, bit for bit as it
/// was; more draw the curves of two, three, ... times its frequency over it at its height, the trap
/// the nearest of them; its own count, kept only by the sine wave, clamped, in the key, and the waves'
/// tier above one.
#[test]
fn the_sine_wave_overlays_its_harmonics() {
    let sine = |n: u32| TrapPlace { sine_harmonics: n, ..TrapPlace::DEFAULT }.for_shape(TrapType::Sine);
    // One: the wave alone, exactly, with and without a phase.
    assert!(sine(1).is_default());
    for (x, y) in [(0.3, 0.1), (-1.2, -0.2), (0.0, 0.25)] {
        assert_eq!(sine(1).dist(TrapType::Sine, x, y).to_bits(), TrapType::Sine.unit_dist(x, y).to_bits());
        let a = TrapPlace { phase: 50.0, ..sine(1) }.dist(TrapType::Sine, x, y);
        let b = TrapPlace { phase: 50.0, ..TrapPlace::DEFAULT }.for_shape(TrapType::Sine).dist(TrapType::Sine, x, y);
        assert_eq!(a.to_bits(), b.to_bits());
    }
    // Four: every point on any of the four curves is on the trap, and a point is as near as the
    // nearest curve.
    let four = sine(4);
    for k in 1..=4u32 {
        for x in [-0.9, -0.2, 0.1, 0.55] {
            let y = SINE_AMP * (f64::from(k) * SINE_FREQ * x).sin();
            let d = four.dist(TrapType::Sine, x, y);
            assert!(d < 1e-12, "harmonic {k} at {x}: {d}");
        }
    }
    let each = |x: f64, y: f64| {
        (1..=4u32)
            .map(|k| {
                let u = SINE_FREQ * x;
                let (s, c) = (f64::from(k) * u).sin_cos();
                (y - SINE_AMP * s).abs() / (1.0 + (SINE_AMP * SINE_FREQ * f64::from(k) * c).powi(2)).sqrt()
            })
            .fold(f64::INFINITY, f64::min)
    };
    for (x, y) in [(0.3, 0.1), (-1.2, -0.2), (0.7, 0.29)] {
        assert!((four.dist(TrapType::Sine, x, y) - each(x, y)).abs() < 1e-12);
    }
    // The phase moves the whole pattern along itself, as it moves the wave.
    let shift = 30.0f64.to_radians() / SINE_FREQ;
    let shifted = TrapPlace { phase: 30.0, ..four };
    assert!((shifted.dist(TrapType::Sine, 0.2, 0.15) - four.dist(TrapType::Sine, 0.2 + shift, 0.15)).abs() < 1e-12);
    // Kept only by the sine wave, clamped, in the key; the waves' tier above one.
    assert_eq!((sine(0).sine_harmonics, sine(999).sine_harmonics), (HARMONICS_MIN, HARMONICS_MAX));
    for t in TrapType::ALL.into_iter().filter(|&t| t != TrapType::Sine) {
        assert!(!t.spec().overlaid, "{t:?}");
        assert_eq!(TrapPlace { sine_harmonics: 6, ..TrapPlace::DEFAULT }.for_shape(t).sine_harmonics, 1, "{t:?}");
        assert_eq!(t.tier_for(TrapPlace { sine_harmonics: 6, ..TrapPlace::DEFAULT }.for_shape(t)), t.spec().tier);
    }
    assert_ne!(sine(2).bits(TrapType::Sine), sine(3).bits(TrapType::Sine));
    assert_eq!((TrapType::Sine.tier_for(sine(1)), TrapType::Sine.tier_for(sine(2))), (TrapTier::Extra, TrapTier::Waves));
    // The count each shape draws with.
    let both = TrapPlace { harmonics: 7, sine_harmonics: 3, ..TrapPlace::DEFAULT };
    assert_eq!((both.count(TrapType::Sine), both.count(TrapType::SquareWave)), (3, 7));
}

/// The square wave is summed from its harmonics (user 2026-11-25): one is a sine wave of height
/// A·4/π; more come nearer the square wave of height A, its plateau at a quarter period and its
/// steep side at the origin; the count is kept only by the square wave, clamped, and is in the key.
#[test]
fn the_square_wave_is_summed_from_its_harmonics() {
    use std::f64::consts::PI;
    let wave = |n: u32| TrapPlace { harmonics: n, ..TrapPlace::DEFAULT }.for_shape(TrapType::SquareWave);
    let h = SINE_AMP * 4.0 / PI;
    let quarter = PI / 2.0 / SINE_FREQ;
    // One harmonic: the sine wave of height h.
    for x in [-0.6, 0.0, 0.15, quarter, 1.1] {
        let d = wave(1).dist(TrapType::SquareWave, x, h * (SINE_FREQ * x).sin());
        assert!(d < 1e-12, "one harmonic is a sine: off by {d} at {x}");
    }
    // At a quarter period the partial sums alternate about the plateau, A, and close on it.
    let top = |n: u32| (0..n).map(|k| f64::from(2 * k + 1)).map(|m| h * (m * PI / 2.0).sin() / m).sum::<f64>();
    assert!((top(32) - SINE_AMP).abs() < 0.02 * SINE_AMP, "{}", top(32));
    assert!(wave(32).dist(TrapType::SquareWave, quarter, top(32)) < 1e-12);
    assert!((top(32) - SINE_AMP).abs() < (top(2) - SINE_AMP).abs());
    // The side at the origin is steeper with more of them: a point just above it is nearer.
    let beside = |n: u32| wave(n).dist(TrapType::SquareWave, 0.0, 0.1);
    assert!(beside(32) < beside(5) && beside(5) < beside(1), "{} {} {}", beside(32), beside(5), beside(1));
    // Kept only by the square wave, and clamped.
    assert_eq!((wave(0).harmonics, wave(1000).harmonics), (HARMONICS_MIN, HARMONICS_MAX));
    for t in TrapType::ALL.into_iter().filter(|&t| t != TrapType::SquareWave) {
        assert!(!t.spec().harmonic, "{t:?}");
        assert_eq!(TrapPlace { harmonics: 9, ..TrapPlace::DEFAULT }.for_shape(t).harmonics, HARMONICS_DEFAULT, "{t:?}");
    }
    assert!(wave(HARMONICS_DEFAULT).is_default() && !wave(9).is_default());
    assert_ne!(
        wave(9).bits(TrapType::SquareWave),
        wave(10).bits(TrapType::SquareWave)
    );
    // The default count measures exactly as the unit shape.
    assert_eq!(wave(HARMONICS_DEFAULT).dist(TrapType::SquareWave, 0.3, 0.1).to_bits(), TrapType::SquareWave.unit_dist(0.3, 0.1).to_bits());
}

/// A closed shape's radius toward any angle meets its outline; an open shape has none.
#[test]
fn a_closed_shapes_radius_meets_its_outline() {
    for t in TrapType::ALL {
        if !t.spec().closed {
            assert_eq!(t.unit_radius(0.3), None, "{t:?}");
            continue;
        }
        for k in 0..72 {
            let a = f64::from(k) * std::f64::consts::TAU / 72.0 + 0.01;
            let r = t.unit_radius(a).expect("closed");
            let d = t.unit_dist(r * a.cos(), r * a.sin());
            assert!(d < 1e-9, "{t:?} at {a}: radius {r} is {d} off the outline");
        }
    }
}

/// Place on the cycle for the new shapes: a closed one keeps its center and turn and passes through
/// the cycle point; an open one is centered on it.
#[test]
fn the_new_shapes_are_placed_on_the_cycle() {
    let cycle = [[-0.02483685875720304, -0.2416742977846682], [-0.975163141242797, 0.2416742977846682]];
    let turned = TrapPlace { center: [0.1, 0.0], rotation: 20.0, size: 1.0, phase: 0.0, ..TrapPlace::DEFAULT };
    for t in [TrapType::Square, TrapType::Hexagon, TrapType::Star] {
        let (p, k) = turned.on_cycle(t, &cycle);
        assert_eq!((p.center, p.rotation), ([0.1, 0.0], 20.0), "{t:?} keeps its center and turn");
        assert!(p.dist(t, cycle[k][0], cycle[k][1]) < 1e-6, "{t:?} passes through the point it took");
    }
    for t in [TrapType::Line, TrapType::Sine, TrapType::SCurve, TrapType::SquareWave] {
        let (p, k) = turned.on_cycle(t, &cycle);
        assert_eq!(p.center, [cycle[k][0] as f32, cycle[k][1] as f32], "{t:?} is centered on the point");
        assert!(p.dist(t, cycle[k][0], cycle[k][1]) < 1e-6, "{t:?} passes through its center");
    }
    // The sinc's peak goes on the point (its center is its size below it, turned), and placing it
    // again moves on to the next point.
    let sized = TrapPlace { size: 0.4, ..turned };
    let (p, k) = sized.on_cycle(TrapType::Sinc, &cycle);
    assert!(p.dist(TrapType::Sinc, cycle[k][0], cycle[k][1]) < 1e-6, "the sinc passes through the point it took");
    let up = 20.0f64.to_radians() + std::f64::consts::FRAC_PI_2;
    let peak = [f64::from(p.center[0]) + 0.4 * up.cos(), f64::from(p.center[1]) + 0.4 * up.sin()];
    assert!((peak[0] - cycle[k][0]).hypot(peak[1] - cycle[k][1]) < 1e-6, "its peak is on it: {peak:?}");
    let (_, next) = p.on_cycle(TrapType::Sinc, &cycle);
    assert_eq!(next, (k + 1) % cycle.len());
}

/// The sine wave's phase shifts it along itself (user 2026-11-25): the wave at phase φ is the
/// unshifted one moved by φ/F along x, a full wave every 360°; no other shape has one; at 0 it is the
/// default, which measures exactly as before; and it is in the key.
#[test]
fn the_sine_wave_s_phase_shifts_it_along_itself() {
    let phased = |deg: f32| TrapPlace { phase: deg, ..TrapPlace::DEFAULT }.for_shape(TrapType::Sine);
    let shift = 75.0f64.to_radians() / SINE_FREQ;
    for (x, y) in [(0.1, 0.2), (-0.7, -0.05), (0.33, 0.29), (1.4, -0.31)] {
        let (a, b) = (phased(75.0).dist(TrapType::Sine, x, y), TrapType::Sine.unit_dist(x + shift, y));
        assert!((a - b).abs() < 1e-12, "at ({x}, {y}): {a} vs the moved wave's {b}");
    }
    assert_eq!(phased(360.0).phase, 0.0, "a full wave");
    assert_eq!(phased(190.0).phase, -170.0);
    assert_eq!(phased(-180.0).phase, -180.0);
    assert!(phased(0.0).is_default() && !phased(10.0).is_default());
    assert_ne!(phased(10.0).bits(TrapType::Sine), phased(20.0).bits(TrapType::Sine));
    // The standing ring keeps its phase too, for its wave (coloring plan §12; its own tests), and the
    // drum's row is phased for its later forms (one round mode's phase is a turn: its own tests).
    for t in TrapType::ALL
        .into_iter()
        .filter(|&t| !matches!(t, TrapType::Sine | TrapType::SquareWave | TrapType::RingWave | TrapType::Ripples | TrapType::PolygonWave | TrapType::Drum))
    {
        assert!(!t.spec().phased, "{t:?}");
        assert_eq!(TrapPlace { phase: 40.0, ..TrapPlace::DEFAULT }.for_shape(t).phase, 0.0, "{t:?} keeps no phase");
    }
    assert!(TrapType::Sine.spec().phased);
    // The square wave's phase moves it along itself too, as the sine's does.
    let sq = |deg: f32| TrapPlace { phase: deg, ..TrapPlace::DEFAULT }.for_shape(TrapType::SquareWave);
    for (x, y) in [(0.1, 0.2), (-0.7, -0.05), (0.33, 0.29)] {
        let (a, b) = (sq(75.0).dist(TrapType::SquareWave, x, y), TrapType::SquareWave.unit_dist(x + shift, y));
        assert!((a - b).abs() < 1e-12, "the square wave at ({x}, {y}): {a} vs {b}");
    }
    assert!(TrapType::SquareWave.spec().phased);
}

/// A chunk pass carries the trap's running values, not the stripe's or the triangle inequality's sums:
/// `accumulates_trap_alone` is the trap with nothing else accumulated (the final angle aside, read off
/// the final z), and false for a set that accumulates nothing.
#[test]
fn only_the_trap_alone_is_a_trap_frame_that_chunks() {
    let of = StatSet::of;
    assert!(of(Stat::Trap).accumulates_trap_alone());
    assert!(of(Stat::Trap).with(Stat::Angle).accumulates_trap_alone());
    assert!(!StatSet::NONE.accumulates_trap_alone());
    assert!(!of(Stat::Angle).accumulates_trap_alone());
    assert!(!of(Stat::Stripe).accumulates_trap_alone());
    assert!(!of(Stat::Triangle).accumulates_trap_alone());
    assert!(!of(Stat::Trap).with(Stat::Stripe).accumulates_trap_alone());
    assert!(!of(Stat::Trap).with(Stat::Triangle).accumulates_trap_alone());
    assert!(!StatSet::GBUFFER.accumulates_trap_alone());
    // Every set that accumulates the trap alone accumulates (the chunk scope adds it, never others).
    for bits in 0..16u32 {
        let s = Stat::ALL.iter().filter(|x| bits & (1 << (**x as u32)) != 0).fold(StatSet::NONE, |s, x| s.with(*x));
        if s.accumulates_trap_alone() {
            assert!(s.accumulates() && s.has(Stat::Trap), "{s}");
        }
    }
}

/// The inside by its period (coloring plan D3): its key and its shading's keys are what files
/// store; the choice of shading gives the GPU's (the multiplier's, or the trap's), whatever the
/// method; only those two, and the distance (G1), walk after a repeat; the period reads no statistic
/// and its trap shading the trap.
#[test]
fn the_period_inside_shades_as_chosen_and_walks() {
    assert_eq!(InteriorMode::parse_key("period"), Some(InteriorMode::Period));
    let keys: Vec<_> = PeriodShade::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(keys, ["multiplier", "trap"]);
    for s in PeriodShade::ALL {
        assert_eq!(PeriodShade::parse_key(s.key()), Some(s));
    }
    assert_eq!(PeriodShade::default(), PeriodShade::Multiplier);
    for m in ColorMethod::ALL {
        for own in [false, true] {
            assert_eq!(InteriorShading::for_view(InteriorMode::Period, m, own, PeriodShade::Multiplier), InteriorShading::Period);
            assert_eq!(InteriorShading::for_view(InteriorMode::Period, m, own, PeriodShade::Trap), InteriorShading::PeriodTrap);
            assert_eq!(InteriorShading::for_view(InteriorMode::Solid, m, own, PeriodShade::Trap), InteriorShading::Solid);
        }
    }
    let walking: Vec<_> = InteriorShading::ALL.into_iter().filter(|s| s.walks()).collect();
    assert_eq!(
        walking,
        [
            InteriorShading::Period,
            InteriorShading::PeriodTrap,
            InteriorShading::Distance
        ]
    );
    assert_eq!(InteriorMode::Period.reads(), None);
    assert_eq!(PeriodShade::Multiplier.reads(), None);
    assert_eq!(PeriodShade::Trap.reads(), Some(Stat::Trap));
}

/// The inside by its distance (coloring plan G1, §13): its key is what files store; whatever the
/// method, the colors or the period's shading, it shades as Distance; it walks (D3's walk finds it)
/// and only it has the walk hand back the distance; it reads no statistic; every inside but one color
/// is paletted.
#[test]
fn the_distance_inside_walks_and_hands_back_its_distance() {
    assert_eq!(
        InteriorMode::parse_key("distance"),
        Some(InteriorMode::Distance)
    );
    assert_eq!(InteriorMode::Distance.key(), "distance");
    for m in ColorMethod::ALL {
        for own in [false, true] {
            for shade in PeriodShade::ALL {
                assert_eq!(
                    InteriorShading::for_view(InteriorMode::Distance, m, own, shade),
                    InteriorShading::Distance
                );
            }
        }
    }
    let walking: Vec<_> = InteriorMode::ALL
        .into_iter()
        .filter(|m| m.walks())
        .collect();
    assert_eq!(walking, [InteriorMode::Period, InteriorMode::Distance]);
    let distance: Vec<_> = InteriorShading::ALL
        .into_iter()
        .filter(|s| s.walks_distance())
        .collect();
    assert_eq!(distance, [InteriorShading::Distance]);
    assert_eq!(InteriorMode::Distance.reads(), None);
    let paletted: Vec<_> = InteriorMode::ALL
        .into_iter()
        .filter(|m| !m.paletted())
        .collect();
    assert_eq!(paletted, [InteriorMode::Solid]);
}
