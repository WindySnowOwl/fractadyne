use super::*;
use fractadyne_core::masses::Falloff;

const W: u32 = 700;
const H: u32 = 1080;
const BASE: f32 = 0.25;

fn mass(x: f64, y: f64, pull: f64, swirl: f64) -> Mass {
    Mass {
        x,
        y,
        pull,
        swirl,
        soft: 0.05,
    }
}

fn view() -> Viewport {
    Viewport::new(f64::from(W), f64::from(H))
}

fn stamped(vp: &Viewport, list: &[Mass]) -> Vec<f32> {
    let mut px = vec![BASE; (W * H * 4) as usize];
    let masses = Masses::new(list.iter().copied(), Falloff::Plane, 0.0);
    stamp_mass_markers(&mut px, W, H, vp, &masses);
    px
}

fn red(px: &[f32], x: i64, y: i64) -> f32 {
    px[(y * i64::from(W) + x) as usize * 4]
}

/// The pixels a stamp changed: how many, and their middle, in the viewport's pixel coordinates.
fn changed(px: &[f32]) -> (usize, (f64, f64)) {
    let (mut n, mut lo, mut hi) = (0, (f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (i, p) in px.chunks_exact(4).enumerate() {
        if p[0] != BASE {
            let (x, y) = ((i as u32 % W) as f64, (i as u32 / W) as f64);
            n += 1;
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x + 1.0), hi.1.max(y + 1.0));
        }
    }
    (n, ((lo.0 + hi.0) * 0.5, (lo.1 + hi.1) * 0.5))
}

/// The marker's middle is where the viewport puts the mass, to a pixel, on a view moved, zoomed and
/// turned.
#[test]
fn a_marker_is_where_its_mass_is() {
    for turn in [0.0, 30.0, 200.0] {
        let mut vp = view();
        vp.rotation = turn;
        let at = vp.complex_at_pixel_f64(211.3, 640.8);
        let (n, mid) = changed(&stamped(&vp, &[mass(at.0, at.1, 0.05, 0.0)]));
        assert!(n > 200, "{n} pixels");
        assert!(
            (mid.0 - 211.3).abs() <= 1.0 && (mid.1 - 640.8).abs() <= 1.0,
            "turned {turn}: the marker is about {mid:?}"
        );
    }
}

/// A pull has a plus in its ring, a push a minus; between them and the ring the picture is only dimmed,
/// and past the marker it is untouched.
#[test]
fn a_pull_is_a_plus_and_a_push_a_minus() {
    let vp = view();
    let at = vp.complex_at_pixel_f64(350.5, 540.5);
    let k = tour_scale(H as f32);
    let (bar, ring) = ((3.0 * k) as i64, (MARKER_R * k).round() as i64);
    for (pull, upright) in [(0.05, true), (-0.05, false)] {
        let px = stamped(&vp, &[mass(at.0, at.1, pull, 0.0)]);
        let inside = BASE * (1.0 - DISC_DIM);
        assert_eq!(red(&px, 350 + bar, 540), 1.0, "the level bar");
        let up = red(&px, 350, 540 - bar);
        assert_eq!(up, if upright { 1.0 } else { inside }, "the upright bar");
        assert_eq!(red(&px, 350 + ring, 540), 1.0, "the ring");
        assert_eq!(red(&px, 350 + bar, 540 + bar), inside, "between them");
        assert_eq!(red(&px, 350 + 2 * ring, 540 + 2 * ring), BASE, "past it");
    }
}

/// Each arrow points the way the mass moves an orbit's point that is where the arrow is: toward it for a
/// pull, away for a push, round it for a swirl, and between for both.
#[test]
fn the_arrows_point_along_the_force() {
    for (pull, swirl) in [
        (0.05, 0.0),
        (-0.05, 0.0),
        (0.0, 0.05),
        (0.0, -0.05),
        (0.03, 0.04),
        (-0.002, 0.001),
    ] {
        let m = mass(0.0, 0.0, pull, swirl);
        let masses = Masses::new([m], Falloff::Plane, 0.0);
        let lines = force_arrows(&m, 2.0);
        assert_eq!(lines.len(), 8, "four shafts and four heads");
        for arrow in lines.chunks(2) {
            let (tail, tip) = (arrow[0][0], arrow[0][1]);
            assert!(((tip - tail).length() - 2.0 * arrow_len(&m)).abs() < 1.0e-3);
            assert_eq!(arrow[1][1], tip, "the head is at the tip");
            let at = (tail + tip) * 0.5;
            // The plane's y goes up, the screen's down.
            let f = masses.force(f64::from(at.x) * 0.01, f64::from(-at.y) * 0.01);
            let f = egui::vec2(f.0 as f32, -f.1 as f32).normalized();
            let along = (tip - tail).normalized();
            assert!(
                along.dot(f) > 0.9999,
                "pull {pull} swirl {swirl}: {along:?} for {f:?}"
            );
            let ahead = tip - (arrow[1][0] + arrow[1][2]) * 0.5;
            assert!(ahead.normalized().dot(f) > 0.9999, "the head points ahead");
        }
    }
}

/// The arrows are longer the stronger the mass: twice as long at four times the strength, the longest at
/// the slider's end, and none at 0. The weakest pull the showcase uses still has some to see.
#[test]
fn the_arrows_grow_with_the_strength() {
    let len = |pull: f64, swirl: f64| arrow_len(&mass(0.0, 0.0, pull, swirl));
    assert!((len(0.05, 0.0) / len(0.0125, 0.0) - 2.0).abs() < 1.0e-5);
    assert_eq!(len(-0.05, 0.0), len(0.05, 0.0));
    assert_eq!(len(0.0, 0.05), len(0.05, 0.0));
    assert!((len(0.03, 0.04) - len(0.05, 0.0)).abs() < 1.0e-5);
    assert_eq!(len(PULL_MAX, 0.0), ARROW_LEN);
    assert_eq!(len(7.0, 0.0), ARROW_LEN);
    assert!(len(0.002, 0.0) > 5.0);
    assert!(force_arrows(&mass(0.0, 0.0, 0.0, 0.0), 1.0).is_empty());
}

/// In a rendered frame an arrow's line is white from its tail to its tip, its edge dimmed, and the
/// picture past it and beside it untouched.
#[test]
fn a_frame_has_the_arrows() {
    let vp = view();
    let at = vp.complex_at_pixel_f64(350.5, 540.5);
    let k = tour_scale(H as f32);
    for pull in [0.05, -0.05, 0.012] {
        let m = mass(at.0, at.1, pull, 0.0);
        let px = stamped(&vp, &[m]);
        let (from, to) = (ARROW_FROM * k, (ARROW_FROM + arrow_len(&m)) * k);
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let along = |d: f32, side: i64| {
                let d = d.round() as i64;
                red(&px, 350 + dx * d + dy * side, 540 + dy * d + dx * side)
            };
            for f in [0.05, 0.5, 0.95] {
                let d = from + (to - from) * f;
                assert_eq!(along(d, 0), 1.0, "{pull}: on the arrow, {f} along");
            }
            let middle = (from + to) * 0.5;
            let edge = ((MARKER_LINE * 0.5 + ARROW_EDGE * 0.5) * k).round() as i64;
            let want = BASE * (1.0 - DISC_DIM);
            // The head's lines cross the middle of a short arrow.
            if arrow_len(&m) > 3.0 * ARROW_HEAD {
                assert!((along(middle, edge) - want).abs() < 1.0e-6, "its dark edge");
            }
            assert_eq!(along(middle, (12.0 * k) as i64), BASE, "beside it");
            assert_eq!(along(marker_reach(&m) * k + 2.0, 0), BASE, "past it");
        }
    }
}

/// A swirl's arc turns the way the swirl moves the orbits, its arrowhead with it. (In 0.4.0-beta.2 it
/// turned the other way: the mirrored ends below were all that was checked.)
#[test]
fn a_swirls_arc_turns_with_its_force() {
    for swirl in [0.05, -0.05] {
        let m = mass(0.0, 0.0, 0.0, swirl);
        let lines = marker_lines(&m, 1.0);
        let arc = &lines[2];
        let (last, end) = (arc[arc.len() - 2], arc[arc.len() - 1]);
        let f = Masses::new([m], Falloff::Plane, 0.0)
            .force(f64::from(end.x) * 0.01, f64::from(-end.y) * 0.01);
        let f = egui::vec2(f.0 as f32, -f.1 as f32).normalized();
        assert!((end - last).normalized().dot(f) > 0.95, "swirl {swirl}");
        let back = (lines[0][1] + lines[1][1]) * 0.5;
        assert!((end - back).normalized().dot(f) > 0.95, "its arrowhead");
    }
}

/// A swirl's arc turns the other way for the other sign: its arrowhead's end is mirrored up and down.
#[test]
fn a_swirl_turns_its_own_way() {
    let end = |swirl: f64| {
        let lines = marker_lines(&mass(0.0, 0.0, 0.0, swirl), 1.0);
        assert_eq!(lines.len(), 3, "the arc and its arrowhead, no sign");
        lines[0][0]
    };
    let (a, b) = (end(0.05), end(-0.05));
    assert!((a.length() - (MARKER_R + 4.0)).abs() < 1.0e-3);
    assert!((a.x - b.x).abs() < 1.0e-3 && (a.y + b.y).abs() < 1.0e-3);
    assert!(a.y.abs() > 1.0, "the two ends are apart: {a:?} {b:?}");
}

/// A mass that does nothing has no marker, a weak one a faint one, and from full strength on they are
/// alike: a pull gliding up from 0 fades its marker in.
#[test]
fn a_marker_fades_in_with_its_mass() {
    let vp = view();
    let at = vp.complex_at_pixel_f64(350.5, 540.5);
    let middle =
        |pull: f64, swirl: f64| red(&stamped(&vp, &[mass(at.0, at.1, pull, swirl)]), 350, 540);
    let idle = stamped(&vp, &[mass(at.0, at.1, 0.0, 0.0)]);
    assert!(idle.iter().all(|&v| v == BASE), "nothing drawn");
    let (weak, full) = (middle(TOUR_FULL_AT * 0.5, 0.0), middle(TOUR_FULL_AT, 0.0));
    assert!(BASE < weak && weak < full, "{weak} {full}");
    assert_eq!(full, 1.0);
    assert_eq!(middle(0.2, 0.0), full);
    // A swirl alone counts: its ring shows, with no sign in the middle.
    assert_eq!(middle(0.0, 0.05), BASE * (1.0 - DISC_DIM));
}

/// Masses off the frame draw nothing, and a marker fades out before it touches the edge, so a mass that
/// rests there leaves no piece of a ring behind; two rings' radii in, it is whole.
#[test]
fn a_marker_fades_out_at_the_frames_edge() {
    let vp = view();
    let place = |x: f64, y: f64| {
        let at = vp.complex_at_pixel_f64(x, y);
        mass(at.0, at.1, 0.05, 0.05)
    };
    let far = [
        place(-900.0, 540.0),
        place(350.0, 1.0e9),
        place(1.0e9, -1.0e9),
    ];
    assert_eq!(changed(&stamped(&vp, &far)).0, 0);
    let r = f64::from(MARKER_R * tour_scale(H as f32));
    let (w, h) = (f64::from(W), f64::from(H));
    for d in [-2.0 * r, 0.0, 0.5 * r, 0.99 * r] {
        for at in [(d, 500.5), (w - d, 500.5), (300.5, d), (300.5, h - d)] {
            let n = changed(&stamped(&vp, &[place(at.0, at.1)])).0;
            assert_eq!(n, 0, "{d} px in, at {at:?}");
        }
    }
    let middle = |x: f64| red(&stamped(&vp, &[place(x + 0.5, 540.5)]), x as i64, 540);
    let (half, whole) = (middle((1.5 * r).round()), middle((2.0 * r).round()));
    assert!(BASE < half && half < 1.0, "part way: {half}");
    assert_eq!(whole, 1.0);
}

/// The zoom, the cells before they are bent and how much the lines between them show.
fn grid_at(log2_mag: f64, finer: bool) -> (f64, Vec<(f64, f32)>) {
    let mut vp = view();
    vp.units_per_pixel =
        fractadyne_core::FloatExp::from_f64(vp.units_per_pixel.to_f64() * (-log2_mag).exp2());
    let upp = vp.units_per_pixel.to_f64();
    let lines = grid_lines(&vp, &Masses::default(), 3.0, 100.0, 6.0, finer);
    // The upright lines, by where they cross the plane's x axis.
    let upright = lines
        .iter()
        .filter(|l| l.points[0].0 == l.points[1].0)
        .map(|l| (vp.complex_at_pixel_f64(l.points[0].0, 0.0).0, l.alpha))
        .collect();
    (upp, upright)
}

/// With nothing to bend them the lines are straight, a power of two apart in the plane, the widest one at
/// most 100 pixels: between 50 and 100 at every zoom.
#[test]
fn the_grids_cell_is_a_power_of_two() {
    for step in 0..40 {
        let (upp, xs) = grid_at(f64::from(step) * 0.173, false);
        let cell = xs[1].0 - xs[0].0;
        let near = cell.log2().round().exp2();
        assert!((cell / near - 1.0).abs() < 1.0e-6, "a cell of {cell}");
        assert!(
            (50.0..=100.001).contains(&(cell / upp)),
            "{} px",
            cell / upp
        );
        assert!(xs.iter().all(|x| x.1 == 1.0));
    }
}

/// A tour's camera moving in sees no jump: just before the cell halves the lines between are in full, and
/// just after it they are the cell's own, at the same places.
#[test]
fn the_finer_lines_fade_in() {
    let base = view().units_per_pixel.to_f64() * 100.0;
    // The zoom at which 100 pixels are exactly a power of two, after the first few.
    let turn = base.log2() - base.log2().floor() + 3.0;
    let (cell, middle) = (base * (-turn).exp2(), view().center_f64().0);
    let shown = |log2_mag: f64| -> Vec<f64> {
        let xs = grid_at(log2_mag, true).1;
        let near = |x: f64| (x - middle).abs() < 3.3 * cell;
        let xs = xs.into_iter().filter(|x| x.1 > 0.97 && near(x.0));
        xs.map(|x| x.0).collect()
    };
    let (before, after) = (shown(turn - 0.01), shown(turn + 0.01));
    assert!(
        before.len() > 4 && before.len() == after.len(),
        "{before:?} {after:?}"
    );
    assert!(before
        .iter()
        .zip(&after)
        .all(|(a, b)| (a - b).abs() < 1.0e-9));
    // Half way to the next one they are still out, and then come in steadily.
    let least = |f: f64| {
        let xs = grid_at(turn + f, true).1;
        xs.iter().fold(1.0f32, |a, x| a.min(x.1))
    };
    assert_eq!(least(0.3), 1.0, "only the cell's own lines");
    assert!(least(0.6) < 0.3 && least(0.75) > 0.4 && least(0.9) > 0.7);
}

/// However hard the masses pull, the grid reaches the picture's edges: no point of the edge is further from
/// a line than a cell and a half.
#[test]
fn the_grid_reaches_the_edges() {
    let vp = view();
    for falloff in [Falloff::Plane, Falloff::Space] {
        let list = [mass(0.1, 0.2, 0.2, 0.0), mass(-0.6, -0.4, 0.2, 0.1)];
        let masses = Masses::new(list, falloff, 0.0);
        let lines = grid_lines(&vp, &masses, 10.0, 100.0, 6.0, false);
        let (w, h) = (f64::from(W), f64::from(H));
        for i in 0..=20 {
            let f = f64::from(i) / 20.0;
            for (x, y) in [(f * w, 0.0), (f * w, h), (0.0, f * h), (w, f * h)] {
                let near = lines
                    .iter()
                    .flat_map(|l| &l.points)
                    .map(|p| (p.0 - x).hypot(p.1 - y))
                    .fold(f64::MAX, f64::min);
                assert!(
                    near < 150.0,
                    "{falloff:?}: {near:.0} px from ({x:.0}, {y:.0})"
                );
            }
        }
    }
}

/// The stamp lights a line and leaves the cell's middle alone; a grid on its way in is fainter, at strength
/// 0 there is none, and without masses there is none. Crossings are no brighter than the lines.
#[test]
fn the_stamp_lights_the_lines() {
    let vp = view();
    // A mass far off: the lines stay all but straight.
    let masses = Masses::new([mass(40.0, 40.0, 0.01, 0.0)], Falloff::Space, 0.0);
    let lit = |strength: f64, masses: &Masses| {
        let mut px = vec![BASE; (W * H * 4) as usize];
        stamp_mass_grid(&mut px, W, H, &vp, masses, strength);
        px
    };
    let most = |px: &[f32]| px.iter().fold(0.0f32, |a, &v| a.max(v));
    let (full, part) = (lit(3.0, &masses), lit(0.5, &masses));
    let want = BASE + (1.0 - BASE) * TOUR_GRID_WHITE;
    assert!(
        (most(&full) - want).abs() < 1.0e-4,
        "{} for {want}",
        most(&full)
    );
    assert!(BASE < most(&part) && most(&part) < most(&full));
    let plain = full.chunks_exact(4).filter(|p| p[0] == BASE).count();
    let all = (W * H) as usize;
    assert!(
        plain > all * 8 / 10 && plain < all,
        "{plain} of {all} left alone"
    );
    assert!(lit(0.0, &masses).iter().all(|&v| v == BASE));
    assert!(lit(3.0, &Masses::default()).iter().all(|&v| v == BASE));
}

/// A trail of the first mass along the plane's real axis from -1.5 (its tail) to 0.5 (the mass), as
/// `mass_trail` gives one: oldest first.
fn straight_trail() -> Vec<[(f64, f64); fractadyne_core::masses::MASSES_MAX]> {
    (0..=200)
        .map(|i| {
            let mut p = [(0.0, 0.0); fractadyne_core::masses::MASSES_MAX];
            p[0] = (-1.5 + 2.0 * f64::from(i) / 200.0, 0.0);
            p
        })
        .collect()
}

fn trail_stamped(look: &TrailLook, pal: Option<&TrailPalette>) -> Vec<f32> {
    let mut px = vec![BASE; (W * H * 4) as usize];
    stamp_mass_trails(&mut px, W, H, &view(), &straight_trail(), 1, look, pal);
    px
}

/// How many pixels of column `x` a stamp changed, and the most it changed one by.
fn column(px: &[f32], x: i64) -> (usize, f32) {
    (0..i64::from(H)).fold((0, 0.0f32), |(n, most), y| {
        let d = (red(px, x, y) - BASE).abs();
        (n + usize::from(d > 0.0), most.max(d))
    })
}

/// The pixel column of a point on the real axis.
fn column_of(re: f64) -> i64 {
    view().pixel_of_f64((re, 0.0)).0.floor() as i64
}

/// A white trail lies along its path and nowhere else, the window's white over the picture, as wide as
/// its width at the markers' scale (two pixels a point at 1080 lines); only the masses counted are drawn.
#[test]
fn a_trail_lies_along_its_path() {
    let look = TrailLook {
        width: 4.0,
        ..TrailLook::default()
    };
    let px = trail_stamped(&look, None);
    let (n, most) = column(&px, column_of(-0.5));
    let want = (1.0 - BASE) * crate::mass_motion::TRAIL_WHITE_ALPHA;
    assert!((most - want).abs() < 1.0e-4, "{most} for {want}");
    assert!(
        (7..=10).contains(&n),
        "4 points at the markers' scale is 8 pixels: {n}"
    );
    assert_eq!(column(&px, column_of(-1.65)).0, 0, "nothing past the tail");
    assert_eq!(column(&px, column_of(0.65)).0, 0, "nothing past the mass");
    let mut none = vec![BASE; (W * H * 4) as usize];
    stamp_mass_trails(&mut none, W, H, &view(), &straight_trail(), 0, &look, None);
    assert!(
        none.iter().all(|&v| v == BASE),
        "no masses counted, no trail"
    );
}

/// A comet is its full width at the mass and thins toward the tail; a fade leaves the tail fainter than
/// the mass, and with none the trail is as bright all along.
#[test]
fn a_comet_thins_and_a_fade_fades_toward_the_tail() {
    let comet = TrailLook {
        width: 8.0,
        comet: true,
        ..TrailLook::default()
    };
    let px = trail_stamped(&comet, None);
    let (near, far) = (
        column(&px, column_of(0.4)).0,
        column(&px, column_of(-1.3)).0,
    );
    assert!(
        near >= 14 && far < near / 2,
        "at the mass {near} pixels, near the tail {far}"
    );
    let faded = trail_stamped(
        &TrailLook {
            fade: 1.0,
            ..TrailLook::default()
        },
        None,
    );
    let (head, tail) = (
        column(&faded, column_of(0.4)).1,
        column(&faded, column_of(-1.3)).1,
    );
    assert!(
        tail < head * 0.25,
        "faded to {tail} near the tail from {head}"
    );
    let even = trail_stamped(&TrailLook::default(), None);
    let (head, tail) = (
        column(&even, column_of(0.4)).1,
        column(&even, column_of(-1.3)).1,
    );
    assert!((head - tail).abs() < 1.0e-4, "unfaded: {head} and {tail}");
}

/// A palette runs along the trail from its start at the tail to its brightest color at the mass, in full:
/// here dark red at the tail and white at the mass, where the palette is brightest (0.6 of the way),
/// not the dark color it ends on.
#[test]
fn a_palette_runs_from_the_tail_to_its_brightest_at_the_mass() {
    let stops = [
        (0.0, [0.3, 0.0, 0.0]),
        (0.6, [1.0, 1.0, 1.0]),
        (1.0, [0.0, 0.0, 0.0]),
    ];
    let pal = TrailPalette::new(
        fractadyne_color::segment::Gradient::from_stops("t", &stops)
            .bake(fractadyne_color::segment::LUT_SIZE),
    );
    assert!(
        (pal.head - 0.6).abs() < 0.01,
        "the brightest at {}",
        pal.head
    );
    let look = TrailLook {
        colors: crate::mass_motion::TrailColors::Picture,
        width: 4.0,
        ..TrailLook::default()
    };
    let px = trail_stamped(&look, Some(&pal));
    let y = view().pixel_of_f64((0.0, 0.0)).1.floor() as i64;
    let at = |re: f64| {
        let i = (y * i64::from(W) + column_of(re)) as usize * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let (tail, head) = (at(-1.45), at(0.45));
    assert!(
        tail[0] < 0.45 && tail[1] < 0.1 && tail[2] < 0.1,
        "dark red at the tail: {tail:?}"
    );
    assert!(head.iter().all(|&c| c > 0.9), "white at the mass: {head:?}");
}
