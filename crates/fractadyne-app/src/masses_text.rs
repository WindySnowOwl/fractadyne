//! The masses as text (design/masses.md §15, §17): a view file's and the session's `mass1` .. `mass4`,
//! `masses_falloff` and `masses_momentum` lines.
//!
//! ⛔**Every bit counts at depth** (design §3 rule 6, §10 item 3): past about 1e16x the picture depends
//! on the exact `f64` value of every setting, so each number is written in its shortest form that reads
//! back to the same bits (`{:?}`), never rounded to a number of digits.
//!
//! A line is the command line's form, `X,Y,PULL,SWIRL,SOFT`, so a value can be pasted between the two.
//! The reader takes three to five numbers, as `--mass` does, and ignores numbers past the fifth (a newer
//! format's fields: §9's velocities). It repairs rather than refuses (`Mass::held`): a strength that is
//! not a number is 0, the softness at least `SOFT_MIN`; a mass whose position is not a number, or a line
//! that is not numbers, is left out and said.

use fractadyne_core::masses::{Falloff, Mass, Masses, MASSES_MAX};

/// The keys of the masses, one a mass, in order.
pub(crate) const MASS_KEYS: [&str; MASSES_MAX] = ["mass1", "mass2", "mass3", "mass4"];
/// How their pull falls off: `2` for 1/r²; absent, 1/r.
pub(crate) const FALLOFF_KEY: &str = "masses_falloff";
/// The momentum an orbit keeps of its last pull (design/masses.md §17); absent, 0.
pub(crate) const MOMENTUM_KEY: &str = "masses_momentum";

/// One `massN=X,Y,PULL,SWIRL,SOFT` line a mass, `masses_falloff=2` under 1/r² (1/r, the default,
/// writes nothing) and `masses_momentum=M` with momentum (0 writes nothing). Empty without masses.
pub(crate) fn lines(masses: &Masses) -> String {
    let mut out = String::new();
    for (key, m) in MASS_KEYS.iter().zip(masses.list()) {
        out.push_str(&format!(
            "{key}={:?},{:?},{:?},{:?},{:?}\n",
            m.x, m.y, m.pull, m.swirl, m.soft
        ));
    }
    if !out.is_empty() && masses.falloff != Falloff::Plane {
        out.push_str(&format!("{FALLOFF_KEY}={}\n", masses.falloff.power()));
    }
    if !out.is_empty() && masses.momentum() != 0.0 {
        out.push_str(&format!("{MOMENTUM_KEY}={:?}\n", masses.momentum()));
    }
    out
}

/// What [`read`] found.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Read {
    /// The masses, or `None` when the text has no mass that reads (a view without masses).
    pub(crate) masses: Option<Masses>,
    /// Values held to what the arithmetic takes (`Mass::held`): which keys.
    pub(crate) repaired: Vec<&'static str>,
    /// Lines that do not read, said as the problem, and left out.
    pub(crate) problems: Vec<String>,
}

/// The masses in `get`'s fields (a view file's, or the session's text): [`MASS_KEYS`] in order,
/// [`FALLOFF_KEY`] and [`MOMENTUM_KEY`].
pub(crate) fn read(get: impl Fn(&str) -> Option<String>) -> Read {
    let mut out = Read::default();
    let mut list = Vec::new();
    for key in MASS_KEYS {
        let Some(text) = get(key) else { continue };
        let numbers: Option<Vec<f64>> = text
            .split(',')
            .map(|p| p.trim().parse::<f64>().ok())
            .collect();
        let Some(n) = numbers.filter(|n| n.len() >= 3) else {
            out.problems
                .push(format!("{key} is not X,Y,PULL[,SWIRL[,SOFT]] numbers"));
            continue;
        };
        let typed = Mass {
            x: n[0],
            y: n[1],
            pull: n[2],
            swirl: n.get(3).copied().unwrap_or(0.0),
            soft: n.get(4).copied().unwrap_or(Mass::NEW.soft),
        };
        match typed.held() {
            None => out
                .problems
                .push(format!("{key}'s position is not a number")),
            Some(m) => {
                // Compared by bits: a held value equal to the typed one is the typed one, NaN aside.
                let same = |a: f64, b: f64| a.to_bits() == b.to_bits();
                if !(same(m.pull, typed.pull)
                    && same(m.swirl, typed.swirl)
                    && same(m.soft, typed.soft))
                {
                    out.repaired.push(key);
                }
                list.push(m);
            }
        }
    }
    let falloff =
        match get(FALLOFF_KEY).map(|s| s.trim().parse::<u8>().ok().and_then(Falloff::from_power)) {
            None => Falloff::Plane,
            Some(Some(f)) => f,
            Some(None) => {
                out.repaired.push(FALLOFF_KEY);
                Falloff::Plane
            }
        };
    // Held to 0..=MOMENTUM_MAX as `Masses::new` holds it, and said when that changed it.
    let momentum = match get(MOMENTUM_KEY).map(|s| s.trim().parse::<f64>()) {
        None => 0.0,
        Some(Ok(m)) if (0.0..=fractadyne_core::masses::MOMENTUM_MAX).contains(&m) => m,
        Some(_) => {
            out.repaired.push(MOMENTUM_KEY);
            get(MOMENTUM_KEY)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(0.0)
        }
    };
    if !list.is_empty() {
        out.masses = Some(Masses::new(list, falloff, momentum));
    }
    out
}

/// [`read`] over `text`'s own `key=value` lines: the session's `masses` (the lines [`lines`] wrote).
pub(crate) fn read_text(text: &str) -> Read {
    read(|key: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_string())
    })
}

#[cfg(test)]
#[path = "../tests/unit/masses_text/tests.rs"]
mod tests;
