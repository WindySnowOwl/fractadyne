//! The sliders a custom formula asks for: comment lines in its own text, one for each number to set,
//!
//! ```text
//! ; @param p1 "Twist" 0 2 0.5
//! ; @param p1.im "Lean" -1 1
//! ```
//!
//! as a coloring hook's `// @param` lines (`COLORING-HOOKS.md`): the parameter, a name, the slider's
//! range, and its default (the range's middle when left out). `p1` is the parameter's real part, as
//! `p1.re` is, and `p1.im` its imaginary part.
//!
//! ⭐**A comment, so nothing else had to change.** A formula's text is its identity
//! (`custom_formula`), and it is what views, sessions, tours, the library, the clipboard and a Fractint
//! file carry, so its sliders go wherever it goes, and a build or program without them reads
//! the same formula. For the same reason a line that does not read is reported, never an error.
//!
//! The values are the formula's parameters (`CustomFormula::params`), kept where they always were.
//! A slider's range only limits how far it drags: a value outside it stays as typed or saved. Its
//! default is what a double-click gives back, and the value of a parameter given none.

use fractadyne_core::ir::parse::MAX_PARAMS;

/// Which part of a parameter a slider sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Re,
    Im,
}

/// One slider, as its line gives it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FormulaSlider {
    /// Which parameter: 0 for `p1`.
    pub(crate) param: usize,
    pub(crate) part: Part,
    /// The author's words, as written; `p1` or `p1.im` without any.
    pub(crate) name: String,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) default: f64,
}

/// Why a slider line does not read, for the dialog to say in its own language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// It names something other than `p1` to `p5`, with `.re`, `.im` or nothing after it.
    Parameter,
    /// The name's closing quote is missing.
    Quote,
    /// The range is not two finite numbers, the first below the second, and then at most a default.
    Range,
}

/// The text's slider lines: the sliders, in the order the parts are first named (a later line for
/// the same part replaces the earlier one, as a hook's does), and each line that does not read, by
/// its number from 1.
pub(crate) fn read(source: &str) -> (Vec<FormulaSlider>, Vec<(usize, Problem)>) {
    let (mut sliders, mut bad) = (Vec::<FormulaSlider>::new(), Vec::new());
    for (n, line) in source.lines().enumerate() {
        match read_line(line) {
            None => {}
            Some(Err(p)) => bad.push((n + 1, p)),
            Some(Ok(s)) => match sliders.iter_mut().find(|t| (t.param, t.part) == (s.param, s.part)) {
                Some(t) => *t = s,
                None => sliders.push(s),
            },
        }
    }
    (sliders, bad)
}

/// `line` as a slider line; `None` when it is not one (a comment that begins `@param`).
fn read_line(line: &str) -> Option<Result<FormulaSlider, Problem>> {
    let rest = line.trim_start().strip_prefix(';')?.trim_start().strip_prefix("@param")?;
    // `@parameter`, say, is some other word.
    if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    Some(read_spec(rest.trim()))
}

fn read_spec(rest: &str) -> Result<FormulaSlider, Problem> {
    let (which, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let (param, part) = part_of(which).ok_or(Problem::Parameter)?;
    let rest = rest.trim_start();
    // A name in quotes, or one word that is not a number; without one, the numbers follow at once.
    let number = |t: &str| t.parse::<f64>().ok().filter(|v| v.is_finite());
    let (name, rest) = match rest.strip_prefix('"') {
        Some(q) => {
            let close = q.find('"').ok_or(Problem::Quote)?;
            (&q[..close], &q[close + 1..])
        }
        None => match rest.split_once(char::is_whitespace).unwrap_or((rest, "")) {
            (w, _) if w.parse::<f64>().is_ok() => ("", rest),
            split => split,
        },
    };
    let nums: Vec<f64> = rest.split_whitespace().map(number).collect::<Option<_>>().ok_or(Problem::Range)?;
    let (min, max, default) = match nums[..] {
        [] => (0.0, 1.0, None),
        [min, max] => (min, max, None),
        [min, max, default] => (min, max, Some(default)),
        _ => return Err(Problem::Range),
    };
    // The span must be finite too: -1e308 to 1e308 is not a range a slider can step through.
    if !(min < max) || !(max - min).is_finite() {
        return Err(Problem::Range);
    }
    let name = match name.trim() {
        "" => part_name(param, part),
        n => n.to_string(),
    };
    Ok(FormulaSlider { param, part, name, min, max, default: default.unwrap_or(min + 0.5 * (max - min)).clamp(min, max) })
}

/// `p1`, `p1.re` or `p1.im`, to `p5`, in either case, as the formula language reads its names.
fn part_of(which: &str) -> Option<(usize, Part)> {
    let which = which.to_ascii_lowercase();
    let (p, part) = match which.split_once('.') {
        None | Some((_, "re")) => (which.split('.').next().unwrap_or(""), Part::Re),
        Some((p, "im")) => (p, Part::Im),
        Some(_) => return None,
    };
    (0..MAX_PARAMS).find(|i| p == format!("p{}", i + 1)).map(|i| (i, part))
}

/// The name of a part with no other: `p1`, or `p1.im`.
pub(crate) fn part_name(param: usize, part: Part) -> String {
    match part {
        Part::Re => format!("p{}", param + 1),
        Part::Im => format!("p{}.im", param + 1),
    }
}

/// The slider's line, as the dialog writes it. A quote in the name becomes `'`, and a line break a
/// space, so that the line reads back.
pub(crate) fn line(s: &FormulaSlider) -> String {
    let name: String = s.name.chars().map(|c| if c == '"' { '\'' } else if c.is_control() { ' ' } else { c }).collect();
    format!("; @param {} \"{}\" {} {} {}", part_name(s.param, s.part), name.trim(), s.min, s.max, s.default)
}

/// `source` with `s` as its line for that part: in place of every line it had for it, where the
/// first was, else as a new last line.
pub(crate) fn set(source: &str, s: &FormulaSlider) -> String {
    rewrite(source, s.param, s.part, Some(line(s)))
}

/// `source` without its lines for that part.
pub(crate) fn remove(source: &str, param: usize, part: Part) -> String {
    rewrite(source, param, part, None)
}

fn rewrite(source: &str, param: usize, part: Part, mut new: Option<String>) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in source.lines() {
        match read_line(l) {
            Some(Ok(s)) if (s.param, s.part) == (param, part) => out.extend(new.take()),
            _ => out.push(l.to_string()),
        }
    }
    out.extend(new);
    out.join("\n")
}

/// Each parameter's value when it is given none: its sliders' defaults, else 0.
pub(crate) fn defaults(source: &str) -> [(f64, f64); MAX_PARAMS] {
    let mut d = [(0.0, 0.0); MAX_PARAMS];
    for s in read(source).0 {
        match s.part {
            Part::Re => d[s.param].0 = s.default,
            Part::Im => d[s.param].1 = s.default,
        }
    }
    d
}

#[cfg(test)]
#[path = "../tests/unit/formula_sliders/tests.rs"]
mod tests;
