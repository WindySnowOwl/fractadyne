//! Derivatives of a formula's step, for the distance estimate of a formula that settles
//! (design/custom-formulas.md §12 item 3: §4.1's "forward-mode duals over the IR").
//!
//! [`with_derivative`] rewrites a formula into one that also carries `dz = ∂z/∂pixel` from step to
//! step, by a rule table over the IR, as [`super::perturb`] rewrites a step into its perturbed form.
//! The result is an ordinary formula: the derivative rides in persistent variables, so the `f64`
//! interpreter (the CPU twin) and the WGSL generator run it unchanged.
//!
//! | variable  | holds                                                             |
//! | --------- | ----------------------------------------------------------------- |
//! | `0 .. V`  | the formula's own                                                 |
//! | `V + j`   | variable `j`'s derivative                                         |
//! | `2V`      | the iterate's derivative `dz` ([`dz_var`])                        |
//! | `2V + 1`  | the step before's `dz`, for the last step's difference            |
//!
//! | value                                                  | derivative                                          |
//! | ------------------------------------------------------ | --------------------------------------------------- |
//! | `z`, `z_prev`                                          | variable `2V`, `2V + 1`                             |
//! | `c`                                                    | 1 in the parameter plane, 0 in a Julia view (where the pixel is `z₀`) |
//! | constant, parameter, `maxit`, a comparison, rounding   | 0                                                   |
//! | `a ± b`, `k·a`, `−a`                                   | `a' ± b'`, `k·a'`, `−a'`                            |
//! | `a·b`, `a²`, `aⁿ`                                      | `a'·b + a·b'`, `2a·a'`, `n·aⁿ⁻¹·a'`                 |
//! | `a / b`                                                | `(a' − (a/b)·b') / b`                               |
//! | `a^e`                                                  | `e·a^(e−1)·a' + e'·a^e·Log a` (0 at `a = 0`)        |
//! | `exp log sqrt sin cos tan sinh cosh tanh`              | the chain rule                                      |
//! | an `if` block                                          | the taken branch's                                  |
//! | `conj`, `re`, `im`, `\|a\|²`, an abs fold              | 0 for a constant `a`; else not holomorphic          |
//!
//! A variable or a test that reads `|z|` (most bailouts) costs nothing unless the iterate's
//! derivative depends on it: only a non-holomorphic value that reaches `dz` makes the formula
//! [`NotDifferentiable`].

use super::{Builder, Cmp, Formula, Func, Op, Program, Val};

/// Why a formula has no derivative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotDifferentiable(pub &'static str);

impl std::fmt::Display for NotDifferentiable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "its iterate reads {}, which has no complex derivative",
            self.0
        )
    }
}

impl std::error::Error for NotDifferentiable {}

/// The variable that holds the iterate's derivative `dz` in [`with_derivative`]'s formula, for
/// `original` (the step before's `dz` is the next one).
pub fn dz_var(original: &Formula) -> u16 {
    2 * original.vars()
}

/// A value's derivative: known zero, an instruction, or not holomorphic (what made it so).
#[derive(Clone, Copy, Debug)]
enum D {
    Zero,
    Is(Val),
    Bad(&'static str),
}

/// What a program reads as its inputs' derivatives.
struct Inputs {
    dz: D,
    dzp: D,
    dc: D,
    /// Variable `j`'s derivative as read.
    vars: Vec<D>,
}

struct Rw {
    out: Builder,
    zero: Option<Val>,
}

impl Rw {
    fn push(&mut self, op: Op) -> Val {
        self.out.push(op)
    }
    fn zero(&mut self) -> Val {
        if let Some(z) = self.zero {
            return z;
        }
        let z = self.push(Op::Const(0.0, 0.0));
        self.zero = Some(z);
        z
    }
    /// `a' ± b'`.
    fn add(&mut self, a: D, b: D, sub: bool) -> D {
        match (a, b) {
            (D::Bad(w), _) | (_, D::Bad(w)) => D::Bad(w),
            (D::Zero, D::Zero) => D::Zero,
            (D::Is(a), D::Zero) => D::Is(a),
            (D::Zero, D::Is(b)) => D::Is(if sub { self.push(Op::Neg(b)) } else { b }),
            (D::Is(a), D::Is(b)) => {
                D::Is(self.push(if sub { Op::Sub(a, b) } else { Op::Add(a, b) }))
            }
        }
    }
    /// `d·k`.
    fn mul(&mut self, d: D, k: Val) -> D {
        match d {
            D::Is(v) => D::Is(self.push(Op::Mul(v, k))),
            other => other,
        }
    }
    /// `d / k`.
    fn div(&mut self, d: D, k: Val) -> D {
        match d {
            D::Is(v) => D::Is(self.push(Op::Div(v, k))),
            other => other,
        }
    }
    fn scale(&mut self, d: D, k: f64) -> D {
        match d {
            D::Is(v) => D::Is(self.push(Op::Scale(v, k))),
            other => other,
        }
    }
    fn neg(&mut self, d: D) -> D {
        match d {
            D::Is(v) => D::Is(self.push(Op::Neg(v))),
            other => other,
        }
    }
}

/// Copy `prog`'s instructions into the empty `rw` (each keeps its index), then append its inputs'
/// derivatives (`inputs`, which may push leaves) and every instruction's: one [`D`] per instruction.
/// ⛔The copy comes first: an input pushed before it would shift every copied operand.
fn derive(prog: &Program, rw: &mut Rw, inputs: impl FnOnce(&mut Rw) -> Inputs) -> Vec<D> {
    for op in prog.insts() {
        rw.push(*op);
    }
    let inputs = &inputs(rw);
    let mut ds: Vec<D> = Vec::with_capacity(prog.insts().len());
    for (i, op) in prog.insts().iter().enumerate() {
        let me = Val(i as u32);
        let d = |v: Val| ds[v.index()];
        let out = match *op {
            Op::Z => inputs.dz,
            Op::ZPrev => inputs.dzp,
            Op::C => inputs.dc,
            Op::Var(j) => inputs.vars[j as usize],
            Op::Const(..)
            | Op::Param(_)
            | Op::MaxIter
            | Op::Round(..)
            | Op::Cmp(..)
            | Op::And(..)
            | Op::Or(..) => D::Zero,
            Op::Add(a, b) => rw.add(d(a), d(b), false),
            Op::Sub(a, b) => rw.add(d(a), d(b), true),
            Op::Mul(a, b) => {
                let (da, db) = (d(a), d(b));
                let left = rw.mul(da, b);
                let right = rw.mul(db, a);
                rw.add(left, right, false)
            }
            Op::Sqr(a) => {
                let t = rw.mul(d(a), a);
                rw.scale(t, 2.0)
            }
            Op::PowI(a, n) => match n {
                1 => d(a),
                2 => {
                    let t = rw.mul(d(a), a);
                    rw.scale(t, 2.0)
                }
                _ => {
                    let p = rw.push(Op::PowI(a, n - 1));
                    let t = rw.mul(d(a), p);
                    rw.scale(t, f64::from(n))
                }
            },
            Op::Scale(a, k) => rw.scale(d(a), k),
            Op::Neg(a) => rw.neg(d(a)),
            // (a' − (a/b)·b') / b, with a/b this instruction itself.
            Op::Div(a, b) => {
                let qdb = rw.mul(d(b), me);
                let num = rw.add(d(a), qdb, true);
                rw.div(num, b)
            }
            // e·a^(e−1)·a' + e'·a^e·Log a, with a^e this instruction. Not a^e·(e·a'/a + …): that is
            // 0/0 at a = 0 (z^2.5 from z₀ = 0 gave NaN). The second term is 0 where a = 0, the
            // IR's 0^b = 0 (its zero test is a comparison, which feeds no derivative).
            Op::Pow(a, e) => {
                let left = match d(a) {
                    D::Is(da) => {
                        let one = rw.push(Op::Const(1.0, 0.0));
                        let em1 = rw.push(Op::Sub(e, one));
                        let p = rw.push(Op::Pow(a, em1));
                        let ep = rw.push(Op::Mul(e, p));
                        D::Is(rw.push(Op::Mul(ep, da)))
                    }
                    other => other,
                };
                let right = match d(e) {
                    D::Is(de) => {
                        let la = rw.push(Op::Func(Func::Log, a));
                        let ql = rw.push(Op::Mul(me, la));
                        let t = rw.push(Op::Mul(de, ql));
                        let n = rw.push(Op::Norm(a));
                        let zero = rw.zero();
                        let at0 = rw.push(Op::Cmp(Cmp::Eq, n, zero));
                        D::Is(rw.push(Op::Select(at0, zero, t)))
                    }
                    other => other,
                };
                rw.add(left, right, false)
            }
            Op::Func(f, a) => {
                let da = d(a);
                match f {
                    Func::Exp => rw.mul(da, me),
                    Func::Log => rw.div(da, a),
                    Func::Sqrt => {
                        let two = rw.push(Op::Scale(me, 2.0));
                        rw.div(da, two)
                    }
                    Func::Sin | Func::Cos | Func::Sinh | Func::Cosh => {
                        if matches!(da, D::Zero | D::Bad(_)) {
                            da
                        } else {
                            let other = match f {
                                Func::Sin => Func::Cos,
                                Func::Cos => Func::Sin,
                                Func::Sinh => Func::Cosh,
                                _ => Func::Sinh,
                            };
                            let g = rw.push(Op::Func(other, a));
                            let t = rw.mul(da, g);
                            if f == Func::Cos {
                                rw.neg(t)
                            } else {
                                t
                            }
                        }
                    }
                    // tan' = 1 + tan², tanh' = 1 − tanh².
                    Func::Tan | Func::Tanh => {
                        if matches!(da, D::Zero | D::Bad(_)) {
                            da
                        } else {
                            let sq = rw.push(Op::Sqr(me));
                            let one = rw.push(Op::Const(1.0, 0.0));
                            let g = rw.push(if f == Func::Tan {
                                Op::Add(one, sq)
                            } else {
                                Op::Sub(one, sq)
                            });
                            rw.mul(da, g)
                        }
                    }
                    Func::SinSmall | Func::SinhSmall | Func::Expm1 => {
                        D::Bad("an internal function")
                    }
                }
            }
            Op::Select(c, a, b) => match (d(a), d(b)) {
                (D::Bad(w), _) | (_, D::Bad(w)) => D::Bad(w),
                (D::Zero, D::Zero) => D::Zero,
                (da, db) => {
                    let va = match da {
                        D::Is(v) => v,
                        _ => rw.zero(),
                    };
                    let vb = match db {
                        D::Is(v) => v,
                        _ => rw.zero(),
                    };
                    D::Is(rw.push(Op::Select(c, va, vb)))
                }
            },
            Op::Conj(a) | Op::AbsRe(a) | Op::AbsIm(a) | Op::Re(a) | Op::Im(a) | Op::Norm(a) => {
                match d(a) {
                    D::Zero => D::Zero,
                    D::Bad(w) => D::Bad(w),
                    D::Is(_) => D::Bad(match *op {
                        Op::Conj(_) => "conj",
                        Op::AbsRe(_) | Op::AbsIm(_) => "an abs fold",
                        Op::Re(_) | Op::Im(_) => "a real or imaginary part",
                        _ => "|z|",
                    }),
                }
            }
            Op::Delta
            | Op::DeltaC
            | Op::DiffAbsRe(..)
            | Op::DiffAbsIm(..)
            | Op::DiffTanh(..)
            | Op::DiffTan(..)
            | Op::DiffLog(..)
            | Op::DiffSqrt(..)
            | Op::DiffPow(..) => D::Bad("an already perturbed program"),
        };
        ds.push(out);
    }
    ds
}

/// The programs, the init section last ([`Formula::program`]'s numbering), and for each whether it
/// is the init section.
fn programs(formula: &Formula) -> Vec<(&Program, bool)> {
    let mut v: Vec<(&Program, bool)> = formula.phases().iter().map(|p| (p, false)).collect();
    if let Some(init) = formula.init() {
        v.push((init, true));
    }
    v
}

/// The formula with its derivative carried ([`dz_var`] and the module's table), for a Julia view
/// (`julia`: the pixel is `z₀`, `c` fixed) or the parameter plane (`z₀` fixed, the pixel is `c`).
pub fn with_derivative(formula: &Formula, julia: bool) -> Result<Formula, NotDifferentiable> {
    let v = formula.vars();
    let n = usize::from(v);
    let (dz_v, dzp_v) = (2 * v, 2 * v + 1);
    // `c`'s derivative, and `z₀`'s (the init section's z, or the first step's without one).
    let one = |rw: &mut Rw| D::Is(rw.push(Op::Const(1.0, 0.0)));
    // Which variables vary with the pixel, and which do but have no derivative: grown together
    // until no pass changes them (each only grows, so at most 2V + 1 passes).
    let mut varies = vec![false; n];
    let mut bad: Vec<Option<&'static str>> = vec![None; n];
    let inputs = |rw: &mut Rw, init: bool, varies: &[bool], bad: &[Option<&'static str>]| {
        let dc = if julia { D::Zero } else { one(rw) };
        let (dz, dzp) = if init {
            (if julia { one(rw) } else { D::Zero }, D::Zero)
        } else {
            (
                D::Is(rw.push(Op::Var(dz_v))),
                D::Is(rw.push(Op::Var(dzp_v))),
            )
        };
        // The init section starts from every variable 0: none has a derivative yet.
        let vars = (0..n)
            .map(|j| match (init, bad[j], varies[j]) {
                (true, ..) => D::Zero,
                (false, Some(w), _) => D::Bad(w),
                (false, None, true) => D::Is(rw.push(Op::Var(v + j as u16))),
                (false, None, false) => D::Zero,
            })
            .collect();
        Inputs { dz, dzp, dc, vars }
    };
    loop {
        let mut changed = false;
        for (prog, init) in programs(formula) {
            let mut rw = Rw {
                out: Builder::new(),
                zero: None,
            };
            let ds = derive(prog, &mut rw, |rw| inputs(rw, init, &varies, &bad));
            for &(j, val) in prog.vars() {
                let j = usize::from(j);
                match ds[val.index()] {
                    D::Zero => {}
                    D::Is(_) => {
                        if !varies[j] {
                            varies[j] = true;
                            changed = true;
                        }
                    }
                    D::Bad(w) => {
                        if bad[j].is_none() {
                            bad[j] = Some(w);
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    let build = |prog: &Program, init: bool| -> Result<Program, NotDifferentiable> {
        let mut rw = Rw {
            out: Builder::new(),
            zero: None,
        };
        let ds = derive(prog, &mut rw, |rw| inputs(rw, init, &varies, &bad));
        let mut sets: Vec<(u16, Val)> = prog.vars().to_vec();
        for &(j, val) in prog.vars() {
            if bad[usize::from(j)].is_none() {
                if let D::Is(d) = ds[val.index()] {
                    sets.push((v + j, d));
                }
            }
        }
        let dz = match ds[prog.out().index()] {
            D::Is(d) => d,
            D::Zero => rw.zero(),
            D::Bad(w) => return Err(NotDifferentiable(w)),
        };
        // The step before's dz: the value `dz` held when this step read it (0 after the init).
        let dzp = if init {
            rw.zero()
        } else {
            rw.push(Op::Var(dz_v))
        };
        sets.push((dz_v, dz));
        sets.push((dzp_v, dzp));
        let mut p = rw
            .out
            .finish(prog.out())
            .expect("copied in order")
            .with_vars(sets)
            .expect("values of the program");
        if let Some(c) = prog.cond() {
            p = p.with_cond(c).expect("a value of the program");
        }
        Ok(p.without_dead_code())
    };
    let phases = formula
        .phases()
        .iter()
        .map(|p| build(p, false))
        .collect::<Result<Vec<_>, _>>()?;
    // Without an init section, one that only starts the derivative: z₀ as it is, dz₀ = 1 in a
    // Julia view (z₀ is the pixel), else 0.
    let init = match formula.init() {
        Some(p) => build(p, true)?,
        None => {
            let mut b = Builder::new();
            let z = b.push(Op::Z);
            let dz0 = b.push(Op::Const(if julia { 1.0 } else { 0.0 }, 0.0));
            let zero = b.push(Op::Const(0.0, 0.0));
            b.finish(z)
                .expect("three leaves")
                .with_vars(vec![(dz_v, dz0), (dzp_v, zero)])
                .expect("values of the program")
        }
    };
    let out = Formula::new(phases)
        .expect("one phase per phase")
        .with_sections(2 * v + 2, Some(init));
    Ok(out.expect("every variable below 2V + 2"))
}

/// The distance estimate of an orbit a formula's own test stopped, from the last step `z_n −
/// z_{n−1}` and its derivative's change `dz_n − dz_{n−1}`: `v·|ln v| / |dz_n − dz_{n−1}|` with `v =
/// |z_n − z_{n−1}|` (design/custom-formulas.md §12 item 4). `None` where it has no value (no step,
/// or no change in the derivative).
pub fn settled_distance(step: (f64, f64), dstep: (f64, f64)) -> Option<f64> {
    let v = step.0.hypot(step.1);
    let dv = dstep.0.hypot(dstep.1);
    if !(v > 0.0 && v < 1.0 && dv > 0.0) {
        return None;
    }
    let d = v * v.ln().abs() / dv;
    d.is_finite().then_some(d)
}

#[cfg(test)]
#[path = "../../tests/unit/ir/deriv/tests.rs"]
mod tests;
