//! The session's custom formula (design/custom-formulas.md): the text the user wrote, its
//! parameter values, the formula IR parsed from it and the shader module generated from that.
//! [`FractalKind::Custom`](crate::fractal::FractalKind::Custom) renders it.
//!
//! The TEXT is the formula's identity: it is what sessions and view files store, and everything
//! else is rebuilt from it. A formula that no longer parses (a file from a newer build, a hand
//! edit) is reported and the view falls back to Mandelbrot rather than rendering something else.

use fractadyne_core::ir;
use fractadyne_gpu::custom::CustomShader;
use std::sync::Arc;

pub(crate) struct CustomFormula {
    /// What the user wrote, verbatim.
    pub(crate) source: String,
    /// `p1`…`p5`, always all of them ([`filled`]).
    pub(crate) params: Vec<(f64, f64)>,
    pub(crate) formula: ir::Formula,
    pub(crate) shader: Arc<CustomShader>,
}

impl CustomFormula {
    /// Parse `source`, generate and validate the shader, and take `params` ([`filled`]). The error
    /// is a sentence for the user (a parse error names its line and column).
    pub(crate) fn compile(source: &str, params: &[(f64, f64)]) -> Result<Self, String> {
        let formula = ir::parse::parse(source).map_err(|e| e.to_string())?;
        let params = filled(source, params);
        let shader = fractadyne_gpu::custom::build(&formula, &params).map_err(|e| e.to_string())?;
        Ok(CustomFormula { source: source.to_string(), params, formula, shader: Arc::new(shader) })
    }

    /// The same formula with other values: its shader's module does not hold them, so nothing is
    /// generated or compiled. The error is a value too large for the GPU.
    pub(crate) fn with_params(&self, params: &[(f64, f64)]) -> Result<Self, String> {
        let params = filled(&self.source, params);
        let shader = self.shader.with_params(&params).map_err(|e| e.to_string())?;
        Ok(CustomFormula { source: self.source.clone(), params, formula: self.formula.clone(), shader: Arc::new(shader) })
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
    match ir::perturb::perturbed_formula(formula) {
        Ok(_) => tr!(formula_depth_deep),
        Err(why) => tr!(formula_depth_direct, why = not_perturbable(why.0)),
    }
}

/// What keeps a formula off the deep-zoom path, in the language in use: the core names it in
/// English (`ir::perturb::NotPerturbable`), and a reason this list does not know shows as written.
fn not_perturbable(why: &'static str) -> String {
    match why {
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
