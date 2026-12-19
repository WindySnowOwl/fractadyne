use super::*;
use crate::FractalKind;
use fractadyne_core::coloring::ShapeKind;
use CellSource::{Recolor, Render};

/// A cell plan flattened to `(method key, shape key or density, source)`, for readable asserts.
fn flat(plan: &[(MethodGroup, Vec<(SheetCell, CellSource)>)]) -> Vec<(&'static str, String, CellSource)> {
    plan.iter()
        .flat_map(|(_, cs)| cs.iter())
        .map(|(c, s)| {
            let v = match (c.trap, c.stripe_freq, c.shape) {
                (Some(t), _, _) => t.key().to_string(),
                (_, Some(f), _) => format!("{f}"),
                (_, _, Some(k)) => k.key().to_string(),
                _ => String::new(),
            };
            (c.method.key(), v, *s)
        })
        .collect()
}

fn row(m: &'static str, v: &str, s: CellSource) -> (&'static str, String, CellSource) {
    (m, v.to_string(), s)
}

/// A shallow Smooth frame accumulates nothing: the count and the distance recolor from the main
/// lane, which every frame has; every statistic needs a calculation of its own.
#[test]
fn a_frame_without_statistics_recolors_only_the_main_lane() {
    let frame = FrameStats {
        set: StatSet::NONE,
        stripe_freq: 2.0,
        trap: TrapType::Point,
        shape: ShapeKind::Spike,
        interior: None,
    };
    assert_eq!(
        flat(&sheet_plan(FractalKind::Mandelbrot.caps(), frame)),
        [
            row("smooth", "", Recolor),
            row("distance", "", Recolor),
            row("fringe", "", Recolor),
            row("stripe", "2", Render),
            row("stripe", "3", Render),
            row("stripe", "6", Render),
            row("triangle", "", Render),
            row("trap", "point", Render),
            row("trap", "cross", Render),
            row("trap", "circle", Render),
            row("trap", "line", Render),
            row("trap", "square", Render),
            row("trap", "hexagon", Render),
            row("trap", "star", Render),
            row("trap", "sine", Render),
            row("trap", "s-curve", Render),
            row("trap", "sinc", Render),
            row("trap", "square-wave", Render),
            row("trap", "ring-wave", Render),
            row("trap", "ripples", Render),
            row("trap", "polygon-wave", Render),
            row("trap", "drum", Render),
            row("orbit-shape", "spike", Render),
            row("orbit-shape", "swirl", Render),
            row("orbit-shape", "area", Render),
            row("orbit-shape", "swept", Render),
            row("orbit-shape", "modulus", Render),
            row("orbit-shape", "step", Render),
            row("orbit-shape", "path", Render),
            row("decomposition", "", Render),
        ]
    );
}

/// A frame colored by the orbit's shape holds one kind of it (F3): that kind's cell recolors, the
/// other kinds need their own.
#[test]
fn a_shape_frame_recolors_its_own_kind() {
    let frame = FrameStats {
        set: StatSet::of(Stat::Shape),
        stripe_freq: 2.0,
        trap: TrapType::Point,
        shape: ShapeKind::Swirl,
        interior: None,
    };
    let plan = flat(&sheet_plan(FractalKind::Mandelbrot.caps(), frame));
    let shapes: Vec<_> = plan
        .into_iter()
        .filter(|(m, _, _)| *m == "orbit-shape")
        .collect();
    assert_eq!(
        shapes,
        [
            row("orbit-shape", "spike", Render),
            row("orbit-shape", "swirl", Recolor),
            row("orbit-shape", "area", Render),
            row("orbit-shape", "swept", Render),
            row("orbit-shape", "modulus", Render),
            row("orbit-shape", "step", Render),
            row("orbit-shape", "path", Render),
        ]
    );
}

/// A deep stripe, triangle or trap frame carries the G-buffer (B3): the cells it holds with the
/// frame's own parameters recolor (the stripe at its density, the triangle, the trap in its shape);
/// another density or shape, and the final angle, need their own.
#[test]
fn a_gbuffer_frame_recolors_what_it_holds_with_its_own_parameters() {
    let frame = FrameStats {
        set: StatSet::GBUFFER,
        stripe_freq: 2.0,
        trap: TrapType::Cross,
        shape: ShapeKind::Spike,
        interior: None,
    };
    assert_eq!(
        flat(&sheet_plan(FractalKind::Mandelbrot.caps(), frame)),
        [
            row("smooth", "", Recolor),
            row("distance", "", Recolor),
            row("fringe", "", Recolor),
            row("stripe", "2", Recolor),
            row("stripe", "3", Render),
            row("stripe", "6", Render),
            row("triangle", "", Recolor),
            row("trap", "point", Render),
            row("trap", "cross", Recolor),
            row("trap", "circle", Render),
            row("trap", "line", Render),
            row("trap", "square", Render),
            row("trap", "hexagon", Render),
            row("trap", "star", Render),
            row("trap", "sine", Render),
            row("trap", "s-curve", Render),
            row("trap", "sinc", Render),
            row("trap", "square-wave", Render),
            row("trap", "ring-wave", Render),
            row("trap", "ripples", Render),
            row("trap", "polygon-wave", Render),
            row("trap", "drum", Render),
            row("orbit-shape", "spike", Render),
            row("orbit-shape", "swirl", Render),
            row("orbit-shape", "area", Render),
            row("orbit-shape", "swept", Render),
            row("orbit-shape", "modulus", Render),
            row("orbit-shape", "step", Render),
            row("orbit-shape", "path", Render),
            row("decomposition", "", Render),
        ]
    );
    let angle = FrameStats { set: StatSet::of(Stat::Angle), ..frame };
    let plan = flat(&sheet_plan(FractalKind::Mandelbrot.caps(), angle));
    assert!(plan.contains(&row("decomposition", "", Recolor)), "a decomposition frame holds its angle");
    assert!(plan.contains(&row("triangle", "", Render)));
}

/// A family has a cell only for what it can color by: no distance where there is no derivative, and
/// on Newton, which records no orbit statistics, only the count.
#[test]
fn a_family_has_cells_only_for_what_it_can_color_by() {
    let frame = FrameStats {
        set: StatSet::NONE,
        stripe_freq: 2.0,
        trap: TrapType::Point,
        shape: ShapeKind::Spike,
        interior: None,
    };
    let ship = flat(&sheet_plan(FractalKind::BurningShip.caps(), frame));
    assert!(!ship.iter().any(|(m, _, _)| *m == "distance" || *m == "fringe"), "{ship:?}");
    assert!(ship.iter().any(|(m, _, _)| *m == "stripe"));
    let newton = sheet_plan(FractalKind::Newton.caps(), frame);
    let methods: Vec<_> = flat(&newton).into_iter().map(|(m, _, _)| m).collect();
    assert!(!methods.iter().any(|m| ["stripe", "triangle", "trap", "decomposition"].contains(m)), "{methods:?}");
    assert!(newton.iter().all(|(_, cs)| !cs.is_empty()), "no empty heading");
}

/// The stripe's cells: the density in use, and 3 and 6, each once, in order.
#[test]
fn the_stripe_densities_are_the_one_in_use_and_three_and_six_once_each() {
    let freqs = |f: f32| -> Vec<f32> {
        let frame = FrameStats {
            set: StatSet::NONE,
            stripe_freq: f,
            trap: TrapType::Point,
            shape: ShapeKind::Spike,
            interior: None,
        };
        sheet_plan(FractalKind::Mandelbrot.caps(), frame)
            .iter()
            .flat_map(|(_, cs)| cs.iter())
            .filter_map(|(c, _)| c.stripe_freq)
            .collect()
    };
    assert_eq!(freqs(3.0), [3.0, 6.0]);
    assert_eq!(freqs(4.5), [3.0, 4.5, 6.0]);
    assert_eq!(freqs(8.0), [3.0, 6.0, 8.0]);
}

/// Short groups share a row; a group longer than a row starts its own and is cut into runs, the
/// heading on the first; a short group after it joins its last run's row when it fits.
#[test]
fn short_groups_share_a_row_and_long_ones_wrap() {
    let frame = FrameStats {
        set: StatSet::NONE,
        stripe_freq: 2.0,
        trap: TrapType::Point,
        shape: ShapeKind::Spike,
        interior: None,
    };
    let plan = sheet_plan(FractalKind::Mandelbrot.caps(), frame);
    let shape = |cols: usize| -> Vec<Vec<(MethodGroup, bool, usize)>> {
        sheet_rows(&plan, cols).iter().map(|r| r.iter().map(|s| (s.group, s.first, s.cells.len())).collect()).collect()
    };
    use MethodGroup::*;
    assert_eq!(
        shape(4),
        [
            vec![(EscapeCount, true, 1), (Distance, true, 2)],
            vec![(OrbitStatistics, true, 4)],
            vec![(OrbitStatistics, false, 4)],
            vec![(OrbitStatistics, false, 4)],
            vec![(OrbitStatistics, false, 4)],
            // The vibrating ring, the ripples, the polygon and the drum (coloring plan §12),
            // Mean |z| (§14), then Mean step and Path length (§15): the orbit statistics fill a
            // sixth row of four and leave two, and the angle joins those.
            vec![(OrbitStatistics, false, 4)],
            vec![(OrbitStatistics, false, 4)],
            vec![(OrbitStatistics, false, 2), (Angle, true, 1)],
        ]
    );
    assert_eq!(shape(1).len(), 30, "one cell a row");
    let all: usize = sheet_rows(&plan, 3).iter().flatten().map(|s| s.cells.len()).sum();
    assert_eq!(all, 30, "every cell placed once");
}
