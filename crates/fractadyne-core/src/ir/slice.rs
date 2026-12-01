//! Slices: a plane through a formula's parameter space other than the plane of `c`
//! (design/custom-formulas.md §4.9).
//!
//! A picture shows a plane. One that keeps it conformal is a complex line, and any complex line
//! that moves `c` at all is the plane of `c` with something else an affine function of it
//! (pauldelbrot, "Slicing parameter spaces at arbitrary angles", Fractal Forums, 2026-11-16):
//! - a tilted PARAMETER reads `offset + slope·c` wherever the formula reads it;
//! - a tilted START, `z₀ = s` with `s = offset + slope·c`, is the step shifted: with `w = z − s`,
//!   `w' = f(w + s) − s` from `w = 0`, whose orbit is `z`'s moved by `−s`. ⛔It must be drawn
//!   DIRECTLY (the app's `CustomFormula` sees to it). Its perturbed step is exact, but its deep
//!   pictures are not (2026-12-01, the seahorse valley, slope 1, where the picture is z² + c's
//!   one step ahead): right to at least 1e10x, its counts beyond a 1/1000 px shift at 1e13x, and at
//!   1e16x a plausible picture that is wrong. The likely reason, not tested: an orbit that passes
//!   near 0, where a formula's own would go on from the reference's start (a rebase), has no
//!   reference to go on from, as this one starts elsewhere. Julia views have a second one.
//!
//! Both are a rewrite of the formula, so everything made from it (the shader, the perturbed step,
//! the derivative the distance estimate uses, which is then the one along the slice) is the
//! slice's. `slope` and `offset` are two parameters of their own, [`SLOPE`] and [`OFFSET`], which no
//! formula text can name: new values compile nothing.
//!
//! The plane goes through the ANCHOR, the `c` where the tilted thing has its own value:
//! `offset = value − slope·anchor`. A picture at 1e30x is 1e-30 wide, so an offset rounded to `f64`
//! can put the plane 1e-16 away, which is a different picture: a reference orbit takes it in
//! bignum ([`super::reference_orbit_at`]). The GPU's perturbed step needs no more than its df32
//! value, as for anything it takes from a reference: it adds `slope·δc`, which is exact enough.

use super::parse::MAX_PARAMS;
use super::{Formula, Op, Program, Val};
use astro_float::BigFloat;

/// The parameter that holds a slice's slope: past the ones a formula text can name.
pub const SLOPE: u16 = MAX_PARAMS as u16;
/// The parameter that holds its offset, `value − slope·anchor`.
pub const OFFSET: u16 = SLOPE + 1;
/// How many parameters there are in all: the formula's own, and a slice's two.
pub const ROWS: usize = MAX_PARAMS + 2;

/// What a slice tilts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// A parameter, from 0 for `p1`.
    Param(u16),
    /// Where the orbit starts.
    Start,
}

/// Why an axis of a formula cannot be tilted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotSliceable {
    /// The formula does not read that parameter: tilting it would change nothing.
    Unused,
    /// The formula has an init section, which sets where its orbits start.
    OwnStart,
}

/// Whether `axis` of `formula` can be tilted.
pub fn can_slice(formula: &Formula, axis: Axis) -> Result<(), NotSliceable> {
    let reads = |k: u16| {
        let all = formula.init.iter().chain(&formula.phases);
        all.flat_map(|p| p.insts()).any(|op| *op == Op::Param(k))
    };
    match axis {
        Axis::Param(k) if k >= SLOPE || !reads(k) => Err(NotSliceable::Unused),
        Axis::Start if formula.init.is_some() => Err(NotSliceable::OwnStart),
        _ => Ok(()),
    }
}

/// `formula` along a slice that tilts `axis`: what it renders as.
pub fn slice(formula: &Formula, axis: Axis) -> Result<Formula, NotSliceable> {
    can_slice(formula, axis)?;
    Ok(Formula {
        phases: formula.phases.iter().map(|p| rewrite(p, axis)).collect(),
        vars: formula.vars,
        init: formula.init.as_ref().map(|p| rewrite(p, axis)),
    })
}

/// [`OFFSET`] for the plane through `anchor`, where the tilted thing has the value `value`:
/// `value - slope*anchor`, to `p` bits.
pub fn offset(value: (f64, f64), slope: (f64, f64), anchor: [&BigFloat; 2], p: usize) -> [BigFloat; 2] {
    let rm = crate::RM;
    let bf = |v: f64| BigFloat::from_f64(v, p);
    let (tx, ty) = (bf(slope.0), bf(slope.1));
    let [ax, ay] = anchor;
    let re = tx.mul(ax, p, rm).sub(&ty.mul(ay, p, rm), p, rm);
    let im = tx.mul(ay, p, rm).add(&ty.mul(ax, p, rm), p, rm);
    [bf(value.0).sub(&re, p, rm), bf(value.1).sub(&im, p, rm)]
}

fn rewrite(prog: &Program, axis: Axis) -> Program {
    fn push(insts: &mut Vec<Op>, op: Op) -> Val {
        insts.push(op);
        Val(insts.len() as u32 - 1)
    }
    let mut insts = Vec::with_capacity(prog.insts.len() + 8);
    // offset + slope·c. Dropped below where the program turns out not to use it.
    let c = push(&mut insts, Op::C);
    let slope = push(&mut insts, Op::Param(SLOPE));
    let tilt = push(&mut insts, Op::Mul(slope, c));
    let offset = push(&mut insts, Op::Param(OFFSET));
    let line = push(&mut insts, Op::Add(offset, tilt));
    let mut map: Vec<Val> = Vec::with_capacity(prog.insts.len());
    for op in &prog.insts {
        let v = match (*op, axis) {
            (Op::Param(k), Axis::Param(a)) if k == a => line,
            // The formula reads z; the iterate is w = z − s. So too the one before, which is s
            // (w = 0) ahead of the first step, where z itself starts.
            (Op::Z | Op::ZPrev, Axis::Start) => {
                let w = push(&mut insts, *op);
                push(&mut insts, Op::Add(w, line))
            }
            (op, _) => push(&mut insts, op.map_operands(|v| map[v.index()])),
        };
        map.push(v);
    }
    let out = map[prog.out.index()];
    let out = match axis {
        Axis::Start => push(&mut insts, Op::Sub(out, line)),
        Axis::Param(_) => out,
    };
    // The variables and the bailout are z's: what the program computed, not w.
    let vars = prog.vars.iter().map(|&(k, v)| (k, map[v.index()])).collect();
    let cond = prog.cond.map(|v| map[v.index()]);
    Program { insts, out, vars, cond }.without_dead_code()
}

#[cfg(test)]
#[path = "../../tests/unit/ir/slice/tests.rs"]
mod tests;
