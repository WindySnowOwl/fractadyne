//! The masses as text (design/masses.md §15, §17, §18): a view file's and the session's `mass1` ..
//! `mass4`, `masses_falloff`, `masses_momentum` and `masses_time` lines; and the mirrors and lenses that
//! travel with them (design/optics.md step 5): `element1` .. `element4` and `elements_softness`.
//!
//! ⛔**Every bit counts at depth** (design §3 rule 6, §10 item 3): past about 1e16x the picture depends
//! on the exact `f64` value of every setting, so each number is written in its shortest form that reads
//! back to the same bits (`{:?}`), never rounded to a number of digits. A motion too: the masses at a
//! time come from stepping their start, and a start a bit apart is another path.
//!
//! A line is the command line's form, `X,Y,PULL,SWIRL,SOFT` and with a motion `,VX,VY,PIN` (the start
//! velocity, and 1 for a pinned mass), so a value can be pasted between the two. The reader takes three
//! to eight numbers, as `--mass` does, and ignores numbers past the eighth (a newer format's fields). It
//! repairs rather than refuses (`Mass::held`, `Body::held`, `Motion::held`): a strength or a velocity
//! that is not a number is 0, the softness at least `SOFT_MIN`, a time held to 0..=`T_MAX`; a mass whose
//! position is not a number, or a line that is not numbers, is left out and said.

use fractadyne_core::masses::motion::{Body, Motion, T_MAX};
use fractadyne_core::masses::{Falloff, Mass, Masses, MASSES_MAX};
use fractadyne_core::optics::{
    Element, Optics, Shape, Side, ELEMENTS_MAX, SOFTNESS_DEFAULT, SOFTNESS_MAX,
};

/// The keys of the masses, one a mass, in order.
pub(crate) const MASS_KEYS: [&str; MASSES_MAX] = ["mass1", "mass2", "mass3", "mass4"];
/// How their pull falls off: `2` for 1/r²; absent, 1/r.
pub(crate) const FALLOFF_KEY: &str = "masses_falloff";
/// The momentum an orbit keeps of its last pull (design/masses.md §17); absent, 0.
pub(crate) const MOMENTUM_KEY: &str = "masses_momentum";
/// How far along the masses' motion is (design/masses.md §18); absent, 0 (where they start).
pub(crate) const TIME_KEY: &str = "masses_time";
/// The keys of the mirrors and lenses (design/optics.md), one an element, in order.
pub(crate) const ELEMENT_KEYS: [&str; ELEMENTS_MAX] =
    ["element1", "element2", "element3", "element4"];
/// Their softness, one for all; absent, the default.
pub(crate) const SOFTNESS_KEY: &str = "elements_softness";
/// The form an element is written in, said where one does not read.
pub(crate) const ELEMENT_FORM: &str = "line,AX,AY,BX,BY or lens,AX,AY,BX,BY,FOCAL or arc,AX,AY,BX,BY,BULGE or parabola,VX,VY,FX,FY,HALF, then STRENGTH if wanted (default 1), a mirror's BOUNCE after it if wanted (default 0), and front or back for a one-way element (default both)";

/// An element in the command line's form (`--element`): its kind, its four or five numbers, its strength,
/// a mirror's bounce where it has one and, for one that acts from one side only, `front` or `back`;
/// every number exact (`{:?}`).
pub(crate) fn element_text(e: &Element) -> String {
    let (kind, v) = match e.shape {
        Shape::Line { ax, ay, bx, by } => ("line", vec![ax, ay, bx, by]),
        Shape::Lens {
            ax,
            ay,
            bx,
            by,
            focal,
        } => ("lens", vec![ax, ay, bx, by, focal]),
        Shape::Arc {
            ax,
            ay,
            bx,
            by,
            bulge,
        } => ("arc", vec![ax, ay, bx, by, bulge]),
        Shape::Parabola {
            vx,
            vy,
            fx,
            fy,
            half,
        } => ("parabola", vec![vx, vy, fx, fy, half]),
    };
    let mut s = kind.to_string();
    for x in v.iter().chain([&e.strength]) {
        s.push_str(&format!(",{x:?}"));
    }
    if e.bounce != 0.0 {
        s.push_str(&format!(",{:?}", e.bounce));
    }
    if e.side != Side::Both {
        s.push(',');
        s.push_str(e.side.word());
    }
    s
}

/// An element in [`element_text`]'s form, as typed: its kind (any case), its numbers, then a STRENGTH
/// (default 1), a mirror's BOUNCE (default 0) and a side (default both) where given. Values are not held here ([`Element::held`]);
/// `Err` says what is wrong with the form.
pub(crate) fn parse_element(text: &str) -> Result<Element, String> {
    let mut parts: Vec<&str> = text.split(',').map(str::trim).collect();
    let side = match parts.last().and_then(|p| Side::from_word(p)) {
        Some(s) if parts.len() > 1 => {
            parts.pop();
            s
        }
        _ => Side::Both,
    };
    let kind = parts[0].to_ascii_lowercase();
    let need = match kind.as_str() {
        "line" => 5,
        "lens" | "arc" | "parabola" => 6,
        _ => return Err(format!("give {ELEMENT_FORM}")),
    };
    // A lens has no bounce.
    let most = if kind == "lens" { need + 1 } else { need + 2 };
    if !(need..=most).contains(&parts.len()) {
        return Err(format!("give {ELEMENT_FORM}"));
    }
    let mut v = Vec::with_capacity(6);
    for p in &parts[1..] {
        v.push(
            p.parse::<f64>()
                .map_err(|_| format!("{p} is not a number"))?,
        );
    }
    let (ax, ay, bx, by) = (v[0], v[1], v[2], v[3]);
    let shape = match kind.as_str() {
        "line" => Shape::Line { ax, ay, bx, by },
        "lens" => Shape::Lens {
            ax,
            ay,
            bx,
            by,
            focal: v[4],
        },
        "arc" => Shape::Arc {
            ax,
            ay,
            bx,
            by,
            bulge: v[4],
        },
        _ => Shape::Parabola {
            vx: ax,
            vy: ay,
            fx: bx,
            fy: by,
            half: v[4],
        },
    };
    Ok(Element {
        shape,
        strength: v.get(need - 1).copied().unwrap_or(1.0),
        side,
        bounce: v.get(need).copied().unwrap_or(0.0),
    })
}

/// One `massN=X,Y,PULL,SWIRL,SOFT` line a mass, with `,VX,VY,PIN` on each when the masses move
/// (`Masses::moving`); `masses_falloff=2` under 1/r² (1/r, the default, writes nothing),
/// `masses_momentum=M` with momentum and `masses_time=T` past time 0 (0 writes nothing). Then one
/// `elementN=` line a mirror or lens ([`element_text`]) and `elements_softness=S` with any. Empty
/// without masses or elements.
pub(crate) fn lines(masses: &Masses) -> String {
    let mut out = String::new();
    let motion = masses.motion();
    for (j, (key, m)) in MASS_KEYS.iter().zip(masses.list()).enumerate() {
        out.push_str(&format!(
            "{key}={:?},{:?},{:?},{:?},{:?}",
            m.x, m.y, m.pull, m.swirl, m.soft
        ));
        if masses.moving() {
            let b = motion.bodies[j];
            out.push_str(&format!(",{:?},{:?},{}", b.vx, b.vy, u8::from(b.pinned)));
        }
        out.push('\n');
    }
    if !out.is_empty() && masses.falloff != Falloff::Plane {
        out.push_str(&format!("{FALLOFF_KEY}={}\n", masses.falloff.power()));
    }
    if !out.is_empty() && masses.momentum() != 0.0 {
        out.push_str(&format!("{MOMENTUM_KEY}={:?}\n", masses.momentum()));
    }
    if !out.is_empty() && motion.t != 0.0 {
        out.push_str(&format!("{TIME_KEY}={:?}\n", motion.t));
    }
    let optics = masses.optics();
    for (key, e) in ELEMENT_KEYS.iter().zip(optics.list()) {
        out.push_str(&format!("{key}={}\n", element_text(e)));
    }
    if !optics.list().is_empty() {
        out.push_str(&format!("{SOFTNESS_KEY}={:?}\n", optics.softness()));
    }
    out
}

/// What [`read`] found.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Read {
    /// The masses with the elements, or `None` when the text has no mass and no element that reads (a
    /// view without either). Elements without masses come as masses of an empty list.
    pub(crate) masses: Option<Masses>,
    /// Values held to what the arithmetic takes (`Mass::held`): which keys.
    pub(crate) repaired: Vec<&'static str>,
    /// Lines that do not read, said as the problem, and left out.
    pub(crate) problems: Vec<String>,
}

/// The masses in `get`'s fields (a view file's, or the session's text): [`MASS_KEYS`] in order,
/// [`FALLOFF_KEY`], [`MOMENTUM_KEY`] and [`TIME_KEY`]; and the elements, [`ELEMENT_KEYS`] in order and
/// [`SOFTNESS_KEY`], repaired as the masses are ([`Element::held`]; a softness held to 0..=1).
pub(crate) fn read(get: impl Fn(&str) -> Option<String>) -> Read {
    let mut out = Read::default();
    let mut list = Vec::new();
    let mut motion = Motion::default();
    for key in MASS_KEYS {
        let Some(text) = get(key) else { continue };
        let numbers: Option<Vec<f64>> = text
            .split(',')
            .map(|p| p.trim().parse::<f64>().ok())
            .collect();
        let Some(n) = numbers.filter(|n| n.len() >= 3) else {
            out.problems.push(format!(
                "{key} is not X,Y,PULL[,SWIRL[,SOFT[,VX,VY[,PIN]]]] numbers"
            ));
            continue;
        };
        let typed = Mass {
            x: n[0],
            y: n[1],
            pull: n[2],
            swirl: n.get(3).copied().unwrap_or(0.0),
            soft: n.get(4).copied().unwrap_or(Mass::NEW.soft),
        };
        let pin = n.get(7).copied().unwrap_or(0.0);
        let typed_body = Body {
            vx: n.get(5).copied().unwrap_or(0.0),
            vy: n.get(6).copied().unwrap_or(0.0),
            pinned: pin != 0.0 && !pin.is_nan(),
        };
        match typed.held() {
            None => out
                .problems
                .push(format!("{key}'s position is not a number")),
            Some(m) => {
                // Compared by bits: a held value equal to the typed one is the typed one, NaN aside.
                let same = |a: f64, b: f64| a.to_bits() == b.to_bits();
                let b = typed_body.held();
                if !(same(m.pull, typed.pull)
                    && same(m.swirl, typed.swirl)
                    && same(m.soft, typed.soft)
                    && same(b.vx, typed_body.vx)
                    && same(b.vy, typed_body.vy)
                    && (pin == 0.0 || pin == 1.0))
                {
                    out.repaired.push(key);
                }
                // Each body by its mass's place in the list as read (a mass left out takes none).
                if list.len() < MASSES_MAX {
                    motion.bodies[list.len()] = b;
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
    // Held to 0..=T_MAX as `Motion::held` holds it, and said when that changed it.
    motion.t = match get(TIME_KEY).map(|s| s.trim().parse::<f64>()) {
        None => 0.0,
        Some(Ok(t)) if (0.0..=T_MAX).contains(&t) => t,
        Some(t) => {
            out.repaired.push(TIME_KEY);
            t.unwrap_or(0.0)
        }
    };
    let mut elements = Vec::new();
    for key in ELEMENT_KEYS {
        let Some(text) = get(key) else { continue };
        match parse_element(&text) {
            Err(e) => out.problems.push(format!("{key}: {e}")),
            Ok(typed) => match typed.held() {
                None => out.problems.push(format!(
                    "{key}: a place is not a number, or its two points are together"
                )),
                Some(e) => {
                    if e != typed {
                        out.repaired.push(key);
                    }
                    elements.push(e);
                }
            },
        }
    }
    // Held to 0..=SOFTNESS_MAX as `Optics::new` holds it, and said when that changed it.
    let softness = match get(SOFTNESS_KEY).map(|s| s.trim().parse::<f64>()) {
        None => SOFTNESS_DEFAULT,
        Some(Ok(s)) if (0.0..=SOFTNESS_MAX).contains(&s) => s,
        Some(s) => {
            out.repaired.push(SOFTNESS_KEY);
            s.unwrap_or(SOFTNESS_DEFAULT)
        }
    };
    let optics = Optics::new(elements, softness);
    if !list.is_empty() {
        out.masses = Some(
            Masses::new(list, falloff, momentum)
                .with_motion(motion)
                .with_optics(optics),
        );
    } else if !optics.list().is_empty() {
        out.masses = Some(Masses::default().with_optics(optics));
    }
    out
}

/// The masses with `optics` on them: elements without masses ride on masses of an empty list
/// (`Masses::with_optics`); with neither, none. Every path that changes one of the two keeps the other.
pub(crate) fn with_elements(m: Option<Masses>, optics: &Optics) -> Option<Masses> {
    let has = !optics.list().is_empty();
    match m {
        Some(m) if has || !m.list().is_empty() => Some(m.with_optics(optics.clone())),
        _ if has => Some(Masses::default().with_optics(optics.clone())),
        _ => None,
    }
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
