use super::*;

#[test]
fn the_status_readouts_keep_their_width() {
    let (o1, s1) = status_readouts(7, Some(12));
    let (o2, s2) = status_readouts(4096, Some(999_999_999));
    assert_eq!(o1.chars().count(), o2.chars().count());
    assert_eq!(s1.chars().count(), s2.chars().count());
    let (_, s3) = status_readouts(7, None);
    assert_eq!(s1.chars().count(), s3.chars().count(), "a walk not yet landed keeps the width");
}

#[test]
fn nesting_counts_the_deepest_bracket() {
    let s = LSystem::parse("angle 20\naxiom X\nX = F[+X[-X]]F[-X]+X\n").unwrap();
    assert_eq!(nesting(&s.axiom), 0);
    assert_eq!(nesting(s.rule(b'X').unwrap()), 2);
}

#[test]
fn the_default_system_is_in_the_library() {
    let st = LSystemState::default();
    assert_eq!(st.system.name, DEFAULT_SYSTEM);
    assert!(st.tables.grows());
}

#[test]
fn walk_values_stay_in_the_palette_range() {
    // Every coloring writes a value in [0, 1] (the shader reads < 0 as "no line").
    // In f64 at 100 px a unit, and deep at 2^200 px a unit (the dragon at order ~400, 2^400
    // segments: an index past f64's integers).
    let st = LSystemState::default();
    let zero = || BigFloat::from_f64(0.0, 128);
    for (upp_log2, deep) in [(0.01f64.log2(), false), (-200.0, true)] {
        let order = st.order_for(upp_log2);
        assert_eq!(st.needs_deep(upp_log2, order), deep, "at 2^{upp_log2} px a unit");
        let mut big = None;
        for colouring in Colouring::ALL {
            let key = WalkKey {
                system: 1, tables: 1,
                order,
                centre: [zero(), zero()],
                upp_log2,
                size: [400, 300],
                colouring,
                margin: 1.0,
                deep,
            };
            let WalkOut { segments: segs, stats, big: used, .. } = walk_segments(&st.drawn_system(), &st.tables, big.clone(), None, &key, 4.0);
            assert_eq!(used.is_some(), deep);
            big = used;
            assert!(stats.segments > 0 && segs.len() as u64 == stats.segments, "{colouring:?} deep {deep}: {stats:?}");
            for s in &segs {
                assert!((0.0..=1.0).contains(&s.value), "{colouring:?}: {}", s.value);
            }
        }
    }
}

#[test]
fn a_stochastic_plant_reseeds_and_zooms_deep() {
    let mut st = LSystemState::default();
    st.set_system(library::find("Stochastic plant").unwrap().system().unwrap());
    assert!(st.tables.grows());
    let (id, n) = (st.tables_id, st.tables.axiom_entry(6).n);
    st.set_seed(st.system.seed + 1);
    assert_ne!(st.tables_id, id, "a new seed rebuilds the tables");
    assert_ne!(st.tables.axiom_entry(6).n, n, "another seed, another plant");
    // At its base, 2^60 px a unit: deep, and the stem is there.
    let upp_log2 = -60.0;
    let order = st.order_for(upp_log2);
    assert!(st.needs_deep(upp_log2, order));
    let zero = || BigFloat::from_f64(0.0, 128);
    let key = WalkKey {
        system: 1, tables: 1,
        order,
        centre: [zero(), zero()],
        upp_log2,
        size: [400, 300],
        colouring: Colouring::Depth,
        margin: 1.0,
        deep: true,
    };
    let out = walk_segments(&st.drawn_system(), &st.tables, None, None, &key, 4.0);
    assert!(out.big.is_some());
    assert!(out.stats.segments > 0 && !out.stats.stopped, "{:?}", out.stats);
}

#[test]
fn a_parametric_system_is_built_once_at_its_order_and_drawn() {
    let mut st = LSystemState::default();
    st.set_system(library::find("Branching pattern (ABOP 1.39)").unwrap().system().unwrap());
    // Its own order at any zoom, and never deep.
    assert_eq!(st.order_for(-5.0), 13);
    assert_eq!(st.order_for(-300.0), 13);
    assert!(!st.needs_deep(-300.0, 13));
    let zero = || BigFloat::from_f64(0.0, 128);
    let key = WalkKey {
        system: 1, tables: 1,
        order: 13,
        centre: [zero(), zero()],
        upp_log2: -8.0,
        size: [400, 300],
        colouring: Colouring::Depth,
        margin: 1.0,
        deep: false,
    };
    let out = walk_segments(&st.drawn_system(), &st.tables, None, None, &key, 1.0);
    let x = out.ex.expect("its word");
    assert_eq!(x.order, 13);
    assert!(out.stats.segments > 0, "{:?}", out.stats);
    assert!(out.segments.iter().all(|s| (0.0..=1.0).contains(&s.value)));
    // The word handed back is drawn again, not rebuilt.
    let again = walk_segments(&st.drawn_system(), &st.tables, None, Some(x.clone()), &key, 1.0);
    assert!(Arc::ptr_eq(&again.ex.unwrap(), &x));
    assert_eq!(again.stats, out.stats);
}

/// The SVG of a view holds its walk: a path per run of joined lines, a polygon per filled shape.
#[test]
fn an_svg_holds_the_walk_of_its_view() {
    let mut st = LSystemState::default();
    st.set_system(library::find("Mango leaf").unwrap().system().unwrap());
    let t = st.tables.clone();
    let order = st.order_for(0.0);
    let zero = || BigFloat::from_f64(0.0, 128);
    let key = WalkKey {
        system: 1, tables: 1,
        order,
        centre: [zero(), BigFloat::from_f64(20.0, 128)],
        upp_log2: -1.0,
        size: [300, 200],
        colouring: Colouring::Depth,
        margin: 1.0,
        deep: false,
    };
    let out = walk_segments(&st.drawn_system(), &t, None, None, &key, st.depth_scale(order));
    assert!(!out.outlines.is_empty() && !out.segments.is_empty(), "{:?}", out.stats);
    let doc = svg::document(&svg::Picture {
        size: key.size,
        width: 1.5,
        segments: &out.segments,
        polygons: &out.outlines,
        colour: &|v| [(v * 255.0) as u8, 0, 0],
        background: [0, 0, 0],
        title: "Mango leaf",
    });
    assert_eq!(doc.matches("<polygon ").count(), out.outlines.len());
    let lines: usize = doc.lines().filter(|l| l.starts_with("<path ")).map(|l| l.matches(" L").count()).sum();
    assert_eq!(lines, out.segments.len(), "every segment a line of some path");
}

#[test]
fn the_curve_draws_itself_on_and_stops_at_the_end() {
    let mut st = LSystemState::default();
    st.toggle_draw_on();
    assert_eq!(st.progress, 0.0, "from the start, when it was all drawn");
    assert!(st.animating());
    // A second in: an eighth of the way.
    st.draw_anim = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    st.animate();
    assert!((f64::from(st.progress) - 1.0 / DRAW_SECONDS).abs() < 0.01, "{}", st.progress);
    // Long past the end: all of it, and stopped.
    st.draw_anim = Some(std::time::Instant::now() - std::time::Duration::from_secs(100));
    st.animate();
    assert_eq!(st.progress, 1.0);
    assert!(!st.animating());
    // Paused part of the way, it resumes from there.
    st.progress = 0.3;
    st.toggle_draw_on();
    assert_eq!(st.progress, 0.3);
    st.toggle_draw_on();
    assert!(!st.animating());
}

#[test]
fn the_angle_sweeps_there_and_back() {
    let mut st = LSystemState::default();
    st.set_angle(Some(100.0));
    let tables = st.tables_id;
    st.toggle_angle_sweep();
    st.angle_anim = Some((std::time::Instant::now() - std::time::Duration::from_millis(200), 1.0));
    st.animate();
    let a = st.angle.unwrap();
    assert!((a - (100.0 + 0.2 * ANGLE_SPEED)).abs() < 0.05, "{a}");
    assert_ne!(st.tables_id, tables, "the tables follow the angle");
    // At the top of its range it turns back.
    st.set_angle(Some(ANGLE_RANGE[1] - 0.1));
    st.angle_anim = Some((std::time::Instant::now() - std::time::Duration::from_millis(100), 1.0));
    st.animate();
    assert!(st.angle.unwrap() < ANGLE_RANGE[1] && st.angle_anim.is_some_and(|(_, d)| d < 0.0), "{:?}", st.angle);
}

/// While the angle sweeps, every walk lands a step behind it: it is still drawn (the picture would
/// otherwise blink out on every step); another system's walk is not.
#[test]
fn a_walk_at_the_angle_a_moment_ago_is_drawn_and_another_systems_is_not() {
    let mut st = LSystemState::default();
    let key = |st: &LSystemState| WalkKey {
        system: st.system_id,
        tables: st.tables_id,
        order: 4,
        centre: [BigFloat::from_f64(0.0, 128), BigFloat::from_f64(0.0, 128)],
        upp_log2: -6.0,
        size: [200, 200],
        colouring: Colouring::Plain,
        margin: 1.0,
        deep: false,
    };
    let landed = |st: &LSystemState, k: WalkKey| {
        let out = walk_segments(&st.drawn_system(), &st.tables, None, None, &k, 1.0);
        let w = Walked { key: k, segments: Arc::new(out.segments), triangles: Arc::new(out.triangles), shapes_at: out.shapes_at, id: 9, stats: out.stats, ms: 0.0, big: None, ex: None };
        Job { result: Arc::new(Mutex::new(Some(w))), done: Arc::new(AtomicBool::new(true)) }
    };
    let k0 = key(&st);
    st.job = Some(landed(&st, k0));
    st.set_angle(Some(91.0));
    st.drive(key(&st));
    assert!(st.shown.as_ref().is_some_and(|w| w.key.tables != st.tables_id && w.id == 9), "the walk at the old angle is drawn");
    // Another system: its walk is dropped.
    let old = key(&st);
    st.job = Some(landed(&st, old));
    st.set_system(library::find("Koch curve").unwrap().system().unwrap());
    st.drive(key(&st));
    assert!(st.shown.is_none());
}

#[test]
fn a_centre_difference_divides_at_any_scale() {
    let p = 4096;
    let d = fractadyne_core::bf_sub(&BigFloat::from_f64(1.0, p), &BigFloat::from_f64(1.0 - 2f64.powi(-40), p), p);
    assert_eq!(ratio_f64(&d, -40.0 - 3.0), 8.0);
    // 2^-1100 / 2^-1102: both outside f64, the ratio inside.
    let mut tiny = BigFloat::from_f64(-1.0, p);
    tiny.set_exponent(tiny.exponent().unwrap() - 1100);
    assert_eq!(ratio_f64(&tiny, -1102.0), -4.0);
    assert_eq!(ratio_f64(&BigFloat::from_f64(0.0, p), -5.0), 0.0);
}

#[test]
fn a_filled_shape_becomes_triangles_inside_the_view() {
    // A filled snowflake framed: its triangles cover about the snowflake's area, and every corner
    // is within the clip rectangle around the view.
    let mut st = LSystemState::default();
    st.set_system(LSystem::parse("angle 60\naxiom {F++F++F}\nF = F-F++F-F\n").unwrap());
    let t = st.tables.clone();
    let b = lsystem::bounds(&t, 4, 1 << 20).unwrap();
    let upp = ((b[2] - b[0]) / 300.0).max((b[3] - b[1]) / 300.0);
    let centre = [BigFloat::from_f64(0.5 * (b[0] + b[2]), 128), BigFloat::from_f64(0.5 * (b[1] + b[3]), 128)];
    let key = WalkKey { system: 1, tables: 1, order: 4, centre, upp_log2: upp.log2(), size: [320, 320], colouring: Colouring::Plain, margin: 1.0, deep: false };
    let out = walk_segments(&st.drawn_system(), &t, None, None, &key, 1.0);
    assert!(out.segments.is_empty(), "inside braces the turtle draws no lines");
    assert!(!out.triangles.is_empty());
    let area: f64 = out
        .triangles
        .iter()
        .map(|tr| {
            let (a, b, c) = (tr.a, tr.b, tr.c);
            0.5 * f64::from(((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs())
        })
        .sum();
    // The order-n snowflake's area is A0·(1 + ⅓·Σ_{k<n} (4/9)^k), A0 its triangle's (side 3^n
    // steps): at order 4, A0·3448/2187. The triangles must cover exactly that.
    let side = (t.step(4)[0].hypot(t.step(4)[1])) * 81.0 / upp;
    let want = 3f64.sqrt() / 4.0 * side * side * 3448.0 / 2187.0;
    assert!((area - want).abs() < 1e-4 * want, "fill {area} px², the snowflake {want} px²");
    for tr in &out.triangles {
        for p in [tr.a, tr.b, tr.c] {
            assert!(p[0].abs() <= 166.0 && p[1].abs() <= 166.0, "{p:?} outside the clip");
        }
    }
}

/// What the readouts count is what is on screen: with Draw on part of the way, the segments and shapes
/// the shader does not hide (2026-12-25: a Peano curve at 85% said all of its 59,048 segments were
/// drawn). They are counted by a binary search, so every walk must hand them over in the curve's order.
#[test]
fn the_readouts_count_the_part_that_is_drawn() {
    let zero = || BigFloat::from_f64(0.0, 128);
    let mut with_shapes = 0;
    for e in library::SYSTEMS {
        let mut st = LSystemState::default();
        st.set_system(e.system().unwrap());
        let expanded = st.system.expanded.is_some();
        // The whole of it, coarse; and deep in it, where the walk is another.
        for (upp_log2, deep) in [(-1.0, false), (-60.0, true)] {
            if deep && (expanded || !st.tables.grows()) {
                continue;
            }
            let order = st.order_for(upp_log2);
            let key = WalkKey {
                system: st.system_id,
                tables: st.tables_id,
                order,
                centre: [zero(), zero()],
                upp_log2,
                size: [400, 300],
                colouring: Colouring::Position,
                margin: 1.0,
                deep: st.needs_deep(upp_log2, order),
            };
            let out = walk_segments(&st.drawn_system(), &st.tables, None, None, &key, 1.0);
            let name = e.name;
            assert!(out.segments.windows(2).all(|w| w[0].t[0] <= w[1].t[0]), "{name}, deep {deep}: out of the curve's order");
            assert_eq!(out.shapes_at.len() as u64, out.stats.polygons, "{name}");
            with_shapes += usize::from(out.stats.polygons > 0);
            let (whole, at) = ((out.stats.segments, out.stats.polygons), out.shapes_at.clone());
            st.shown = Some(Walked {
                key,
                segments: Arc::new(out.segments),
                triangles: Arc::new(out.triangles),
                shapes_at: out.shapes_at,
                id: 1,
                stats: out.stats,
                ms: 0.0,
                big: None,
                ex: None,
            });
            for progress in [0.0f32, 0.31, 0.85, 1.0] {
                st.progress = progress;
                let (s, p) = st.on_screen().unwrap();
                if progress >= 1.0 {
                    assert_eq!((s, p), whole, "{name}");
                } else {
                    let seen = st.shown.as_ref().unwrap().segments.iter().filter(|s| s.t[0] < progress).count();
                    assert_eq!(s, seen as u64, "{name} at {progress}");
                    assert_eq!(p, at.iter().filter(|t| **t < progress).count() as u64, "{name} at {progress}");
                }
            }
        }
    }
    assert!(with_shapes > 0, "no system with filled shapes was looked at");
}

#[test]
fn part_of_the_curve_is_named_only_while_some_is_left_out() {
    assert_eq!(part_drawn(1.0), None);
    assert_eq!(part_drawn(0.85), Some(85));
    assert_eq!(part_drawn(0.29), Some(29));
    assert_eq!(part_drawn(0.999), Some(99), "not 100% while some is missing");
    assert_eq!(part_drawn(0.0), Some(0));
    // What is counted goes by the whole picture: shapes alone stay shapes with none drawn yet.
    assert!(drawn_text((0, 5), (0, 0)).contains("shape"));
    assert!(drawn_text((8, 0), (3, 0)).contains('3'));
}
