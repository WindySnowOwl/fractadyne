//! Arbitrary-precision (`astro_float::BigFloat`) helpers: fast `f64` conversion, decimal / KFR
//! parsing, precision-for-zoom, and the small bignum arithmetic used by the reference orbit and
//! viewport. The numeric leaf of the crate — depends only on `astro_float`.

use astro_float::{BigFloat, Consts, Radix, RoundingMode, Sign};

/// The extreme-depth precision self-consistency probes (`--validate-deep`, `--selftest`). Harness
/// code, filed under `src/harness/`, attached here for this module's private arithmetic and
/// re-exported, so every caller names it as before.
#[path = "harness/bignum/deep_checks.rs"]
mod deep_checks;
pub use deep_checks::*;

pub(crate) const RM: RoundingMode = RoundingMode::None;

/// Fast `BigFloat` → `f64` (correctly rounded). Replicates astro-float's internal
/// `to_f64` (which is test-only) from the public mantissa/exponent/sign accessors.
/// `Word` is `u64` on 64-bit targets; the most-significant word is the last one.
pub fn to_f64(bf: &BigFloat) -> f64 {
    let digits = match bf.mantissa_digits() {
        Some(d) if !d.is_empty() => d,
        _ => return 0.0,
    };
    let exp = match bf.exponent() {
        Some(e) => e as i64,
        None => return 0.0,
    };
    let neg = matches!(bf.sign(), Some(Sign::Neg));
    let mantissa = *digits.last().unwrap(); // top 64 bits (normalized MSW)
    if mantissa == 0 {
        return 0.0;
    }
    let mut e: i64 = exp + 1023;
    let mut ret: u64 = 0;
    if e >= 2047 {
        if neg {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    } else if e <= 0 {
        let shift = -e;
        if shift < 52 {
            ret |= mantissa >> (shift as u64 + 12);
            if neg {
                ret |= 0x8000_0000_0000_0000u64;
            }
            f64::from_bits(ret)
        } else {
            0.0
        }
    } else {
        let m = mantissa << 1;
        e -= 1;
        if neg {
            ret |= 1;
        }
        ret <<= 11;
        ret |= e as u64;
        ret <<= 52;
        ret |= m >> 12;
        f64::from_bits(ret)
    }
}

/// `BigFloat` → extended-range [`FloatExp`] (top 53 bits of the mantissa, full exponent).
/// Unlike [`to_f64`] this never under/overflows: a 1e-4000 candidate offset or a 1e-71
/// near-nucleus orbit dip keeps its true magnitude. Reads the normalized top mantissa word
/// directly (value = `0.MSW… × 2^exp`), so it costs the same as `to_f64` — no bignum clone.
pub(crate) fn bf_to_floatexp(b: &BigFloat) -> crate::floatexp::FloatExp {
    use crate::floatexp::FloatExp;
    let digits = match b.mantissa_digits() {
        Some(d) if !d.is_empty() => d,
        _ => return FloatExp::ZERO,
    };
    // ⚠`exponent()` is `Some(0)` for ZERO — zero is detected by the mantissa, never the exponent.
    let exp = match b.exponent() {
        Some(e) => e,
        None => return FloatExp::ZERO,
    };
    let msw = *digits.last().unwrap();
    if msw == 0 {
        return FloatExp::ZERO;
    }
    let m = (msw as f64) / 18446744073709551616.0; // ÷2^64 — m ∈ [0.5, 1)
    let m = if matches!(b.sign(), Some(Sign::Neg)) { -m } else { m };
    FloatExp::new(m, exp)
}

/// Full-precision decimal string of a `BigFloat` (for export metadata).
pub fn to_decimal_string(bf: &BigFloat) -> String {
    bf.to_string()
}

/// `log₂|v|`, valid across the whole `BigFloat` exponent range — where [`to_f64`] would
/// saturate to `0` or `∞`. `-∞` for zero.
///
/// astro-float stores `v = mantissa · 2^exponent` with the mantissa normalized to `[0.5, 1)`,
/// so the most-significant word alone fixes the fractional part of the log to well past `f64`
/// resolution. Needed wherever a quantity is astronomically large or small by construction —
/// the minibrot size estimate, whose value at depth is ~`2^-3322` and beyond.
pub fn log2_abs(v: &BigFloat) -> f64 {
    let (Some(e), Some(d)) = (v.exponent(), v.mantissa_digits()) else {
        return f64::NEG_INFINITY;
    };
    let Some(&msw) = d.last() else {
        return f64::NEG_INFINITY;
    };
    if msw == 0 {
        return f64::NEG_INFINITY;
    }
    let word_bits = (core::mem::size_of_val(&msw) * 8) as i32;
    e as f64 + ((msw as f64) / 2f64.powi(word_bits)).log2()
}

/// `arg(x + iy)` in radians, across the whole exponent range. Uses the ratio `y/x` (safe at any
/// scale — `BigFloat` division can't overflow the way squaring the components could), then fixes
/// the quadrant from the signs.
pub fn arg_bf(x: &BigFloat, y: &BigFloat, p: usize) -> f64 {
    use core::f64::consts::{FRAC_PI_2, PI};
    let y_neg = matches!(y.sign(), Some(Sign::Neg));
    if x.is_zero() {
        return if y_neg { -FRAC_PI_2 } else { FRAC_PI_2 };
    }
    // |y/x| may overflow f64 → atan(±∞) = ±π/2, which is the right answer anyway.
    let t = to_f64(&y.div(x, p, RM)).atan();
    if matches!(x.sign(), Some(Sign::Neg)) {
        if y_neg {
            t - PI
        } else {
            t + PI
        }
    } else {
        t
    }
}

/// Parse a decimal string back to a `BigFloat` (round-trips `to_decimal_string`), or an exact
/// rational expression like `-3/4`. Rejects non-finite results (NaN / ±∞) so a malformed or
/// out-of-range coordinate can't slip through — callers treat `None` as "invalid input".
///
/// Uses the default working precision for rational arithmetic; a caller that knows the target
/// zoom should use [`parse_bf_prec`] so an inexact rational (e.g. `37/100`) carries enough
/// digits for the depth it's about to be viewed at.
pub fn parse_bf(s: &str) -> Option<BigFloat> {
    parse_bf_prec(s, 0)
}

/// Is the whole string a well-formed decimal literal (`[+-]?digits[.digits][eE[+-]digits]`)?
///
/// Two jobs. It routes plain coordinates down the verbatim `FromStr` path, which preserves every
/// digit of a pasted deep-zoom center (see `deep_roundtrip_bits`) — and it is the *validation*
/// `FromStr` doesn't do: astro-float happily parses `"1 2"` as `1`, silently dropping the rest of
/// what the user typed. A coordinate must never be half-read.
///
/// ⭐Also the test the app uses to decide whether a coordinate is worth PRESERVING as an
/// expression: a plain decimal cannot gain precision when re-parsed (its digits are all there is),
/// so only a NON-literal — a rational or a function/constant expression — is re-derivable to a
/// deeper zoom's precision, and only that is stored alongside the resolved center.
pub fn is_decimal_literal(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    if matches!(b.get(i), Some(b'+') | Some(b'-')) {
        i += 1;
    }
    let mut saw_digit = false;
    while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
        saw_digit = true;
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
            saw_digit = true;
            i += 1;
        }
    }
    if !saw_digit {
        return false;
    }
    if matches!(b.get(i), Some(c) if c | 32 == b'e') {
        i += 1;
        if matches!(b.get(i), Some(b'+') | Some(b'-')) {
            i += 1;
        }
        let ds = i;
        while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
            i += 1;
        }
        if i == ds {
            return false; // "1e" — an exponent marker with no exponent
        }
    }
    i == b.len()
}

mod expr;
pub use expr::*;

mod locations;
pub use locations::*;

/// Mantissa bits needed to position sub-pixel at the given magnification (+ guard).
///
/// Note: `mag` is `f64`, so this saturates near `1e308×` (and the viewport's `f64`
/// `units_per_pixel` is the actual render-depth ceiling). To reason about precision past
/// that — e.g. for extreme-depth *arithmetic* validation — use [`precision_for_octaves`].
pub fn precision_for_magnification(mag: f64) -> usize {
    let octaves = mag.max(1.0).log2().ceil() as usize;
    (octaves + 64).max(64)
}

/// Mantissa bits for a magnification of `2^octaves` (+ 64 guard bits). Unlike
/// [`precision_for_magnification`] this takes the octave count directly, so it stays valid
/// for magnifications far beyond `f64` range (e.g. `1e1000000×` ≈ 3.32M octaves → ~3.32M
/// bits) — used by the extreme-depth validation battery.
pub fn precision_for_octaves(octaves: u64) -> usize {
    (octaves as usize).saturating_add(64).max(64)
}

/// Leading base-2 bits of agreement between two `BigFloat`s: ≈ `−log₂(|a−b| / |b|)`.
/// Returns `p` when they match to the working precision (the difference rounds to zero).
fn agree_bits(a: &BigFloat, b: &BigFloat, p: usize) -> i64 {
    let diff = a.sub(b, p, RM);
    let ed = match diff.exponent() {
        Some(e) => e as i64,
        None => return p as i64, // difference is exactly zero → full agreement
    };
    let eb = b.exponent().map(|e| e as i64).unwrap_or(0);
    (eb - ed).max(0)
}

/// A full-mantissa interior point (inside the main cardioid, so it never escapes), seeded
/// by `√½` so every limb is populated — exercising real carries in the bignum multiply
/// rather than the sparse mantissas a dyadic point like `c = −0.5` would produce.
fn deep_test_point(p: usize) -> (BigFloat, BigFloat) {
    let s = BigFloat::from_f64(0.5, p).sqrt(p, RM); // 0.70710678… (irrational ⇒ full mantissa)
    let cx = s
        .mul(&BigFloat::from_f64(0.3, p), p, RM)
        .sub(&BigFloat::from_f64(0.5, p), p, RM); // ≈ −0.288 (interior)
    let cy = s.mul(&BigFloat::from_f64(0.01, p), p, RM); // ≈ 0.0071
    (cx, cy)
}

fn iter_zsq_c(cx: &BigFloat, cy: &BigFloat, k: u32, p: usize) -> (BigFloat, BigFloat) {
    let mut zx = BigFloat::from_f64(0.0, p);
    let mut zy = BigFloat::from_f64(0.0, p);
    for _ in 0..k {
        let x2 = zx.mul(&zx, p, RM);
        let y2 = zy.mul(&zy, p, RM);
        let nzy = double_bf(&zx.mul(&zy, p, RM)).add(cy, p, RM);
        zx = x2.sub(&y2, p, RM).add(cx, p, RM);
        zy = nzy;
    }
    (zx, zy)
}

pub(crate) fn bf(v: f64, p: usize) -> BigFloat {
    BigFloat::from_f64(v, p)
}

/// Exact multiply-by-two via a base-2 exponent bump — far cheaper than the full bignum multiply
/// that was forming `2xy` every reference-orbit iteration. Exact (no rounding); zero stays zero.
pub(crate) fn double_bf(x: &BigFloat) -> BigFloat {
    let mut d = x.clone();
    if let Some(e) = d.exponent() {
        d.set_exponent(e + 1);
    }
    d
}

/// Multiply a bignum by a small non-negative integer via shift-and-add (doublings + adds) — much
/// cheaper than a full-precision multiply by a constant `BigFloat`. Used in the hot series-
/// approximation recurrence, whose factors (`d`, `C(d,2)`, `2·C(d,2)`, `C(d,3)`) are all small ints.
pub(crate) fn mul_u32_bf(x: &BigFloat, n: u32, p: usize) -> BigFloat {
    if n == 0 {
        return bf(0.0, p);
    }
    let mut acc: Option<BigFloat> = None;
    let mut base = x.clone(); // x · 2^k
    let mut k = n;
    loop {
        if k & 1 == 1 {
            acc = Some(match acc {
                Some(a) => a.add(&base, p, RM),
                None => base.clone(),
            });
        }
        k >>= 1;
        if k == 0 {
            break;
        }
        base = double_bf(&base);
    }
    acc.unwrap()
}

/// Linear interpolation between two `BigFloat`s at precision `p`: `a + (b − a)·t`.
pub fn lerp_bf(a: &BigFloat, b: &BigFloat, t: f64, p: usize) -> BigFloat {
    let f = bf(t, p);
    a.add(&b.sub(a, p, RM).mul(&f, p, RM), p, RM)
}

/// `a − b` at precision `p`. A thin wrapper so callers outside this crate (the app, computing the
/// offset of a view center from an anchor expression, and testing whether a center still sits
/// exactly on that anchor) can do coordinate arithmetic without importing astro-float's rounding
/// vocabulary — and get the same rounding the viewport's own center math uses.
pub fn bf_sub(a: &BigFloat, b: &BigFloat, p: usize) -> BigFloat {
    a.sub(b, p, RM)
}

/// `a + b` at precision `p`. Companion to [`bf_sub`], for reconstructing a center from an anchor
/// expression plus a saved offset.
pub fn bf_add(a: &BigFloat, b: &BigFloat, p: usize) -> BigFloat {
    a.add(b, p, RM)
}
