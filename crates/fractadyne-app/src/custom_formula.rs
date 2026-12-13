//! The session's custom formula (design/custom-formulas.md): the text the user wrote, its
//! parameter values, the formula IR parsed from it and the shader module generated from that.
//! [`FractalKind::Custom`](crate::fractal::FractalKind::Custom) renders it.
//!
//! The TEXT is the formula's identity: it is what sessions and view files store, and everything
//! else is rebuilt from it. A formula that no longer parses (a file from a newer build, a hand
//! edit) is reported and the view falls back to Mandelbrot rather than rendering something else.

use crate::formula_slice::Slice;
use fractadyne_core::ir::{self, slice::Axis};
use fractadyne_gpu::custom::CustomShader;
use std::sync::Arc;

pub(crate) struct CustomFormula {
    /// What the user wrote, verbatim.
    pub(crate) source: String,
    /// `p1`…`p5`, always all of them ([`filled`]).
    pub(crate) params: Vec<(f64, f64)>,
    /// What the text says, whatever the slice: its parameters are the ones the user gives.
    pub(crate) formula: ir::Formula,
    /// The plane it is drawn along, if that is not the plane of `c`.
    pub(crate) slice: Option<Slice>,
    /// Renders it in a view of `c`.
    pub(crate) shader: Arc<CustomShader>,
    /// `formula` along the slice, if there is one ([`Self::drawn`]).
    drawn: Option<ir::Formula>,
    /// Renders it in a Julia view, where that differs ([`Self::flat_in_julia`]).
    julia: Option<Arc<CustomShader>>,
    /// Its modules carrying the derivative, for the distance to a settled orbit's basin's edge
    /// (design/custom-formulas.md §12): the parameter plane's and a Julia view's, generated the first
    /// time Inside ▸ Distance asks ([`Self::settled_shader_for`]); `None` inside for a formula
    /// without a test of its own, one with no complex derivative, or one along a slice.
    settled: Arc<std::sync::OnceLock<Option<[Arc<CustomShader>; 2]>>>,
}

impl CustomFormula {
    /// Parse `source`, generate and validate the shader, and take `params` ([`filled`]). The error
    /// is a sentence for the user (a parse error names its line and column).
    pub(crate) fn compile(source: &str, params: &[(f64, f64)]) -> Result<Self, String> {
        Self::compile_sliced(source, params, None)
    }

    /// [`Self::compile`] along `slice`.
    pub(crate) fn compile_sliced(source: &str, params: &[(f64, f64)], slice: Option<Slice>) -> Result<Self, String> {
        let formula = ir::parse::parse(source).map_err(|e| e.to_string())?;
        Self::build(source.to_string(), filled(source, params), formula, slice)
    }

    fn build(source: String, params: Vec<(f64, f64)>, formula: ir::Formula, slice: Option<Slice>) -> Result<Self, String> {
        let drawn = match &slice {
            Some(s) => Some(ir::slice::slice(&formula, s.axis).map_err(crate::formula_slice::why_not)?),
            None => None,
        };
        let rows = slice
            .as_ref()
            .map_or_else(|| params.clone(), |s| s.rows(&params, false));
        let shader = fractadyne_gpu::custom::build(drawn.as_ref().unwrap_or(&formula), &rows)
            .map_err(|e| e.to_string())?;
        Self {
            source,
            params,
            formula,
            slice,
            shader: Arc::new(shader),
            drawn,
            julia: None,
            settled: Arc::default(),
        }
        .given()
    }

    /// A formula that is not from text, and its shader: for the self-tests.
    pub(crate) fn from_parts(
        source: String,
        params: Vec<(f64, f64)>,
        formula: ir::Formula,
        shader: CustomShader,
    ) -> Self {
        CustomFormula {
            source,
            params,
            formula,
            slice: None,
            shader: Arc::new(shader),
            drawn: None,
            julia: None,
            settled: Arc::default(),
        }
    }

    /// The module carrying the derivative for a Julia view or the parameter plane, with this
    /// formula's values: what Inside ▸ Distance draws a settled orbit's distance with
    /// (design/custom-formulas.md §12). `None` for a formula without a test of its own, one whose
    /// iterate has no complex derivative, or one along a slice (its plane's derivative is not by the
    /// pixel); a module that would not build is `None` too, the plain module drawing its basins.
    pub(crate) fn settled_shader_for(&self, julia: bool) -> Option<Arc<CustomShader>> {
        let both = self.settled.get_or_init(|| {
            if self.slice.is_some() || !self.formula.has_bailout() {
                return None;
            }
            let one = |j: bool| {
                fractadyne_gpu::custom::build_settled(&self.formula, &self.params, j)
                    .ok()
                    .flatten()
            };
            Some([Arc::new(one(false)?), Arc::new(one(true)?)])
        });
        let s = both.as_ref()?[usize::from(julia)]
            .with_params(&self.params)
            .ok()?;
        Some(Arc::new(s))
    }

    /// Whether its orbits can settle: it has a test of its own (design/custom-formulas.md §12).
    pub(crate) fn settles(&self) -> bool {
        self.shader.settles
    }

    /// The same module given this formula's values: what a frame is drawn with.
    fn given(mut self) -> Result<Self, String> {
        let with = |rows: &[(f64, f64)]| self.shader.with_params(rows).map_err(|e| e.to_string());
        let (shader, julia) = match &self.slice {
            None => (with(&self.params)?, None),
            // ⛔The anchor is part of the picture, digit for digit: at depth, two that differ past
            // `f64` are two planes, and the rows cannot tell them apart.
            Some(s) => (
                with(&s.rows(&self.params, false))?.tagged(s.line().as_bytes()),
                if self.flat_in_julia() { Some(with(&s.rows(&self.params, true))?) } else { None },
            ),
        };
        // ⛔A tilted start is drawn directly, at every depth: deep, its perturbed picture looks right
        // and is wrong (`ir::slice`). A Julia view of it is too, though it is not tilted there: one
        // answer (`FractadyneApp::perturbs`) serves both.
        let mut shader = shader;
        if self.slice.as_ref().is_some_and(|s| s.axis == Axis::Start) {
            shader.perturbation = Err(ir::perturb::NotPerturbable(TILTED_START));
        }
        self.shader = Arc::new(shader);
        self.julia = julia.map(Arc::new);
        Ok(self)
    }

    fn clone_parts(&self) -> Self {
        CustomFormula {
            source: self.source.clone(),
            params: self.params.clone(),
            formula: self.formula.clone(),
            slice: self.slice.clone(),
            shader: self.shader.clone(),
            drawn: self.drawn.clone(),
            julia: self.julia.clone(),
            // The same formula and slice: the same modules (their values come with `with_params`).
            settled: self.settled.clone(),
        }
    }

    /// The same formula with other values: its shader's module does not hold them, so nothing is
    /// generated or compiled. The error is a value too large for the GPU.
    pub(crate) fn with_params(&self, params: &[(f64, f64)]) -> Result<Self, String> {
        CustomFormula { params: filled(&self.source, params), ..self.clone_parts() }.given()
    }

    /// The same formula and values along another slice, or none. A new slope, anchor or start is
    /// only new values; tilting something else is another module.
    pub(crate) fn with_slice(&self, slice: Option<Slice>) -> Result<Self, String> {
        match (&self.slice, &slice) {
            (Some(a), Some(b)) if a.axis == b.axis => CustomFormula { slice, ..self.clone_parts() }.given(),
            (None, None) => Ok(self.clone_parts()),
            _ => Self::build(self.source.clone(), self.params.clone(), self.formula.clone(), slice),
        }
    }

    /// How deep it renders, its slice included ([`depth_note_for`] is for a text alone).
    pub(crate) fn depth_note(&self) -> String {
        depth_note_of(self.shader.perturbation.as_ref().err().map(|why| why.0))
    }

    /// What the Slice section says when the picture along a slice has no deep zoom: a tilted start
    /// never has, and a tilted exponent has not, though the formula itself may.
    pub(crate) fn slice_depth_note(&self) -> Option<String> {
        (self.slice.is_some() && self.shader.perturbation.is_err()).then(|| self.depth_note())
    }

    /// What renders: the formula, rewritten along its slice if it has one.
    pub(crate) fn drawn(&self) -> &ir::Formula {
        self.drawn.as_ref().unwrap_or(&self.formula)
    }

    /// A Julia view starts at the pixel, so a tilted start is not tilted there. (Its step is
    /// shifted by the start, which would draw the Julia set moved.) With slope and offset 0 it is
    /// the formula itself.
    fn flat_in_julia(&self) -> bool {
        self.slice.as_ref().is_some_and(|s| s.axis == Axis::Start)
    }

    /// What renders a frame of it.
    pub(crate) fn shader_for(&self, julia: bool) -> &Arc<CustomShader> {
        self.julia.as_ref().filter(|_| julia).unwrap_or(&self.shader)
    }

    /// The values [`Self::drawn`] reads, in a view of `c` or a Julia view.
    pub(crate) fn values(&self, julia: bool) -> Vec<(f64, f64)> {
        match &self.slice {
            Some(s) => s.rows(&self.params, julia && self.flat_in_julia()),
            None => self.params.clone(),
        }
    }

    /// The slice's offset to `p` bits, for a reference orbit (`ir::reference_orbit_sliced`); None where
    /// the one among [`Self::values`] is exact.
    pub(crate) fn offset(&self, julia: bool, p: usize) -> Option<[fractadyne_core::BigFloat; 2]> {
        self.slice.as_ref().filter(|_| !(julia && self.flat_in_julia())).map(|s| s.offset(&self.params, p))
    }

    /// Where the orbit of the FORMULA starts in a view of `c`, and its parameters, at `c`: what the
    /// slice gives there, in `f64`. (The step that renders a tilted start moves the orbit.) In a
    /// Julia view the start is the pixel: only the parameters are used.
    pub(crate) fn at(&self, c: (f64, f64)) -> ((f64, f64), Vec<(f64, f64)>) {
        let mut params = self.params.clone();
        let mut start = (0.0, 0.0);
        if let Some(s) = &self.slice {
            let v = s.at(&self.params, c);
            match s.axis {
                Axis::Param(k) => params[k as usize] = v,
                Axis::Start => start = v,
            }
        }
        (start, params)
    }

    /// Whether the formula reads parameter `param` (0 for `p1`), tilted or not.
    pub(crate) fn reads(&self, param: usize) -> bool {
        fractadyne_gpu::custom::params_read(&self.formula).is_ok_and(|r| r.get(param) == Some(&true))
    }

    /// The slice's line ([`Slice::line`]), empty without one.
    pub(crate) fn slice_line(&self) -> String {
        self.slice.as_ref().map(Slice::line).unwrap_or_default()
    }

    /// A view file's lines for it: `formula=`, `formula_params=` and, along a slice,
    /// `formula_slice=`.
    pub(crate) fn view_lines(&self) -> String {
        let mut s = format!("formula={}\nformula_params={}\n", self.source_line(), self.params_line());
        if self.slice.is_some() {
            s.push_str(&format!("formula_slice={}\n", self.slice_line()));
        }
        s
    }

    /// `t` of the way to `other`'s values: its parameters, and its slice's slope and start. None
    /// where they do not glide, so a tour steps: another text, or a slice that tilts something else
    /// or goes through another anchor. None where nothing differs, too.
    pub(crate) fn between(&self, other: &Self, t: f64) -> Option<Self> {
        let glides = self.source == other.source
            && match (&self.slice, &other.slice) {
                (None, None) => true,
                (Some(a), Some(b)) => a.axis == b.axis && a.anchor == b.anchor,
                _ => false,
            };
        if !glides || (self.params == other.params && self.slice == other.slice) {
            return None;
        }
        let mix = |x: (f64, f64), y: (f64, f64)| (x.0 + (y.0 - x.0) * t, x.1 + (y.1 - x.1) * t);
        let params = self.params.iter().zip(&other.params).map(|(&x, &y)| mix(x, y)).collect();
        let slice = self.slice.as_ref().zip(other.slice.as_ref()).map(|(a, b)| Slice {
            slope: mix(a.slope, b.slope),
            start: mix(a.start, b.start),
            ..a.clone()
        });
        // Both ends' values fit the GPU, so a value between them does.
        CustomFormula { params, slice, ..self.clone_parts() }.given().ok()
    }

    /// How many of `p1`…`p5` the formula reads.
    pub(crate) fn params_used(&self) -> usize {
        self.formula.param_count()
    }

    /// The `.fdn` form of the source: one line, with `\` and line breaks escaped
    /// (`\\`, `\n`) — a view file holds one `key=value` per line.
    pub(crate) fn source_line(&self) -> String {
        escape_line(&self.source)
    }

    /// The `.fdn` form of the parameters: `re,im;re,im;…` for the ones the formula reads.
    pub(crate) fn params_line(&self) -> String {
        self.params[..self.params_used()]
            .iter()
            .map(|(re, im)| format!("{re:?},{im:?}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// A value for each of `p1`…`p5`: the ones given, then each other's slider defaults
/// ([`crate::formula_sliders::defaults`]), which are 0 without a slider.
pub(crate) fn filled(source: &str, given: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut params = crate::formula_sliders::defaults(source);
    for (p, g) in params.iter_mut().zip(given) {
        *p = *g;
    }
    params.to_vec()
}

/// One line on how deep `formula` renders, for the dialog — of the text as typed, so the answer
/// is there before Apply. Both limits are MEASURED.
///
/// With a perturbed step (`ir::perturb`): perturbation in df32, and in floatexp past 1e28× as for
/// the built-ins — `z² + c` matches the built-in Mandelbrot on the deepest corpus spiral at 1e38×,
/// 1e50× and 1e100× (mean Δ 3.5–3.9 per channel, the filament aliasing the two show at 1e12×
/// too), where df32 alone had broken at 1e38× (67).
///
/// Without one, the direct path, NOT the double-single theory: current NVIDIA and AMD shader
/// compilers fold the error-free transforms df32 relies on (`--gputest`; RTX 3080 / NVIDIA 616.92:
/// df_add error 8.1e-8), so the pixel's `c` itself is single precision. At −1.64+0.36i and
/// 549,309× a formula with NO functions broke into the same 17×4-px bricks as one with sin and cos
/// (338 distinct values of 48,400 pixels): the limit is where one f32 step of `c` spans a pixel,
/// whatever the formula's precision tier.
pub(crate) fn depth_note_for(formula: &ir::Formula) -> String {
    depth_note_of(ir::perturb::perturbed_formula(formula).err().map(|why| why.0))
}

fn depth_note_of(why_not_deep: Option<&'static str>) -> String {
    match why_not_deep {
        None => tr!(formula_depth_deep),
        Some(why) => tr!(formula_depth_direct, why = not_perturbable(why)),
    }
}

/// Why a tilted start is drawn directly ([`not_perturbable`] says it in the language in use).
const TILTED_START: &str = "a tilted start";

/// What keeps a formula off the deep-zoom path, in the language in use: the core names it in
/// English (`ir::perturb::NotPerturbable`), and a reason this list does not know shows as written.
fn not_perturbable(why: &'static str) -> String {
    match why {
        TILTED_START => tr!(formula_depth_why_tilted_start),
        "an init section" => tr!(formula_depth_why_init),
        "a bailout of its own" => tr!(formula_depth_why_bailout),
        "a variable kept from step to step" => tr!(formula_depth_why_variable),
        "the previous iterate" => tr!(formula_depth_why_previous),
        "a comparison or an if block" => tr!(formula_depth_why_comparison),
        "rounding (floor, ceil, trunc, round)" => tr!(formula_depth_why_rounding),
        "maxit" => tr!(formula_depth_why_maxit),
        "a power whose exponent varies" => tr!(formula_depth_why_power),
        "an already perturbed program" => tr!(formula_depth_why_perturbed),
        other => other.to_string(),
    }
}

/// `\` → `\\`, line break → `\n` (CR LF and lone CR included), any other control character or
/// non-ASCII character → `\u{hex}`, so any source fits one ASCII line.
///
/// ⚠⚠**ASCII because the view text rides in Latin-1 containers.** It is a PNG `tEXt` chunk and an
/// EXR text attribute, and both take only U+0000–U+00FF: a formula with `√` in a comment made the
/// PNG export FAIL ("cannot be encoded into valid ISO 8859-1") and the EXR export PANIC inside the
/// `exr` crate. Only a comment can hold such a character (the formula language is ASCII), and the
/// text is the formula's identity, so it is escaped, never dropped. ASCII rather than Latin-1 also
/// survives a paste through a forum or a mail client.
pub(crate) fn escape_line(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
        }
    }
    out
}

/// The inverse of [`escape_line`]. An unknown or malformed escape is kept as written.
pub(crate) fn unescape_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some('u') if chars.peek() == Some(&'{') => {
                // `\u{hex}`: 1–6 hex digits naming a character; anything else stays as written.
                let rest: String = chars.clone().skip(1).take(8).collect();
                let decoded = rest.split_once('}').and_then(|(hex, _)| {
                    let ok = (1..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit());
                    ok.then(|| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)).flatten().map(|c| (c, hex.len()))
                });
                match decoded {
                    Some((c, n)) => {
                        out.push(c);
                        // `{`, the digits and `}`.
                        for _ in 0..n + 2 {
                            chars.next();
                        }
                    }
                    None => out.push_str("\\u"),
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `re,im;re,im;…` → pairs. `None` if any part is not a finite number.
pub(crate) fn parse_params_line(line: &str) -> Option<Vec<(f64, f64)>> {
    if line.trim().is_empty() {
        return Some(Vec::new());
    }
    line.split(';')
        .map(|pair| {
            let (re, im) = pair.split_once(',')?;
            let (re, im): (f64, f64) = (re.trim().parse().ok()?, im.trim().parse().ok()?);
            (re.is_finite() && im.is_finite()).then_some((re, im))
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/unit/custom_formula/tests.rs"]
mod tests;
