//! The orbit's precision schedule: the margin, the schedule's switch, `SchedState`, the fold Jacobian's bound, the trace, and `Schedule`.

use super::*;

/// Bits the schedule keeps above the need: the injected error stays 2^-112 under a pixel's own δz,
/// i.e. 64 bits under the finest sample a walk stores (the pick's 64-bit floatexp; the build's df32
/// is 48), so a stored sample has a ~2^-48 chance of a different last bit, never a different value.
pub const ORBIT_SCHED_MARGIN: f64 = 112.0;

static ORBIT_SCHEDULE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

thread_local! {
    static ORBIT_SCHEDULE_HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Turn the precision schedule on or off for every orbit built after (the app's `ORBIT_SCHEDULE`
/// tunable). An extension keeps the schedule its tail was built with.
pub fn set_orbit_schedule(on: bool) {
    ORBIT_SCHEDULE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Run `f` with the schedule forced on or off for builds on THIS thread: a test or an A/B in one
/// process, where flipping the process-wide switch would race every other thread.
pub fn with_orbit_schedule<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<bool>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ORBIT_SCHEDULE_HERE.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(ORBIT_SCHEDULE_HERE.with(|c| c.replace(Some(on))));
    f()
}

fn orbit_schedule_on() -> bool {
    ORBIT_SCHEDULE_HERE
        .with(|c| c.get())
        .unwrap_or_else(|| ORBIT_SCHEDULE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The schedule's state for the NEXT step: `dZ/dc` of the value about to be computed and the bits
/// it is computed at. Carried in [`OrbitTail`] so an extension is the fresh build's continuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchedState {
    pub d: CFloatExp,
    pub cur: u32,
    /// A Julia view's walk (design/precision-schedule.md P2): its pixels vary `Z_0`, so `d` is
    /// `dZ/dZ_0` and its recurrence has no `+ 1`.
    pub julia: bool,
    /// A fold family's walk (P3): the real 2×2 Jacobian `[[∂x/∂a, ∂x/∂b], [∂y/∂a, ∂y/∂b]]` (row-
    /// major) in place of the complex `d`, which is then unused (1).
    pub j: Option<[FloatExp; 4]>,
}

impl SchedState {
    /// The state before `Z_1` of a build at `p` bits (`dZ_1/dc = 1`, full precision), or `None`
    /// when the schedule is off or does not apply (not a `z^d + c` family from `Z_0 = 0`).
    pub(crate) fn fresh(p: usize, formula: u32, from_zero: bool) -> Option<SchedState> {
        let schedulable = formula_power(formula).is_some() || fold_kind(formula).is_some();
        (schedulable && from_zero && orbit_schedule_on()).then(|| SchedState {
            d: CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO },
            cur: (p.div_ceil(64) * 64) as u32,
            julia: false,
            // A fold's `Z_1 = fold(0) + c`: `dZ_1/dc` is the identity.
            j: fold_kind(formula).map(|_| MAT_ID),
        })
    }

    /// A Julia view's state before `Z_1`: the derivative is with respect to `Z_0` (`1` there), so
    /// `Z_1`'s is `d·Z_0^{d−1}`; full precision. `None` when the schedule is off or the family is
    /// not `z^d + c`.
    pub(crate) fn fresh_julia(p: usize, formula: u32, z0: CFloatExp) -> Option<SchedState> {
        if let Some((shape, d)) = fold_kind(formula) {
            return orbit_schedule_on().then(|| SchedState {
                d: CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO },
                cur: (p.div_ceil(64) * 64) as u32,
                julia: true,
                j: Some(fold_step_jacobian(shape, d, z0)),
            });
        }
        let d = formula_power(formula)?;
        orbit_schedule_on().then(|| {
            let mut zk = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
            for _ in 1..d {
                zk = zk * z0;
            }
            SchedState { d: zk.mul_f64(f64::from(d)), cur: (p.div_ceil(64) * 64) as u32, julia: true, j: None }
        })
    }
}

/// The 2×2 identity, row-major.
pub(crate) const MAT_ID: [FloatExp; 4] = [FloatExp { m: 1.0, e: 0 }, FloatExp::ZERO, FloatExp::ZERO, FloatExp { m: 1.0, e: 0 }];

/// A fold family's shape and power (design/precision-schedule.md P3): the power-2 originals and the
/// power families' fold shapes. `None` for the `z^d + c` families and everything else.
pub(crate) fn fold_kind(formula: u32) -> Option<(formula::Shape, u32)> {
    use formula::Shape;
    match formula {
        formula::TRICORN => Some((Shape::Tricorn, 2)),
        formula::BURNING_SHIP => Some((Shape::BurningShip, 2)),
        formula::CELTIC => Some((Shape::Celtic, 2)),
        formula::BUFFALO => Some((Shape::Buffalo, 2)),
        f => formula::family(f).filter(|(s, _)| *s != Shape::Multibrot),
    }
}

/// One fold step's Jacobian at `Z` (row-major, with respect to `(Re Z, Im Z)`): `F·P(u)·G`, where
/// `G` is the fold before the power (Burning Ship: `diag(sgn x, sgn y)`, so `u = |x| + i|y|`), `P`
/// the 2×2 of multiplying by `d·u^{d−1}`, and `F` the fold after (Tricorn `diag(1, −1)`, Celtic
/// `diag(sgn Re z^d, 1)`, Buffalo `diag(sgn Re z^d, sgn Im z^d)`). The power-2 Burning Ship folds
/// `Im(z²)` after the square instead — the same matrix, since `sgn(Im z²) = sgn x · sgn y`. Every
/// factor is a similarity or a reflection, so the product is a similarity of scale `|d·u^{d−1}|`.
/// The signs come from the floatexp `Z`: exact for `x`, `y`; for `z^d` they can only differ from the
/// bignum step's where that coordinate is within 2^-53 of zero, which the margin covers.
pub(crate) fn fold_step_jacobian(shape: formula::Shape, d: u32, z: CFloatExp) -> [FloatExp; 4] {
    use formula::Shape;
    let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
    let sgn = |v: FloatExp| if v.m < 0.0 { -1.0 } else { 1.0 };
    let (gx, gy) = if shape == Shape::BurningShip { (sgn(z.re), sgn(z.im)) } else { (1.0, 1.0) };
    let u = CFloatExp { re: z.re.mul_f64(gx), im: z.im.mul_f64(gy) };
    let mut uk = one;
    for _ in 1..d {
        uk = uk * u;
    }
    let p = uk.mul_f64(f64::from(d)); // d·u^{d−1} = a + ib
    let (fx, fy) = match shape {
        Shape::Tricorn => (1.0, -1.0),
        Shape::Celtic | Shape::Buffalo => {
            let mut w = one;
            for _ in 0..d {
                w = w * z;
            }
            (sgn(w.re), if shape == Shape::Buffalo { sgn(w.im) } else { 1.0 })
        }
        Shape::BurningShip | Shape::Multibrot => (1.0, 1.0),
    };
    // F·[[a, −b], [b, a]]·G
    [p.re.mul_f64(fx * gx), p.im.mul_f64(-fx * gy), p.im.mul_f64(fy * gx), p.re.mul_f64(fy * gy)]
}

/// `a·b` for row-major 2×2 floatexp matrices.
pub(crate) fn mat_mul(a: [FloatExp; 4], b: [FloatExp; 4]) -> [FloatExp; 4] {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3]]
}

/// A lower bound on `log2 σ_min(J)`, the least a rounding error is shrunk on its way back to the
/// parameter: `σ_min = |det J| / σ_max ≥ |det J| / ‖J‖_F`. A determinant that cancels (under 2^-40
/// of its two products) is not trusted: −∞, so the step runs at full precision.
pub(crate) fn log2_sigma_min(j: [FloatExp; 4]) -> f64 {
    let (p, q) = (j[0] * j[3], j[1] * j[2]);
    let det = (p - q).abs();
    let fro2 = j[0] * j[0] + j[1] * j[1] + j[2] * j[2] + j[3] * j[3];
    if det.m == 0.0 || det.lt((p.abs() + q.abs()).mul_f64(1.0e-12)) {
        return f64::NEG_INFINITY;
    }
    det.log2() - 0.5 * fro2.log2()
}

/// The schedule a fresh walk from `(z0x, z0y)` starts with: a Julia view's when `julia` (its
/// derivative with respect to `Z_0`), else a c-plane walk's from `Z_0 = 0` ([`SchedState::fresh`]).
pub(crate) fn start_sched(p: usize, formula: u32, z0x: &BigFloat, z0y: &BigFloat, julia: bool) -> Option<SchedState> {
    if julia {
        SchedState::fresh_julia(p, formula, CFloatExp { re: bf_to_floatexp(z0x), im: bf_to_floatexp(z0y) })
    } else {
        SchedState::fresh(p, formula, z0x.is_zero() && z0y.is_zero())
    }
}

/// One walk's schedule: [`SchedState`] plus what it is reckoned against. Inactive (`bits` = the
/// full precision, `advance` a no-op) without a state.
pub(crate) struct Schedule {
    st: Option<SchedState>,
    /// The family's power `d` (`z^d + c`; 2 for Mandelbrot; a fold family's own), which the
    /// derivative and the error term follow.
    power: u32,
    /// A fold family's shape (P3), whose 2×2 Jacobian the state then carries.
    fold: Option<formula::Shape>,
    full: u32,
    q: u32,
    cxf: f64,
    cyf: f64,
    /// Steps computed below full precision (diagnostics).
    pub(crate) reduced: u64,
    /// `FRACTADYNE_SCHED_TRACE=<dir>` only: every change of the step's bits, written to a CSV in
    /// `<dir>` when the walk ends (see [`SchedTrace`]).
    trace: Option<Box<SchedTrace>>,
}

/// Where a scheduled walk spends its time: one row per change of the step's bits (step index, new
/// bits, `log2|Z_n|`, `log2|dZ/dc|`, nanoseconds since the walk began), so the time at each
/// precision is the gap to the next row. Diagnostics only, and only when the variable is set: the
/// untraced walk pays one `Option` test per step.
struct SchedTrace {
    dir: std::path::PathBuf,
    t0: std::time::Instant,
    n: u64,
    rows: Vec<(u64, u32, f32, f32, u64)>,
}

fn sched_trace_dir() -> Option<&'static std::path::Path> {
    static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("FRACTADYNE_SCHED_TRACE").map(std::path::PathBuf::from))
        .as_deref()
}

impl Drop for Schedule {
    fn drop(&mut self) {
        let Some(t) = self.trace.take() else { return };
        // The pick scores ~100 short candidate walks; only a real build is worth a file.
        if t.n < 10_000 {
            return;
        }
        static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = t.dir.join(format!("sched-{}-{}-{seq}.csv", self.full, std::process::id()));
        let mut s = String::from("step,bits,log2_z,log2_d,ns\n");
        for (n, b, z, d, ns) in &t.rows {
            s.push_str(&format!("{n},{b},{z},{d},{ns}\n"));
        }
        s.push_str(&format!("{},{},,,{}\n", t.n, self.st.map_or(self.full, |st| st.cur), t.t0.elapsed().as_nanos()));
        let _ = std::fs::write(path, s);
    }
}

impl Schedule {
    /// For a walk of `formula` at `p` bits of the point `c` (its `f64` view, `crate::to_f64` of
    /// the carrier).
    pub(crate) fn new(p: usize, formula: u32, cxf: f64, cyf: f64, st: Option<SchedState>) -> Schedule {
        let full = (p.div_ceil(64) * 64) as u32;
        let trace = st.and_then(|st| {
            sched_trace_dir().map(|dir| {
                Box::new(SchedTrace {
                    dir: dir.to_path_buf(),
                    t0: std::time::Instant::now(),
                    n: 0,
                    rows: vec![(0, st.cur, f32::NAN, 0.0, 0)],
                })
            })
        });
        let fold = fold_kind(formula);
        let power = formula_power(formula).or(fold.map(|(_, d)| d)).unwrap_or(2);
        Schedule { st, power, fold: fold.map(|(s, _)| s), full, q: (full / 64 / 64 * 64).max(64), cxf, cyf, reduced: 0, trace }
    }

    pub(crate) fn active(&self) -> bool {
        self.st.is_some()
    }

    /// The bits the next value is computed at.
    pub(crate) fn bits(&self) -> u32 {
        self.st.map_or(self.full, |s| s.cur)
    }

    pub(crate) fn state(&self) -> Option<SchedState> {
        self.st
    }

    /// `Z_n` was just computed (its exact top bits `z` and `f64` view `xv, yv`): reckon `Z_{n+1}`.
    pub(crate) fn advance(&mut self, z: CFloatExp, xv: f64, yv: f64) {
        let Some(st) = self.st.as_mut() else { return };
        let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
        let r2 = xv * xv + yv * yv;
        // `dZ_{n+1}/dc = d·Z_n^{d−1}·dZ_n/dc + 1`, and the step's operands are `|Z_n|^d` (every
        // partial product of the power is rounded, but each one's error reaches the result scaled
        // to `|Z_n|^d`; their count, under `log2 d` bits, is inside the margin) against `|c|`.
        // Mandelbrot keeps its arithmetic exactly, so its schedule — and so its samples and
        // orbit blobs — are unchanged.
        // A Julia walk's derivative is `dZ/dZ_0`: the same product without the `+ 1`.
        let operands = if let (Some(j), Some(shape)) = (st.j, self.fold) {
            // A fold family (P3): the 2×2 Jacobian, `J' = J_step·J (+ I in the c plane)`.
            let mut a = mat_mul(fold_step_jacobian(shape, self.power, z), j);
            if !st.julia {
                a[0] = a[0] + FloatExp::from_f64(1.0);
                a[3] = a[3] + FloatExp::from_f64(1.0);
            }
            st.j = Some(a);
            r2.powf(f64::from(self.power) / 2.0)
        } else if self.power == 2 {
            st.d = if st.julia { (z * st.d).mul_f64(2.0) } else { (z * st.d).mul_f64(2.0) + one };
            r2
        } else {
            let mut zk = z; // Z^{d−1}
            for _ in 2..self.power {
                zk = zk * z;
            }
            let dz = (zk * st.d).mul_f64(f64::from(self.power));
            st.d = if st.julia { dz } else { dz + one };
            r2.powf(f64::from(self.power) / 2.0)
        };
        // ⛔The step's error is its OPERANDS' scale, not its result's: x², y² and their difference
        // are each rounded to the step's bits before `c` is added, so a near-return (Z_n² ≈ −c,
        // the result ~1e-71) still carries 2^-p·|c| of absolute error. Reckoned from |Z_{n+1}| the
        // first version gave such a step 64 bits — its f64 estimate canceled to 0 — and at the
        // 1.2e148 corpus center the orbit lost its dip at step 4,383 and escaped at 6,780 where it
        // survives 363,791.
        let scale = operands.max(self.cxf.hypot(self.cyf));
        let full = self.full as f64;
        // How much a rounding error shrinks on its way back to the parameter: `|dZ/dc|` (conformal),
        // or a fold Jacobian's least singular value.
        let contraction = match st.j {
            Some(j) => log2_sigma_min(j),
            None => st.d.abs().log2(),
        };
        let need = full + scale.log2() - contraction + ORBIT_SCHED_MARGIN;
        let target = if need.is_nan() || need >= full {
            self.full
        } else {
            ((need.max(64.0) / self.q as f64).ceil() as u32 * self.q).clamp(64, self.full)
        };
        if target > st.cur || target + self.q <= st.cur {
            if let Some(t) = self.trace.as_mut() {
                let ns = t.t0.elapsed().as_nanos() as u64;
                t.rows.push((t.n + 1, target, z.abs().log2() as f32, st.d.abs().log2() as f32, ns));
            }
            st.cur = target;
        }
        if let Some(t) = self.trace.as_mut() {
            t.n += 1;
        }
        self.reduced += u64::from(st.cur < self.full);
    }
}
