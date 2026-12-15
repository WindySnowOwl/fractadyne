use super::*;

const KINDS_ALL: [Kind; 4] = [Kind::Line, Kind::Arc, Kind::Parabola, Kind::Lens];

/// Its curve, as points along it in the plane (its two points for a line or lens).
fn curve(e: &Element) -> Vec<Pt> {
    let n = if matches!(kind_of(e), Kind::Line | Kind::Lens) {
        1
    } else {
        CURVE_STEPS
    };
    (0..=n)
        .map(|k| curve_at(e, -1.0 + 2.0 * k as f64 / n as f64))
        .collect()
}

fn near(a: Pt, b: Pt, tol: f64) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= tol
}

fn drag(e: Element, grip: Grip) -> ElementDrag {
    ElementDrag {
        index: 0,
        julia_pane: false,
        grip,
        from: e,
        pressed: (0.0, 0.0),
        shown: None,
    }
}

/// A new element of each kind is one the arithmetic keeps as it is, acting from both sides at full
/// strength; another of the same kind sits elsewhere.
#[test]
fn a_new_element_is_held_as_placed_and_the_next_of_its_kind_sits_apart() {
    for k in KINDS_ALL {
        let e = new_element(k, &[]);
        assert_eq!(e.held(), Some(e), "{k:?}");
        assert_eq!((kind_of(&e), e.strength, e.side), (k, 1.0, Side::Both));
        let f = new_element(k, &[e]);
        assert_ne!(
            points(&f),
            points(&e),
            "{k:?}: a second one on top of the first"
        );
    }
    assert_eq!((letter(0), letter(3)), ("A".to_string(), "D".to_string()));
}

/// A curve is drawn from one end to the other: an arc through both its ends and its middle on its
/// circle, a parabola on y² = 4 f x from −half to +half across its axis.
#[test]
fn the_curve_runs_between_the_elements_own_points() {
    let arc = new_element(Kind::Arc, &[]);
    let (a, b) = points(&arc);
    let c = curve(&arc);
    let ends = (c[0], c[c.len() - 1]);
    assert!(
        (near(ends.0, a, 1e-9) && near(ends.1, b, 1e-9))
            || (near(ends.0, b, 1e-9) && near(ends.1, a, 1e-9)),
        "{ends:?} against {a:?} {b:?}"
    );
    let g = arc.geom();
    for p in &c {
        assert!(((p.0 - g.a.0).hypot(p.1 - g.a.1) - g.len).abs() < 1e-12);
    }
    assert!(
        near(c[c.len() / 2], shape_point(&arc).unwrap(), 1e-12),
        "the middle handle on the arc"
    );
    let para = new_element(Kind::Parabola, &[]);
    let g = para.geom();
    let n = (-g.u.1, g.u.0);
    let c = curve(&para);
    for p in &c {
        let (dx, dy) = (p.0 - g.a.0, p.1 - g.a.1);
        let (x, y) = (dx * g.u.0 + dy * g.u.1, dx * n.0 + dy * n.1);
        assert!(
            (y * y - 4.0 * g.len * x).abs() < 1e-12,
            "{p:?} off the parabola"
        );
    }
    let half = |p: &Pt| ((p.0 - g.a.0) * n.0 + (p.1 - g.a.1) * n.1).abs();
    assert!(
        (half(&c[0]) - g.extra).abs() < 1e-12 && (half(&c[c.len() - 1]) - g.extra).abs() < 1e-12
    );
    let line = new_element(Kind::Line, &[]);
    assert_eq!(curve(&line), {
        let (a, b) = points(&line);
        vec![a, b]
    });
}

/// The third handle reads back what it shows: reshaping an element by its own handle's place leaves
/// it as it was (an arc's bulge, a lens's focal length, a parabola's half-width).
#[test]
fn the_shape_handle_reads_back_its_own_place() {
    for k in [Kind::Arc, Kind::Lens, Kind::Parabola] {
        let mut e = new_element(k, &[]);
        if k == Kind::Lens {
            e = with_extra(&e, -0.35);
        }
        let back = reshaped(&e, shape_point(&e).unwrap());
        assert!(
            (extra(&back).unwrap() - extra(&e).unwrap()).abs() < 1e-12,
            "{k:?}: {:?} against {:?}",
            extra(&back),
            extra(&e)
        );
    }
    assert!(shape_point(&new_element(Kind::Line, &[])).is_none());
}

/// A drag by the body moves both points by the pointer's way, by an end that end alone, by the third
/// handle the shape: a lens's handle carried behind it spreads instead of focusing, an arc's carried
/// across its chord bends it the other way. A drag that would put the two points together is refused.
#[test]
fn a_drag_moves_stretches_and_reshapes() {
    let line = new_element(Kind::Line, &[]);
    let (a, b) = points(&line);
    let moved = dragged(&drag(line, Grip::Body), (0.1, -0.2)).unwrap();
    let (a2, b2) = points(&moved);
    assert!(near(a2, (a.0 + 0.1, a.1 - 0.2), 1e-15) && near(b2, (b.0 + 0.1, b.1 - 0.2), 1e-15));
    let stretched = dragged(&drag(line, Grip::A), (0.1, -0.2)).unwrap();
    assert!(near(points(&stretched).1, b, 0.0), "the other end stays");
    assert!(
        dragged(&drag(line, Grip::A), (b.0 - a.0, b.1 - a.1)).is_none(),
        "both ends at one place"
    );
    let lens = new_element(Kind::Lens, &[]);
    let f = shape_point(&lens).unwrap();
    let g = lens.geom();
    // The way from the handle back through the middle and as far again behind.
    let behind = (2.0 * (g.mid.0 - f.0), 2.0 * (g.mid.1 - f.1));
    let spread = dragged(&drag(lens, Grip::Shape), behind).unwrap();
    assert!(extra(&spread).unwrap() < 0.0, "{spread:?}");
    let arc = new_element(Kind::Arc, &[]);
    let (a, b) = points(&arc);
    let m = shape_point(&arc).unwrap();
    let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let across = (2.0 * (mid.0 - m.0), 2.0 * (mid.1 - m.1));
    let flipped = dragged(&drag(arc, Grip::Shape), across).unwrap();
    assert!(
        extra(&flipped).unwrap() * extra(&arc).unwrap() < 0.0,
        "{flipped:?}"
    );
    let para = new_element(Kind::Parabola, &[]);
    let wider = dragged(&drag(para, Grip::Shape), (0.0, 0.3)).unwrap();
    assert!(extra(&wider).unwrap() > extra(&para).unwrap(), "{wider:?}");
}

/// The hatching marks the side a one-way element lets through: away from its front for one that acts
/// from the front, toward it for one that acts from the back.
#[test]
fn the_hatching_is_on_the_side_that_lets_orbits_through() {
    let pts = [egui::pos2(0.0, 50.0), egui::pos2(100.0, 50.0)];
    let front = egui::pos2(50.0, 0.0);
    let away = hatching(&pts, front, false, 1.0);
    let toward = hatching(&pts, front, true, 1.0);
    assert!(away.len() >= 10 && away.len() == toward.len());
    assert!(
        away.iter().all(|[p, q]| q.y > p.y),
        "below the line, away from the front"
    );
    assert!(
        toward.iter().all(|[p, q]| q.y < p.y),
        "above it, toward the front"
    );
}

/// Each element's front faces where the core's `Side` says: a line's left of the way from its first
/// point to its second, an arc's center, a parabola's focus.
#[test]
fn the_front_is_where_the_core_says() {
    let line = new_element(Kind::Line, &[]);
    let ((ax, ay), (bx, by)) = points(&line);
    let f = front_point(&line);
    let cross = (bx - ax) * (f.1 - ay) - (by - ay) * (f.0 - ax);
    assert!(cross > 0.0, "to the left");
    let arc = new_element(Kind::Arc, &[]);
    assert_eq!(front_point(&arc), arc.geom().a);
    let para = new_element(Kind::Parabola, &[]);
    assert!(
        near(front_point(&para), points(&para).1, 1e-12),
        "the focus"
    );
}

/// The segment's part inside a box, and none for one that misses it.
#[test]
fn a_segment_is_clipped_to_the_box() {
    let bx = (0.0, 0.0, 100.0, 50.0);
    let (p, q) = clip((-50.0, 25.0), (150.0, 25.0), bx).unwrap();
    assert!(near(p, (0.0, 25.0), 1e-12) && near(q, (100.0, 25.0), 1e-12));
    assert_eq!(
        clip((10.0, 10.0), (20.0, 20.0), bx),
        Some(((10.0, 10.0), (20.0, 20.0)))
    );
    assert_eq!(clip((-10.0, -10.0), (-1.0, 60.0), bx), None);
    assert_eq!(clip((0.0, 60.0), (100.0, 70.0), bx), None);
}

/// At depth an element reaches far past the pane (its ends 1e11 points off at 1e12 points a unit):
/// drawn only where the pane is, in short exact pieces, a curve's on the curve, and its hatching
/// bounded by the pane.
#[test]
fn at_depth_only_the_pane_is_followed() {
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
    let scale = 1e12;
    for k in [Kind::Line, Kind::Arc, Kind::Parabola] {
        let e = new_element(k, &[]);
        // The pane's middle on the curve's middle.
        let c = curve_at(&e, 0.13);
        let at = |p: Pt| (400.0 + (p.0 - c.0) * scale, 300.0 - (p.1 - c.1) * scale);
        let pieces = screen_curve(&e, rect, at);
        assert!(!pieces.is_empty(), "{k:?}: nothing on the pane");
        let r = rect.expand(SCREEN_MARGIN + 0.01);
        let mut total = 0.0;
        for piece in &pieces {
            for s in piece.windows(2) {
                assert!(
                    r.contains(s[0]) && r.contains(s[1]),
                    "{k:?}: {s:?} off the pane"
                );
                assert!(s[0].distance(s[1]) <= (REFINE + 1e-3) as f32 || k == Kind::Line);
                total += s[0].distance(s[1]);
            }
        }
        // Across the pane at least its shorter side, at most twice round it.
        assert!(
            total > 600.0 && total < 3000.0,
            "{k:?}: {total} points drawn"
        );
        if k != Kind::Line {
            let g = e.geom();
            for p in pieces.iter().flatten() {
                let q = (
                    c.0 + (f64::from(p.x) - 400.0) / scale,
                    c.1 - (f64::from(p.y) - 300.0) / scale,
                );
                let off = if k == Kind::Arc {
                    ((q.0 - g.a.0).hypot(q.1 - g.a.1) - g.len).abs()
                } else {
                    let n = (-g.u.1, g.u.0);
                    let (dx, dy) = (q.0 - g.a.0, q.1 - g.a.1);
                    let (x, y) = (dx * g.u.0 + dy * g.u.1, dx * n.0 + dy * n.1);
                    (y * y - 4.0 * g.len * x).abs()
                };
                // A pixel is 1e-12 here: on the curve to a fraction of one (f32 rounding of the point).
                assert!(off < 2e-12, "{k:?}: {p:?} {off:e} off the curve");
            }
        }
        let ticks: usize = pieces
            .iter()
            .map(|p| hatching(p, egui::pos2(400.0, -1000.0), false, 1.0).len())
            .sum();
        assert!(ticks < 500, "{k:?}: {ticks} hatching ticks");
    }
}
