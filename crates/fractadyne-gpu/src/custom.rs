//! Custom formulas on the GPU (design/custom-formulas.md §4.5).
//!
//! A formula's IR ([`fractadyne_core::ir`]) becomes WGSL written in the shader's own df32 helpers
//! (`c_sqr`, `c_mul`, `df_abs`, …): `custom_step` (the direct step) and, when the formula is
//! perturbable ([`fractadyne_core::ir::perturb`]), `custom_pstep` (its perturbed step, δz' from the
//! reference `Z`, `δz` and `δc`). They are spliced into the fixed module at marked slots in
//! `iterate_at`:
//!
//! - `@@CUSTOM_STEP` / `@@CUSTOM_SMOOTH` — the direct path's formula step and smooth value;
//! - `@@CUSTOM_FE` — the floatexp perturbation path (mode 2), replaced by a leaner loop around the
//!   generated floatexp step `custom_fstep` (no BLA, SA, glitch detection or derivative, which are
//!   most of the fixed path's compile time, §3 A6);
//! - `@@CUSTOM_PSTEP` / `@@CUSTOM_REBASE` / `@@CUSTOM_SMOOTH0` — the df32 perturbation path's
//!   (mode 0) formula step, rebase and smooth value. The rebase is PHASE-ALIGNED for a hybrid: the
//!   reference index restarts at `iter mod phases`, not 0, so reference and pixel stay in the same
//!   phase (identical to the fixed module's for one phase);
//! - the resumable chunk passes' slots likewise, and `@@CUSTOM_CHUNK_FE` — the whole floatexp chunk
//!   entry point, replaced by the chunked form of the same loop.
//!
//! The fixed module carries only the marker COMMENTS, so every built-in pipeline compiles from the
//! same code as before. A custom module renders under [`fractadyne_core::formula::CUSTOM`], an id no
//! built-in branch matches, so Newton's special case and the built-in distance estimate stay off.
//!
//! Each IR operation maps to the helper the built-ins use for it, in the same order the CPU
//! interpreter uses (`Sqr` → `c_sqr`, `Mul` → `c_mul`, `PowI` → the same square-and-multiply chain),
//! so a generated built-in step is the built-in step's own helper calls.

use fractadyne_core::ir::{Cmp, Formula, Func, Op, Program, Round, Val};
use std::sync::Arc;

/// The renderer's WGSL ([`crate::renderer_wgsl`]), which a custom formula's module is cut from.
fn fixed() -> &'static str {
    crate::renderer_wgsl()
}
// A `.frm`-style formula's init section and own bailout, on the direct path (the only path such a
// formula renders on): empty, and the escape test as it was, for every other formula.
const INIT_BEGIN: &str = "// @@CUSTOM_INIT_BEGIN";
const INIT_END: &str = "// @@CUSTOM_INIT_END";
const BAILOUT_BEGIN: &str = "// @@CUSTOM_BAILOUT_BEGIN";
const BAILOUT_END: &str = "// @@CUSTOM_BAILOUT_END";
// A formula with a test of its own: the lanes of an orbit that SETTLED, at the direct loop's inside
// return (design/custom-formulas.md §12): empty for every other formula.
const SETTLED_BEGIN: &str = "// @@CUSTOM_SETTLED_BEGIN";
const SETTLED_END: &str = "// @@CUSTOM_SETTLED_END";
const STEP_BEGIN: &str = "// @@CUSTOM_STEP_BEGIN";
const STEP_END: &str = "// @@CUSTOM_STEP_END";
const SMOOTH_BEGIN: &str = "// @@CUSTOM_SMOOTH_BEGIN";
const SMOOTH_END: &str = "// @@CUSTOM_SMOOTH_END";
const FE_BEGIN: &str = "// @@CUSTOM_FE_BEGIN";
const FE_END: &str = "// @@CUSTOM_FE_END";
const PSTEP_BEGIN: &str = "// @@CUSTOM_PSTEP_BEGIN";
const PSTEP_END: &str = "// @@CUSTOM_PSTEP_END";
const REBASE_BEGIN: &str = "// @@CUSTOM_REBASE_BEGIN";
const REBASE_END: &str = "// @@CUSTOM_REBASE_END";
const SMOOTH0_BEGIN: &str = "// @@CUSTOM_SMOOTH0_BEGIN";
const SMOOTH0_END: &str = "// @@CUSTOM_SMOOTH0_END";
// The resumable chunk pass (`fs_iterate_chunk`) and its resolve: the same five slots again, so a
// custom formula splits its iterations across passes like a built-in.
const CHUNK_STEP_BEGIN: &str = "// @@CUSTOM_CHUNK_STEP_BEGIN";
const CHUNK_STEP_END: &str = "// @@CUSTOM_CHUNK_STEP_END";
const CHUNK_SMOOTH_BEGIN: &str = "// @@CUSTOM_CHUNK_SMOOTH_BEGIN";
const CHUNK_SMOOTH_END: &str = "// @@CUSTOM_CHUNK_SMOOTH_END";
const CHUNK_PSTEP_BEGIN: &str = "// @@CUSTOM_CHUNK_PSTEP_BEGIN";
const CHUNK_PSTEP_END: &str = "// @@CUSTOM_CHUNK_PSTEP_END";
const CHUNK_REBASE_BEGIN: &str = "// @@CUSTOM_CHUNK_REBASE_BEGIN";
const CHUNK_REBASE_END: &str = "// @@CUSTOM_CHUNK_REBASE_END";
const CHUNK_SMOOTH0_BEGIN: &str = "// @@CUSTOM_CHUNK_SMOOTH0_BEGIN";
const CHUNK_SMOOTH0_END: &str = "// @@CUSTOM_CHUNK_SMOOTH0_END";
const CHUNK_FE_BEGIN: &str = "// @@CUSTOM_CHUNK_FE_BEGIN";
const CHUNK_FE_END: &str = "// @@CUSTOM_CHUNK_FE_END";
const RESOLVE_DE_BEGIN: &str = "// @@CUSTOM_RESOLVE_DE_BEGIN";
const RESOLVE_DE_END: &str = "// @@CUSTOM_RESOLVE_DE_END";
/// Every slot, in file order: `(begin, end)`.
const SLOTS: [(&str, &str); 16] = [
    (INIT_BEGIN, INIT_END),
    (STEP_BEGIN, STEP_END),
    (BAILOUT_BEGIN, BAILOUT_END),
    (SETTLED_BEGIN, SETTLED_END),
    (SMOOTH_BEGIN, SMOOTH_END),
    (FE_BEGIN, FE_END),
    (PSTEP_BEGIN, PSTEP_END),
    (REBASE_BEGIN, REBASE_END),
    (SMOOTH0_BEGIN, SMOOTH0_END),
    (CHUNK_STEP_BEGIN, CHUNK_STEP_END),
    (CHUNK_SMOOTH_BEGIN, CHUNK_SMOOTH_END),
    (CHUNK_PSTEP_BEGIN, CHUNK_PSTEP_END),
    (CHUNK_REBASE_BEGIN, CHUNK_REBASE_END),
    (CHUNK_SMOOTH0_BEGIN, CHUNK_SMOOTH0_END),
    (CHUNK_FE_BEGIN, CHUNK_FE_END),
    (RESOLVE_DE_BEGIN, RESOLVE_DE_END),
];

/// How much precision the generated step carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// df32 throughout (~48 bits): the ring operations and division.
    Df32,
    /// An elementary function (or complex power) evaluates in `f32` (~24 bits): on the direct
    /// path the depth limit drops accordingly (their df32 forms are future work). A perturbed
    /// step does not mind: its functions take full-size reference values, where absolute
    /// accuracy suffices, and the small offsets go through relative-accuracy forms.
    F32,
}

/// A custom formula's complete shader module, ready to compile.
///
/// ⭐**Its module does not depend on the parameters' values** ([`Self::params`], read from the iterate
/// uniform), so a new value costs no compile ([`Self::with_params`]): the pipelines go by
/// [`Self::key`], and anything that keeps a PICTURE (a frame, a walk, a thumbnail) by
/// [`Self::picture`], which the values are part of.
#[derive(Clone, Debug)]
pub struct CustomShader {
    /// The WGSL module: the fixed module with the generated step spliced in.
    pub source: Arc<str>,
    /// FNV-1a of `source`: the pipeline-cache key, the same whatever the parameters' values.
    pub key: u64,
    /// `key` and the parameters' values: what a frame of this formula is told apart by.
    pub picture: u64,
    /// `p1`.. as the iterate uniform holds them (`IterU.cparam`): each df32, `[re hi, re lo, im
    /// hi, im lo]`; zeros for one the formula does not read.
    pub params: [[f32; 4]; PARAMS],
    /// The escape degree smooth coloring divides by (2 where the formula has none).
    pub power: f32,
    pub precision: Precision,
    /// The dispatch ceiling's per-step cost factor relative to Mandelbrot ([`cost_factor`]).
    pub cost_factor: f64,
    /// `Ok` when the module carries a perturbed step, in df32 (mode 0) and floatexp (mode 2);
    /// otherwise why not — the formula then renders on the direct path only.
    pub perturbation: Result<(), fractadyne_core::ir::perturb::NotPerturbable>,
    /// Whether the chunked passes may carry it: not a formula with Fractint's sections, whose
    /// persistent variables and init live only in the single-pass direct loop.
    pub resumable: bool,
    /// The formula has a test of its own, so an orbit can SETTLE (design/custom-formulas.md §12):
    /// the module writes a settled orbit's lanes (its basin's key, the distance, the count) where
    /// the inside reads them (`IterU.tail_on` bit 5).
    pub settles: bool,
    /// The module carries the derivative ([`build_settled`]): a settled orbit's distance lane holds
    /// the distance estimate, else none.
    pub distance: bool,
    /// Which parameters the formula reads.
    reads: [bool; PARAMS],
}

/// A custom formula's cost per step relative to Mandelbrot, for the dispatch ceiling
/// (`validation/calibration/ceilings.toml` holds the measured built-ins'). ESTIMATED from the
/// generated code until the compile-time calibration pass exists (design §4.6): each operation's
/// df32 helper cost in units of one `df_add`/`df_mul`, plus a fixed per-iteration loop cost,
/// relative to Mandelbrot's, times a 1.5 margin. Against the measured direct factors this
/// over-prices every built-in — the safe direction for a device-loss guard (Multibrot 4: 2.1
/// against 1.54 measured; Multibrot 5: 2.9 against 1.77; Burning Ship: 1.6 against 0.81).
pub fn cost_factor(formula: &Formula) -> f64 {
    const LOOP: f64 = 5.0; // escape test, counters, bookkeeping — per iteration, any formula
    const MANDELBROT: f64 = 5.0 + 2.0 + LOOP; // c_sqr + c_add + the loop
    let per_phase: Vec<f64> = formula
        .phases()
        .iter()
        .map(|p| {
            p.insts()
                .iter()
                .map(|op| match *op {
                    Op::Z | Op::C | Op::ZPrev | Op::Param(_) | Op::Const(..) | Op::Delta | Op::DeltaC => 0.0,
                    Op::Neg(_) | Op::Conj(_) | Op::Re(_) | Op::Im(_) => 0.0,
                    Op::AbsRe(_) | Op::AbsIm(_) => 0.5,
                    Op::DiffAbsRe(..) | Op::DiffAbsIm(..) => 2.0,
                    Op::Add(..) | Op::Sub(..) | Op::Scale(..) => 2.0,
                    Op::Norm(_) => 3.0,
                    Op::Sqr(_) => 5.0,
                    Op::Mul(..) => 6.0,
                    Op::PowI(_, n) => {
                        let bits = 31 - n.leading_zeros();
                        5.0 * bits as f64 + 6.0 * (n.count_ones() - 1) as f64
                    }
                    Op::Div(..) => 15.0,
                    Op::Func(Func::Tan | Func::Tanh, _) => 18.0,
                    Op::Func(Func::Sin | Func::Cos | Func::Sinh | Func::Cosh, _) => 8.0,
                    Op::Func(Func::SinSmall | Func::SinhSmall | Func::Expm1, _) => 10.0,
                    Op::DiffTanh(..) | Op::DiffTan(..) => 50.0,
                    Op::DiffLog(..) => 45.0,
                    Op::DiffSqrt(..) => 30.0,
                    Op::DiffPow(..) => 90.0,
                    Op::Func(..) => 4.0,
                    Op::Pow(..) => 12.0,
                    Op::Var(_) | Op::MaxIter => 0.0,
                    Op::Cmp(..) | Op::And(..) | Op::Or(..) | Op::Select(..) => 1.0,
                    Op::Round(..) => 2.0,
                })
                .sum::<f64>()
        })
        .collect();
    let mean = per_phase.iter().sum::<f64>() / per_phase.len().max(1) as f64;
    (1.5 * (mean + LOOP) / MANDELBROT).max(1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub enum CustomError {
    Ir(fractadyne_core::ir::IrError),
    /// A constant or parameter outside `f32`'s range, which the GPU cannot hold.
    OutOfRange(f64),
    /// The fixed shader's `marker` is missing or not unique (a shader edit broke the slots).
    Marker(&'static str),
    /// naga rejected the generated module — a code generator bug, reported rather than handed to
    /// the driver.
    Invalid(String),
}

impl std::fmt::Display for CustomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CustomError::Ir(e) => write!(f, "{e}"),
            CustomError::OutOfRange(v) => write!(f, "constant {v:e} is outside the GPU's range"),
            CustomError::Marker(m) => write!(f, "shader slot {m} missing or duplicated"),
            CustomError::Invalid(e) => write!(f, "generated shader rejected: {e}"),
        }
    }
}

impl std::error::Error for CustomError {}

impl From<fractadyne_core::ir::IrError> for CustomError {
    fn from(e: fractadyne_core::ir::IrError) -> Self {
        CustomError::Ir(e)
    }
}

/// How many parameters the iterate uniform holds (`IterU.cparam`): as many as a formula may have,
/// then a slice's slope and offset (`ir::slice`).
pub const PARAMS: usize = fractadyne_core::ir::slice::ROWS;

/// Which parameters `formula` reads (`p3` alone, say, reads the third and not the first two).
pub fn params_read(formula: &Formula) -> Result<[bool; PARAMS], CustomError> {
    let mut read = [false; PARAMS];
    for op in formula.init().into_iter().chain(formula.phases()).flat_map(|p| p.insts()) {
        if let Op::Param(p) = *op {
            let n = p as usize + 1;
            *read.get_mut(p as usize).ok_or_else(|| CustomError::Invalid(format!("{n} parameters; a formula has at most {PARAMS}")))? = true;
        }
    }
    Ok(read)
}

/// The parameters' values as the iterate uniform holds them. One the formula does not read is 0
/// whatever its value: it is never refused, and never tells two pictures apart.
fn param_rows(params: &[(f64, f64)], read: &[bool; PARAMS]) -> Result<[[f32; 4]; PARAMS], CustomError> {
    let need = read.iter().rposition(|r| *r).map_or(0, |i| i + 1);
    if params.len() < need {
        return Err(fractadyne_core::ir::IrError::MissingParam {
            index: (need - 1) as u16,
            supplied: params.len(),
        }
        .into());
    }
    let mut rows = [[0.0; 4]; PARAMS];
    for ((row, &(re, im)), _) in rows.iter_mut().zip(params).zip(read).filter(|(_, r)| **r) {
        let ((a, b), (c, d)) = (df_parts(re)?, df_parts(im)?);
        *row = [a, b, c, d];
    }
    Ok(rows)
}

/// [`CustomShader::picture`]: the module's key and every bit of the values.
fn picture_key(key: u64, params: &[[f32; 4]; PARAMS]) -> u64 {
    let mut bytes = key.to_le_bytes().to_vec();
    bytes.extend(params.iter().flatten().flat_map(|v| v.to_bits().to_le_bytes()));
    fnv1a(&bytes)
}

/// The iterate uniform's parameter rows (`IterU.cparam`) for a frame: zeros for a built-in.
pub(crate) fn uniform_params(custom: Option<&CustomShader>) -> [[f32; 4]; PARAMS] {
    custom.map_or([[0.0; 4]; PARAMS], |c| c.params)
}

impl CustomShader {
    /// Whether the formula reads parameter `param` (0 for `p1`).
    pub fn reads(&self, param: usize) -> bool {
        self.reads.get(param).copied().unwrap_or(false)
    }

    /// The same, its picture told apart by `tag` as well: what it draws depends on something the
    /// rows do not hold (a slice's anchor, whose digits past `f64` pick another plane at depth).
    pub fn tagged(self, tag: &[u8]) -> CustomShader {
        let mut bytes = self.picture.to_le_bytes().to_vec();
        bytes.extend(tag);
        CustomShader { picture: fnv1a(&bytes), ..self }
    }

    /// The same formula with other values: the module, and so its compiled pipelines, as they are.
    pub fn with_params(&self, params: &[(f64, f64)]) -> Result<CustomShader, CustomError> {
        let params = param_rows(params, &self.reads)?;
        Ok(CustomShader { params, picture: picture_key(self.key, &params), ..self.clone() })
    }
}

/// Build (and validate) the shader module for `formula`, for the parameter values `params`, which
/// the module itself does not hold.
pub fn build(formula: &Formula, params: &[(f64, f64)]) -> Result<CustomShader, CustomError> {
    build_with(formula, params, None)
}

/// [`build`] for a formula with a test of its own, carrying its derivative
/// ([`fractadyne_core::ir::deriv::with_derivative`]) so a settled orbit's distance lane holds the
/// distance estimate (design/custom-formulas.md §12): for a Julia view (`julia`, the pixel is `z₀`)
/// or the parameter plane. `Ok(None)` for a formula without a test, or one whose iterate has no
/// complex derivative.
pub fn build_settled(
    formula: &Formula,
    params: &[(f64, f64)],
    julia: bool,
) -> Result<Option<CustomShader>, CustomError> {
    if !formula.has_bailout() {
        return Ok(None);
    }
    let Ok(derived) = fractadyne_core::ir::deriv::with_derivative(formula, julia) else {
        return Ok(None);
    };
    build_with(
        &derived,
        params,
        Some(fractadyne_core::ir::deriv::dz_var(formula)),
    )
    .map(Some)
}

/// [`build`], and with `dz` the variable a derived formula carries the iterate's derivative in.
fn build_with(
    formula: &Formula,
    params: &[(f64, f64)],
    dz: Option<u16>,
) -> Result<CustomShader, CustomError> {
    let reads = params_read(formula)?;
    let params = param_rows(params, &reads)?;
    let power = formula.escape_degree().filter(|d| *d > 1.0 && d.is_finite()).unwrap_or(2.0) as f32;
    let (mut step, precision) = step_source(formula)?;
    let perturbation = fractadyne_core::ir::perturb::perturbed_formula(formula);
    match &perturbation {
        Ok(p) => {
            step.push_str(&pstep_source(p)?);
            step.push_str(&fstep_source(p)?);
            step.push_str(&fxstep_source(p)?);
        }
        // Never dispatched (the app renders a non-perturbable formula directly), but the
        // perturbation paths call them, so they must exist.
        Err(_) => step.push_str(
            "fn custom_pstep(z: Cdf, dz: Cdf, dc: Cdf, iter: u32) -> Cdf { return dz; }
fn custom_fstep(z: Cdf, dz: Fe, dc: Fe, iter: u32) -> Fe { return dz; }
fn custom_fxstep(z: Fe, dz: Fe, dc: Fe, iter: u32) -> Fe { return dz; }
",
        ),
    }
    step.push_str(&format!(
        "const CUSTOM_PHASES: u32 = {}u;\n",
        formula.phases().len()
    ));
    let source = splice(
        &step,
        power,
        formula.init().is_some(),
        formula.has_bailout(),
        dz,
    )?;
    validate(&source)?;
    let key = fnv1a(source.as_bytes());
    Ok(CustomShader {
        key,
        picture: picture_key(key, &params),
        params,
        reads,
        source: source.into(),
        power,
        precision,
        cost_factor: cost_factor(formula),
        perturbation: perturbation.map(|_| ()),
        resumable: !formula.has_sections(),
        settles: formula.has_bailout(),
        distance: dz.is_some(),
    })
}

/// `custom_step(…, iter)`-style dispatch over the phases: `name{k}(args)` for phase `iter mod n`.
fn phase_dispatch(out: &mut String, name: &str, args: &str, n: usize) {
    if n == 1 {
        out.push_str(&format!("    return {name}0({args});\n"));
    } else {
        out.push_str(&format!("    switch (iter % {n}u) {{\n"));
        for k in 0..n - 1 {
            out.push_str(&format!("        case {k}u: {{ return {name}{k}({args}); }}\n"));
        }
        out.push_str(&format!("        default: {{ return {name}{}({args}); }}\n", n - 1));
        out.push_str("    }\n");
    }
}

/// The generated functions: one per phase, and `custom_step` choosing by iteration.
fn step_source(formula: &Formula) -> Result<(String, Precision), CustomError> {
    let mut out = String::new();
    let mut precision = Precision::Df32;
    // Fractint's persistent variables and the bailout's verdict: per-invocation globals, zero (and
    // `true`) at the start of every pixel, set by the init section and each step.
    for j in 0..formula.vars() {
        out.push_str(&format!("var<private> cv{j}: Cdf;\n"));
    }
    if formula.has_bailout() {
        out.push_str("var<private> cv_go: bool = true;\n");
    }
    if let Some(init) = formula.init() {
        out.push_str("fn custom_init(z: Cdf, c: Cdf) -> Cdf {\n");
        if phase_body(init, &mut out)? == Precision::F32 {
            precision = Precision::F32;
        }
        out.push_str("}\n");
    }
    for (k, prog) in formula.phases().iter().enumerate() {
        out.push_str(&format!("fn custom_phase{k}(z: Cdf, c: Cdf, zp: Cdf) -> Cdf {{\n"));
        if phase_body(prog, &mut out)? == Precision::F32 {
            precision = Precision::F32;
        }
        out.push_str("}\n");
    }
    out.push_str("fn custom_step(z: Cdf, c: Cdf, zp: Cdf, iter: u32) -> Cdf {\n");
    phase_dispatch(&mut out, "custom_phase", "z, c, zp", formula.phases().len());
    out.push_str("}\n");
    out.push_str(F32_HELPERS);
    out.push_str(FE_HELPERS);
    Ok((out, precision))
}

/// The perturbed step: `custom_pstep(Z, δz, δc, iter)` → δz', over `custom_pphase{k}(Z, C, δz, δc)`
/// with `C` the REFERENCE's c — the Julia constant, or the view center less the reference offset
/// (which is how the perturbation paths define δc: pixel − reference).
fn pstep_source(perturbed: &Formula) -> Result<String, CustomError> {
    let mut out = String::new();
    for (k, prog) in perturbed.phases().iter().enumerate() {
        out.push_str(&format!("fn custom_pphase{k}(z: Cdf, c: Cdf, dz: Cdf, dc: Cdf) -> Cdf {{\n"));
        phase_body(prog, &mut out)?;
        out.push_str("}\n");
    }
    out.push_str(
        "fn custom_cref() -> Cdf {
    if (iu.julia == 1u) {
        return cset(vec2<f32>(iu.julia_c.x, iu.julia_c.z), vec2<f32>(iu.julia_c.y, iu.julia_c.w));
    }
    let dsc = exp2(f32(iu.delta_exp));
    return cset(
        df_sub(vec2<f32>(iu.center.x, iu.center.z), df_mul_f32(vec2<f32>(iu.ref_offset.x, iu.ref_offset.z), dsc)),
        df_sub(vec2<f32>(iu.center.y, iu.center.w), df_mul_f32(vec2<f32>(iu.ref_offset.y, iu.ref_offset.w), dsc)),
    );
}
fn custom_pstep(z: Cdf, dz: Cdf, dc: Cdf, iter: u32) -> Cdf {
    let c = custom_cref();
",
    );
    phase_dispatch(&mut out, "custom_pphase", "z, c, dz, dc", perturbed.phases().len());
    out.push_str("}\n");
    Ok(out)
}

/// One `let` per instruction. In a perturbed program (the df32 step), a product of a perturbation
/// and a full-size `B ± P` takes the latter as [`wide_operand`] forms it.
fn phase_body(prog: &Program, out: &mut String) -> Result<Precision, CustomError> {
    let mut precision = Precision::Df32;
    let v = |i: Val| format!("v{}", i.index());
    let class = classes(prog);
    let small = |x: Val| class[x.index()] == Class::Small;
    let wide = |x: Val| wide_operand(prog, &class, x, &v);
    for (i, op) in prog.insts().iter().enumerate() {
        let folded = match *op {
            Op::Mul(a, b) if small(a) && !small(b) => wide(b).map(|w| format!("c_mul({}, {w})", v(a))),
            Op::Mul(a, b) if small(b) && !small(a) => wide(a).map(|w| format!("c_mul({w}, {})", v(b))),
            _ => None,
        };
        let (expr, f32_tier) = match folded {
            Some(e) => (e, false),
            None => cdf_expr(i, op, &v, out)?,
        };
        if f32_tier {
            precision = Precision::F32;
        }
        out.push_str(&format!("    let v{i} = {expr};\n"));
    }
    // A `.frm`-style step's persistent variables and bailout: every value is computed above, so
    // setting them now cannot change what the step read.
    for &(j, val) in prog.vars() {
        out.push_str(&format!("    cv{j} = v{};\n", val.index()));
    }
    if let Some(c) = prog.cond() {
        out.push_str(&format!("    cv_go = v{}.re.x != 0.0;\n", c.index()));
    }
    out.push_str(&format!("    return v{};\n", prog.out().index()));
    Ok(precision)
}

/// The df32 expression for instruction `i`, with operands named by `v`, and whether it runs at the
/// `f32` tier. A power chain's temporaries go to `out` first.
fn cdf_expr(
    i: usize,
    op: &Op,
    v: &dyn Fn(Val) -> String,
    out: &mut String,
) -> Result<(String, bool), CustomError> {
    let mut f32_tier = false;
    let expr = match *op {
        Op::Z => "z".to_string(),
        Op::C => "c".to_string(),
        Op::ZPrev => "zp".to_string(),
        // From the uniform, which a new value changes without a new module (`CustomShader::params`).
        Op::Param(p) => format!("cset(iu.cparam[{p}].xy, iu.cparam[{p}].zw)"),
        Op::Const(re, im) => format!("cset({}, {})", df(re)?, df(im)?),
        Op::Add(a, b) => format!("c_add({}, {})", v(a), v(b)),
        Op::Sub(a, b) => format!("c_sub({}, {})", v(a), v(b)),
        Op::Mul(a, b) => format!("c_mul({}, {})", v(a), v(b)),
        Op::Div(a, b) => format!("c_div({}, {})", v(a), v(b)),
        Op::Sqr(a) => format!("c_sqr({})", v(a)),
        Op::PowI(a, n) => power_chain(i, &v(a), n, "c_sqr", "c_mul", out),
        Op::Scale(a, k) => {
            if (k as f32) as f64 == k {
                format!("c_scale({}, {})", v(a), lit(k as f32))
            } else {
                let d = df(k)?;
                format!("cset(df_mul({a}.re, {d}), df_mul({a}.im, {d}))", a = v(a))
            }
        }
        Op::Neg(a) => format!("cset(-{a}.re, -{a}.im)", a = v(a)),
        Op::Conj(a) => format!("c_conj({})", v(a)),
        Op::AbsRe(a) => format!("cset(df_abs({a}.re), {a}.im)", a = v(a)),
        Op::AbsIm(a) => format!("cset({a}.re, df_abs({a}.im))", a = v(a)),
        Op::Re(a) => format!("cset({}.re, vec2<f32>(0.0, 0.0))", v(a)),
        Op::Im(a) => format!("cset({}.im, vec2<f32>(0.0, 0.0))", v(a)),
        Op::Norm(a) => format!(
            "cset(df_add(df_mul({a}.re, {a}.re), df_mul({a}.im, {a}.im)), vec2<f32>(0.0, 0.0))",
            a = v(a)
        ),
        // Perturbed programs (`ir::perturb`): δz, δc, and the abs folds' diffabs.
        Op::Delta => "dz".to_string(),
        Op::DeltaC => "dc".to_string(),
        Op::DiffAbsRe(b, p) => format!("cset(df_diffabs({b}.re, {p}.re), {p}.im)", b = v(b), p = v(p)),
        Op::DiffAbsIm(b, p) => format!("cset({p}.re, df_diffabs({b}.im, {p}.im))", b = v(b), p = v(p)),
        Op::Pow(a, b) => {
            f32_tier = true;
            format!("cf_pow({}, {})", v(a), v(b))
        }
        Op::DiffTanh(b, p) => {
            f32_tier = true;
            format!("cf_tanh_diff({}, {})", v(b), v(p))
        }
        Op::DiffTan(b, p) => {
            f32_tier = true;
            format!("cf_tan_diff({}, {})", v(b), v(p))
        }
        Op::DiffLog(b, p) => {
            f32_tier = true;
            format!("cf_log_diff({}, {})", v(b), v(p))
        }
        Op::DiffSqrt(b, p) => {
            f32_tier = true;
            format!("cf_sqrt_diff({}, {})", v(b), v(p))
        }
        Op::DiffPow(b, p, k) => {
            f32_tier = true;
            format!("cf_pow_diff({}, {}, {})", v(b), v(p), v(k))
        }
        Op::Func(f, a) => {
            f32_tier = true;
            format!("cf_{}({})", func_name(f), v(a))
        }
        // `.frm`-style formulas: persistent variables, comparisons of real parts in df32, and an
        // `if` block's choice.
        Op::Var(j) => format!("cv{j}"),
        Op::Cmp(cmp, a, b) => {
            let code = match cmp {
                Cmp::Lt => 0,
                Cmp::Le => 1,
                Cmp::Gt => 2,
                Cmp::Ge => 3,
                Cmp::Eq => 4,
                Cmp::Ne => 5,
            };
            format!("cf_cmp(df_order({}.re, {}.re), {code}u)", v(a), v(b))
        }
        Op::And(a, b) => format!("cf_bool({}.re.x != 0.0 && {}.re.x != 0.0)", v(a), v(b)),
        Op::Or(a, b) => format!("cf_bool({}.re.x != 0.0 || {}.re.x != 0.0)", v(a), v(b)),
        Op::Select(c, a, b) => format!("cf_select({}, {}, {})", v(c), v(a), v(b)),
        // The iteration cap from the uniform (it changes with the budget; a baked constant would
        // need a new module each time).
        Op::MaxIter => "cset(df_from_u32(iu.max_iter), vec2<f32>(0.0, 0.0))".to_string(),
        Op::Round(r, a) => {
            let code = match r {
                Round::Floor => 0,
                Round::Ceil => 1,
                Round::Trunc => 2,
                Round::Nearest => 3,
            };
            format!("cset(df_round({a}.re, {code}u), df_round({a}.im, {code}u))", a = v(a))
        }
    };
    Ok((expr, f32_tier))
}

fn func_name(f: Func) -> &'static str {
    match f {
        Func::Exp => "exp",
        Func::Log => "log",
        Func::Sqrt => "sqrt",
        Func::Sin => "sin",
        Func::Cos => "cos",
        Func::Tan => "tan",
        Func::Sinh => "sinh",
        Func::Cosh => "cosh",
        Func::Tanh => "tanh",
        Func::SinSmall => "sin_small",
        Func::SinhSmall => "sinh_small",
        Func::Expm1 => "expm1",
    }
}

/// The CPU interpreter's integer-power chain: square, and multiply by the base on each set bit
/// below the top one. Its temporaries go to `out`; the last one's name is returned.
fn power_chain(i: usize, base: &str, n: u32, sqr: &str, mul: &str, out: &mut String) -> String {
    let mut r = base.to_string();
    for (j, bit) in (0..31 - n.leading_zeros()).rev().enumerate() {
        let t = format!("v{i}_{j}");
        let sq = format!("{sqr}({r})");
        let e = if (n >> bit) & 1 == 1 { format!("{mul}({sq}, {base})") } else { sq };
        out.push_str(&format!("    let {t} = {e};\n"));
        r = t;
    }
    r
}

/// How the floatexp step carries a value of a perturbed program (`fphase_body`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Reference-side (no δ in it): df32, as the df32 step computes it.
    Ref,
    /// A reference value plus a perturbation (`W = B + P`, `B + P/2`): full size, so df32 holds
    /// it — the perturbation's own digits below df32's reach are negligible beside `B`.
    Full,
    /// A perturbation: floatexp, which never underflows.
    Small,
}

/// Whether [`fphase_body`] carries `op` as a perturbation (floatexp), given which operands are:
/// the guards of its floatexp forms, so that the df32 step's [`classes`] are the floatexp step's.
fn small_form(op: &Op, small: &dyn Fn(Val) -> bool) -> bool {
    match *op {
        Op::Delta | Op::DeltaC => true,
        Op::Add(a, b) | Op::Sub(a, b) => small(a) && small(b),
        Op::Mul(a, b) => small(a) || small(b),
        Op::Div(a, _) => small(a),
        Op::Sqr(a) | Op::PowI(a, _) | Op::Scale(a, _) | Op::Neg(a) | Op::Conj(a) | Op::Re(a) | Op::Im(a) | Op::Norm(a) => {
            small(a)
        }
        Op::DiffAbsRe(_, p)
        | Op::DiffAbsIm(_, p)
        | Op::DiffTanh(_, p)
        | Op::DiffTan(_, p)
        | Op::DiffLog(_, p)
        | Op::DiffSqrt(_, p)
        | Op::DiffPow(_, p, _) => small(p),
        Op::Func(Func::SinSmall | Func::SinhSmall | Func::Expm1, a) => small(a),
        _ => false,
    }
}

/// Every value's [`Class`] in a program, as [`fphase_body`] assigns them (all `Ref` where there is
/// no δ: a direct step).
fn classes(prog: &Program) -> Vec<Class> {
    let mut class: Vec<Class> = Vec::with_capacity(prog.insts().len());
    for op in prog.insts() {
        let cl = if small_form(op, &|x: Val| class[x.index()] == Class::Small) {
            Class::Small
        } else if op.operands().all(|x| class[x.index()] == Class::Ref) {
            Class::Ref
        } else {
            Class::Full
        };
        class.push(cl);
    }
    class
}

/// ⭐The full-size `W = B ± P` a product takes, formed by `c_add_lo` (mandelbrot.wgsl): the reference
/// value's low word KEPT (GitHub #5, 2026-11-16). A df32 add or scale rounds to f32 on the GPU (the
/// add residuals are dropped, `EFT_ADD_RESIDUALS`), and the plain forms `c_scale(Z, 2.0)` and
/// `c_add(2Z, δz)` took the orbit sample's low word with them before it multiplied δz. Along a
/// near-periodic reference that rounding repeats every cycle, so the error ADDS UP instead of
/// walking: a custom z²+c at a deep minibrot (validation corpus 13, 4.9e141×) lost ~2.5e-8 of δz
/// per step, linearly, 25–50× the built-in's √N walk, and its escape counts were a median 13
/// iterations off (the per-pixel trace, `local/issue5`). A reference operand that is `k·B` for
/// `k = ±2^j` is scaled limb by limb, which is exact. `p` writes a perturbation operand as df32.
/// `None`: `x` is not a reference value plus or minus a perturbation. The value `x` itself is still
/// computed as before for anything else that reads it: `c_add_lo` is no normalized df32 value.
/// ⛔Distributing the product instead (2·(B·P) + P², the built-in Mandelbrot's form) keeps the low
/// word too, but the extra floatexp operations cost 32% at z²+c and 3.8x for the built-in Buffalo 5
/// that copies these rules, and its passes overran the GPU timeout (two device losses, 2026-11-16).
fn wide_operand(prog: &Program, class: &[Class], x: Val, p: &dyn Fn(Val) -> String) -> Option<String> {
    if class[x.index()] != Class::Full {
        return None;
    }
    let is = |y: Val, c: Class| class[y.index()] == c;
    let r = |y: Val| match prog.insts()[y.index()] {
        Op::Scale(a, k) if is(a, Class::Ref) && pow2(k) => {
            format!("cset(v{a}.re * {k}, v{a}.im * {k})", a = a.index(), k = lit(k as f32))
        }
        _ => format!("v{}", y.index()),
    };
    let neg = |e: String| format!("cset(-({e}).re, -({e}).im)");
    match prog.insts()[x.index()] {
        Op::Add(a, b) if is(a, Class::Ref) && is(b, Class::Small) => Some(format!("c_add_lo({}, {})", r(a), p(b))),
        Op::Add(a, b) if is(a, Class::Small) && is(b, Class::Ref) => Some(format!("c_add_lo({}, {})", r(b), p(a))),
        Op::Sub(a, b) if is(a, Class::Ref) && is(b, Class::Small) => Some(format!("c_add_lo({}, {})", r(a), neg(p(b)))),
        Op::Sub(a, b) if is(a, Class::Small) && is(b, Class::Ref) => Some(format!("c_add_lo({}, {})", neg(r(b)), p(a))),
        _ => None,
    }
}

/// `k = ±2^j` within f32's normal range: a scale by it is exact limb by limb.
fn pow2(k: f64) -> bool {
    let f = k as f32;
    let bits = f.to_bits();
    let e = (bits >> 23) & 0xff;
    f as f64 == k && bits & 0x007f_ffff == 0 && e != 0 && e != 0xff
}

/// The floatexp perturbed step: `custom_fstep(Z, δz, δc, iter)` → δz' with δz, δc and every
/// perturbation in between in floatexp (`Fe`), so nothing underflows past f32's exponent floor
/// (1e-38) — which is where the df32 step stops, at ~1e36×. Reference-side and full-size values
/// stay df32. Same phases and `C` as [`pstep_source`].
fn fstep_source(perturbed: &Formula) -> Result<String, CustomError> {
    let mut out = String::new();
    for (k, prog) in perturbed.phases().iter().enumerate() {
        out.push_str(&format!("fn custom_fphase{k}(z: Cdf, c: Cdf, dz: Fe, dc: Fe) -> Fe {{\n"));
        fphase_body(prog, &mut out)?;
        out.push_str("}\n");
    }
    out.push_str("fn custom_fstep(z: Cdf, dz: Fe, dc: Fe, iter: u32) -> Fe {\n    let c = custom_cref();\n");
    phase_dispatch(&mut out, "custom_fphase", "z, c, dz, dc", perturbed.phases().len());
    out.push_str("}\n");
    Ok(out)
}

/// One `let` per instruction of a perturbed program, each value in its [`Class`]'s form. The
/// rule table (`ir::perturb`) only ever combines a perturbation with a full-size value by `·`,
/// `/`, a fold or a difference function, and adds one to a reference value to make a `Full` —
/// all of which have floatexp forms. Anything else still gets code: a perturbation where df32 is
/// needed is collapsed to df32 (exact while it is inside f32's range, as the df32 step has it).
fn fphase_body(prog: &Program, out: &mut String) -> Result<(), CustomError> {
    let mut class: Vec<Class> = Vec::with_capacity(prog.insts().len());
    for (i, op) in prog.insts().iter().enumerate() {
        let c = |x: Val| class[x.index()];
        let v = |x: Val| format!("v{}", x.index());
        let small = |x: Val| c(x) == Class::Small;
        // An operand as df32, collapsing a perturbation.
        let d = |x: Val| if small(x) { format!("fe_to_cdf(v{})", x.index()) } else { v(x) };
        // A product's full-size operand, its reference's low word kept (`wide_operand`).
        let wide = |x: Val| wide_operand(prog, &class, x, &|y: Val| format!("fe_to_cdf(v{})", y.index())).unwrap_or_else(|| v(x));
        let fe = match *op {
            Op::Delta => Some("dz".to_string()),
            Op::DeltaC => Some("dc".to_string()),
            Op::Add(a, b) if small(a) && small(b) => Some(format!("fe_add({}, {})", v(a), v(b))),
            Op::Sub(a, b) if small(a) && small(b) => Some(format!("fe_sub({}, {})", v(a), v(b))),
            Op::Mul(a, b) if small(a) && small(b) => Some(format!("fe_mul({}, {})", v(a), v(b))),
            Op::Mul(a, b) if small(a) => Some(format!("fe_mul_cdf({}, {})", v(a), wide(b))),
            Op::Mul(a, b) if small(b) => Some(format!("fe_mul_cdf({}, {})", v(b), wide(a))),
            Op::Div(a, b) if small(a) && small(b) => Some(format!("fe_div({}, {})", v(a), v(b))),
            Op::Div(a, b) if small(a) => Some(format!("fe_div_cdf({}, {})", v(a), v(b))),
            Op::Sqr(a) if small(a) => Some(format!("fe_sqr({})", v(a))),
            Op::PowI(a, n) if small(a) => Some(power_chain(i, &v(a), n, "fe_sqr", "fe_mul", out)),
            Op::Scale(a, k) if small(a) => Some(if (k as f32) as f64 == k {
                format!("fe_scale({}, {})", v(a), lit(k as f32))
            } else {
                let dk = df(k)?;
                format!("fe_norm(cset(df_mul({a}.m.re, {dk}), df_mul({a}.m.im, {dk})), {a}.e)", a = v(a))
            }),
            Op::Neg(a) if small(a) => Some(format!("fe_neg({})", v(a))),
            Op::Conj(a) if small(a) => Some(format!("fe_conj({})", v(a))),
            Op::Re(a) if small(a) => Some(format!("fe_re({})", v(a))),
            Op::Im(a) if small(a) => Some(format!("fe_im({})", v(a))),
            Op::Norm(a) if small(a) => Some(format!("fe_re(fe_mul({a}, fe_conj({a})))", a = v(a))),
            Op::DiffAbsRe(b, p) if small(p) => Some(format!(
                "fe_from_sf(sf_diffabs(sf_from_df({b}.re), sf_re({p})), sf_im({p}))",
                b = d(b),
                p = v(p)
            )),
            Op::DiffAbsIm(b, p) if small(p) => Some(format!(
                "fe_from_sf(sf_re({p}), sf_diffabs(sf_from_df({b}.im), sf_im({p})))",
                b = d(b),
                p = v(p)
            )),
            Op::DiffTanh(b, p) if small(p) => Some(format!("fe_tanh_diff({}, {})", d(b), v(p))),
            Op::DiffTan(b, p) if small(p) => Some(format!("fe_tan_diff({}, {})", d(b), v(p))),
            Op::DiffLog(b, p) if small(p) => Some(format!("fe_log_diff({}, {})", d(b), v(p))),
            Op::DiffSqrt(b, p) if small(p) => Some(format!("fe_sqrt_diff({}, {})", d(b), v(p))),
            Op::DiffPow(b, p, k) if small(p) => Some(format!("fe_pow_diff({}, {}, {})", d(b), v(p), d(k))),
            Op::Func(f @ (Func::SinSmall | Func::SinhSmall | Func::Expm1), a) if small(a) => {
                Some(format!("fe_{}({})", func_name(f), v(a)))
            }
            _ => None,
        };
        debug_assert_eq!(fe.is_some(), small_form(op, &small), "`small_form` mirrors the floatexp forms: {op:?}");
        let (expr, cl) = match fe {
            Some(e) => (e, Class::Small),
            None => {
                if matches!(op, Op::ZPrev) {
                    return Err(CustomError::Invalid("the previous iterate in a perturbed step".into()));
                }
                let all_ref = op.operands().all(|x| c(x) == Class::Ref);
                let (e, _) = cdf_expr(i, op, &d, out)?;
                (e, if all_ref { Class::Ref } else { Class::Full })
            }
        };
        out.push_str(&format!("    let v{i} = {expr};\n"));
        class.push(cl);
    }
    let o = prog.out().index();
    if class[o] == Class::Small {
        out.push_str(&format!("    return v{o};\n"));
    } else {
        out.push_str(&format!("    return fe_from_cdf(v{o});\n"));
    }
    Ok(())
}

/// The floatexp step for a reference sample stored EXTENDED-RANGE: `custom_fxstep(Z, δz, δc, iter)`
/// with `Z` itself in floatexp. GitHub #5: a reference passing close to a minibrot's nucleus dips
/// below f32's range once per period (|Z| ~ 1e-71 at the validation corpus's 1e141×), and
/// [`fstep_source`]'s step reads `Z` as df32 — 0 at a dip — so the `2Z·δz` term vanished there,
/// every pixel's δz collapsed to δc once per period, and the view rendered as solid interior where
/// the built-in families (which decode the dip, `orbit_fe`) show the minibrot. Here EVERY value is
/// floatexp: a reference-side value may be as small as the dip, and `B + P` is no longer full size.
/// It runs only on a dip sample ([`fe_advance`]), so the cost of the wider arithmetic is paid about
/// once per period. Same phases and `C` as [`fstep_source`].
fn fxstep_source(perturbed: &Formula) -> Result<String, CustomError> {
    let mut out = String::new();
    for (k, prog) in perturbed.phases().iter().enumerate() {
        out.push_str(&format!("fn custom_fxphase{k}(z: Fe, c: Cdf, dz: Fe, dc: Fe) -> Fe {{\n"));
        fxphase_body(prog, &mut out)?;
        out.push_str("}\n");
    }
    out.push_str("fn custom_fxstep(z: Fe, dz: Fe, dc: Fe, iter: u32) -> Fe {\n    let c = custom_cref();\n");
    phase_dispatch(&mut out, "custom_fxphase", "z, c, dz, dc", perturbed.phases().len());
    out.push_str("}\n");
    Ok(out)
}

/// One floatexp `let` per instruction of a perturbed program, for [`fxstep_source`]. The arithmetic
/// and the folds have floatexp forms; anything else (a function of a reference value, a power, a
/// comparison) is computed in df32 from its collapsed operands and widened back, which is what
/// [`fphase_body`] computes for it on every other step.
fn fxphase_body(prog: &Program, out: &mut String) -> Result<(), CustomError> {
    let v = |x: Val| format!("v{}", x.index());
    // An operand as df32 (the collapse the df32 forms need).
    let d = |x: Val| format!("fe_to_cdf(v{})", x.index());
    for (i, op) in prog.insts().iter().enumerate() {
        let fe = match *op {
            Op::Z => Some("z".to_string()),
            Op::Delta => Some("dz".to_string()),
            Op::DeltaC => Some("dc".to_string()),
            Op::ZPrev => return Err(CustomError::Invalid("the previous iterate in a perturbed step".into())),
            Op::Add(a, b) => Some(format!("fe_add({}, {})", v(a), v(b))),
            Op::Sub(a, b) => Some(format!("fe_sub({}, {})", v(a), v(b))),
            Op::Mul(a, b) => Some(format!("fe_mul({}, {})", v(a), v(b))),
            Op::Div(a, b) => Some(format!("fe_div({}, {})", v(a), v(b))),
            Op::Sqr(a) => Some(format!("fe_sqr({})", v(a))),
            Op::PowI(a, n) => Some(power_chain(i, &v(a), n, "fe_sqr", "fe_mul", out)),
            Op::Scale(a, k) => Some(if (k as f32) as f64 == k {
                format!("fe_scale({}, {})", v(a), lit(k as f32))
            } else {
                let dk = df(k)?;
                format!("fe_norm(cset(df_mul({a}.m.re, {dk}), df_mul({a}.m.im, {dk})), {a}.e)", a = v(a))
            }),
            Op::Neg(a) => Some(format!("fe_neg({})", v(a))),
            Op::Conj(a) => Some(format!("fe_conj({})", v(a))),
            Op::Re(a) => Some(format!("fe_re({})", v(a))),
            Op::Im(a) => Some(format!("fe_im({})", v(a))),
            Op::Norm(a) => Some(format!("fe_re(fe_mul({a}, fe_conj({a})))", a = v(a))),
            Op::DiffAbsRe(b, p) => {
                Some(format!("fe_from_sf(sf_diffabs(sf_re({b}), sf_re({p})), sf_im({p}))", b = v(b), p = v(p)))
            }
            Op::DiffAbsIm(b, p) => {
                Some(format!("fe_from_sf(sf_re({p}), sf_diffabs(sf_im({b}), sf_im({p})))", b = v(b), p = v(p)))
            }
            Op::DiffTanh(b, p) => Some(format!("fe_tanh_diff({}, {})", d(b), v(p))),
            Op::DiffTan(b, p) => Some(format!("fe_tan_diff({}, {})", d(b), v(p))),
            Op::DiffLog(b, p) => Some(format!("fe_log_diff({}, {})", d(b), v(p))),
            Op::DiffSqrt(b, p) => Some(format!("fe_sqrt_diff({}, {})", d(b), v(p))),
            Op::DiffPow(b, p, k) => Some(format!("fe_pow_diff({}, {}, {})", d(b), v(p), d(k))),
            Op::Func(f @ (Func::SinSmall | Func::SinhSmall | Func::Expm1), a) => {
                Some(format!("fe_{}({})", func_name(f), v(a)))
            }
            _ => None,
        };
        let expr = match fe {
            Some(e) => e,
            None => format!("fe_from_cdf({})", cdf_expr(i, op, &d, out)?.0),
        };
        out.push_str(&format!("    let v{i} = {expr};\n"));
    }
    out.push_str(&format!("    return v{};\n", prog.out().index()));
    Ok(())
}

/// `f32` complex elementary functions over the high words (the `Precision::F32` tier). Same
/// formulas and branch choices as the CPU interpreter's `f64` ones.
const F32_HELPERS: &str = "\
fn cf_bool(t: bool) -> Cdf { return cset(vec2<f32>(select(0.0, 1.0, t), 0.0), vec2<f32>(0.0, 0.0)); }
// The order of two df32 values: −1, 0 or 1, and 2 where either is NaN (every comparison but != is
// then false, as on the CPU).
fn df_order(a: vec2<f32>, b: vec2<f32>) -> i32 {
    if (a.x != a.x || b.x != b.x) { return 2; }
    if (a.x < b.x) { return -1; }
    if (a.x > b.x) { return 1; }
    if (a.y < b.y) { return -1; }
    if (a.y > b.y) { return 1; }
    return 0;
}
// A comparison by code: 0 <, 1 <=, 2 >, 3 >=, 4 ==, 5 !=.
fn cf_cmp(o: i32, k: u32) -> Cdf {
    var t = false;
    switch (k) {
        case 0u: { t = o == -1; }
        case 1u: { t = o == -1 || o == 0; }
        case 2u: { t = o == 1; }
        case 3u: { t = o == 1 || o == 0; }
        case 4u: { t = o == 0; }
        default: { t = o != 0; }
    }
    return cf_bool(t);
}
fn cf_select(c: Cdf, a: Cdf, b: Cdf) -> Cdf {
    let t = c.re.x != 0.0;
    return cset(select(b.re, a.re, t), select(b.im, a.im, t));
}
// floor of a df32 value: a high word that is not an integer decides it alone (the low word is
// under half its ulp, so cannot carry the sum across an integer); an integer one adds the low
// word's floor.
fn df_floor(a: vec2<f32>) -> vec2<f32> {
    let h = floor(a.x);
    if (h != a.x) { return vec2<f32>(h, 0.0); }
    return quick_two_sum(h, floor(a.y));
}
// Rounding by code: 0 floor, 1 ceil, 2 toward zero, 3 Fractint's round, floor(x + 0.5).
fn df_round(a: vec2<f32>, k: u32) -> vec2<f32> {
    switch (k) {
        case 0u: { return df_floor(a); }
        case 1u: { return -df_floor(-a); }
        case 2u: { if (a.x < 0.0) { return -df_floor(-a); } return df_floor(a); }
        default: { return df_floor(df_add(a, vec2<f32>(0.5, 0.0))); }
    }
}
// An iteration count as df32: exact to 2^48.
fn df_from_u32(n: u32) -> vec2<f32> {
    let h = f32(n);
    return vec2<f32>(h, f32(i32(n) - i32(h)));
}
fn cf_make(x: f32, y: f32) -> Cdf { return cset(vec2<f32>(x, 0.0), vec2<f32>(y, 0.0)); }
fn cf_mul(a: Cdf, b: Cdf) -> Cdf {
    return cf_make(a.re.x * b.re.x - a.im.x * b.im.x, a.re.x * b.im.x + a.im.x * b.re.x);
}
fn cf_div(a: Cdf, b: Cdf) -> Cdf {
    let d = b.re.x * b.re.x + b.im.x * b.im.x;
    return cf_make((a.re.x * b.re.x + a.im.x * b.im.x) / d, (a.im.x * b.re.x - a.re.x * b.im.x) / d);
}
fn cf_exp(a: Cdf) -> Cdf { let r = exp(a.re.x); return cf_make(r * cos(a.im.x), r * sin(a.im.x)); }
fn cf_log(a: Cdf) -> Cdf {
    return cf_make(log(length(vec2<f32>(a.re.x, a.im.x))), atan2(a.im.x, a.re.x));
}
fn cf_sqrt(a: Cdf) -> Cdf {
    let x = a.re.x;
    let y = a.im.x;
    if (x == 0.0 && y == 0.0) { return cf_make(0.0, y); }
    let t = sqrt((abs(x) + length(vec2<f32>(x, y))) * 0.5);
    if (x >= 0.0) { return cf_make(t, y / (2.0 * t)); }
    return cf_make(abs(y) / (2.0 * t), select(t, -t, y < 0.0));
}
fn cf_sin(a: Cdf) -> Cdf { return cf_make(sin(a.re.x) * cosh(a.im.x), cos(a.re.x) * sinh(a.im.x)); }
fn cf_cos(a: Cdf) -> Cdf { return cf_make(cos(a.re.x) * cosh(a.im.x), -(sin(a.re.x) * sinh(a.im.x))); }
// tan and tanh as sin/cos (sinh/cosh) overflow f32 once the imaginary (real) part passes ~44 —
// inf/inf = NaN where the value is ±i (±1). The double-angle forms divided through by cosh 2y
// (cosh 2x) tend cleanly to the limit instead.
// The real tanh is clamped past 20, where it is ±1 in f32: a driver may compute it through exp,
// which overflows the same way.
fn rf_tanh(x: f32) -> f32 {
    if (abs(x) > 20.0) { return sign(x); }
    return tanh(x);
}
fn cf_tan(a: Cdf) -> Cdf {
    let ch = cosh(2.0 * a.im.x);
    let d = cos(2.0 * a.re.x) / ch + 1.0;
    return cf_make(sin(2.0 * a.re.x) / ch / d, rf_tanh(2.0 * a.im.x) / d);
}
fn cf_sinh(a: Cdf) -> Cdf { return cf_make(sinh(a.re.x) * cos(a.im.x), cosh(a.re.x) * sin(a.im.x)); }
fn cf_cosh(a: Cdf) -> Cdf { return cf_make(cosh(a.re.x) * cos(a.im.x), sinh(a.re.x) * sin(a.im.x)); }
fn cf_tanh(a: Cdf) -> Cdf {
    let ch = cosh(2.0 * a.re.x);
    let d = cos(2.0 * a.im.x) / ch + 1.0;
    return cf_make(rf_tanh(2.0 * a.re.x) / d, sin(2.0 * a.im.x) / ch / d);
}
fn cf_pow(a: Cdf, b: Cdf) -> Cdf {
    if (a.re.x == 0.0 && a.im.x == 0.0) { return cf_make(0.0, 0.0); }
    return cf_exp(cf_mul(b, cf_log(a)));
}
// Perturbed steps' small-argument forms (`ir::perturb`): accurate RELATIVE to a small argument,
// where the GPU's own sin, sinh and exp − 1 are accurate only in absolute terms (~5e-7 — all of a
// 1e-10 offset). Taylor series through the 9th power below 0.5 (truncation under 1e-9 relative),
// the built-ins above it.
fn rf_sin_small(x: f32) -> f32 {
    if (abs(x) >= 0.5) { return sin(x); }
    let q = x * x;
    return x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0 * (1.0 - q / 72.0))));
}
fn rf_sinh_small(x: f32) -> f32 {
    if (abs(x) >= 0.5) { return sinh(x); }
    let q = x * x;
    return x * (1.0 + q / 6.0 * (1.0 + q / 20.0 * (1.0 + q / 42.0 * (1.0 + q / 72.0))));
}
fn rf_expm1(x: f32) -> f32 {
    if (abs(x) >= 0.5) { return exp(x) - 1.0; }
    return x * (1.0 + x / 2.0 * (1.0 + x / 3.0 * (1.0 + x / 4.0 * (1.0 + x / 5.0
        * (1.0 + x / 6.0 * (1.0 + x / 7.0 * (1.0 + x / 8.0 * (1.0 + x / 9.0))))))));
}
fn cf_sin_small(a: Cdf) -> Cdf {
    return cf_make(rf_sin_small(a.re.x) * cosh(a.im.x), cos(a.re.x) * rf_sinh_small(a.im.x));
}
fn cf_sinh_small(a: Cdf) -> Cdf {
    return cf_make(rf_sinh_small(a.re.x) * cos(a.im.x), cosh(a.re.x) * rf_sin_small(a.im.x));
}
// e^x·cos y − 1 = expm1(x)·cos y − 2·sin²(y/2): no difference of near-equal terms.
fn cf_expm1(a: Cdf) -> Cdf {
    let s = rf_sin_small(0.5 * a.im.x);
    return cf_make(rf_expm1(a.re.x) * cos(a.im.x) - 2.0 * s * s, exp(a.re.x) * rf_sin_small(a.im.x));
}
// The perturbed tanh and tan (`ir::tanh_diff`, branch for branch): tanh(b + p) − tanh(b) as
// sinh(p)·sech(b)·sech(b + p) below |Re p| = 40 (TANH_DIFF_SPLIT), the plain difference above.
// sech a = 2·e^−s / (1 + e^−2s) with s = ±a, Re s ≥ 0: e^−s is at most 1 in size, so nothing
// overflows. tan a = −i·tanh(i·a).
fn cf_sech(a: Cdf) -> Cdf {
    let sg = select(1.0, -1.0, a.re.x < 0.0);
    let r = exp(-sg * a.re.x);
    let y = sg * a.im.x;
    let e = cf_make(r * cos(y), -r * sin(y));
    let e2 = cf_mul(e, e);
    return cf_div(cf_make(2.0 * e.re.x, 2.0 * e.im.x), cf_make(1.0 + e2.re.x, e2.im.x));
}
fn cf_tanh_diff(b: Cdf, p: Cdf) -> Cdf {
    let w = cf_make(b.re.x + p.re.x, b.im.x + p.im.x);
    if (abs(p.re.x) >= 40.0) {
        let t = cf_tanh(w);
        let u = cf_tanh(b);
        return cf_make(t.re.x - u.re.x, t.im.x - u.im.x);
    }
    return cf_mul(cf_mul(cf_sinh_small(p), cf_sech(b)), cf_sech(w));
}
fn cf_tan_diff(b: Cdf, p: Cdf) -> Cdf {
    let d = cf_tanh_diff(cf_make(-b.im.x, b.re.x), cf_make(-p.im.x, p.re.x));
    return cf_make(d.im.x, -d.re.x);
}
// The perturbed log, sqrt and powers (`ir::log_diff`, `sqrt_diff`, `pow_diff`, branch for branch;
// the split at |p/b| = 0.5 is LOG_DIFF_SPLIT). The small parts through series, as for sin: a GPU's
// log and atan are accurate only in absolute terms near 0.
// log(1 + x) = 2·atanh(x / (2 + x)), the series below |x| = 0.5 (|s| ≤ 1/3: 1e-9 relative).
fn rf_log1p(x: f32) -> f32 {
    if (abs(x) >= 0.5) { return log(1.0 + x); }
    let s = x / (2.0 + x);
    let q = s * s;
    return 2.0 * s * (1.0 + q * (1.0 / 3.0 + q * (1.0 / 5.0 + q * (1.0 / 7.0 + q * (1.0 / 9.0
        + q * (1.0 / 11.0 + q * (1.0 / 13.0 + q / 15.0)))))));
}
// atan(t), the series below |t| = 0.25 (2e-10 relative).
fn rf_atan_small(t: f32) -> f32 {
    if (abs(t) >= 0.25) { return atan(t); }
    let q = t * t;
    return t * (1.0 - q * (1.0 / 3.0 - q * (1.0 / 5.0 - q * (1.0 / 7.0 - q * (1.0 / 9.0
        - q * (1.0 / 11.0 - q / 13.0))))));
}
// log(1 + u) for |u| < 0.5: (½·log1p(2·Re u + |u|²), atan(Im u / (1 + Re u))).
fn cf_log1p(u: Cdf) -> Cdf {
    let x = u.re.x;
    let y = u.im.x;
    return cf_make(0.5 * rf_log1p(2.0 * x + x * x + y * y), rf_atan_small(y / (1.0 + x)));
}
// −1 / 0 / +1: b and w (near b) on opposite sides of the negative real axis, as `ir::cut_crossing`.
fn cf_cut_crossing(b: Cdf, w: Cdf) -> f32 {
    if (b.re.x >= 0.0 || w.re.x >= 0.0) { return 0.0; }
    let bu = b.im.x >= 0.0;
    let wu = w.im.x >= 0.0;
    if (bu && !wu) { return -1.0; }
    if (!bu && wu) { return 1.0; }
    return 0.0;
}
fn cf_log_diff(b: Cdf, p: Cdf) -> Cdf {
    let w = c_add(b, p);
    let u = cf_div(p, b);
    if (!(length(vec2<f32>(u.re.x, u.im.x)) < 0.5)) {
        let lw = cf_log(w);
        let lb = cf_log(b);
        return cf_make(lw.re.x - lb.re.x, lw.im.x - lb.im.x);
    }
    let l = cf_log1p(u);
    return cf_make(l.re.x, l.im.x + 6.2831855 * cf_cut_crossing(b, w));
}
fn cf_sqrt_diff(b: Cdf, p: Cdf) -> Cdf {
    let sw = cf_sqrt(c_add(b, p));
    let sb = cf_sqrt(b);
    let s = vec2<f32>(sw.re.x + sb.re.x, sw.im.x + sb.im.x);
    let d = vec2<f32>(sw.re.x - sb.re.x, sw.im.x - sb.im.x);
    if (dot(s, s) >= dot(d, d)) {
        if (s.x == 0.0 && s.y == 0.0) { return cf_make(0.0, 0.0); }
        return cf_div(p, cf_make(s.x, s.y));
    }
    return cf_make(d.x, d.y);
}
fn cf_pow_diff(b: Cdf, p: Cdf, k: Cdf) -> Cdf {
    let w = c_add(b, p);
    if (b.re.x == 0.0 && b.im.x == 0.0) { return cf_pow(w, k); }
    let u = cf_div(p, b);
    if (!(length(vec2<f32>(u.re.x, u.im.x)) < 0.5)) {
        let pw = cf_pow(w, k);
        let pb = cf_pow(b, k);
        return cf_make(pw.re.x - pb.re.x, pw.im.x - pb.im.x);
    }
    return cf_mul(cf_pow(b, k), cf_expm1(cf_mul(k, cf_log_diff(b, p))));
}
";

/// The floatexp forms the generated floatexp step (`custom_fstep`) needs beyond the fixed
/// module's `fe_*` set.
const FE_HELPERS: &str = "\
fn fe_div_cdf(a: Fe, z: Cdf) -> Fe { return fe_norm(c_div(a.m, z), a.e); }
fn fe_div(a: Fe, b: Fe) -> Fe { return fe_norm(c_div(a.m, b.m), a.e - b.e); }
fn fe_re(a: Fe) -> Fe { return fe_norm(cset(a.m.re, vec2<f32>(0.0, 0.0)), a.e); }
fn fe_im(a: Fe) -> Fe { return fe_norm(cset(a.m.im, vec2<f32>(0.0, 0.0)), a.e); }
// The small-argument functions of a floatexp perturbation. Below 2^-60 the first series term IS
// the value (the next is under 2^-60 relative, past df32's 2^-48); from 2^-60 up the df32 helper on
// the collapsed value, where the argument and its square are still normal f32.
fn fe_sin_small(a: Fe) -> Fe {
    if (a.e < -60) { return a; }
    return fe_from_cdf(cf_sin_small(fe_to_cdf(a)));
}
fn fe_sinh_small(a: Fe) -> Fe {
    if (a.e < -60) { return a; }
    return fe_from_cdf(cf_sinh_small(fe_to_cdf(a)));
}
fn fe_expm1(a: Fe) -> Fe {
    if (a.e < -60) { return a; }
    return fe_from_cdf(cf_expm1(fe_to_cdf(a)));
}
// tanh(b + p) − tanh(b) for a floatexp p: cf_tanh_diff from 2^-60 up; below, sinh p = p and
// b + p = b in df32, so p·sech²b.
fn fe_tanh_diff(b: Cdf, p: Fe) -> Fe {
    if (p.e >= -60) { return fe_from_cdf(cf_tanh_diff(b, fe_to_cdf(p))); }
    let s = cf_sech(b);
    return fe_mul_cdf(p, cf_mul(s, s));
}
// tan a = −i·tanh(i·a), as cf_tan_diff.
fn fe_tan_diff(b: Cdf, p: Fe) -> Fe {
    let d = fe_tanh_diff(cf_make(-b.im.x, b.re.x), fe_make(cset(-p.m.im, p.m.re), p.e));
    return fe_make(cset(d.m.im, -d.m.re), d.e);
}
// The perturbed log, sqrt and powers for a floatexp p, as the df32 forms above; u = p/b in floatexp.
// Below |u| = 2^-60, log1p(u) = u and (1 + u)^k − 1 = k·u to past df32's reach; a crossing of the
// cut that close to it is not seen. A power or root of a reference at 0 is W's own, in floatexp.
fn fe_log_diff(b: Cdf, p: Fe) -> Fe {
    let u = fe_div_cdf(p, b);
    if (u.e < -60) { return u; }
    let uc = fe_to_cdf(u);
    if (!(length(vec2<f32>(uc.re.x, uc.im.x)) < 0.5)) { return fe_from_cdf(cf_log_diff(b, fe_to_cdf(p))); }
    let l = cf_log1p(uc);
    let w = c_add(b, fe_to_cdf(p));
    return fe_from_cdf(cf_make(l.re.x, l.im.x + 6.2831855 * cf_cut_crossing(b, w)));
}
// a^k = m^k · 2^(e·Re k) · e^(i·e·Im k·ln 2): the exponent's integer part stays an exponent.
fn fe_pow(a: Fe, k: Cdf) -> Fe {
    if (a.m.re.x == 0.0 && a.m.im.x == 0.0) { return fe_zero(); }
    let te = f32(a.e) * k.re.x;
    let ie = floor(te);
    let s = exp2(te - ie);
    let ang = f32(a.e) * k.im.x * 0.6931472;
    return fe_norm(cf_mul(cf_pow(a.m, k), cf_make(cos(ang) * s, sin(ang) * s)), i32(ie));
}
fn fe_sqrt(a: Fe) -> Fe {
    if (a.m.re.x == 0.0 && a.m.im.x == 0.0) { return fe_zero(); }
    // An even exponent halves exactly: an odd one lends a factor 2 to the mantissa.
    if ((a.e & 1) != 0) { return fe_norm(cf_sqrt(c_scale(a.m, 2.0)), (a.e - 1) / 2); }
    return fe_norm(cf_sqrt(a.m), a.e / 2);
}
fn fe_sqrt_diff(b: Cdf, p: Fe) -> Fe {
    if (b.re.x == 0.0 && b.im.x == 0.0) { return fe_sqrt(p); }
    let sw = cf_sqrt(c_add(b, fe_to_cdf(p)));
    let sb = cf_sqrt(b);
    let s = vec2<f32>(sw.re.x + sb.re.x, sw.im.x + sb.im.x);
    let d = vec2<f32>(sw.re.x - sb.re.x, sw.im.x - sb.im.x);
    if (dot(s, s) >= dot(d, d)) { return fe_div_cdf(p, cf_make(s.x, s.y)); }
    return fe_from_cdf(cf_make(d.x, d.y));
}
fn fe_pow_diff(b: Cdf, p: Fe, k: Cdf) -> Fe {
    if (b.re.x == 0.0 && b.im.x == 0.0) { return fe_pow(p, k); }
    let u = fe_div_cdf(p, b);
    if (u.e >= -60) {
        let uc = fe_to_cdf(u);
        if (!(length(vec2<f32>(uc.re.x, uc.im.x)) < 0.5)) { return fe_from_cdf(cf_pow_diff(b, fe_to_cdf(p), k)); }
    }
    return fe_mul_cdf(fe_expm1(fe_mul_cdf(fe_log_diff(b, p), k)), cf_pow(b, k));
}
";

/// A WGSL float literal: Rust's `Debug` form is the shortest that round-trips and always has a
/// point or an exponent (`1.0`, `1e-7`), which WGSL reads as a float.
fn lit(v: f32) -> String {
    format!("{v:?}")
}

/// An `f64` as a df32 value `(hi, lo)` — the split `pack_sample` uses.
fn df_parts(v: f64) -> Result<(f32, f32), CustomError> {
    let hi = v as f32;
    if !hi.is_finite() {
        return Err(CustomError::OutOfRange(v));
    }
    Ok((hi, (v - hi as f64) as f32))
}

/// An `f64` as a df32 literal `vec2<f32>(hi, lo)`.
fn df(v: f64) -> Result<String, CustomError> {
    let (hi, lo) = df_parts(v)?;
    Ok(format!("vec2<f32>({}, {})", lit(hi), lit(lo)))
}

/// The byte range of the unique line holding `marker`, from its line start to its line end.
fn marker_line(src: &str, marker: &'static str) -> Result<(usize, usize), CustomError> {
    let mut hits = src.match_indices(marker);
    let (at, _) = hits.next().ok_or(CustomError::Marker(marker))?;
    if hits.next().is_some() {
        return Err(CustomError::Marker(marker));
    }
    let start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = src[at..].find('\n').map_or(src.len(), |i| at + i + 1);
    Ok((start, end))
}

/// The fixed module with every slot filled: the direct and perturbed steps replaced by the
/// generated ones, both smooth values clamped, the floatexp path cut, the rebase phase-aligned.
/// `dz`: the variable a derived formula carries the iterate's derivative in ([`build_settled`]).
fn splice(
    step_fns: &str,
    power: f32,
    init: bool,
    bailout: bool,
    dz: Option<u16>,
) -> Result<String, CustomError> {
    // The power must stay OPAQUE to the compiler, as the fixed module's is (the uniform picks it
    // there), so `log(power_f)` in the smooth value runs on the GPU in both. Folded at compile time
    // it differs in the last bit: measured, a generated Mandelbrot then differed from the built-in
    // by 1–2 ulps of the smooth value on 1,292 pixels, and by nothing with this line. ⚠Both halves
    // are load-bearing, each found by a gate going red: the condition must be one the compiler
    // cannot decide (`iu.max_iter == 0u` was folded — the loop's own guard proves it false here),
    // and the two arms must differ (with both 2.0 for Mandelbrot, the select folds to a constant).
    let power_line = |indent: &str| {
        format!(
            "{indent}power_f = select(CUSTOM_POWER + 1.0, CUSTOM_POWER, iu.formula == {}u);\n",
            fractadyne_core::formula::CUSTOM
        )
    };
    // The smooth value `n + 1 − log(log₂|z|)/log d` goes NEGATIVE — which reads as interior — for a
    // pixel that escapes within a couple of iterations or far past the bailout: routine for a steep
    // custom formula (measured: `100·exp(c)` escaping at n = 1 gives −1.45), unreachable from the
    // built-ins' views. Clamped at 0 it stays escaped; every value ≥ 0 keeps its bits.
    let smooth = "        let smit = max(f32(iter) + 1.0 - nu, 0.0);\n".to_string();
    // `iter` has already advanced to the NEXT step's index where the rebase runs, so the reference
    // restarts at the sample whose phase that step will run.
    let rebase = |re: &str, im: &str| {
        format!(
            "            if (rebase_now || ref_n + 1u >= iu.orbit_len) {{
                n_rebase = n_rebase + 1u;
                let base = iter % CUSTOM_PHASES;
                let r0 = orbit_cdf(reference[base]);
                dz = cset(df_sub({re}, r0.re), df_sub({im}, r0.im));
                ref_n = base;
            }}
"
        )
    };
    // A formula's own bailout stops where it says, often near |z| = 2 or not escaping at all (a
    // convergence test): the smooth value's log-log term holds only past a few units, so below
    // that the plain count shows.
    let direct_smooth = if bailout {
        "        let smit = select(f32(iter), max(f32(iter) + 1.0 - nu, 0.0), mag2 > 4.0);\n".to_string()
    } else {
        smooth.clone()
    };
    // A formula's own test stopping an orbit (design/custom-formulas.md §12 item 2): SETTLED where the
    // last step was under `SETTLE_STEP` of max(|z|, 1) (core `ir::deriv::settled`; the step in df32,
    // so a 1e-9 step survives a z of 1), escaped otherwise, as every stop was before. The step sizes
    // are kept for the count and the distance at the LATEST STEP f32 RESOLVES WELL (`SETTLE_RES`,
    // 2^-12 of max(|z|, 1), core `ir::deriv::SETTLE_RES`): ⛔the direct loop's df32 runs as plain f32
    // on the shipping stacks, so a converging z stops changing once its step falls under one f32
    // unit, and the last step read 0 — the count jumped by 2.3 and the distance went missing (Newton's
    // basins, 2026-12-12); at four units, the linear rate from two noisy steps made Nova's count
    // grainy. Both values are the same at any step of the convergence (design §12 items 4-5), so an
    // earlier one serves; the derivative's own cancellation (dz − d(f/f′)) is worst at the last.
    let bailout_fill = if bailout {
        let keep_ddz = match dz {
            Some(k) => format!(" cv_k_ddz = cdf_f32(c_sub(cv{k}, cv{}));", k + 1),
            None => String::new(),
        };
        format!(
            "                let cv_st = c_sub(z, zprev);
                let cv_ds = length(cdf_f32(cv_st));
                if (cv_ds > SETTLE_RES * max(length(zf), 1.0)) {{ cv_k_ds = cv_ds; cv_k_dsp = cv_ds_prev; cv_k_n = iter;{keep_ddz} }}
                if (!cv_go) {{
                    if (cv_ds * cv_ds < SETTLE_STEP2 * max(dot(zf, zf), 1.0)) {{ cv_settled = true; }} else {{ escaped = true; }}
                    break;
                }}
                cv_ds_prev = cv_ds;
"
        )
    } else {
        "                if (dot(zf, zf) > bail2) { escaped = true; break; }\n".to_string()
    };
    // A settled orbit's lanes, where the inside reads them (`tail_on` bit 5: Inside ▸ Basin or
    // Distance); the derivative's last change from the derived formula's variables. ⛔An inside
    // pixel that did NOT settle (it ran to the cap) is marked "never settled" (count -1, no distance):
    // its lanes held whatever the interior left, which Distance read as a distance (Magnet's blobs one
    // stray color) and the check as settled.
    let settled_fill = if bailout {
        format!(
            "            if ((iu.tail_on & 32u) != 0u) {{
                if (cv_settled) {{
                    aux_out = custom_settled(z, cv_k_ds, cv_k_dsp, cv_k_n, cv_k_ddz, {});
                }} else {{
                    aux_out = vec4<f32>(0.0, 1.0e30, -1.0, 0.0);
                }}
            }}
",
            dz.is_some()
        )
    } else {
        String::new()
    };
    let fills: [String; 16] = [
        if init { "        z = custom_init(z, c);\n".to_string() } else { String::new() },
        format!(
            "                var zn: Cdf = custom_tame(custom_step(z, c, zprev, iter));\n{}",
            power_line("                ")
        ),
        bailout_fill,
        settled_fill,
        direct_smooth,
        fe_branch(),
        // Tamed as the direct step is: a function's escape is a JUMP (sin z from |z| ≈ 6 past f32's
        // range in one step, cosh overflowing), and an infinite or NaN δ never passes the escape
        // test — measured, 2,406 of 48,400 pixels at 1e6× read interior or 0 with a 60-iteration
        // budget. Below `TAME` it returns δ bit for bit, so the ring formulas are unchanged.
        format!("            dz = custom_tame(custom_pstep(z, dz, dc, iter));\n{}", power_line("            ")),
        rebase("zr_full", "zi_full"),
        smooth,
        // The chunk pass's direct step: a custom formula has no derivative (fs_iterate computes
        // none for it), so the state slot the built-ins carry it in carries z_{n-1} instead,
        // which starts at 0 — as `zprev` does in fs_iterate — whatever the derivative's start.
        format!(
            "            var zp = dz;
            if (iter == 0u) {{ zp = cset(zero, zero); }}
            let zn = custom_tame(custom_step(z, c, zp, iter));
            dz = z;
            z = zn;
{}",
            power_line("            ")
        ),
        "            smit_out = max(f32(iter) + 1.0 - nu, 0.0);\n".to_string(),
        format!("            dz = custom_tame(custom_pstep(z, dz, dc, iter));\n{}", power_line("            ")),
        rebase("z_full_re", "z_full_im"),
        "            smit = max(f32(iter) + 1.0 - nu, 0.0);\n".to_string(),
        chunk_fe_entry(),
        // fs_iterate's values for a formula without a derivative: no slope, no distance estimate.
        "    let nrm = vec2<f32>(0.0, 0.0);\n    let de = 1.0e30;\n".to_string(),
    ];
    let src = fixed();
    let mut out = String::with_capacity(src.len() + step_fns.len());
    let mut at = 0;
    for ((begin, end), fill) in SLOTS.iter().zip(&fills) {
        let (b0, _) = marker_line(src, begin)?;
        let (_, e1) = marker_line(src, end)?;
        if b0 < at || e1 <= b0 {
            return Err(CustomError::Marker(begin));
        }
        out.push_str(&src[at..b0]);
        out.push_str(fill);
        at = e1;
    }
    out.push_str(&src[at..]);
    out.push_str("\n// ---------------- generated: custom formula (custom.rs) ----------------\n");
    out.push_str(&format!("const CUSTOM_POWER: f32 = {};\n", lit(power)));
    // Below 2^-100 a floatexp δz no longer converts to df32 exactly (its low word, 2^-24 under the
    // high one, leaves f32's normal range at 2^-126): the zero-reference case of `fe_advance`.
    out.push_str("const CUSTOM_FX_DZ_E: i32 = -100;\n");
    out.push_str(&tame_source());
    if bailout {
        out.push_str(&settled_source());
    }
    out.push_str(step_fns);
    Ok(out)
}

/// A formula with a test of its own: the state its settled orbits keep and their lanes
/// (design/custom-formulas.md §12 items 4-6), the twins of core's `ir::deriv::{settled,
/// settled_key, settled_count, settled_distance}`. The lanes, as an inside's are read: the basin's
/// key in the stripe's, `log2` of the distance in texels in the triangle's (G1's units; 1e30 for
/// none), the count in the trap's (the Basin inside's).
fn settled_source() -> String {
    format!(
        "var<private> cv_settled: bool = false;
var<private> cv_ds_prev: f32 = 0.0;
var<private> cv_k_ds: f32 = 0.0;
var<private> cv_k_dsp: f32 = 0.0;
var<private> cv_k_n: u32 = 0u;
var<private> cv_k_ddz: vec2<f32> = vec2<f32>(0.0, 0.0);
const SETTLE_STEP2: f32 = {step2};
const SETTLE_RES: f32 = {res};
const SETTLE_LREF: f32 = {lref};
fn cdf_f32(v: Cdf) -> vec2<f32> {{
    return vec2<f32>(v.re.x + v.re.y, v.im.x + v.im.y);
}}
fn custom_settled(z: Cdf, ds: f32, dsp: f32, n: u32, ddz: vec2<f32>, has_d: bool) -> vec4<f32> {{
    let zf = vec2<f32>(z.re.x, z.im.x);
    let k = atan2(zf.y, zf.x) * 0.15915494 + 0.25 * log2(max(length(zf), 1.0e-30));
    let key = k - floor(k);
    let ln = -log(max(ds, 1.0e-37));
    let lp = -log(max(dsp, 1.0e-37));
    var count = f32(n);
    if (n >= 2u && ln > 0.0) {{
        if (lp <= 0.0 || ln > 1.5 * lp) {{
            count = f32(n) - log2(ln / SETTLE_LREF);
        }} else {{
            count = f32(n) - (ln - SETTLE_LREF) / max(ln - lp, 1.0e-6);
        }}
    }}
    count = max(count, 0.0);
    var de = 1.0e30;
    let dv = length(ddz);
    if (has_d && ds > 0.0 && ds < 1.0 && dv > 0.0) {{
        let steplog = log2(max(abs(iu.step.x), 1.0e-30)) + f32(iu.delta_exp);
        de = log2(ds) + log2(abs(log(ds))) - log2(dv) - steplog;
    }}
    return vec4<f32>(key, de, count, 0.0);
}}
",
        step2 = lit((fractadyne_core::ir::deriv::SETTLE_STEP
            * fractadyne_core::ir::deriv::SETTLE_STEP) as f32),
        res = lit(fractadyne_core::ir::deriv::SETTLE_RES as f32),
        lref = lit(fractadyne_core::ir::deriv::SETTLE_LREF as f32),
    )
}

/// One floatexp step of a custom formula, shared verbatim by the single-pass branch and the chunk
/// pass (so where a frame splits never changes a pixel): advance δz, form the full `z` in extended
/// range, then (after the caller's escape test, [`fe_rebase`]) Zhuoran's rebase, phase-aligned.
///
/// ⭐The df32 tail, as the fixed module's mode 2 has it for Mandelbrot (`TAIL_DF32_MIN`): once
/// |δz| ≥ 2^-50 a step runs the generated df32 step instead (`custom_pstep`, ~2.5× cheaper per
/// operation), converted exactly both ways. It is MEMORYLESS — decided by this step's δz alone — so
/// a chunked walk cannot depend on where a pass ended. δc below 2^-120 is dropped there
/// (`tail_dc`), under 2^-70 relative. The rebase stays in floatexp ([`fe_rebase`]). Unlike the
/// fixed module's tail it has no guard on a small NONZERO reference value (`TAIL_Z_MIN`): whether
/// one flushes a term depends on the generated formula, and that has not been measured.
///
/// ⭐Two steps take the all-floatexp step instead ([`fxstep_source`], GitHub #5), where the df32
/// forms lose a term:
/// - a reference sample stored EXTENDED-RANGE (a dip below f32's range, `orbit_is_ext`): read as
///   df32 it is 0, and the `2Z·δz` term it carries would vanish;
/// - the reference's own ZERO (`Z₀` in Mandelbrot mode, where a rebase restarts a pixel) with δz
///   below df32's range (`CUSTOM_FX_DZ_E`): `B + P` is then `P` alone, collapsed to df32 it is 0,
///   and the `δz²` term would vanish. A pixel rebases there right after a dip, with δz the size of
///   the dip.
///
/// Every other sample takes the steps above, bit for bit as before.
fn fe_advance(ind: &str) -> String {
    format!(
        "{ind}n_full = n_full + 1u;
{ind}let r_ref = reference[ref_n];
{ind}if (orbit_is_ext(r_ref) || (all(r_ref == vec4<f32>(0.0)) && dz.e < CUSTOM_FX_DZ_E)) {{
{ind}    dz = custom_tame_fe(custom_fxstep(orbit_fe(r_ref), dz, dc, iter));
{ind}}} else {{
{ind}    let Z = orbit_cdf(r_ref);
{ind}    if ((iu.tail_on & 1u) == 1u && dz.e >= TAIL_DF32_MIN_E) {{
{ind}        n_big = n_big + 1u;
{ind}        dz = fe_from_cdf(custom_tame(custom_pstep(Z, fe_to_cdf(dz), tail_dc(dc), iter)));
{ind}    }} else {{
{ind}        dz = custom_tame_fe(custom_fstep(Z, dz, dc, iter));
{ind}    }}
{ind}}}
{ind}ref_n = ref_n + 1u;
{ind}iter = iter + 1u;
{ind}// z = Z_{{n+1}} + δz in EXTENDED range: its squares underflow f32 at depth (see fs_iterate).
{ind}z_full = fe_add(orbit_fe(reference[ref_n]), dz);
{ind}zf = fe_lo_f32(z_full);
"
    )
}

/// Zhuoran's rebase in scalar floatexp (as the fixed mode 2's), onto the reference sample whose
/// phase the next step runs.
fn fe_rebase(ind: &str) -> String {
    format!(
        "{ind}if (sf_lt(fe_abs_sf(z_full), fe_abs_sf(dz)) || ref_n + 1u >= iu.orbit_len) {{
{ind}    n_rebase = n_rebase + 1u;
{ind}    let base = iter % CUSTOM_PHASES;
{ind}    dz = fe_sub(z_full, orbit_fe(reference[base]));
{ind}    ref_n = base;
{ind}}}
"
    )
}

/// The opaque escape degree (see `splice`).
fn power_select() -> String {
    format!("select(CUSTOM_POWER + 1.0, CUSTOM_POWER, iu.formula == {}u)", fractadyne_core::formula::CUSTOM)
}

/// `fs_iterate`'s mode 2 for a custom formula (the `@@CUSTOM_FE` slot).
fn fe_branch() -> String {
    format!(
        "    else if (iu.mode == 2u) {{
        // A custom formula's floatexp perturbation (custom.rs): δz and δc in floatexp, the
        // generated floatexp step, the df32 tail, the phase-aligned rebase. No BLA, SA, glitch
        // detection or derivative: a custom formula has none of them.
        let pert_m = cset(
            df_add(off_re, vec2<f32>(iu.ref_offset.x, iu.ref_offset.z)),
            df_add(off_im, vec2<f32>(iu.ref_offset.y, iu.ref_offset.w)),
        );
        let pert = fe_norm(pert_m, iu.delta_exp);
        var dz = fe_zero();
        var dc = fe_zero();
        if (iu.julia == 1u) {{ dz = pert; }} else {{ dc = pert; }}
        let cmag = select(
            length(vec2<f32>(iu.center.x, iu.center.y)),
            length(vec2<f32>(iu.julia_c.x, iu.julia_c.y)),
            iu.julia == 1u,
        );
        let r0i = reference[0];
        var aux = aux_init(vec2<f32>(r0i.x, r0i.y));
        var ref_n: u32 = 0u;
        let power_f = {power};
        var z_full = fe_zero();
        loop {{
            if (iter >= iu.max_iter) {{ break; }}
{advance}            if ((iu.aux_on & 1u) == 1u) {{ aux_step(&aux, zf, cmag, power_f); }}
            if (dot(zf, zf) > bail2) {{ escaped = true; break; }}
{rebase}        }}
        ctr_commit(n_rebase, n_ext, n_bla);
        step_commit(gx, gy, n_full, n_full, n_big, iter);
        if (!escaped) {{
            atomicAdd(&counters[CTR_MAXITER], 1u);
            let aux_out = aux_interior(aux, zf);
            return FragOut(vec4<f32>(-1.0, 0.0, 0.0, 1.0e30), aux_out);
        }}
        let mag2 = dot(zf, zf);
        let nu = log(log(mag2) * 0.5 / log(2.0)) / log(power_f);
        let smit = max(f32(iter) + 1.0 - nu, 0.0);
        let aux_out = aux_escape(aux, band_pos(mag2, power_f, bail2), zf);
        esc_range_commit(smit);
        esc_count_commit(vec2<i32>(i32(gx), i32(gy)));
        norm_hist_commit(smit, vec2<i32>(i32(gx), i32(gy)));
        return FragOut(vec4<f32>(smit, 0.0, 0.0, 1.0e30), aux_out);
    }}
",
        power = power_select(),
        advance = fe_advance("            "),
        rebase = fe_rebase("            "),
    )
}

/// The resumable floatexp chunk pass for a custom formula (the `@@CUSTOM_CHUNK_FE` slot): the fixed
/// `chunk_fe_at`'s prologue, state layout and epilogue, around the same step as [`fe_branch`]. The
/// derivative channels carry zeros (a custom formula has no derivative; its resolve reads none).
/// The entry points that call it (`fs_iterate_chunk_fe`, the export's packed pass) are the fixed
/// module's.
fn chunk_fe_entry() -> String {
    format!(
        "fn chunk_fe_at(pos: vec2<f32>, p: vec2<i32>) -> ChunkOut4 {{
    chunk_slot = NO_SLOT;
    let step_re = iu.step.xy;
    let step_im = iu.step.zw;
    let gx = iu.px_offset.x + pos.x;
    let gy = iu.px_offset.y + pos.y;
    let coord_re = gx - iu.res.x * 0.5;
    let coord_im = iu.res.y * 0.5 - gy;
    // Turned into the plane on a turned view, as the fixed module's prologue (`view_offset`).
    let off_v = view_offset(df_mul_f32(step_re, coord_re), df_mul_f32(step_im, coord_im));
    let off_re = off_v.xy;
    let off_im = off_v.zw;
    let bail2 = 256.0 * 256.0;
    let stop = min(iu.end_iter, iu.max_iter);
    var sz = vec4<f32>(0.0);
    var sm = vec4<f32>(0.0);
    if (iu.start_iter > 0u) {{
        sz = textureLoad(st_z, p, 0);
        sm = textureLoad(st_meta, p, 0);
        // Stale state (a helper lane of an odd-sized tile): see `fs_iterate_chunk`.
        if (info_status(sm) != ST_RUNNING || info_iter(sm) < iu.start_iter) {{
            return ChunkOut4(sz, textureLoad(st_dz, p, 0), sm, textureLoad(st_exp, p, 0));
        }}
    }}
    let pert_m = cset(
        df_add(off_re, vec2<f32>(iu.ref_offset.x, iu.ref_offset.z)),
        df_add(off_im, vec2<f32>(iu.ref_offset.y, iu.ref_offset.w)),
    );
    let pert = fe_norm(pert_m, iu.delta_exp);
    var dz = fe_zero();
    var dc = fe_zero();
    if (iu.julia == 1u) {{ dz = pert; }} else {{ dc = pert; }}
    var iter: u32 = 0u;
    var ref_n: u32 = 0u;
    if (iu.start_iter > 0u) {{
        // `fe_make`, not `fe_norm`: the stored pair is already normalized (see the fixed pass).
        dz = fe_make(cset(vec2<f32>(sz.x, sz.y), vec2<f32>(sz.z, sz.w)), i32(sm.w));
        iter = info_iter(sm);
        ref_n = u32(sm.z);
    }}
    let power_f = {power};
    var zf = vec2<f32>(0.0, 0.0);
    var z_full = fe_zero();
    var escaped = false;
    let iter0 = iter;
    var n_full: u32 = 0u;
    var n_big: u32 = 0u;
    var n_rebase: u32 = 0u;
    loop {{
        if (iter >= stop) {{ break; }}
        if (iu.step_cap > 0u && n_full >= iu.step_cap) {{ break; }}
{advance}        if (dot(zf, zf) > bail2) {{ escaped = true; break; }}
{rebase}    }}
    ctr_commit(n_rebase, 0u, 0u);
    step_commit(gx, gy, n_full, n_full, n_big, iter - iter0);
    if (escaped) {{
        let mag2 = dot(zf, zf);
        let nu = log(log(mag2) * 0.5 / log(2.0)) / log(power_f);
        let smit = max(f32(iter) + 1.0 - nu, 0.0);
        esc_range_commit(smit);
        // The full z as df32 for the mode-agnostic resolve (|z| > 256: fe_to_cdf is exact).
        let zc = fe_to_cdf(z_full);
        return ChunkOut4(
            vec4<f32>(zc.re.x, zc.re.y, zc.im.x, zc.im.y),
            vec4<f32>(0.0),
            info_pack(iter, ST_ESCAPED, smit, 0.0),
            vec4<f32>(0.0),
        );
    }}
    var status: f32 = ST_RUNNING;
    if (iter >= iu.max_iter) {{ status = ST_INTERIOR; }}
    if (status == ST_RUNNING && (iu.step_cap > 0u || iu.count_running == 1u)) {{
        chunk_slot = atomicAdd(&counters[CTR_CHUNK_RUNNING], 1u);
    }}
    return ChunkOut4(
        vec4<f32>(dz.m.re.x, dz.m.re.y, dz.m.im.x, dz.m.im.y),
        vec4<f32>(0.0),
        info_pack(iter, status, f32(ref_n), f32(dz.e)),
        vec4<f32>(0.0),
    );
}}
",
        power = power_select(),
        advance = fe_advance("        "),
        rebase = fe_rebase("        "),
    )
}

/// The largest component magnitude a step may leave: past it (or non-finite) a component is
/// replaced by `±TAME`. [`tame_f64`] is the CPU mirror.
pub const TAME: f32 = 1.0e15;

/// Trim a custom formula's reference orbit to samples the perturbed step can hold, returning the
/// new length. An escaping step of an explosive formula (`sin z` once |Im z| passes ~89) leaves a
/// final sample beyond f32's range — inf or NaN in the packed sample — and every pixel that
/// reaches it carries that into its value and never escapes (measured: all 494 escaping samples of
/// `sin z + c` at 1e12× read interior). Trailing samples past [`TAME`] or not finite are dropped;
/// a pixel reaching the new end rebases and takes that last step from `Z₀` in full, tamed exactly
/// as the direct step is. The built-ins never reach this (their last step from |Z| ≤ 1e6 stays in
/// range), and a custom orbit is never extended or cached, so nothing else reads the dropped tail.
pub fn trim_reference(orbit: &mut Vec<[f32; 4]>) -> u32 {
    let fits = |s: &[f32; 4]| {
        let (x, y) = fractadyne_core::sample_xy(s);
        x.is_finite() && y.is_finite() && x.abs() <= TAME as f64 && y.abs() <= TAME as f64
    };
    while orbit.len() > 1 && !fits(orbit.last().expect("non-empty")) {
        orbit.pop();
    }
    orbit.len() as u32
}

/// `custom_tame`: an escaping step of a steep formula (`exp`, `sin`, a high power) can overflow
/// f32 outright, and the smooth value of an infinite `z` is −∞, which reads as INTERIOR (measured:
/// `sin z + c` escapes to |z|² ≈ 1e50–1e158 in one step). Any component past [`TAME`], infinite or
/// NaN is replaced by `±TAME` (NaN, which has no sign, by `+TAME`), so the pixel escapes with a
/// finite value. Polynomials up to degree 6 never reach it from the bailout (256⁶ ≈ 2.8e14), so no
/// built-in step is affected. The tests are on the BITS: a compiler may assume floats are finite and
/// fold a NaN comparison.
///
/// A NaN here is an OVERFLOWED component, and whether it arrives as NaN depends on the compiler: the
/// df32 add after an overflowing function (`sin z` + c) runs a two-sum whose `s − a` is ∞ − ∞. The
/// RTX 3080's stack folds that and leaves ∞; the RX 6800 XT's keeps it, and the add returns NaN. When
/// NaN became 0, |z| was TAME where the CPU's was √2·TAME, and the smooth value 0.0144 lower: 1,924
/// of 43,692 stable `sin z + c` pixels on the Radeon, a count a CPU model of exactly this predicted.
fn tame_source() -> String {
    let t = TAME.to_bits();
    format!(
        "fn custom_tame(v: Cdf) -> Cdf {{
    let ax = bitcast<u32>(v.re.x) & 0x7fffffffu;
    let ay = bitcast<u32>(v.im.x) & 0x7fffffffu;
    if (ax < {t:#x}u && ay < {t:#x}u) {{ return v; }}
    let x = select({m}, clamp(v.re.x, -{m}, {m}), ax <= 0x7f800000u);
    let y = select({m}, clamp(v.im.x, -{m}, {m}), ay <= 0x7f800000u);
    return cset(vec2<f32>(x, 0.0), vec2<f32>(y, 0.0));
}}
// The floatexp step's tame: a value under 2^41 with a finite mantissa is returned bit for bit;
// anything larger goes through `custom_tame` as df32 (exact up to 2^127, and past that already
// beyond TAME), so mode 2 escapes with the value mode 0 would.
fn custom_tame_fe(v: Fe) -> Fe {{
    let ax = bitcast<u32>(v.m.re.x) & 0x7fffffffu;
    let ay = bitcast<u32>(v.m.im.x) & 0x7fffffffu;
    if (v.e < 40 && ax < 0x7f800000u && ay < 0x7f800000u) {{ return v; }}
    return fe_from_cdf(custom_tame(fe_to_cdf(v)));
}}
",
        m = lit(TAME)
    )
}

/// `custom_tame` in `f64`, applied to an orbit's final point (the only one a tame can touch, since
/// a tamed value is always past the bailout).
pub fn tame_f64(z: (f64, f64)) -> (f64, f64) {
    let t = TAME as f64;
    let big = |v: f64| !(v.abs() < t);
    if !big(z.0) && !big(z.1) {
        return z;
    }
    let part = |v: f64| if v.is_nan() { t } else { v.clamp(-t, t) };
    (part(z.0), part(z.1))
}

/// Parse and validate with naga, so a generator bug is an error here rather than a driver-side
/// validation panic.
fn validate(source: &str) -> Result<(), CustomError> {
    use egui_wgpu::wgpu::naga;
    let module = naga::front::wgsl::parse_str(source).map_err(|e| CustomError::Invalid(e.emit_to_string(source)))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| CustomError::Invalid(format!("{e:?}")))?;
    Ok(())
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
#[path = "../tests/unit/custom/tests.rs"]
mod tests;
