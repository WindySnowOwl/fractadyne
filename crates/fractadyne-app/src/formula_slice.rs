//! A custom formula's slice (`fractadyne_core::ir::slice`, design/custom-formulas.md §4.9): what it
//! tilts, how steeply, and the `c` its plane goes through, to every digit. One line of text holds
//! one, and sessions, view files, tours and the formula library all store that line.

use fractadyne_core::ir::parse::MAX_PARAMS;
use fractadyne_core::ir::slice::{self, Axis, NotSliceable};
use fractadyne_core::BigFloat;

/// The bits the `f64` offset is worked out in, before it is rounded.
const ROW_BITS: usize = 192;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slice {
    pub(crate) axis: Axis,
    pub(crate) slope: (f64, f64),
    /// The `c` where the tilted thing has its own value: the parameter's, or `start`. At depth its
    /// digits past `f64` matter: another anchor 1e-20 away is another picture at 1e20x.
    ///
    /// ⛔Decimal numbers as TEXT, read to as many bits as each use needs ([`Self::offset`]), never
    /// kept as a `BigFloat`. One read from "0.1" holds 64 bits, 1e-21 off; and one printed and read
    /// back is neither the same number nor as short, so every save moved the plane and grew the line.
    pub(crate) anchor: [String; 2],
    /// Where orbits start at the anchor, for a tilted start; 0 for a parameter.
    pub(crate) start: (f64, f64),
}

impl Slice {
    /// The value the tilted thing has at the anchor.
    pub(crate) fn value(&self, params: &[(f64, f64)]) -> (f64, f64) {
        match self.axis {
            Axis::Param(k) => params.get(k as usize).copied().unwrap_or_default(),
            Axis::Start => self.start,
        }
    }

    /// The offset of its plane, to `p` bits (`slice::offset`).
    pub(crate) fn offset(&self, params: &[(f64, f64)], p: usize) -> [BigFloat; 2] {
        // Every anchor was checked to be a number ([`anchor_number`]).
        let [x, y] = [0, 1].map(|i| fractadyne_core::parse_bf_prec(&self.anchor[i], p).unwrap_or_else(|| BigFloat::from_f64(0.0, p)));
        slice::offset(self.value(params), self.slope, [&x, &y], p)
    }

    /// Every parameter the sliced formula reads: `params`, then the slope and the offset. `flat`: both
    /// 0, where nothing may be tilted.
    pub(crate) fn rows(&self, params: &[(f64, f64)], flat: bool) -> Vec<(f64, f64)> {
        let mut rows = params.to_vec();
        rows.resize(MAX_PARAMS, (0.0, 0.0));
        if flat {
            rows.extend([(0.0, 0.0); 2]);
        } else {
            let [re, im] = self.offset(params, ROW_BITS);
            rows.extend([self.slope, (fractadyne_core::to_f64(&re), fractadyne_core::to_f64(&im))]);
        }
        rows
    }

    /// The value the tilted thing has at `c`, in `f64` (for an orbit drawn over the picture).
    pub(crate) fn at(&self, params: &[(f64, f64)], c: (f64, f64)) -> (f64, f64) {
        let (v, t) = (self.value(params), self.slope);
        let [x, y] = [0, 1].map(|i| self.anchor[i].parse::<f64>().unwrap_or(0.0));
        let d = (c.0 - x, c.1 - y);
        (v.0 + t.0 * d.0 - t.1 * d.1, v.1 + t.0 * d.1 + t.1 * d.0)
    }

    /// A slice of slope 0 through `anchor`, and the start 0: what it draws is what `params` drew.
    pub(crate) fn flat(axis: Axis, anchor: [String; 2]) -> Self {
        Slice { axis, slope: (0.0, 0.0), anchor, start: (0.0, 0.0) }
    }

    /// The same plane by another point of it: anchored at `anchor`, with the value it has there. It
    /// gives the slice and the parameters. That value is rounded to `f64`, so a tilted plane moves by
    /// up to about 1e-16, which a deep view shows; one of slope 0 does not move at all.
    pub(crate) fn anchored(&self, params: &[(f64, f64)], anchor: [String; 2]) -> (Self, Vec<(f64, f64)>) {
        let (v, t) = (self.value(params), self.slope);
        let d = [0, 1].map(|i| anchor_difference(&anchor[i], &self.anchor[i]));
        let value = if t == (0.0, 0.0) { v } else { (v.0 + t.0 * d[0] - t.1 * d[1], v.1 + t.0 * d[1] + t.1 * d[0]) };
        let moved = Slice { anchor, ..self.clone() };
        moved.with_value(params, value)
    }

    /// The slice with `value` at its anchor, and the parameters that go with it: the value is a
    /// parameter's, or where orbits start.
    fn with_value(mut self, params: &[(f64, f64)], value: (f64, f64)) -> (Self, Vec<(f64, f64)>) {
        let mut params = params.to_vec();
        match self.axis {
            Axis::Param(k) => {
                if let Some(p) = params.get_mut(k as usize) {
                    *p = value;
                }
            }
            Axis::Start => self.start = value,
        }
        (self, params)
    }

    /// The plane through two points, each a `c` and the value there, anchored at the first; and the
    /// parameters that go with it. None where both have the same `c`: that plane does not move c (it
    /// is the Julia side, which Julia mode draws). None past what `f64` holds, too.
    pub(crate) fn through(
        axis: Axis,
        params: &[(f64, f64)],
        first: ([String; 2], (f64, f64)),
        second: ([String; 2], (f64, f64)),
    ) -> Option<(Self, Vec<(f64, f64)>)> {
        let d = [0, 1].map(|i| anchor_difference(&second.0[i], &first.0[i]));
        let v = (second.1 .0 - first.1 .0, second.1 .1 - first.1 .1);
        // Scaled first, so that points 1e-200 apart do not square to 0.
        let scale = d[0].abs().max(d[1].abs());
        if scale == 0.0 || !scale.is_finite() {
            return None;
        }
        let (x, y) = (d[0] / scale, d[1] / scale);
        let m = (x * x + y * y) * scale;
        let slope = ((v.0 * x + v.1 * y) / m, (v.1 * x - v.0 * y) / m);
        (slope.0.is_finite() && slope.1.is_finite())
            .then(|| Slice { axis, slope, anchor: first.0, start: (0.0, 0.0) }.with_value(params, first.1))
    }

    /// One line: what is tilted, the slope, the anchor and, for a start, where orbits start there.
    /// `p1;0.5,0.0;-0.75,0.1` or `start;0.5,0.0;0.0,0.0;0.1,0.0`.
    pub(crate) fn line(&self) -> String {
        let [x, y] = &self.anchor;
        let mut s = format!("{};{:?},{:?};{x},{y}", axis_word(self.axis), self.slope.0, self.slope.1);
        if self.axis == Axis::Start {
            s.push_str(&format!(";{:?},{:?}", self.start.0, self.start.1));
        }
        s
    }

    /// What a file gives: none where `text` is empty, else [`Self::parse`].
    pub(crate) fn from_text(text: &str) -> Result<Option<Self>, String> {
        if text.trim().is_empty() { Ok(None) } else { Self::parse(text).map(Some) }
    }

    /// The inverse of [`Self::line`]. The error is a sentence for the user.
    pub(crate) fn parse(line: &str) -> Result<Self, String> {
        let bad = || format!("the slice \"{}\" is not one this version reads", clipped(line));
        let fields: Vec<&str> = line.trim().split(';').map(str::trim).collect();
        let axis = axis_of(fields.first().ok_or_else(bad)?).ok_or_else(bad)?;
        if fields.len() != if axis == Axis::Start { 4 } else { 3 } {
            return Err(bad());
        }
        let pair = |s: &str| {
            let (re, im) = s.split_once(',')?;
            let (re, im): (f64, f64) = (re.trim().parse().ok()?, im.trim().parse().ok()?);
            (re.is_finite() && im.is_finite()).then_some((re, im))
        };
        let (x, y) = fields[2].split_once(',').ok_or_else(bad)?;
        Ok(Slice {
            axis,
            slope: pair(fields[1]).ok_or_else(bad)?,
            anchor: [anchor_number(x).ok_or_else(bad)?, anchor_number(y).ok_or_else(bad)?],
            start: match fields.get(3) {
                Some(s) => pair(s).ok_or_else(bad)?,
                None => (0.0, 0.0),
            },
        })
    }
}

/// `a − b` for two numbers of anchors, in `f64`: taken in bignum, as they may agree in every digit an
/// `f64` has and still not be the same.
fn anchor_difference(a: &str, b: &str) -> f64 {
    // As many bits as the longer of them has digits for, and room for a small difference.
    let p = 256 + 4 * a.len().max(b.len());
    let read = |s: &str| fractadyne_core::parse_bf_prec(s, p);
    match (read(a), read(b)) {
        (Some(a), Some(b)) => fractadyne_core::to_f64(&fractadyne_core::bf_sub(&a, &b, p)),
        _ => 0.0,
    }
}

/// One number of an anchor, as typed, without the spaces around it: a plain decimal number (not an
/// expression, which would give another value at another precision) whose `f64` is finite.
pub(crate) fn anchor_number(text: &str) -> Option<String> {
    let t = text.trim();
    (fractadyne_core::is_decimal_literal(t) && t.parse::<f64>().is_ok_and(f64::is_finite) && fractadyne_core::parse_bf(t).is_some())
        .then(|| t.to_string())
}

/// `p1` to `p5`, or `start`: how a slice's line names what it tilts.
fn axis_word(axis: Axis) -> String {
    match axis {
        Axis::Param(k) => format!("p{}", k + 1),
        Axis::Start => "start".into(),
    }
}

fn axis_of(word: &str) -> Option<Axis> {
    if word == "start" {
        return Some(Axis::Start);
    }
    (0..MAX_PARAMS as u16).map(Axis::Param).find(|a| axis_word(*a) == word)
}

/// At most 60 characters of a line from a file, for a message.
fn clipped(line: &str) -> String {
    let mut s: String = line.chars().take(60).collect();
    if s.len() < line.len() {
        s.push('…');
    }
    s
}

/// Why `axis` cannot be tilted, for the user.
pub(crate) fn why_not(why: NotSliceable) -> String {
    match why {
        NotSliceable::Unused => tr!(formula_slice_unused),
        NotSliceable::OwnStart => tr!(formula_slice_own_start),
    }
}

#[cfg(test)]
#[path = "../tests/unit/formula_slice/tests.rs"]
mod tests;
