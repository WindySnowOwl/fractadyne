use super::*;
use fractadyne_core::masses::{Falloff, Mass, Masses};

const W: u32 = 640;
const H: u32 = 360;
const C: (f64, f64) = (-0.12, 0.6);

fn view() -> Viewport {
    Viewport::new(f64::from(W), f64::from(H))
}

fn plain(c: (f64, f64), n: usize) -> Vec<(f64, f64)> {
    fractadyne_core::orbit_points((0.0, 0.0), c, 0, n, FAR2)
}

fn bent(c: (f64, f64), n: usize) -> Vec<(f64, f64)> {
    Masses::new([Mass { x: -0.35, y: 0.25, ..Mass::NEW }], Falloff::Plane, 0.0).orbit_points((0.0, 0.0), c, 0, n, FAR2)
}

fn look(steps: f64) -> OrbitLook {
    OrbitLook { steps, ..OrbitLook::default() }
}

/// Each step's dot is where the viewport puts it, on a view moved, zoomed and turned, and the path's
/// pieces join them.
#[test]
fn the_marks_are_where_the_steps_land() {
    let mut vp = view();
    vp.zoom_at(400.0, 100.0, 3.0);
    vp.rotation = 0.7;
    let m = orbit_marks(&vp, C, &look(12.0), 1.0, plain, None);
    let want: Vec<(f64, f64)> = plain(C, 12).into_iter().map(|z| vp.pixel_of_f64(z)).collect();
    assert_eq!(m.strokes.len(), 12);
    for (i, s) in m.strokes.iter().enumerate() {
        assert_eq!((s.a, s.b), (want[i], want[i + 1]), "step {i}");
    }
    // A dot a step, and the start's and the tip's own on them.
    assert_eq!(m.dots.len(), 15);
    assert!(m.dots[..13].iter().zip(&want).all(|(d, w)| d.at == *w));
    assert_eq!((m.dots[13].at, m.dots[14].at), (want[0], want[12]));
}

/// A part of a step draws that much of the last piece, so an orbit whose steps glide draws itself on
/// without a jump: 5.25 steps are 5 whole ones and a quarter of the sixth.
#[test]
fn a_part_of_a_step_is_a_part_of_the_last_piece() {
    let vp = view();
    let at: Vec<(f64, f64)> = plain(C, 6).into_iter().map(|z| vp.pixel_of_f64(z)).collect();
    let m = orbit_marks(&vp, C, &look(5.25), 1.0, plain, None);
    assert_eq!(m.strokes.len(), 6);
    let (last, a, b) = (m.strokes[5], at[5], at[6]);
    assert_eq!(last.a, a);
    let quarter = (a.0 + (b.0 - a.0) * 0.25, a.1 + (b.1 - a.1) * 0.25);
    assert!((last.b.0 - quarter.0).hypot(last.b.1 - quarter.1) < 1.0e-9);
    // An orbit that got away before the last step is whole: its last piece is not cut.
    let out = (1.0, 1.0);
    let far: Vec<(f64, f64)> = plain(out, 50).into_iter().map(|z| vp.pixel_of_f64(z)).collect();
    let m = orbit_marks(&vp, out, &look(50.5), 1.0, plain, None);
    assert_eq!(m.strokes.last().unwrap().b, *far.last().unwrap());
}

/// The gray copy shows only where asked for and where masses bend the orbit, behind it, and it is the
/// orbit without them.
#[test]
fn the_unbent_orbit_shows_beside_a_bent_one() {
    let vp = view();
    let asked = OrbitLook { unbent: true, ..look(10.0) };
    let free: &dyn Fn((f64, f64), usize) -> Vec<(f64, f64)> = &plain;
    let both = orbit_marks(&vp, C, &asked, 1.0, bent, Some(free));
    assert_eq!(both.strokes.len(), 20);
    let on = |zs: Vec<(f64, f64)>| zs.into_iter().map(|z| vp.pixel_of_f64(z)).collect::<Vec<_>>();
    let (gray, own) = (on(plain(C, 10)), on(bent(C, 10)));
    assert!(both.strokes[..10].iter().enumerate().all(|(i, s)| s.b == gray[i + 1] && s.rgb == GRAY));
    assert!(both.strokes[10..].iter().enumerate().all(|(i, s)| s.b == own[i + 1] && s.rgb != GRAY));
    assert_ne!(gray[2], own[2], "the mass bends it");
    assert_eq!(orbit_marks(&vp, C, &asked, 1.0, plain, None).strokes.len(), 10, "no masses, nothing to compare");
    assert_eq!(orbit_marks(&vp, C, &look(10.0), 1.0, bent, Some(free)).strokes.len(), 10, "not asked for");
}

/// Several orbits: evenly spaced points from the first to the last, each its own color; a count without
/// a last point is the one orbit.
#[test]
fn several_orbits_are_evenly_spaced_and_colored() {
    let vp = view();
    let some = OrbitLook { count: 5, to: Some((0.1, 0.2)), dots: true, ..look(3.0) };
    let m = orbit_marks(&vp, (-0.1, 0.0), &some, 1.0, plain, None);
    assert!(m.strokes.is_empty(), "dots have no path");
    assert_eq!(m.dots.len(), 5 * 4);
    for (i, d) in m.dots.chunks(4).enumerate() {
        let want = vp.pixel_of_f64((-0.1 + 0.05 * i as f64, 0.05 * i as f64));
        assert!((d[1].at.0 - want.0).hypot(d[1].at.1 - want.1) < 1.0e-9, "orbit {i}: its first step is its point");
        assert!(d.iter().all(|x| x.rgb == d[0].rgb));
    }
    let colors: std::collections::HashSet<_> = m.dots.chunks(4).map(|d| d[0].rgb.map(f32::to_bits)).collect();
    assert_eq!(colors.len(), 5);
    assert_eq!(orbit_marks(&vp, C, &OrbitLook { count: 5, ..look(3.0) }, 1.0, plain, None).strokes.len(), 3);
}

/// The steps and the last point glide; what is counted or named steps at its keyframe.
#[test]
fn the_look_glides() {
    let a = OrbitLook { steps: 1.0, to: Some((0.0, 0.0)), count: 3, ..OrbitLook::default() };
    let b = OrbitLook { steps: 201.0, to: Some((1.0, -2.0)), count: 9, dots: true, unbent: true };
    assert_eq!(a.toward(&b, 0.25), OrbitLook { steps: 51.0, to: Some((0.25, -0.5)), ..a });
    assert!(!OrbitLook::default().is_set() && a.is_set());
}

fn stamped(m: &OrbitMarks) -> Vec<f32> {
    let mut px = vec![0.0; (W * H * 4) as usize];
    m.stamp(&mut px, W, H);
    px
}

fn line(a: (f64, f64), b: (f64, f64), width: f32) -> OrbitMarks {
    OrbitMarks { strokes: vec![Stroke { a, b, width, rgb: WHITE, alpha: 1.0 }], dots: Vec::new() }
}

/// A stamped line covers its own length and width, at any slope, whichever end it starts from: the
/// light it adds is its area (length times width and its two round ends).
#[test]
fn a_stamped_line_has_its_area() {
    let mid = (300.3, 180.7);
    for deg in [0.0f64, 17.0, 45.0, 60.0, 90.0, 133.0, 180.0, 271.0] {
        for width in [2.0f32, 5.0] {
            let (s, c) = deg.to_radians().sin_cos();
            let (a, b) = ((mid.0 - 70.0 * c, mid.1 - 70.0 * s), (mid.0 + 70.0 * c, mid.1 + 70.0 * s));
            let sum: f32 = stamped(&line(a, b, width)).chunks_exact(4).map(|p| p[0]).sum();
            let want = 140.0 * width + std::f32::consts::PI * width * width * 0.25;
            assert!((sum - want).abs() < want * 0.02, "{deg} degrees, width {width}: {sum} against {want}");
        }
    }
}

/// A line whose ends are far off the picture is the same inside it as one that ends just outside, and one
/// that misses the picture draws nothing. Ends millions of pixels off are what a deep view's orbit has.
#[test]
fn a_line_from_far_off_is_the_same_inside() {
    let at = |t: f64| (320.0 + 0.8 * t, 180.0 - 0.6 * t);
    let near = stamped(&line(at(-600.0), at(600.0), 3.0));
    let far = stamped(&line(at(-4.0e7), at(9.0e7), 3.0));
    let worst = near.iter().zip(&far).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 2.0e-3, "{worst}");
    assert!(near.iter().sum::<f32>() > 1000.0);
    for (a, b) in [((-50.0, -900.0), (900.0, -20.0)), ((f64::NAN, 0.0), (9.0, 9.0)), ((f64::INFINITY, 0.0), (9.0, 9.0))] {
        assert!(stamped(&line(a, b, 3.0)).iter().all(|&v| v == 0.0), "{a:?} to {b:?}");
    }
}

/// A dot is its disc, and one off the picture is nothing.
#[test]
fn a_stamped_dot_has_its_area() {
    let dot = |at| OrbitMarks { strokes: Vec::new(), dots: vec![Dot { at, r: 4.0, rgb: WHITE, alpha: 1.0 }] };
    let sum: f32 = stamped(&dot((100.4, 99.6))).chunks_exact(4).map(|p| p[0]).sum();
    assert!((sum - 50.27).abs() < 1.0, "{sum}");
    assert!(stamped(&dot((1.0e12, -3.0))).iter().all(|&v| v == 0.0));
}
