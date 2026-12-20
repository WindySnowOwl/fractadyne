//! The attracting cycle an orbit trap can be placed on (coloring plan F4, part 2).
//!
//! Inside a hyperbolic component of `z^d + c` every orbit settles onto the component's attracting
//! cycle, so the trap measures the inside only by how near that cycle it passes. The trap-shape study
//! (2026-11-13) found the inside's spread of trap values 0.4 to 0.9 with the trap far from the cycle
//! and 9 to 15 with its outline on or through it, whatever the shape; at the edge of the period-2
//! bulb the point trap at the origin draws the inside one color and on the cycle a field of rays.
//!
//! Two ways to the cycle: [`attracting_cycle`] iterates the critical point in f64 from `c` (a view
//! whose center f64 holds, and every Julia view, whose `c` is f64); [`cycle_of_orbit`] reads it off
//! a reference orbit's samples (deeper views, where f64 cannot hold `c`, but the reference was
//! iterated at the view's precision).

/// An attracting cycle of `z^d + c`: its points in orbit order (each the image of the one before),
/// starting from the one nearest the critical point 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Cycle {
    pub points: Vec<[f64; 2]>,
    /// log2 of the multiplier's modulus, `|∏ f'(z_k)|`: below 0 for an attracting cycle, −∞ for a
    /// superattracting one (through 0).
    pub log2_multiplier: f64,
}

impl Cycle {
    pub fn period(&self) -> usize {
        self.points.len()
    }

    /// The multiplier `∏ f'(z_k) = ∏ d·z_k^(d−1)` over the cycle, complex (its modulus is
    /// `2^log2_multiplier`), for `z^d + c`.
    pub fn multiplier(&self, d: u32) -> [f64; 2] {
        let d = d.max(2);
        self.points.iter().fold([1.0, 0.0], |m, &z| {
            let zp = pow(z, d - 1);
            mul(m, [f64::from(d) * zp[0], f64::from(d) * zp[1]])
        })
    }
}

/// The disk the basins' count is read in (coloring plan D4), about the chosen cycle point for a cycle
/// that attracts linearly: its gauge, the same for a Julia view's cycle and the parameter plane's
/// model ([`basin_model_count`]).
pub const BASIN_EPS: f64 = 1.0e-3;

/// The parameter plane's basins count of a pixel whose own cycle has the multiplier `lambda`, for
/// `z^d + c` (coloring plan D4 point 4; the prototype is `local/research_notes/Fractal coloring
/// methods/prototype/planebasins`).
///
/// ⭐**To leading order the count is a function of the multiplier alone.** In coordinates scaled to
/// the component, the return map near the cycle member whose immediate basin holds the critical
/// point is `z^d + c'` about its fixed point `a`, `d·a^(d−1) = λ` (exactly, for the main cardioid),
/// and the orbit starts at the critical point, `e₀ = −a`. In `u = e/a` the map is
/// `u ← (λ/d)·u·Σ_{k=1..d} C(d,k)·u^(k−1)` from `u₀ = −1`. The count is the linear reading
/// `n + 1 + (ln|e_n| − ln ε)/(−ln|λ|)`, `ε` [`BASIN_EPS`], taken where the map is linear, with the
/// first Koenigs term (`ln|φ(e)| ≈ ln|e| + Re(((d−1)/2)·u/(1 − λ))`): the same at every later step,
/// and the exact count's limit. The prototype measured it against the exact count read off each
/// pixel's own orbit in those coordinates: the main cardioid 4.7e-6 (median), periods 2 to 18 about
/// 0.02, a period-159 minibrot 0.003. The shader's `basin_plane_count` is this in f32, stopping at
/// [`BASIN_MODEL_STOP_GPU`]. `None` for `|λ| ≥ 1` or a value that is not finite.
pub fn basin_model_count(lambda: [f64; 2], d: u32) -> Option<f64> {
    basin_model_count_at(lambda, d, 1.0e-9, true)
}

/// Where the shader stops: `|u| < BASIN_MODEL_STOP_GPU·|1 − λ|`, which the first Koenigs term
/// makes as good as a stop a million times deeper (the unit tests hold it to that).
pub const BASIN_MODEL_STOP_GPU: f64 = 1.0e-3;

/// [`basin_model_count`], read at `|u| < stop·|1 − λ|`, with or without the first Koenigs term.
pub(crate) fn basin_model_count_at(
    lambda: [f64; 2],
    d: u32,
    stop: f64,
    koenigs: bool,
) -> Option<f64> {
    let df = f64::from(d.max(2));
    let r = lambda[0].hypot(lambda[1]);
    if r.is_nan() || r >= 1.0 {
        return None;
    }
    let ln_eps = BASIN_EPS.ln();
    let ln_a = |ll: f64| (ll - df.ln()) / (df - 1.0);
    if r == 0.0 {
        return Some(0.0);
    }
    let ll = r.ln();
    // So superattracting that the first step lands deep in the linear regime (|u₁| = |λ|/d): the
    // reading there in closed form, which no underflow can reach.
    if r < BASIN_MODEL_CLOSED {
        return Some(2.0 + (ln_a(ll) + ll - df.ln() - ln_eps) / -ll);
    }
    let one_m = [1.0 - lambda[0], -lambda[1]];
    let stop2 = stop * stop * (one_m[0] * one_m[0] + one_m[1] * one_m[1]);
    let k = [lambda[0] / df, lambda[1] / df];
    let mut u = [-1.0f64, 0.0];
    let mut n = 0u64;
    while u[0] * u[0] + u[1] * u[1] >= stop2 && n < 100_000_000 {
        u = mul(k, mul(u, model_poly(u, d.max(2))));
        n += 1;
    }
    let den = one_m[0] * one_m[0] + one_m[1] * one_m[1];
    let corr = if koenigs {
        (u[0] * one_m[0] + u[1] * one_m[1]) / den * (df - 1.0) * 0.5
    } else {
        0.0
    };
    let lphi = ln_a(ll) + 0.5 * (u[0] * u[0] + u[1] * u[1]).ln() + corr;
    Some(n as f64 + 1.0 + (lphi - ln_eps) / -ll)
}

/// The radius of a disk about the cycle's first point that the period's map sends into a smaller copy
/// of itself, `q` times its radius, `q` halfway between `|λ|` and 1 (coloring plan D4 point 3, the
/// early stop): an orbit that comes inside it stays in the cycle's basin, so a pixel there is inside
/// and need not run to the iteration limit. ⭐`f^p(z) − a` is analytic, so over the disk its largest
/// modulus is on the edge (the maximum modulus principle): when 128 samples of the edge all land
/// within `q·r`, the disk does (to the samples' spacing), and by the Schwarz lemma every orbit in it
/// then closes in on the point by at least `q` a period. ⛔Not "into half of itself": one period of a
/// cycle with |λ| 0.97 shrinks any disk by only 0.97 (the first version found no radius there). From
/// `cap`, and at most a quarter of the way to the nearest other cycle point, halved until the samples
/// land, at most 30 times; `None` without one, or for a period past 4,096.
pub fn stop_radius(cycle: &Cycle, c: [f64; 2], d: u32, cap: f64) -> Option<f64> {
    let p = cycle.period();
    if p == 0 || p > 4096 {
        return None;
    }
    let d = d.max(2);
    let q = 0.5 * (1.0 + cycle.log2_multiplier.exp2().min(1.0));
    let a = cycle.points[0];
    let nearest = cycle.points[1..]
        .iter()
        .map(|q| abs(sub(*q, a)))
        .fold(f64::INFINITY, f64::min);
    let mut r = cap.min(0.25 * nearest);
    if !(r > 0.0 && r.is_finite()) {
        return None;
    }
    for _ in 0..30 {
        let holds = (0..128).all(|k| {
            let t = std::f64::consts::TAU * f64::from(k) / 128.0;
            let mut z = [a[0] + r * t.cos(), a[1] + r * t.sin()];
            for _ in 0..p {
                z = step(z, c, d);
            }
            abs(sub(z, a)) <= q * r
        });
        if holds {
            return Some(r);
        }
        r *= 0.5;
    }
    None
}

/// The interior distance estimate (coloring plan G1, §13) of a parameter `c` whose orbit settles onto
/// the attracting `cycle` of `z^d + c`: about how far `c` lies from the edge of its hyperbolic component
/// (within a factor of about 2, as a distance estimate is), in the units of `c`. Around one period from
/// the cycle's first point, with `f' = d·z^(d−1)` and `f'' = d(d−1)·z^(d−2)`:
/// `∂c∂z ← f''·∂z·∂c + f'·∂c∂z`, `∂z∂z ← f''·∂z² + f'·∂z∂z`, `∂c ← f'·∂c + 1`, `∂z ← f'·∂z` (`∂z`
/// last: the others read the one before; from ∂z = 1, the rest 0), then
/// `d = (1 − |λ|²) / |∂c∂z + ∂z∂z·∂c/(1 − λ)|` with λ = ∂z. `None` for a cycle that does not attract,
/// or where the denominator vanishes (Multibrot 3 to 5 at `c = 0`, where `f''` is 0 on the cycle too).
/// The GPU's twin is in D3's walk (`period_walk_direct`, `period_walk_pert`).
pub fn interior_distance(cycle: &Cycle, d: u32) -> Option<f64> {
    let d = d.max(2);
    let df = f64::from(d);
    let pow0 = |z: [f64; 2], n: u32| if n == 0 { [1.0, 0.0] } else { pow(z, n) };
    let scale = |a: [f64; 2], s: f64| [a[0] * s, a[1] * s];
    let add = |a: [f64; 2], b: [f64; 2]| [a[0] + b[0], a[1] + b[1]];
    let (mut dz, mut dc, mut dzdz, mut dcdz) = ([1.0, 0.0], [0.0, 0.0], [0.0, 0.0], [0.0, 0.0]);
    for &z in &cycle.points {
        let f1 = scale(pow0(z, d - 1), df);
        let f2 = scale(pow0(z, d - 2), df * (df - 1.0));
        dcdz = add(mul(f2, mul(dz, dc)), mul(f1, dcdz));
        dzdz = add(mul(f2, mul(dz, dz)), mul(f1, dzdz));
        dc = add(mul(f1, dc), [1.0, 0.0]);
        dz = mul(f1, dz);
    }
    let lam2 = dz[0] * dz[0] + dz[1] * dz[1];
    if cycle.points.is_empty() || lam2.is_nan() || lam2 >= 1.0 {
        return None;
    }
    // dc / (1 − λ)
    let om = [1.0 - dz[0], -dz[1]];
    let om2 = om[0] * om[0] + om[1] * om[1];
    let q = scale(mul(dc, [om[0], -om[1]]), 1.0 / om2);
    let den = abs(add(dcdz, mul(dzdz, q)));
    let dist = (1.0 - lam2) / den;
    (dist.is_finite() && dist > 0.0).then_some(dist)
}

/// Below this `|λ|` [`basin_model_count`] reads the first step in closed form.
pub const BASIN_MODEL_CLOSED: f64 = 1.0e-12;

/// `Σ_{k=1..d} C(d,k)·u^(k−1)`, so that `(1 + u)^d − 1 = u·model_poly(u, d)` without the
/// cancellation of the left side at a small `u`. Horner from the highest power.
fn model_poly(u: [f64; 2], d: u32) -> [f64; 2] {
    let mut p = [1.0, 0.0]; // C(d, d)
    let mut c = 1.0f64;
    for k in (1..d).rev() {
        // C(d, k) = C(d, k + 1)·(k + 1)/(d − k)
        c = c * f64::from(k + 1) / f64::from(d - k);
        let pu = mul(p, u);
        p = [pu[0] + c, pu[1]];
    }
    p
}

/// The longest period either finder looks for.
pub const MAX_PERIOD: usize = 1 << 16;

/// Two points of an orbit repeat when they are this close, relative to their size (or 1).
const REPEAT_TOL: f64 = 1.0e-10;

/// An orbit that reaches this `|z|²` has escaped (any degree's bailout is far below).
const ESCAPED2: f64 = 1.0e6;

fn mul(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn abs(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    abs(sub(a, b)) <= REPEAT_TOL * abs(a).max(1.0)
}

/// `z^d`.
fn pow(z: [f64; 2], d: u32) -> [f64; 2] {
    let mut w = z;
    for _ in 1..d {
        w = mul(w, z);
    }
    w
}

/// `z^d + c`.
fn step(z: [f64; 2], c: [f64; 2], d: u32) -> [f64; 2] {
    let w = pow(z, d);
    [w[0] + c[0], w[1] + c[1]]
}

/// `log2 |f'(z)|` = `log2 d + (d − 1) log2 |z|`; −∞ at 0.
fn log2_deriv(z: [f64; 2], d: u32) -> f64 {
    f64::from(d).log2() + f64::from(d - 1) * abs(z).log2()
}

/// `points` from the one nearest 0, with the multiplier; `None` unless it attracts.
fn finish(mut points: Vec<[f64; 2]>, d: u32) -> Option<Cycle> {
    if points.is_empty() {
        return None;
    }
    let log2_multiplier: f64 = points.iter().map(|&z| log2_deriv(z, d)).sum();
    if !(log2_multiplier < 0.0) {
        return None;
    }
    let first = (0..points.len()).min_by(|&i, &j| abs(points[i]).total_cmp(&abs(points[j]))).unwrap_or(0);
    points.rotate_left(first);
    Some(Cycle { points, log2_multiplier })
}

/// The smallest period `p` (up to `max_p`) with which `at(0)`, `at(p)` and `at(2p)` repeat, `at(k)`
/// being the orbit `k` steps back from its newest point.
fn settled_period(at: impl Fn(usize) -> [f64; 2], max_p: usize) -> Option<usize> {
    let z = at(0);
    (1..=max_p).find(|&p| near(z, at(p)) && near(at(p), at(2 * p)))
}

/// The attracting cycle of `z^d + c` that the critical orbit from 0 falls into, found in f64: up to
/// `max_iter` steps and periods up to `max_period`, the cycle point Newton-refined. `None` when the
/// orbit escapes, or has not repeated within the budget (a `c` outside the set whose orbit stays
/// bounded a long time, or a period beyond `max_period`), or the cycle does not attract. Near a
/// component's edge, where the orbit settles slowly, successive periods differ by about (1 − the
/// multiplier) times the distance left, so they repeat before the orbit arrives and Newton finishes.
pub fn attracting_cycle(c: [f64; 2], d: u32, max_iter: u32, max_period: usize) -> Option<Cycle> {
    let d = d.max(2);
    let max_period = max_period.clamp(1, MAX_PERIOD);
    let ring = 2 * max_period + 1;
    let mut hist = vec![[0.0f64; 2]; ring];
    let mut z = [0.0f64, 0.0];
    let mut check = 1024u32;
    for n in 1..=max_iter {
        z = step(z, c, d);
        if !(z[0] * z[0] + z[1] * z[1] <= ESCAPED2) {
            return None;
        }
        hist[n as usize % ring] = z;
        if n == check || n == max_iter {
            check = check.saturating_mul(4);
            let back = (n as usize).min(ring - 1);
            let at = |k: usize| hist[(n as usize + ring - k) % ring];
            if let Some(p) = settled_period(at, (back / 2).min(max_period)) {
                // Newton may land on another root of f^p(z) = z (near a component's edge the cycle
                // sits close to the repelling fixed point it budded from): only a true, closed,
                // attracting cycle of period p is taken; otherwise the orbit iterates on.
                if let Some(cyc) = true_cycle(refine(z, c, d, p), c, d, p) {
                    return Some(cyc);
                }
            }
        }
    }
    None
}

/// Newton on `f^p(z) − z`, from a point the orbit has settled near; the point unchanged where the
/// derivative over a long period leaves f64's range.
fn refine(mut z: [f64; 2], c: [f64; 2], d: u32, p: usize) -> [f64; 2] {
    for _ in 0..8 {
        let (mut w, mut dw) = (z, [1.0f64, 0.0]);
        for _ in 0..p {
            let dp = pow(w, d - 1);
            dw = mul([f64::from(d) * dp[0], f64::from(d) * dp[1]], dw);
            w = step(w, c, d);
        }
        let g = sub(w, z);
        let gp = [dw[0] - 1.0, dw[1]];
        let den = gp[0] * gp[0] + gp[1] * gp[1];
        if !(den.is_finite() && den > 0.0 && g[0].is_finite() && g[1].is_finite()) {
            return z;
        }
        // z ← z − g / g'
        let q = [(g[0] * gp[0] + g[1] * gp[1]) / den, (g[1] * gp[0] - g[0] * gp[1]) / den];
        let next = sub(z, q);
        let done = abs(q) <= 1.0e-15 * abs(z).max(1.0);
        z = next;
        if done {
            break;
        }
    }
    z
}

/// The cycle through `z` if it is one of period exactly `p` that closes and attracts.
fn true_cycle(z: [f64; 2], c: [f64; 2], d: u32, p: usize) -> Option<Cycle> {
    let points = cycle_from(z, c, d, p);
    let closes = near(step(points[p - 1], c, d), points[0]);
    let shorter = (1..p).filter(|q| p.is_multiple_of(*q)).any(|q| near(points[q], points[0]));
    if closes && !shorter { finish(points, d) } else { None }
}

/// The `p` points of the cycle through `z`, in orbit order.
fn cycle_from(z: [f64; 2], c: [f64; 2], d: u32, p: usize) -> Vec<[f64; 2]> {
    let mut points = Vec::with_capacity(p);
    let mut w = z;
    for _ in 0..p {
        points.push(w);
        w = step(w, c, d);
    }
    points
}

/// The attracting cycle a reference orbit `z` (`Z_0 = 0`, `Z_1`, ...) settled on, for `z^d + c`.
/// `closes`: the period where the orbit closed on itself (a reference built to its nucleus, whose
/// samples end at `Z_period ≈ 0`): the cycle is then `Z_0..Z_period`, superattracting. Otherwise
/// the orbit's last points must repeat with some period up to `max_period`, twice over. `None` for
/// an orbit that did neither (it escaped, or had not settled).
pub fn cycle_of_orbit(z: &[[f64; 2]], closes: Option<usize>, d: u32, max_period: usize) -> Option<Cycle> {
    let d = d.max(2);
    if let Some(p) = closes.filter(|&p| p >= 1 && p < z.len()) {
        return finish(z[..p].to_vec(), d);
    }
    let n = z.len().checked_sub(1)?;
    if !(abs(z[n]).powi(2) <= ESCAPED2) {
        return None;
    }
    let p = settled_period(|k| z[n - k], (n / 2).min(max_period.clamp(1, MAX_PERIOD)))?;
    finish(z[n + 1 - p..=n].to_vec(), d)
}

/// [`cycle_of_orbit`] for a reference orbit as it is stored (`orbit`, the first `orbit_len` packed
/// samples, decoded by [`crate::sample_xy`], extended-range dips included) with the build's tail: an
/// escaped orbit has no cycle; one that closed at its period ([`crate::OrbitPeriod`]) is the cycle
/// through its nucleus; else its last points must repeat.
pub fn cycle_of_reference(orbit: &[[f32; 4]], orbit_len: u32, tail: Option<&crate::OrbitTail>, d: u32) -> Option<Cycle> {
    if tail.is_some_and(|t| t.escaped) {
        return None;
    }
    let len = (orbit_len as usize).min(orbit.len());
    let z: Vec<[f64; 2]> = orbit[..len]
        .iter()
        .map(|s| {
            let (x, y) = crate::sample_xy(s);
            [x, y]
        })
        .collect();
    let closes = tail.and_then(|t| t.period.as_ref()).map(|p| p.period as usize);
    cycle_of_orbit(&z, closes, d, MAX_PERIOD)
}

#[cfg(test)]
#[path = "../tests/unit/cycle/tests.rs"]
mod tests;
