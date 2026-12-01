use super::*;
use crate::custom_formula::CustomFormula;

fn tilted(axis: Axis, slope: (f64, f64), anchor: [&str; 2], start: (f64, f64)) -> Slice {
    Slice { axis, slope, anchor: anchor.map(|s| anchor_number(s).unwrap()), start }
}

/// Two anchors that are one `f64`, and 1e-30 apart.
const NEAR: [&str; 2] = ["-0.75", "0.100000000000000000000000000001"];
const NEARER: [&str; 2] = ["-0.75", "0.1"];

#[test]
fn a_line_reads_back_as_the_same_slice() {
    for s in [
        tilted(Axis::Param(0), (0.5, 0.0), ["0", "0"], (0.0, 0.0)),
        tilted(Axis::Param(4), (-0.35, 1e-17), NEAR, (0.0, 0.0)),
        tilted(Axis::Start, (0.1, -0.2), ["-1.5", "1e-40"], (0.3, 0.0)),
    ] {
        let line = s.line();
        assert!(line.is_ascii() && !line.contains('\n'), "{line}");
        let back = Slice::parse(&line).unwrap();
        assert_eq!(back, s, "{line}");
        // Saved and loaded again and again: the same line, no longer, and the same plane.
        let mut again = back;
        for _ in 0..5 {
            again = Slice::parse(&again.line()).unwrap();
        }
        assert_eq!(again.line(), line);
        let params = [(0.25, 0.0); 5];
        assert_eq!(again.offset(&params, 512), s.offset(&params, 512));
    }
    // A view's center, printed with all of its digits, is kept the same way.
    let center = fractadyne_core::parse_bf_prec("-0.7436438870371587", 256).unwrap();
    let text = fractadyne_core::to_decimal_string(&center);
    let s = tilted(Axis::Start, (0.5, 0.0), [&text, "0"], (0.0, 0.0));
    assert_eq!(Slice::parse(&s.line()).unwrap().anchor[0], text);
    // As written by hand, with spaces.
    let s = Slice::parse(" start ; 0.5, 0 ; -0.75 , 0.1 ; 0.25,0 ").unwrap();
    assert_eq!((s.axis, s.slope, s.start), (Axis::Start, (0.5, 0.0), (0.25, 0.0)));
}

#[test]
fn a_line_that_is_not_a_slice_is_refused() {
    for line in [
        "", "p1", "p0;1,0;0,0", "p6;1,0;0,0", "q1;1,0;0,0", "p1;1,0", "p1;1,0;0,0;0,0", "start;1,0;0,0", "p1;1;0,0", "p1;nan,0;0,0",
        "p1;inf,0;0,0", "p1;1,0;0", "p1;1,0;inf,0", "p1;1,0;1/3,0", "p1;1,0;1 2,0", "p1;1,0;1e400,0", "start;1,0;0,0;x,0", "p1;1,0;0,0;",
    ] {
        assert!(Slice::parse(line).is_err(), "{line:?} was read as {:?}", Slice::parse(line));
    }
    // A long one is cut in the message, on a character boundary.
    let err = Slice::parse(&"é".repeat(500)).unwrap_err();
    assert!(err.chars().count() < 120 && err.contains('…'), "{err}");
}

#[test]
fn the_rows_are_the_parameters_the_slope_and_the_offset() {
    let params = [(0.4, -0.1), (2.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
    let s = tilted(Axis::Param(0), (0.5, 0.25), ["-0.75", "0.5"], (9.0, 9.0));
    let rows = s.rows(&params, false);
    assert_eq!(rows.len(), slice::ROWS);
    assert_eq!(rows[..MAX_PARAMS], params);
    assert_eq!(rows[slice::SLOPE as usize], (0.5, 0.25));
    // 0.4 - 0.1i - (0.5 + 0.25i)(-0.75 + 0.5i), and (-0.75 + 0.5i) times the slope is -0.5 + 0.0625i.
    let (re, im) = rows[slice::OFFSET as usize];
    assert!((re - 0.9).abs() < 1e-15 && (im + 0.1625).abs() < 1e-15, "{re} {im}");
    assert_eq!(s.rows(&params, true)[MAX_PARAMS..], [(0.0, 0.0); 2], "flat");
    // At the anchor it is the parameter's own value, and it moves with the slope from there.
    let at = s.at(&params, (-0.75, 0.5));
    assert!((at.0 - 0.4).abs() < 1e-15 && (at.1 + 0.1).abs() < 1e-15, "{at:?}");
    let at = s.at(&params, (0.25, 0.5));
    assert!((at.0 - 0.9).abs() < 1e-15 && (at.1 - 0.15).abs() < 1e-15, "{at:?}");
}

/// ⛔The trap this guards: at depth two anchors that are the same `f64` are two planes. Their rows on
/// the GPU are the same, so anything that keeps a picture or a reference must be told them apart by
/// the key alone.
#[test]
fn an_anchor_past_f64_is_another_picture() {
    let f = CustomFormula::compile("z^2 + p1*z + c", &[(0.25, 0.0)]).unwrap();
    let along = |anchor| f.with_slice(Some(tilted(Axis::Param(0), (0.5, 0.0), anchor, (0.0, 0.0)))).unwrap();
    let (a, b) = (along(NEAR), along(NEARER));
    assert_eq!(a.shader.params, b.shader.params, "the control: the GPU's rows are the same");
    assert_eq!(a.shader.key, b.shader.key, "the same module");
    assert_ne!(a.shader.picture, b.shader.picture);
    assert_eq!(along(NEAR).shader.picture, a.shader.picture, "the same slice is the same picture");
    let apart = |x: &[BigFloat; 2], y: &[BigFloat; 2]| fractadyne_core::to_f64(&fractadyne_core::bf_sub(&x[1], &y[1], 256));
    let off = apart(&a.offset(false, 256).unwrap(), &b.offset(false, 256).unwrap());
    assert!((off + 0.5e-30).abs() < 1e-45, "the bignum offsets differ by half of 1e-30: {off:e}");
    // "0.1" is a tenth to every bit asked for, not the 64 bits a short number reads as.
    let want = fractadyne_core::parse_bf_prec("-0.05", 320).unwrap();
    let off = |got: &BigFloat| fractadyne_core::log2_abs(&fractadyne_core::bf_sub(got, &want, 320));
    let got = along(NEARER).offset(false, 320).unwrap();
    assert!(off(&got[1]) < -315.0, "2^{} from -1/20", off(&got[1]));
    let short = fractadyne_core::parse_bf("-0.05").unwrap();
    assert!(off(&short) > -80.0, "the control: read as a short number it is 2^{} off", off(&short));
    // New values keep it: `with_params` and `with_slice` both make the key again.
    let moved = a.with_params(&[(0.5, 0.0)]).unwrap();
    assert_eq!(moved.slice, a.slice);
    assert!(moved.shader.picture != a.shader.picture && moved.shader.picture != b.with_params(&[(0.5, 0.0)]).unwrap().shader.picture);
}

#[test]
fn a_new_slope_compiles_nothing_and_another_axis_does() {
    let f = CustomFormula::compile("z^2 + p1*z + p2 + c", &[(0.25, 0.0), (0.1, 0.0)]).unwrap();
    let one = f.with_slice(Some(tilted(Axis::Param(0), (0.5, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    let steeper = one.with_slice(Some(tilted(Axis::Param(0), (0.75, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    assert!(std::sync::Arc::ptr_eq(&one.shader.source, &steeper.shader.source));
    assert_ne!(one.shader.picture, steeper.shader.picture);
    let other = one.with_slice(Some(tilted(Axis::Param(1), (0.5, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    assert_ne!(other.shader.key, one.shader.key);
    // The slider of a tilted parameter moves the plane, so the formula is still said to read it.
    assert!(one.reads(0) && one.reads(1) && !one.reads(2) && one.params_used() == 2);
    // And none is the formula as it was, module and picture.
    let back = steeper.with_slice(None).unwrap();
    assert_eq!((back.shader.key, back.shader.picture), (f.shader.key, f.shader.picture));
    assert!(back.slice.is_none() && back.values(false) == f.values(false) && back.offset(false, 128).is_none());
}

#[test]
fn a_tilt_that_cannot_be_is_refused() {
    let f = CustomFormula::compile("z^2 + p1*c", &[(1.0, 0.0)]).unwrap();
    let err = f.with_slice(Some(tilted(Axis::Param(2), (0.5, 0.0), NEAR, (0.0, 0.0)))).err().unwrap();
    assert_eq!(err, tr!(formula_slice_unused));
    let f = CustomFormula::compile("z = p1:\nz = z^2 + c\n|z| <= 4", &[(0.1, 0.0)]).unwrap();
    let err = f.with_slice(Some(tilted(Axis::Start, (0.5, 0.0), NEAR, (0.0, 0.0)))).err().unwrap();
    assert_eq!(err, tr!(formula_slice_own_start));
    // Past what the GPU holds.
    let f = CustomFormula::compile("z^2 + p1 + c", &[]).unwrap();
    assert!(f.with_slice(Some(tilted(Axis::Param(0), (1e39, 0.0), NEAR, (0.0, 0.0)))).is_err());
}

/// In a Julia view a tilted start is not tilted (its step would move the whole set); a tilted
/// parameter is, at the Julia constant.
#[test]
fn a_tilted_start_is_flat_in_a_julia_view() {
    let f = CustomFormula::compile("z^2 + p1*z + c", &[(0.25, 0.0)]).unwrap();
    let start = f.with_slice(Some(tilted(Axis::Start, (0.5, 0.0), NEAR, (0.3, 0.0)))).unwrap();
    assert_eq!(start.values(true)[MAX_PARAMS..], [(0.0, 0.0); 2]);
    assert_ne!(start.values(false)[MAX_PARAMS..], [(0.0, 0.0); 2]);
    assert!(start.offset(true, 128).is_none() && start.offset(false, 128).is_some());
    assert_eq!(start.shader_for(true).params[slice::SLOPE as usize], [0.0; 4]);
    assert_eq!(start.shader_for(true).key, start.shader.key, "one module draws both");
    assert_ne!(start.shader_for(true).picture, start.shader.picture);
    // With slope and offset 0 its orbits are the formula's own, from any pixel.
    for c in [(0.1, 0.2), (-0.8, 0.15)] {
        for z0 in [(0.5, 0.5), (-1.0, 0.2)] {
            let own = fractadyne_core::ir::orbit_points(&f.formula, z0, c, &f.params, 40, 1e4).unwrap();
            assert_eq!(fractadyne_core::ir::orbit_points(start.drawn(), z0, c, &start.values(true), 40, 1e4).unwrap(), own);
        }
    }
    let param = f.with_slice(Some(tilted(Axis::Param(0), (0.5, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    assert_eq!(param.values(true), param.values(false));
    assert!(std::sync::Arc::ptr_eq(param.shader_for(true), &param.shader) && param.offset(true, 128).is_some());
}

/// What the orbit overlay draws, the formula's own orbit at a point of the slice, is the rendered
/// one moved by the start.
#[test]
fn the_overlays_orbit_is_the_rendered_one_moved_back() {
    let f = CustomFormula::compile("z^2 + p1*conj(z) + c", &[(0.25, -0.1)]).unwrap();
    let c = (-0.3, 0.25);
    for s in [
        tilted(Axis::Start, (0.5, 0.25), ["-0.75", "0.1"], (0.3, 0.0)),
        tilted(Axis::Param(0), (0.5, 0.25), ["-0.75", "0.1"], (0.0, 0.0)),
    ] {
        let g = f.with_slice(Some(s)).unwrap();
        let (start, params) = g.at(c);
        let own = fractadyne_core::ir::orbit_points(&g.formula, start, c, &params, 12, 1e4).unwrap();
        let rendered = fractadyne_core::ir::orbit_points(g.drawn(), (0.0, 0.0), c, &g.values(false), 12, 1e4).unwrap();
        assert_eq!(own.len(), rendered.len());
        for (z, w) in own.iter().zip(&rendered) {
            assert!((w.0 + start.0 - z.0).hypot(w.1 + start.1 - z.1) < 1e-9, "{w:?} + {start:?} against {z:?}");
        }
    }
    assert_eq!(f.at(c), ((0.0, 0.0), f.params.clone()), "no slice: 0, and its own values");
}

/// What a view file says: three lines for a sliced formula, the two it always had for another.
#[test]
fn a_views_lines_carry_the_slice() {
    let f = CustomFormula::compile("z^2 + p1*z + c", &[(0.25, 0.0)]).unwrap();
    assert_eq!(f.view_lines(), "formula=z^2 + p1*z + c\nformula_params=0.25,0.0\n");
    let s = tilted(Axis::Param(0), (0.5, 0.0), NEAR, (0.0, 0.0));
    let sliced = f.with_slice(Some(s.clone())).unwrap();
    let lines = sliced.view_lines();
    assert_eq!(lines, format!("{}formula_slice={}\n", f.view_lines(), s.line()));
    let line = lines.lines().last().unwrap().strip_prefix("formula_slice=").unwrap();
    assert_eq!(Slice::from_text(line).unwrap(), Some(s));
    for none in ["", "  ", "\t"] {
        assert_eq!(Slice::from_text(none).unwrap(), None, "{none:?}");
    }
    assert!(Slice::from_text("p9;1,0;0,0").is_err(), "never read as none");
}

#[test]
fn values_glide_along_one_plane_only() {
    let f = CustomFormula::compile("z^2 + p1*z + p2 + c", &[(0.25, 0.0), (1.0, -1.0)]).unwrap();
    let along = |axis, slope, anchor, start| f.with_slice(Some(tilted(axis, slope, anchor, start))).unwrap();
    let a = along(Axis::Param(0), (0.5, 0.0), NEAR, (0.0, 0.0));
    let b = along(Axis::Param(0), (-0.5, 1.0), NEAR, (0.0, 0.0)).with_params(&[(0.75, 0.5), (1.0, -1.0)]).unwrap();
    let mid = a.between(&b, 0.25).unwrap();
    assert_eq!(mid.params[..2], [(0.375, 0.125), (1.0, -1.0)]);
    assert_eq!(mid.slice, Some(tilted(Axis::Param(0), (0.25, 0.25), NEAR, (0.0, 0.0))));
    assert!(std::sync::Arc::ptr_eq(&mid.shader.source, &a.shader.source), "a glide compiles nothing");
    assert!(mid.shader.picture != a.shader.picture && mid.shader.picture != b.shader.picture);
    // The same as applying those values: nothing of the glide is left in the key.
    let applied = along(Axis::Param(0), (0.25, 0.25), NEAR, (0.0, 0.0)).with_params(&[(0.375, 0.125), (1.0, -1.0)]).unwrap();
    assert_eq!((mid.shader.picture, mid.values(false)), (applied.shader.picture, applied.values(false)));
    // Where the orbit starts glides too.
    let s = along(Axis::Start, (0.5, 0.0), NEAR, (0.0, 0.0));
    let t = along(Axis::Start, (0.5, 0.0), NEAR, (1.0, 2.0));
    assert_eq!(s.between(&t, 0.5).unwrap().slice.unwrap().start, (0.5, 1.0));
    // Another plane, another thing tilted, or only one of them sliced: it steps.
    let other = along(Axis::Param(0), (0.75, 0.0), NEARER, (0.0, 0.0));
    for (x, y) in [(&a, &other), (&a, &s), (&a, &f), (&f, &a)] {
        assert!(x.between(y, 0.5).is_none());
    }
    assert!(a.between(&a.with_slice(a.slice.clone()).unwrap(), 0.5).is_none(), "nothing differs");
}

/// ⛔A tilted start is never drawn by perturbation: deep, that picture is wrong and looks right
/// (`ir::slice`, measured). However its values come: built, given others, or part of a glide.
#[test]
fn a_tilted_start_is_drawn_directly_and_a_tilted_parameter_is_not() {
    let f = CustomFormula::compile("z^2 + p1*z + c", &[(0.25, 0.0)]).unwrap();
    assert!(f.shader.perturbation.is_ok(), "the control: the formula itself goes deep");
    let start = f.with_slice(Some(tilted(Axis::Start, (1.0, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    let steeper = start.with_slice(Some(tilted(Axis::Start, (2.0, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    let other = start.with_params(&[(0.5, 0.0)]).unwrap();
    let line = start.slice_line();
    let read = CustomFormula::compile_sliced(&f.source, &f.params, Slice::from_text(&line).unwrap()).unwrap();
    for g in [&start, &steeper, &other, &start.between(&steeper, 0.5).unwrap(), &read] {
        assert!(g.shader.perturbation.is_err());
        assert_eq!(g.depth_note(), tr!(formula_depth_direct, why = tr!(formula_depth_why_tilted_start)));
        assert_eq!(g.slice_depth_note(), Some(g.depth_note()), "and the Slice section says so");
    }
    let param = f.with_slice(Some(tilted(Axis::Param(0), (1.0, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    assert!(param.shader.perturbation.is_ok() && param.depth_note() == f.depth_note());
    assert_eq!((f.slice_depth_note(), param.slice_depth_note()), (None, None), "nothing to say");
    assert_eq!(start.with_slice(None).unwrap().depth_note(), f.depth_note(), "without it, deep again");
    // Tilting an exponent makes it vary with c, which has no deep form.
    let power = CustomFormula::compile("z^p1 + c", &[(2.5, 0.0)]).unwrap();
    assert!(power.shader.perturbation.is_ok());
    let tilted_power = power.with_slice(Some(tilted(Axis::Param(0), (0.1, 0.0), NEAR, (0.0, 0.0)))).unwrap();
    assert!(tilted_power.shader.perturbation.is_err() && tilted_power.depth_note() != power.depth_note());
    assert_eq!(
        tilted_power.slice_depth_note(),
        Some(tr!(formula_depth_direct, why = tr!(formula_depth_why_power))),
        "the Slice section says it of an exponent too"
    );
    // With no slice there is nothing to say, though the formula itself may be drawn directly.
    let direct = CustomFormula::compile("z^c + p1", &[(0.5, 0.0)]).unwrap();
    assert!(direct.shader.perturbation.is_err() && direct.slice_depth_note().is_none());
}

/// How far apart two planes are: their slopes, and their bignum offsets.
fn apart(a: &(Slice, Vec<(f64, f64)>), b: &(Slice, Vec<(f64, f64)>)) -> f64 {
    assert_eq!(a.0.axis, b.0.axis);
    let (x, y) = (a.0.offset(&a.1, 512), b.0.offset(&b.1, 512));
    let d = |i: usize| fractadyne_core::to_f64(&fractadyne_core::bf_sub(&x[i], &y[i], 512));
    d(0).hypot(d(1)) + (a.0.slope.0 - b.0.slope.0).hypot(a.0.slope.1 - b.0.slope.1)
}

/// "Use the view's center": the same plane, by another of its points.
#[test]
fn another_anchor_is_the_same_plane() {
    let params = vec![(0.25, -0.5), (2.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
    let to = |s: [&str; 2]| s.map(str::to_string);
    for axis in [Axis::Param(0), Axis::Start] {
        let s = tilted(axis, (0.5, -1.25), NEAR, if axis == Axis::Start { (0.1, 0.2) } else { (0.0, 0.0) });
        let there = to(["1.5", "-0.375"]);
        let moved = s.anchored(&params, there.clone());
        assert_eq!(moved.0.anchor, there);
        assert!(apart(&moved, &(s.clone(), params.clone())) < 1e-15, "{axis:?}");
        assert_eq!(moved.1[1..], params[1..], "no other parameter moves");
        assert_eq!(moved.1[0] == params[0], axis == Axis::Start, "a tilted parameter's value is the one there");
        assert_ne!(moved.0.value(&moved.1), s.value(&params));
        // Back again, to within an f64 of it.
        let back = moved.0.anchored(&moved.1, s.anchor.clone());
        assert!(apart(&back, &(s.clone(), params.clone())) < 1e-15);
        // With slope 0 nothing moves at all, whatever the digits.
        let flat = Slice { slope: (0.0, 0.0), ..s.clone() };
        let (f, p) = flat.anchored(&params, to(["123456789.5", "1e-40"]));
        assert_eq!((f.value(&p), &p), (flat.value(&params), &params));
        assert_eq!(f.offset(&p, 256), flat.offset(&params, 256));
    }
    // Two anchors that are one f64 are still two: a steep plane's value there differs.
    let s = tilted(Axis::Param(0), (1e20, 0.0), NEAR, (0.0, 0.0));
    let (_, p) = s.anchored(&params, to(NEARER));
    assert!((p[0].1 - (params[0].1 - 1e-10)).abs() < 1e-16, "1e-30 of c is 1e-10 of it: {:?}", p[0]);
}

/// A new slice changes nothing until its slope does.
#[test]
fn a_flat_slice_draws_what_was_drawn() {
    let f = CustomFormula::compile("z^2 + p1*conj(z) + c", &[(0.3, -0.2)]).unwrap();
    let mut compared = 0;
    for axis in [Axis::Param(0), Axis::Start] {
        let g = f.with_slice(Some(Slice::flat(axis, NEAR.map(str::to_string)))).unwrap();
        for c in [(0.1, 0.2), (-0.8, 0.15), (-1.2, 0.0)] {
            let own = fractadyne_core::ir::orbit_points(&f.formula, (0.0, 0.0), c, &f.params, 50, 1e4).unwrap();
            assert_eq!(fractadyne_core::ir::orbit_points(g.drawn(), (0.0, 0.0), c, &g.values(false), 50, 1e4).unwrap(), own);
            compared += own.len();
        }
    }
    assert!(compared > 100, "{compared}");
}

#[test]
fn two_points_make_the_plane_through_both() {
    let params = vec![(9.0, 9.0), (2.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
    let to = |s: [&str; 2]| s.map(str::to_string);
    for axis in [Axis::Param(0), Axis::Start] {
        let (p, q) = ((to(["-0.75", "0.1"]), (0.25, -0.5)), (to(["0.5", "1.1"]), (1.5, 0.75)));
        let (s, got) = Slice::through(axis, &params, p.clone(), q.clone()).unwrap();
        assert_eq!((s.axis, &s.anchor, s.value(&got)), (axis, &p.0, p.1));
        assert_eq!(got[1..], params[1..]);
        let there = s.at(&got, (0.5, 1.1));
        assert!((there.0 - q.1 .0).hypot(there.1 - q.1 .1) < 1e-15, "{axis:?}: {there:?}");
        // The other way round it is the same plane.
        let other = Slice::through(axis, &params, q.clone(), p.clone()).unwrap();
        assert!(apart(&(s, got), &other) < 1e-14, "{axis:?}");
        // The same c twice does not move c.
        assert!(Slice::through(axis, &params, p.clone(), (p.0.clone(), q.1)).is_none());
        assert!(Slice::through(axis, &params, p.clone(), (to(["-0.750", "1e-1"]), q.1)).is_none(), "as numbers, not text");
    }
    // Points that are one f64, 1e-30 apart: the slope is the difference, not a division by 0.
    let (s, _) = Slice::through(Axis::Param(0), &params, (to(NEARER), (0.0, 0.0)), (to(NEAR), (1e-30, 0.0))).unwrap();
    assert!(s.slope.0.abs() < 1e-12 && (s.slope.1 + 1.0).abs() < 1e-12, "{:?}", s.slope);
    // ...and 1e-200 apart, whose square is 0.
    let (s, _) = Slice::through(Axis::Param(0), &params, (to(["0", "0"]), (0.0, 0.0)), (to(["1e-200", "0"]), (2e-200, 0.0))).unwrap();
    assert!((s.slope.0 - 2.0).abs() < 1e-12 && s.slope.1 == 0.0, "{:?}", s.slope);
    // A slope past f64 is refused.
    assert!(Slice::through(Axis::Param(0), &params, (to(["0", "0"]), (0.0, 0.0)), (to(["1e-300", "0"]), (1e300, 0.0))).is_none());
}

/// Every center the app can print is an anchor it reads back: the home views' are short numbers,
/// and -0.5 prints as "-5.e-1", with no digit after its point (PLUTO's walk, 2026-12-01).
#[test]
fn every_printed_center_reads_back_as_an_anchor() {
    let mut values: Vec<BigFloat> = Vec::new();
    for v in [0.0, -0.0, -0.5, 0.5, 1.0, -1.0, 2.0, -0.75, 0.25, 10.0, -100.0, 1e-5, 3e7, 1e-300, 1e300, -0.4, 0.1] {
        for bits in [64, 128, 256] {
            values.push(BigFloat::from_f64(v, bits));
        }
    }
    let mut odd = 0;
    for k in crate::FractalKind::ALL {
        let (x, y) = k.default_center();
        values.extend([BigFloat::from_f64(x, 64), BigFloat::from_f64(y, 64)]);
    }
    for v in &values {
        let text = fractadyne_core::to_decimal_string(v);
        odd += usize::from(text.contains(".e"));
        let anchor = anchor_number(&text).unwrap_or_else(|| panic!("{text:?} is not read as an anchor"));
        let s = Slice::flat(Axis::Param(0), [anchor.clone(), anchor]);
        let back = Slice::parse(&s.line()).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(back, s);
        // And as the number it is, in bignum and in f64.
        let read = fractadyne_core::parse_bf_prec(&back.anchor[0], 256).unwrap();
        let off = fractadyne_core::to_f64(&fractadyne_core::bf_sub(&read, v, 256)).abs();
        assert!(off <= 1e-18 * fractadyne_core::to_f64(v).abs(), "{text:?} is {off:e} off");
        assert_eq!(back.anchor[0].parse::<f64>().unwrap(), fractadyne_core::to_f64(v), "{text:?}");
    }
    assert!(odd > 0, "the control: some of them print with no digit after the point");
}
