//! GPU rendering for Fractadyne.
//!
//! Two-pass perturbation: an *iteration pass* renders the smooth escape value per
//! pixel as a δz perturbation of a **reference orbit** (computed on the CPU at
//! arbitrary precision by the app and handed in here), into an offscreen `R32Float`
//! texture; a *coloring pass* samples it and applies the palette (with SSAA).
//!
//! This crate stays pure f32/df64 — all high-precision work happens in the app/core.
//! The reference orbit arrives as an `Arc<Vec<[f32;4]>>` and is uploaded only when
//! its `orbit_id` changes (the app caches it across frames).

use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use std::sync::Arc;
// Which trap shapes a pipeline compiles in (`iter_constants`, `trap_tier`).
pub use fractadyne_core::coloring::TrapTier;

mod assemble;
pub use assemble::*;
mod export;
pub use export::*;
/// The live renderer on a second device (design/multi-gpu-live.md L3).
mod twin;
pub use twin::*;
#[path = "harness/timing.rs"]
pub mod timing;
/// The self-test's cap on one pass's estimated cost, for a card too slow for its renders.
#[path = "harness/dispatch_guard.rs"]
pub mod dispatch_guard;
/// `--gl-link-probe`: the renderer's first pipeline from a given WGSL source (a driver crash hunt).
#[path = "harness/link_probe.rs"]
pub mod link_probe;
/// Each offscreen pass's GPU time as it is measured, for a live instrument on the rendering thread.
pub mod pass_sink;
/// Custom formulas: WGSL generated from the formula IR and spliced into the fixed shader.
pub mod custom;
// A custom coloring hook: the user's WGSL coloring, spliced into the coloring pass (coloring plan B10).
pub mod color_hook;
/// Life-like automata: the tile stepper, the app's first compute pipeline (design/automata.md).
pub mod life;
/// L-systems: the segment pass (design/lsystems.md).
pub mod lsystem;
/// What compiling pipelines costs, for the app's watchdog and the self-test.
pub mod pipeline_compile;
/// The exponential-map strip module (`--render-expmap`).
mod strip;
/// Whether a device's shader compiler fuses `two_prod`'s product (TODO PR-C2): asked once per device.
mod fusion;
/// The iterate pipelines split by precision mode, for a compiler that cannot take them whole (OpenGL).
pub mod iter_split;
/// The palette browser's thumbnails: the view recolored through every palette.
pub mod atlas;
pub use fusion::{detect_product_fusion, product_barrier, FusionVerdict};

/// The Rust/WGSL uniform-layout gate — see the module's own docs.
#[cfg(test)]
#[path = "../tests/unit/uniform_layout_tests.rs"]
mod uniform_layout_tests;

// RGBA: r = smooth iteration value, g/b = slope normal (x,y), a = reserved (DE).
pub(crate) const ITER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct IterUniforms {
    pub(crate) step: [f32; 4],       // per-texel complex step, df32: (x_hi, x_lo, y_hi, y_lo)
    pub(crate) ref_offset: [f32; 4], // (center − reference) df32: (re_hi, im_hi, re_lo, im_lo)
    pub(crate) center: [f32; 4],     // view center df32 (direct mode)
    pub(crate) julia_c: [f32; 4],    // Julia parameter df32 (re_hi, im_hi, re_lo, im_lo)
    pub(crate) res: [f32; 2],        // FULL iteration resolution (across all export tiles)
    pub(crate) px_offset: [f32; 2],  // this tile's top-left texel in the full grid (0 for live)
    pub(crate) max_iter: u32,
    pub(crate) orbit_len: u32,
    pub(crate) mode: u32,    // 0 = perturbation, 1 = direct df32
    pub(crate) formula: u32, // escape-time formula id
    pub(crate) julia: u32,   // 0 = Mandelbrot mode, 1 = Julia mode
    pub(crate) delta_exp: i32, // shared base-2 exponent of the δ mantissas (step / ref_offset)
    // The orbit statistics this frame accumulates: `StatSet::bits` (STAT_* in the shader), never
    // the method on screen, which only the color pass reads (coloring plan B2). See `iter_stats`.
    pub(crate) orbit_stats: u32,
    pub(crate) stripe_freq: f32,  // stripe-average angular frequency
    pub(crate) trap_type: u32,    // orbit-trap shape's GPU id (fractadyne_core::coloring::TrapType)
    // Bitfield: bit 0 = accumulate orbit statistics into the aux target; bit 1 = stripe average
    // over the TAIL only (an exponential window); bits 2.. = that window's length in iterations.
    // See `aux_on_word`.
    pub(crate) aux_on: u32,
    pub(crate) sa_skip: u32,      // series-approximation skip (0 = none): seed δz at this iteration
    pub(crate) glitch_on: u32,    // 1 = flag Pauldelbrot-glitched pixels (multi-reference correction pass)
    pub(crate) sa_a: [f32; 4],    // order-3 series coeffs (complex df32 mantissa): δz ≈ A·δc + B·δc² + C·δc³
    pub(crate) sa_b: [f32; 4],
    pub(crate) sa_c: [f32; 4],
    pub(crate) sa_a_exp: i32,     // per-coefficient base-2 exponents (floatexp)
    pub(crate) sa_b_exp: i32,
    pub(crate) sa_c_exp: i32,
    pub(crate) bla_on: u32,       // 1 = use the BLA tree (appended after the orbit at index orbit_len)
    // Iteration-range tiling (direct mode): a resumable pass iterates only `[start_iter, end_iter)`
    // this dispatch, carrying per-pixel state between passes, so an arbitrarily high count can't run
    // as one watchdog-tripping dispatch. `fs_iterate` (the single-pass path) ignores these; the
    // resumable `fs_iterate_chunk` uses them. `start_iter == 0` means "initialize from scratch".
    pub(crate) start_iter: u32,
    pub(crate) end_iter: u32,
    /// Scattered-gather pass (`fs_iterate_gather`) only: `[gather_w, gather_n]` — the tiny gather
    /// texture's width in texels, and how many of its texels carry a real coordinate. Zero on every
    /// other path. These are the two words that already padded the uniform to a 16-byte multiple (so
    /// the Rust `#[repr(C)]` size matches WGSL's std140 size), which is why the gather pass could
    /// take them without moving a single existing field — this one struct is bound by every iterate
    /// pipeline in the app, the live view included.
    pub(crate) gather: [u32; 2],
    /// `[tail_on, step_cap, split_n, split_j]`: bit 0 of `tail_on` = the mode-2 df32 TAIL PHASE is enabled
    /// (`TAIL_DF32_MIN` in the shader); `step_cap` > 0 stops each pixel of a mode-2 chunk pass after
    /// that many executed steps (the export's step-bounded passes, beta.150; 0 everywhere else);
    /// `split_n` > 1 makes `fs_iterate` render only checkerboard set `split_j` of `split_n`
    /// ([`MandelbrotParams::split`]). A whole 16-byte row, so Rust's `#[repr(C)]` size keeps
    /// matching WGSL's. See [`tail_word`].
    pub(crate) tail: [u32; 4],
    /// THE RENORMALIZED STEP (the shader's `rn_*`); `len` 0 = off.
    pub(crate) rn: Renorm,
    /// EXPONENTIAL-MAP STRIPS (the shader's `map_*`); `mode` 0 = the affine grid.
    pub(crate) map: StripMap,
    /// THE REFERENCE'S OWN CYCLE (the shader's `fold_*`): `[fold_end, fold_by, 0, 0]` from
    /// [`ref_fold`], zeros = none. A row of its own after the strip map's, so no field moved.
    pub(crate) fold: [u32; 4],
    /// THE ORBIT TRAP'S PLACEMENT (the shader's `trap_*`, coloring plan F4): [`trap_uniform`].
    /// Two rows of its own after the fold row, so no field moved.
    pub(crate) trap: TrapU,
    /// THE INSIDE'S OWN TRAP (the shader's `trap_in_*`): its placement as [`trap_uniform`], then
    /// `[on, shape, the trap's harmonics, the inside's]` ([`trap_in_uniform`]); `on` 0 = none, the
    /// inside measures the trap above. The two harmonics words were the row's padding.
    pub(crate) trap_in: TrapU,
    pub(crate) trap_in_row: [u32; 4],
    /// THE VIEW'S TRAP OUTLINE (the shader's `outline_*`, coloring plan F4 part 4): where its cells,
    /// segment indices and segments start in the reference buffer, and whether it is there
    /// ([`outline_row`]); zeros = none, an outline trap measures as the point.
    pub(crate) outline_row: [u32; 4],
    /// THE TRAP'S TAIL (the shader's `trap_tail_*`, coloring plan F4 part 5): `[growth per
    /// iteration, 1 / the tail, 0, 0]` ([`trap_tail_row`]); `[1, 0, 0, 0]` off, every hit as near as
    /// it came. ⛔Never zeros: a growth of 0 would zero every distance.
    pub(crate) trap_tail: [f32; 4],
    /// THE COUNT BASE (the shader's `count_base`, coloring plan D2): `[base, 0, 0, 0]`
    /// ([`CountBase`]); zeros = every count as it always was. A row of its own after the trap tail's,
    /// so no field moved.
    pub(crate) count_row: [u32; 4],
    /// THE VIEW'S ROTATION (the shader's `view_rot`, design/view-rotation.md): [`view_rot_row`].
    /// A row of its own after the count base's, so no field moved.
    pub(crate) view_rot: [f32; 4],
    /// THE BASINS' CYCLE POINT (coloring plan D4, [`basin_rows`]): `(re, im, ε², on)`.
    pub(crate) basin_a: [f32; 4],
    /// …and its constants: `(1/period, ln r or ln ε, the fraction's scale, the formula: 1 linear,
    /// 2 superattracting)`.
    pub(crate) basin_k: [f32; 4],
    /// A CUSTOM FORMULA'S PARAMETERS (the shader's `cparam`, [`custom::uniform_params`]); zeros for a
    /// built-in. The last rows but one, so no field moved.
    pub(crate) cparam: [[f32; 4]; custom::PARAMS],
    /// THE EARLY STOP (coloring plan D4 point 3, [`cycle_stop_row`]): a Julia view's cycle point and
    /// the radius within which an orbit is settled, `(re, im, radius², on)`; zeros, off. After the
    /// custom parameters, so no field moved.
    pub(crate) cycle_stop: [f32; 4],
    /// THE LAYER'S FIT (the shader's `stat_hist`, [`StatHistRange::row`]): where each statistic's
    /// histogram ([`CTR_STAT_HIST`]) starts and its buckets a unit; zeros, none counted. A row of its
    /// own after the early stop's, so no field moved.
    pub(crate) stat_hist: [f32; 4],
    /// THE STANDING-WAVE SHAPES' SETTINGS (the shader's `trap_wave`, coloring plan §12): the trap's
    /// four words ([`fractadyne_core::coloring::TrapWaves::words`]), then the inside's own trap's
    /// ([`trap_wave_rows`]); zeros for every shape that reads none. Two rows of their own after the
    /// layer's fit, so no field moved.
    pub(crate) trap_wave: [u32; 4],
    pub(crate) trap_in_wave: [u32; 4],
    /// THE MASSES (the shader's `mass_head` and `mass_rows`, design/masses.md): how many and the
    /// falloff's power, then three rows a mass, every setting in df32 ([`mass_rows`]); zeros without
    /// masses. Rows of their own after the standing waves', so no field moved.
    pub(crate) mass_head: [u32; 4],
    pub(crate) mass_rows: [[f32; 4]; 12],
    /// THE MIRRORS AND LENSES (the shader's `optic_head`, `optic_soft` and `optic_rows`,
    /// design/optics.md): how many and whether hard, the softness's reciprocals, then five rows an
    /// element, every value in df32 ([`optic_rows`]); zeros without. Rows of their own after the
    /// masses', so no field moved.
    pub(crate) optic_head: [u32; 4],
    pub(crate) optic_soft: [f32; 4],
    pub(crate) optic_rows: [[f32; 4]; OPTIC_ROWS],
}

/// Five rows an element, four elements ([`optic_rows`]).
pub(crate) const OPTIC_ROWS: usize = 5 * fractadyne_core::optics::ELEMENTS_MAX;

/// The mirrors' and lenses' rows for the shader (`optic_head`, `optic_soft`, `optic_rows`):
/// `(count, 1 when hard, where the record starts, 0)`; `(1/softness hi, lo, 2/softness hi, lo)`; then
/// for each active element ([`fractadyne_core::optics::Geom`]) its anchor `a`, its unit vector `u`,
/// `(len hi, lo, extra hi, lo)`, a lens's middle, and `(kind, strength hi, strength lo, 0)`, each value
/// in df32 so the direct path follows the settings to df32's reach. Zeros without an active element:
/// the shader's hop is skipped (a uniform branch inside the masses' pipelines). The record
/// ([`optics_record`]) follows the orbit's `orbit_rows` samples and, with the masses' momentum, as many
/// V samples ([`masses_after_orbit`]).
pub(crate) fn optic_rows(
    masses: Option<&fractadyne_core::masses::Masses>,
    orbit_rows: usize,
) -> ([u32; 4], [f32; 4], [[f32; 4]; OPTIC_ROWS]) {
    use fractadyne_core::optics::Kind;
    let mut rows = [[0.0f32; 4]; OPTIC_ROWS];
    let Some(o) = masses.map(|m| m.optics()).filter(|o| o.active()) else {
        return ([0; 4], [0.0; 4], rows);
    };
    let geoms = o.geoms();
    let pair = |a: f64, b: f64| {
        let (x, y) = (df32_of(a), df32_of(b));
        [x[0], x[1], y[0], y[1]]
    };
    for (k, g) in geoms
        .iter()
        .enumerate()
        .take(fractadyne_core::optics::ELEMENTS_MAX)
    {
        let kind = match g.kind {
            Kind::Line => 0.0,
            Kind::Arc => 1.0,
            Kind::Parabola => 2.0,
            Kind::Lens => 3.0,
        };
        let s = df32_of(g.strength);
        rows[5 * k] = pair(g.a.0, g.a.1);
        rows[5 * k + 1] = pair(g.u.0, g.u.1);
        rows[5 * k + 2] = pair(g.len, g.extra);
        rows[5 * k + 3] = pair(g.mid.0, g.mid.1);
        rows[5 * k + 4] = [kind, s[0], s[1], f32::from(g.side.index())];
    }
    let soft = o.softness();
    let hard = soft == 0.0;
    let soft_row = if hard {
        [0.0; 4]
    } else {
        pair(1.0 / soft, 2.0 / soft)
    };
    let momentum = masses.is_some_and(|m| m.momentum() != 0.0);
    let record = orbit_rows * if momentum { 2 } else { 1 };
    (
        [
            geoms.len().min(fractadyne_core::optics::ELEMENTS_MAX) as u32,
            u32::from(hard),
            u32::try_from(record).unwrap_or(u32::MAX),
            0,
        ],
        soft_row,
        rows,
    )
}

/// An `f64` as df32, (hi, lo): hi the nearest f32, lo the nearest f32 to what is left.
fn df32_of(v: f64) -> [f32; 2] {
    let hi = v as f32;
    [hi, (v - f64::from(hi)) as f32]
}

/// What follows a masses' orbit in the reference buffer (`masses_v`): the momentum's V samples, as
/// many as the orbit's samples so that the mirrors' and lenses' record after them starts where
/// [`optic_rows`] says, then the record ([`optics_record`]); the V samples alone without an active
/// element. A frame with elements takes no BLA tree (the record goes where it would).
pub fn masses_after_orbit(
    orbit: &[[f32; 4]],
    mut v: Vec<[f32; 4]>,
    masses: &fractadyne_core::masses::Masses,
    trace: &fractadyne_core::optics::OpticsTrace,
) -> Vec<[f32; 4]> {
    if !masses.optics().active() {
        return v;
    }
    if masses.momentum() != 0.0 {
        v.resize(orbit.len(), [0.0; 4]);
    } else {
        v.clear();
    }
    v.extend(optics_record(orbit, trace, masses.optics()));
    v
}

/// Whether `after` (what follows an orbit of `orbit_rows` samples: the momentum's V samples, then the
/// record) holds the mirrors' and lenses' whole record where [`optic_rows`] says it starts: its header,
/// its table, and every entry the table points to, to its last row. ⛔A cut record (2026-12-14: the
/// reference build cut `after` to the orbit's length, as it does the V samples) reads as zeros past
/// its end, and every pixel there loses its meetings.
pub fn optics_record_whole(
    after: &[[f32; 4]],
    orbit_rows: usize,
    masses: Option<&fractadyne_core::masses::Masses>,
) -> bool {
    let start = if masses.is_some_and(|m| m.momentum() != 0.0) {
        orbit_rows
    } else {
        0
    };
    let Some(rec) = after.get(start..) else {
        return false;
    };
    let Some(head) = rec.first() else {
        return false;
    };
    let steps = head[0] as usize * 65536 + head[1] as usize;
    let table = steps.div_ceil(2);
    if rec.len() < 1 + table {
        return false;
    }
    (0..steps).all(|n| {
        let row = rec[1 + n / 2];
        let (a, b) = if n % 2 == 1 {
            (row[2], row[3])
        } else {
            (row[0], row[1])
        };
        if b < 0.0 {
            return true;
        }
        let at = a as usize * 65536 + b as usize;
        let Some(h) = rec.get(at) else {
            return false;
        };
        let (m, f) = (h[0] as usize, h[1] as usize);
        at + 1 + usize::from(m > 0) + 3 * m + 3 * f <= rec.len()
    })
}

/// ⭐THE MIRRORS' AND LENSES' RECORD for the deep difference step (the shader's `op_entry` and
/// `optics_delta`, design/optics.md §13). Row 0: the steps, `(n div 65536, n mod 65536, 0, 0)`. Then a
/// table, two steps a row, each `(at div 65536, at mod 65536)`, where its entry starts (rows from row
/// 0); or `(clearance, −1)` for a step that met nothing and came near no boundary: how far its segment
/// from Z_n to Z_{n+1} as the card holds them keeps from every element
/// ([`fractadyne_core::optics::Optics::clearance`], halved, less 1e-13 for the elements' rounding to
/// df32; 0 where that leaves nothing). Then the entries: `(meetings, fixes, 0, 0)`; with a meeting, the
/// step's end before the hop as an orbit sample holds a value; three rows a meeting, `(element, root,
/// 0, 0)` and its root's `(t, s)` and `(1 − t, 1 − s)` in df32; three a fix, `(stage, element, root,
/// 0)` and the same two (a grazing curve's discriminant, root 2: `(disc, 0)` and zeros). Every whole
/// number an f32's exact value: a u32's bits could be flushed as a denormal.
pub fn optics_record(
    orbit: &[[f32; 4]],
    trace: &fractadyne_core::optics::OpticsTrace,
    optics: &fractadyne_core::optics::Optics,
) -> Vec<[f32; 4]> {
    let steps = trace.steps();
    let split = |n: usize| [(n / 65536) as f32, (n % 65536) as f32];
    let pair = |a: f64, b: f64| {
        let (x, y) = (df32_of(a), df32_of(b));
        [x[0], x[1], y[0], y[1]]
    };
    // An orbit sample as the shader's `orbit_cdf` reads it: 0 at an extended-range dip.
    let xy = |s: &[f32; 4]| {
        if s[0] == 0.0 && s[2].abs() >= 2.0 {
            (0.0, 0.0)
        } else {
            (
                f64::from(s[0]) + f64::from(s[2]),
                f64::from(s[1]) + f64::from(s[3]),
            )
        }
    };
    let mut table = vec![[0.0f32; 4]; steps.div_ceil(2)];
    let base = 1 + table.len();
    let mut data: Vec<[f32; 4]> = Vec::new();
    let mut ends = trace.ends.iter();
    for n in 0..steps {
        let (ms, fs) = trace.step(n);
        let slot = if ms.is_empty() && fs.is_empty() {
            let c = match (orbit.get(n), orbit.get(n + 1)) {
                (Some(a), Some(b)) => optics.clearance(xy(a), xy(b)) * 0.5 - 1e-13,
                _ => 0.0,
            };
            [if c > 0.0 { c as f32 } else { 0.0 }, -1.0]
        } else {
            let at = base + data.len();
            data.push([ms.len() as f32, fs.len() as f32, 0.0, 0.0]);
            if !ms.is_empty() {
                let (wx, wy) = ends.next().copied().unwrap_or_default();
                let (x, y) = (df32_of(wx), df32_of(wy));
                data.push([x[0], y[0], x[1], y[1]]);
            }
            for m in ms {
                data.push([f32::from(m.elem), f32::from(m.root), 0.0, 0.0]);
                data.push(pair(m.r.t, m.r.s));
                data.push(pair(m.r.tc, m.r.sc));
            }
            for f in fs {
                data.push([
                    f32::from(f.stage),
                    f32::from(f.elem),
                    f32::from(f.root),
                    0.0,
                ]);
                if f.root == 2 {
                    data.push(pair(f.disc, 0.0));
                    data.push([0.0; 4]);
                } else {
                    data.push(pair(f.r.t, f.r.s));
                    data.push(pair(f.r.tc, f.r.sc));
                }
            }
            split(at)
        };
        let row = &mut table[n / 2];
        row[2 * (n % 2)] = slot[0];
        row[2 * (n % 2) + 1] = slot[1];
    }
    let head = split(steps);
    let mut out = Vec::with_capacity(base + data.len());
    out.push([head[0], head[1], 0.0, 0.0]);
    out.extend(table);
    out.extend(data);
    out
}

/// The masses' rows for the shader (`mass_head`, `mass_rows`): `(count, falloff power, 0, 0)`, then
/// for each mass its position `(x hi, x lo, y hi, y lo)`, its strength `(pull hi, pull lo, swirl hi,
/// swirl lo)` and `(softness² hi, lo, 0, 0)`, each in df32 so the direct path iterates the settings
/// to df32's reach (an f32 setting moves the set by a part in 1e7, about a pixel where direct mode
/// hands over to perturbation). Zeros for no masses, or none that moves an orbit
/// ([`fractadyne_core::masses::Masses::active`]): such a frame takes the pipelines without the term.
pub(crate) fn mass_rows(masses: Option<&fractadyne_core::masses::Masses>) -> ([u32; 4], [[f32; 4]; 12]) {
    let mut rows = [[0.0f32; 4]; 12];
    let Some(m) = masses.filter(|m| m.pulls()) else {
        return ([0; 4], rows);
    };
    for (k, mass) in m.list().iter().enumerate().take(4) {
        let (x, y) = (df32_of(mass.x), df32_of(mass.y));
        let (p, s) = (df32_of(mass.pull), df32_of(mass.swirl));
        let s2 = df32_of(mass.soft * mass.soft);
        rows[3 * k] = [x[0], x[1], y[0], y[1]];
        rows[3 * k + 1] = [p[0], p[1], s[0], s[1]];
        rows[3 * k + 2] = [s2[0], s2[1], 0.0, 0.0];
    }
    // The momentum (design/masses.md §17) in df32, in mass 0's third row's free half: the shader's
    // `masses_momentum` reads it; 0 is the masses' step bit for bit.
    let mu = df32_of(m.momentum());
    rows[2][2] = mu[0];
    rows[2][3] = mu[1];
    ([m.list().len().min(4) as u32, u32::from(m.falloff.power()), 0, 0], rows)
}

/// The standing-wave settings' rows for the shader (`trap_wave`, `trap_in_wave`): the trap's words as
/// its shape (`trap_type`, a GPU number) reads them, and the inside's own trap's while it has one;
/// zeros while the frame does not accumulate the trap, and for every shape that reads none. A round
/// drum with two modes gets its radial table's place in its third word: the tables start at `tables`
/// in the reference buffer, the trap's first ([`drum_table_modes`]).
pub(crate) fn trap_wave_rows(
    trap_type: u32,
    trap: fractadyne_core::coloring::TrapPlace,
    inside: Option<(
        fractadyne_core::coloring::TrapType,
        fractadyne_core::coloring::TrapPlace,
    )>,
    accumulated: bool,
    tables: usize,
) -> ([u32; 4], [u32; 4]) {
    if !accumulated {
        return ([0; 4], [0; 4]);
    }
    let shape = fractadyne_core::coloring::TrapType::from_gpu_id(trap_type).unwrap_or_default();
    let modes = drum_table_modes(trap_type, trap, inside, accumulated);
    let (mut t, mut i) = (
        trap.wave_words(shape),
        inside.map_or([0; 4], |(s, p)| p.wave_words(s)),
    );
    let mut at = tables as u32;
    if modes[0].is_some() {
        t[2] = at;
        at += fractadyne_core::coloring::DRUM_TABLE_N as u32;
    }
    if modes[1].is_some() {
        i[2] = at;
    }
    (t, i)
}

/// The modes of the round drums with two modes a frame's traps draw (coloring plan §12, step 8): the
/// trap's, then the inside's own, each `(mode, second mode)`, none for any other trap or while the frame
/// does not accumulate the trap. Each reads a radial table ([`drum_tables`]).
pub(crate) fn drum_table_modes(
    trap_type: u32,
    trap: fractadyne_core::coloring::TrapPlace,
    inside: Option<(
        fractadyne_core::coloring::TrapType,
        fractadyne_core::coloring::TrapPlace,
    )>,
    accumulated: bool,
) -> [Option<([u32; 2], [u32; 2])>; 2] {
    use fractadyne_core::coloring::{DrumShape, TrapType};
    let reads = |shape: TrapType, p: fractadyne_core::coloring::TrapPlace| {
        (accumulated && shape == TrapType::Drum && p.waves.drum == DrumShape::Round)
            .then_some(())
            .and(p.waves.mode2)
            .map(|m2| (p.waves.mode, m2))
    };
    let shape = TrapType::from_gpu_id(trap_type).unwrap_or_default();
    [reads(shape, trap), inside.and_then(|(s, p)| reads(s, p))]
}

/// The radial tables of `modes` ([`drum_table_modes`]) as the reference buffer holds them, one after the
/// other.
pub(crate) fn drum_tables(modes: [Option<([u32; 2], [u32; 2])>; 2]) -> Vec<[f32; 4]> {
    modes
        .iter()
        .flatten()
        .flat_map(|&(a, b)| fractadyne_core::coloring::drum_table(a, b))
        .collect()
}

/// A key that changes with [`drum_tables`]' content, without building it.
pub(crate) fn drum_tables_key(modes: [Option<([u32; 2], [u32; 2])>; 2]) -> u64 {
    let mut key = 0xcbf2_9ce4_8422_2325u64;
    for (k, m) in modes.iter().enumerate() {
        if let Some((a, b)) = *m {
            for v in [k as u32, a[0], a[1], b[0], b[1]] {
                key = (key ^ u64::from(v)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    key
}

/// How many vec4s [`drum_tables`] takes for `modes`.
pub(crate) fn drum_tables_len(modes: [Option<([u32; 2], [u32; 2])>; 2]) -> usize {
    modes.iter().flatten().count() * fractadyne_core::coloring::DRUM_TABLE_N
}

/// The trap's tail for the shader (`trap_tail_g`, `trap_tail_inv`, `trap_tail_b`,
/// `trap_tail_floor`): a tail of `tail` iterations (`fractadyne_core::coloring::Trap::tail`) while
/// the frame accumulates the trap; else, and for 0, `[1, 0, 0, 0]`, which leaves every distance as it
/// was. One iteration grows an aged distance `t` to `t * g + b`
/// (`fractadyne_core::coloring::trap_tail_age` by `g`).
pub(crate) fn trap_tail_row(tail: u32, accumulated: bool) -> [f32; 4] {
    if tail == 0 || !accumulated {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let floor = fractadyne_core::coloring::TRAP_TAIL_FLOOR;
    // g - 1 by `exp_m1`: 2^(1/tail) is close to 1.
    let b = floor * (std::f64::consts::LN_2 / f64::from(tail)).exp_m1();
    [fractadyne_core::coloring::trap_tail_growth(tail) as f32, (1.0 / f64::from(tail)) as f32, b as f32, floor as f32]
}

/// A trap outline as the iterate shader reads it (coloring plan F4, part 4): its cells, list entries
/// (each index with its distance from its cell's center) and segments ([`fractadyne_core::outline::Outline::gpu_data`]), appended to the reference buffer
/// after everything else, and its key, which says when to upload it again.
#[derive(Debug)]
pub struct OutlineGpu {
    pub data: Vec<[f32; 4]>,
    pub layout: fractadyne_core::outline::GpuLayout,
    pub key: u64,
    /// Its longest cell list: the most segments one step's distance can scan (the trap's price in a
    /// chunked export, `ExportRequest::trap_serial_ms`).
    pub longest: u32,
}

impl OutlineGpu {
    pub fn of(outline: &fractadyne_core::outline::Outline) -> OutlineGpu {
        let (data, layout) = outline.gpu_data();
        OutlineGpu { data, layout, key: outline.key(), longest: outline.longest_cell() as u32 }
    }
}

/// The outline's uniform row: its three parts' first vec4s in the reference buffer, from `base`
/// where it was written, and 1 for on; zeros without one, or when no trap of this frame reads it.
pub(crate) fn outline_row(base: usize, outline: Option<&OutlineGpu>, read: bool) -> [u32; 4] {
    match outline {
        Some(o) if read => {
            let b = base as u32;
            [b + o.layout.cells, b + o.layout.idx, b + o.layout.segs, 1]
        }
        _ => [0; 4],
    }
}

/// The Smooth method's band texture as a frame draws it (coloring plan E1, E2): the statistic, its
/// strength in palette cycles per unit of it, and how near the set it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandTexturing {
    pub texture: fractadyne_core::coloring::BandTexture,
    pub amount: f32,
    /// E2: the texture weighted by exp(-d / near_px), d the pixel's distance to the set in output
    /// pixels, so it grows out of the filaments and fades into plain bands; 0: everywhere.
    pub near_px: f32,
}

/// The color uniform's band texture words (coloring plan E1, E2): `(lane, strength, center, near)`,
/// the lane 0 (none) but for the Smooth method with a texture at a strength above 0, whose statistic
/// the frame then accumulates. At strength 0 the color pass is plain Smooth's (its distance-sized
/// palette footprint included).
pub(crate) fn band_texture_words(method: u32, tex: BandTexturing) -> (u32, f32, f32, f32) {
    let BandTexturing { texture: t, amount, near_px } = tex;
    if method != fractadyne_core::coloring::ColorMethod::Smooth.gpu_id() || t == fractadyne_core::coloring::BandTexture::None || !(amount > 0.0) {
        return (0, 0.0, 0.0, 0.0);
    }
    (t.gpu_id(), amount, t.center(), if near_px > 0.0 { near_px } else { 0.0 })
}

/// The Smooth method's statistic layer as a frame draws it (coloring plan E3, "two-layer blend"): a
/// gray from an orbit statistic, `0.5 + contrast · (statistic − center)` clamped, merged over the
/// palette's color by a blend mode, at an opacity (0: off).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatLayering {
    /// Which statistic: the same choice as the band texture's (`BandTexture::None`: no layer).
    pub statistic: fractadyne_core::coloring::BandTexture,
    pub blend: fractadyne_core::coloring::BlendMode,
    pub contrast: f32,
    pub opacity: f32,
}

/// Each statistic's fit to the picture (`fractadyne_core::coloring::StatFit`), the stripe average's
/// and the triangle inequality's (`BandTexture::gpu_id` − 1): the layer, the bump and the gloss draw
/// a statistic about its fit; `None`, about its fixed center at the fixed stretch.
pub type StatFits = [Option<fractadyne_core::coloring::StatFit>; 2];

/// The center and the gray's contrast of statistic `t` for a layer `contrast`: its fit's from
/// `fits` ([`fractadyne_core::coloring::StatFit::contrast`]), else its fixed center and `contrast`.
pub(crate) fn stat_center_contrast(
    t: fractadyne_core::coloring::BandTexture,
    contrast: f32,
    fits: &StatFits,
) -> (f32, f32) {
    match (t.gpu_id() as usize)
        .checked_sub(1)
        .and_then(|i| fits.get(i).copied().flatten())
    {
        Some(fit) => (fit.center, fit.contrast(contrast)),
        None => (t.center(), contrast),
    }
}

/// The color uniform's statistic layer words (coloring plan E3): `(lane, blend, contrast,
/// opacity, center)`, the lane 0 (none) but for the Smooth method with a layer at an opacity above
/// 0, whose statistic the frame then accumulates. Off, the color pass is plain Smooth's. The center
/// and the contrast are the statistic's fit's when `fits` has one ([`stat_center_contrast`]).
pub(crate) fn stat_layer_words(
    method: u32,
    l: StatLayering,
    fits: &StatFits,
) -> (u32, u32, f32, f32, f32) {
    let StatLayering { statistic: t, blend, contrast, opacity } = l;
    if method != fractadyne_core::coloring::ColorMethod::Smooth.gpu_id() || t == fractadyne_core::coloring::BandTexture::None || !(opacity > 0.0) {
        return (0, 0, 0.0, 0.0, 0.0);
    }
    let contrast = if contrast.is_finite() { contrast.max(0.0) } else { fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT };
    let (center, contrast) = stat_center_contrast(t, contrast, fits);
    (
        t.gpu_id(),
        blend.gpu_id(),
        contrast,
        opacity.min(1.0),
        center,
    )
}

/// The Smooth method's statistic bump as a frame draws it (coloring plan E4): the statistic's gray
/// (as the layer makes it, at the default contrast) read as a height, `height` output pixels per
/// unit, its slope added to the relief light's surface, or lit alone with the relief off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatBump {
    /// Which statistic: the same choice as the band texture's (`BandTexture::None`: no bump).
    pub statistic: fractadyne_core::coloring::BandTexture,
    pub height: f32,
}

/// The color uniform's statistic bump words (coloring plan E4): `(lane, height, center, contrast)`,
/// the lane 0 (none) but for the Smooth method with a bump of a height above 0, whose statistic the
/// frame then accumulates. Off, the relief is as before to the bit. The gray is the layer's at the
/// default contrast, about the statistic's fit when `fits` has one ([`stat_center_contrast`]).
pub(crate) fn stat_bump_words(method: u32, b: StatBump, fits: &StatFits) -> (u32, f32, f32, f32) {
    let StatBump { statistic: t, height } = b;
    if method != fractadyne_core::coloring::ColorMethod::Smooth.gpu_id() || t == fractadyne_core::coloring::BandTexture::None || !(height > 0.0) {
        return (0, 0.0, 0.0, 0.0);
    }
    let (center, contrast) =
        stat_center_contrast(t, fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT, fits);
    (
        t.gpu_id(),
        height.min(fractadyne_core::coloring::BUMP_HEIGHT_MAX),
        center,
        contrast,
    )
}

/// The Smooth method's gloss as a frame draws it (coloring plan E5): the relief light's highlight
/// scaled by a statistic's gray (as the layer makes it, at the default contrast; the pixel's mean),
/// [`fractadyne_core::coloring::gloss_weight`]. Seen only where the highlight is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatGloss {
    /// Which statistic: the same choice as the band texture's (`BandTexture::None`: no gloss).
    pub statistic: fractadyne_core::coloring::BandTexture,
    pub amount: f32,
}

/// The color uniform's gloss words (coloring plan E5): `(lane, amount, center, contrast)`, the lane
/// 0 (none) but for the Smooth method with a gloss of an amount above 0, whose statistic the frame
/// then accumulates. Off, the highlight is as before to the bit. The gray is the layer's at the
/// default contrast, about the statistic's fit when `fits` has one ([`stat_center_contrast`]).
pub(crate) fn stat_gloss_words(method: u32, g: StatGloss, fits: &StatFits) -> (u32, f32, f32, f32) {
    let StatGloss { statistic: t, amount } = g;
    if method != fractadyne_core::coloring::ColorMethod::Smooth.gpu_id() || t == fractadyne_core::coloring::BandTexture::None || !(amount > 0.0) {
        return (0, 0.0, 0.0, 0.0);
    }
    let (center, contrast) =
        stat_center_contrast(t, fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT, fits);
    (t.gpu_id(), amount.min(1.0), center, contrast)
}

/// Which statistics a frame's layer, bump and gloss draw, `[stripe, triangle]`: the ones whose
/// histograms ([`CTR_STAT_HIST`]) a fit needs counted.
pub fn stat_fit_lanes(method: u32, l: StatLayering, b: StatBump, g: StatGloss) -> [bool; 2] {
    let none = StatFits::default();
    let mut lanes = [false; 2];
    for lane in [
        stat_layer_words(method, l, &none).0,
        stat_bump_words(method, b, &none).0,
        stat_gloss_words(method, g, &none).0,
    ] {
        if let Some(on) = (lane as usize)
            .checked_sub(1)
            .and_then(|i| lanes.get_mut(i))
        {
            *on = true;
        }
    }
    lanes
}

/// The colorings by the angle of the escaping orbit's final z as a frame draws them (coloring plan
/// D1), over any method. A frame that draws one must carry the final angle (`orbit_stats`); a texel
/// without it keeps its color. (The rays are [`GridLines::rays`].)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AngleColoring {
    /// Angle phase: how many palette cycles a turn of the angle takes (0 none, negative the other
    /// way round).
    pub phase: f32,
    /// Binary decomposition: how much the half of each cell whose final z is below the real axis is
    /// darkened (0 none, 1 to black).
    pub binary: f32,
}

impl AngleColoring {
    /// Whether it changes any color (it reads the final angle then).
    pub fn draws(&self) -> bool {
        self.gpu_phase() != 0.0 || self.gpu_binary() > 0.0
    }

    /// `ColorUniforms.angle_phase`.
    pub(crate) fn gpu_phase(&self) -> f32 {
        let m = fractadyne_core::coloring::ANGLE_PHASE_MAX;
        if self.phase.is_finite() { self.phase.clamp(-m, m) } else { 0.0 }
    }

    /// `ColorUniforms.binary_strength`.
    pub(crate) fn gpu_binary(&self) -> f32 {
        if self.binary.is_finite() { self.binary.clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// Whether a color pass whose uniforms carry `binary_strength` and `grid_on` draws Binary
/// decomposition or the rays (coloring plan D1), which only a pipeline built with
/// [`color_constants`]`(true)` has compiled in (`ANGLE_LINES` in the shader). Their code alone cost
/// the color pass 0.6 to 0.8 ms a frame with both off (3.1 to 3.5 ms at 3840x2160 ss 2 on the RTX
/// 3080; coloring plan §11, item 1, 2026-12-06), so a frame that draws neither takes the pipeline
/// without them. Asked of the very words the uniforms carry ([`AngleColoring::gpu_binary`],
/// [`GridLines::gpu_on`], [`ColorUniforms::angle_lines`]), and true wherever the shader would draw
/// one (a strength that is not a number too, which `gpu_binary` never makes).
/// ⛔A color pipeline built without them draws neither: every color pass must ask this.
pub(crate) fn angle_lines(binary_strength: f32, grid_on: u32) -> bool {
    binary_strength > 0.0 || binary_strength.is_nan() || grid_on & 2 != 0
}

/// The color pipelines' overridable constants: `ANGLE_LINES` for a frame that draws Binary
/// decomposition or the rays ([`angle_lines`]); off, the empty map, the shader's default.
pub(crate) fn color_constants(lines: bool) -> &'static std::collections::HashMap<String, f64> {
    use std::collections::HashMap;
    type Map = std::sync::OnceLock<HashMap<String, f64>>;
    static MAPS: [Map; 2] = [const { Map::new() }; 2];
    MAPS[usize::from(lines)].get_or_init(|| {
        let mut m = HashMap::new();
        if lines {
            m.insert("ANGLE_LINES".to_string(), 1.0);
        }
        m
    })
}

impl ColorUniforms {
    /// [`angle_lines`] of these uniforms: whether their pass needs the color pipeline with Binary
    /// decomposition and the rays compiled in.
    pub(crate) fn angle_lines(&self) -> bool {
        angle_lines(self.binary_strength, self.grid_on)
    }
}

/// `ColorUniforms.angle_nu_floor` and `.ray_base` for `formula`
/// ([`fractadyne_core::coloring::AngleForm`]; its degree is [`aa_ln_p`]).
pub(crate) fn angle_form_words(formula: u32) -> (f32, f32) {
    let f = fractadyne_core::coloring::AngleForm::of(formula);
    (f.nu_floor as f32, f.ray_base as f32)
}

/// THE COUNT BASE (coloring plan D2): how far below its value a frame stores each pixel's escape
/// count. The count is an f32 in the iteration texture, whose fraction runs out as the count grows
/// (1/8 of an iteration at 2^20, none past 2^23), and the palette map's `count·cycle + offset` loses
/// as much again; a frame whose counts all lie far up stores them less a base instead, and its
/// palette map is rewritten about the base ([`count_rebased_map`]), so its colors keep the fraction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountBase {
    /// A colored export or a G-buffer ([`render_lanes`]) measures its frame first when its counts
    /// can reach [`COUNT_BASE_MIN`] ([`count_base_for`]); the raw planes ([`render_iter`],
    /// [`render_iter_tiled`]) take 0.
    #[default]
    Auto,
    /// This base (0: every count as it always was). A pixel that escapes below it is stored as 0
    /// and counted ([`CTR_BELOW_BASE`]).
    Fixed(u32),
}

/// The lowest count a frame must reach everywhere before it is stored less a base (2^21): below
/// it the f32 count keeps a quarter of an iteration or better, and the frame is stored as before.
pub const COUNT_BASE_MIN: u32 = 1 << 21;
/// A base is a multiple of this (2^16), at least this far below the frame's lowest count: room for
/// a pixel the measuring pass did not sample, and the stored counts start at 2^16, where an f32
/// keeps 1/128 of an iteration.
pub const COUNT_BASE_STEP: u32 = 1 << 16;

/// The base for a frame whose lowest escape count is `min` (`None`: nothing escaped): 0 below
/// [`COUNT_BASE_MIN`], else the highest multiple of [`COUNT_BASE_STEP`] at least one step below it.
pub fn count_base_for(min: Option<f64>) -> u32 {
    match min {
        Some(m) if m.is_finite() && m >= f64::from(COUNT_BASE_MIN) => {
            let step = f64::from(COUNT_BASE_STEP);
            let k = ((m - step) / step).floor().max(0.0);
            (k as u32).saturating_mul(COUNT_BASE_STEP)
        }
        _ => 0,
    }
}

/// The live view's margin (2^18): a base it picks sits this far or a step more under the lowest
/// count it read, room for the counts to fall as the view moves before the next reading lands (two
/// or three frames later).
pub const LIVE_COUNT_BASE_MARGIN: u32 = 1 << 18;
/// How far above its base the live view's lowest count may climb before the base follows (2^20):
/// up to there the f32 keeps 1/8 of an iteration.
pub const LIVE_COUNT_BASE_SLACK: u32 = 1 << 20;

/// The base a live view asks for (coloring plan D2), given the one it asks for now and the lowest
/// escape count of its latest reading (`None`: no reading, or nothing escaped, which keeps it):
/// kept while that count stays between one [`COUNT_BASE_STEP`] and [`LIVE_COUNT_BASE_SLACK`] above
/// it, so a small move asks for nothing new; 0 when it comes within a step of the base or under it
/// (a pixel stored below the base reads as the base itself, `escape_range_of`): the next reading,
/// of the counts as they are, places the base again, where stepping it down would leave the frame
/// clamped for as many frames as steps after a jump to a shallower view; else 0 below
/// [`COUNT_BASE_MIN`], or the multiple of [`COUNT_BASE_STEP`] [`LIVE_COUNT_BASE_MARGIN`] to a step
/// more under the count.
pub fn live_count_base(current: u32, min: Option<f64>) -> u32 {
    let Some(m) = min.filter(|m| m.is_finite()) else {
        return current;
    };
    let room = m - f64::from(current);
    if current > 0 && room <= f64::from(LIVE_COUNT_BASE_SLACK) {
        return if room >= f64::from(COUNT_BASE_STEP) { current } else { 0 };
    }
    if m < f64::from(COUNT_BASE_MIN) {
        return 0;
    }
    let step = f64::from(COUNT_BASE_STEP);
    let k = ((m - f64::from(LIVE_COUNT_BASE_MARGIN)) / step).floor().max(0.0);
    (k as u32).saturating_mul(COUNT_BASE_STEP)
}

/// A frame's escape range as bits, `(min, max)`, of the counts themselves from its counters and the
/// count base its pass stored at (coloring plan D2): the shader's range is of the counts less the
/// base, and a sample below the base (stored as 0, `CTR_BELOW_BASE`) reads as the base itself, so
/// the app's next base goes lower. No escape (`min` = `u32::MAX`), or base 0: as the counters
/// hold them, to the bit.
pub(crate) fn escape_range_of(slots: &[u32], base: u32) -> (u32, u32) {
    let (lo, hi) = (slots[CTR_ESC_MIN], slots[CTR_ESC_MAX]);
    if base == 0 || lo == u32::MAX {
        return (lo, hi);
    }
    let b = base as f32;
    let mut mn = f32::from_bits(lo) + b;
    if slots[CTR_BELOW_BASE] > 0 {
        mn = mn.min(b);
    }
    (mn.to_bits(), (f32::from_bits(hi) + b).to_bits())
}

/// The iteration uniform's count-base row ([`IterUniforms::count_row`]) for `base`.
pub(crate) fn count_row(base: u32) -> [u32; 4] {
    [base, 0, 0, 0]
}

/// The attracting cycle a Julia set's inside settles onto, for the basins' smooth count (coloring
/// plan D4, pauldelbrot's method): one cycle point every pixel is measured against, the cycle's
/// period, `log2|λ|` of its multiplier (below 0; -inf for a superattracting cycle) and the family's
/// degree. Found once per view on the CPU (`fractadyne_core::cycle::attracting_cycle`). ⭐Period 0:
/// the basins were asked for and there is no cycle (another family, a constant that attracts none):
/// every interior pixel then reads "never settled", the inside one color, rather than the trap
/// distance its lane would otherwise hold. ⭐`plane`: the parameter plane (D4 point 4), where each
/// pixel has a cycle of its own: no point; the period's walk (D3) finds each pixel's, and its count
/// is the model's from its multiplier (`fractadyne_core::cycle::basin_model_count`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basin {
    pub point: [f64; 2],
    pub period: u32,
    pub log2_multiplier: f64,
    pub degree: u32,
    pub plane: bool,
}

impl Basin {
    /// The parameter plane's basins for the family of degree `degree`.
    pub fn plane(degree: u32) -> Basin {
        Basin {
            point: [0.0, 0.0],
            period: 0,
            log2_multiplier: 0.0,
            degree,
            plane: true,
        }
    }
}

/// The disk the basins' count is read in, about the chosen cycle point, for a cycle that attracts
/// linearly: the prototype's (design/coloring-plan.md D4). Small enough that the orbit's distance
/// shrinks by `|λ|` a period inside it, large enough that f32 resolves the distance there. The
/// parameter plane's model reads in the same disk, its gauge.
pub const BASIN_EPS: f64 = fractadyne_core::cycle::BASIN_EPS;
/// Below this `|λ|` the cycle is treated as superattracting (the distance squares each period, not
/// shrinks by `|λ|`), read in the larger disk [`BASIN_EPS_SUPER`].
pub const BASIN_SUPER_LAMBDA: f64 = 1.0e-2;
pub const BASIN_EPS_SUPER: f64 = 1.0e-2;

/// The iteration uniform's basin rows ([`IterUniforms::basin_a`], `basin_k`): zeros (off) without
/// a cycle. A pixel first within `ε` of the point at iteration `n`, at distance `d`, counts
/// `n / p + frac`: linearly `frac = (ln d - ln r) / (ln ε - ln r)`, `r = ε|λ|` the disk's image a
/// period later; superattracting `frac = 1 - ln(ln d / ln ε) / ln degree`. Either way the count is
/// the same whichever later visit reads it (a period on, `n/p` gains 1 and `frac` loses 1). The
/// parameter plane: the switch at 2 and `(0, ln ε, 0, degree)`, for the shader's model count from
/// each pixel's own multiplier (`basin_plane_count`).
pub(crate) fn basin_rows(b: Option<&Basin>) -> ([f32; 4], [f32; 4]) {
    let Some(b) = b else {
        return ([0.0; 4], [0.0; 4]);
    };
    if b.plane {
        return (
            [0.0, 0.0, 0.0, 2.0],
            [0.0, BASIN_EPS.ln() as f32, 0.0, b.degree.max(2) as f32],
        );
    }
    if !(b.period > 0 && b.point.iter().all(|v| v.is_finite()) && b.log2_multiplier < 0.0) {
        // Asked for, no cycle: `on` -1, every interior pixel's count -1.
        return ([0.0, 0.0, 0.0, -1.0], [0.0; 4]);
    }
    let inv_p = 1.0 / f64::from(b.period);
    let ln_lam = b.log2_multiplier * std::f64::consts::LN_2;
    if !(ln_lam >= BASIN_SUPER_LAMBDA.ln()) {
        let eps = BASIN_EPS_SUPER;
        let inv_ln_deg = 1.0 / f64::from(b.degree.max(2)).ln();
        ([b.point[0] as f32, b.point[1] as f32, (eps * eps) as f32, 1.0], [inv_p as f32, eps.ln() as f32, inv_ln_deg as f32, 2.0])
    } else {
        let eps = BASIN_EPS;
        let ln_r = eps.ln() + ln_lam;
        ([b.point[0] as f32, b.point[1] as f32, (eps * eps) as f32, 1.0], [inv_p as f32, ln_r as f32, (1.0 / -ln_lam) as f32, 1.0])
    }
}

/// The iteration uniform's early-stop row ([`IterUniforms::cycle_stop`], coloring plan D4 point 3):
/// `(re, im, radius², 1)` for a cycle point and the radius within which an orbit is settled; zeros
/// (off) without one, or with a value that is not finite or a radius that is not positive.
pub(crate) fn cycle_stop_row(s: Option<[f64; 3]>) -> [f32; 4] {
    match s {
        Some([x, y, r]) if x.is_finite() && y.is_finite() && r > 0.0 && r.is_finite() => {
            [x as f32, y as f32, (r * r) as f32, 1.0]
        }
        _ => [0.0; 4],
    }
}

#[cfg(test)]
#[path = "../tests/unit/basin_rows_tests.rs"]
mod basin_rows_tests;

/// The iteration uniform's rotation row ([`IterUniforms::view_rot`]) for a view turned `deg`
/// degrees counterclockwise: `(cos, sin, 1, 0)`, exact at quarter turns
/// ([`fractadyne_core::rotation_cos_sin`]); `(1, 0, 0, 0)` unturned, which the shader reads as off.
pub(crate) fn view_rot_row(deg: f64) -> [f32; 4] {
    if deg == 0.0 || !deg.is_finite() {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let (c, s) = fractadyne_core::rotation_cos_sin(deg);
    [c as f32, s as f32, 1.0, 0.0]
}

/// A palette map's `(offset, lo)` for counts stored `base` below their value (coloring plan D2):
/// the same palette coordinate for every count, worked out in f64. A curve or an equalized map (C2,
/// C6) measures from its floor `lo`, which moves down by the base; a linear one adds `base · cycle`
/// to its offset, reduced modulo 2 (the period of both Repeat and Mirror, `wrap` 0 and 1, whole
/// numbers of Steps included) so it stays small in the f32 the shader adds it in, and under Clamp
/// (2) as it is. Base 0: as given, to the bit.
pub fn count_rebased_map(mode: u32, equalized: bool, cycle: f32, offset: f32, lo: f32, wrap: u32, base: u32) -> (f32, f32) {
    if base == 0 {
        return (offset, lo);
    }
    let b = f64::from(base);
    if mode != 0 || equalized {
        return (offset, (f64::from(lo) - b) as f32);
    }
    let o = f64::from(offset) + b * f64::from(cycle);
    let o = if wrap <= 1 { o - 2.0 * (o / 2.0).floor() } else { o };
    (o as f32, lo)
}

#[cfg(test)]
#[path = "../tests/unit/count_base_tests.rs"]
mod count_base_tests;
#[cfg(test)]
#[path = "../tests/unit/angle_words_tests.rs"]
mod angle_words_tests;

/// Where the orbit trap sits, turned and sized (the shader's `trap_c` .. `trap_on`; coloring plan
/// F4): the shape's coordinates are `w = R(−θ)·(z − center)·inv_size` and its distance is
/// `size · shape(w)`, as [`fractadyne_core::coloring::TrapPlace::dist`] computes it in f64.
/// `on` 0, all zeros: the unit shape at the origin, computed with no transform at all, as every
/// frame did before F4.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct TrapU {
    pub(crate) center: [f32; 2],
    /// The turn's cosine and sine.
    pub(crate) turn: [f32; 2],
    pub(crate) size: f32,
    pub(crate) inv_size: f32,
    pub(crate) on: u32,
    /// The phase in radians (the sine wave's, [`fractadyne_core::coloring::TrapPlace::phase`]): what
    /// was the block's padding word, so nothing moved.
    pub(crate) phase: f32,
}

/// The inside's own trap for the shader (`trap_in`, `trap_in_row`): its placement and
/// `[1, its shape's GPU number, …]` while the frame accumulates the trap and the inside has one, and
/// in the row's last two words each trap's count, the trap's (`trap_type`, a GPU number) and the
/// inside's ([`TrapPlace::count`](fractadyne_core::coloring::TrapPlace::count): the square wave's
/// harmonics, the sine wave's overlaid ones); zeros while the frame does not accumulate the trap (no
/// second statistic: every frame as before).
pub(crate) fn trap_in_uniform(
    trap_type: u32,
    trap: fractadyne_core::coloring::TrapPlace,
    inside: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
    accumulated: bool,
) -> (TrapU, [u32; 4]) {
    if !accumulated {
        return (TrapU::default(), [0; 4]);
    }
    let count = trap.count(fractadyne_core::coloring::TrapType::from_gpu_id(trap_type).unwrap_or_default());
    match inside {
        Some((shape, place)) => (trap_uniform(place), [1, shape.gpu_id(), count, place.count(shape)]),
        None => (TrapU::default(), [0, 0, count, 0]),
    }
}

/// The trap uniform for a placement, as the shape uses it (`TrapPlace::for_shape`, applied by
/// whoever built the params): `on` 0 at the default, so an unmoved trap keeps every bit.
pub(crate) fn trap_uniform(place: fractadyne_core::coloring::TrapPlace) -> TrapU {
    if place.is_default() {
        return TrapU::default();
    }
    let (c, s) = place.turn();
    TrapU {
        center: place.center,
        turn: [c as f32, s as f32],
        size: place.size,
        inv_size: (1.0 / f64::from(place.size)) as f32,
        on: 1,
        phase: place.phase_radians() as f32,
    }
}

/// THE REFERENCE'S OWN CYCLE, for mode 0's exact-repeat check (`cycle_check_on` in mandelbrot.wgsl):
/// `[fold_end, fold_by, 0, 0]` when the stored reference repeats exactly, `orbit[n] == orbit[n + P]`
/// in all four words for every `n` from `fold_end − P` to the end, else zeros.
///
/// A reference inside a minibrot converges onto its attracting cycle, and once stored in df32 its
/// samples repeat exactly: a Multibrot 7 reference at 7.2e7× did after 3 periods of 136. A pixel in
/// the same minibrot follows it, its δz settling onto a cycle of its own, but its reference index
/// only climbs, so its state never repeated and it ran every iteration. The check compares indices
/// reduced into the period instead; the iteration itself is unchanged.
///
/// Only for a reference that reaches `max_iter`: the one step that reads the index itself rather
/// than the sample there, the end-of-orbit wrap, then comes at `max_iter` at the earliest, where the
/// pixel stops anyway, so two states the check calls equal have the same future. A shorter
/// (partial) reference gets zeros.
pub(crate) fn ref_fold(orbit: &[[f32; 4]], orbit_len: u32, max_iter: u32) -> [u32; 4] {
    let len = (orbit_len as usize).min(orbit.len());
    if len < 3 || (orbit_len as u64) < max_iter as u64 + 1 {
        return [0; 4];
    }
    let bits = |s: &[f32; 4]| s.map(f32::to_bits);
    let last = bits(&orbit[len - 1]);
    let Some(m) = (0..len - 1).rev().find(|&m| bits(&orbit[m]) == last) else {
        return [0; 4];
    };
    let p = len - 1 - m;
    // `orbit[m] == orbit[m + p]` by the search; extend it back as far as it holds.
    let mut n0 = m;
    while n0 > 0 && bits(&orbit[n0 - 1]) == bits(&orbit[n0 - 1 + p]) {
        n0 -= 1;
    }
    [(n0 + p) as u32, p as u32, 0, 0]
}

#[cfg(test)]
#[path = "../tests/unit/ref_fold_tests.rs"]
mod ref_fold_tests;

/// Where an iterate pass puts its texels (the shader's `map_*`): `mode` 0, the default, is the
/// affine grid every render uses; `mode` 1 renders an EXPONENTIAL-MAP STRIP (`design/zoom-video.md`
/// §4), texel `(gx, gy)` (its center at `+ 0.5`) sampled at `u = gx + o`, `v = gy + o` and placed
/// at `r·exp(−s·v)·(cos, sin)(2π·u/W)` from the view center in units of `2^delta_exp`, `W` the
/// pass's full width. In a strip the distance estimate is over each texel's own size and the aux
/// target carries the exact count, its fraction and the final z's angle. Only the strip module
/// reads it (`strip.rs`, `strip.wgsl`): a request with `mode` 1 renders with that module, every
/// other with the built-in one. See [`fractadyne_core::ExpMap`] for the geometry.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StripMap {
    pub mode: u32,
    /// The natural-log radius step of one row: `2π/W` (a conformal strip) or `ln2/rows` (an
    /// octave strip, `fractadyne_core::StripRows`).
    pub s: f32,
    /// The strip's outer radius over `2^delta_exp`.
    pub r: f32,
    /// `o`: where a texel is sampled, from its center — 0 (the center) or −½ (its corner, as Kalles
    /// Fraktaler samples). The shader declares this word `map_pad: u32` and reads it with
    /// `bitcast<f32>`: the shared module's text stays as it was measured (`strip.wgsl`'s note).
    pub offset: f32,
}

impl StripMap {
    /// The strip whose outer radius is `outer_mantissa · 2^outer_exp`, its rows `row_step` apart
    /// in `ln r`, sampled `offset` texels from each texel's center, in a pass whose offsets are in
    /// units of `2^delta_exp`.
    pub fn strip(row_step: f64, offset: f64, outer_mantissa: f64, outer_exp: i32, delta_exp: i32) -> Self {
        StripMap {
            mode: 1,
            s: row_step as f32,
            r: (outer_mantissa * 2f64.powi(outer_exp - delta_exp)) as f32,
            offset: offset as f32,
        }
    }
}

/// THE RENORMALIZED STEP's uniform (the shader's `rn_*`; `rn_enter`'s note): a pixel near the
/// minibrot this reference sees takes `len` iterations per step as `u ↦ u² + c′` — see
/// [`fractadyne_core::RenormStep`] for the derivation. `len == 0` (the default) turns it off and
/// every pixel iterates as before.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Renorm {
    /// `a = Π 2Z_k` as a shared-exponent df32 mantissa `[re_hi, re_lo, im_hi, im_lo]` (exponent
    /// `a_exp`): the u-space reference is `a·Z_{k·len}`.
    pub a: [f32; 4],
    /// `a·b` (mantissa; exponent `ab_exp`).
    pub ab: [f32; 4],
    /// `RefC = a·Z_L` as plain df32 `[re_hi, re_lo, im_hi, im_lo]`.
    pub ref_c: [f32; 4],
    /// `1/a` (mantissa; exponent `inv_a_exp`).
    pub inv_a: [f32; 4],
    /// `b = dZ_L/dc` (mantissa; exponent `b_exp`).
    pub b: [f32; 4],
    pub a_exp: i32,
    pub ab_exp: i32,
    pub inv_a_exp: i32,
    pub b_exp: i32,
    pub len: u32,
    /// The exit radius squared, `R²`.
    pub r2: f32,
    /// log₂ of the largest `|δc|` the model holds for.
    pub dc_log2: f32,
    /// THE U-SPACE BLA ([`fractadyne_core::renorm_bla_gpu`]): 1 + its first node's index past the
    /// orbit (the shader reads it at `orbit_len + bla_off − 1`), 0 = none. Set at upload
    /// ([`rn_bla_k`]), never by the caller.
    pub bla_off: u32,
    /// The u-steps the tree covers, `K = (orbit_len − 1)/len`.
    pub bla_k: u32,
    /// `pad[0]` is the shader's `count_running`: set by the live `prepare` for a counted mode-2
    /// chunk pass (see [`MandelbrotParams::chunk_walk`]), never by a caller. `pad[1]` is the
    /// shader's `norm_base` (f32 bits; [`MandelbrotParams::norm_base`]), also set by `prepare`. The
    /// rest is padding.
    pub pad: [u32; 3],
}

/// The `K` of a u-space tree of `nodes4` `[f32; 4]`s (`BLA_NODE_VEC4S` a node) for a step of `len` iterations over an orbit of
/// `orbit_len` samples, or 0 when the tree is absent or was not built for this orbit (its node
/// count gives it away) — the shader then takes plain u-steps.
pub(crate) fn rn_bla_k(len: u32, orbit_len: u32, nodes4: usize) -> u32 {
    if len == 0 || orbit_len == 0 || nodes4 == 0 {
        return 0;
    }
    let k = (orbit_len - 1) / len;
    if k >= 2 && nodes4 == fractadyne_core::renorm_bla_nodes(k) * fractadyne_core::BLA_NODE_VEC4S { k } else { 0 }
}

/// The largest reference index a resumable pass can store: its state keeps `ref_n` in an f32
/// lane (`info_pack`), exact for integers up to 2^24.
const CRIT_INDEX_MAX: u64 = 1 << 24;

/// THE CRITICAL ORBIT's place in the reference buffer (`crit_on` in mandelbrot.wgsl): `[crit_at,
/// crit_len]`, the shader's two fold-row words, or `[0, 0]` (the rule before, every Mandelbrot
/// view). A Julia view rebases onto whichever of its reference's start and the critical orbit's
/// leaves the smaller δz — see the shader's note for why Z_0 alone loses the pixel. The orbit
/// goes right after the reference samples (`orbit_samples`); only where nothing else follows
/// them (no BLA tree, no u-space tree: neither exists for a Julia view), where every index of it
/// fits a resumable pass's state, and where the buffer can hold it (`limit_slots`, the device's
/// binding size in samples). Every upload and uniform asks this one function, so the words always
/// describe what the buffer holds.
pub(crate) fn crit_span(julia: u32, orbit_samples: usize, tables: usize, crit: usize, limit_slots: u64) -> [u32; 2] {
    let at = orbit_samples as u64;
    let n = crit as u64;
    if julia != 1 || n == 0 || tables != 0 || at + n >= CRIT_INDEX_MAX || at + n > limit_slots {
        return [0, 0];
    }
    [at as u32, n as u32]
}

#[cfg(test)]
#[path = "../tests/unit/crit_span_tests.rs"]
mod crit_span_tests;

impl Renorm {
    /// The uniform for `step`.
    pub fn from_step(step: &fractadyne_core::RenormStep) -> Renorm {
        use fractadyne_core::{CFloatExp, FloatExp};
        let (a, a_exp) = step.a.to_mantissa_exp();
        let (ab, ab_exp) = (step.a * step.b).to_mantissa_exp();
        // 1/a = conj(a)/|a|².
        let n2 = (step.a.re * step.a.re + step.a.im * step.a.im).recip();
        let inv = CFloatExp { re: step.a.re * n2, im: FloatExp { m: -step.a.im.m, e: step.a.im.e } * n2 };
        let (inv_a, inv_a_exp) = inv.to_mantissa_exp();
        let (b, b_exp) = step.b.to_mantissa_exp();
        let df = |v: f64| {
            let hi = v as f32;
            (hi, (v - hi as f64) as f32)
        };
        let (rh, rl) = df(step.ref_c.re.to_f64());
        let (ih, il) = df(step.ref_c.im.to_f64());
        Renorm {
            a,
            ab,
            ref_c: [rh, rl, ih, il],
            inv_a,
            b,
            a_exp,
            ab_exp,
            inv_a_exp,
            b_exp,
            len: step.len,
            r2: (2.0 * step.log2_r).exp2() as f32,
            dc_log2: step.log2_dc_max as f32,
            bla_off: 0,
            bla_k: 0,
            pad: [0; 3],
        }
    }
}

/// The mode-2 df32 tail phase switch (`TAIL_DF32`, a `--set` tunable in the app; on by default).
/// Process-wide rather than threaded through every request: it is a comparison switch, the same
/// for every dispatch of a run.
static TAIL_DF32: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set the df32 tail phase on or off for every dispatch that follows.
pub fn set_tail_df32(on: bool) {
    TAIL_DF32.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The direct loops' exact-repeat check (`CYCLE_CHECK`, a `--set` tunable in the app; on by
/// default). Process-wide for the same reason as [`set_tail_df32`].
static CYCLE_CHECK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set the exact-repeat check on or off for every dispatch that follows.
pub fn set_cycle_check(on: bool) {
    CYCLE_CHECK.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The direct loops' honest step past the critical point (`HONEST_STEP`, a `--set` tunable in the
/// app; on by default). Process-wide for the same reason as [`set_tail_df32`].
static HONEST_STEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set the honest step on or off for every dispatch that follows.
pub fn set_honest_step(on: bool) {
    HONEST_STEP.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The uniform row carrying the tail-phase switch (bit 0 of its first word), the exact-repeat
/// check's OFF bit (bit 1), the honest step's OFF bit (bit 2) and, for a frame whose inside is
/// colored by the period (`walk`, [`fractadyne_core::coloring::InteriorShading::walks`]), the
/// period's walk after a repeat (bit 3, coloring plan D3), and for one colored by its distance
/// (`distance`, [`fractadyne_core::coloring::InteriorShading::walks_distance`]) the walk's distance in
/// place of log2 |λ| (bit 4, coloring plan G1), and for a custom formula whose orbits settle with
/// the inside colored by their basins or the distance to them (`settled`, [`settled_lanes`]) the
/// settled orbit's lanes (bit 5, design/custom-formulas.md §12). The OFF bits are set only when a
/// feature is turned off, so a row built without them reads as on.
pub(crate) fn tail_word(walk: bool, distance: bool, settled: bool) -> [u32; 4] {
    let tail = TAIL_DF32.load(std::sync::atomic::Ordering::Relaxed) as u32;
    let cycle_off = !CYCLE_CHECK.load(std::sync::atomic::Ordering::Relaxed) as u32;
    let honest_off = !HONEST_STEP.load(std::sync::atomic::Ordering::Relaxed) as u32;
    let lanes =
        (u32::from(walk) << 3) | (u32::from(walk && distance) << 4) | (u32::from(settled) << 5);
    [tail | (cycle_off << 1) | (honest_off << 2) | lanes, 0, 0, 0]
}

/// Whether a frame writes a settled orbit's lanes (design/custom-formulas.md §12): its custom formula
/// settles ([`custom::CustomShader::settles`]) and the inside reads them, the basins or the distance.
pub(crate) fn settled_lanes(
    custom: Option<&custom::CustomShader>,
    shading: fractadyne_core::coloring::InteriorShading,
) -> bool {
    use fractadyne_core::coloring::InteriorShading;
    custom.is_some_and(|c| c.settles)
        && matches!(shading, InteriorShading::Basin | InteriorShading::Distance)
}

/// Occupancy-sized export tiles (`TILE_OCCUPANCY`, a `--set` tunable in the app; on by default).
/// See `occupancy_tile` in `export.rs`. Process-wide for the same reason as [`set_tail_df32`].
static TILE_OCCUPANCY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set occupancy-sized export tiles on or off for every export that follows.
pub fn set_tile_occupancy(on: bool) {
    TILE_OCCUPANCY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn tile_occupancy_on() -> bool {
    TILE_OCCUPANCY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Packed tails in the step-bounded export tiles (`TILE_PACK`, a `--set` tunable in the app; on by
/// default). See `Packer` in `export.rs`. Process-wide for the same reason as [`set_tail_df32`].
static TILE_PACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set packed tails on or off for every export that follows.
pub fn set_tile_pack(on: bool) {
    TILE_PACK.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn tile_pack_on() -> bool {
    TILE_PACK.load(std::sync::atomic::Ordering::Relaxed)
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ColorUniforms {
    /// Entries in the baked palette LUT bound at `@group(0) @binding(3)`.
    pub(crate) lut_len: u32,
    pub(crate) cycle: f32,
    pub(crate) offset: f32,
    pub(crate) ss: u32,
    pub(crate) light: u32,         // 0 = off, 1 = slope/relief lighting from the stored normal
    pub(crate) light_angle: f32,   // light direction (radians)
    pub(crate) light_height: f32,  // relief strength (smaller = stronger; ~1.5 default)
    pub(crate) de_on: u32,         // 0 = off, 1 = distance-estimate glow
    pub(crate) de_strength: f32,
    pub(crate) de_width: f32,
    pub(crate) de_phase: f32,
    pub(crate) color_method: u32,
    pub(crate) aa_filter: u32,
    pub(crate) reproject: u32,      // 1 = reprojection: sample the frozen iteration texture scaled+translated
    pub(crate) uv_offset: [f32; 2], // uv translation applied when reproject == 1
    pub(crate) uv_scale: f32,       // uv scale about center (1 = pan only; <1 = zoomed since the frozen frame)
    pub(crate) vig_on: u32,         // 1 = spotlight vignette (dim outside a soft circle)
    pub(crate) vig_dim: f32,
    pub(crate) vig_soft: f32,
    pub(crate) vig_center: [f32; 2], // screen uv
    pub(crate) vig_radius: f32,
    /// 1 = interpolate between LUT entries, 0 = nearest (hard bands, e.g. a Fractint `.map`).
    /// Reuses what was `_pad_vig`; keep it in step with `ColorU` in the WGSL.
    pub(crate) lut_smooth: u32,
    pub(crate) interior_col: [f32; 4],
    pub(crate) out_res: [f32; 2], // output rect size in px; with `reproject`, aspect-fits a frozen frame
    /// Palette-range mapping: 0 = linear, 1 = log (see `ColorU` in the WGSL). These reuse what
    /// was `_pad_out`, so the uniform's size and alignment are unchanged — keep them last and
    /// keep the two structs in the same order.
    pub(crate) norm_mode: u32,
    pub(crate) norm_lo: f32,
    /// Analytic palette anti-aliasing, box-filtering the palette over each pixel's footprint
    /// (`palette_box` in the shader) so a steep escape field stops aliasing into speckle:
    /// [`PaletteAa::gpu_word`], 0 = point sample, 1 = the footprint from the next pixels'
    /// coordinates, 2 = from the distance estimate where the Smooth count has one (coloring plan C8).
    pub(crate) aa_palette: u32,
    /// A dissolve from another palette map ([`PaletteFade`]): its weight (0 = none) and that map,
    /// in the three words that padded `aa_palette` and one more 16-byte row. `ColorU` mirrors them.
    pub(crate) fade_weight: f32,
    pub(crate) fade_mode: u32,
    pub(crate) fade_lo: f32,
    pub(crate) fade_cycle: f32,
    pub(crate) fade_offset: f32,
    /// Output pixels across the rect the color pass fills, or 0 for the iteration texture's own
    /// base (`width / ss`). The shader divides the texture's width by it to read the stored
    /// per-texel distance estimate per output pixel (`de_px_shift` in `fs_color`). In what was the
    /// first `_pad_fade` word; `ColorU.display_w` mirrors it.
    pub(crate) display_w: f32,
    /// How an interior pixel is shaded ([`InteriorShade`], coloring plan B5): an
    /// `InteriorShading` GPU id, in what was the second `_pad_fade` word. Then one more row: the
    /// interior palette's length in the LUT buffer's second slot (0: the outside palette) and its
    /// fetch mode, and the interior's own rate and offset. `ColorU` mirrors them.
    pub(crate) interior_mode: u32,
    pub(crate) lut2_len: u32,
    pub(crate) lut2_smooth: u32,
    pub(crate) interior_cycle: f32,
    pub(crate) interior_offset: f32,
    /// ln of the formula's escape degree for the distance-sized footprint ([`aa_ln_p`]), 0 where the
    /// formula has no distance estimate. A new 16-byte row with two pad words; `ColorU` mirrors it.
    pub(crate) aa_ln_p: f32,
    /// The palette footprint's share for this frame's samples ([`aa_scale`]): 1 for a plain frame,
    /// 1/√(k+1) for progressive supersampling's sample k.
    pub(crate) aa_scale: f32,
    /// Read every `tap_stride`-th texel of a pixel's supersampled block, each standing for that
    /// many (0 or 1 = every texel, as the view does). The palette browser's thumbnails
    /// ([`atlas_tap_stride`]): at 8x a thumbnail texel averaged 64 samples, ~2e9 colorings for one
    /// pane's atlas, a second of GPU time when the dual view came back on over a pane last drawn
    /// at 8x (2026-11-15). In what was the first `_pad_aa` word; `ColorU.tap_stride` mirrors it.
    pub(crate) tap_stride: u32,
    /// The band texture's center ([`fractadyne_core::coloring::BandTexture::center`], coloring plan
    /// E1), in what was the second `_pad_aa` word; its lane and strength are in the edge row's two.
    pub(crate) band_tex_center: f32,
    /// A coloring hook's parameters `p1`..`p4` ([`color_hook`], coloring plan B10), a new 16-byte
    /// row; 0 without a hook, whose module is the only one that reads them. `ColorU.hook_p`.
    pub(crate) hook_p: [f32; 4],
    /// How the palette continues past its end, `fractadyne_core::coloring::Wrap::gpu_id`, and the
    /// flat bands a palette cycle is cut into (0: none), coloring plan C2. `ColorU.wrap`, `.steps`.
    pub(crate) wrap: u32,
    pub(crate) steps: f32,
    /// Edge shading ([`EdgeShade`], coloring plan C3): the mode and the curve in what were this
    /// row's two pad words, then a row of the width and the strength, and a row of the color.
    /// `ColorU.edge_*` mirror them.
    pub(crate) edge_mode: u32,
    pub(crate) edge_curve: u32,
    pub(crate) edge_px: f32,
    pub(crate) edge_strength: f32,
    /// The band texture (coloring plan E1, [`band_texture_words`]): which statistic shifts the
    /// Smooth method's palette position (`BandTexture::gpu_id`, 0 none) and by how much per unit of
    /// it, in palette cycles; in what were this row's two pad words. `ColorU.band_tex*` mirror them.
    pub(crate) band_tex: u32,
    pub(crate) band_tex_amount: f32,
    pub(crate) edge_col: [f32; 4],
    /// Equipotential lines ([`GridLines`], coloring plan C10): a row of on, the spacing, the width
    /// and the strength, then a row of the color. `ColorU.grid_*` mirror them.
    pub(crate) grid_on: u32,
    pub(crate) grid_spacing: f32,
    pub(crate) grid_width: f32,
    pub(crate) grid_strength: f32,
    pub(crate) grid_col: [f32; 4],
    /// The relief light's surface and highlight ([`ReliefLight`], coloring plan C5): a row of the
    /// slope from the distance (45 degrees this many output pixels from the set; 0 = 45 degrees
    /// everywhere, the classic relief), the highlight's strength (0 = none) and shininess and an
    /// export tile's apron, then a row of the highlight's color. `ColorU.relief_*` mirror them.
    pub(crate) relief_steep_px: f32,
    pub(crate) relief_highlight: f32,
    pub(crate) relief_shininess: f32,
    /// An export tile's apron, its sides' widths in output pixels, a byte each (left, top, right,
    /// bottom; [`crate::export`]'s `tile_apron_sides`): 0 but for a lit export's tiles, whose
    /// color pass then draws the texture's inner pixels and reads the apron's as neighbors.
    pub(crate) tile_apron: u32,
    pub(crate) relief_hl_col: [f32; 4],
    /// Histogram equalization ([`Equalize`], coloring plan C6): a row of the frame's share and
    /// sweeps and the dissolve's, then each one's remap knots, 64 rows of four ([`EQ_ROWS`]).
    /// `ColorU.eq`, `.eq_knots`, `.fade_eq_knots` mirror them.
    pub(crate) eq: [f32; 4],
    pub(crate) eq_knots: [[f32; 4]; EQ_ROWS],
    pub(crate) fade_eq_knots: [[f32; 4]; EQ_ROWS],
    /// The band texture only near the set (coloring plan E2, [`BandTexturing::near_px`]): its
    /// distance in output pixels, 0 everywhere; a new 16-byte row. `ColorU.band_tex_near` mirrors it.
    pub(crate) band_tex_near: f32,
    /// The statistic layer (coloring plan E3, [`stat_layer_words`]): its lane (`BandTexture::gpu_id`,
    /// 0 none), blend mode (`BlendMode::gpu_id`) and contrast in what were this row's pad words, then
    /// a new 16-byte row of its opacity and the statistic's center. `ColorU.layer_*` mirror them.
    pub(crate) layer_stat: u32,
    pub(crate) layer_blend: u32,
    pub(crate) layer_contrast: f32,
    pub(crate) layer_opacity: f32,
    pub(crate) layer_center: f32,
    /// A held frame's turn against the view (`MandelbrotParams::uv_turn`), in what were this row's
    /// pad words. `ColorU.uv_turn_c/s` mirror them.
    pub(crate) uv_turn: [f32; 2],
    /// The statistic bump (coloring plan E4, [`stat_bump_words`]): its lane (`BandTexture::gpu_id`, 0
    /// none), its height and the statistic's center; a new 16-byte row. `ColorU.bump_*` mirror them.
    pub(crate) bump_stat: u32,
    pub(crate) bump_height: f32,
    pub(crate) bump_center: f32,
    /// How much the period's shading darkens its colors inside (coloring plan D3), 0 (flat) to 1:
    /// [`InteriorShade::period_strength`]. In what was the bump row's pad word; `ColorU` mirrors it.
    pub(crate) period_strength: f32,
    /// The gloss (coloring plan E5, [`stat_gloss_words`]): its lane (`BandTexture::gpu_id`, 0 none),
    /// its amount and the statistic's center; a new 16-byte row. `ColorU.gloss_*` mirror them.
    pub(crate) gloss_stat: u32,
    pub(crate) gloss_amount: f32,
    pub(crate) gloss_center: f32,
    /// The count base of the texture this pass colors (coloring plan D2, [`CountBase`]), as an
    /// f32 (a multiple of 2^16, exact): a coloring hook's `count` adds it back. The row's last word.
    pub(crate) count_base: f32,
    /// The angle colorings (coloring plan D1, [`AngleColoring`]): Angle phase in palette cycles a
    /// turn and how much Binary decomposition darkens its half, then what the angle's slope and the
    /// rays need of the formula ([`angle_form_words`]); a new 16-byte row. `ColorU` mirrors them.
    pub(crate) angle_phase: f32,
    pub(crate) binary_strength: f32,
    pub(crate) angle_nu_floor: f32,
    pub(crate) ray_base: f32,
    /// The period's shading by the trap (coloring plan D3): its lightness rises from 0 at
    /// `period_trap_lo` (v = −log2 of the trap's distance) by `period_trap_k` a unit of v, to 1
    /// ([`InteriorShade::period_trap`]). A new 16-byte row; `ColorU` mirrors it.
    pub(crate) period_trap_lo: f32,
    pub(crate) period_trap_k: f32,
    /// The gray's contrast for the bump and the gloss ([`stat_bump_words`], [`stat_gloss_words`]):
    /// the default's, or their statistic's fit's. In what were this row's pad words; `ColorU`
    /// mirrors them.
    pub(crate) bump_contrast: f32,
    pub(crate) gloss_contrast: f32,
    /// The orbit's shape's kind ([`fractadyne_core::coloring::ShapeKind::gpu_id`]), for a coloring
    /// hook's `l.shape`, which hands it the kind's own mean (the hook interface's `shape_mean`
    /// undoes [`shape_value`]). A new 16-byte row; `ColorU` mirrors it.
    pub(crate) shape_kind: u32,
    /// 1 where a custom formula's settled orbits wrote their lanes ([`settled_lanes`],
    /// design/custom-formulas.md §12): the inside's Basin and Distance read the basin's key, the
    /// count and the distance there. In the row's first pad word; `ColorU.settles` mirrors it.
    pub(crate) settles: u32,
    pub(crate) _pad_shape: [u32; 2],
}

/// [`ColorUniforms::tap_stride`] for a palette-browser thumbnail colored from a texture built at
/// `ss`: at most 2×2 samples a pixel, and every sample at `ss` ≤ 2 (the same bytes as before).
pub fn atlas_tap_stride(ss: u32) -> u32 {
    ss.max(1).div_ceil(2)
}

/// How many texels of a view's texture one texel of its thumbnail averages, for a view supersampled
/// `ss` times and drawn with a box of `aa_filter` texels: `fs_color`'s loop, at the thumbnails' stride
/// ([`atlas_tap_stride`]). The palette anti-aliasing and the relief read a few more.
pub fn atlas_taps(ss: u32, aa_filter: u32) -> u32 {
    let (ss, stride) = (ss.max(1), atlas_tap_stride(ss));
    let taps = ss.max(aa_filter.max(1));
    // A box that overhangs by half a texel each side takes one more (`half_ends`).
    let row = (taps + ((taps - ss) & 1)).saturating_sub(stride / 2).div_ceil(stride);
    row * row
}

/// How the color pass band-limits the palette over each pixel's footprint (coloring plan C8): the
/// box filter `palette_box` is the same; what differs is how wide a pixel's footprint is taken to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaletteAa {
    /// Point-sample the palette: the classic look.
    #[default]
    Off,
    /// The footprint from the palette coordinates of the next pixel right and below.
    Neighbors,
    /// The footprint the distance estimate gives the Smooth count, |dt/dμ| / (d·ln p) with d in
    /// output pixels; the neighbors' where a texel has no distance or the method is not Smooth.
    Distance,
}

impl PaletteAa {
    /// The word `ColorU.aa_palette` carries.
    pub fn gpu_word(self) -> u32 {
        match self {
            PaletteAa::Off => 0,
            PaletteAa::Neighbors => 1,
            PaletteAa::Distance => 2,
        }
    }
}

/// `ColorU.aa_ln_p` for `formula`: the log of its escape degree (the smooth count's log base, the
/// shader's `power_f`) where it has a distance estimate, else 0, which keeps the neighbors' footprint.
pub(crate) fn aa_ln_p(formula: u32) -> f32 {
    if fractadyne_core::formula::caps(formula).distance_estimate {
        (fractadyne_core::formula::power(formula) as f32).ln()
    } else {
        0.0
    }
}

/// `ColorU.aa_scale` for progressive supersampling's sample `sample` (0 = a plain frame): 1/√(k+1).
/// The samples are a Halton sequence over the pixel, so after k+1 of them each one stands for about
/// 1/(k+1) of its area, a cell 1/√(k+1) of the pixel across, and its palette footprint is that
/// cell's. A whole pixel's on every sample filtered the converged average twice, once by the
/// footprint and once by the jitter, blurrier than the pixel's true mean (coloring plan C8).
pub(crate) fn aa_scale(sample: u32) -> f32 {
    1.0 / (sample as f32 + 1.0).sqrt()
}

/// A dissolve between two palette maps: a frame drawn under its own map (`cycle`, `offset`,
/// `norm_mode`, `norm_lo`) is blended with the same frame under the map it replaces, that map's
/// color taking `weight` (0 = no dissolve). The app runs one when the KIND of map changes — the
/// palette normalization switching on or off, or between its linear and log forms — where no
/// window can glide from one map to the other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaletteFade {
    pub weight: f32,
    pub cycle: f32,
    pub offset: f32,
    pub mode: u32,
    pub lo: f32,
    /// That map's equalization (coloring plan C6), if it had one.
    pub equalize: Option<Equalize>,
}

/// Histogram equalization of a fitted palette map (coloring plan C6, Equalize colors): the color
/// pass mixes the map's coordinate before its offset, x = `sweeps`·u (u from 0 at the window's floor
/// to 1 at its top), with `sweeps`·R(u), R the remap ([`fractadyne_core::coloring::eq_knots`]):
/// (1 − `share`)·x + `share`·`sweeps`·R(u). A map with one measures from its floor `lo` in every mode,
/// a linear one too (`v − lo`, its offset the user's alone), so the shader can find u.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Equalize {
    /// The remap's share, 0 to 1 (0: the fitted map itself).
    pub share: f32,
    /// Palette sweeps across the window: the map's rate times its curve's span.
    pub sweeps: f32,
    /// R at u = j / `EQ_KNOTS`; the last is 1.
    pub knots: [f32; fractadyne_core::coloring::EQ_KNOTS + 1],
}

/// Rows of four the color uniform holds a remap's knots 0..`EQ_KNOTS` in (`ColorU.eq_knots`); the
/// last knot is 1 by construction and is not stored (the shader's `eq_knot`).
pub(crate) const EQ_ROWS: usize = fractadyne_core::coloring::EQ_KNOTS / 4;

/// The color uniform's words for the frame's equalization and the dissolve's (C6):
/// `[share, sweeps, fade share, fade sweeps]` and each one's knots.
pub(crate) struct EqWords {
    pub(crate) row: [f32; 4],
    pub(crate) knots: [[f32; 4]; EQ_ROWS],
    pub(crate) fade_knots: [[f32; 4]; EQ_ROWS],
}

pub(crate) fn eq_words(cur: Option<&Equalize>, fade: Option<&Equalize>) -> EqWords {
    let rows = |e: Option<&Equalize>| {
        let mut r = [[0.0f32; 4]; EQ_ROWS];
        if let Some(e) = e {
            for (j, k) in e.knots.iter().take(EQ_ROWS * 4).enumerate() {
                r[j / 4][j % 4] = *k;
            }
        }
        r
    };
    fn live(e: Option<&Equalize>) -> Option<&Equalize> {
        e.filter(|e| e.share > 0.0 && e.sweeps > 0.0)
    }
    let (cur, fade) = (live(cur), live(fade));
    EqWords {
        row: [
            cur.map_or(0.0, |e| e.share),
            cur.map_or(0.0, |e| e.sweeps),
            fade.map_or(0.0, |e| e.share),
            fade.map_or(0.0, |e| e.sweeps),
        ],
        knots: rows(cur),
        fade_knots: rows(fade),
    }
}

/// Edge shading (coloring plan C3): an escaped texel near the set takes a color by its distance from
/// the set, `fractadyne_core::coloring::edge_weight` of it, before a pixel's texels are averaged
/// (the color pass's `edge_shaded`). `Default` is off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeShade {
    /// [`EDGE_OFF`], [`EDGE_COLOR`] or [`EDGE_INSIDE`].
    pub mode: u32,
    /// The fade's curve, `fractadyne_core::coloring::EdgeCurve::gpu_id`.
    pub curve: u32,
    /// Output pixels from the set where the shading ends.
    pub width: f32,
    /// The edge color's share at the set, 0 to 1.
    pub strength: f32,
    /// Display-space RGB, for [`EDGE_COLOR`].
    pub color: [f32; 3],
}

/// [`EdgeShade::mode`]: no edge shading.
pub const EDGE_OFF: u32 = 0;
/// [`EdgeShade::mode`]: toward [`EdgeShade::color`].
pub const EDGE_COLOR: u32 = 1;
/// [`EdgeShade::mode`]: toward the inside's color (`interior_col`): the set's edge anti-aliased by
/// its distance.
pub const EDGE_INSIDE: u32 = 2;

impl EdgeShade {
    /// Whether it shades anything (it reads the distance estimate then).
    pub fn on(&self) -> bool {
        self.mode != EDGE_OFF && self.strength > 0.0
    }
}

/// Equipotential lines (coloring plan C10): lines along the levels of the smooth count, `width`
/// output pixels wide and about `spacing` apart at every depth, an escaped texel mixed toward `color`
/// by `fractadyne_core::coloring::grid_weight` before a pixel's texels are averaged (the color
/// pass's `grid_shaded`). `Default` is off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridLines {
    /// The equipotential lines.
    pub on: bool,
    /// The rays (coloring plan D1): lines of constant external angle, drawn with the same settings,
    /// with the equipotential lines (a mesh) or alone. They read the final angle, which the frame
    /// must carry (`orbit_stats`).
    pub rays: bool,
    /// Output pixels between neighboring lines, at least: the next level's lines fade in as the
    /// spacing widens toward twice this.
    pub spacing: f32,
    /// The lines' width in output pixels.
    pub width: f32,
    /// The line color's share on a line, 0 to 1.
    pub strength: f32,
    /// Display-space RGB.
    pub color: [f32; 3],
}

impl GridLines {
    /// Whether it draws anything (it reads the distance estimate then).
    pub fn draws(&self) -> bool {
        (self.on || self.rays) && self.strength > 0.0 && self.width > 0.0
    }

    /// `ColorUniforms.grid_on`: bit 0 the equipotential lines, bit 1 the rays.
    pub(crate) fn gpu_on(&self) -> u32 {
        if self.draws() {
            self.on as u32 | (self.rays as u32) << 1
        } else {
            0
        }
    }

    /// `ColorUniforms.grid_col`.
    pub(crate) fn gpu_color(&self) -> [f32; 4] {
        [self.color[0], self.color[1], self.color[2], 1.0]
    }
}

/// The relief light's surface and highlight (coloring plan C5), beside `light`, `light_angle` and
/// `light_height`. The surface's slope comes from the distance: 45 degrees `steep_px` output pixels
/// from the set, steeper nearer and flat far away (`fractadyne_core::coloring::relief_slope`), so the
/// shading gathers at the set's edges and looks the same at every depth; 0 keeps 45 degrees
/// everywhere, the classic relief. On that surface, a Blinn-Phong highlight of `highlight` strength,
/// `shininess` and display-space `color` (`relief_highlight`), drawn only with the slope from the
/// distance: a surface of one slope has nowhere for it to sit. `Default` is the classic relief.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReliefLight {
    pub steep_px: f32,
    pub highlight: f32,
    pub shininess: f32,
    pub color: [f32; 3],
}

impl ReliefLight {
    /// Whether the relief reads the distance estimate (its slope comes from it).
    pub fn reads_distance(&self) -> bool {
        self.steep_px > 0.0
    }

    /// `ColorUniforms.relief_steep_px`.
    pub(crate) fn gpu_steep_px(&self) -> f32 {
        self.steep_px.max(0.0)
    }

    /// `ColorUniforms.relief_highlight`: none without the slope from the distance.
    pub(crate) fn gpu_highlight(&self) -> f32 {
        if self.reads_distance() {
            self.highlight.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// `ColorUniforms.relief_hl_col`.
    pub(crate) fn gpu_color(&self) -> [f32; 4] {
        [self.color[0], self.color[1], self.color[2], 1.0]
    }
}

/// Uniform for the progressive-SSAA accumulate pass (`fs_accum`): the running-mean step
/// `1/(sample_index+1)`. Padded to 16 bytes for the uniform address space / `bytemuck::Pod`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct AccumU {
    pub(crate) inv_weight: f32,
    pub(crate) _pad: [f32; 3],
}

/// Spotlight vignette parameters (dim outside a soft circle), shared by the live and export paths.
#[derive(Clone, Copy, Default)]
pub struct Vignette {
    pub on: u32,
    pub dim: f32,
    pub soft: f32,
    pub center: [f32; 2],
    pub radius: f32,
}

/// When the iteration pass must re-run.
///
/// NOTE for anyone adding a field: the app's tiled settle (see `MandelbrotParams::tile`) re-renders
/// SCISSORED tiles under an app-side key that must change whenever this key changes — a key change
/// the app misses re-renders only the current tile rect and splices new-output data into an
/// old-output frame. If the new field changes the iterate's OUTPUT, mirror it in the app's
/// `settings_hash` (fractadyne-app/src/render.rs, build_params).
#[derive(Clone, Copy, PartialEq)]
struct IterKey {
    ref_offset: RefOffset,
    center: [f32; 4],
    julia_c: [f32; 4],
    span_mantissa: fractadyne_core::SpanMantissa,
    max_iter: u32,
    size: [u32; 2],
    orbit_id: u64,
    mode: u32,
    formula: u32,
    /// The custom formula's picture key, its parameters' values included (0 for a built-in): every
    /// custom formula is `formula` 1000.
    custom: u64,
    julia: u32,
    delta_exp: i32,
    /// What the iteration accumulates (`iter_stats`), not the method on screen: two methods with
    /// the same statistics (Smooth and Distance, none) recolor without re-iterating. The stripe
    /// and trap parameters below count only while their statistic is accumulated (0 otherwise).
    orbit_stats: u32,
    stripe_freq: f32,
    /// Stripe's tail window (`aux_on_word` bits 1 and up): it changes what the iteration
    /// accumulates, so a toggled tail must re-iterate. ⛔Missing until 2026-11-08: turning on
    /// "Tail only" over a settled view left the frame exactly as it was (`--uitest`
    /// stripe-tail-redraws).
    stripe_tail: bool,
    stripe_tail_len: u32,
    /// The orbit's shape's kind (coloring plan F3, `ShapeKind::gpu_id`) while it is accumulated, 0
    /// otherwise: a kind is another sum, so a switch re-iterates. The tail above is its too then.
    shape_kind: u32,
    trap_type: u32,
    /// The trap's placement (F4, `TrapPlace::bits`): moving the trap re-iterates, while the trap
    /// is accumulated (zeros otherwise), its standing-wave settings as its shape reads them.
    trap_place: [u32; 11],
    /// The inside's own trap, while the trap is accumulated.
    trap_in: Option<(u32, [u32; 11])>,
    /// The trap outline's key (F4 part 4), while the trap is accumulated: a new drawing re-iterates.
    outline: u64,
    /// The trap's tail (F4 part 5), while the trap is accumulated.
    trap_tail: u32,
    sa_skip: u32,
    bla_on: u32,
    /// Sub-pixel jitter (progressive SSAA): a changed jitter is a new sample and must re-iterate,
    /// so it participates in the key even though it only shifts `px_offset`.
    jitter: [f32; 2],
    /// The view's rotation's bits: a turn alone re-iterates.
    rotation: u64,
    /// The basins' rows (D4), as bits: another cycle or none re-iterates.
    basin: [[u32; 4]; 2],
    /// The period's walk after a repeat (D3): on or off re-iterates (an inside pixel's aux lanes
    /// carry the period or not).
    walk: bool,
    /// A Life frame's display key (`LifeRenderer::update`): the cells, the mapping, the texture.
    /// 0 for every escape-time frame.
    life: u64,
    /// An L-system frame's display key (`LSystemRenderer::update`). 0 for every other frame.
    lsystem: u64,
    /// The masses' key ([`fractadyne_core::masses::Masses::key`]): 0 without masses that move an
    /// orbit; any setting changed re-iterates.
    masses: u64,
}

#[cfg(test)]
#[path = "../tests/unit/iter_key_tests.rs"]
mod iter_key_tests;
#[cfg(test)]
#[path = "../tests/unit/de_gate_tests.rs"]
mod de_gate_tests;
#[cfg(test)]
#[path = "../tests/unit/wgsl_portability_tests.rs"]
mod wgsl_portability_tests;
#[cfg(test)]
#[path = "../tests/unit/masses_rows_tests.rs"]
mod masses_rows_tests;
#[cfg(test)]
#[path = "../tests/unit/band_pos_tests.rs"]
mod band_pos_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring_ids_tests.rs"]
mod coloring_ids_tests;
#[cfg(test)]
#[path = "../tests/unit/palette_aa_tests.rs"]
mod palette_aa_tests;

/// GPU-timestamp capture around the LIVE `iterate_pass`, so the app can size deep frames against what
/// the iterate ACTUALLY costs on this GPU at this view.
///
/// Every cheaper proxy was tried and is wrong. A wall-clock frame interval is dominated by repaint
/// scheduling (~420 ms here regardless of frame size). CPU time around the offscreen `render_iter` is
/// ~440 ms of fixed per-call overhead. And the offscreen `render_export` pass — even timestamped — runs
/// ~25× slower per step than the live pass, so it under-reads the rate and shrinks the view to a
/// postage stamp. Only the live pass measures the live pass.
///
/// The result lands two frames late (record → submit → map), which is fine: the budget it feeds is a
/// slow-moving control, and until it arrives the frame uses the tiny bootstrap budget.
struct IterTiming {
    qs: wgpu::QuerySet,
    /// `resolve_query_set` target (QUERY_RESOLVE | COPY_SRC), then copied into `read`.
    resolve: wgpu::Buffer,
    /// MAP_READ staging copy: two u64 ticks.
    read: wgpu::Buffer,
    /// Nominal step count of the pass currently being timed, captured when the timestamps were
    /// recorded and published back together with the milliseconds. The app cannot pair these
    /// itself: the readback lands 2-3 frames later, and during a tiled settle a fresh dispatch
    /// goes out every frame, so a single app-side "last steps" slot is always describing a LATER
    /// tile than the one the timing measured. Every reading was then priced against the wrong
    /// (usually smaller, clamped-edge) tile and discarded as undersized, which froze the budget.
    steps: u64,
    /// [`MandelbrotParams::pass_frame`] of the frame that recorded the timed pass, published with
    /// the reading so the app can hold it against that frame's CPU-side completion window.
    frame: u64,
    /// The app's clock (µs) when the timer was armed — after one poll, before the frame's submit —
    /// published with the reading: the start of the app's CPU-side window for this pass (0 = none).
    armed_us: u64,
    /// The timed pass's [`Provenance`], published with the reading.
    prov: Provenance,
    state: TimingState,
    /// `map_async` outcome for the in-flight readback, written by the callback thread:
    /// [`MAP_PENDING`] / [`MAP_OK`] / [`MAP_ERR`]. Distinguishing error from pending is what lets a
    /// failed map RESET the machine to `Idle` instead of stranding it in `Mapping` forever (the old
    /// `AtomicBool` recorded only success, so an error looked identical to "not ready yet").
    status: Arc<std::sync::atomic::AtomicU8>,
    /// Consecutive map failures — only to rate-limit the diagnostic; the machine recovers regardless.
    fails: u32,
}

/// The iterate timers each view keeps ([`MandelbrotParams::timer_slots`] of them may be armed): a
/// reading lands two frames after its pass, so three cover a pass every frame.
pub const TIMER_RING: usize = 3;

/// `IterTiming`/`CounterRead` `map_async` status codes (see [`IterTiming::status`]).
const MAP_PENDING: u8 = 0;
const MAP_OK: u8 = 1;
const MAP_ERR: u8 = 2;

#[derive(Clone, Copy, PartialEq)]
enum TimingState {
    /// Nothing in flight — the next iterate may bracket itself with timestamps.
    Idle,
    /// Timestamps written + resolved into `read`; the encoder has not been submitted yet.
    Recorded,
    /// `map_async` issued; waiting for the callback.
    Mapping,
    /// Mapped and read to publish: a slot of the iterate timer's ring ([`MandelbrotParams::timer_slots`])
    /// waits here when another finished first, since the app drains one reading a frame.
    Ready,
}

impl IterTiming {
    fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buf = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Self {
            qs: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("fractadyne.iterate_ts"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buf(
                "fractadyne.iterate_ts.resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buf(
                "fractadyne.iterate_ts.read",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            steps: 0,
            frame: 0,
            armed_us: 0,
            prov: Provenance::default(),
            state: TimingState::Idle,
            status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
            fails: 0,
        })
    }

    /// Advance the readback state machine and publish a finished reading (ms, f64 bits, into `out`,
    /// its count, frame, arming stamp and provenance first). Called once per `prepare`, before the
    /// pass is (re)recorded: [`Self::advance`] then [`Self::publish`].
    #[allow(clippy::too_many_arguments)]
    fn pump(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_steps: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_frame: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_armed: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_prov: Option<&ProvenanceSink>,
    ) {
        if self.state == TimingState::Mapping {
            let _ = device.poll(wgpu::Maintain::Poll);
        }
        self.advance();
        self.publish(queue, out, out_steps, out_frame, out_armed, out_prov);
    }

    /// Move the readback on: a recorded pass's copy is in the queue now, so its `map_async` is issued;
    /// a finished map is `Ready` to publish; a failed one recovers to `Idle`. (Polling the device is
    /// the caller's, once for every timer it advances.)
    fn advance(&mut self) {
        use std::sync::atomic::Ordering::SeqCst;
        match self.state {
            // The encoder that wrote these timestamps was submitted after last frame's `prepare`
            // returned, so the copy is queued now and `map_async` can be issued against it.
            TimingState::Recorded => {
                self.status.store(MAP_PENDING, SeqCst);
                let status = self.status.clone();
                self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                });
                self.state = TimingState::Mapping;
            }
            TimingState::Mapping => match self.status.load(SeqCst) {
                MAP_OK => {
                    self.fails = 0;
                    self.state = TimingState::Ready;
                }
                // Map failed: the buffer is NOT mapped, so do not read or unmap it — just
                // recover to Idle and let the next frame re-arm. Without this the machine used
                // to sit in Mapping forever, silently killing adaptive iterate timing.
                MAP_ERR => {
                    self.fails += 1;
                    if self.fails == 1 || self.fails.is_multiple_of(600) {
                        eprintln!(
                            "[fd-gpu] iterate-timing readback map failed ({} in a row) — skipping this reading",
                            self.fails
                        );
                    }
                    self.state = TimingState::Idle;
                }
                _ => {} // still pending — keep polling next frame
            },
            TimingState::Idle | TimingState::Ready => {}
        }
    }

    /// Publish a `Ready` reading into the sinks and free the slot.
    fn publish(
        &mut self,
        queue: &wgpu::Queue,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_steps: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_frame: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_armed: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_prov: Option<&ProvenanceSink>,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        if self.state != TimingState::Ready {
            return;
        }
        {
            let data = self.read.slice(..).get_mapped_range();
            let ticks: [u64; 2] = bytemuck::pod_read_unaligned(&data[..16]);
            let ns = ticks[1].saturating_sub(ticks[0]) as f64 * queue.get_timestamp_period() as f64;
            // Steps FIRST: the app treats a non-zero `iterate_ms` as "a reading is
            // ready" and reads the paired count in the same breath, so publishing the
            // time first would expose one frame's timing against the previous count.
            if let Some(o) = out_prov {
                if let Ok(mut g) = o.lock() {
                    *g = self.prov;
                }
            }
            if let Some(o) = out_steps {
                o.store(self.steps, SeqCst);
            }
            if let Some(o) = out_frame {
                o.store(self.frame, SeqCst);
            }
            if let Some(o) = out_armed {
                o.store(self.armed_us, SeqCst);
            }
            if let Some(o) = out {
                o.store((ns / 1.0e6).to_bits(), SeqCst);
            }
        }
        self.read.unmap();
        self.state = TimingState::Idle;
    }
}

/// The timing witness's arming stamp: poll once, so a completion callback for work that has
/// already finished runs (and stamps its time) before this moment, then read the app's clock.
/// Called only on the frames the pricer's timer arms (about one in three); 0 without a clock.
fn witness_stamp(device: &wgpu::Device, now_us: Option<fn() -> u64>) -> u64 {
    now_us.map_or(0, |now| {
        let _ = device.poll(wgpu::Maintain::Poll);
        now()
    })
}

/// One live pass timed by the diagnostic PASS CLOCK (see [`PassClock`]).
///
/// Times are absolute GPU nanoseconds (timestamp ticks × the queue's period) on this queue's
/// clock, so consecutive readings can be laid end to end: a pass whose `t0` falls before the
/// previous pass's `t1` began before that one finished.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassClockReading {
    /// [`MandelbrotParams::pass_frame`] of the frame that recorded the pass.
    pub frame: u64,
    /// The iteration range of a chunked pass (`None` = a whole-frame or tile iterate).
    pub chunk: Option<[u32; 2]>,
    /// A scissored settle tile rather than the whole frame.
    pub tiled: bool,
    /// The pass's nominal step count ([`MandelbrotParams::nominal_steps`]).
    pub steps: u64,
    /// The pricer's own timer was armed on this pass, so the app's budget saw THIS reading.
    pub priced: bool,
    /// Iterate pass begin / end, GPU ns.
    pub t0: f64,
    pub t1: f64,
    /// The chunked frame's resolve pass begin / end, GPU ns (both 0 on an unchunked frame).
    pub r0: f64,
    pub r1: f64,
    /// CALIBRATION: an EMPTY render pass (no draw) recorded immediately before the iterate pass,
    /// and another immediately after the last pass (the resolve, or the iterate when unchunked).
    /// Each does no work, so on a faithful clock its interval is ~0 and it abuts its neighbor;
    /// milliseconds here are time the clock charges to a pass that did not spend it.
    pub m0: f64,
    pub m1: f64,
    pub p0: f64,
    pub p1: f64,
    /// Passes the clock had to leave untimed so far (ring full), cumulative.
    pub missed: u64,
}

/// Where the pass clock publishes finished readings; the app drains it (see
/// [`MandelbrotParams::pass_clock`]).
pub type PassClockSink = Arc<std::sync::Mutex<Vec<PassClockReading>>>;

/// Passes the clock can have in flight per view. A reading lands 2-3 frames after its pass, and
/// a chunked walk records one pass per frame, so eight keeps every pass timed with room to spare;
/// a pass that finds no free slot is simply not timed (counted in [`PassClock::missed`]).
const PASS_CLOCK_RING: usize = 8;

/// Timestamp queries per slot: iterate begin/end (0, 1 — FIRST, so the pricer's 16-byte copy is
/// exactly the iterate), pre-marker (2, 3), post-marker (4, 5), resolve (6, 7; chunked only).
const PASS_CLOCK_Q: u32 = 8;

struct PassClockSlot {
    /// The slot's ticks, in query order (QUERY_RESOLVE | COPY_SRC).
    resolve: wgpu::Buffer,
    /// MAP_READ staging copy of `resolve`.
    read: wgpu::Buffer,
    state: TimingState,
    status: Arc<std::sync::atomic::AtomicU8>,
    /// How many ticks this pass wrote (6 unchunked, 8 with a resolve pass).
    ticks: u32,
    meta: PassClockReading,
}

/// ⭐DIAGNOSTIC INSTRUMENT (`FRACTADYNE_PASS_CLOCK=1`): GPU timestamps on EVERY live iterate pass.
///
/// [`IterTiming`] is one-in-flight by design — the budget wants a clean reading, not a stream —
/// so it brackets roughly one pass in three and says nothing about the others. The 2026-09-27
/// storm check on the RX 6800 XT found a reading of 110-116 ms paired with a chunked walk's EMPTY
/// tail pass (`[4627,4627)`, which iterates nothing), after an untimed storm chunk: which pass
/// the time belonged to is exactly what one-in-flight cannot say. This clock times all of them
/// and lays them end to end.
///
/// It changes no decision. When the pricer's timer is armed on a pass, the pricer's reading is
/// copied from this clock's ticks for that same pass, so the budget sees what it would have seen.
struct PassClock {
    qs: wgpu::QuerySet,
    slots: Vec<PassClockSlot>,
    next: usize,
    /// Passes recorded with every slot still in flight (not timed).
    missed: u64,
    /// 1×1 target for the empty calibration marker passes (a render pass needs an attachment).
    marker: wgpu::TextureView,
}

impl PassClock {
    fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buf = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 8 * PASS_CLOCK_Q as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let marker = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("fractadyne.pass_clock.marker"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let slots = (0..PASS_CLOCK_RING)
            .map(|_| PassClockSlot {
                resolve: buf(
                    "fractadyne.pass_clock.resolve",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                read: buf(
                    "fractadyne.pass_clock.read",
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                ),
                state: TimingState::Idle,
                status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
                ticks: 0,
                meta: PassClockReading::default(),
            })
            .collect();
        Some(Self {
            qs: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("fractadyne.pass_clock"),
                ty: wgpu::QueryType::Timestamp,
                count: PASS_CLOCK_Q * PASS_CLOCK_RING as u32,
            }),
            slots,
            next: 0,
            missed: 0,
            marker,
        })
    }

    /// An empty render pass bracketed by queries `first`, `first + 1` — the calibration marker.
    fn marker_pass(&self, encoder: &mut wgpu::CommandEncoder, first: u32) {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fractadyne.pass_clock.marker"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.marker,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.qs,
                beginning_of_pass_write_index: Some(first),
                end_of_pass_write_index: Some(first + 1),
            }),
            occlusion_query_set: None,
        });
    }

    /// The slot the next pass may use, or `None` (and a miss) when it is still in flight.
    fn take(&mut self) -> Option<usize> {
        let k = self.next;
        if self.slots[k].state == TimingState::Idle {
            self.next = (k + 1) % PASS_CLOCK_RING;
            Some(k)
        } else {
            self.missed += 1;
            None
        }
    }

    /// Advance every slot's readback — the same three-state machine as [`IterTiming::pump`],
    /// once per slot — and publish each finished pass into `out`.
    fn pump(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, out: Option<&PassClockSink>) {
        use std::sync::atomic::Ordering::SeqCst;
        let period = queue.get_timestamp_period() as f64;
        let mut polled = false;
        for s in self.slots.iter_mut() {
            match s.state {
                TimingState::Recorded => {
                    s.status.store(MAP_PENDING, SeqCst);
                    let status = s.status.clone();
                    s.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                        status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                    });
                    s.state = TimingState::Mapping;
                }
                TimingState::Mapping => {
                    if !polled {
                        let _ = device.poll(wgpu::Maintain::Poll);
                        polled = true;
                    }
                    match s.status.load(SeqCst) {
                        MAP_OK => {
                            {
                                let data = s.read.slice(..).get_mapped_range();
                                let t: [u64; PASS_CLOCK_Q as usize] = bytemuck::pod_read_unaligned(
                                    &data[..8 * PASS_CLOCK_Q as usize],
                                );
                                let ns = |i: usize| t[i] as f64 * period;
                                let mut m = s.meta;
                                (m.t0, m.t1) = (ns(0), ns(1));
                                (m.m0, m.m1) = (ns(2), ns(3));
                                (m.p0, m.p1) = (ns(4), ns(5));
                                if s.ticks == 8 {
                                    (m.r0, m.r1) = (ns(6), ns(7));
                                }
                                if let Some(Ok(mut v)) = out.map(|o| o.lock()) {
                                    v.push(m);
                                }
                            }
                            s.read.unmap();
                            s.state = TimingState::Idle;
                        }
                        MAP_ERR => s.state = TimingState::Idle,
                        _ => {}
                    }
                }
                TimingState::Idle | TimingState::Ready => {} // (a ring's state; never this one's)
            }
        }
    }
}

/// Async readback of the LIVE iterate pass's event counters — feeds the app's adaptive
/// iteration budget (the `maxiter` slot says how many pixels exhausted the budget, i.e. how
/// starved the live view is). Mirrors [`IterTiming`]'s three-state machine exactly: armed by
/// `prepare` when a FULL-frame iterate is recorded (the counters buffer is zeroed before the
/// pass and copied into `read` after it), mapped on a later frame, published into the sink the
/// app passes via [`MandelbrotParams::maxiter_count`]. No device features required.
struct CounterRead {
    /// MAP_READ staging copy of the whole counters buffer.
    read: wgpu::Buffer,
    state: TimingState,
    /// `map_async` outcome ([`MAP_PENDING`]/[`MAP_OK`]/[`MAP_ERR`]) — see [`IterTiming::status`].
    status: Arc<std::sync::atomic::AtomicU8>,
    /// Consecutive map failures — rate-limits the diagnostic only.
    fails: u32,
    /// Iterated pixel count (texture px incl. ss) of the armed frame — the fraction denominator,
    /// recorded at copy time so it always matches the copied counters.
    px: u64,
    /// `max_iter` of the armed frame — published with the reading so the app can discard STALE
    /// readings measured at a superseded budget (the readback lands ~2 frames late; adapting on a
    /// pre-raise reading falsely reads "the raise didn't help" and latches the interior plateau).
    max_iter: u32,
    /// The live-normalization view signature of the frame that SUBMITTED this reading.
    ///
    /// ⭐⭐**Attribution by construction.** The escape-range and gradient readings land ~2-3 frames
    /// after the render that produced them, and the app used to compute their signature from the
    /// viewport AT DRAIN TIME — so at any jump the old view's in-flight reading adopted under the
    /// NEW view's signature. The decide-once-and-hold mapping could therefore lock onto a range
    /// measured somewhere else. It healed within one reading, so nothing was visible for long;
    /// carrying the signature removes the race rather than recovering from it.
    ///
    /// Same idea as `px` and `max_iter` above, and recorded in the same breath at copy time so it
    /// cannot disagree with the counters it accompanies.
    norm_sig: u64,
    /// The submitting frame's `MandelbrotParams::norm_complete`, recorded with `norm_sig`.
    norm_complete: bool,
    /// The submitting frame's `MandelbrotParams::norm_base`, recorded with `norm_sig`: what its
    /// fine escape histogram's buckets were measured from.
    norm_base: f32,
    /// The submitting frame's `MandelbrotParams::stat_hist`: what its statistics histograms were
    /// binned over.
    stat_hist: StatHistRange,
    /// The count base its pass stored at (coloring plan D2), recorded with `norm_sig`: the escape
    /// range is handed on as the counts themselves.
    count_base: u32,
    /// The submitting frame's `MandelbrotParams::content_tag` and the end of its chunk range —
    /// stamped at copy time like `norm_sig`, published in the [`ContentReading`].
    content_tag: u64,
    content_cursor: u32,
    /// The armed pass's [`MandelbrotParams::chunk_walk`] when it COUNTED its running pixels, else 0.
    walk: u64,
    /// The armed pass's [`Provenance`], published in the [`ContentReading`].
    prov: Provenance,
}

impl CounterRead {
    fn new(device: &wgpu::Device) -> Self {
        Self {
            read: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fractadyne.counters.read"),
                size: (COUNTER_SLOTS * 4) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            state: TimingState::Idle,
            status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
            fails: 0,
            px: 0,
            max_iter: 0,
            norm_sig: 0,
            norm_complete: true,
            norm_base: 0.0,
            stat_hist: StatHistRange::default(),
            count_base: 0,
            content_tag: 0,
            content_cursor: 0,
            walk: 0,
            prov: Provenance::default(),
        }
    }

    /// Advance the readback; publishes the last completed full-frame iterate's MAXITER FRACTION
    /// into `out` as `(frac_f32_bits << 32) | armed_max_iter` (the budget tag lets the app discard
    /// stale readings) — only from a pass whose range reached the ask — and the frame's escaped
    /// smooth-iteration RANGE into `norm_out` as `(min_bits << 32) | max_bits` (f32 bit patterns;
    /// `min_bits == 0xFFFFFFFF` = no escaped pixels). The app drains both with `swap(u64::MAX)`;
    /// `u64::MAX` = no fresh reading.
    fn pump(
        &mut self,
        device: &wgpu::Device,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        grad_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        hist_out: Option<&GradHistSink>,
        work_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_sig_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_complete_out: Option<&Arc<std::sync::atomic::AtomicBool>>,
        content_out: Option<&ContentSink>,
        step_out: Option<&StepSink>,
        norm_hist_out: Option<&NormHistSink>,
        trap_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        trap_dist_out: Option<&TrapDistSink>,
        inside_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        stat_out: Option<&StatFitSink>,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        match self.state {
            TimingState::Recorded => {
                self.status.store(MAP_PENDING, SeqCst);
                let status = self.status.clone();
                self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                });
                self.state = TimingState::Mapping;
            }
            TimingState::Mapping => {
                let _ = device.poll(wgpu::Maintain::Poll);
                match self.status.load(SeqCst) {
                    MAP_OK => {
                        {
                        let data = self.read.slice(..).get_mapped_range();
                        let slots: [u32; COUNTER_SLOTS] =
                            bytemuck::pod_read_unaligned(&data[..COUNTER_SLOTS * 4]);
                        // ⭐Only a pass that REACHED THE ASK can say how many pixels exhaust it. A
                        // chunked walk's earlier passes count `ST_INTERIOR` pixels, which exist only
                        // at `iter >= max_iter`, so mid-walk they read 0% by construction (see
                        // `fs_resolve`) — and published under the same budget tag as the completing
                        // pass, that 0% became the adaptive probe's baseline before every raise, so
                        // a raise that changed nothing (3.04% → 3.04% at 1x, a view whose capped
                        // pixels are interior) never read as flat: five raises to boost 10.5, carried
                        // into every later frame as 10x the iterations anyone could see.
                        if let Some(o) = out.filter(|_| self.content_cursor >= self.max_iter) {
                            let frac = (slots[CTR_MAXITER] as f64 / self.px.max(1) as f64) as f32;
                            // (frac f32 bits << 32) | armed max_iter — the app checks the budget
                            // tag against the CURRENT budget and discards stale readings.
                            let packed = ((frac.to_bits() as u64) << 32) | self.max_iter as u64;
                            o.store(packed, SeqCst);
                        }
                        // The fine escape histogram first: a drain that sees the range below is
                        // then guaranteed to find the histogram measured with it.
                        if let Some(o) = norm_hist_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(NormHist::from_slots(&slots, self.norm_base));
                            }
                        }
                        if let Some(o) = norm_out {
                            let (lo, hi) = escape_range_of(&slots, self.count_base);
                            o.store(((lo as u64) << 32) | hi as u64, SeqCst);
                        }
                        // The orbit trap's palette window, when the frame counted any (only an
                        // orbit-trap frame does): `(lo_bits << 32) | hi_bits`. Its distribution
                        // first (C6c), as the escape histogram goes before the range: a drain that
                        // sees the window finds the distribution measured with it.
                        let trap_hist = &slots[CTR_TRAP_HIST..CTR_TRAP_HIST + TRAP_HIST_BUCKETS];
                        if let Some((lo, hi)) = trap_out.and_then(|_| trap_window(trap_hist, TRAP_WINDOW_QUANTILES)) {
                            if let Some(o) = trap_dist_out {
                                if let Ok(mut g) = o.lock() {
                                    *g = trap_quantiles(trap_hist);
                                }
                            }
                            if let Some(o) = trap_out {
                                o.store(((lo.to_bits() as u64) << 32) | hi.to_bits() as u64, SeqCst);
                            }
                        }
                        // ...and the inside's own (C4), from the interior pixels' histogram.
                        if let Some((lo, hi)) = inside_out.and_then(|_| {
                            trap_window(&slots[CTR_TRAP_HIST_IN..CTR_TRAP_HIST_IN + TRAP_HIST_BUCKETS], INSIDE_WINDOW_QUANTILES)
                        }) {
                            if let Some(o) = inside_out {
                                o.store(((lo.to_bits() as u64) << 32) | hi.to_bits() as u64, SeqCst);
                            }
                        }
                        // ...and the layer's fit: the statistics' histograms, with the range each
                        // was binned over (a frame that counted none publishes nothing).
                        let lanes = [0, 1].map(|i| {
                            let start = CTR_STAT_HIST + i * STAT_HIST_BUCKETS;
                            self.stat_hist.lanes[i].and_then(|r| stat_reading(&slots[start..start + STAT_HIST_BUCKETS], r))
                        });
                        if let Some(o) = stat_out.filter(|_| lanes.iter().any(Option::is_some)) {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(StatReadings { lanes, range: self.stat_hist });
                            }
                        }
                        // The frame's content, tagged with the render that produced it (the
                        // app matches the tag against what its live texture holds NOW — the
                        // reading lands 2-3 frames after its render, like every other one).
                        if let Some(o) = content_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(ContentReading {
                                    tag: self.content_tag,
                                    cursor: self.content_cursor,
                                    // Counted on a 4x4 grid (see the shader's
                                    // `esc_count_commit`); scaled back to a whole-frame
                                    // estimate so the app's threshold stays in frame terms.
                                    // Saturating, so a full frame of escapes cannot wrap, and
                                    // CLAMPED AT `px`: the grid is an estimator, so a frame
                                    // whose sampled texels escape a little more densely than
                                    // average scales past the frame (measured 100.32% on a
                                    // fully-escaped view), and a reader seeing "escaped >
                                    // pixels" would reasonably conclude the counter is broken.
                                    escaped: slots[CTR_ESC_COUNT]
                                        .saturating_mul(ESC_COUNT_SUBSAMPLE)
                                        .min(self.px.min(u32::MAX as u64) as u32),
                                    px: self.px.min(u32::MAX as u64) as u32,
                                    esc_min_bits: slots[CTR_ESC_MIN],
                                    esc_max_bits: slots[CTR_ESC_MAX],
                                    esc_hist: {
                                        let mut h: EscHist = [0; ESC_HIST_BUCKETS];
                                        h.copy_from_slice(&slots[CTR_ESC_HIST..CTR_ESC_HIST + ESC_HIST_BUCKETS]);
                                        h
                                    },
                                    walk: self.walk,
                                    running: if self.walk != 0 { slots[CTR_CHUNK_RUNNING] } else { 0 },
                                    prov: self.prov,
                                });
                            }
                        }
                        // ⭐The SUBMITTING frame's signature, stored BEFORE the two readings it
                        // describes so a drain that sees a fresh reading is guaranteed to see the
                        // signature that goes with it. Both norm and grad come from this same
                        // armed frame, so one signature covers both.
                        if let Some(o) = norm_sig_out {
                            o.store(self.norm_sig, SeqCst);
                        }
                        // Whether that frame's range covered its whole ask — same ordering rule.
                        if let Some(o) = norm_complete_out {
                            o.store(self.norm_complete, SeqCst);
                        }
                        // Local escape gradient: (Σ×16) << 32 | sample count. `+1` on the count
                        // biases so "published with no samples" is distinguishable from "never
                        // published" — the same idiom as the work counters below.
                        if let Some(o) = grad_out {
                            let packed = ((slots[CTR_GRAD_SUM] as u64) << 32)
                                | (slots[CTR_GRAD_N] as u64 + 1);
                            o.store(packed, SeqCst);
                        }
                        // The step histogram from the same armed frame, so the one signature
                        // stored above covers it too.
                        if let Some(o) = hist_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(grad_hist_from_slots(&slots));
                            }
                        }
                        // ⭐Rebases and BLA skips, published live. All eight slots have always been
                        // read here and only two were forwarded, so the live path could not see its
                        // own BLA effectiveness — the exact blind spot that let a period-626
                        // reference cost ~1 s a frame for a whole release cycle while every
                        // diagnosis argued about frame budgets. `+1` biases so a real zero is
                        // distinguishable from "never published".
                        if let Some(o) = work_out {
                            let packed = (((slots[CTR_REBASE] as u64) + 1) << 32)
                                | ((slots[CTR_BLA_SKIP] as u64) + 1);
                            o.store(packed, SeqCst);
                        }
                        // The step accounting from the same frame: loop trips executed against
                        // iterations advanced, for the app's live-render panel.
                        if let Some(o) = step_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(StepStats::from_slots(&slots));
                            }
                        }
                        }
                        self.read.unmap();
                        self.fails = 0;
                        self.state = TimingState::Idle;
                    }
                    // Map failed: the buffer is NOT mapped — recover to Idle without reading it,
                    // rather than stranding the counter readback (and so the adaptive iteration
                    // budget + live normalization) in Mapping forever.
                    MAP_ERR => {
                        self.fails += 1;
                        if self.fails == 1 || self.fails.is_multiple_of(600) {
                            eprintln!(
                                "[fd-gpu] counter readback map failed ({} in a row) — skipping this reading",
                                self.fails
                            );
                        }
                        self.state = TimingState::Idle;
                    }
                    _ => {} // still pending — keep polling next frame
                }
            }
            TimingState::Idle | TimingState::Ready => {} // (a ring's state; never this one's)
        }
    }
}

/// Per-view GPU resources (one set per on-screen panel, keyed by `view_id`). Each
/// view owns its offscreen iteration texture, uniforms, orbit buffer, and caching
/// state so two panels (e.g. Mandelbrot + Julia) can render without clobbering.
struct ViewResources {
    /// GPU timing for the live iterate pass: a ring of [`TIMER_RING`] timers, of which
    /// [`MandelbrotParams::timer_slots`] may be armed; empty when the device lacks `TIMESTAMP_QUERY`.
    /// The first is THE iterate timer, armed whenever it is idle exactly as when it was the only
    /// one; the others time the passes it is too busy for, into their own sinks (`extra_ms`).
    timing: Vec<IterTiming>,
    /// A second timer for LIVE-REFRESH passes only ([`MandelbrotParams::live_timing`]).
    live_timing: Option<IterTiming>,
    /// The diagnostic pass clock, created on the first frame that asks for it
    /// ([`MandelbrotParams::pass_clock`]); `None` otherwise, or without `TIMESTAMP_QUERY`.
    pass_clock: Option<PassClock>,
    /// The tile rect rendered last (base px), alongside `last_iter_key`: a tiled settle re-renders
    /// when the RECT advances even though the key (view/orbit/size) is unchanged.
    last_tile: Option<[u32; 4]>,
    iter_uniform: wgpu::Buffer,
    color_uniform: wgpu::Buffer,
    iter_bg: wgpu::BindGroup,
    orbit_buf: wgpu::Buffer,
    /// Event-counter atomics (D3.3) — bound at iterate binding 2. The live path zeroes it
    /// before each FULL-frame iterate and reads the MAXITER slot back asynchronously
    /// (`counter_read`) to feed the app's adaptive iteration budget; export paths have their own.
    counters_buf: wgpu::Buffer,
    /// Async counters readback state (see [`CounterRead`]).
    counter_read: CounterRead,
    orbit_cap: u32,
    /// The baked palette LUT (color binding 3). Fixed capacity, rewritten each frame like the
    /// color uniform beside it — 16 KB a frame is nothing next to the iterate pass, and a
    /// dirty-flag would have to track the random-palette animator, the editor and every preset
    /// swap to save it.
    lut_buf: wgpu::Buffer,
    color_bg: wgpu::BindGroup,
    tex_view: wgpu::TextureView,
    aux_view: wgpu::TextureView,
    size: [u32; 2],
    /// Supersampling factor the current iteration texture was rendered at. Needed so a pan
    /// reprojection colors the frozen texture with the ss it was built with (not the live ss).
    last_ss: u32,
    /// The count base the texture's counts are stored at (coloring plan D2): what every pass colors
    /// it with, a held or reprojected frame included, whatever base the app asks for now
    /// ([`MandelbrotParams::count_base`]).
    last_count_base: u32,
    /// The coloring this view's frame was last drawn with: what the palette browser's
    /// thumbnails color the same iteration texture with (`atlas::render_palette_atlas`), so a
    /// thumbnail differs from the view only in its palette.
    last_cu: Option<ColorUniforms>,
    /// The coloring hook ([`color_hook`]) that frame was colored through, by its key, if any: the
    /// thumbnails color through it too.
    last_hook: Option<u64>,
    /// How many times a pass has written this view's iteration texture: what tells the palette
    /// browser its thumbnails are out of date (`atlas::view_writes`).
    writes: u64,
    /// The iteration texture holds a real render (set after the first iterate, cleared on resize).
    /// Reprojection needs this rather than `last_iter_key.is_some()`: the key is cleared whenever a
    /// new orbit is uploaded, but the texture still holds the last good frame — so a freeze can
    /// keep showing it instead of falling through and re-iterating a stale reference (black frame).
    rendered: bool,
    last_orbit_id: u64,
    /// [`ref_fold`] of the orbit this view last iterated, keyed by `(orbit_id, orbit_len,
    /// max_iter)`: a scan of the whole orbit, which a settle grid would otherwise repeat every tile.
    fold_cache: Option<((u64, u32, u32), [u32; 4])>,
    /// The BLA tree in `orbit_buf` (its `Arc` address; 0 = none) — see the upload in `prepare`.
    last_bla_ptr: usize,
    /// The critical orbit in `orbit_buf` (its `Arc` address; 0 = none), as `last_bla_ptr`.
    last_crit_ptr: usize,
    /// The outline last written, by key, and where (0: none).
    last_outline: (u64, usize),
    /// The two-mode round drums' radial tables last written, by key, and where (`drum_tables_key`).
    last_drum_tables: (u64, usize),
    last_iter_key: Option<IterKey>,
    /// Iteration-range tiling: ping-pong per-pixel state (z / dz / info ×2) + bind groups, created
    /// lazily on the first chunked frame and dropped when a normal frame renders (they are ~96
    /// bytes/px — significant VRAM, only held while a chunked progression is actually running).
    chunk_state: Option<ChunkState>,
    /// The chunk range rendered last — a chunked progression re-encodes when the RANGE advances
    /// even though the key (view/orbit/size) is unchanged (same idea as `last_tile`).
    last_chunk: Option<[u32; 2]>,
    /// The budget-climb probe nonce rendered last (see `MandelbrotParams::probe_nonce`).
    last_probe: u32,
    /// The split pass rendered last (see `MandelbrotParams::split`).
    last_split: [u32; 2],
    /// Present-gating hold: a snapshot of the iteration G-buffer (tex, aux) taken at compose
    /// start, plus the (size, ss) it was built at — the color pass samples it while a composite
    /// builds invisibly in the live buffer. Dropped when a normal (ungated) frame renders.
    hold: Option<HoldState>,
    /// Progressive on-settle supersampling accumulator (deep-zoom despeckle). `None` until the
    /// first accumulating frame; dropped when a non-accumulating frame renders.
    accum: Option<AccumState>,
    /// ⭐⭐**PROVENANCE OF THE PIXELS, not of the view.** The app's ghost guards all ask about the
    /// FRAME (`accum_fold_clean`: was it reprojected, held, pinned, mid-grid) and its identity
    /// check asks about the VIEWPORT (`⚠FOLD AT ANOTHER VIEW`). Neither asks where the pixels in
    /// the texture came from, and a frame can pass every one of those while rendering into a
    /// texture that still holds an earlier view's content — which is what a user sees as "a
    /// transparent overlay of another location" (field reports 2026-09-16 and 2026-09-17, the
    /// second with the viewport tripwire silent through 41 accumulation runs from 2^38 to 2^120).
    ///
    /// `content_stamp` is the view this texture's newest writes were made at; `content_foreign`
    /// says older pixels may still be under them. Together they answer the one question the other
    /// guards cannot: is every pixel here from the view we are about to average?
    content_stamp: Option<u64>,
    content_foreign: bool,
    /// ⭐W6: the view the texture's PIXELS wholly are, whatever is displayed from them — `None` when
    /// they are blank (cleared), or mixed (a tile over another view). Not `content_stamp`, which
    /// asks about the DISPLAYED frame against the current viewport (a reprojection makes that
    /// foreign while the pixels are untouched). A hold snapshot is taken of exactly these pixels and
    /// displayed under the app's transform from the view it believes they are (`hold_stamp`), so a
    /// snapshot is shown only when the two agree (`HoldState::stamp_ok`); the app reads it back
    /// (`pixels_stamp_out`) for the reuse-hold, which reprojects them directly (U20, U42).
    pixels_stamp: Option<u64>,
    /// ⭐⭐**THE COLORED PICTURE, KEPT while nothing it is made from changes** (2026-11-21). The
    /// color pass reads every supersample of the G-buffer for every output pixel: two panes at ss 4
    /// on a 5048-pixel-wide window are ~5 GB of reads a frame, and the orbit overlay's animation
    /// repaints ~90 times a second, so a finished, still view kept the card ~80% busy for as long as
    /// the overlay ran (the user's 2026-11-20 session, 21 minutes of it). A frame whose color inputs
    /// ([`color_inputs_sig`] with the bound textures and the pipeline) match the frame before's is
    /// colored ONCE into this texture and then only blitted; egui's overlay draws over either.
    /// `FRACTADYNE_NO_COLOR_KEEP` turns it off ([`MandelbrotParams::color_keep`]).
    color_keep: Option<ColorKeep>,
    /// The color inputs' signature last frame: a frame that repeats it may show the kept picture.
    color_sig_last: Option<u64>,
    /// This frame's `paint` blits `color_keep` (set by `prepare`).
    keep_shown: bool,
    /// The viewport the last `paint` drew into, physical pixels, `w << 32 | h` (0: none yet). The
    /// kept picture is made at exactly this size, so its blit is 1:1; at any other it is not shown.
    paint_px: std::sync::atomic::AtomicU64,
}

/// A view's kept colored picture (see `ViewResources::color_keep`).
struct ColorKeep {
    view: wgpu::TextureView,
    /// `view` bound for the present pipeline (binding 2).
    bg: wgpu::BindGroup,
    size: [u32; 2],
    /// The signature it was colored at; `None` until it has been.
    sig: Option<u64>,
}

/// What the live color pass makes its picture from, hashed, but for WHICH textures and pipeline it
/// binds (`prepare` adds those: wgpu hashes them by identity, so a resize, a seed, a hold snapshot
/// or an adopted frame, each of which binds new textures, changes the signature): the uniforms,
/// both palettes' entries (the LUT buffer is rewritten every frame from them), the number of passes
/// that have written the G-buffer, and the size the picture is drawn at. Two frames with the same
/// signature color every pixel the same, so the second may show the first's picture.
///
/// ⛔**Anything the color pass comes to read must join this**, or a kept picture goes stale: a
/// palette that changes on screen only when the view moves.
pub(crate) fn color_inputs_sig(
    cu: &ColorUniforms,
    lut: &[[f32; 4]],
    lut_smooth: bool,
    interior: &InteriorShade,
    writes: u64,
    size: [u32; 2],
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(bytemuck::bytes_of(cu));
    h.write(bytemuck::cast_slice(lut));
    lut_smooth.hash(&mut h);
    match interior.lut.as_deref() {
        Some(v) => {
            1u8.hash(&mut h);
            h.write(bytemuck::cast_slice(v.as_slice()));
        }
        None => 0u8.hash(&mut h),
    }
    interior.lut_smooth.hash(&mut h);
    writes.hash(&mut h);
    size.hash(&mut h);
    h.finish()
}

#[cfg(test)]
#[path = "../tests/unit/color_keep_tests.rs"]
mod color_keep_tests;

/// Snapshot bind group for present-gated composition (see `MandelbrotParams::hold_copy`).
/// The bind group owns the snapshot textures (wgpu keeps bound resources alive).
struct HoldState {
    bg: wgpu::BindGroup,
    size: [u32; 2],
    ss: u32,
    /// The snapshot's count base (its texture's `last_count_base` when it was taken).
    count_base: u32,
    /// The snapshot's pixels were wholly the view the app named for them (`hold_stamp`) when it was
    /// taken: the display gate serves nothing else.
    stamp_ok: bool,
}

/// Progressive on-settle supersampling accumulator (see `MandelbrotParams::accum_*`). While the
/// view is settled, each idle frame re-renders it jittered and folds the shaded color into a
/// running average, converging to the anti-aliased (de-speckled) image. `frame` holds this frame's
/// color (surface format, the `fs_color` target); `avg[0..2]` ping-pong the running average
/// (`ITER_FORMAT` for headroom); `latest` is the buffer holding the current average. Lazily built /
/// resized in `ensure_accum`, dropped when a non-accumulating frame renders.
struct AccumState {
    frame: wgpu::TextureView,
    /// A sample rendered on ANOTHER device (`MandelbrotParams::accum_external`): uploaded here,
    /// written into its own `frame`-format target, and folded like `frame`. Made on first use at
    /// the accumulator's size.
    ext: Option<ExtSlot>,
    avg: [wgpu::TextureView; 2],
    /// `accum_bg[dst]` folds into `avg[dst]`, reading `avg[1 - dst]` at binding 2 + `frame` at 1.
    accum_bg: [wgpu::BindGroup; 2],
    /// `present_bg[i]` binds `avg[i]` at binding 2 for the present pass.
    present_bg: [wgpu::BindGroup; 2],
    uniform: wgpu::Buffer,
    size: [u32; 2],
    count: u32,
    latest: usize,
}

/// Ping-pong state for a live chunked progression (see `MandelbrotParams::chunk_range`).
struct ChunkState {
    tex: [Vec<wgpu::TextureView>; 2],
    bg: [wgpu::BindGroup; 2],
    size: [u32; 2],
    /// 3 for direct/mode-0, 4 for mode 2 — part of the identity, not just the shape: switching
    /// mode mid-progression must rebuild the state, not reinterpret the old channels.
    targets: usize,
    /// A trap walk's ([`MandelbrotParams::trap_walks`]): four targets in every mode, the fourth the
    /// trap's, so it is part of the identity too.
    aux: bool,
}

struct Renderer {
    /// What the iterate pipelines are built from, kept for [`Self::iter_extra`].
    iter_src: std::sync::Arc<IterSrc>,
    /// The pair below with the trap shapes above the base compiled in, one for each tier
    /// ([`TrapTier`]; `TRAP_EXTRA`, then `TRAP_WAVES`, `TRAP_NODAL`, `TRAP_CHLADNI`, `TRAP_EDGE_WAVES`
    /// and `TRAP_DRAWING` too), for a frame that draws one ([`MandelbrotParams::trap_tier`]): all six
    /// built by a worker after
    /// start-up ([`warm_trap_shapes`]), the Outline pair sooner by one of its own when a view has an
    /// outline first ([`warm_trap_outline`]); any built when the app first needs it
    /// ([`prepare_trap_shapes_now`]). Then every tier with the period's walk compiled in
    /// (`PERIOD_WALK`, [`MandelbrotParams::period_walk`]), the base's built by that worker too, then
    /// with the orbit's shape, then with both; then all of those with the masses' term, built when a
    /// frame with masses first needs one ([`iter_slot`]).
    iter_tiers: [std::sync::Arc<TrapShapePipelines>; ITER_SLOTS],
    /// [`warm_trap_outline`] has started its worker: it starts one once.
    outline_warming: std::sync::atomic::AtomicBool,
    /// [`warm_optics`] has started its worker: it starts one once.
    optics_warming: std::sync::atomic::AtomicBool,
    /// `fs_iterate`, whole or split by precision mode ([`iter_split`]).
    iter_pipeline: iter_split::ModePipelines,
    /// `fs_iterate` over a split refresh's tile geometry (`vs_split_tiles`; see
    /// `MandelbrotParams::split`).
    iter_split_pipeline: iter_split::ModePipelines,
    /// The color pass, and its twin with Binary decomposition and the rays compiled in
    /// ([`angle_lines`]), which a worker builds after start-up ([`warm_color_lines`]) or the frame
    /// that first needs it.
    color: std::sync::Arc<ColorPair>,
    /// The color pass's pipeline layout, kept to build a coloring hook's pipeline against.
    color_layout: wgpu::PipelineLayout,
    /// The coloring hook's color pipeline ([`color_hook`], `MandelbrotParams::color_hook`): the app
    /// prepares it when the hook changes ([`prepare_color_hook_now`]); a frame whose hook it is not
    /// builds it itself.
    hook: Option<HookPipeline>,
    /// Nearest-neighbor upscale of the old iteration/aux textures into a resized pair — runs once
    /// when a tiled settle grows the texture, so the display never drops to black mid-refine.
    seed_pipeline: wgpu::RenderPipeline,
    iter_bgl: wgpu::BindGroupLayout,
    color_bgl: wgpu::BindGroupLayout,
    /// Iteration-range tiling (direct mode): the resumable chunk pass, the state→G-buffer resolve,
    /// and the state-texture bind-group layout. `None` when the device couldn't grant the 48-byte
    /// color-attachment limit the three state targets need — the app then falls back to clamping.
    chunk_pipeline: Option<wgpu::RenderPipeline>,
    resolve_pipeline: Option<wgpu::RenderPipeline>,
    state_bgl: wgpu::BindGroupLayout,
    /// The same three, widened to FOUR state targets for mode-2 (floatexp) chunking — floatexp
    /// state is 13 floats and three targets hold 12 (see `chunking_mode2_available`). `None` when
    /// the device couldn't grant the 64-byte color-attachment limit; mode-0 chunking above keeps
    /// working at 48 either way, which is why these are separate and not one capability.
    /// `resolve_fe_pipeline` is the *same* `fs_resolve` entry point compiled against the 4-entry
    /// layout — resolve reads bindings 0..2 in both, but a bind group must match its pipeline's
    /// layout exactly, so the wider state cannot be fed to the narrow pipeline.
    chunk_fe_pipeline: Option<wgpu::RenderPipeline>,
    resolve_fe_pipeline: Option<wgpu::RenderPipeline>,
    state_bgl4: wgpu::BindGroupLayout,
    /// The four-target chunk layout (`iter_bgl`, `state_bgl4`), kept to build a trap walk's pairs
    /// against; `None` where the device did not grant the 64 bytes.
    chunk_layout4: Option<wgpu::PipelineLayout>,
    /// The three-target chunk layout (`iter_bgl`, `state_bgl`), kept to build the masses' chunk pass
    /// against; `None` where the device did not grant the 48 bytes.
    chunk_layout3: Option<wgpu::PipelineLayout>,
    /// A trap walk's chunk and resolve pipelines ([`MandelbrotParams::trap_walks`]), one pair a trap
    /// tier in df32 and direct, then a pair a tier in floatexp, then all of those with the masses'
    /// term ([`trap_walk_slot`]): built by the start-up's worker ([`warm_trap_shapes`]), or the
    /// outline's sooner ([`warm_trap_outline`]), or when the app first needs one
    /// ([`prepare_trap_walk_now`]).
    trap_walk: [std::sync::Arc<TrapWalkPipelines>; 8 * TIERS],
    /// The masses' chunk pass for a live walk without a trap (design/masses.md §14): `fs_iterate_chunk`
    /// with their term in df32 and direct, `fs_iterate_chunk_fe` in floatexp (indexed by `fe`). Its
    /// resolve is the plain one, as an export's is. Built when the app first needs one
    /// ([`prepare_masses_chunk_now`]).
    masses_chunk: [std::sync::Arc<std::sync::OnceLock<wgpu::RenderPipeline>>; 6],
    /// 4-byte u32::MAX source for seeding the escape-range MIN counter slot per frame.
    esc_min_seed: wgpu::Buffer,
    /// Progressive on-settle supersampling: the fold pass (`fs_accum` → `ITER_FORMAT` average) and
    /// the blit-to-surface pass (`fs_present` → `target_format`), plus their bind-group layouts and
    /// the surface format needed to (re)build a view's `frame` accumulator texture.
    accum_pipeline: wgpu::RenderPipeline,
    present_pipeline: wgpu::RenderPipeline,
    accum_bgl: wgpu::BindGroupLayout,
    present_bgl: wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    views: std::collections::HashMap<u32, ViewResources>,
    /// The iterate pipelines of the custom formula last drawn (`MandelbrotParams::custom`), built on
    /// first use and kept until another formula replaces them. Built on the render thread: ~0.1 s
    /// cold on the RTX 3080 (design/custom-formulas.md §4.5), paid once per formula.
    custom: Option<CustomPipelines>,
    /// The Life universe and its display pass, created on the first Life frame on a device that
    /// runs compute shaders (`life::life_available`).
    life: Option<life::LifeRenderer>,
    /// The L-system segment pass, created on the first L-system frame.
    lsystem: Option<lsystem::LSystemRenderer>,
}

/// A color pipeline (`fs_color`) and its twin with Binary decomposition and the rays compiled in
/// ([`angle_lines`], [`color_constants`]), the twin built the first time a frame needs it: the live
/// view's fixed pair, and a coloring hook's.
struct ColorPair {
    module: wgpu::ShaderModule,
    /// The module's source for the compile account ([`pipeline_compile::set_source`]): 0 for the
    /// fixed shader, a hook's key for its own.
    source: u64,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    label: &'static str,
    base: wgpu::RenderPipeline,
    lines: std::sync::OnceLock<wgpu::RenderPipeline>,
}

impl ColorPair {
    fn new(
        device: &wgpu::Device,
        module: wgpu::ShaderModule,
        source: u64,
        layout: wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        label: &'static str,
    ) -> Self {
        let base = fullscreen_pipeline_c(device, &module, &layout, "fs_color", &[format], label, color_constants(false));
        ColorPair { module, source, layout, format, label, base, lines: std::sync::OnceLock::new() }
    }

    /// The pipeline for a frame that draws Binary decomposition or the rays (`lines`, [`angle_lines`])
    /// or neither, the twin built here if it is not yet; `on` says where, for the log.
    fn get(&self, device: &wgpu::Device, lines: bool, on: &str) -> &wgpu::RenderPipeline {
        if !lines {
            return &self.base;
        }
        self.lines.get_or_init(|| {
            let t = std::time::Instant::now();
            pipeline_compile::set_source(self.source);
            let label = format!("{}.angle_lines", self.label);
            let p = fullscreen_pipeline_c(device, &self.module, &self.layout, "fs_color", &[self.format], &label, color_constants(true));
            eprintln!("[fd-gpu] {label} built on {on} in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
            p
        })
    }

    /// [`Self::get`] where nothing can be built (the paint callback, which has no device): the frame's
    /// prepare step got it, so the twin is there; were it not, the pass without the lines.
    fn built(&self, lines: bool) -> &wgpu::RenderPipeline {
        let p = if lines { self.lines.get() } else { None };
        debug_assert!(!lines || p.is_some(), "the color pass's twin with the angle's lines was not built");
        p.unwrap_or(&self.base)
    }
}

/// A coloring hook's color pipelines, for the surface's format.
struct HookPipeline {
    key: u64,
    pair: ColorPair,
}

impl HookPipeline {
    fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, format: wgpu::TextureFormat, hook: &color_hook::ColorHook) -> Self {
        let pair = ColorPair::new(device, hook.module(device), hook.key, layout.clone(), format, "fractadyne.color_hook_pipeline");
        HookPipeline { key: hook.key, pair }
    }
}

impl Renderer {
    /// The color pipelines for a frame colored through the hook `key` (`None`: no hook): the hook's
    /// when it is the one built, else the fixed ones.
    fn color_pair_for(&self, key: Option<u64>) -> &ColorPair {
        match (&self.hook, key) {
            (Some(h), Some(k)) if h.key == k => &h.pair,
            _ => &self.color,
        }
    }
}

/// A custom formula's iterate pipelines, from its generated module (`custom::build`) and the fixed
/// layouts: the `fs_iterate` pair (full-screen and split-tile), the resumable chunk pass with its
/// resolve, and — for a perturbable formula — the four-target mode-2 (floatexp) pair (each `None`
/// where the device lacks the state targets, as for the built-ins).
struct CustomPipelines {
    key: u64,
    iter: wgpu::RenderPipeline,
    iter_split: wgpu::RenderPipeline,
    /// The module and layout the pair above came from, and the pair for each trap tier above the base
    /// ([`TrapTier`]), built when a frame first draws one of its shapes.
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// The pairs above the base: the tiers above it, then every tier with the orbit's shape
    /// ([`Self::iter_pair`]).
    extra: [std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>; 2 * TIERS - 1],
    chunk: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    chunk_fe: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

/// What the live iterate pipelines are built from: the module, its halves where the device splits
/// them ([`iter_split`]) and the layout; and the walk's module and halves ([`walk_shader_module`]),
/// made when a pair with the period's walk is first built.
struct IterSrc {
    shader: wgpu::ShaderModule,
    split: Option<iter_split::SplitModules>,
    layout: wgpu::PipelineLayout,
    walk: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The mirrors' module and halves ([`optics_shader_module`]), made when a pair with an element is first
    /// built.
    optics: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The hop's ([`hop_shader_module`]), made when a direct pair with an element is first built.
    hop: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
}

impl IterSrc {
    /// The mirrors' module and halves, or the hop's for `masses` ([`MassTerm::hop`]), made the first time.
    fn optics_pair(
        &self,
        device: &wgpu::Device,
        masses: MassTerm,
    ) -> &(wgpu::ShaderModule, Option<iter_split::SplitModules>) {
        if masses.hop() {
            return self.hop.get_or_init(|| {
                (
                    hop_shader_module(device),
                    iter_split::SplitModules::new(
                        device,
                        renderer_wgsl_hop(),
                        "fractadyne.shader.hop",
                    ),
                )
            });
        }
        self.optics.get_or_init(|| {
            (
                optics_shader_module(device),
                iter_split::SplitModules::new(
                    device,
                    renderer_wgsl_optics(),
                    "fractadyne.shader.optics",
                ),
            )
        })
    }

    /// The module a chunk pass with the masses' term `masses` builds from: the mirrors' or the hop's with
    /// an element.
    fn chunk_module(&self, device: &wgpu::Device, masses: MassTerm) -> &wgpu::ShaderModule {
        if masses.optics() {
            pipeline_compile::set_source(masses.source());
            &self.optics_pair(device, masses).0
        } else {
            &self.shader
        }
    }

    /// `fs_iterate` full-screen and over a split refresh's tiles, with the trap shapes of `tier` and
    /// below compiled in, the period's walk with `walk`, the orbit's shape with `shape` and the
    /// masses' term with `masses`.
    fn build(
        &self,
        device: &wgpu::Device,
        tier: TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<MassTerm>,
    ) -> (iter_split::ModePipelines, iter_split::ModePipelines) {
        let masses: MassTerm = masses.into();
        let c = iter_constants(false, tier, walk, shape, masses);
        let tag = format!(
            "{}{}{}{}",
            tier_tag(tier),
            if walk { ".period" } else { "" },
            if shape { ".shape" } else { "" },
            masses.tag()
        );
        let (shader, split) = if masses.optics() {
            let o = self.optics_pair(device, masses);
            (&o.0, o.1.as_ref())
        } else if walk {
            let w = self.walk.get_or_init(|| {
                (walk_shader_module(device), iter_split::SplitModules::new(device, renderer_wgsl_walk(), "fractadyne.shader.period"))
            });
            (&w.0, w.1.as_ref())
        } else {
            (&self.shader, self.split.as_ref())
        };
        // Each module's pipelines under its own source (`pipeline_compile`), whichever thread builds them.
        pipeline_compile::set_source(if masses.optics() {
            masses.source()
        } else if walk {
            WALK_SOURCE
        } else {
            0
        });
        let iter = iter_split::SplitModules::build(split, shader, |m, half| {
            fullscreen_pipeline_c(
                device, m, &self.layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                &format!("fractadyne.iter_pipeline{half}{tag}"), c,
            )
        });
        let split = iter_split::SplitModules::build(split, shader, |m, half| {
            raster_pipeline_c(
                device, m, &self.layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                &format!("fractadyne.iter_split_pipeline{half}{tag}"), c,
            )
        });
        (iter, split)
    }
}

/// The live iterate pair with a tier's trap shapes compiled in, once built.
type TrapShapePipelines = std::sync::OnceLock<(iter_split::ModePipelines, iter_split::ModePipelines)>;

/// A pipeline label's suffix for a trap tier: none for the base, as the labels always were.
fn tier_tag(tier: TrapTier) -> &'static str {
    match tier {
        TrapTier::Base => "",
        TrapTier::Extra => ".traps",
        TrapTier::Waves => ".waves",
        TrapTier::Drum => ".drum",
        TrapTier::Chladni => ".plate",
        TrapTier::Polygon => ".polygon",
        TrapTier::Outline => ".outline",
    }
}

/// How many trap tiers there are ([`TrapTier::ALL`]), the stride of the slots below.
const TIERS: usize = TrapTier::ALL.len();

/// Which of the masses' terms a pipeline compiles in ([`MandelbrotParams::mass_term`]): none, the
/// masses' (`MASSES`), theirs with the mirrors' and lenses' (`OPTICS`), or with the mirrors' and lenses'
/// hop alone (`HOP`). The mirrors' and lenses' deep step is long (design/optics.md §13): a frame with
/// masses alone keeps pipelines without it, and so does a direct frame with elements (§15), whose
/// iterate pipeline holds every precision mode but runs only the direct one: with the deep step in it,
/// its first compile took 75 s on the RTX 3080 against 8.4 s without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MassTerm(u8);

impl MassTerm {
    pub const OFF: MassTerm = MassTerm(0);
    pub const MASSES: MassTerm = MassTerm(1);
    pub const OPTICS: MassTerm = MassTerm(2);
    pub const HOP: MassTerm = MassTerm(3);

    /// A frame's in precision mode `mode`: none without masses that move an orbit (or with a custom
    /// formula, which writes its own step); with an active element the mirrors' and lenses', their hop
    /// alone in direct mode (1), which never runs the deep step.
    pub fn of(
        masses: Option<&fractadyne_core::masses::Masses>,
        custom: bool,
        mode: u32,
    ) -> MassTerm {
        match masses.filter(|m| m.active() && !custom) {
            None => MassTerm::OFF,
            Some(m) if m.optics().active() && mode == 1 => MassTerm::HOP,
            Some(m) if m.optics().active() => MassTerm::OPTICS,
            Some(_) => MassTerm::MASSES,
        }
    }

    /// Whether it compiles any term in (`MASSES`).
    pub fn on(self) -> bool {
        self.0 != 0
    }

    /// Whether it compiles the mirrors and lenses in (`OPTICS`), the deep step or the hop alone.
    pub fn optics(self) -> bool {
        self.0 >= 2
    }

    /// Whether it is the mirrors' and lenses' hop alone ([`renderer_wgsl_hop`]): a direct frame's.
    pub fn hop(self) -> bool {
        self.0 == 3
    }

    fn index(self) -> usize {
        usize::from(self.0)
    }

    /// Its pipelines' label part.
    fn tag(self) -> &'static str {
        ["", ".masses", ".optics", ".hop"][self.index()]
    }

    /// What a log line says of it.
    fn with(self) -> &'static str {
        [
            "",
            " with the masses",
            " with the masses and the mirrors and lenses",
            " with the masses and the mirrors' and lenses' hop",
        ][self.index()]
    }

    /// The source key of its module's pipelines ([`pipeline_compile::set_source`]): the mirrors' or the
    /// hop's; 0 (the fixed module's) otherwise.
    pub(crate) fn source(self) -> u64 {
        match self.0 {
            2 => OPTICS_SOURCE,
            3 => HOP_SOURCE,
            _ => 0,
        }
    }
}

impl From<bool> for MassTerm {
    fn from(on: bool) -> MassTerm {
        MassTerm(u8::from(on))
    }
}

/// Where the live renderer keeps the pair of a tier, the period's walk, the orbit's shape and the
/// masses in `iter_tiers`: the tiers above the base without any first, lowest first (the Extra pair
/// at 0), then every tier with the walk, then every tier with the shape, then with both; then all of
/// those again with the masses, again with the mirrors and lenses and again with their hop alone
/// ([`MassTerm`]). Never the base
/// without any, which is the renderer's own pair.
fn iter_slot(tier: TrapTier, walk: bool, shape: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize
        + TIERS * usize::from(walk)
        + 2 * TIERS * usize::from(shape)
        + 4 * TIERS * masses.into().index()
        - 1
}

/// How many pairs `iter_tiers` holds ([`iter_slot`]'s largest, plus one).
const ITER_SLOTS: usize = 16 * TIERS - 1;

/// A live trap walk's chunk pipeline and its resolve, once built.
type TrapWalkPipelines = std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>;

/// The paint callback has said once that it refused a walk its passes could not carry.
static WALK_REFUSED_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where the live renderer keeps a trap walk's pair in `trap_walk`: by tier, floatexp's after the rest,
/// then all of those again with each of the masses' terms ([`MassTerm`]).
fn trap_walk_slot(tier: TrapTier, fe: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize + TIERS * usize::from(fe) + 2 * TIERS * masses.into().index()
}

/// Build a live trap walk's pair: an export's trap windows' entry points and constants
/// (`fs_iterate_chunk_aux`, or `fs_iterate_chunk_fe` in floatexp, then `fs_resolve_aux`, with
/// `CHUNK_AUX` and the trap's tier, and the masses' term with `masses`), on the live renderer's own
/// four-target layout, which its state bind groups match.
fn build_trap_walk(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    tier: TrapTier,
    fe: bool,
    masses: impl Into<MassTerm>,
    on: &str,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let masses: MassTerm = masses.into();
    let t = std::time::Instant::now();
    pipeline_compile::set_source(0);
    let c = chunk_constants(false, tier, true, false, masses);
    let tag = format!(
        "{}{}{}",
        if fe { ".fe" } else { "" },
        tier_tag(tier),
        masses.tag()
    );
    let chunk = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        if fe {
            "fs_iterate_chunk_fe"
        } else {
            "fs_iterate_chunk_aux"
        },
        &[ITER_FORMAT; 4],
        &format!("fractadyne.trap_walk_chunk{tag}"),
        c,
    );
    let resolve = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        "fs_resolve_aux",
        &[ITER_FORMAT, ITER_FORMAT],
        &format!("fractadyne.trap_walk_resolve{tag}"),
        c,
    );
    eprintln!(
        "[fd-gpu] the live trap walk's {tier:?}{}{} pipelines built on {on} in {:.0} ms",
        if fe { " floatexp" } else { "" },
        masses.with(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    (chunk, resolve)
}

/// Have a live trap walk's pair for `tier` (floatexp's with `fe`, the masses' term with `masses`)
/// ready before a frame that walks one reaches the paint callback, as [`prepare_trap_shapes_now`] does
/// for the iterate pairs. `true` when it was not ready and the caller's thread waited.
pub fn prepare_trap_walk_now(
    render_state: &egui_wgpu::RenderState,
    tier: TrapTier,
    fe: bool,
    masses: MassTerm,
) -> bool {
    let (src, layout, pair) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return false;
        };
        let Some(layout) = r.chunk_layout4.clone() else {
            return false;
        };
        let pair = &r.trap_walk[trap_walk_slot(tier, fe, masses)];
        if pair.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), layout, pair.clone())
    };
    pair.get_or_init(|| {
        build_trap_walk(
            &render_state.device,
            src.chunk_module(&render_state.device, masses),
            &layout,
            tier,
            fe,
            masses,
            "the UI thread",
        )
    });
    true
}

/// Build the masses' chunk pass for a live walk without a trap (design/masses.md §14):
/// `fs_iterate_chunk` (direct and df32, three state targets) or `fs_iterate_chunk_fe` (floatexp, four)
/// with their term (`MASSES`), on the live renderer's own layout for that many targets, and say how
/// long it took and where. Its resolve is the plain one ([`Renderer::resolve_pipeline`],
/// `resolve_fe_pipeline`), as an export's is: the resolve has no step.
fn build_masses_chunk(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fe: bool,
    masses: MassTerm,
    on: &str,
) -> wgpu::RenderPipeline {
    let t = std::time::Instant::now();
    pipeline_compile::set_source(0);
    let targets = if fe { 4 } else { 3 };
    let chunk = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        if fe {
            "fs_iterate_chunk_fe"
        } else {
            "fs_iterate_chunk"
        },
        &[ITER_FORMAT; 4][..targets],
        &format!(
            "fractadyne.chunk{}_pipeline{}",
            if fe { "_fe" } else { "" },
            masses.tag()
        ),
        chunk_constants(false, TrapTier::Base, false, false, masses),
    );
    eprintln!(
        "[fd-gpu] the live walk's{} chunk pipeline{} built on {on} in {:.0} ms",
        if fe { " floatexp" } else { "" },
        masses.with(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    chunk
}

/// Have the masses' chunk pass for a live walk without a trap ready (floatexp's with `fe`) before a
/// frame that walks one reaches the paint callback ([`build_masses_chunk`]). `true` when it was not
/// ready and the caller's thread waited; `false` too where the device has no state targets for it
/// (the frame is then clamped, as any walk there is).
pub fn prepare_masses_chunk_now(
    render_state: &egui_wgpu::RenderState,
    fe: bool,
    masses: MassTerm,
) -> bool {
    let (src, layout, chunk) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return false;
        };
        let layout = if fe {
            r.chunk_layout4.clone()
        } else {
            r.chunk_layout3.clone()
        };
        let Some(layout) = layout else {
            return false;
        };
        let chunk = &r.masses_chunk[masses_chunk_slot(fe, masses)];
        if chunk.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), layout, chunk.clone())
    };
    chunk.get_or_init(|| {
        build_masses_chunk(
            &render_state.device,
            src.chunk_module(&render_state.device, masses),
            &layout,
            fe,
            masses,
            "the UI thread",
        )
    });
    true
}

/// Where the live renderer keeps the masses' chunk pass (`masses_chunk`): floatexp's after the other,
/// both again with the mirrors and lenses, and again with their hop alone.
fn masses_chunk_slot(fe: bool, masses: MassTerm) -> usize {
    usize::from(fe) + 2 * masses.index().saturating_sub(1)
}

/// Build the live iterate pair with a tier's trap shapes compiled in, the period's walk with `walk`,
/// the orbit's shape with `shape` and the masses' term with `masses`, and say how long it took and
/// where.
fn build_trap_shapes(
    device: &wgpu::Device,
    src: &IterSrc,
    on: &str,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: impl Into<MassTerm>,
) -> (iter_split::ModePipelines, iter_split::ModePipelines) {
    let masses: MassTerm = masses.into();
    let t = std::time::Instant::now();
    let p = src.build(device, tier, walk, shape, masses);
    let what = match tier {
        TrapTier::Base => "the base",
        TrapTier::Waves => "the trap waves'",
        TrapTier::Drum => "the drum's",
        TrapTier::Chladni => "the square plate's",
        TrapTier::Polygon => "the vibrating polygon's",
        TrapTier::Outline => "the trap outline's",
        TrapTier::Extra => "the trap shapes'",
    };
    let with = match (walk, shape) {
        (true, true) => " with the period's walk and the orbit's shape",
        (true, false) => " with the period's walk",
        (false, true) => " with the orbit's shape",
        (false, false) => "",
    };
    let masses = [
        "",
        " and the masses",
        " and the masses and the mirrors and lenses",
        " and the masses and the mirrors' and lenses' hop",
    ][masses.index()];
    eprintln!("[fd-gpu] {what} iterate pipelines{with}{masses} built on {on} in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    p
}

/// Build the live renderer's pipelines for the trap shapes of F4 part 3 on a worker, so the first
/// frame that draws one finds them ready. Compiled only into the frames that use them (their
/// presence cost the others 2-3%), they are a second pair of the biggest pipelines, and cold, the
/// driver's cache empty after an update, that is seconds: 8.4 s on the RTX 3080 (2026-11-24), a
/// frozen window and a frame the stall guards read as a GPU pass. A frame that needs them sooner
/// waits for this worker ([`prepare_trap_shapes_now`]). Not on OpenGL: a worker holding the context
/// that long panics the thread waiting for it (see [`compile_custom_async`]); there the app builds
/// them when a frame first needs them.
pub fn warm_trap_shapes(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, extra, waves, drum, plate, polygon, outline, period, shape, walks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        let tier = |t, w, s| r.iter_tiers[iter_slot(t, w, s, false)].clone();
        (
            r.iter_src.clone(),
            tier(TrapTier::Extra, false, false),
            tier(TrapTier::Waves, false, false),
            tier(TrapTier::Drum, false, false),
            tier(TrapTier::Chladni, false, false),
            tier(TrapTier::Polygon, false, false),
            tier(TrapTier::Outline, false, false),
            tier(TrapTier::Base, true, false),
            tier(TrapTier::Base, false, true),
            r.chunk_layout4.clone().map(|l| (l, r.trap_walk.clone())),
        )
    };
    let device = render_state.device.clone();
    // The Extra pair first, then the waves' (the sinc, the square wave, an overlaid sine wave): left
    // to its first use, the waves' cold build stalled the RX 6800 XT 3.5 s inside the method sheet's
    // Sinc cell, and the walk captured the sheet before a cell had calculated (PLUTO dev.11,
    // 2026-11-26). Built here it also warms the driver's cache the exports' own builds hit. Then the
    // outline's: left to a view's first outline, its cold build froze the window 27 s on the RTX 3070
    // (PLUTO dev.18, 2026-11-26). Warm, the three take milliseconds.
    // Then the pair with the period's walk (coloring plan D3), for a frame whose inside is colored by
    // the period: its first frame would otherwise build it in the paint callback.
    let _ = std::thread::Builder::new()
        .name("fd-trap-shapes".into())
        .spawn(move || {
            extra.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Extra, false, false, false)
            });
            waves.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Waves, false, false, false)
            });
            // The drum's and the vibrating polygon's (coloring plan §12), which the method sheet's
            // cells draw.
            drum.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Drum, false, false, false)
            });
            plate.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Chladni, false, false, false)
            });
            polygon.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Polygon, false, false, false)
            });
            outline.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Outline, false, false, false)
            });
            period.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Base, true, false, false)
            });
            // And the pair with the orbit's shape (F3), for the first frame colored by it.
            shape.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Base, false, true, false)
            });
            // Then the trap windows' chunk pipelines, which only exports build: left to the first trap
            // export, cold, the RTX 3070's method sheet waited 1-12 s a cell (2026-12-04).
            export::warm_trap_chunks(&device);
            // Then the live trap walks' (2026-12-08), the outline's tier alone (only a frame that
            // draws the outline walks: `MandelbrotParams::trap_walks`): the df32 and direct ones are the
            // exports' just built, on this renderer's layout; the floatexp ones are new to the driver.
            if let Some((layout, walks)) = walks {
                for fe in [false, true] {
                    walks[trap_walk_slot(TrapTier::Outline, fe, false)].get_or_init(|| {
                        build_trap_walk(
                            &device,
                            &src.shader,
                            &layout,
                            TrapTier::Outline,
                            fe,
                            false,
                            "a worker",
                        )
                    });
                }
            }
        });
}

/// Build the live view's color pipeline with Binary decomposition and the rays compiled in
/// ([`angle_lines`]) on a worker after start-up, so the frame that first draws one finds it ready
/// rather than compiling it in the paint callback. Not on OpenGL, for the reason
/// [`warm_trap_shapes`] gives; there the frame that first needs it builds it.
pub fn warm_color_lines(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let pair = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        r.color.clone()
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new().name("fd-color-lines".into()).spawn(move || {
        pair.get(&device, true, "a worker");
    });
}

/// Build the live renderer's pipelines for the trap outline (coloring plan F4, part 4) on a worker,
/// once, so the frame that first draws a view's outline finds them ready: the app calls this as the
/// shape Outline is picked (its SVG file dialog opens meanwhile) and whenever a view has an outline;
/// after the first call it only reads a flag. [`warm_trap_shapes`] builds them too, last, after the
/// start-up's other two pairs (seconds cold): this worker is for an outline sooner than that, built
/// beside that worker rather than behind it; whichever reaches them first builds them, once. Not on
/// OpenGL, for the reason there.
pub fn warm_trap_outline(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, pair, walks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        let pair = &r.iter_tiers[iter_slot(TrapTier::Outline, false, false, false)];
        if pair.get().is_some()
            || r.outline_warming
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let walks = r.chunk_layout4.clone().map(|l| {
            (
                l,
                [false, true]
                    .map(|fe| r.trap_walk[trap_walk_slot(TrapTier::Outline, fe, false)].clone()),
            )
        });
        (r.iter_src.clone(), pair.clone(), walks)
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new()
        .name("fd-trap-outline".into())
        .spawn(move || {
            pair.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Outline, false, false, false)
            });
            // ...and the outline's live walks, which its first deep or many-iteration frame runs.
            if let Some((layout, walks)) = walks {
                for (fe, w) in [false, true].into_iter().zip(walks) {
                    w.get_or_init(|| {
                        build_trap_walk(
                            &device,
                            &src.shader,
                            &layout,
                            TrapTier::Outline,
                            fe,
                            false,
                            "a worker",
                        )
                    });
                }
            }
        });
}

/// Build the live renderer's deep pipelines with the mirrors and lenses (design/optics.md §15) on a worker,
/// once, while a frame with elements is shallow: its own pipelines carry their hop alone
/// ([`MassTerm::HOP`], seconds cold), but the first deep frame needs the deep step's (`MassTerm::OPTICS`:
/// the iterate pair for `tier`, `walk` and `shape`, and the walk's chunk passes in df32 and floatexp),
/// over two minutes cold on the RTX 3080, which the window would wait for on the UI thread. A frame that
/// needs them before this worker is done waits for it. After the first call this reads a flag. Not on
/// OpenGL, for the reason [`warm_trap_shapes`] gives.
pub fn warm_optics(render_state: &egui_wgpu::RenderState, tier: TrapTier, walk: bool, shape: bool) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, pair, chunks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return;
        };
        if r.optics_warming
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let pair = r.iter_tiers[iter_slot(tier, walk, shape, MassTerm::OPTICS)].clone();
        let chunks: Vec<_> = [false, true]
            .into_iter()
            .filter_map(|fe| {
                let layout = if fe {
                    r.chunk_layout4.clone()
                } else {
                    r.chunk_layout3.clone()
                }?;
                Some((
                    fe,
                    layout,
                    r.masses_chunk[masses_chunk_slot(fe, MassTerm::OPTICS)].clone(),
                ))
            })
            .collect();
        (r.iter_src.clone(), pair, chunks)
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new()
        .name("fd-optics".into())
        .spawn(move || {
            pair.get_or_init(|| {
                build_trap_shapes(
                    &device,
                    &src,
                    "a worker",
                    tier,
                    walk,
                    shape,
                    MassTerm::OPTICS,
                )
            });
            for (fe, layout, chunk) in chunks {
                chunk.get_or_init(|| {
                    build_masses_chunk(
                        &device,
                        src.chunk_module(&device, MassTerm::OPTICS),
                        &layout,
                        fe,
                        MassTerm::OPTICS,
                        "a worker",
                    )
                });
            }
        });
}

/// Have the live renderer's pipelines for the trap shapes of `tier`, the period's walk with `walk`
/// ([`MandelbrotParams::period_walk`]) and the orbit's shape with `shape`
/// ([`MandelbrotParams::shape_pipelines`]), ready before a frame that draws one reaches the paint
/// callback: waiting for [`warm_trap_shapes`]'s worker (its six tiers, the base's walk and the
/// base's shape), or building them here (OpenGL, the first time a frame draws one).
/// `true` when they were not ready and the caller's thread waited, so the app can leave the time out
/// of the frame's price, as for a custom formula ([`prepare_custom_now`]). The base tier without the
/// walk or the shape is always ready.
pub fn prepare_trap_shapes_now(
    render_state: &egui_wgpu::RenderState,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: MassTerm,
) -> bool {
    if tier == TrapTier::Base && !walk && !shape && !masses.on() {
        return false;
    }
    let (src, pair) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        let pair = &r.iter_tiers[iter_slot(tier, walk, shape, masses)];
        if pair.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), pair.clone())
    };
    pair.get_or_init(|| {
        build_trap_shapes(
            &render_state.device,
            &src,
            "the UI thread",
            tier,
            walk,
            shape,
            masses,
        )
    });
    true
}

impl CustomPipelines {
    /// The `fs_iterate` pair for a frame, with the trap shapes of its tier compiled in when it draws
    /// one above the base, and the orbit's shape with `shape` (built then, once).
    fn iter_pair(
        &self,
        device: &wgpu::Device,
        tier: TrapTier,
        shape: bool,
    ) -> (&wgpu::RenderPipeline, &wgpu::RenderPipeline) {
        if tier == TrapTier::Base && !shape {
            return (&self.iter, &self.iter_split);
        }
        // A custom formula has no period (`period_holo`): never the walk; and it writes its own step:
        // never the masses.
        let x = self.extra[tier as usize + TIERS * usize::from(shape) - 1].get_or_init(|| {
            let c = iter_constants(false, tier, false, shape, false);
            let tag = format!("{}{}", tier_tag(tier), if shape { ".shape" } else { "" });
            (
                fullscreen_pipeline_c(device, &self.module, &self.layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT], &format!("fractadyne.custom.iter_pipeline{tag}"), c),
                raster_pipeline_c(
                    device, &self.module, &self.layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                    &format!("fractadyne.custom.iter_split_pipeline{tag}"), c,
                ),
            )
        });
        (&x.0, &x.1)
    }

    fn new(
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        state_bgl: &wgpu::BindGroupLayout,
        state_bgl4: &wgpu::BindGroupLayout,
        shader: &custom::CustomShader,
    ) -> Self {
        let module = shader_module_for(device, Some(shader));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.custom.iter_layout"),
            bind_group_layouts: &[iter_bgl],
            push_constant_ranges: &[],
        });
        let iter = fullscreen_pipeline(
            device, &module, &layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.custom.iter_pipeline",
        );
        let iter_split = raster_pipeline(
            device, &module, &layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.custom.iter_split_pipeline",
        );
        let chunk = (device.limits().max_color_attachment_bytes_per_sample >= 48).then(|| {
            let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("fractadyne.custom.chunk_layout"),
                bind_group_layouts: &[iter_bgl, state_bgl],
                push_constant_ranges: &[],
            });
            (
                fullscreen_pipeline(
                    device, &module, &chunk_layout, "fs_iterate_chunk",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT], "fractadyne.custom.chunk_pipeline",
                ),
                fullscreen_pipeline(
                    device, &module, &chunk_layout, "fs_resolve", &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.custom.resolve_pipeline",
                ),
            )
        });
        // Mode 2 only ever runs a perturbable formula (the app's `render_mode`).
        let chunk_fe = (shader.perturbation.is_ok() && device.limits().max_color_attachment_bytes_per_sample >= 64)
            .then(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.custom.chunk_fe_layout"),
                    bind_group_layouts: &[iter_bgl, state_bgl4],
                    push_constant_ranges: &[],
                });
                (
                    fullscreen_pipeline(
                        device, &module, &layout, "fs_iterate_chunk_fe",
                        &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT, ITER_FORMAT], "fractadyne.custom.chunk_fe_pipeline",
                    ),
                    fullscreen_pipeline(
                        device, &module, &layout, "fs_resolve", &[ITER_FORMAT, ITER_FORMAT],
                        "fractadyne.custom.resolve_fe_pipeline",
                    ),
                )
            });
        CustomPipelines { key: shader.key, iter, iter_split, chunk, chunk_fe, module, layout, extra: Default::default() }
    }
}

pub(crate) fn make_iter_texture(device: &wgpu::Device, size: [u32; 2]) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fractadyne.iter_tex"),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// A render-attachment + sampleable texture of an arbitrary format (used for the progressive-SSAA
/// accumulator: the `frame` target is the surface format, the `avg` pair is `ITER_FORMAT`).
pub(crate) fn make_target_texture(
    device: &wgpu::Device,
    size: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fractadyne.accum_tex"),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

pub(crate) fn make_orbit_buffer(device: &wgpu::Device, capacity: u32) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.orbit_buf"),
        size: (capacity.max(1) as u64) * 16, // df64 vec4<f32> = 16 bytes
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn make_iter_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    iter_uniform: &wgpu::Buffer,
    orbit_buf: &wgpu::Buffer,
    counters_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.iter_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: iter_uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: orbit_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: counters_buf.as_entire_binding() },
        ],
    })
}

/// GPU event-counter slot names (design/diagnostics.md D3.3). One `array<atomic<u32>>`
/// storage buffer bound at iterate-pass binding 2; the shader tallies per fragment in
/// registers and commits one `atomicAdd` per slot at fragment end, so the cost is a few
/// atomics per pixel — negligible next to the iteration loop. This is the "did the code
/// path actually execute?" detector (the F4 dead-NaN-marker lesson): a render that claims
/// to exercise rebasing/extended samples/BLA must show nonzero counts.
pub const COUNTER_SLOTS: usize = CTR_STAT_HIST + 2 * STAT_HIST_BUCKETS;
/// Slot indices (keep in sync with mandelbrot.wgsl's `CTR_*` constants).
pub const CTR_REBASE: usize = 0; // Zhuoran rebases taken (mode 2)
pub const CTR_EXT_SAMPLE: usize = 1; // extended-range orbit samples decoded (mode 2)
pub const CTR_GLITCH: usize = 2; // Pauldelbrot glitch flags raised (glitch_on=1)
pub const CTR_BLA_SKIP: usize = 3; // BLA multi-step skips taken
pub const CTR_MAXITER: usize = 4; // pixels that exhausted max_iter (interior/undecided)
pub const CTR_ESC_MIN: usize = 5; // min escaped smooth-iter (f32 bits; seeded 0xFFFFFFFF per frame)
pub const CTR_ESC_MAX: usize = 6; // max escaped smooth-iter (f32 bits)
/// Escaped pixels in the frame, sampled on a 4x4 grid and scaled back up by
/// [`ESC_COUNT_SUBSAMPLE`] when published. The app's content check reads it: a resolved frame
/// whose walk has not reached the view's first escape is one flat interior color, and nothing
/// else on the wire distinguishes that frame from a finished one. Published as a
/// [`ContentReading`] with the frame's tag and cursor.
///
/// ⚠**Subsampled for the same reason `CTR_ESC_MIN`/`MAX` are** — see the shader's
/// `esc_count_commit`. An un-subsampled version of this counter is one atomic address taking an
/// increment from every escaped fragment, which on an exterior-heavy frame is the whole frame
/// serialized on one address.
pub const CTR_ESC_COUNT: usize = 7;
/// The 4x4 grid `esc_count_commit` samples on; keep in sync with the shader's
/// `CTR_ESC_SUBSAMPLE`. The published count is the raw tally times this.
pub const ESC_COUNT_SUBSAMPLE: u32 = 16;
pub const CTR_GRAD_SUM: usize = 8; // Σ|Δ smooth-iter| between adjacent escaped pixels, ×16 clamped
pub const CTR_GRAD_N: usize = 9; // samples in CTR_GRAD_SUM
/// First of [`GRAD_HIST_BUCKETS`] slots holding a log₂ HISTOGRAM of the same per-pair step
/// `|Δ smooth-iter|` that `CTR_GRAD_SUM` totals: bucket 0 = steps under one iteration, bucket
/// `b ≥ 1` = `[2^(b-1), 2^b)`, the last bucket open-ended.
///
/// ⭐⭐**Why a histogram when the mean already exists.** Aliasing is LOCAL, and a mean is not. The
/// live-normalization guard used `mean step × cycle > 0.5`, and a panel that is half smooth exterior
/// (steps ≈ 0) and half dense body (steps far past Nyquist) has its signal cut in half by the
/// smooth half — measured 2026-09-19 on a 1.08e66 Julia panel: mean-based `phase/px 0.494` against a
/// 0.5 threshold, declined, while the body visibly speckled. What decides whether a view reads as
/// noise is how much of it aliases, so the guard needs the FRACTION of pairs whose step passes
/// Nyquist — and that depends on the palette cycle, which only the app knows. Hence a histogram:
/// the shader records the distribution once, and the app reads it against the cycle in force,
/// including after the cycle slider moves, without waiting for a new render.
pub const CTR_GRAD_HIST: usize = 10;
/// Number of log₂ buckets in the step histogram (see [`CTR_GRAD_HIST`]). Covers steps up to 2^10
/// iterations per pixel with room to spare: the guard's Nyquist step is `0.5 / cycle`, which for the
/// Smooth method's `0.004 + slider·0.06` spans roughly 8 to 125.
pub const GRAD_HIST_BUCKETS: usize = 12;
/// One frame's step histogram, as read back.
pub type GradHist = [u32; GRAD_HIST_BUCKETS];

/// First of [`ESC_HIST_BUCKETS`] slots holding a log₂ HISTOGRAM of the escaped pixels' smooth
/// iteration counts, on the same 4x4 grid as `CTR_ESC_COUNT` (written only by `fs_resolve`, i.e.
/// chunked frames): bucket `b` = `[2^b, 2^(b+1))`, bucket 0 also taking anything under one
/// iteration, the last bucket open-ended.
///
/// ⭐**Why.** A moving frame is sized so a single pass walks the view's escape range to its TOP
/// (`norm_range.hi`) — the slowest pixel of the picture. Deep, a few stragglers set that top far
/// above where nearly all of the picture has escaped, and on a slow card that sizes the frame at
/// the ladder's floor (the RX 6800 XT, 2026-09-26: 278×197 while zooming). The distribution lets
/// the sizing ask how far the walk must go for MOST of the picture (`MOTION_NEED_QUANTILE`).
/// Same contention class as `CTR_ESC_COUNT`: the same samples, spread over up to 24 addresses
/// instead of one.
pub const CTR_ESC_HIST: usize = CTR_GRAD_HIST + GRAD_HIST_BUCKETS;
/// Number of log₂ buckets in the escape histogram: up to 2^24 (16.7M) iterations.
pub const ESC_HIST_BUCKETS: usize = 24;
/// One frame's escape histogram, as read back.
pub type EscHist = [u32; ESC_HIST_BUCKETS];

/// ⭐STEP ACCOUNTING, on a fixed 1-in-64 pixel grid (the shader's `step_commit`): how many loop
/// trips the perturbation loops EXECUTED against how many iterations they ADVANCED. `CTR_BLA_SKIP`
/// counts skips taken, not work done, so without these nothing says how many iterations one
/// executed step delivers — the number a comparison with another renderer's skip scheme needs
/// (local plan, 2026-09-27: Imagina delivers 100–750 per step at the deep corpus scenes). The four
/// sums are two-word `(lo, hi)`: a 4K frame's sampled iterations pass 2^32. Read with [`StepStats`].
pub const CTR_STEP_PX: usize = CTR_ESC_HIST + ESC_HIST_BUCKETS; // sampled fragments that ran a loop
pub const CTR_STEP_EXEC: usize = CTR_STEP_PX + 1; // lo/hi: loop trips (BLA skips + full steps)
pub const CTR_STEP_ITER: usize = CTR_STEP_EXEC + 2; // lo/hi: iterations advanced
pub const CTR_STEP_FULL: usize = CTR_STEP_ITER + 2; // lo/hi: full (one-iteration) steps
/// lo/hi: mode-2 full steps taken in the df32 TAIL PHASE (`TAIL_DF32_MIN` in the shader,
/// beta.141) — the share of mode-2 work no longer paying floatexp's cost. (beta.137–140 counted
/// full steps with |δz| ≥ 2^-100 here, the measurement that justified the phase.)
pub const CTR_STEP_BIG: usize = CTR_STEP_FULL + 2;
/// Pixels a step-capped mode-2 chunk pass left still running (beta.150; `step_cap` in the shader).
/// Cleared before and read after every such pass by the export's step-bounded runner, which stops
/// when it reads 0. Only ever nonzero under a cap.
pub const CTR_CHUNK_RUNNING: usize = CTR_STEP_BIG + 2;
/// Pixels that took THE RENORMALIZED STEP ([`Renorm`]), counted on the step-accounting grid — the
/// proof it ran, comparable with `CTR_STEP_PX`.
pub const CTR_RENORM: usize = CTR_CHUNK_RUNNING + 1;

/// First of [`NORM_HIST_BUCKETS`] slots: a FINE histogram of the escaped pixels' smooth iteration
/// counts, for the live palette window (the shader's `norm_hist_commit`, on the 4x4 grid of the
/// escape-range commit, in `fs_resolve` and the single-pass iterates). Bucket `b` holds the values
/// `v` with `floor(NORM_HIST_PER_OCTAVE · log₂(max(v − base, 0) + 1)) = b`, the last open-ended,
/// where `base` is the frame's [`MandelbrotParams::norm_base`]: the app passes the bottom of the
/// view's last reading, so the buckets are finest where the picture is and a narrow deep band
/// (`[181573, 182297]`) still spans a hundred of them.
///
/// ⭐**Why.** The window's top was the frame's MAXIMUM escape, and with any interior in view the
/// slowest escaping pixels sit just under the iteration ask. A user's zoom to 2^127 (2026-10-25)
/// had the top at 91-100% of the ask from 2^93 on while 99% of the picture escaped within ~2,500
/// iterations of the bottom of a 77,000-wide window: the picture went near-black, and every move
/// of the ask re-spread the palette. A quantile of this histogram is the top MOST of the picture
/// reaches ([`NormHist::quantile`]).
pub const CTR_NORM_HIST: usize = CTR_RENORM + 1;
/// Buckets per doubling of `v − base + 1` in the [`CTR_NORM_HIST`] histogram: 4.4% of the distance
/// from the base per bucket, interpolated inside it.
pub const NORM_HIST_PER_OCTAVE: usize = 16;
/// Buckets in the [`CTR_NORM_HIST`] histogram: 26 doublings, up to 2^26 (67M) iterations above the base.
pub const NORM_HIST_BUCKETS: usize = NORM_HIST_PER_OCTAVE * 26;

/// One frame's [`CTR_NORM_HIST`] histogram, with the base its buckets were measured from.
#[derive(Clone, Debug, PartialEq)]
pub struct NormHist {
    /// The frame's [`MandelbrotParams::norm_base`].
    pub base: f32,
    /// [`NORM_HIST_BUCKETS`] counts.
    pub counts: Vec<u32>,
}

/// Where the live path publishes a [`NormHist`] (`MandelbrotParams::norm_hist_out`).
pub type NormHistSink = Arc<std::sync::Mutex<Option<NormHist>>>;

/// The [`CTR_NORM_HIST`] bucket of escape value `v` measured from `base` — the shader's
/// `norm_hist_commit`, for the reader and its tests.
pub fn norm_hist_bucket(v: f32, base: f32) -> usize {
    let x = (v - base).max(0.0) + 1.0;
    (x.log2() * NORM_HIST_PER_OCTAVE as f32).floor().clamp(0.0, (NORM_HIST_BUCKETS - 1) as f32) as usize
}

impl NormHist {
    /// From a counter readback.
    pub fn from_slots(slots: &[u32; COUNTER_SLOTS], base: f32) -> Self {
        NormHist { base, counts: slots[CTR_NORM_HIST..CTR_NORM_HIST + NORM_HIST_BUCKETS].to_vec() }
    }

    /// Samples counted.
    pub fn total(&self) -> u64 {
        self.counts.iter().map(|&c| c as u64).sum()
    }

    /// The escape value by which fraction `q` of the sampled pixels had escaped, interpolated
    /// log-linearly inside its bucket (the buckets are log-spaced). `None` for an empty histogram
    /// or a `q` outside `(0, 1]`.
    pub fn quantile(&self, q: f64) -> Option<f64> {
        if !(q > 0.0 && q <= 1.0) {
            return None;
        }
        let total = self.total();
        if total == 0 {
            return None;
        }
        let want = q * total as f64;
        let mut cum = 0.0;
        let per = NORM_HIST_PER_OCTAVE as f64;
        for (b, &c) in self.counts.iter().enumerate() {
            let next = cum + c as f64;
            if c > 0 && next >= want {
                let frac = ((want - cum) / c as f64).clamp(0.0, 1.0);
                return Some(self.base as f64 + ((b as f64 + frac) / per).exp2() - 1.0);
            }
            cum = next;
        }
        Some(self.base as f64 + (self.counts.len() as f64 / per).exp2() - 1.0)
    }

    /// The sampled escapes as a quantile function (coloring plan C6, Equalize colors): knot i the
    /// value by which share i / `EQ_QUANTILES` had escaped ([`Self::quantile`], log-linear inside a
    /// bucket), kept inside the reading `[lo, hi]` and never decreasing; the first knot is `lo`.
    /// `None` with fewer than 64 samples, too few to be a distribution.
    pub fn quantiles(&self, lo: f32, hi: f32) -> Option<fractadyne_core::coloring::Quantiles> {
        use fractadyne_core::coloring::EQ_QUANTILES;
        if self.total() < 64 || !(hi >= lo) {
            return None;
        }
        let mut q = [lo; EQ_QUANTILES + 1];
        let mut last = lo;
        for (i, k) in q.iter_mut().enumerate().skip(1) {
            let v = self.quantile(i as f64 / EQ_QUANTILES as f64)? as f32;
            last = v.clamp(last, hi);
            *k = last;
        }
        Some(q)
    }
}

#[cfg(test)]
#[path = "../tests/unit/norm_hist_tests.rs"]
mod norm_hist_tests;

/// First of [`TRAP_HIST_BUCKETS`] slots holding a histogram of the ORBIT TRAP's colored value,
/// −log₂ of each orbit's nearest approach to the trap (the shader's `trap_hist_commit`), for
/// "Always fit range" with the orbit-trap method: fixed buckets of 1/[`TRAP_HIST_PER_UNIT`] from
/// [`TRAP_HIST_LO`], on the escape histogram's 4x4 grid, interior pixels included.
///
/// ⭐**A histogram, not a min and max.** At a Multibrot 7 view of 0.77404 + 0.24417i ×21,000
/// (2026-11-06) the values ran 0.80 to 10.35 while 99% of the pixels sat under 4.33, and a pixel
/// on a nucleus reaches 66 (the shader's 1e-20 floor): a window from the extremes would leave the picture
/// as flat as no fitting at all. [`trap_window`] takes quantiles.
pub const CTR_TRAP_HIST: usize = CTR_NORM_HIST + NORM_HIST_BUCKETS;
/// The value at the bottom of [`CTR_TRAP_HIST`]'s first bucket: −log₂ 256, the escape radius.
pub const TRAP_HIST_LO: f32 = -8.0;
/// Buckets per unit of the trap's value in [`CTR_TRAP_HIST`].
pub const TRAP_HIST_PER_UNIT: f32 = 16.0;
/// Buckets in [`CTR_TRAP_HIST`]: up to 68, past the shader's 1e-20 floor (66.4).
pub const TRAP_HIST_BUCKETS: usize = 1216;
/// The quantiles of the trap's values the palette window spans ([`trap_window`]).
pub const TRAP_WINDOW_QUANTILES: (f64, f64) = (0.005, 0.995);

/// First of [`TRAP_HIST_BUCKETS`] slots holding the same histogram as [`CTR_TRAP_HIST`] over the
/// INTERIOR pixels alone (coloring plan C4): the window "Fit to the inside's range" spreads the
/// inside's palette over, which the whole frame's values would set by the outside's.
pub const CTR_TRAP_HIST_IN: usize = CTR_TRAP_HIST + TRAP_HIST_BUCKETS;
/// The quantiles of the inside's trap values its fitted palette spans: the research prototype's
/// 1st and 99th percentiles (design/coloring-plan.md C4).
pub const INSIDE_WINDOW_QUANTILES: (f64, f64) = (0.01, 0.99);

/// The orbit's shape's mean as its aux lane holds it, the fit counts it and the color pass maps it
/// (the shader's `shape_value`, coloring plan F3): a fixed map per kind into the trap histogram's
/// domain ([`TRAP_HIST_LO`] up), linear for the turns (spike 0..1, swirl −1..1); for the areas,
/// which run from about 0.005 (a deep view's spread) to 1, linear below about 0.03 and logarithmic
/// above (`asinh(30 v)`), so one histogram resolves them all; linear for the modulus, 0 to 2.5 (the
/// weights fade past |z| = 2, so its mean stays under about 2.5); the mean step as the areas, 0 to 4
/// (coloring plan §15: 0.003 to 3.4 on the prototype's views); Path length's statistic, its sum
/// (`ShapeSum::stat`), by log10 from 1e-3 (−8) to 1e8 (68). `stat` is the kind's statistic.
pub fn shape_value(kind: fractadyne_core::coloring::ShapeKind, stat: f64) -> f64 {
    use fractadyne_core::coloring::ShapeKind;
    match kind {
        ShapeKind::Spike => -8.0 + 76.0 * stat,
        ShapeKind::Swirl => 30.0 + 38.0 * stat,
        ShapeKind::Area => 30.0 + 9.2 * (30.0 * stat).asinh(),
        ShapeKind::Swept => -8.0 + 18.4 * (30.0 * stat).asinh(),
        ShapeKind::Modulus => -8.0 + 30.4 * stat,
        ShapeKind::Step => -8.0 + 13.8 * (30.0 * stat).asinh(),
        ShapeKind::Path => 12.7 + 6.9 * stat.max(1.0e-3).log10(),
    }
}
/// Pixels that escaped below the frame's count base ([`CountBase`], coloring plan D2), stored as 0:
/// a base set too high. Every pixel, not a grid: one is enough to make the frame wrong.
pub const CTR_BELOW_BASE: usize = CTR_TRAP_HIST_IN + TRAP_HIST_BUCKETS;

/// First of two histograms of [`STAT_HIST_BUCKETS`] slots, of the statistics the layer, the bump
/// and the gloss draw over the escaped pixels (the shader's `stat_hist_commit`, on the 4x4 grid):
/// the stripe average's, then the triangle inequality's. Each is binned over the range the frame
/// was given ([`StatHistRange`]), and read by [`stat_reading`].
pub const CTR_STAT_HIST: usize = CTR_BELOW_BASE + 1;
/// Buckets in each of [`CTR_STAT_HIST`]'s histograms.
pub const STAT_HIST_BUCKETS: usize = 512;
/// The range both statistics fall in, a little wider: the stripe average is a mean of
/// `0.5 + 0.5 sin`, the triangle inequality's of a ratio in 0 to 1.
pub const STAT_FULL_RANGE: (f32, f32) = (-0.01, 1.01);

/// Where a frame bins each statistic the layer's fit reads ([`CTR_STAT_HIST`]): per lane (the
/// stripe average, the triangle inequality's) the value at the bottom of the first bucket and the
/// buckets a unit; a lane at `None` is not counted.
///
/// ⭐**A range the app moves, not a fixed one.** Deep, a whole orbit's average varies by a few
/// thousandths across the view (0.0236 to 0.0261 at the e4000 spiral, 2^1661), which buckets over
/// 0 to 1 hold in one or two. The first frame bins over [`STAT_FULL_RANGE`]; each reading then sets
/// the next frames' range about what it found ([`next_stat_range`]), so the next reading resolves
/// the spread in a hundred buckets or more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatHistRange {
    pub lanes: [Option<(f32, f32)>; 2],
}

impl StatHistRange {
    /// A lane over the whole of [`STAT_FULL_RANGE`].
    pub fn full() -> (f32, f32) {
        let (lo, hi) = STAT_FULL_RANGE;
        (lo, STAT_HIST_BUCKETS as f32 / (hi - lo))
    }
    /// The shader's `stat_hist` row: `(lo, per)` a lane, `per` 0 for a lane not counted.
    pub(crate) fn row(&self) -> [f32; 4] {
        let [a, b] = self.lanes.map(|l| l.unwrap_or((0.0, 0.0)));
        [a.0, a.1, b.0, b.1]
    }
}

/// One statistic's distribution over a frame's escaped pixels ([`stat_reading`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatReading {
    pub median: f32,
    pub p1: f32,
    pub p99: f32,
    /// How many pixels it counted (the 4x4 grid's).
    pub samples: u64,
    /// Whether it ran off the range it was binned over: 1% of its samples or more in an end bucket,
    /// which holds everything past the range.
    pub ran_off: bool,
    /// Whether that range resolved it: it did not run off, and its 1st to 99th percentiles span at
    /// least [`STAT_RESOLVED_BUCKETS`] buckets.
    pub resolved: bool,
}

impl StatReading {
    /// Its fit as a window centered on its median, its 1st to 99th percentiles wide: what the app
    /// holds and glides (`fractadyne_core::coloring::StatFit::of_window`).
    pub fn window(&self) -> (f32, f32) {
        let half = 0.5 * (self.p99 - self.p1);
        (self.median - half, self.median + half)
    }
}

/// The buckets a statistic's 1st to 99th percentiles must span for its reading to be resolved.
pub const STAT_RESOLVED_BUCKETS: f32 = 32.0;

/// What a frame's statistics histograms read, each with the range it was binned over: published by
/// the frame that counted them (`MandelbrotParams::stat_fit_out`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatReadings {
    pub lanes: [Option<StatReading>; 2],
    pub range: StatHistRange,
}

pub type StatFitSink = Arc<std::sync::Mutex<Option<StatReadings>>>;

/// The distribution in one of [`CTR_STAT_HIST`]'s histograms, binned over `(lo, per)`: its median
/// and 1st and 99th percentiles, each interpolated inside the bucket it falls in. `None` for fewer
/// than 64 samples (no frame that counts it, or too few escaped pixels to say).
pub fn stat_reading(hist: &[u32], (lo, per): (f32, f32)) -> Option<StatReading> {
    let total: u64 = hist.iter().map(|&n| u64::from(n)).sum();
    if total < 64 || per.is_nan() || per <= 0.0 || hist.is_empty() {
        return None;
    }
    let (lo, per) = (f64::from(lo), f64::from(per));
    let at = |frac: f64| -> f64 {
        let want = frac * total as f64;
        let mut cum = 0.0;
        for (k, &n) in hist.iter().enumerate() {
            let next = cum + f64::from(n);
            if n > 0 && next >= want {
                let inside = ((want - cum) / f64::from(n)).clamp(0.0, 1.0);
                return lo + (k as f64 + inside) / per;
            }
            cum = next;
        }
        lo + hist.len() as f64 / per
    };
    let (median, p1, p99) = (at(0.5), at(0.01), at(0.99));
    let ends = u64::from(hist[0]).max(u64::from(hist[hist.len() - 1]));
    let ran_off = ends as f64 >= 0.01 * total as f64;
    let resolved = !ran_off && (p99 - p1) * per >= f64::from(STAT_RESOLVED_BUCKETS);
    Some(StatReading {
        median: median as f32,
        p1: p1 as f32,
        p99: p99 as f32,
        samples: total,
        ran_off,
        resolved,
    })
}

/// The range the next frames bin a statistic over after a reading `r` binned over `cur`: the
/// reading's 1st to 99th percentiles and as much again each side, at least 8 of `cur`'s buckets
/// across (so a reading one or two buckets held is widened enough to hold it again), within
/// [`STAT_FULL_RANGE`]. The whole range again when there was no reading, or when it ran off the end
/// of `cur`.
pub fn next_stat_range(r: Option<&StatReading>, cur: (f32, f32)) -> (f32, f32) {
    let full = StatHistRange::full();
    let Some(r) = r else { return full };
    if r.ran_off || cur.1.is_nan() || cur.1 <= 0.0 || !r.p1.is_finite() || !r.p99.is_finite() {
        return full;
    }
    let spread = r.p99 - r.p1;
    let width = spread
        .max(8.0 / cur.1)
        .max(fractadyne_core::coloring::STAT_FIT_MIN_WIDTH);
    let (flo, fhi) = STAT_FULL_RANGE;
    let lo = (r.p1 - width).max(flo);
    let hi = (r.p99 + width).min(fhi);
    if hi.is_nan() || lo.is_nan() || hi <= lo {
        return full;
    }
    (lo, STAT_HIST_BUCKETS as f32 / (hi - lo))
}

/// The palette window `(lo, hi)` of a [`CTR_TRAP_HIST`] histogram: the values at quantiles `q.0`
/// and `q.1` of its samples, interpolated inside the bucket each falls in. `None` for fewer than 16
/// samples (no orbit-trap frame, or one too small to say) or a window narrower than one bucket.
pub fn trap_window(hist: &[u32], q: (f64, f64)) -> Option<(f32, f32)> {
    let total: u64 = hist.iter().map(|&n| n as u64).sum();
    if total < 16 {
        return None;
    }
    let at = |frac: f64| -> f64 {
        let want = frac * total as f64;
        let mut cum = 0.0;
        for (k, &n) in hist.iter().enumerate() {
            let next = cum + n as f64;
            if n > 0 && next >= want {
                let inside = ((want - cum) / n as f64).clamp(0.0, 1.0);
                return TRAP_HIST_LO as f64 + (k as f64 + inside) / TRAP_HIST_PER_UNIT as f64;
            }
            cum = next;
        }
        TRAP_HIST_LO as f64 + hist.len() as f64 / TRAP_HIST_PER_UNIT as f64
    };
    let (lo, hi) = (at(q.0) as f32, at(q.1) as f32);
    (hi - lo >= 1.0 / TRAP_HIST_PER_UNIT).then_some((lo, hi))
}

/// The distribution of the orbit trap's values in a [`CTR_TRAP_HIST`] histogram, as Equalize colors
/// holds one (coloring plan C6c): knot i the value by which share i / `EQ_QUANTILES` of the samples
/// lie, linear inside the bucket it falls in, the first and last knots the outer edges of the lowest
/// and highest buckets holding any. `None` under [`trap_window`]'s 16 samples. Prototyped against
/// every pixel's exact value (four views, the point and cross traps, 1x to 21,000x): the
/// equalizing remap within 0.032 of a palette sweep, 0.0035 on average over the pixels.
pub fn trap_quantiles(hist: &[u32]) -> Option<fractadyne_core::coloring::Quantiles> {
    use fractadyne_core::coloring::EQ_QUANTILES;
    let total: u64 = hist.iter().map(|&n| n as u64).sum();
    if total < 16 {
        return None;
    }
    let edge = |k: usize| TRAP_HIST_LO as f64 + k as f64 / TRAP_HIST_PER_UNIT as f64;
    let first = hist.iter().position(|&n| n > 0)?;
    let last = hist.iter().rposition(|&n| n > 0)?;
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    q[0] = edge(first) as f32;
    q[EQ_QUANTILES] = edge(last + 1) as f32;
    let (mut k, mut before) = (first, 0u64);
    for (i, x) in q.iter_mut().enumerate().take(EQ_QUANTILES).skip(1) {
        let want = i as f64 / EQ_QUANTILES as f64 * total as f64;
        // The bucket the share falls in: the first whose cumulative count reaches it.
        while k < last && ((before + hist[k] as u64) as f64) < want {
            before += hist[k] as u64;
            k += 1;
        }
        let inside = ((want - before as f64) / (hist[k].max(1)) as f64).clamp(0.0, 1.0);
        *x = (edge(k) + inside / TRAP_HIST_PER_UNIT as f64) as f32;
    }
    // Never decreasing, whatever rounding did.
    for i in 1..q.len() {
        q[i] = q[i].max(q[i - 1]);
    }
    Some(q)
}

/// Where the live path publishes the orbit trap's distribution ([`trap_quantiles`],
/// `MandelbrotParams::trap_dist_out`).
pub type TrapDistSink = Arc<std::sync::Mutex<Option<fractadyne_core::coloring::Quantiles>>>;

#[cfg(test)]
#[path = "../tests/unit/trap_hist_tests.rs"]
mod trap_hist_tests;

#[cfg(test)]
#[path = "../tests/unit/stat_hist_tests.rs"]
mod stat_hist_tests;

/// Where a frame's [`StepStats`] are published for the app (`MandelbrotParams::step_out`).
pub type StepSink = Arc<std::sync::Mutex<Option<StepStats>>>;

/// A counter readback's step accounting (see [`CTR_STEP_PX`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepStats {
    pub sampled_px: u64,
    pub executed: u64,
    pub iterations: u64,
    pub full: u64,
    pub big: u64,
    /// Sampled pixels that took THE RENORMALIZED STEP ([`CTR_RENORM`]).
    pub renorm_px: u64,
}

impl StepStats {
    pub fn from_slots(s: &[u32; COUNTER_SLOTS]) -> Self {
        let w = |i: usize| (s[i + 1] as u64) << 32 | s[i] as u64;
        StepStats {
            sampled_px: s[CTR_STEP_PX] as u64,
            executed: w(CTR_STEP_EXEC),
            iterations: w(CTR_STEP_ITER),
            full: w(CTR_STEP_FULL),
            big: w(CTR_STEP_BIG),
            renorm_px: s[CTR_RENORM] as u64,
        }
    }
    /// The same from u64 totals SUMMED over tiles or passes (the export path's `counters`): each
    /// half of a pair was summed on its own, so a pair is `hi·2³² + lo` with `lo` already wide.
    pub fn from_u64_slots(s: &[u64; COUNTER_SLOTS]) -> Self {
        let w = |i: usize| (s[i + 1] << 32).wrapping_add(s[i]);
        StepStats {
            sampled_px: s[CTR_STEP_PX],
            executed: w(CTR_STEP_EXEC),
            iterations: w(CTR_STEP_ITER),
            full: w(CTR_STEP_FULL),
            big: w(CTR_STEP_BIG),
            renorm_px: s[CTR_RENORM],
        }
    }
    /// Iterations advanced per executed loop trip (0 when nothing executed).
    pub fn iters_per_step(&self) -> f64 {
        if self.executed == 0 { 0.0 } else { self.iterations as f64 / self.executed as f64 }
    }
}

/// Rebuild the full step histogram from a counter readback.
///
/// ⭐**Bucket 0 (steps under one iteration) is DERIVED, not counted.** The shader skips its atomic
/// because in any smooth region nearly every sample lands there, making it one hot address
/// serialized across the whole frame. Every sample that reaches the histogram also increments
/// `CTR_GRAD_N`, in the same branch, so `N − Σ(buckets 1..)` is exactly the count the atomic would
/// have produced.
///
/// ⚠**This is a design choice, NOT a measured speed-up — do not cite it as one.** It was first
/// written up as recovering "+4–7 ms on the chunked bench-matrix segments", and the A/B disproved
/// that: with it the non-histogram segments (tricorn, burning ship…) moved by the same few ms, the
/// per-pixel term of the bench's fit held at 0.93–0.96× in every run including `main`, and the
/// fixed per-segment term drifted by ~1 ms between two runs of the SAME build. A single control run
/// cannot separate a 2 ms effect from that drift.
pub fn grad_hist_from_slots(slots: &[u32; COUNTER_SLOTS]) -> GradHist {
    let mut h: GradHist = [0; GRAD_HIST_BUCKETS];
    h.copy_from_slice(&slots[CTR_GRAD_HIST..CTR_GRAD_HIST + GRAD_HIST_BUCKETS]);
    let counted: u32 = h[1..].iter().fold(0u32, |a, &c| a.saturating_add(c));
    h[0] = slots[CTR_GRAD_N].saturating_sub(counted);
    h
}

#[cfg(test)]
#[path = "../tests/unit/grad_hist_tests.rs"]
mod grad_hist_tests;
/// Where the live path publishes a [`GradHist`]. A mutex rather than the packed-`AtomicU64` idiom of
/// the other sinks because twelve counts do not fit one word; it is touched once per readback.
pub type GradHistSink = Arc<std::sync::Mutex<Option<GradHist>>>;

/// WHICH DISPATCH a reading measured (design/live-render-robustness.md §5.5, W6). The app sets it on
/// every frame's params ([`MandelbrotParams::provenance`]); each reading captures it when it is ARMED,
/// with the pass's own nominal steps, frame and shader iteration count, and publishes it with the
/// reading. A reading lands 2-3 frames after its pass, so without this a consumer can only guess which
/// dispatch it describes; with it, the consumer compares what it steers against what was measured and
/// counts what it refuses, rather than dropping it silently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    /// The app's frame that dispatched the pass ([`MandelbrotParams::pass_frame`]).
    pub frame: u64,
    pub view: u8,
    /// The pass's nominal steps ([`MandelbrotParams::nominal_steps`]).
    pub pass_steps: u64,
    /// The iteration texture's size and supersampling.
    pub res: [u32; 2],
    pub ss: u32,
    /// The app's frame kind and walk signature (opaque here: codes and a word).
    pub kind: u8,
    pub walk_sig: u64,
    /// The view the pass drew ([`MandelbrotParams::view_stamp`]).
    pub view_stamp: u64,
    /// The frame's iteration ask, and the count the shader actually ran to (`max_iter`): below the
    /// ask under a missing or partial reference, above it under the SA-skip rescue. A reading taken
    /// where the two differ judges the shader's cap, not the ask.
    pub ask: u32,
    pub shader_iter: u32,
}

/// Where a timing reading's [`Provenance`] is published (stored BEFORE the reading's milliseconds).
pub type ProvenanceSink = Arc<std::sync::Mutex<Provenance>>;

/// Why a frame RAN an iterate pass ([`MandelbrotParams::ran_out`], W6/U14): the GPU re-iterates when
/// any of these changed since its last pass, and serves the texture otherwise.
pub mod ran_why {
    /// No previous pass to compare with: a new orbit or BLA tree, a resize, the first frame.
    pub const FORCED: u64 = 1;
    pub const KEY: u64 = 2;
    pub const TILE: u64 = 4;
    pub const CHUNK: u64 = 8;
    pub const PROBE: u64 = 16;
    pub const SPLIT: u64 = 32;
    /// Not a reason: the pass iterated NOTHING — a chunked walk's empty tail (`[end, end)`), re-sent
    /// for the climb's probe once a walk ends. It arms no iterate timer (there is no cost to
    /// measure), so no timing will ever answer it, and the timestamps-starved check must not wait.
    pub const EMPTY: u64 = 64;
    /// Not a reason: the pass resumed a walk whose per-pixel state this view no longer holds
    /// (`resumes_without_state`), so it ran on a blank one. A finished walk's empty tail then draws
    /// every pixel as inside: a black picture that nothing re-dispatched (2026-11-29).
    pub const NO_STATE: u64 = 128;
}

/// What the display gate did with a hold the app asked for (`MandelbrotParams::hold_out`, W6): the
/// low byte of `pass_frame << 8 | bits`, 0 when no hold was asked for.
pub mod hold_why {
    /// The display served the snapshot.
    pub const SERVED: u64 = 1;
    /// None to serve (a cold start, or an unverified texture the app would not snapshot): live.
    pub const NO_SNAPSHOT: u64 = 2;
    /// The app's content verdict on the snapshot was not a picture (`hold_verified` false): live.
    pub const UNVERIFIED: u64 = 4;
    /// The snapshot's pixels were not the view the app named for them (`HoldState::stamp_ok`): live.
    pub const STAMP: u64 = 8;
}

/// One armed frame's CONTENT, as read back: how many of its pixels have escaped, tagged with the
/// app's [`MandelbrotParams::content_tag`] for the render that produced it and the iteration
/// cursor that render's pass ended at. The app decides from this whether the texture may be shown
/// or snapshotted (`escaped == 0` is the flat-color frame), and whether a chunked walk's picture
/// has stopped changing between two passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentReading {
    pub tag: u64,
    /// `chunk_range` end of the armed pass (`max_iter` for a single-pass frame).
    pub cursor: u32,
    pub escaped: u32,
    /// Pixel count of the armed frame (resolution × ss²).
    pub px: u32,
    /// The frame's escaped smooth-iter range as f32 bits (`min == u32::MAX` = none), the same
    /// subsampled reading the palette normalization uses — carried for the trace.
    pub esc_min_bits: u32,
    pub esc_max_bits: u32,
    /// The escaped pixels' log₂ iteration histogram from the same readback ([`CTR_ESC_HIST`]);
    /// all zero for a single-pass frame, which never runs `fs_resolve`.
    pub esc_hist: EscHist,
    /// The chunk walk the armed pass belonged to ([`MandelbrotParams::chunk_walk`]) when it counted
    /// its running pixels; 0 = it did not, and `running` means nothing.
    pub walk: u64,
    /// Texels (resolution × ss²) the armed pass left still RUNNING ([`CTR_CHUNK_RUNNING`]).
    pub running: u32,
    /// The dispatch this reading measured (W6).
    pub prov: Provenance,
}

/// Where the live path publishes a [`ContentReading`] — the `GradHistSink` idiom, one lock per
/// readback, `take()`n by the app's drain.
pub type ContentSink = Arc<std::sync::Mutex<Option<ContentReading>>>;

pub(crate) fn make_counters_buf(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.counters_buf"),
        size: (COUNTER_SLOTS * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn make_color_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    color_uniform: &wgpu::Buffer,
    lut_buf: &wgpu::Buffer,
    tex_view: &wgpu::TextureView,
    aux_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.color_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: color_uniform.as_entire_binding() },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(tex_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(aux_view),
            },
            wgpu::BindGroupEntry { binding: 3, resource: lut_buf.as_entire_binding() },
        ],
    })
}

/// Storage buffer for the baked palette LUT, sized for the largest table we bake.
///
/// Fixed size rather than sized-to-fit: the buffer lives in a bind group, and resizing it would
/// mean rebuilding every bind group that holds it whenever the palette changed length — a preset
/// swap should not touch GPU object lifetimes. 16 KB is negligible and `lut_len` bounds the reads.
pub(crate) fn make_lut_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.palette_lut"),
        // Two slots of `LUT_SLOT` entries: the outside palette and the interior one (B5), each the
        // baked LUT then its cyclic prefix sum (`LUT_SIZE + 1` entries) for the analytic palette
        // anti-aliasing box filter — see `write_lut`. ~64 KB, still negligible. COPY_SRC: an atlas
        // copies the view's interior slot into its own buffers (`atlas::render_atlas`).
        size: (LUT_SLOT * 2 * 16) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// Entries in one slot of the LUT buffer: a baked palette and its prefix sum. The interior palette
/// (coloring plan B5) is the second slot, at this offset (`LUT2_BASE` in the shader).
pub(crate) const LUT_SLOT: usize = fractadyne_color::segment::LUT_SIZE * 2 + 1;

/// Upload the interior palette into the LUT buffer's second slot ([`write_lut`]'s layout), or
/// nothing for `None`. Returns `(len, smooth)` for the uniform: a length of 0 tells the shader to
/// use the outside palette.
pub(crate) fn write_lut2(queue: &wgpu::Queue, buf: &wgpu::Buffer, lut: Option<&[[f32; 4]]>, smooth: bool) -> (u32, u32) {
    match lut {
        Some(entries) if !entries.is_empty() => write_lut_at(queue, buf, LUT_SLOT, entries, smooth),
        _ => (0, 0),
    }
}

/// Upload a baked LUT, truncated to what the buffer holds, followed by its cyclic PREFIX SUM
/// (the running integral, `n + 1` entries, at offset `n`) so the color pass can box-average the
/// palette over a pixel's footprint (analytic anti-aliasing; `palette_box` in the shader). The
/// prefix sum is the exact companion to `Lut::sample` — same formula as `Lut::prefix_sum`, kept
/// inline here to avoid rebuilding a `Lut`. Returns `(len, smooth)` for the uniform, so the count
/// the shader bounds its reads with can never disagree with what was actually written.
pub(crate) fn write_lut(
    queue: &wgpu::Queue,
    buf: &wgpu::Buffer,
    entries: &[[f32; 4]],
    smooth: bool,
) -> (u32, u32) {
    write_lut_at(queue, buf, 0, entries, smooth)
}

/// [`write_lut`] into the slot starting at entry `base`.
fn write_lut_at(queue: &wgpu::Queue, buf: &wgpu::Buffer, base: usize, entries: &[[f32; 4]], smooth: bool) -> (u32, u32) {
    let base = (base * 16) as u64;
    let n = entries.len().min(fractadyne_color::segment::LUT_SIZE);
    if n > 0 {
        queue.write_buffer(buf, base, bytemuck::cast_slice(&entries[..n]));
        // Cyclic running integral: psum[0]=0, psum[k]=Σ entries[0..k], psum[n]=total.
        let mut ps: Vec<[f32; 4]> = Vec::with_capacity(n + 1);
        let mut acc = [0.0f32; 4];
        ps.push(acc);
        for e in &entries[..n] {
            for c in 0..4 {
                acc[c] += e[c];
            }
            ps.push(acc);
        }
        queue.write_buffer(buf, base + (n * 16) as u64, bytemuck::cast_slice(&ps));
    }
    (n as u32, smooth as u32)
}

pub(crate) fn fullscreen_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
) -> wgpu::RenderPipeline {
    raster_pipeline(device, shader, layout, "vs_main", fs_entry, formats, label)
}

/// [`fullscreen_pipeline`] with its fragment stage specialized by `constants` (the shader's
/// `override` declarations; see [`iter_constants`]).
pub(crate) fn fullscreen_pipeline_c(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
    constants: &std::collections::HashMap<String, f64>,
) -> wgpu::RenderPipeline {
    raster_pipeline_c(device, shader, layout, "vs_main", fs_entry, formats, label, constants)
}

/// The iterate pipelines' overridable constants: `RN_BLA` compiles the renormalized step's u-space
/// BLA in (only for a render whose request carries a tree). Off is the shader's default, so the
/// empty map — the pipelines every other render builds — is unchanged.
/// `tier` compiles in the trap shapes above the base up to it ([`TrapTier`]: `TRAP_EXTRA` for the
/// shapes of F4 part 3, `TRAP_WAVES` with it for the sinc, the square wave and two of coloring plan
/// §12's, `TRAP_NODAL` with both for the drum, `TRAP_CHLADNI` with those for the square plate,
/// `TRAP_EDGE_WAVES` with those for the vibrating polygon, and `TRAP_DRAWING` with all five for a
/// drawing's outline; [`trap_tier`]) for a frame that draws one; the base, the empty map
/// again. `walk` compiles in the period's walk (`PERIOD_WALK`, coloring plan D3) for a frame whose
/// inside is colored by the period ([`MandelbrotParams::period_walk`]). `shape` compiles in the
/// orbit's shape (`SHAPE`, coloring plan F3) for a frame that accumulates it
/// ([`MandelbrotParams::shape_pipelines`]). `masses` compiles in the masses' term (`MASSES`,
/// design/masses.md) for a frame with a mass that moves an orbit
/// ([`MandelbrotParams::masses_pipelines`]).
pub(crate) fn iter_constants(
    rn_bla: bool,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: impl Into<MassTerm>,
) -> &'static std::collections::HashMap<String, f64> {
    use std::collections::HashMap;
    type Map = std::sync::OnceLock<HashMap<String, f64>>;
    let masses: MassTerm = masses.into();
    // The tier in bits 1 to 3 (seven tiers; eight at most), the masses' term in bits 6 and 7.
    static MAPS: [Map; 256] = [const { Map::new() }; 256];
    MAPS[usize::from(rn_bla)
        | (tier as usize) << 1
        | usize::from(walk) << 4
        | usize::from(shape) << 5
        | masses.index() << 6]
        .get_or_init(|| {
            let mut m = HashMap::new();
            if rn_bla {
                m.insert("RN_BLA".to_string(), 1.0);
            }
            if masses.on() {
                m.insert("MASSES".to_string(), 1.0);
            }
            if masses.optics() {
                m.insert("OPTICS".to_string(), 1.0);
            }
            if walk {
                m.insert("PERIOD_WALK".to_string(), 1.0);
            }
            if shape {
                m.insert("SHAPE".to_string(), 1.0);
            }
            if tier >= TrapTier::Extra {
                m.insert("TRAP_EXTRA".to_string(), 1.0);
            }
            if tier >= TrapTier::Waves {
                m.insert("TRAP_WAVES".to_string(), 1.0);
            }
            if tier >= TrapTier::Drum {
                m.insert("TRAP_NODAL".to_string(), 1.0);
            }
            if tier >= TrapTier::Chladni {
                m.insert("TRAP_CHLADNI".to_string(), 1.0);
            }
            if tier >= TrapTier::Polygon {
                m.insert("TRAP_EDGE_WAVES".to_string(), 1.0);
            }
            if tier >= TrapTier::Outline {
                m.insert("TRAP_DRAWING".to_string(), 1.0);
            }
            m
        })
}

/// [`iter_constants`] for a chunk pass: with `CHUNK_AUX` on for a trap or period frame's
/// (`ExportRequest::aux_chunks`), its trap tier and the period's walk; a plain frame's are exactly
/// `iter_constants`'. With `masses`, the masses' term (an export's chunk passes, design/masses.md
/// step 4: one pixel's chain with masses costs up to ~23 us a step on the RTX 3080, so only
/// iteration windows bound a dispatch; the live view's walks never take them yet).
pub(crate) fn chunk_constants(
    rn_bla: bool,
    tier: TrapTier,
    aux: bool,
    walk: bool,
    masses: impl Into<MassTerm>,
) -> &'static std::collections::HashMap<String, f64> {
    use std::collections::HashMap;
    type Map = std::sync::OnceLock<HashMap<String, f64>>;
    let masses: MassTerm = masses.into();
    static MAPS: [Map; 128] = [const { Map::new() }; 128];
    // Never the orbit's shape: a frame with it runs its tiles in one pass (`aux_chunks`).
    if !aux {
        return iter_constants(rn_bla, tier, walk, false, masses);
    }
    MAPS[usize::from(rn_bla)
        | (tier as usize) << 1
        | usize::from(walk) << 4
        | masses.index() << 5]
        .get_or_init(|| {
            let mut m = iter_constants(rn_bla, tier, walk, false, masses).clone();
            m.insert("CHUNK_AUX".to_string(), 1.0);
            m
        })
}

/// Which trap shapes a frame needs compiled in: the highest tier among its trap and the inside's own
/// as each is placed ([`fractadyne_core::coloring::TrapType::tier_for`]: a sine wave with harmonics
/// overlaid is the waves') while it accumulates the trap, else the base.
/// ⛔A pipeline built without a shape's tier measures it as the point (an overlaid sine wave as the
/// wave alone): every pipeline that iterates such a frame must ask this.
pub(crate) fn trap_tier(
    stats: fractadyne_core::coloring::StatSet,
    trap_type: u32,
    trap_place: fractadyne_core::coloring::TrapPlace,
    trap_in: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
) -> TrapTier {
    use fractadyne_core::coloring::{Stat, TrapType};
    if !stats.has(Stat::Trap) {
        return TrapTier::Base;
    }
    let tier = TrapType::from_gpu_id(trap_type).map_or(TrapTier::Base, |t| t.tier_for(trap_place));
    tier.max(trap_in.map_or(TrapTier::Base, |(t, p)| t.tier_for(p)))
}

/// [`fullscreen_pipeline`] with its own vertex stage (`vs_split_tiles`: a split refresh's tiles).
pub(crate) fn raster_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vs_entry: &str,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
) -> wgpu::RenderPipeline {
    raster_pipeline_c(
        device,
        shader,
        layout,
        vs_entry,
        fs_entry,
        formats,
        label,
        iter_constants(false, TrapTier::Base, false, false, false),
    )
}

/// [`raster_pipeline`] with its fragment stage specialized by `constants`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_pipeline_c(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vs_entry: &str,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
    constants: &std::collections::HashMap<String, f64>,
) -> wgpu::RenderPipeline {
    let targets: Vec<Option<wgpu::ColorTargetState>> = formats
        .iter()
        .map(|&format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })
        })
        .collect();
    // An iterate entry point on a device whose compiler fuses `two_prod`'s product gets the WGSL
    // product barrier (`fusion`, TODO PR-C2). Every module these entry points live in — the built-in
    // shader and the custom and strip modules made from it — declares `PRODUCT_BARRIER`.
    let with_barrier;
    let constants = if fs_entry.starts_with("fs_iterate") && fusion::product_barrier(device) {
        let mut c = constants.clone();
        c.insert("PRODUCT_BARRIER".to_string(), 1.0);
        with_barrier = c;
        &with_barrier
    } else {
        constants
    };
    // What makes this pipeline the same as an earlier one, so a slow repeat can be recognized
    // (`pipeline_compile::driver_cache_not_keeping`).
    let mut consts: Vec<String> = constants.iter().map(|(k, v)| format!("{k}={v}")).collect();
    consts.sort();
    let name = format!("{label} {fs_entry}");
    let shape = format!("{vs_entry} {} {formats:?}", consts.join(","));
    pipeline_compile::compiling_keyed(&name, &shape, || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs_entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs_entry),
            targets: &targets,
            compilation_options: wgpu::PipelineCompilationOptions { constants, ..Default::default() },
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    }))
}

/// The WGSL shader module (iterate + color passes). Created per call site — the live view builds it
/// once at init and each export builds it once; both are occasional, so the compile cost is
/// negligible and a single definition keeps the four former copies from drifting.
pub(crate) fn shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(0);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl().into()),
    })
}

/// The fixed module's WGSL, which [`shader_module`] compiles and a split iterate pipeline, a strip
/// module ([`strip`]) and a custom formula's module ([`custom`]) are cut from: `mandelbrot.wgsl`
/// with the coloring methods' and trap shapes' GPU numbers appended
/// (`fractadyne_core::coloring::wgsl_ids`, design/coloring-plan.md A10). Appended, not prepended,
/// so a compiler message's line numbers are the file's. The file alone does not compile: every
/// module must start from this text.
/// ⛔Without the period's walk (coloring plan D3): its four calls are blanked ([`without_period_walk`]),
/// every byte and line in its place. Only a frame whose inside is colored by the period iterates with
/// them ([`renderer_wgsl_walk`]): in every other module, behind the pipeline constant `PERIOD_WALK`
/// alone, the driver still compiled the walk's functions, ~20% of a cold compile (2026-12-06).
pub fn renderer_wgsl() -> &'static str {
    static SRC: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| without_period_walk(renderer_wgsl_walk()));
    SRC.as_str()
}

/// What ends each of the mirrors' and lenses' calls in `mandelbrot.wgsl` ([`renderer_wgsl_optics`]).
pub(crate) const OPTICS_MARK: &str = "// @@OPTICS";

/// The lines that open and close the mirrors' and lenses' functions in `mandelbrot.wgsl`: blanked whole,
/// these lines with them, outside their module ([`without_optics`]).
pub(crate) const OPTICS_BEGIN: &str = "// ==OPTICS_BEGIN";
pub(crate) const OPTICS_END: &str = "// ==OPTICS_END";

/// [`pipeline_compile::set_source`]'s key for the mirrors' module ([`OPTICS_MARK`]).
pub(crate) const OPTICS_SOURCE: u64 = 0x0d3_9e41_0d00_0002;

/// What ends each of the deep step's calls (`optics_delta`, `optics_delta_fe`), and the lines that open and
/// close its functions: blanked in the hop's module too ([`renderer_wgsl_hop`]). The calls' mark holds
/// [`OPTICS_MARK`], so they go with the rest outside the mirrors' modules.
pub(crate) const OPTICS_DEEP_MARK: &str = "// @@OPTICS_DEEP";
pub(crate) const OPTICS_DEEP_BEGIN: &str = "// ==OPTICS_DEEP_BEGIN";
pub(crate) const OPTICS_DEEP_END: &str = "// ==OPTICS_DEEP_END";

/// [`pipeline_compile::set_source`]'s key for the hop's module ([`renderer_wgsl_hop`]).
pub(crate) const HOP_SOURCE: u64 = 0x0d3_9e41_0d00_0003;

/// What ends each of the period's walk calls in `mandelbrot.wgsl` ([`without_period_walk`]).
pub(crate) const WALK_MARK: &str = "// @@PERIOD_WALK";

/// [`pipeline_compile::set_source`]'s key for the walk's module: not 0, the fixed module's, so a
/// pipeline of the same name and shape built from each is not read as a repeat of the other.
pub(crate) const WALK_SOURCE: u64 = 0x0d3_9e41_0d00_0001;

/// `src` with every line that holds [`WALK_MARK`] blanked: spaces for its bytes, its line end kept,
/// so a compiler message's line and the coloring hooks' byte offsets (`color_hook`) are unchanged.
pub(crate) fn without_period_walk(src: &str) -> String {
    without_marked(src, WALK_MARK)
}

/// `src` without the mirrors and lenses: their calls' lines blanked ([`OPTICS_MARK`]), and their functions,
/// every line from [`OPTICS_BEGIN`] to [`OPTICS_END`]; spaces for each line's bytes, its end kept, as
/// [`without_period_walk`].
pub(crate) fn without_optics(src: &str) -> String {
    without_block(src, OPTICS_MARK, OPTICS_BEGIN, OPTICS_END)
}

/// `src` without the mirrors' and lenses' deep step ([`OPTICS_DEEP_MARK`], from [`OPTICS_DEEP_BEGIN`] to
/// [`OPTICS_DEEP_END`]), as [`without_optics`].
pub(crate) fn without_optics_deep(src: &str) -> String {
    without_block(src, OPTICS_DEEP_MARK, OPTICS_DEEP_BEGIN, OPTICS_DEEP_END)
}

/// `src` with every line that holds `mark` blanked, and every line from one that holds `begin` to one
/// that holds `end`, as [`without_period_walk`].
fn without_block(src: &str, mark: &str, begin: &str, end: &str) -> String {
    let mut inside = false;
    src.split_inclusive('\n')
        .map(|line| {
            let opens = line.contains(begin);
            let blank = inside || opens || line.contains(mark);
            inside = (inside || opens) && !line.contains(end);
            if !blank {
                return line.to_string();
            }
            let body = line.trim_end_matches(['\r', '\n']);
            format!("{}{}", " ".repeat(body.len()), &line[body.len()..])
        })
        .collect()
}

/// `src` with every line that holds `mark` blanked, as [`without_period_walk`].
pub(crate) fn without_marked(src: &str, mark: &str) -> String {
    src.split_inclusive('\n')
        .map(|line| {
            if !line.contains(mark) {
                return line.to_string();
            }
            let body = line.trim_end_matches(['\r', '\n']);
            format!("{}{}", " ".repeat(body.len()), &line[body.len()..])
        })
        .collect()
}

/// The fixed module's WGSL with the period's walk calls (coloring plan D3): the text of
/// [`walk_shader_module`], which a frame whose inside is colored by the period iterates with, its
/// pipelines built with `PERIOD_WALK` ([`iter_constants`]). [`renderer_wgsl`] is this with them
/// blanked. The mirrors' and lenses' calls blanked too ([`renderer_wgsl_optics`]).
pub fn renderer_wgsl_walk() -> &'static str {
    static SRC: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| without_optics(renderer_wgsl_optics()));
    SRC.as_str()
}

/// The whole file: the mirrors' and lenses' calls (design/optics.md §13) and the period's walk's (behind
/// `PERIOD_WALK`: a frame with elements compiles its code too, which beside the deep step's is little).
/// The text of [`optics_shader_module`], which a frame with an active element iterates with.
pub fn renderer_wgsl_optics() -> &'static str {
    static SRC: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        // The interior palette's place in the LUT buffer (B5) between the file and the table's
        // block, which stays last (`coloring_ids_tests`).
        format!(
            "{}\n// Where the interior palette starts in the LUT buffer (`LUT_SLOT`, coloring plan B5).\nconst LUT2_BASE: u32 = {}u;\n{}",
            include_str!("mandelbrot.wgsl"),
            LUT_SLOT,
            fractadyne_core::coloring::wgsl_ids()
        )
    });
    SRC.as_str()
}

/// The mirrors' module without their deep step ([`without_optics_deep`]): the hop alone, the text of
/// [`hop_shader_module`], which a DIRECT frame with an active element iterates with ([`MassTerm::HOP`]).
/// Its perturbation loops leave the elements out, and no frame that runs them builds from it.
pub fn renderer_wgsl_hop() -> &'static str {
    static SRC: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| without_optics_deep(renderer_wgsl_optics()));
    SRC.as_str()
}

/// [`renderer_wgsl`], or with the period's walk ([`renderer_wgsl_walk`]) for `walk`, or with the mirrors and
/// lenses ([`renderer_wgsl_optics`], or [`renderer_wgsl_hop`]) for the masses' term `masses`.
pub(crate) fn renderer_wgsl_for(walk: bool, masses: MassTerm) -> &'static str {
    if masses.hop() {
        renderer_wgsl_hop()
    } else if masses.optics() {
        renderer_wgsl_optics()
    } else if walk {
        renderer_wgsl_walk()
    } else {
        renderer_wgsl()
    }
}

/// [`shader_module`] with the period's walk ([`renderer_wgsl_walk`]): the module of a period frame's
/// iterate and chunk pipelines alone, made where the first of them is built.
pub(crate) fn walk_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(WALK_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.period"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_walk().into()),
    })
}

/// [`shader_module`] with the mirrors and lenses ([`renderer_wgsl_optics`]): the module of a frame with an
/// active element's iterate and chunk pipelines alone.
pub(crate) fn optics_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(OPTICS_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.optics"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_optics().into()),
    })
}

/// [`shader_module`] with the mirrors' and lenses' hop alone ([`renderer_wgsl_hop`]): a direct frame with an
/// active element's.
pub(crate) fn hop_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(HOP_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.hop"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_hop().into()),
    })
}

/// The mirrors' module, or the hop's, for the masses' term `masses` (one that has elements).
pub(crate) fn optics_module_for(device: &wgpu::Device, masses: MassTerm) -> wgpu::ShaderModule {
    if masses.hop() {
        hop_shader_module(device)
    } else {
        optics_shader_module(device)
    }
}

/// [`shader_module`], or a custom formula's generated module ([`custom::build`]) when given. The
/// generated module keeps every entry point but the perturbation paths, so the color and resolve
/// pipelines build from it unchanged.
pub(crate) fn shader_module_for(
    device: &wgpu::Device,
    custom: Option<&custom::CustomShader>,
) -> wgpu::ShaderModule {
    match custom {
        None => shader_module(device),
        Some(c) => {
            pipeline_compile::set_source(c.key);
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("fractadyne.custom"),
                source: wgpu::ShaderSource::Wgsl((*c.source).into()),
            })
        }
    }
}

/// A fragment-visible uniform buffer at `binding` 0 — shared by both bind-group layouts.
fn uniform_bgl_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        // The vertex stage too: a split refresh's tile geometry (`vs_split_tiles`) reads the
        // resolution and the split from the iterate uniform.
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Bind-group layout for the **iterate** pass: uniforms (0) + the read-only reference/BLA orbit
/// storage buffer (1) + the event-counter atomics (2). Identical for the live view and every
/// export path.
pub(crate) fn iter_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.iter_bgl"),
        entries: &[
            uniform_bgl_entry(),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **color** pass: uniforms (0) + the iteration texture (1) + the aux
/// statistics texture (2) + the baked palette LUT (3). Identical for the live view and every
/// export path — and shared with the seed pass, which binds all four and reads only the textures.
pub(crate) fn color_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.color_bgl"),
        entries: &[
            uniform_bgl_entry(),
            tex_entry(1),
            tex_entry(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **scattered-gather** iterate pass: the pixel-coordinate list the
/// tiny gather texture indexes, at `@group(1) @binding(4)`.
///
/// ⚠It shares `@group(1)` with the chunk-state textures (bindings 0..2, plus 3 for mode 2) but
/// declares only binding 4, because a pipeline layout need cover only what its entry point reads —
/// `fs_iterate_gather` reads no state texture and no chunk entry point reads the coordinate list.
/// Group 0, which every iterate pipeline in the app shares (live view included), stays untouched.
pub(crate) fn gather_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.gather_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// May a resized iteration texture be SEEDED from the content it already holds, rather than
/// cleared? Only when that content is this same view at another size.
///
/// Seeding exists so a resolution change mid-settle refines in place instead of against black.
/// Across a VIEW change it instead copies another location into the texture the settle is about to
/// refine, and the tiles that follow overwrite only what they cover — so whatever they miss stays
/// on screen and is then folded into the progressive average at full weight as sample 0. Pure so
/// the test pins it; see [`ViewResources::content_stamp`] for the field report behind it.
pub(crate) fn seed_allowed(
    rendered: bool,
    tiled: bool,
    content_stamp: Option<u64>,
    content_foreign: bool,
    view_stamp: u64,
) -> bool {
    rendered && tiled && content_stamp == Some(view_stamp) && !content_foreign
}

/// The texture's provenance after a frame: which view its newest pixels were drawn at, and whether
/// anything older may still sit under them.
///
/// "Foreign" means pixels from ANOTHER VIEW may remain, not that the frame is unfinished — whether
/// a tiled settle has finished is the app's question and it already answers it with `tile_pending`.
/// Keeping the two apart is what lets a deep view accumulate at all: a cleared texture is blank,
/// not foreign, so the tiles that fill it stay clean and the app folds once its grid drains.
///
/// A FULL-frame pass rewrites every pixel, so nothing older survives it. A TILE rewrites only its
/// rect, so it inherits whatever it did not cover: blank or this same view stays clean, another
/// view stays foreign. A REPROJECTION is the previous view's pixels warped to fit this one — the
/// viewport is current, the pixels are not — so it is foreign by construction, which is exactly the
/// combination the viewport tripwire cannot see.
pub(crate) fn content_after_frame(
    prev_stamp: Option<u64>,
    prev_foreign: bool,
    view_stamp: u64,
    whole_frame: bool,
    reproject: bool,
) -> (Option<u64>, bool) {
    if reproject {
        return (Some(view_stamp), true);
    }
    if whole_frame {
        return (Some(view_stamp), false);
    }
    match prev_stamp {
        // Blank, or more of the same view: the tile exposes nothing that is not ours.
        None => (Some(view_stamp), prev_foreign),
        Some(s) if s == view_stamp => (prev_stamp, prev_foreign),
        // Another view is still under what this tile did not cover.
        Some(_) => (Some(view_stamp), true),
    }
}

/// W6: which view a texture's PIXELS wholly are after an iterate pass (`ViewResources::pixels_stamp`).
/// A full-frame pass (a chunk pass resolves the whole frame too) makes them wholly this view. A tile
/// rewrites only its rect: over this same view they stay wholly it; over blank or another view they
/// are mixed. A reprojection does not write them and is not a pass.
pub(crate) fn pixels_after_pass(prev: Option<u64>, view_stamp: u64, whole_frame: bool) -> Option<u64> {
    if whole_frame {
        Some(view_stamp)
    } else {
        prev.filter(|&s| s == view_stamp)
    }
}

/// Does the display serve the hold snapshot? Only while the app asks for it (`display_hold`), the app
/// verified it as a picture (`hold_verified`), and a snapshot exists whose pixels were the view the app
/// named for them (`stamp_ok`: `None` = no snapshot). Otherwise the display shows the live texture. The ONE
/// rule: the frame's gate (its uniforms and `hold_out`), the kept picture's inputs and `paint` all ask it.
/// ⛔`paint` and the kept picture asked only for a snapshot and `display_hold`, so a snapshot the app had
/// stopped verifying stayed on screen while the rest of the frame was set up for the live texture: stage 3's
/// reveal, which un-verifies the walk at rest's coarse value picture once the walk has converged, never
/// showed, and on PLUTO's RTX 3070 the coarse picture stood ~24 s after let-go (2026-12-02).
pub(crate) fn serves_hold(display_hold: bool, hold_verified: bool, stamp_ok: Option<bool>) -> bool {
    display_hold && hold_verified && stamp_ok == Some(true)
}

/// Does this pass resume a walk whose per-pixel state the view does not hold ([`ran_why::NO_STATE`])?
/// A walk's first pass starts at 0 and makes its own state; every later one, its empty tail too,
/// loads what the pass before it stored. `fits`: a state of this pass's size and kind is there.
pub(crate) fn resumes_without_state(range: Option<[u32; 2]>, fits: bool) -> bool {
    range.is_some_and(|[start, _]| start > 0) && !fits
}

#[cfg(test)]
#[path = "../tests/unit/content_stamp_tests.rs"]
mod content_stamp_tests;
#[cfg(test)]
#[path = "../tests/unit/resume_state_tests.rs"]
mod resume_state_tests;
#[cfg(test)]
#[path = "../tests/unit/hold_gate_tests.rs"]
mod hold_gate_tests;

/// Bind-group layout for the progressive-SSAA **accumulate** pass (`fs_accum`): the running-mean
/// uniform (0), this frame's freshly-shaded color (1), and the previous running average (2).
pub(crate) fn accum_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.accum_bgl"),
        entries: &[uniform_bgl_entry(), tex_entry(1), tex_entry(2)],
    })
}

/// Bind-group layout for the **present** pass (`fs_present`): the running-average texture to blit,
/// at binding 2 — the slot `fs_present` reuses from `fs_accum`'s `accum_prev`.
pub(crate) fn present_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.present_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// Bind-group layout for the iteration-range state inputs (`@group(1)` in the chunk/resolve
/// entries): the per-pixel state textures a resumable pass reads. `targets == 3` is the
/// direct/mode-0 layout — z (df32), dz (df32), and (iter, status, smit); `targets == 4` adds the
/// floatexp derivative exponent mode-2 chunking needs (see `chunking_mode2_available`). Bound
/// alongside the normal iterate group(0).
///
/// ⚠A pipeline layout may declare bindings its entry point never reads, but not the reverse — and
/// a bind GROUP must match its pipeline's layout exactly. So `fs_resolve` is compiled against both
/// widths (it reads bindings 0..2 either way) rather than the 4-target chunk state being rebound
/// through a narrower group.
pub(crate) fn state_bind_group_layout_n(device: &wgpu::Device, targets: u32) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..targets).map(tex_entry).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(if targets >= 4 { "fractadyne.state_bgl4" } else { "fractadyne.state_bgl" }),
        entries: &entries,
    })
}

/// The three-target layout (direct + mode-0 chunking) — what every existing caller wants.
pub(crate) fn state_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    state_bind_group_layout_n(device, 3)
}

/// One set of iteration-range state textures (z / dz / info, plus the mode-2 exponent target when
/// `targets == 4`), sized to the iteration grid. Written as render attachments by the chunk entry
/// points, read via `textureLoad` by the next chunk and by `fs_resolve` — the same
/// attachment+sampled ping-pong `seeded_resize` uses (no STORAGE_BINDING, so no extra device
/// features).
///
/// ⚠These are ping-ponged, so a set costs `W·H·16·targets·2` bytes: at 4K, 796 MB at three targets
/// and 1,062 MB at four. That is why mode 2 gets its own entry point instead of every mode paying
/// for a fourth target it never reads.
pub(crate) fn make_state_textures(
    device: &wgpu::Device,
    size: [u32; 2],
    targets: usize,
) -> Vec<wgpu::TextureView> {
    // ⭐⭐**THE HEIGHT IS ROUNDED UP TO EVEN, AND IT IS WORTH ~23×.** An ODD row count on these
    // attachments costs a fixed ~21 ms per chunk pass on this backend — measured with
    // `--chunk-sweep`'s parity axis at 320×275, 219 passes: **4601.9 ms unpadded → 199.3 ms
    // padded**, while its even twin 320×274 is ~200 ms either way. The penalty is
    // PER-PASS, not per-pixel: quadrupling `chunk_iters` (a quarter the passes) cut the odd total
    // ~4× while the worst single window stayed ~40 ms regardless of how much work it contained,
    // and the odd cost barely moved across a 16× span in AREA. That is the shape of a driver
    // fast-clear/compression path that an odd row count disqualifies, forcing every window to
    // clear and store these targets the slow way.
    //
    // ⭐Padding is safe BY CONSTRUCTION here, which is why it belongs in this helper rather than at
    // the call sites: these textures are only ever ping-pong STATE. Nothing resolves or reads them
    // back at their own size — the resolve pass renders into separate `w×h` targets and the
    // readback copies `w×h` — so the extra row/column is written and never observed. The image is
    // unchanged, which the bit-identity selftests and the F3 corpus both gate.
    //
    // ⚠This does NOT round the RENDER resolution. Rounding live resolutions to even would hide the
    // defect while leaving every other consumer of odd targets slow, which the TODO entry
    // explicitly forbids; this changes only the scratch attachments' allocation.
    // ⭐⭐**BOTH dimensions are padded to even, and WIDTH is worth the same ~200×.** Only HEIGHT
    // was padded originally (only height parity had been measured); the 2026-09-11 period-3 bulb
    // crawl ran a **1441-wide** render target and paid it. `--deviceloss-repro`'s parity axis at
    // the field geometry, 1003 floor windows: **1440×1102 = 4.5 ms/pass, 1441×1102 = 948 ms/pass,
    // 1442×1102 = 5.1 ms** — the odd-WIDTH penalty is the same driver fast-clear disqualification
    // as the odd-HEIGHT one. Padding width is safe for the same reason height is: the extra column
    // at x=w is written by the pad fragment but never read (the resolve reads only [0,w)).
    let size = state_texture_size(size);
    let mk = |label: &str| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    };
    const LABELS: [&str; 4] = [
        "fractadyne.state_z",
        "fractadyne.state_dz",
        "fractadyne.state_info",
        "fractadyne.state_exp",
    ];
    (0..targets.min(LABELS.len())).map(|i| mk(LABELS[i])).collect()
}

/// The size [`make_state_textures`] allocates for a `size` grid: both sides rounded up to even.
pub(crate) fn state_texture_size(size: [u32; 2]) -> [u32; 2] {
    [size[0].max(1).next_multiple_of(2), size[1].max(1).next_multiple_of(2)]
}

/// The bind group for one side of the ping-pong. `state.len()` must equal the `targets` the
/// layout was built with — 3 for direct/mode-0, 4 for mode 2.
pub(crate) fn make_state_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    state: &[wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = state
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.state_bg"),
        layout,
        entries: &entries,
    })
}

impl Renderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let shader = shader_module(device);
        let iter_bgl = iter_bind_group_layout(device);
        let color_bgl = color_bind_group_layout(device);

        let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.iter_layout"),
            bind_group_layouts: &[&iter_bgl],
            push_constant_ranges: &[],
        });
        let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.color_layout"),
            bind_group_layouts: &[&color_bgl],
            push_constant_ranges: &[],
        });

        // On OpenGL, two pipelines per iterate entry point, one per half of the module (`iter_split`).
        let split = iter_split::SplitModules::new(device, renderer_wgsl(), "fractadyne.shader");
        let iter_src = std::sync::Arc::new(IterSrc {
            shader: shader.clone(),
            split,
            layout: iter_layout.clone(),
            walk: std::sync::OnceLock::new(),
            optics: std::sync::OnceLock::new(),
            hop: std::sync::OnceLock::new(),
        });
        let (iter_pipeline, iter_split_pipeline) =
            iter_src.build(device, TrapTier::Base, false, false, false);
        let color = std::sync::Arc::new(ColorPair::new(
            device, shader.clone(), 0, color_layout.clone(), target_format, "fractadyne.color_pipeline",
        ));
        // Upscale-copy for a tiled settle's resize (see `MandelbrotParams::tile`). Shares the color
        // pass's layout: fs_seed reads only the two texture bindings.
        let seed_pipeline = fullscreen_pipeline(
            device, &shader, &color_layout, "fs_seed", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.seed_pipeline",
        );

        // Iteration-range tiling (see `MandelbrotParams::chunk_range`). The chunk pass writes three
        // Rgba32Float state attachments = 48 bytes/sample; only build the pipelines when the device
        // granted that limit (requested at creation; a lesser device leaves these `None` and the
        // caller clamps instead).
        let state_bgl = state_bind_group_layout(device);
        // Kept for the masses' chunk pass too (`masses_chunk`), built when first needed.
        let chunk_layout3 =
            (device.limits().max_color_attachment_bytes_per_sample >= 48).then(|| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.chunk_layout"),
                    bind_group_layouts: &[&iter_bgl, &state_bgl],
                    push_constant_ranges: &[],
                })
            });
        let (chunk_pipeline, resolve_pipeline) = match chunk_layout3.as_ref() {
            Some(chunk_layout) => (
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_iterate_chunk",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.chunk_pipeline",
                )),
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_resolve",
                    &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.resolve_pipeline",
                )),
            ),
            None => (None, None),
        };

        // Mode-2 (floatexp) chunking: the same pair over FOUR state targets = 64 bytes/sample.
        // Built whenever the device granted 64 even though `chunk_over` does not yet route mode 2
        // here — so naga validates `fs_iterate_chunk_fe` on every startup rather than the first
        // time a deep view happens to need it.
        let state_bgl4 = state_bind_group_layout_n(device, 4);
        // Kept for a trap walk's pairs too (`trap_walk`), built when first needed.
        let chunk_layout4 =
            (device.limits().max_color_attachment_bytes_per_sample >= 64).then(|| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.chunk_fe_layout"),
                    bind_group_layouts: &[&iter_bgl, &state_bgl4],
                    push_constant_ranges: &[],
                })
            });
        let (chunk_fe_pipeline, resolve_fe_pipeline) = match chunk_layout4.as_ref() {
            Some(chunk_layout) => (
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_iterate_chunk_fe",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.chunk_fe_pipeline",
                )),
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_resolve",
                    &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.resolve_fe_pipeline",
                )),
            ),
            None => (None, None),
        };

        // 4-byte constant source used to seed the escape-range MIN counter slot to u32::MAX via an
        // in-encoder copy each frame (the per-frame clear zeroes it, and a zero floor would make
        // the shader's atomicMin a no-op).
        let esc_min_seed = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractadyne.esc_min_seed"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&esc_min_seed, 0, &u32::MAX.to_le_bytes());

        // Progressive on-settle supersampling passes.
        let accum_bgl = accum_bind_group_layout(device);
        let present_bgl = present_bind_group_layout(device);
        let accum_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.accum_layout"),
            bind_group_layouts: &[&accum_bgl],
            push_constant_ranges: &[],
        });
        let present_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.present_layout"),
            bind_group_layouts: &[&present_bgl],
            push_constant_ranges: &[],
        });
        let accum_pipeline = fullscreen_pipeline(
            device, &shader, &accum_pl, "fs_accum", &[ITER_FORMAT], "fractadyne.accum_pipeline",
        );
        let present_pipeline = fullscreen_pipeline(
            device, &shader, &present_pl, "fs_present", &[target_format],
            "fractadyne.present_pipeline",
        );

        Self {
            iter_src,
            // (`from_fn`: `Default` is only for arrays of 32 or fewer.)
            iter_tiers: std::array::from_fn(|_| Default::default()),
            outline_warming: Default::default(),
            optics_warming: Default::default(),
            iter_pipeline,
            iter_split_pipeline,
            color,
            color_layout,
            hook: None,
            seed_pipeline,
            iter_bgl,
            color_bgl,
            chunk_pipeline,
            resolve_pipeline,
            state_bgl,
            chunk_fe_pipeline,
            resolve_fe_pipeline,
            state_bgl4,
            chunk_layout4,
            chunk_layout3,
            trap_walk: std::array::from_fn(|_| Default::default()),
            masses_chunk: Default::default(),
            esc_min_seed,
            accum_pipeline,
            present_pipeline,
            accum_bgl,
            present_bgl,
            target_format,
            views: std::collections::HashMap::new(),
            custom: None,
            life: None,
            lsystem: None,
        }
    }
}

impl ViewResources {
    fn new(
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        color_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let iter_uniform =
            uniform("fractadyne.iter_uniform", std::mem::size_of::<IterUniforms>() as u64);
        let color_uniform =
            uniform("fractadyne.color_uniform", std::mem::size_of::<ColorUniforms>() as u64);

        let orbit_cap = 1024u32;
        let orbit_buf = make_orbit_buffer(device, orbit_cap);
        let counters_buf = make_counters_buf(device);
        let iter_bg = make_iter_bg(device, iter_bgl, &iter_uniform, &orbit_buf, &counters_buf);

        let size = [1u32, 1u32];
        let tex_view = make_iter_texture(device, size);
        let aux_view = make_iter_texture(device, size);
        let lut_buf = make_lut_buffer(device);
        let color_bg =
            make_color_bg(device, color_bgl, &color_uniform, &lut_buf, &tex_view, &aux_view);

        Self {
            timing: (0..TIMER_RING).filter_map(|_| IterTiming::new(device)).collect(),
            live_timing: IterTiming::new(device),
            pass_clock: None,
            counter_read: CounterRead::new(device),
            last_tile: None,
            iter_uniform,
            color_uniform,
            iter_bg,
            orbit_buf,
            counters_buf,
            orbit_cap,
            lut_buf,
            color_bg,
            tex_view,
            aux_view,
            size,
            last_ss: 1,
            last_count_base: 0,
            last_cu: None,
            last_hook: None,
            writes: 0,
            rendered: false,
            last_orbit_id: u64::MAX,
            fold_cache: None,
            last_bla_ptr: 0,
            last_crit_ptr: 0,
            last_outline: (0, 0),
            last_drum_tables: (0, 0),
            last_iter_key: None,
            chunk_state: None,
            last_chunk: None,
            last_probe: 0,
            last_split: [0, 0],
            hold: None,
            accum: None,
            content_stamp: None,
            content_foreign: false,
            pixels_stamp: None,
            color_keep: None,
            color_sig_last: None,
            keep_shown: false,
            paint_px: std::sync::atomic::AtomicU64::new(0),
        }
    }

    fn resize(
        &mut self,
        device: &wgpu::Device,
        color_bgl: &wgpu::BindGroupLayout,
        size: [u32; 2],
    ) {
        self.tex_view = make_iter_texture(device, size);
        self.aux_view = make_iter_texture(device, size);
        self.color_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &self.tex_view, &self.aux_view,
        );
        self.size = size;
        self.last_iter_key = None;
        self.last_tile = None;
        self.chunk_state = None; // state textures are size-matched; a resized view restarts
        self.last_chunk = None;
        self.rendered = false; // the new texture is blank until re-iterated
        // Blank is not foreign: there is nothing under the next writes to bleed through.
        self.content_stamp = None;
        self.content_foreign = false;
        // …but blank is not a picture of any view.
        self.pixels_stamp = None;
    }

    /// Build (or resize) the progressive-SSAA accumulator at `size` display pixels: a `frame`
    /// target (surface format, the color pass writes here) + a ping-pong `avg` pair
    /// (`ITER_FORMAT`, the running average) + their bind groups. An existing accumulator of the
    /// right size is kept, so a running average survives the frames that render each sample.
    fn ensure_accum(
        &mut self,
        device: &wgpu::Device,
        accum_bgl: &wgpu::BindGroupLayout,
        present_bgl: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        size: [u32; 2],
    ) {
        if self.accum.as_ref().is_some_and(|a| a.size == size) {
            return;
        }
        let frame = make_target_texture(device, size, format);
        let avg = [
            make_target_texture(device, size, ITER_FORMAT),
            make_target_texture(device, size, ITER_FORMAT),
        ];
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractadyne.accum_uniform"),
            size: std::mem::size_of::<AccumU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tex = |v| wgpu::BindingResource::TextureView(v);
        // accum_bg[dst] folds into avg[dst], reading the uniform (0), the frame (1), avg[1-dst] (2).
        let accum_bg = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.accum_bg0"),
                layout: accum_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tex(&frame) },
                    wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[1]) },
                ],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.accum_bg1"),
                layout: accum_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tex(&frame) },
                    wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[0]) },
                ],
            }),
        ];
        // present_bg[i] binds avg[i] (2) for the blit-to-surface pass.
        let present_bg = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.present_bg0"),
                layout: present_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[0]) }],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.present_bg1"),
                layout: present_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[1]) }],
            }),
        ];
        self.accum = Some(AccumState {
            frame,
            ext: None,
            avg,
            accum_bg,
            present_bg,
            uniform,
            size,
            count: 0,
            latest: 0,
        });
    }

    /// Resize for a tiled settle: like [`resize`](Self::resize), but seed the new textures with a
    /// nearest-neighbor upscale of the old ones before any tile lands. The refine then happens in
    /// place — coarse everywhere, sharpening tile by tile — instead of against a black texture.
    /// `rendered` stays true: the seeded content is real (just coarse), so reprojection and the
    /// color pass may keep using it mid-grid.
    fn seeded_resize(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_bgl: &wgpu::BindGroupLayout,
        seed_pipeline: &wgpu::RenderPipeline,
        size: [u32; 2],
    ) {
        let old_tex = std::mem::replace(&mut self.tex_view, make_iter_texture(device, size));
        let old_aux = std::mem::replace(&mut self.aux_view, make_iter_texture(device, size));
        self.color_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &self.tex_view, &self.aux_view,
        );
        // fs_seed reads only the texture bindings; the uniform and LUT slots are filled to satisfy
        // the shared layout.
        let seed_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &old_tex, &old_aux,
        );
        {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fractadyne.seed_pass"),
                color_attachments: &[attach(&self.tex_view), attach(&self.aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(seed_pipeline);
            pass.set_bind_group(0, &seed_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        self.size = size;
        self.last_iter_key = None;
        self.last_tile = None;
        self.chunk_state = None; // state textures are size-matched; a resized view restarts
        self.last_chunk = None;
    }

    /// Install a frame rendered elsewhere (`MandelbrotParams::adopt`): draw its uploaded planes into
    /// this view's textures with the seed pipeline, the exact `textureLoad` copy (the live textures
    /// take no `COPY_DST`). The caller records the frame's key.
    fn adopt(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_bgl: &wgpu::BindGroupLayout,
        seed_pipeline: &wgpu::RenderPipeline,
        f: &AdoptFrame,
    ) {
        let size = [f.width, f.height];
        if size != self.size {
            self.resize(device, color_bgl, size);
        }
        let seed_bg = make_color_bg(device, color_bgl, &self.color_uniform, &self.lut_buf, &f.iter, &f.aux);
        {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fractadyne.adopt_pass"),
                color_attachments: &[attach(&self.tex_view), attach(&self.aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(seed_pipeline);
            pass.set_bind_group(0, &seed_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        // A whole frame replaces whatever walk was under way, its counts at its own base.
        self.chunk_state = None;
        self.last_chunk = None;
        self.last_count_base = f.count_base;
    }

    /// A hold snapshot that IS `f` (`MandelbrotParams::adopt_hold`): its planes bound for the color
    /// pass, as `hold_copy`'s copy is.
    fn hold_of(&self, device: &wgpu::Device, color_bgl: &wgpu::BindGroupLayout, f: &AdoptFrame) -> HoldState {
        let bg = make_color_bg(device, color_bgl, &self.color_uniform, &self.lut_buf, &f.iter, &f.aux);
        // A whole frame, checked on the worker and named by the app as it adopts it.
        HoldState { bg, size: [f.width, f.height], ss: f.ss, count_base: f.count_base, stamp_ok: true }
    }

    fn ensure_orbit_capacity(
        &mut self,
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        samples: u32,
    ) {
        if samples > self.orbit_cap {
            // ⚠CLAMP THE ROUNDING TO THE GRANT. `next_power_of_two` can overshoot the device's
            // `max_storage_buffer_binding_size`, and the entire-buffer bind then fails validation →
            // uncaptured error → panic. It happens to be safe on POWER-OF-TWO grants only, where the
            // app-side orbit-length cap (limit/16/9 − 4096) leaves the rounded size landing exactly
            // on the limit. Measured: at 128 MiB and 1 GiB the buffer is exactly the limit; at
            // 768 MiB it rounds to 1 GiB (33% over) and at 640 MiB likewise (60% over). Some
            // Intel/Mesa stacks do report non-power-of-two limits, so the coincidence is not a
            // guarantee. A clamp costs nothing and turns a hard crash into a bounded buffer — and
            // WGSL storage reads are bounds-checked, so the worst case downstream is wrong pixels
            // rather than undefined behavior (and the app-side cap should keep us short of it).
            let limit_slots =
                (device.limits().max_storage_buffer_binding_size as u64 / 16).max(1) as u32;
            self.orbit_cap = samples.next_power_of_two().min(limit_slots);
            self.orbit_buf = make_orbit_buffer(device, self.orbit_cap);
            self.iter_bg =
                make_iter_bg(device, iter_bgl, &self.iter_uniform, &self.orbit_buf, &self.counters_buf);
        }
    }
}

/// The `(center − reference)` offset as a df32 (double-single) pair — the reference-orbit
/// anchor for perturbation. Typed so the four packed `f32` limbs can't be transposed: the
/// hi/lo split happens once in [`RefOffset::from_df32`], and the packed GPU layout
/// `[re_hi, im_hi, re_lo, im_lo]` (what the shader reads as real `(.x,.z)` / imag `(.y,.w)`)
/// exists only inside [`RefOffset::to_array`], used at the `IterUniforms` boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefOffset {
    re_hi: f32,
    im_hi: f32,
    re_lo: f32,
    im_lo: f32,
}

impl RefOffset {
    /// All-zero offset — the direct (mode 1) path has no reference.
    pub const ZERO: RefOffset = RefOffset { re_hi: 0.0, im_hi: 0.0, re_lo: 0.0, im_lo: 0.0 };

    /// Pack the real/imag offset mantissas (already scaled by `2^-delta_exp`, so O(1)) as a df32
    /// pair, splitting each into hi/lo `f32` limbs. The one place the hi/lo split is authored.
    #[inline]
    pub fn from_df32(re: f64, im: f64) -> RefOffset {
        let re_hi = re as f32;
        let im_hi = im as f32;
        RefOffset {
            re_hi,
            im_hi,
            re_lo: (re - re_hi as f64) as f32,
            im_lo: (im - im_hi as f64) as f32,
        }
    }

    /// Lower to the packed GPU array `[re_hi, im_hi, re_lo, im_lo]` — the shader reads real from
    /// `(.x, .z)` and imag from `(.y, .w)`. Used ONLY at the `IterUniforms` (Pod) boundary.
    #[inline]
    pub fn to_array(self) -> [f32; 4] {
        [self.re_hi, self.im_hi, self.re_lo, self.im_lo]
    }
}

impl Default for RefOffset {
    fn default() -> Self {
        RefOffset::ZERO
    }
}

/// One supersampling sample rendered on another device (`design/multi-gpu-live.md` L2): the
/// color of a whole jittered frame as `fs_color` returns it (the export's `Rgba32Float` output),
/// `width × height` pixels of RGBA floats.
///
/// ⭐Floats, not bytes. A local sample reaches the average through this device's write into the
/// 8-bit `frame` target, and that write is the VENDOR's rounding, not `round(v · 255)`: on the RTX
/// 3080 (Vulkan) it lands one lower on 3% of a float ramp and never higher. Samples rounded on the
/// CPU folded half an LSB high in places, and the converged image read 1/255 brighter on 10% of its
/// pixels (2026-10-07). So this device writes the floats into a `frame`-format target itself, and
/// every sample in the average is rounded by the same hardware.
pub struct AccumSample {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<f32>,
}

/// The accumulator's slot for an [`AccumSample`]: the float upload, the `frame`-format target it is
/// written into (`write_bg` binds the upload for the present pipeline, whose blit IS that write),
/// and the fold bind groups (`bg[dst]` folds into `avg[dst]`, reading `avg[1 - dst]`, like
/// `AccumState::accum_bg`).
struct ExtSlot {
    upload: wgpu::Texture,
    frame: wgpu::TextureView,
    write_bg: wgpu::BindGroup,
    bg: [wgpu::BindGroup; 2],
}

/// How the color pass shades the inside of the set (coloring plan B5): the GPU's side of the view's
/// interior choice, on a live frame ([`MandelbrotParams`]) and an export ([`ExportRequest`]) alike.
/// ⭐The default is the method's own interior (`InteriorShading::Method`): a request built without a
/// choice renders as every request did before B5.
#[derive(Clone, Debug, PartialEq)]
pub struct InteriorShade {
    pub shading: fractadyne_core::coloring::InteriorShading,
    /// The interior palette, baked as the outside one is; `None`: the outside palette.
    pub lut: Option<Arc<Vec<[f32; 4]>>>,
    pub lut_smooth: bool,
    /// The interior's palette rate and offset: the trap's value × `cycle` + `offset`. Under the
    /// period (D3) the offset turns the period's colors along the palette.
    pub cycle: f32,
    pub offset: f32,
    /// How much the period's shading darkens its colors (D3), 0 (flat) to 1.
    pub period_strength: f32,
    /// The period's shading by the trap (D3): the window of v = −log2 of the trap's distance its
    /// lightness rises across, as `[lo, 1 / (hi − lo)]`.
    pub period_trap: [f32; 2],
}

impl Default for InteriorShade {
    fn default() -> Self {
        Self {
            shading: Default::default(),
            lut: None,
            lut_smooth: true,
            cycle: 1.0,
            offset: 0.0,
            period_strength: 1.0,
            period_trap: PERIOD_TRAP_WINDOW,
        }
    }
}

/// The period's trap shading's window where none was measured (D3, [`InteriorShade::period_trap`]):
/// v = −log2 of the trap's distance from 0 to 8, a point trap's from 1 to 1/256.
pub const PERIOD_TRAP_WINDOW: [f32; 2] = [0.0, 0.125];

/// The color uniform's interior words ([`ColorUniforms::interior_mode`] and the row after it, and
/// the period's strength).
#[derive(Clone, Copy)]
pub(crate) struct InteriorWords {
    pub(crate) mode: u32,
    pub(crate) lut2_len: u32,
    pub(crate) lut2_smooth: u32,
    pub(crate) cycle: f32,
    pub(crate) offset: f32,
    pub(crate) period_strength: f32,
    pub(crate) period_trap: [f32; 2],
}

impl InteriorShade {
    /// Upload the interior palette into `buf`'s second slot (when there is one) and give the
    /// uniform's interior words: every color pass that binds a LUT buffer goes through here.
    pub(crate) fn upload(&self, queue: &wgpu::Queue, buf: &wgpu::Buffer) -> InteriorWords {
        let (lut2_len, lut2_smooth) = write_lut2(queue, buf, self.lut.as_deref().map(|v| v.as_slice()), self.lut_smooth);
        let period_strength = if self.period_strength.is_finite() { self.period_strength.clamp(0.0, 1.0) } else { 0.0 };
        let period_trap = if self.period_trap.iter().all(|v| v.is_finite()) { self.period_trap } else { PERIOD_TRAP_WINDOW };
        InteriorWords {
            mode: self.shading.gpu_id(),
            lut2_len,
            lut2_smooth,
            cycle: self.cycle,
            offset: self.offset,
            period_strength,
            period_trap,
        }
    }
}

/// Per-frame data the app hands to the paint callback. The reference orbit is
/// precomputed (arbitrary precision) by the app and shared via `Arc`.
#[derive(Clone)]
pub struct MandelbrotParams {
    /// Sink for the live iterate pass's measured GPU time (milliseconds, as `f64::to_bits`). The app
    /// sizes deep floatexp frames against it; see [`IterTiming`]. `None` disables capture. Written a
    /// couple of frames after the pass it describes, and only for frames that actually re-iterate.
    pub iterate_ms: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the NOMINAL STEP COUNT of the pass `iterate_ms` timed, published in the same
    /// breath so the app never has to guess which dispatch a late reading belongs to.
    pub iterate_steps: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the [`MandelbrotParams::pass_frame`] of the pass `iterate_ms` timed, published
    /// with it: the app holds each reading against that frame's CPU-side completion window.
    pub iterate_frame: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the app-clock µs at which that pass's timer was armed (see `IterTiming::armed_us`).
    pub iterate_armed_us: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the [`Provenance`] of the pass `iterate_ms` timed (W6), published before the time.
    pub iterate_prov: Option<ProvenanceSink>,
    /// ⭐This pass is a LIVE REFRESH, whose own GPU time prices the ones after it (the app's
    /// `live_refresh_verdict`). The iterate timer above is one slot and times about one pass in
    /// three, so a lone probe usually went unpriced; a live pass is bracketed by its OWN timer
    /// whenever that one is idle — and when the iterate timer is idle too, the same ticks are
    /// copied into it, so the frame budget's readings lose nothing. Single passes only (a chunked
    /// pass is never live).
    pub live_timing: bool,
    /// How many timers of the iterate timer's ring ([`TIMER_RING`]) may be armed: 1 = one pass timed
    /// whenever the single timer is idle (about one pass in two at a pass a frame), up to every pass.
    pub timer_slots: u32,
    /// Sinks for the ring's EXTRA timers (`timer_slots` above 1): the time (ms, f64 bits), nominal
    /// steps and pass frame of a pass the first timer was too busy to time, published like
    /// `iterate_ms`'s (count and frame first). The app prices pin passes with them and feeds nothing
    /// else: every rate and budget it keeps was tuned on the first timer's cadence.
    pub extra_ms: Option<Arc<std::sync::atomic::AtomicU64>>,
    pub extra_steps: Option<Arc<std::sync::atomic::AtomicU64>>,
    pub extra_frame: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// That timer's sinks, published like `iterate_ms` / `iterate_steps` / `iterate_frame` (the
    /// count and frame before the time).
    pub live_ms: Option<Arc<std::sync::atomic::AtomicU64>>,
    pub live_steps: Option<Arc<std::sync::atomic::AtomicU64>>,
    pub live_frame: Option<Arc<std::sync::atomic::AtomicU64>>,
    pub live_prov: Option<ProvenanceSink>,
    /// `[passes, this pass]` of a SPLIT live refresh: a single pass (no chunk range, no tile) that
    /// renders only checkerboard set `split[1]` of `split[0]` sets of 16-texel tiles, over the
    /// texture's existing content (it loads rather than clears), so `split[0]` consecutive passes
    /// at one view compose the whole frame, each costing an even share of it. `split[0]` ≤ 1 = the
    /// whole frame, as always. Part of the re-render test, like `tile` and `chunk_range`: every
    /// pass of one split has the same view key.
    pub split: [u32; 2],
    /// The app's clock (µs), for the timing witness. `None` = no witness stamp and no extra poll.
    pub now_us: Option<fn() -> u64>,
    /// This dispatch's nominal cost (`px x ss^2 x iterations`; for a tile, the TILE's px). Handed
    /// to `IterTiming` when the pass is timed and handed back with the measurement.
    pub nominal_steps: u64,
    /// The diagnostic pass clock's sink (instrument `FRACTADYNE_PASS_CLOCK`, see [`PassClock`]):
    /// `Some` times every live iterate pass and publishes each here. `None` (the default) never
    /// creates the clock.
    pub pass_clock: Option<PassClockSink>,
    /// The app's frame index, echoed back on each pass-clock reading.
    pub pass_frame: u64,
    /// Sink for the live iterate pass's MAXITER FRACTION (capped pixels / iterated pixels, as
    /// `f64::to_bits`), published a couple of frames after a FULL-frame iterate. The app drains
    /// with `swap(u64::MAX)` (`u64::MAX` = no fresh reading). Feeds the adaptive iteration
    /// budget. `None` disables capture.
    pub maxiter_count: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the frame's escaped smooth-iteration RANGE: `(min_bits << 32) | max_bits` (f32
    /// bit patterns; `min_bits == 0xFFFFFFFF` = no escaped pixels). Drained with `swap(u64::MAX)`.
    /// Feeds the live palette auto-normalization. `None` disables capture.
    pub norm_range: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the local escape GRADIENT: `(Σ|Δ smooth-iter|×16) << 32 | (samples + 1)`. Feeds the
    /// live auto-normalization predicate — see `CTR_GRAD_SUM`.
    pub grad_range: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the log₂ histogram of the same per-pair steps — see [`CTR_GRAD_HIST`]. `None`
    /// disables capture.
    pub grad_hist: Option<GradHistSink>,
    /// Live sink for `(rebase + 1) << 32 | (bla_skip + 1)` — see `CounterRead::pump`.
    pub work_counters: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Live sink for the armed frame's step accounting ([`StepStats`]: loop trips executed and
    /// iterations advanced on the 1-in-64 grid), taken by the app's live-render panel.
    pub step_out: Option<StepSink>,
    /// Sink for the view signature of the frame that submitted the norm/gradient readings, echoed
    /// back with them. See `CounterRead::norm_sig` — this is what makes the live-normalization
    /// mapping attribute a late reading to the view it was MEASURED at rather than the view that
    /// happens to be on screen when it lands.
    pub norm_sig_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// This frame's live-normalization view signature, handed to the GPU side purely so it can be
    /// handed back with the reading. Opaque here: the app owns what it means.
    pub norm_sig: u64,
    /// Whether this frame's escape-range reading describes the whole picture going on screen: an
    /// unchunked pass, a displayed one-pass preview, or the pass that completes a chunked walk. A
    /// chunked frame's resolve commits the range of everything escaped SO FAR, so a mid-walk
    /// reading's top is only as high as the walk has reached. Handed back with the reading like
    /// `norm_sig`; the app decides it, because only the app knows where its walk ends and what it
    /// displays meanwhile.
    pub norm_complete: bool,
    /// Sink for the `norm_complete` of the frame that submitted the norm/gradient readings, stored
    /// before them exactly like `norm_sig_out`. `None` disables it.
    pub norm_complete_out: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// The base the frame's fine escape histogram is measured from ([`CTR_NORM_HIST`]): the app
    /// passes the bottom of the view's last escape-range reading. Handed back with the histogram.
    pub norm_base: f32,
    /// The count base the app asks this view's frames to store their counts at ([`CountBase`],
    /// coloring plan D2; [`live_count_base`] picks it from the view's escape-range readings). It
    /// takes effect only on a pass that rewrites the whole texture from scratch (no tile, no split,
    /// a chunked walk's first window), so a texture never holds counts at two bases; until then the
    /// texture keeps its own, and every pass colors a texture at the base it was stored at. 0 for
    /// a frame a base cannot apply to ([`Self::count_base_applies`]). Every reading handed back is
    /// of the counts themselves.
    pub count_base: u32,
    /// Sink for the fine escape histogram ([`NormHist`]) of the frame that submitted the
    /// norm/gradient readings, published with them. `None` disables it.
    pub norm_hist_out: Option<NormHistSink>,
    /// Sink for the orbit trap's palette window ([`trap_window`] of [`CTR_TRAP_HIST`]):
    /// `(lo_bits << 32) | hi_bits`, published only by a frame that counted trap values. Drained with
    /// `swap(u64::MAX)`. `None` disables it.
    pub trap_window_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the orbit trap's distribution ([`trap_quantiles`] of [`CTR_TRAP_HIST`], coloring
    /// plan C6c), published with `trap_window_out`'s window just before it. `None` disables it.
    pub trap_dist_out: Option<TrapDistSink>,
    /// Sink for the INSIDE's trap window ([`trap_window`] of [`CTR_TRAP_HIST_IN`] at
    /// [`INSIDE_WINDOW_QUANTILES`], C4), packed and drained as `trap_window_out`; published only by a
    /// frame that counted inside values. `None` disables it.
    pub inside_window_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Where this frame's iterate bins the statistics the layer's fit reads ([`CTR_STAT_HIST`]);
    /// lanes at `None` are not counted. Not in the iteration key: it changes no picture.
    pub stat_hist: StatHistRange,
    /// Sink for what those histograms read ([`StatReadings`]), with the range they were binned over;
    /// published by a frame that counted any. `None` disables it.
    pub stat_fit_out: Option<StatFitSink>,
    /// The fit the layer, the bump and the gloss draw their statistic about ([`StatFits`]); `None`
    /// lanes keep the fixed center and stretch.
    pub stat_fit: StatFits,
    /// Opaque identity of the RENDER this frame's pixels belong to (a pinned refresh's passes all
    /// carry the pin's tag; any other frame its own). Handed back with the frame's
    /// [`ContentReading`] so the app can tell which render a reading describes, the way
    /// `norm_sig` does for the palette readings.
    pub content_tag: u64,
    /// Sink for this frame's [`ContentReading`]. `None` disables it.
    pub content_out: Option<ContentSink>,
    /// This frame's VIEW identity, used to track which view the pixels in the iteration texture
    /// were drawn at — see `ViewResources::content_stamp`. Opaque here; the app owns what it means,
    /// and only equality matters. A texture resize seeds from the old content ONLY when this
    /// matches what that content was drawn at; across a view change it clears instead, so another
    /// location's pixels can never survive underneath the new one.
    pub view_stamp: u64,
    /// Where the GPU says a frame RAN an iterate pass (W6/U14): `pass_frame << 8 | ran_why bits`,
    /// stored when it records one. The app's dispatch stamp is a PLAN; this is what happened — the
    /// GPU's dedupe and its forced re-iterate on a new orbit can disagree with the plan.
    pub ran_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// This frame's [`Provenance`], as the app knows it (frame, view, res, ss, kind, walk, stamp, ask).
    /// Every reading armed this frame captures it, with the pass's own steps and shader count.
    pub provenance: Provenance,
    /// Sink for the view stamp this view's iteration texture is WHOLLY drawn at, or `u64::MAX`
    /// when older pixels may remain under the newest writes. The app reads it a frame later and
    /// refuses to start a progressive-supersampling average on anything but a clean match — the
    /// check that catches a ghost the frame flags and the viewport comparison both miss.
    pub content_stamp_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Tiled settle: `Some([x, y, w, h])` in BASE pixels renders only that sub-rect of the iteration
    /// texture this frame (scissored, `LoadOp::Load`), leaving the rest intact. The uniforms are
    /// identical to a full-frame render and the fragment coordinates are absolute in the texture, so
    /// a completed grid of tiles is exactly the frame ONE dispatch would have produced — just split
    /// into dispatches the GPU watchdog and the UI thread can tolerate. A zero-area rect is a "hold":
    /// render nothing, keep the texture (used when another view owns this frame's tile slot).
    /// `None` = the ordinary full-frame path, unchanged.
    pub tile: Option<[u32; 4]>,
    /// Iteration-range tiling (direct mode): `Some([start, end))` encodes ONE bounded resumable
    /// pass over that iteration range this frame (plus a resolve into the display G-buffer),
    /// carrying per-pixel state between frames in ping-pong textures — so an arbitrarily high
    /// explicit iteration count is honored across frames instead of running as a single
    /// watchdog-tripping dispatch. The APP owns the cursor: it advances `start` each frame while
    /// settled, and resets to 0 on interaction/view change. `start == 0` initializes from scratch.
    /// `None` = the ordinary single-pass iterate. Not combined with `tile` (full-frame only).
    pub chunk_range: Option<[u32; 2]>,
    /// Which chunk pass this is (0-based) — selects the ping-pong read/write sets. Pass k writes
    /// set `k % 2` and reads set `(k + 1) % 2` (pass 0 reads nothing).
    pub chunk_idx: u32,
    /// Budget-climb probe: a CHANGED value forces a re-iterate even under an unchanged key. The
    /// app bumps it on settled frames while the frame budget is unconverged, so measurements keep
    /// arriving and the budget can climb — without it, a view pinned at the resolution floor by a
    /// huge iteration count deadlocks (budget growth too small to change the resolution → key
    /// never changes → no dispatch → no measurement → budget frozen one step off the floor).
    pub probe_nonce: u32,
    /// Present-gating ("prefer detail", stage B). `hold_copy`: snapshot the CURRENT iteration
    /// G-buffer into the view's hold pair this frame (drawn via the seed pipeline — a copy), BEFORE
    /// any compose pass lands. `display_hold`: the color pass samples the HOLD pair instead of the
    /// live G-buffer (with this frame's uv transform), so a settle grid / chunk progression can
    /// compose into the live buffer invisibly; when the app drops the flag, the completed frame
    /// reveals whole. The compose paths themselves are untouched.
    pub hold_copy: bool,
    pub display_hold: bool,
    pub orbit: Arc<Vec<[f32; 4]>>,
    /// Changes whenever `orbit` changes — triggers a GPU re-upload.
    pub orbit_id: u64,
    pub orbit_len: u32,
    /// A Julia view's CRITICAL ORBIT (`W_0 = 0, W_{k+1} = W_k² + c` of the same map, packed as
    /// `orbit`), uploaded after the reference; empty = none, every Mandelbrot view (see
    /// [`crit_span`]). Built with the reference, so it changes with `orbit_id`.
    pub crit: Arc<Vec<[f32; 4]>>,
    /// BLA tree (flattened, 4 `[f32;4]` per node), uploaded right after the orbit. Empty when
    /// BLA is off. `bla_on = 1` activates the shader's BLA traversal (Mandelbrot mode 2).
    pub bla: Arc<Vec<[f32; 4]>>,
    pub bla_on: u32,
    /// With the masses' momentum (design/masses.md §17), the reference's velocity `V_0..`, one
    /// beside each orbit sample (core `reference_orbit_masses_vt`), uploaded where the BLA tree
    /// would go ([`Self::after_orbit`]): a frame with momentum has none. Empty otherwise. Built with
    /// the reference, so it changes with `orbit_id`.
    pub masses_v: Arc<Vec<[f32; 4]>>,
    /// The u-space BLA for `rn` ([`fractadyne_core::renorm_bla_gpu`]), uploaded after `bla` with
    /// the orbit (so it changes only with `orbit_id`); empty = plain u-steps.
    pub rn_bla: Arc<Vec<[f32; 4]>>,
    /// (view center − reference) *mantissa* (scaled by 2^-delta_exp), df32.
    pub ref_offset: RefOffset,
    /// Shared base-2 exponent of the δ mantissas (ref_offset and the per-texel step).
    pub delta_exp: i32,
    /// Series-approximation skip (0 = none) + order-3 coefficients (complex df32 mantissa ×
    /// 2^exp): the GPU seeds δz ≈ A·δc + B·δc² + C·δc³ and starts iterating at `sa_skip`.
    pub sa_skip: u32,
    pub sa_a: [f32; 4],
    pub sa_a_exp: i32,
    pub sa_b: [f32; 4],
    pub sa_b_exp: i32,
    pub sa_c: [f32; 4],
    pub sa_c_exp: i32,
    /// THE RENORMALIZED STEP for this reference and view ([`Renorm`]; default = off).
    pub rn: Renorm,
    /// View center df32 (re_hi, im_hi, re_lo, im_lo) — used by the direct path.
    pub center: [f32; 4],
    /// Julia parameter df32 (re_hi, im_hi, re_lo, im_lo).
    pub julia_c: [f32; 4],
    /// 0 = perturbation (deep), 1 = direct df32 (shallow, glitch-free).
    pub mode: u32,
    /// Escape-time formula id (see the shader's `fs_iterate`).
    pub formula: u32,
    /// A custom formula's generated module (`formula` = `fractadyne_core::formula::CUSTOM`, direct
    /// mode only); `None` for the built-ins. Its `key` joins the iterate key.
    pub custom: Option<Arc<custom::CustomShader>>,
    /// A coloring hook ([`color_hook`], coloring plan B10): the color pass colors every sample
    /// through it. `None` for the method's own colors.
    pub color_hook: Option<Arc<color_hook::ColorHook>>,
    /// The hook's parameters `p1`..`p4` (`ColorU.hook_p`); unread without a hook.
    pub hook_params: [f32; 4],
    /// The palette's Wrap (`Wrap::gpu_id`) and Steps (0: none), coloring plan C2.
    pub wrap: u32,
    pub steps: f32,
    /// The Smooth method's band texture and its strength (coloring plan E1): the statistic must be
    /// among the frame's (`orbit_stats`), and is read only under Smooth.
    pub band_texture: BandTexturing,
    /// The Smooth method's statistic layer (coloring plan E3): its statistic must be among the
    /// frame's (`orbit_stats`), and is read only under Smooth.
    pub stat_layer: StatLayering,
    /// The Smooth method's statistic bump (coloring plan E4): its statistic must be among the
    /// frame's (`orbit_stats`), and is read only under Smooth.
    pub stat_bump: StatBump,
    /// The Smooth method's gloss (coloring plan E5): its statistic must be among the frame's
    /// (`orbit_stats`), and is read only under Smooth, where the relief light draws its highlight.
    pub stat_gloss: StatGloss,
    /// The angle colorings (coloring plan D1): the final angle must be among the frame's
    /// statistics (`orbit_stats`) for them to show; off by default.
    pub angle: AngleColoring,
    /// Edge shading (coloring plan C3); off by default.
    pub edge: EdgeShade,
    /// Equipotential lines (coloring plan C10); off by default.
    pub grid: GridLines,
    /// The relief light's surface and highlight (coloring plan C5); the classic relief by default.
    pub relief: ReliefLight,
    /// A Life frame (design/automata.md): `Some` replaces the iterate pass with the Life universe's
    /// step and display passes, which write the same iteration texture the color pass reads.
    pub life: Option<Arc<life::LifeFrame>>,
    /// An L-system frame (design/lsystems.md): `Some` replaces the iterate pass with the segment
    /// pass, which writes the same iteration texture the color pass reads.
    pub lsystem: Option<Arc<lsystem::LSystemFrame>>,
    /// 0 = Mandelbrot mode (z0=0, c=pixel), 1 = Julia mode (z0=pixel, c=const).
    pub julia: u32,
    /// Complex span *mantissa* (`span · 2^-delta_exp`, O(1)) — see [`fractadyne_core::GpuScale`].
    pub span_mantissa: fractadyne_core::SpanMantissa,
    pub max_iter: u32,
    pub cycle: f32,
    pub offset: f32,
    /// Palette-range mapping: 0 = linear (`cycle`/`offset` alone), 1 = log about `norm_lo`.
    /// Defaults to 0, so every existing caller keeps the classic affine mapping untouched.
    pub norm_mode: u32,
    pub norm_lo: f32,
    /// A dissolve from the map this frame's replaces ([`PaletteFade`]); none by default.
    pub palette_fade: PaletteFade,
    /// The map's histogram equalization ([`Equalize`], coloring plan C6); none by default.
    pub equalize: Option<Equalize>,
    /// Analytic palette anti-aliasing ([`PaletteAa`]): box-filter the palette over each pixel's
    /// phase footprint (`palette_box` in the shader) so a steep escape field stops aliasing into
    /// speckle. `Off` = point sample (the classic behavior).
    pub aa_palette: PaletteAa,
    /// Which progressive supersampling sample this frame is (0 = a plain frame): its palette
    /// footprint shrinks as more samples share the pixel ([`aa_scale`]).
    pub aa_sample: u32,
    /// The baked palette: `LUT_SIZE` display-space RGBA entries, entry `i` holding the gradient at
    /// `(i + 0.5) / len`. Produced by `fractadyne_color::segment::Gradient::bake`, which is the
    /// only thing in the tree that knows what a stop, a blend function or a `.map` band is.
    pub lut: Arc<Vec<[f32; 4]>>,
    /// `false` = nearest-fetch the LUT (hard bands — Fractint `.map` semantics), `true` =
    /// interpolate between entries. See `Lut::smooth`.
    pub lut_smooth: bool,
    /// Slope/relief lighting from the distance-estimate normal.
    pub light: u32,
    pub light_angle: f32,
    pub light_height: f32,
    /// Distance-estimate glow (contour bands; `de_phase` animates them).
    pub de_on: u32,
    pub de_strength: f32,
    pub de_width: f32,
    pub de_phase: f32,
    /// The coloring method's GPU id (`fractadyne_core::coloring::ColorMethod::gpu_id`): what the
    /// color pass shows.
    pub color_method: u32,
    /// The orbit statistics the iteration accumulates (coloring plan B2). The iteration takes this
    /// and whatever `color_method` reads ([`iter_stats`]), so a frame never shows a statistic it
    /// did not accumulate.
    pub orbit_stats: fractadyne_core::coloring::StatSet,
    pub stripe_freq: f32,
    /// Stripe average over the tail only: an exponentially-weighted mean over the last
    /// `stripe_tail_len` iterations (bias-corrected, so a short orbit reads exactly like the plain
    /// mean; decayed exactly across BLA-skipped spans) instead of the whole orbit. At extreme depth
    /// every pixel's orbit shadows the reference for all but its last few hundred iterates, so the
    /// full-orbit mean is one color for the whole view; the window keeps the contrast.
    pub stripe_tail: bool,
    pub stripe_tail_len: u32,
    /// The orbit's shape's kind (coloring plan F3), read while the frame accumulates it. The tail
    /// window above is then the shape's (a frame holds the stripe or the shape, never both).
    pub shape_kind: fractadyne_core::coloring::ShapeKind,
    pub trap_type: u32,
    /// Where the trap sits, turned and sized (coloring plan F4), as its shape uses it
    /// (`TrapPlace::for_shape`); the default is the unit shape at the origin.
    pub trap_place: fractadyne_core::coloring::TrapPlace,
    /// The inside's own trap (`fractadyne_core::coloring::Trap::inside`): an interior pixel's
    /// trap lane measures from it. `None`: from the trap above.
    pub trap_in: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
    /// The view's trap outline (coloring plan F4, part 4), when a trap of the frame measures from it.
    pub outline: Option<std::sync::Arc<OutlineGpu>>,
    /// The trap's tail in iterations (`fractadyne_core::coloring::Trap::tail`, F4 part 5), the trap's
    /// and the inside's: every hit ages by its distance from the orbit's end. 0: off.
    pub trap_tail: u32,
    /// Color-pass box-filter taps per axis (≥1). >1 anti-aliases an upscaled iteration
    /// texture (set when the work-budget reduced its resolution below the display).
    pub aa_filter: u32,
    /// Color for in-set (non-escaping) pixels (rgb + unused). Lets binary/duotone modes
    /// pick the interior color; defaults to near-black.
    pub interior_col: [f32; 4],
    /// What else may color them (coloring plan B5); the default, the method's own interior.
    pub interior: InteriorShade,
    pub resolution: [u32; 2],
    /// The panel this view fills, in physical pixels: `resolution` before a motion frame shrinks
    /// it. The color pass reads the stored per-texel distance estimate per PANEL pixel from it, so
    /// the Distance colors and the glow stay put while the motion resolution and the anti-aliasing
    /// change. `[0, 0]` = the same as `resolution` (every caller but the live view).
    pub display_res: [u32; 2],
    pub ss: u32,
    /// Pan reprojection: 1 = don't re-iterate, just translate the frozen iteration texture by
    /// `uv_offset` (used while dragging so the detailed image slides with the cursor and only
    /// the newly-exposed edge is blank until the view settles).
    pub reproject: u32,
    pub uv_offset: [f32; 2],
    /// Reprojection scale about the view center: 1.0 = pan only; <1.0 = the view has zoomed in
    /// since the frozen frame, so the held detail is magnified to follow the zoom.
    pub uv_scale: f32,
    /// A held frame's turn against the view, `(cos, sin)` of its angle less the view's
    /// (design/view-rotation.md): the view's screen offset is turned by it into the held frame's,
    /// before the scale. `[0, 0]`: no turn.
    pub uv_turn: [f32; 2],
    /// Spotlight vignette (guided tours); `on == 0` disables it.
    pub vignette: Vignette,
    /// Which on-screen panel this is (distinct GPU resources per id).
    pub view_id: u32,
    /// Sub-pixel jitter of the sampling grid, in fractions of a pixel, added to
    /// `IterUniforms.px_offset`. `[0, 0]` = the classic pixel-center sample. Used by progressive
    /// on-settle supersampling to place each accumulated sample at a different sub-pixel position.
    pub jitter: [f32; 2],
    /// The view's rotation, degrees, positive turning the picture counterclockwise on the screen
    /// (`fractadyne_core::Viewport::rotation`, design/view-rotation.md). 0: unturned.
    pub rotation: f64,
    /// The cycle a Julia view's inside settles onto, for an inside colored by its basins (D4), or
    /// the parameter plane's ([`Basin::plane`]); `None` otherwise.
    pub basin: Option<Basin>,
    /// The early stop for a Julia view's inside (coloring plan D4 point 3): its cycle point and the
    /// radius within which an orbit is settled ([`cycle_stop_row`]); `None`, every inside pixel runs
    /// to the limit. Not in the iteration key: it changes no picture.
    pub cycle_stop: Option<[f64; 3]>,
    /// The masses that pull, push or swirl the orbits (design/masses.md): `None` or none active,
    /// the fractal's own step, bit for bit ([`MandelbrotParams::masses_pipelines`], [`mass_rows`]).
    /// Direct mode only for now (design step 4 brings the perturbation modes). Part of the
    /// iteration key: every setting changes the picture.
    pub masses: Option<fractadyne_core::masses::Masses>,
    /// Progressive-supersampling accumulation (deep-zoom despeckle), all `false` = off / classic
    /// live behavior. `accum_present`: display the running AVERAGE (from the accumulator) instead
    /// of this frame's color. `accum_commit`: fold this frame's (complete, jittered) color into
    /// the average and advance the sample count. `accum_reset`: clear the average + count before
    /// folding (sample 0, or a view change).
    pub accum_present: bool,
    pub accum_commit: bool,
    pub accum_reset: bool,
    /// Keep the colored picture while its inputs hold still (`ViewResources::color_keep`). The live
    /// view sets it; `false` (the default) colors every frame, as every frame was before.
    pub color_keep: bool,
    /// A sample rendered on another device, to fold into the running average this frame (it is
    /// complete by construction: no tile, chunk or reprojection state of this frame applies). The
    /// app attaches one only on a frame that does not also `accum_commit` — the two folds would
    /// share the accumulator's weight uniform within one submission.
    pub accum_external: Option<Arc<AccumSample>>,
    /// The app's number for the chunk walk this frame's pass belongs to; nonzero asks a mode-2
    /// chunk pass that iterates something to count the pixels it leaves running. The count comes
    /// back in [`ContentReading::running`] stamped with this number ([`ContentReading::walk`]), so
    /// the app can tell it from another walk's (a new walk starts with every pixel running). 0 =
    /// no count.
    pub chunk_walk: u64,
    /// A mode-2 chunk pass with this > 0 stops each pixel after that many executed steps instead
    /// of at its window's end: the export's STEP-BOUNDED passes (`IterUniforms::tail`), which a
    /// worker GPU's walks run (`LiveTwin::walk`). Its pixels then stop at different iterations, so
    /// the window, which shows a walk's every pass, never sets it. 0 = off.
    pub step_cap: u32,
    /// The accumulator's own sample count, stored after every fold: what the average really holds,
    /// for the app to check against what it counted.
    pub accum_folds: Option<Arc<std::sync::atomic::AtomicU32>>,
    /// A whole frame rendered on another device ([`LiveTwin`], design/multi-gpu-live.md L3), installed
    /// before anything else this frame:
    /// - into the LIVE G-buffer (`adopt_hold` false). Of exactly these params (it fits this frame's
    ///   texture and the frame is neither reprojected nor held) it stands in for the iterate and is
    ///   recorded at this frame's key, so the frames after it at the same view do not render it
    ///   again. Of another view (a motion refresh) it is what this frame's reprojection shows, and
    ///   the next real frame renders over it; it is installed before `hold_copy`, so a snapshot
    ///   taken this frame is of it.
    /// - into the HOLD snapshot (`adopt_hold` true, with `display_hold`): it replaces what the
    ///   display serves while a walk composes underneath, which it does not touch.
    pub adopt: Option<Arc<AdoptFrame>>,
    pub adopt_hold: bool,
    /// W6: the stamp a frame adopted into the LIVE G-buffer of another view is wholly drawn at — an
    /// opaque identity the app names for it (`ContentTrack::live_stamp`); 0 = unnamed (mixed).
    pub adopt_stamp: u64,
    /// W6 (U42): the view the app believes the live texture's pixels wholly are as this frame begins —
    /// what its transform will display a snapshot taken this frame from. `hold_copy` records whether
    /// they are (`ViewResources::pixels_stamp`). 0 = unknown, never matched.
    pub hold_stamp: u64,
    /// W6 (U59): the app's content verdict on the hold snapshot it asks the display to serve
    /// (`ContentTrack::hold_verified`). The display gate serves no snapshot without it.
    pub hold_verified: bool,
    /// Sink for the view the iteration texture's pixels wholly are after this frame
    /// (`ViewResources::pixels_stamp`; `u64::MAX` = blank or mixed). Read by the app a frame later.
    pub pixels_stamp_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for what the display gate did: `pass_frame << 8 | hold_why` bits.
    pub hold_out: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// Sink for the timer ring's states after this frame, for the app's live-render panel: two
    /// bits a slot, slot `k` at bits `2k..2k+2` (0 idle, 1 recorded, 2 mapping, 3 ready).
    pub timer_states_out: Option<Arc<std::sync::atomic::AtomicU32>>,
}

/// A frame that asks for nothing: no sinks, no reference, the direct mode, one sample a pixel, no
/// tile, chunk, split, hold, reprojection or accumulation. What a Life frame starts from (it sets
/// the coloring, the size and `life`); the escape-time frames set every field themselves.
impl MandelbrotParams {
    /// The key a frame re-iterates on: everything the iteration's output depends on. `size` is
    /// the texture's, `life` and `lsystem` the display keys of those renderers (0 otherwise).
    /// `(offset, lo, fade offset, fade lo)` for a texture whose counts are stored `base` below
    /// their value (coloring plan D2, [`count_rebased_map`]): the Smooth method's palette map and
    /// its dissolve's rewritten about it. Any other method reads no count and keeps its words.
    fn count_map_words(&self, base: u32) -> (f32, f32, f32, f32) {
        let f = &self.palette_fade;
        if base == 0 || self.color_method != fractadyne_core::coloring::ColorMethod::Smooth.gpu_id() {
            return (self.offset, self.norm_lo, f.offset, f.lo);
        }
        let eq = |e: Option<&Equalize>| e.is_some_and(|e| e.share > 0.0 && e.sweeps > 0.0);
        let (o, lo) = count_rebased_map(self.norm_mode, eq(self.equalize.as_ref()), self.cycle, self.offset, self.norm_lo, self.wrap, base);
        let (fo, flo) = count_rebased_map(f.mode, eq(f.equalize.as_ref()), f.cycle, f.offset, f.lo, self.wrap, base);
        (o, lo, fo, flo)
    }

    /// Whether this frame's counts may be stored less a base (coloring plan D2), as
    /// [`ExportRequest::count_base_applies`] says for an export: the Smooth method, a built-in
    /// escape-time formula, no coloring hook. Otherwise the base asked for is 0.
    pub fn count_base_applies(&self) -> bool {
        self.color_method == fractadyne_core::coloring::ColorMethod::Smooth.gpu_id()
            && self.custom.is_none()
            && self.color_hook.is_none()
            && self.formula != fractadyne_core::formula::NEWTON
    }

    fn iter_key(&self, size: [u32; 2], life: u64, lsystem: u64) -> IterKey {
        use fractadyne_core::coloring::Stat;
        let orbit_stats = self.iter_stats();
        let stripe = orbit_stats.has(Stat::Stripe);
        // The tail window is the lane statistic's: the stripe's or the shape's.
        let shape = orbit_stats.has(Stat::Shape);
        IterKey {
            ref_offset: self.ref_offset,
            center: self.center,
            julia_c: self.julia_c,
            span_mantissa: self.span_mantissa,
            max_iter: self.max_iter,
            size,
            orbit_id: self.orbit_id,
            mode: self.mode,
            formula: self.formula,
            custom: self.custom.as_ref().map_or(0, |c| c.picture),
            julia: self.julia,
            delta_exp: self.delta_exp,
            orbit_stats: orbit_stats.bits(),
            stripe_freq: if stripe { self.stripe_freq } else { 0.0 },
            stripe_tail: (stripe || shape) && self.stripe_tail,
            stripe_tail_len: if stripe || shape {
                self.stripe_tail_len
            } else {
                0
            },
            shape_kind: if shape { self.shape_kind.gpu_id() } else { 0 },
            trap_type: if orbit_stats.has(Stat::Trap) { self.trap_type } else { 0 },
            trap_place: if orbit_stats.has(Stat::Trap) {
                self.trap_place.bits(
                    fractadyne_core::coloring::TrapType::from_gpu_id(self.trap_type)
                        .unwrap_or_default(),
                )
            } else {
                [0; 11]
            },
            trap_in: self.trap_in.filter(|_| orbit_stats.has(Stat::Trap)).map(|(s, p)| (s.gpu_id(), p.bits(s))),
            outline: self.outline.as_ref().filter(|_| orbit_stats.has(Stat::Trap)).map_or(0, |o| o.key),
            trap_tail: if orbit_stats.has(Stat::Trap) { self.trap_tail } else { 0 },
            sa_skip: self.sa_skip,
            bla_on: self.bla_on,
            jitter: self.jitter,
            rotation: fractadyne_core::rotation_bits(self.rotation),
            basin: {
                let (a, k) = basin_rows(self.basin.as_ref());
                [a.map(f32::to_bits), k.map(f32::to_bits)]
            },
            walk: self.interior.shading.walks(),
            life,
            lsystem,
            masses: self.masses.as_ref().map_or(0, fractadyne_core::masses::Masses::key),
        }
    }

    /// `K` of the u-space tree, or 0 when there is none for this orbit (see [`rn_bla_k`]).
    fn rn_bla_k(&self) -> u32 {
        rn_bla_k(self.rn.len, self.orbit_len, self.rn_bla.len())
    }

    /// What goes right after the orbit in the reference buffer: the masses' momentum's `V` samples
    /// when there are any (design/masses.md §17: a frame with momentum takes no tree), else the BLA
    /// tree (empty without one). The shader reads either at `orbit_len`.
    fn after_orbit(&self) -> &[[f32; 4]] {
        if self.masses_v.is_empty() {
            self.bla.as_slice()
        } else {
            self.masses_v.as_slice()
        }
    }

    /// Where this frame's critical orbit sits in its view's reference buffer ([`crit_span`]), for a
    /// buffer of at most `limit_slots` samples.
    /// Where the trap outline starts in the reference buffer: after the orbit, its trees and a Julia
    /// view's critical orbit (only without trees, right after the orbit), all as uploaded.
    fn outline_base(&self) -> usize {
        let limit_slots = u64::MAX;
        let rn_bla = if self.rn_bla_k() > 0 {
            self.rn_bla.len()
        } else {
            0
        };
        self.orbit.len()
            + self.after_orbit().len()
            + rn_bla
            + self.crit_span(limit_slots)[1] as usize
    }

    /// The modes of this frame's round drums with two modes ([`drum_table_modes`]).
    fn drum_table_modes(&self) -> [Option<([u32; 2], [u32; 2])>; 2] {
        drum_table_modes(
            self.trap_type,
            self.trap_place,
            self.trap_in,
            self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
        )
    }

    /// Where their radial tables start in the reference buffer: after the outline, last.
    fn drum_tables_base(&self) -> usize {
        self.outline_base() + self.outline.as_deref().map_or(0, |o| o.data.len())
    }

    fn crit_span(&self, limit_slots: u64) -> [u32; 2] {
        let rn_bla = if self.rn_bla_k() > 0 {
            self.rn_bla.len()
        } else {
            0
        };
        crit_span(
            self.julia,
            self.orbit.len(),
            self.after_orbit().len() + rn_bla,
            self.crit.len(),
            limit_slots,
        )
    }

    /// The renormalized step's uniform, pointing at the u-space tree uploaded after the BLA tree
    /// (as `ExportRequest::rn_uniform` does).
    fn rn_uniform(&self) -> Renorm {
        let mut rn = self.rn;
        let k = self.rn_bla_k();
        rn.bla_k = k;
        rn.bla_off = if k > 0 {
            1 + (self.orbit.len() + self.after_orbit().len())
                .saturating_sub(self.orbit_len as usize) as u32
        } else {
            0
        };
        rn
    }

    /// The [`Provenance`] a reading armed this frame captures: the app's, completed with the pass's
    /// own frame, nominal steps and shader iteration count.
    fn armed_provenance(&self) -> Provenance {
        Provenance {
            frame: self.pass_frame,
            pass_steps: self.nominal_steps,
            shader_iter: self.max_iter,
            ..self.provenance
        }
    }
}

impl Default for MandelbrotParams {
    fn default() -> Self {
        MandelbrotParams {
            iterate_ms: None,
            iterate_steps: None,
            iterate_frame: None,
            iterate_armed_us: None,
            iterate_prov: None,
            live_timing: false,
            timer_slots: 1,
            extra_ms: None,
            extra_steps: None,
            extra_frame: None,
            live_ms: None,
            live_steps: None,
            live_frame: None,
            live_prov: None,
            split: [1, 0],
            now_us: None,
            nominal_steps: 0,
            pass_clock: None,
            pass_frame: 0,
            maxiter_count: None,
            norm_range: None,
            grad_range: None,
            grad_hist: None,
            work_counters: None,
            step_out: None,
            norm_sig_out: None,
            norm_sig: 0,
            norm_complete: true,
            norm_complete_out: None,
            norm_base: 0.0,
            count_base: 0,
            norm_hist_out: None,
            trap_window_out: None,
            trap_dist_out: None,
            inside_window_out: None,
            stat_hist: StatHistRange::default(),
            stat_fit_out: None,
            stat_fit: StatFits::default(),
            content_tag: 0,
            content_out: None,
            view_stamp: 0,
            provenance: Provenance::default(),
            ran_out: None,
            content_stamp_out: None,
            adopt_stamp: 0,
            hold_stamp: 0,
            hold_verified: false,
            pixels_stamp_out: None,
            hold_out: None,
            timer_states_out: None,
            tile: None,
            chunk_range: None,
            chunk_idx: 0,
            probe_nonce: 0,
            hold_copy: false,
            display_hold: false,
            orbit: Arc::new(Vec::new()),
            orbit_id: 0,
            orbit_len: 0,
            crit: Arc::new(Vec::new()),
            bla: Arc::new(Vec::new()),
            masses_v: Arc::new(Vec::new()),
            bla_on: 0,
            rn_bla: Arc::new(Vec::new()),
            ref_offset: RefOffset::ZERO,
            delta_exp: 0,
            sa_skip: 0,
            sa_a: [0.0; 4],
            sa_a_exp: 0,
            sa_b: [0.0; 4],
            sa_b_exp: 0,
            sa_c: [0.0; 4],
            sa_c_exp: 0,
            rn: Renorm::default(),
            center: [0.0; 4],
            julia_c: [0.0; 4],
            mode: 1,
            formula: 0,
            custom: None,
            color_hook: None,
            hook_params: [0.0; 4],
            wrap: 0,
            steps: 0.0,
            band_texture: Default::default(),
            stat_layer: Default::default(),
            stat_bump: Default::default(),
            stat_gloss: Default::default(),
            angle: AngleColoring::default(),
            edge: EdgeShade::default(),
            grid: GridLines::default(),
            relief: ReliefLight::default(),
            life: None,
            lsystem: None,
            julia: 0,
            span_mantissa: fractadyne_core::SpanMantissa::new(4.0, 4.0),
            max_iter: 1,
            cycle: 1.0,
            offset: 0.0,
            norm_mode: 0,
            norm_lo: 0.0,
            palette_fade: PaletteFade::default(),
            equalize: None,
            aa_palette: PaletteAa::Off,
            aa_sample: 0,
            lut: Arc::new(Vec::new()),
            lut_smooth: true,
            light: 0,
            light_angle: 0.0,
            light_height: 0.0,
            de_on: 0,
            de_strength: 0.0,
            de_width: 0.0,
            de_phase: 0.0,
            color_method: fractadyne_core::coloring::ColorMethod::Smooth.gpu_id(),
            orbit_stats: fractadyne_core::coloring::StatSet::NONE,
            stripe_freq: 0.0,
            stripe_tail: false,
            stripe_tail_len: 1,
            shape_kind: fractadyne_core::coloring::ShapeKind::default(),
            trap_type: fractadyne_core::coloring::TrapType::Point.gpu_id(),
            trap_place: fractadyne_core::coloring::TrapPlace::DEFAULT,
            trap_in: None,
            outline: None,
            trap_tail: 0,
            aa_filter: 1,
            interior_col: [0.0, 0.0, 0.0, 1.0],
            interior: InteriorShade::default(),
            resolution: [1, 1],
            display_res: [0, 0],
            ss: 1,
            reproject: 0,
            uv_offset: [0.0, 0.0],
            uv_scale: 1.0,
            uv_turn: [0.0, 0.0],
            vignette: Vignette::default(),
            view_id: 0,
            jitter: [0.0, 0.0],
            rotation: 0.0,
            basin: None,
            cycle_stop: None,
            masses: None,
            accum_present: false,
            accum_commit: false,
            accum_reset: false,
            color_keep: false,
            accum_external: None,
            accum_folds: None,
            chunk_walk: 0,
            step_cap: 0,
            adopt: None,
            adopt_hold: false,
        }
    }
}

/// The iterate uniform's `aux_on` word: bit 0 = accumulate orbit statistics as the orbit runs
/// (`StatSet::accumulates`: not for the final angle alone, which the shader writes at escape from
/// `orbit_stats`' bit without any per-iteration work, coloring plan B8), bit 1 = stripe
/// average over an exponential tail window, bits 2-22 = that window's length in iterations
/// (clamped to `1..=2^20`), bits 23-25 = the orbit's shape's kind (`shape_kind`, coloring plan F3;
/// the tail is the shape's when it is accumulated; bit 25 since the modulus, the fifth kind). One
/// word, so the uniform layout — bound by every iterate pipeline — did not have to move.
pub fn aux_on_word(aux: bool, stripe_tail: bool, stripe_tail_len: u32, shape_kind: u32) -> u32 {
    (aux as u32)
        | ((stripe_tail as u32) << 1)
        | (stripe_tail_len.clamp(1, 1 << 20) << 2)
        | ((shape_kind & 7) << 23)
}

/// What a frame's iteration accumulates: the statistics asked for (`orbit_stats`) and the one the
/// method with GPU number `method` reads, so a frame never shows a statistic it did not accumulate,
/// whichever of the two a caller set (coloring plan B2). Every iteration-side rule in this crate
/// (the uniform, `aux_on`, the iteration key, the chunked walk, the twin's readback) asks this.
pub fn iter_stats(orbit_stats: fractadyne_core::coloring::StatSet, method: u32) -> fractadyne_core::coloring::StatSet {
    let shown = fractadyne_core::coloring::ColorMethod::from_gpu_id(method).map_or(fractadyne_core::coloring::StatSet::NONE, |m| m.orbit_stats());
    // The orbit's shape and the stripe share a lane (coloring plan F3).
    orbit_stats.union(shown).lanes_resolved()
}

impl MandelbrotParams {
    /// What this frame's iteration accumulates ([`iter_stats`]).
    pub fn iter_stats(&self) -> fractadyne_core::coloring::StatSet {
        iter_stats(self.orbit_stats, self.color_method)
    }
    /// Which trap shapes this frame's iterate pipeline needs compiled in ([`trap_tier`]).
    pub fn trap_tier(&self) -> TrapTier {
        trap_tier(self.iter_stats(), self.trap_type, self.trap_place, self.trap_in)
    }
    /// Whether this frame's iterate pipeline needs the period's walk compiled in (`PERIOD_WALK`,
    /// coloring plan D3): its inside colored by the period, or by the parameter plane's basins (D4
    /// point 4, from each pixel's own cycle), on the fixed module (a custom formula has no period;
    /// its inside keeps one color, as without the walk).
    pub fn period_walk(&self) -> bool {
        self.walks_period() && self.custom.is_none()
    }
    /// Whether this frame's iterate pipeline needs the orbit's shape compiled in (`SHAPE`, coloring
    /// plan F3): it accumulates the shape.
    pub fn shape_pipelines(&self) -> bool {
        self.iter_stats()
            .has(fractadyne_core::coloring::Stat::Shape)
    }
    /// Whether this frame's iterate pipeline needs the masses' term compiled in (`MASSES`,
    /// design/masses.md): it has a mass that moves an orbit, on the fixed module (a custom formula
    /// writes its own step).
    pub fn masses_pipelines(&self) -> bool {
        self.masses.as_ref().is_some_and(fractadyne_core::masses::Masses::active) && self.custom.is_none()
    }
    /// Which of the masses' terms this frame's pipelines compile in ([`MassTerm`]).
    pub fn mass_term(&self) -> MassTerm {
        MassTerm::of(self.masses.as_ref(), self.custom.is_some(), self.mode)
    }
    /// ⭐Whether a live chunked walk of this frame carries its trap between passes (the live half of
    /// the trap windows, 2026-12-08, local plan trap-windows-2026-12-03 stage 2): an export's rule
    /// ([`ExportRequest::trap_chunks`]: the trap the only statistic accumulated as the orbit runs, not
    /// with its tail, not a custom formula's, not the inside's own trap with the basins), on the fixed
    /// module without the period's walk (a frame whose inside is colored by the period keeps its one
    /// pass a tile, as before). Its passes run through four state targets in every mode, the trap's
    /// running values in the fourth (`CHUNK_AUX`), and `fs_resolve_aux` writes its aux lane as the
    /// single pass does. Such a frame was one dispatch a tile over every iteration, one pixel's chain
    /// bounding it whatever the tile's area: ~1.4 s at 100,000 iterations of an outline's worst scan.
    /// ⛔ONLY A FRAME THAT DRAWS THE OUTLINE (`outline`): any other shape costs at most a few plain
    /// steps a step (`trap_shape_steps`), so its tiles stay as short as before, and its tiles show the
    /// picture as they finish, where a walk's trap lane is one flat color until the walk resolves. On
    /// PLUTO's RTX 3070 a point trap at 1e8x walked from the df32 band's opening budget in 18 passes and
    /// was still flat at the UI walk's 3 s cap, where main drew it in 17 tiles (dev.65 and dev.67 against
    /// dev.66, twice each, 2026-12-08).
    pub fn trap_walks(&self) -> bool {
        self.iter_stats().accumulates_trap_alone()
            && self.outline.is_some()
            && self.trap_tail == 0
            && self.custom.is_none()
            && !(self.trap_in.is_some() && self.basin.is_some())
            && !self.period_walk()
    }
    /// What one of this frame's steps costs in plain steps ([`trap_step_weight`]): 1 unless it
    /// measures a trap or has masses ([`masses_step_weight`]: their extra joins the traps').
    pub fn trap_step_weight(&self) -> f64 {
        use fractadyne_core::coloring::TrapType;
        let longest = self.outline.as_deref().map_or(0, |o| o.longest);
        let outside = self
            .iter_stats()
            .has(fractadyne_core::coloring::Stat::Trap)
            .then(|| {
                let shape = TrapType::from_gpu_id(self.trap_type).unwrap_or_default();
                trap_steps(shape, self.trap_place, longest)
            });
        let inside = self
            .trap_in
            .map(|(shape, place)| trap_steps(shape, place, longest));
        let masses = if self.masses_pipelines() {
            masses_step_weight(self.mode, self.masses.as_ref()) - 1.0
        } else {
            0.0
        };
        trap_step_weight(self.mode, outside.into_iter().chain(inside)) + masses
    }
    /// Whether an interior pixel's period is found (the walk after its repeat, the aux lanes it
    /// fills): the period's inside (D3), or the parameter plane's basins (D4 point 4).
    pub fn walks_period(&self) -> bool {
        self.interior.shading.walks() || self.basin.is_some_and(|b| b.plane)
    }
    /// Whether its custom formula's settled orbits write their lanes ([`settled_lanes`]).
    pub fn settled_lanes(&self) -> bool {
        settled_lanes(self.custom.as_deref(), self.interior.shading)
    }
    /// Whether this frame's color pass needs Binary decomposition and the rays compiled in
    /// ([`angle_lines`], of the words its uniforms get).
    fn angle_lines(&self) -> bool {
        angle_lines(self.angle.gpu_binary(), self.grid.gpu_on())
    }
}

impl CallbackTrait for MandelbrotParams {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let r = match resources.get_mut::<Renderer>() {
            Some(r) => r,
            None => return Vec::new(),
        };

        // Ensure this panel's resources exist, then borrow shared layouts/pipeline
        // (disjoint fields) alongside the per-view resources.
        if !r.views.contains_key(&self.view_id) {
            let vr = ViewResources::new(device, &r.iter_bgl, &r.color_bgl);
            r.views.insert(self.view_id, vr);
        }
        // A custom formula iterates through its own module's pipelines (everything else is shared).
        if let Some(c) = self.custom.as_deref() {
            if r.custom.as_ref().map(|p| p.key) != Some(c.key) {
                r.custom = Some(CustomPipelines::new(device, &r.iter_bgl, &r.state_bgl, &r.state_bgl4, c));
            }
        }
        // A coloring hook colors through its own pipeline (the app normally prepared it already).
        if let Some(h) = self.color_hook.as_deref() {
            if r.hook.as_ref().map(|p| p.key) != Some(h.key) {
                r.hook = Some(HookPipeline::new(device, &r.color_layout, r.target_format, h));
            }
        }
        let hook_key = self.color_hook.as_ref().map(|h| h.key);
        // A Life frame steps and draws through the Life renderer, built on first use — where the
        // device runs compute shaders; elsewhere the frame says so and draws nothing new.
        if let Some(f) = self.life.as_deref() {
            if r.life.is_none() {
                if life::life_available(device) {
                    r.life = Some(life::LifeRenderer::new(device, &r.iter_bgl));
                } else if let Ok(mut s) = f.status.lock() {
                    s.available = false;
                    s.load_id = f.load_id;
                }
            }
        }
        if self.lsystem.is_some() && r.lsystem.is_none() {
            r.lsystem = Some(lsystem::LSystemRenderer::new(device, &r.iter_bgl));
        }
        let life_r = &mut r.life;
        let lsystem_r = &mut r.lsystem;
        let iter_bgl = &r.iter_bgl;
        let color_bgl = &r.color_bgl;
        // A frame that draws a trap shape above the base takes the pipelines of its tier, and one
        // whose inside is colored by the period those with its walk.
        let tier = self.trap_tier();
        let walk = self.period_walk();
        let shape = self.shape_pipelines();
        // And one with masses, those with their term (design/masses.md), and with the mirrors and
        // lenses' too where it has an active element (design/optics.md §13).
        let masses = self.mass_term();
        let (iter_pipeline, iter_split_pipeline) = match (self.custom.as_ref(), r.custom.as_ref()) {
            (Some(_), Some(p)) => p.iter_pair(device, tier, shape),
            // The half for this frame's mode, when split; the uniforms below carry the same `mode`.
            _ => {
                let (a, b) = if tier != TrapTier::Base || walk || shape || masses.on() {
                    // Built before this callback by the app (`prepare_trap_shapes_now`), so this build
                    // is the fallback for a caller that did not ask.
                    let x = r.iter_tiers[iter_slot(tier, walk, shape, masses)].get_or_init(|| {
                        build_trap_shapes(
                            device,
                            &r.iter_src,
                            "the paint callback",
                            tier,
                            walk,
                            shape,
                            masses,
                        )
                    });
                    (&x.0, &x.1)
                } else {
                    (&r.iter_pipeline, &r.iter_split_pipeline)
                };
                (a.for_mode(self.mode), b.for_mode(self.mode))
            }
        };
        let seed_pipeline = &r.seed_pipeline;
        // Mode 2 (floatexp) chunks through its OWN four-target pipelines; every other mode uses
        // the three-target pair. Resolved once here so the chunk block below stays mode-agnostic —
        // and note the fallback is the same one a 48-byte device already takes: if the mode-2 pair
        // is `None`, `chunk` resolves to `None` and this dispatch is clamped instead of split.
        // A custom formula chunks through its own module's pairs; the fixed module's would read
        // formula id 1000 and iterate the Mandelbrot step.
        // ⭐A trap frame's walk ([`MandelbrotParams::trap_walks`]): its own four-target pair in every
        // mode, the trap's running values in the fourth target. Built before this callback by the app
        // (`prepare_trap_walk_now`) or a worker, so this build is the fallback; a device without the
        // four targets has none, and the dispatch is clamped as a 48-byte device's is.
        let trap_walk = self.chunk_range.is_some() && self.trap_walks();
        let fe_walk = self.mode == 2;
        let trap_pair = if trap_walk {
            r.chunk_layout4.as_ref().map(|l| {
                r.trap_walk[trap_walk_slot(tier, fe_walk, masses)].get_or_init(|| {
                    build_trap_walk(
                        device,
                        r.iter_src.chunk_module(device, masses),
                        l,
                        tier,
                        fe_walk,
                        masses,
                        "the paint callback",
                    )
                })
            })
        } else {
            None
        };
        // ⭐…and a walk with masses but no trap, their term's own chunk pass (design/masses.md §14),
        // built by the app (`prepare_masses_chunk_now`) before this callback, so this build is the
        // fallback. Its resolve is the plain one.
        let masses_chunk = if self.chunk_range.is_some() && !trap_walk && masses.on() {
            let layout = if fe_walk {
                r.chunk_layout4.as_ref()
            } else {
                r.chunk_layout3.as_ref()
            };
            layout.map(|l| {
                r.masses_chunk[masses_chunk_slot(fe_walk, masses)].get_or_init(|| {
                    build_masses_chunk(
                        device,
                        r.iter_src.chunk_module(device, masses),
                        l,
                        fe_walk,
                        masses,
                        "the paint callback",
                    )
                })
            })
        } else {
            None
        };
        // ⭐…and a walk of a frame whose passes cannot carry its statistics (any accumulated as the
        // orbit runs, but the trap's alone in a frame `trap_walks` takes) has no chunk pipelines: its
        // dispatch is clamped, as on a device without the state targets, rather than resolved without
        // its lanes (`AUX_NONE`: one flat color, as the twin's frames were, 2026-11-18). The app asks
        // the same rule (`walk_carries_stats`) and never sends one; this says so once if it does.
        let walk_refused =
            self.chunk_range.is_some() && !trap_walk && self.iter_stats().accumulates();
        if walk_refused && !WALK_REFUSED_SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "[fd-gpu] a walk was asked of a frame whose passes cannot carry its statistics ({}): its pass is clamped",
                self.iter_stats()
            );
        }
        let (chunk_pipeline, resolve_pipeline, state_bgl, chunk_targets) =
            match (self.custom.as_ref(), r.custom.as_ref()) {
                _ if walk_refused => (None, None, &r.state_bgl, 3usize),
                _ if trap_walk => (
                    trap_pair.map(|p| &p.0),
                    trap_pair.map(|p| &p.1),
                    &r.state_bgl4,
                    4usize,
                ),
                (Some(_), Some(p)) if self.mode == 2 => {
                    let pair = p.chunk_fe.as_ref();
                    (
                        pair.map(|c| &c.0),
                        pair.map(|c| &c.1),
                        &r.state_bgl4,
                        4usize,
                    )
                }
                (Some(_), Some(p)) => {
                    let pair = p.chunk.as_ref();
                    (pair.map(|c| &c.0), pair.map(|c| &c.1), &r.state_bgl, 3usize)
                }
                // With masses: their chunk pass, or none (the dispatch clamped) where the device has
                // no layout for it; never the plain pass, which would iterate without their term.
                _ if masses.on() && fe_walk => (
                    masses_chunk,
                    r.resolve_fe_pipeline.as_ref(),
                    &r.state_bgl4,
                    4usize,
                ),
                _ if masses.on() => (
                    masses_chunk,
                    r.resolve_pipeline.as_ref(),
                    &r.state_bgl,
                    3usize,
                ),
                _ if self.mode == 2 => (
                    r.chunk_fe_pipeline.as_ref(),
                    r.resolve_fe_pipeline.as_ref(),
                    &r.state_bgl4,
                    4usize,
                ),
                _ => (
                    r.chunk_pipeline.as_ref(),
                    r.resolve_pipeline.as_ref(),
                    &r.state_bgl,
                    3usize,
                ),
            };
        let esc_min_seed = &r.esc_min_seed;
        // Progressive-SSAA passes (disjoint fields, borrowed alongside the per-view resources).
        // Field by field (not `color_pair_for`): `r` is borrowed in parts here. Binary decomposition
        // and the rays only in the twin that has them compiled in (`angle_lines`), built here the
        // first time if the start-up's worker has not (`warm_color_lines`).
        let lines = self.angle_lines();
        let color_pipeline = match (&r.hook, hook_key) {
            (Some(h), Some(k)) if h.key == k => h.pair.get(device, lines, "the paint callback"),
            _ => r.color.get(device, lines, "the paint callback"),
        };
        let accum_pipeline = &r.accum_pipeline;
        let present_pipeline = &r.present_pipeline;
        let accum_bgl = &r.accum_bgl;
        let present_bgl = &r.present_bgl;
        let accum_format = r.target_format;
        let view = r.views.get_mut(&self.view_id).unwrap();

        // Drain any timestamp readback armed on an earlier frame before this frame may re-arm it:
        // every timer of the ring moves on; the first publishes into the iterate sinks as it always
        // did, and the oldest finished extra into its own — one each a frame, since the app drains
        // one of each a frame (a second would overwrite the first unread).
        if view.timing.iter().any(|t| t.state == TimingState::Mapping) {
            let _ = device.poll(wgpu::Maintain::Poll);
        }
        for t in view.timing.iter_mut() {
            t.advance();
        }
        if let Some(t) = view.timing.first_mut() {
            t.publish(
                queue,
                self.iterate_ms.as_ref(),
                self.iterate_steps.as_ref(),
                self.iterate_frame.as_ref(),
                self.iterate_armed_us.as_ref(),
                self.iterate_prov.as_ref(),
            );
        }
        if let Some(t) = view.timing.iter_mut().skip(1).filter(|t| t.state == TimingState::Ready).min_by_key(|t| t.frame) {
            t.publish(queue, self.extra_ms.as_ref(), self.extra_steps.as_ref(), self.extra_frame.as_ref(), None, None);
        }
        if let Some(t) = view.live_timing.as_mut() {
            t.pump(
                device,
                queue,
                self.live_ms.as_ref(),
                self.live_steps.as_ref(),
                self.live_frame.as_ref(),
                None,
                self.live_prov.as_ref(),
            );
        }
        if self.pass_clock.is_some() && view.pass_clock.is_none() {
            view.pass_clock = PassClock::new(device);
        }
        if let Some(c) = view.pass_clock.as_mut() {
            c.pump(device, queue, self.pass_clock.as_ref());
        }
        // Same for the event-counter readback (adaptive iteration budget + live-normalize feedback).
        view.counter_read.pump(
            device,
            self.maxiter_count.as_ref(),
            self.norm_range.as_ref(),
            self.grad_range.as_ref(),
            self.grad_hist.as_ref(),
            self.work_counters.as_ref(),
            self.norm_sig_out.as_ref(),
            self.norm_complete_out.as_ref(),
            self.content_out.as_ref(),
            self.step_out.as_ref(),
            self.norm_hist_out.as_ref(),
            self.trap_window_out.as_ref(),
            self.trap_dist_out.as_ref(),
            self.inside_window_out.as_ref(),
            self.stat_fit_out.as_ref(),
        );

        // The offscreen iteration texture is (resolution × ss). It must not exceed
        // the device's max 2D texture dimension (e.g. 8192) or wgpu fatally errors —
        // this happens on large/maximized windows. Drop supersampling first (keeps
        // native resolution), then clamp the base as a last resort.
        let max_dim = device.limits().max_texture_dimension_2d;
        let base = [
            self.resolution[0].clamp(1, max_dim),
            self.resolution[1].clamp(1, max_dim),
        ];
        let mut ss = self.ss.max(1);
        while ss > 1
            && (base[0].saturating_mul(ss) > max_dim || base[1].saturating_mul(ss) > max_dim)
        {
            ss -= 1;
        }
        let size = [(base[0] * ss).min(max_dim), (base[1] * ss).min(max_dim)];
        // Life: load / step / download now (the stepper submits its own work and waits for its
        // read-backs), and key the display on what it will draw.
        let life_key = match (self.life.as_deref(), life_r.as_mut()) {
            (Some(f), Some(l)) => l.update(device, queue, f, size, ss),
            _ => 0,
        };
        let lsystem_key = match (self.lsystem.as_deref(), lsystem_r.as_mut()) {
            (Some(f), Some(l)) => l.update(device, queue, f, size, ss),
            _ => 0,
        };
        let lsystem_on = self.lsystem.is_some() && lsystem_r.is_some();
        // Life or an L-system: a class whose picture is not an iterate (no iterate timers).
        let life_on = (self.life.is_some() && life_r.is_some()) || lsystem_on;
        // A zero-area tile is a "hold" frame (another view owns this frame's tile slot): render
        // nothing, keep the texture exactly as it is — like a reprojection with no translation.
        let hold = self.tile.is_some_and(|t| t[2] == 0 || t[3] == 0);
        // A frame from another device for the LIVE G-buffer (`adopt`), installed first: of these
        // very params it stands in for the iterate (`adopted`, recorded at this frame's key
        // below); of another view it is simply what the texture now holds — this frame's
        // reprojection shows it, a snapshot taken below copies it, and the next real frame renders
        // over it.
        let mut adopted = false;
        if let Some(f) = self.adopt.as_deref().filter(|_| !self.adopt_hold) {
            let exact = self.reproject != 1 && !hold && f.fits(size, ss);
            f.stage(encoder);
            view.adopt(device, encoder, color_bgl, seed_pipeline, f);
            if exact {
                adopted = true;
            } else {
                view.last_iter_key = None;
                view.last_tile = None;
                view.last_ss = f.ss;
                view.rendered = true;
                view.writes += 1;
                // Another view's pixels: nothing may seed from them or average over them.
                view.content_stamp = None;
                view.content_foreign = true;
                // …yet wholly ONE view's, the one the app names for it (`adopt_stamp`).
                view.pixels_stamp = (self.adopt_stamp != 0).then_some(self.adopt_stamp);
            }
        }
        // Pan reprojection: keep the frozen iteration texture (only valid once something has
        // been rendered into it). Skip the resize so the texture isn't cleared, and color it
        // with the ss it was built at.
        let reproject = self.reproject == 1 && view.rendered;
        // Present-gating ("prefer detail" stage B): snapshot the current — complete — frame into
        // the hold pair BEFORE any compose pass lands this frame. A seed-pipeline draw is the
        // copy (the seeded_resize idiom; at equal size it is 1:1), so no texture-usage changes.
        // The compose passes below then rebuild the LIVE buffer invisibly while the color pass
        // serves the hold; when the app drops `display_hold`, the finished frame reveals whole.
        //
        // ⛔⭐⭐**BEFORE THE RESIZE, NOT AFTER IT.** This block used to sit below the resize, and a
        // pinned refresh that starts at a different resolution from the texture — the motion
        // resolution ladder changes it every second or so on a deep dive — resized the texture
        // first, which CLEARS it (the content stamp never matches mid-dive, so it cannot seed),
        // and then snapshotted the cleared texture: a black hold, served for the whole walk.
        // Lined up frame by frame against a user's recording (2026-09-20, 2^584 at 4×), that was
        // the black half of "the screen flashes and goes to a flat color". The snapshot is of
        // the frame that WAS there, at its own size (`HoldState::size` carries it, and the color
        // pass fits the hold by its own size), so it does not care what size the live texture is
        // about to become.
        if self.hold_copy && view.rendered {
            let ht = make_iter_texture(device, view.size);
            let ha = make_iter_texture(device, view.size);
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.hold_copy"),
                    color_attachments: &[attach(&ht), attach(&ha)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(seed_pipeline);
                pass.set_bind_group(0, &view.color_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            let bg = make_color_bg(device, color_bgl, &view.color_uniform, &view.lut_buf, &ht, &ha);
            // ⭐W6 (U42): the snapshot is of the pixels as they are — the app's transform displays
            // it from the view the app believes they are (`hold_stamp`); record whether they are.
            let stamp_ok = self.hold_stamp != 0 && view.pixels_stamp == Some(self.hold_stamp);
            view.hold = Some(HoldState { bg, size: view.size, ss: view.last_ss.max(1), count_base: view.last_count_base, stamp_ok });
        }
        // …or for the HOLD (`adopt_hold`): it becomes what the display serves, over any snapshot.
        if let Some(f) = self.adopt.as_deref().filter(|_| self.adopt_hold && self.display_hold) {
            f.stage(encoder);
            view.hold = Some(view.hold_of(device, color_bgl, f));
        }
        if !reproject && !hold && !adopted && size != view.size {
            // ⛔**THE SEED MAY ONLY CARRY THIS VIEW'S OWN PIXELS.** Seeding exists so a resolution
            // change mid-settle refines in place instead of against black, which is right when the
            // content is this view at another size. Across a VIEW change it instead copies another
            // location into the texture the settle is about to refine, and the tiles that follow
            // only overwrite what they cover — so whatever they miss stays on screen, and is then
            // folded into the progressive average at full weight as sample 0 and carried through
            // every later sample. That is the "transparent overlay of another location" report,
            // and it passes every existing guard: the frame is not a reprojection, not held, not
            // mid-grid, and its VIEWPORT is the new one, so the fold tripwire stays silent.
            // The motion-resolution controller changes this size constantly during a dive, so the
            // window is not rare — one field session flipped its frame pricing 278 times.
            // Clearing costs one settle pass against black; seeding the wrong view costs an image
            // that is quietly wrong.
            let seedable = seed_allowed(
                view.rendered,
                self.tile.is_some(),
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
            );
            if seedable {
                view.seeded_resize(device, encoder, color_bgl, seed_pipeline, size);
                // Same pixels, resampled: still wholly this view.
            } else {
                // `resize` clears, which also clears the provenance: blank has nothing to bleed
                // through. The app sees the cleared stamp through `content_stamp_out` and logs it.
                view.resize(device, color_bgl, size);
            }
        }
        // The gate only engages while the app asserts it AND a snapshot exists (a cold start has
        // nothing to hold — composition shows live, the graceful fallback). A frame without the
        // flag drops the snapshot: memory back, display live.
        //
        // ⭐W6 (U59, U42): …and only a snapshot the app verified as a picture (`hold_verified`, its
        // first consumer that is not a `format!`) whose pixels are the view the app named. Otherwise
        // the display shows live — the cold-start fallback — and says why (`hold_out`).
        let stamp_ok = view.hold.as_ref().is_some_and(|h| h.stamp_ok);
        let gate = serves_hold(self.display_hold, self.hold_verified, view.hold.as_ref().map(|h| h.stamp_ok));
        if let Some(o) = &self.hold_out {
            let why = if !self.display_hold {
                0
            } else if view.hold.is_none() {
                hold_why::NO_SNAPSHOT
            } else {
                (if gate { hold_why::SERVED } else { 0 })
                    | (if self.hold_verified { 0 } else { hold_why::UNVERIFIED })
                    | (if stamp_ok { 0 } else { hold_why::STAMP })
            };
            o.store((self.pass_frame << 8) | why, std::sync::atomic::Ordering::SeqCst);
        }
        if !self.display_hold {
            view.hold = None;
        }
        // A held frame (reprojection, tile-hold, or the present-gate) displays an EXISTING
        // texture, so it must be colored at the ss and size that texture was built with.
        let held = reproject || hold;
        // The count base of the texture this frame colors (coloring plan D2), as the ss: the hold
        // snapshot's under the gate, else the view's texture's (a pass below that stores at another
        // base writes the uniform again).
        let color_base = if gate { view.hold.as_ref().map_or(0, |h| h.count_base) } else { view.last_count_base };
        let (map_offset, map_lo, fade_offset, fade_lo) = self.count_map_words(color_base);
        let color_ss = if gate {
            view.hold.as_ref().map(|h| h.ss).unwrap_or(1).max(1)
        } else if held {
            view.last_ss.max(1)
        } else {
            ss
        };

        // Coloring uniform is cheap — refresh every frame so recolor is instant. The LUT goes up
        // with it, and `write_lut` hands back the length it actually wrote so the count the shader
        // bounds its reads with can never disagree with the buffer's contents.
        let (lut_len, lut_smooth) = write_lut(queue, &view.lut_buf, &self.lut, self.lut_smooth);
        let iw = self.interior.upload(queue, &view.lut_buf);
        let eqw = eq_words(self.equalize.as_ref(), self.palette_fade.equalize.as_ref());
        let cu = ColorUniforms {
            lut_len,
            cycle: self.cycle,
            offset: map_offset,
            ss: color_ss,
            light: self.light,
            light_angle: self.light_angle,
            light_height: self.light_height,
            de_on: self.de_on,
            de_strength: self.de_strength,
            de_width: self.de_width,
            de_phase: self.de_phase,
            color_method: self.color_method,
            aa_filter: self.aa_filter.max(1),
            // The present-gate displays the hold snapshot exactly like a reprojection — the
            // app supplies the uv transform that tracks the (frozen) view it was taken at.
            reproject: (reproject || gate) as u32,
            uv_offset: self.uv_offset,
            uv_scale: if self.uv_scale > 0.0 { self.uv_scale } else { 1.0 },
            vig_on: self.vignette.on,
            vig_dim: self.vignette.dim,
            vig_soft: self.vignette.soft,
            vig_center: self.vignette.center,
            vig_radius: self.vignette.radius,
            lut_smooth,
            interior_col: self.interior_col,
            // For a reprojection the frozen iteration texture may have been rendered at a REDUCED
            // resolution (motion `res_scale`) — which now happens mid-dive since v0.1.58/59 refresh
            // floatexp while moving. The color-pass aspect-fit is `fit = out_res / screen_dim` where
            // `screen_dim` is the frozen texture's base resolution; if `out_res` were the current
            // (native) frame size, `fit = 1/res_scale > 1` would shrink the frozen content into a
            // central patch ringed by the average color (a "circle" that resizes as `res_scale`
            // varies and slides with `uv_off` — the deep-zoom "jumping" artifact). Use the frozen
            // texture's own base resolution so `fit = 1` (identity) and the sampler upscales it to
            // fill the view. Native (settled) frozen frames are unchanged. (Trade-off: a window
            // resize *during* a reprojection no longer aspect-fits until the next real frame — rare
            // and self-correcting.)
            out_res: if gate {
                let h = view.hold.as_ref().unwrap();
                [
                    (h.size[0] as f32 / color_ss as f32).max(1.0),
                    (h.size[1] as f32 / color_ss as f32).max(1.0),
                ]
            } else if held {
                [
                    (view.size[0] as f32 / color_ss as f32).max(1.0),
                    (view.size[1] as f32 / color_ss as f32).max(1.0),
                ]
            } else {
                [base[0] as f32, base[1] as f32]
            },
            norm_mode: self.norm_mode,
            norm_lo: map_lo,
            aa_palette: self.aa_palette.gpu_word(),
            fade_weight: self.palette_fade.weight,
            fade_mode: self.palette_fade.mode,
            fade_lo,
            fade_cycle: self.palette_fade.cycle,
            fade_offset,
            // The panel this view fills (`display_res`): a reduced motion frame's texels are larger
            // than its pixels, and a held frame's texture is not this frame's size.
            display_w: self.display_res[0] as f32,
            interior_mode: iw.mode,
            lut2_len: iw.lut2_len,
            lut2_smooth: iw.lut2_smooth,
            interior_cycle: iw.cycle,
            interior_offset: iw.offset,
            aa_ln_p: aa_ln_p(self.formula),
            aa_scale: aa_scale(self.aa_sample),
            tap_stride: 0,
            band_tex_center: band_texture_words(self.color_method, self.band_texture).2,
            hook_p: self.hook_params,
            wrap: self.wrap,
            steps: self.steps,
            edge_mode: self.edge.mode,
            edge_curve: self.edge.curve,
            edge_px: self.edge.width,
            edge_strength: self.edge.strength,
            band_tex: band_texture_words(self.color_method, self.band_texture).0,
            band_tex_amount: band_texture_words(self.color_method, self.band_texture).1,
            edge_col: [self.edge.color[0], self.edge.color[1], self.edge.color[2], 1.0],
            grid_on: self.grid.gpu_on(),
            grid_spacing: self.grid.spacing,
            grid_width: self.grid.width,
            grid_strength: self.grid.strength,
            grid_col: self.grid.gpu_color(),
            relief_steep_px: self.relief.gpu_steep_px(),
            relief_highlight: self.relief.gpu_highlight(),
            relief_shininess: self.relief.shininess,
            tile_apron: 0,
            relief_hl_col: self.relief.gpu_color(),
            eq: eqw.row,
            eq_knots: eqw.knots,
            fade_eq_knots: eqw.fade_knots,
            band_tex_near: band_texture_words(self.color_method, self.band_texture).3,
            layer_stat: stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit).0,
            layer_blend: stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit).1,
            layer_contrast: stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit).2,
            layer_opacity: stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit).3,
            layer_center: stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit).4,
            uv_turn: self.uv_turn,
            bump_stat: stat_bump_words(self.color_method, self.stat_bump, &self.stat_fit).0,
            bump_height: stat_bump_words(self.color_method, self.stat_bump, &self.stat_fit).1,
            bump_center: stat_bump_words(self.color_method, self.stat_bump, &self.stat_fit).2,
            period_strength: iw.period_strength,
            gloss_stat: stat_gloss_words(self.color_method, self.stat_gloss, &self.stat_fit).0,
            gloss_amount: stat_gloss_words(self.color_method, self.stat_gloss, &self.stat_fit).1,
            gloss_center: stat_gloss_words(self.color_method, self.stat_gloss, &self.stat_fit).2,
            count_base: color_base as f32,
            angle_phase: self.angle.gpu_phase(),
            binary_strength: self.angle.gpu_binary(),
            angle_nu_floor: angle_form_words(self.formula).0,
            ray_base: angle_form_words(self.formula).1,
            period_trap_lo: iw.period_trap[0],
            period_trap_k: iw.period_trap[1],
            bump_contrast: stat_bump_words(self.color_method, self.stat_bump, &self.stat_fit).3,
            gloss_contrast: stat_gloss_words(self.color_method, self.stat_gloss, &self.stat_fit).3,
            shape_kind: self.shape_kind.gpu_id(),
            settles: u32::from(self.settled_lanes()),
            _pad_shape: [0; 2],
        };
        queue.write_buffer(&view.color_uniform, 0, bytemuck::bytes_of(&cu));
        view.last_cu = Some(cu);
        view.last_hook = hook_key;

        // Upload the reference orbit when it changed (app caches it). The BLA tree (if any) is
        // appended right after it in the same buffer, starting at index `orbit_len`.
        //
        // ⭐⭐**AND THE TREE WHEN IT CHANGED, under the same orbit.** The app rebuilds a reference's
        // tree when the view zooms out past the `dc_max` it was built for (render.rs, the live BLA
        // cache: `bla_id` keeps the orbit's id), and patches its aux lanes when a stripe or trap
        // slider moves — both a NEW tree for an unchanged `orbit_id`. Keyed on the orbit alone,
        // neither reached the buffer: the iterate kept a tree whose validity radii were reckoned for
        // a smaller view than the one it drew (seen in `--zoomtest 10 --zoomtest-then-log2 100`:
        // every frame of the second leg ran on the tree uploaded before the 13-octave jump out).
        let bla_ptr = if self.bla.is_empty() { 0 } else { std::sync::Arc::as_ptr(&self.bla) as usize };
        // A Julia view's critical orbit goes in after the reference (`crit_span`): with it, or
        // whenever it changes under the same orbit (it is built with the reference, so it should not).
        let crit_ptr = if self.crit.is_empty() { 0 } else { std::sync::Arc::as_ptr(&self.crit) as usize };
        let limit_slots = (device.limits().max_storage_buffer_binding_size as u64 / 16).max(1);
        let crit = self.crit_span(limit_slots);
        let new_orbit = self.orbit_id != view.last_orbit_id;
        let new_tree = self.bla_on == 1 && bla_ptr != 0 && bla_ptr != view.last_bla_ptr;
        let new_crit = crit_ptr != view.last_crit_ptr;
        // The trap outline goes in after everything else (F4 part 4), also with no orbit at all (a
        // direct frame): written whenever the block runs, which it does for a new outline alone.
        let outline_base = self.outline_base();
        let outline = self.outline.as_deref();
        let new_outline = outline.map_or((0, 0), |o| (o.key, outline_base)) != view.last_outline;
        // ...and after it the two-mode round drums' radial tables (coloring plan §12, step 8), built
        // when their modes or their place change.
        let table_modes = self.drum_table_modes();
        let tables_base = self.drum_tables_base();
        let tables_len = drum_tables_len(table_modes);
        let tables_key = (drum_tables_key(table_modes), tables_base);
        let new_tables = tables_len > 0 && tables_key != view.last_drum_tables;
        if (new_orbit || new_tree || new_crit || new_outline || new_tables)
            && (!self.orbit.is_empty() || outline.is_some() || tables_len > 0)
        {
            let rn_bla: &[[f32; 4]] = if self.rn_bla_k() > 0 { self.rn_bla.as_slice() } else { &[] };
            let total = tables_base + tables_len;
            // A grown buffer is a new, empty one: the orbit goes in again too.
            let grows = total as u32 > view.orbit_cap;
            view.ensure_orbit_capacity(device, iter_bgl, total as u32);
            if (new_orbit || grows) && !self.orbit.is_empty() {
                queue.write_buffer(&view.orbit_buf, 0, bytemuck::cast_slice(self.orbit.as_slice()));
            }
            // The tree, or the masses' momentum's V samples (`after_orbit`; they come with the orbit).
            let after = self.after_orbit();
            if !after.is_empty() {
                let off = (self.orbit.len() * 16) as u64; // 16 B per [f32;4]
                queue.write_buffer(&view.orbit_buf, off, bytemuck::cast_slice(after));
            }
            if !rn_bla.is_empty() {
                let off = ((self.orbit.len() + after.len()) * 16) as u64;
                queue.write_buffer(&view.orbit_buf, off, bytemuck::cast_slice(rn_bla));
            }
            if crit[1] > 0 {
                let off = crit[0] as u64 * 16;
                queue.write_buffer(&view.orbit_buf, off, bytemuck::cast_slice(&self.crit[..crit[1] as usize]));
            }
            if let Some(o) = outline {
                queue.write_buffer(&view.orbit_buf, outline_base as u64 * 16, bytemuck::cast_slice(o.data.as_slice()));
            }
            if tables_len > 0 {
                let data = drum_tables(table_modes);
                queue.write_buffer(
                    &view.orbit_buf,
                    tables_base as u64 * 16,
                    bytemuck::cast_slice(data.as_slice()),
                );
            }
            view.last_drum_tables = tables_key;
            view.last_orbit_id = self.orbit_id;
            view.last_bla_ptr = bla_ptr;
            view.last_crit_ptr = crit_ptr;
            view.last_outline = outline.map_or((0, 0), |o| (o.key, outline_base));
            view.last_iter_key = None; // force re-iterate against the new orbit / tree
        }

        // Re-iterate only when the view / orbit changed.
        let key = self.iter_key(size, life_key, lsystem_key);
        // Re-render when the key changed (new view/orbit/size) OR when a tiled settle advanced to a
        // new rect under an unchanged key — OR when a chunked progression advanced its iteration
        // range (same idea, on the iteration axis). A completed grid/progression keeps sending its
        // final rect/range, so the triple stops changing and the frame is served from the texture.
        if !reproject
            && !hold
            && !adopted
            && (view.last_iter_key != Some(key)
                || view.last_tile != self.tile
                || view.last_chunk != self.chunk_range
                || view.last_probe != self.probe_nonce
                || view.last_split != self.split)
        {
            // W6 (U14): this frame RAN a pass — say so, and why, before anything else is recorded.
            if let Some(o) = &self.ran_out {
                let why = match &view.last_iter_key {
                    None => ran_why::FORCED,
                    Some(k) if *k != key => ran_why::KEY,
                    Some(_) => 0,
                } | if view.last_tile != self.tile { ran_why::TILE } else { 0 }
                    | if view.last_chunk != self.chunk_range { ran_why::CHUNK } else { 0 }
                    | if view.last_probe != self.probe_nonce { ran_why::PROBE } else { 0 }
                    | if view.last_split != self.split { ran_why::SPLIT } else { 0 }
                    // The same test as the timer's `arm_ts` below: a chunk pass (the pipelines
                    // exist) whose range is empty.
                    | if matches!(
                        (self.chunk_range, chunk_pipeline, resolve_pipeline),
                        (Some([s, e]), Some(_), Some(_)) if s >= e
                    ) {
                        ran_why::EMPTY
                    } else {
                        0
                    }
                    // …and one that resumes a walk whose state is not there (freed below by any
                    // other pass, or never this size or kind): the chunk branch makes a blank one.
                    | if chunk_pipeline.is_some()
                        && resolve_pipeline.is_some()
                        && resumes_without_state(
                            self.chunk_range,
                            view.chunk_state
                                .as_ref()
                                .is_some_and(|s| s.size == size && s.targets == chunk_targets && s.aux == trap_walk),
                        )
                    {
                        ran_why::NO_STATE
                    } else {
                        0
                    };
                o.store((self.pass_frame << 8) | why, std::sync::atomic::Ordering::SeqCst);
            }
            // Per-texel step *mantissa*: span_mantissa (= span · 2^-delta_exp, already O(1))
            // divided by the texture dim. The shared exponent carries the true scale, so no
            // tiny span / huge 2^-delta_exp ever appears here → no underflow/overflow at depth.
            let split = |v: f64| -> (f32, f32) {
                let hi = v as f32;
                (hi, (v - hi as f64) as f32)
            };
            let (sxh, sxl) = split(self.span_mantissa.x / size[0] as f64);
            let (syh, syl) = split(self.span_mantissa.y / size[1] as f64);
            // Mode 0's fold, scanned once per orbit and iteration count.
            let fold = if self.mode != 0 {
                [0; 4]
            } else {
                let k = (self.orbit_id, self.orbit_len, self.max_iter);
                match view.fold_cache {
                    Some((ck, f)) if ck == k => f,
                    _ => {
                        let f = ref_fold(&self.orbit, self.orbit_len, self.max_iter);
                        view.fold_cache = Some((k, f));
                        f
                    }
                }
            };
            // The fold row's last two words: the critical orbit uploaded above (`crit_span`), any mode.
            let fold = [fold[0], fold[1], crit[0], crit[1]];
            let mut iu = IterUniforms {
                step: [sxh, sxl, syh, syl],
                ref_offset: self.ref_offset.to_array(),
                center: self.center,
                julia_c: self.julia_c,
                res: [size[0] as f32, size[1] as f32],
                // Sub-pixel grid shift for progressive SSAA (0 = classic). `jitter` is in DISPLAY
                // pixels; `px_offset` is in iteration-texture texels, so scale by `ss` — otherwise a
                // ±0.5 jitter only moves ±0.5/ss of a display pixel, inside the existing ss×ss box,
                // and the accumulated samples barely differ (no de-speckle).
                px_offset: [self.jitter[0] * ss as f32, self.jitter[1] * ss as f32],
                max_iter: self.max_iter,
                orbit_len: self.orbit_len,
                mode: self.mode,
                formula: self.formula,
                julia: self.julia,
                delta_exp: self.delta_exp,
                orbit_stats: self.iter_stats().bits(),
                stripe_freq: self.stripe_freq,
                trap_type: self.trap_type,
                aux_on: aux_on_word(
                    self.iter_stats().accumulates(),
                    self.stripe_tail,
                    self.stripe_tail_len,
                    self.shape_kind.gpu_id(),
                ),
                sa_skip: self.sa_skip,
                glitch_on: 0, // live view never runs glitch detection (single-ref + rebasing)
                sa_a: self.sa_a,
                sa_b: self.sa_b,
                sa_c: self.sa_c,
                sa_a_exp: self.sa_a_exp,
                sa_b_exp: self.sa_b_exp,
                sa_c_exp: self.sa_c_exp,
                bla_on: self.bla_on,
                start_iter: 0,
                end_iter: 0,
                gather: [0; 2],
                tail: tail_word(
                    self.walks_period(),
                    self.interior.shading.walks_distance(),
                    self.settled_lanes(),
                ),
                rn: self.rn_uniform(),
                map: StripMap::default(),
                fold,
                trap: trap_uniform(self.trap_place),
                trap_in: trap_in_uniform(self.trap_type, self.trap_place, self.trap_in, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
                trap_in_row: trap_in_uniform(self.trap_type, self.trap_place, self.trap_in, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
                outline_row: outline_row(self.outline_base(), self.outline.as_deref(), true),
                trap_tail: trap_tail_row(self.trap_tail, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
                count_row: count_row(0),
                view_rot: view_rot_row(self.rotation),
                basin_a: basin_rows(self.basin.as_ref()).0,
                basin_k: basin_rows(self.basin.as_ref()).1,
                cparam: custom::uniform_params(self.custom.as_deref()),
                cycle_stop: cycle_stop_row(self.cycle_stop),
                stat_hist: self.stat_hist.row(),
                trap_wave: trap_wave_rows(
                    self.trap_type,
                    self.trap_place,
                    self.trap_in,
                    self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    self.drum_tables_base(),
                )
                .0,
                trap_in_wave: trap_wave_rows(
                    self.trap_type,
                    self.trap_place,
                    self.trap_in,
                    self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    self.drum_tables_base(),
                )
                .1,
                mass_head: mass_rows(self.masses.as_ref()).0,
                mass_rows: mass_rows(self.masses.as_ref()).1,
                optic_head: optic_rows(self.masses.as_ref(), self.orbit.len()).0,
                optic_soft: optic_rows(self.masses.as_ref(), self.orbit.len()).1,
                optic_rows: optic_rows(self.masses.as_ref(), self.orbit.len()).2,
            };
            // A split pass is a single full-frame pass by definition (`MandelbrotParams::split`).
            let split_on = self.split[0] > 1 && self.chunk_range.is_none() && self.tile.is_none();
            if split_on {
                iu.tail[2] = self.split[0];
                iu.tail[3] = self.split[1];
            }
            // Effective chunk: requested AND the resumable pipelines exist (the device granted the
            // 48-byte color-attachment limit). A device that couldn't grant it clamps THIS dispatch
            // to the app's per-frame step instead — a capped image beats a lost device, and the
            // app repeats the (reset) range each frame so the display stays live.
            let chunk = match (self.chunk_range, chunk_pipeline, resolve_pipeline) {
                (Some(cr), Some(_), Some(_)) => Some(cr),
                (Some(cr), _, _) => {
                    iu.max_iter = iu.max_iter.min(cr[1].max(1));
                    None
                }
                _ => None,
            };
            if let Some([cs, ce]) = chunk {
                iu.start_iter = cs;
                iu.end_iter = ce;
                // Only the mode-2 chunk pipelines stop on a step cap (a trap walk's four targets in
                // the other modes do not).
                if chunk_targets == 4 && fe_walk {
                    iu.tail[1] = self.step_cap;
                }
            }
            // THE RUNNING COUNT (`MandelbrotParams::chunk_walk`): a live mode-2 chunk pass that
            // iterates something counts the pixels it leaves running; its readback carries the walk.
            // Only the mode-2 (`fs_iterate_chunk_fe`) pipelines count, so any other pass reads back
            // `walk` 0 and the app learns nothing from it, rather than a zero that looks real (a trap
            // walk's four targets in the other modes do not count either).
            let count_walk = match chunk {
                Some([s, e]) if s < e && chunk_targets == 4 && fe_walk && self.chunk_walk != 0 => {
                    self.chunk_walk
                }
                _ => 0,
            };
            iu.rn.pad[0] = (count_walk != 0) as u32;
            // THE COUNT BASE (coloring plan D2; `MandelbrotParams::count_base`): the one asked for on
            // a pass that rewrites the whole texture from scratch (no tile, no split, a walk's first
            // window), else the texture's own, so a texture never holds counts at two bases (a walk's
            // later windows resolve counts its earlier ones stored). A frame a base cannot apply to
            // stores at 0 whatever the texture held: its module writes the count as it is.
            let whole = self.tile.is_none() && !split_on && chunk.is_none_or(|[s, _]| s == 0);
            let base = if !self.count_base_applies() {
                0
            } else if whole {
                self.count_base
            } else {
                view.last_count_base
            };
            iu.count_row = count_row(base);
            // The fine escape histogram's base (`CTR_NORM_HIST`; the shader's `norm_base`), less the
            // count base: the histogram measures the counts as the pass stores them.
            iu.rn.pad[1] = ((f64::from(self.norm_base) - f64::from(base)) as f32).to_bits();
            queue.write_buffer(&view.iter_uniform, 0, bytemuck::bytes_of(&iu));
            // Bracket the iterate with GPU timestamps when nothing is already in flight. This is the
            // only measurement of the deep iterate that isn't contaminated by vsync, repaint
            // scheduling, pipeline setup, or the offscreen path's different cost profile.
            // …except a chunked walk's EMPTY tail (`[end, end)`), which iterates nothing: it has no
            // cost to measure, and on the RX 6800 XT its timestamps were the only readings the
            // app's timing witness proved impossible (2 of 1,505, 2026-09-27: 42.6 ms inside an
            // 18.9 ms window, 118.8 inside 104). Leaving it unarmed frees the timer for real work.
            // (A Life display pass is not an iterate: it arms no iterate timer.)
            // ⭐…and with a RING (`timer_slots` above 1) every such pass: a timer is idle again two
            // frames after its pass, so with a pass a frame the one timer timed every other one and
            // half of all pin passes were never priced (2026-10-18, `gpu` trace: a reading every
            // second frame). The first timer is armed exactly as before; an extra takes a pass only
            // when it is busy.
            let ts_slot = if !life_on && !matches!(chunk, Some([s, e]) if s >= e) {
                if view.timing.first().is_some_and(|t| t.state == TimingState::Idle) {
                    Some(0)
                } else {
                    view.timing
                        .iter()
                        .enumerate()
                        .skip(1)
                        .take((self.timer_slots.max(1) - 1) as usize)
                        .find(|(_, t)| t.state == TimingState::Idle)
                        .map(|(k, _)| k)
                }
            } else {
                None
            };
            let arm_ts = ts_slot.is_some();
            // A live refresh's own timer (see `MandelbrotParams::live_timing`): single passes only.
            let arm_live = !life_on
                && self.live_timing
                && chunk.is_none()
                && view.live_timing.as_ref().is_some_and(|t| t.state == TimingState::Idle);
            // The diagnostic pass clock, when asked for, brackets EVERY pass (its own ring); an
            // armed pricer then takes its reading from the clock's ticks for this same pass.
            let clock_k = if self.pass_clock.is_some() && !life_on {
                view.pass_clock.as_mut().and_then(PassClock::take)
            } else {
                None
            };
            // Arm the event-counter readback for FULL-frame iterates only (a scissored settle tile
            // covers part of the frame, so its counts aren't a frame fraction) when the app wants
            // it and nothing is in flight. Zero the counters so this pass's tallies stand alone;
            // the zero is harmless on tile frames (their counts are never copied).
            let arm_ctr = self.maxiter_count.is_some()
                && self.tile.is_none()
                && view.counter_read.state == TimingState::Idle;
            encoder.clear_buffer(&view.counters_buf, 0, None);
            // Seed the escape-range MIN slot to u32::MAX (the clear zeroed it; a zero floor would
            // make atomicMin a no-op). Queued writes execute before this encoder's passes… but the
            // clear above is IN the encoder and would run after — so write via the encoder too.
            encoder.copy_buffer_to_buffer(
                esc_min_seed,
                0,
                &view.counters_buf,
                (CTR_ESC_MIN * 4) as u64,
                4,
            );
            // Tile rect in TEXTURE pixels (base px × ss), clamped inside the target. Fragment
            // coordinates are absolute in the texture, so a scissored draw fills exactly this
            // sub-rect with the values a full-frame draw would have put there.
            let tile_px = self.tile.map(|t| {
                let x = t[0].saturating_mul(ss).min(size[0]);
                let y = t[1].saturating_mul(ss).min(size[1]);
                let w = t[2].saturating_mul(ss).min(size[0] - x);
                let h = t[3].saturating_mul(ss).min(size[1] - y);
                [x, y, w, h]
            });
            if let Some(k) = clock_k {
                view.pass_clock.as_ref().unwrap().marker_pass(encoder, PASS_CLOCK_Q * k as u32 + 2);
            }
            if let (true, Some(l)) = (lsystem_on, lsystem_r.as_ref()) {
                // -------- L-system: the segments into the G-buffer, over "interior" --------
                view.chunk_state = None;
                let attach = |v, clear| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.lsystem_segments"),
                    color_attachments: &[
                        attach(&view.tex_view, lsystem::CLEAR_MAIN),
                        attach(&view.aux_view, lsystem::CLEAR_AUX),
                    ],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                l.draw(&mut pass, &view.iter_bg);
            } else if let (true, Some(l)) = (life_on, life_r.as_ref()) {
                // -------- Life: the universe's cells into the G-buffer --------
                view.chunk_state = None;
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.life_display"),
                    color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                l.draw(&mut pass, &view.iter_bg);
            } else if let Some([_, _]) = chunk {
                // -------- chunked resumable iterate (iteration-range tiling) --------
                // One bounded pass over [start_iter, end_iter) into the ping-pong state, then a
                // cheap resolve of the settled state into the display G-buffer. Full-frame only
                // (`tile` is ignored on chunked frames — chunking bounds the iteration axis, which
                // is the axis a scissor can't). Ensure the state pair exists at this size.
                // Rebuild on a size change OR a target-count change: the two widths encode
                // different things in the same channels, so reusing one as the other would resume
                // a floatexp orbit from df32 state (or the reverse) rather than fail loudly.
                let need = view.chunk_state.as_ref().is_none_or(|s| {
                    s.size != size || s.targets != chunk_targets || s.aux != trap_walk
                });
                if need {
                    let tex = [
                        make_state_textures(device, size, chunk_targets),
                        make_state_textures(device, size, chunk_targets),
                    ];
                    let bg = [
                        make_state_bg(device, state_bgl, &tex[0]),
                        make_state_bg(device, state_bgl, &tex[1]),
                    ];
                    view.chunk_state = Some(ChunkState {
                        tex,
                        bg,
                        size,
                        targets: chunk_targets,
                        aux: trap_walk,
                    });
                }
                let st = view.chunk_state.as_ref().unwrap();
                let write = (self.chunk_idx % 2) as usize;
                let read = 1 - write;
                {
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    });
                    // Timestamps bracket the CHUNK pass — the cost the budget controller adapts.
                    let ts_writes = match clock_k {
                        Some(k) => Some(wgpu::RenderPassTimestampWrites {
                            query_set: &view.pass_clock.as_ref().unwrap().qs,
                            beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32),
                            end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 1),
                        }),
                        None => ts_slot.map(|k| wgpu::RenderPassTimestampWrites {
                            query_set: &view.timing[k].qs,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }),
                    };
                    let attachments: Vec<_> =
                        st.tex[write].iter().map(attach).collect();
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.chunk_pass"),
                        color_attachments: &attachments,
                        depth_stencil_attachment: None,
                        timestamp_writes: ts_writes,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(chunk_pipeline.unwrap());
                    pass.set_bind_group(0, &view.iter_bg, &[]);
                    pass.set_bind_group(1, &st.bg[read], &[]);
                    pass.draw(0..3, 0..1);
                }
                {
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    });
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.resolve_pass"),
                        color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                        depth_stencil_attachment: None,
                        timestamp_writes: clock_k.map(|k| wgpu::RenderPassTimestampWrites {
                            query_set: &view.pass_clock.as_ref().unwrap().qs,
                            beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 6),
                            end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 7),
                        }),
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(resolve_pipeline.unwrap());
                    pass.set_bind_group(0, &view.iter_bg, &[]);
                    pass.set_bind_group(1, &st.bg[write], &[]);
                    pass.draw(0..3, 0..1);
                }
            } else {
                // -------- ordinary single-pass iterate --------
                // A normal frame ends any chunked progression; free its state textures (~96 B/px).
                view.chunk_state = None;
                // A tile must compose with the tiles (and seed) already in the texture, so it loads
                // rather than clears. Full frames clear, as before. (`view.rendered` guards the
                // cold-start corner: a brand-new texture is zero-initialized either way.)
                // …and so must a split pass, over the sets its sibling passes wrote.
                let load = if (tile_px.is_some() || split_on) && view.rendered {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                };
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                });
                // One query set brackets the pass: the pass clock's, else the live timer's (whose
                // ticks the iterate timer then shares), else the iterate timer's.
                let ts_writes = match clock_k {
                    Some(k) => Some(wgpu::RenderPassTimestampWrites {
                        query_set: &view.pass_clock.as_ref().unwrap().qs,
                        beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32),
                        end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 1),
                    }),
                    None if arm_live => Some(wgpu::RenderPassTimestampWrites {
                        query_set: &view.live_timing.as_ref().unwrap().qs,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    None => ts_slot.map(|k| wgpu::RenderPassTimestampWrites {
                        query_set: &view.timing[k].qs,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.iterate_pass"),
                    color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts_writes,
                    occlusion_query_set: None,
                });
                if let Some(t) = tile_px {
                    pass.set_scissor_rect(t[0], t[1], t[2], t[3]);
                }
                pass.set_bind_group(0, &view.iter_bg, &[]);
                if split_on {
                    // One instanced quad per 16-texel tile of the texture; the vertex stage drops
                    // the tiles of the other sets (`vs_split_tiles`).
                    let tiles = size[0].div_ceil(16) * size[1].div_ceil(16);
                    pass.set_pipeline(iter_split_pipeline);
                    pass.draw(0..6, 0..tiles);
                } else {
                    pass.set_pipeline(iter_pipeline);
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some(k) = clock_k {
                view.pass_clock.as_ref().unwrap().marker_pass(encoder, PASS_CLOCK_Q * k as u32 + 4);
                let PassClock { qs, slots, missed, .. } = view.pass_clock.as_mut().unwrap();
                let missed = *missed;
                let s = &mut slots[k];
                s.ticks = if chunk.is_some() { 8 } else { 6 };
                let base = PASS_CLOCK_Q * k as u32;
                encoder.resolve_query_set(qs, base..base + s.ticks, &s.resolve, 0);
                encoder.copy_buffer_to_buffer(&s.resolve, 0, &s.read, 0, 8 * PASS_CLOCK_Q as u64);
                s.meta = PassClockReading {
                    frame: self.pass_frame,
                    missed,
                    chunk,
                    tiled: chunk.is_none() && tile_px.is_some(),
                    steps: self.nominal_steps,
                    priced: ts_slot == Some(0),
                    ..Default::default()
                };
                s.state = TimingState::Recorded;
                if arm_ts {
                    // The pricer's reading is this pass's iterate ticks, exactly as if it had
                    // bracketed the pass itself.
                    let t = &mut view.timing[ts_slot.unwrap()];
                    encoder.copy_buffer_to_buffer(&s.resolve, 0, &t.read, 0, 16);
                    t.steps = self.nominal_steps;
                    t.frame = self.pass_frame;
                    t.prov = self.armed_provenance();
                    t.armed_us = witness_stamp(device, self.now_us);
                    t.state = TimingState::Recorded;
                }
                if arm_live {
                    let lt = view.live_timing.as_mut().unwrap();
                    encoder.copy_buffer_to_buffer(&s.resolve, 0, &lt.read, 0, 16);
                    lt.steps = self.nominal_steps;
                    lt.frame = self.pass_frame;
                    lt.prov = self.armed_provenance();
                    lt.state = TimingState::Recorded;
                }
            } else if arm_live {
                let lt = view.live_timing.as_mut().unwrap();
                encoder.resolve_query_set(&lt.qs, 0..2, &lt.resolve, 0);
                encoder.copy_buffer_to_buffer(&lt.resolve, 0, &lt.read, 0, 16);
                lt.steps = self.nominal_steps;
                lt.frame = self.pass_frame;
                lt.prov = self.armed_provenance();
                lt.state = TimingState::Recorded;
                if arm_ts {
                    // The same ticks, for the frame budget — as if its own timer had bracketed it.
                    let live_resolve = &view.live_timing.as_ref().unwrap().resolve;
                    let t = &mut view.timing[ts_slot.unwrap()];
                    encoder.copy_buffer_to_buffer(live_resolve, 0, &t.read, 0, 16);
                    t.steps = self.nominal_steps;
                    t.frame = self.pass_frame;
                    t.prov = self.armed_provenance();
                    t.armed_us = witness_stamp(device, self.now_us);
                    t.state = TimingState::Recorded;
                }
            } else if let Some(k) = ts_slot {
                let t = &mut view.timing[k];
                encoder.resolve_query_set(&t.qs, 0..2, &t.resolve, 0);
                encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
                t.steps = self.nominal_steps; // pair the cost with the time it took
                t.frame = self.pass_frame;
                t.prov = self.armed_provenance();
                t.armed_us = witness_stamp(device, self.now_us);
                t.state = TimingState::Recorded;
            }
            if arm_ctr {
                encoder.copy_buffer_to_buffer(
                    &view.counters_buf,
                    0,
                    &view.counter_read.read,
                    0,
                    (COUNTER_SLOTS * 4) as u64,
                );
                // A split pass counts only its own set's pixels, so its fractions (capped pixels,
                // escaped pixels) are taken over that set: an even share of the frame.
                view.counter_read.px = (size[0] as u64) * (size[1] as u64)
                    / if split_on { self.split[0] as u64 } else { 1 };
                view.counter_read.max_iter = self.max_iter;
                view.counter_read.norm_sig = self.norm_sig;
                view.counter_read.norm_complete = self.norm_complete;
                view.counter_read.norm_base = self.norm_base;
                view.counter_read.stat_hist = self.stat_hist;
                view.counter_read.count_base = base;
                view.counter_read.content_tag = self.content_tag;
                view.counter_read.content_cursor =
                    self.chunk_range.map_or(self.max_iter, |[_, e]| e);
                view.counter_read.walk = count_walk;
                view.counter_read.prov = self.armed_provenance();
                view.counter_read.state = TimingState::Recorded;
            }
            view.last_iter_key = Some(key);
            view.last_tile = self.tile;
            view.last_chunk = self.chunk_range;
            view.last_probe = self.probe_nonce;
            view.last_split = self.split;
            view.last_ss = ss; // remember the ss this texture was built at (for reprojection)
            view.last_count_base = base; // ...and the base its counts are stored at
            // A pass that stored at another base than the texture held: the frame shows what it
            // wrote (unless the gate shows the snapshot), so its colors take the new base.
            if base != color_base && !gate {
                if let Some(mut c) = view.last_cu {
                    (c.offset, c.norm_lo, c.fade_offset, c.fade_lo) = self.count_map_words(base);
                    c.count_base = base as f32;
                    queue.write_buffer(&view.color_uniform, 0, bytemuck::bytes_of(&c));
                    view.last_cu = Some(c);
                }
            }
            view.rendered = true; // the texture now holds a real frame (survives orbit swaps)
            view.writes += 1;
            // Provenance of what now sits in the texture. A FULL-frame pass rewrites every pixel,
            // so the texture becomes wholly this view. A TILE rewrites only its rect, so whatever
            // it does not cover is still whatever was there — clean if that was already this view,
            // foreign otherwise. A chunked pass resolves the whole frame, so it counts as full.
            let (stamp, foreign) = content_after_frame(
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
                self.tile.is_none(),
                false,
            );
            view.content_stamp = stamp;
            view.content_foreign = foreign;
            view.pixels_stamp = pixels_after_pass(view.pixels_stamp, self.view_stamp, self.tile.is_none());
        }
        if adopted {
            view.last_iter_key = Some(key);
            view.last_tile = self.tile;
            view.last_chunk = self.chunk_range;
            view.last_probe = self.probe_nonce;
            view.last_split = self.split;
            view.last_ss = ss;
            view.rendered = true;
            view.writes += 1;
            // A whole frame of this view.
            view.content_stamp = Some(self.view_stamp);
            view.content_foreign = false;
            view.pixels_stamp = Some(self.view_stamp);
        }
        if reproject {
            let (stamp, foreign) = content_after_frame(
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
                false,
                true,
            );
            view.content_stamp = stamp;
            view.content_foreign = foreign;
        }
        // Publish the provenance for the app to read next frame. `u64::MAX` means "do not start an
        // average on this": either older pixels may remain, or the newest writes were made at a
        // different view than the one now being asked about.
        if let Some(sink) = self.pixels_stamp_out.as_ref() {
            sink.store(view.pixels_stamp.unwrap_or(u64::MAX), std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(sink) = self.content_stamp_out.as_ref() {
            let clean = !view.content_foreign && view.content_stamp == Some(self.view_stamp);
            sink.store(
                if clean { self.view_stamp } else { u64::MAX },
                std::sync::atomic::Ordering::Relaxed,
            );
        }

        // ---- progressive on-settle supersampling: fold this frame into the running average ----
        // The app sets `accum_commit` only when the (jittered) frame in `tex_view` is COMPLETE, so
        // this pays no attention to tiling — it colors the finished frame and folds it. `accum_reset`
        // (sample 0 / view change) restarts the mean; with `inv_weight = 1` the first sample simply
        // becomes the average, so no explicit clear is needed.
        if self.accum_commit {
            view.ensure_accum(device, accum_bgl, present_bgl, accum_format, base);
            let (n, src) = {
                let a = view.accum.as_ref().unwrap();
                if self.accum_reset { (0u32, 0usize) } else { (a.count, a.latest) }
            };
            let dst = 1 - src;
            let inv = 1.0 / (n as f32 + 1.0);
            queue.write_buffer(
                &view.accum.as_ref().unwrap().uniform,
                0,
                bytemuck::bytes_of(&AccumU { inv_weight: inv, _pad: [0.0; 3] }),
            );
            {
                let a = view.accum.as_ref().unwrap();
                let target = |v| wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                };
                // This frame's color → the frame target (the live color pass, offscreen).
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_color"),
                        color_attachments: &[Some(target(&a.frame))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(color_pipeline);
                    pass.set_bind_group(0, &view.color_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
                // Fold: avg[dst] = avg[src] + (frame − avg[src]) · inv_weight.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_fold"),
                        color_attachments: &[Some(target(&a.avg[dst]))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(accum_pipeline);
                    pass.set_bind_group(0, &a.accum_bg[dst], &[]);
                    pass.draw(0..3, 0..1);
                }
            }
            let a = view.accum.as_mut().unwrap();
            a.count = n + 1;
            a.latest = dst;
            if let Some(c) = &self.accum_folds {
                c.store(a.count, std::sync::atomic::Ordering::Relaxed);
            }
        } else if let Some(sample) = &self.accum_external {
            // A sample from another device: upload its floats, write them into a `frame`-format
            // target through this device's own color write (see `AccumSample`), and fold that
            // exactly as a local sample is folded (the same pipeline and weight rule). Only into a
            // run already under way (sample 0 is always this device's), and only at its size.
            let fits = sample.rgba.len() == 4 * sample.width as usize * sample.height as usize;
            if let Some(a) =
                view.accum.as_mut().filter(|a| fits && a.count > 0 && a.size == [sample.width, sample.height])
            {
                if a.ext.is_none() {
                    let upload = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("fractadyne.accum_ext_upload"),
                        size: wgpu::Extent3d { width: a.size[0], height: a.size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    let uv = upload.create_view(&wgpu::TextureViewDescriptor::default());
                    let frame = make_target_texture(device, a.size, accum_format);
                    let write_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("fractadyne.accum_ext_write_bg"),
                        layout: present_bgl,
                        entries: &[wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&uv) }],
                    });
                    let bg = |prev: &wgpu::TextureView, label| {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some(label),
                            layout: accum_bgl,
                            entries: &[
                                wgpu::BindGroupEntry { binding: 0, resource: a.uniform.as_entire_binding() },
                                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&frame) },
                                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(prev) },
                            ],
                        })
                    };
                    let bgs = [bg(&a.avg[1], "fractadyne.accum_ext_bg0"), bg(&a.avg[0], "fractadyne.accum_ext_bg1")];
                    a.ext = Some(ExtSlot { upload, frame, write_bg, bg: bgs });
                }
                let ext = a.ext.as_ref().unwrap();
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &ext.upload,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&sample.rgba),
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(16 * sample.width), rows_per_image: None },
                    wgpu::Extent3d { width: sample.width, height: sample.height, depth_or_array_layers: 1 },
                );
                let (n, src) = (a.count, a.latest);
                let dst = 1 - src;
                queue.write_buffer(&a.uniform, 0, bytemuck::bytes_of(&AccumU { inv_weight: 1.0 / (n as f32 + 1.0), _pad: [0.0; 3] }));
                let target = |v| wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                };
                // The floats → the `frame`-format target: the present pipeline's blit, which is a
                // textureLoad and this device's color write, as `fs_color`'s output takes.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_ext_write"),
                        color_attachments: &[Some(target(&ext.frame))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(present_pipeline);
                    pass.set_bind_group(0, &ext.write_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_fold_ext"),
                        color_attachments: &[Some(target(&a.avg[dst]))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(accum_pipeline);
                    pass.set_bind_group(0, &ext.bg[dst], &[]);
                    pass.draw(0..3, 0..1);
                }
                a.count = n + 1;
                a.latest = dst;
                if let Some(c) = &self.accum_folds {
                    c.store(a.count, std::sync::atomic::Ordering::Relaxed);
                }
            }
        } else if !self.accum_present {
            view.accum = None; // accumulation fully off → release the accumulator's textures
        }

        // ---- the colored picture, kept (see `ViewResources::color_keep`) ----
        // The inputs as `paint` will color them: the hold snapshot's textures when it serves the
        // display (`serves_hold`, the choice `paint` makes), else the live ones.
        let packed = view.paint_px.load(std::sync::atomic::Ordering::Relaxed);
        let px = [(packed >> 32) as u32, packed as u32];
        let shown_bg = match &view.hold {
            Some(h) if serves_hold(self.display_hold, self.hold_verified, Some(h.stamp_ok)) => &h.bg,
            _ => &view.color_bg,
        };
        let sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            color_inputs_sig(&cu, self.lut.as_slice(), self.lut_smooth, &self.interior, view.writes, px).hash(&mut h);
            shown_bg.hash(&mut h);
            // The pipeline is the coloring hook's when there is one; its key says which hook, its
            // parameters are in `cu`, and it reads nothing else that moves (no time).
            color_pipeline.hash(&mut h);
            hook_key.hash(&mut h);
            h.finish()
        };
        // One frame unchanged arms it: a view that changes every frame (a move, palette cycling)
        // colors straight to the screen as it always did, and pays nothing extra.
        let steady = view.color_sig_last == Some(sig);
        view.color_sig_last = Some(sig);
        let accum_shown = self.accum_present && view.accum.is_some();
        view.keep_shown = false;
        if self.color_keep && steady && !accum_shown && px[0] > 0 && px[1] > 0 {
            if view.color_keep.as_ref().is_none_or(|k| k.size != px) {
                let tv = make_target_texture(device, px, accum_format);
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("fractadyne.color_keep_bg"),
                    layout: present_bgl,
                    entries: &[wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&tv) }],
                });
                view.color_keep = Some(ColorKeep { view: tv, bg, size: px, sig: None });
            }
            let k = view.color_keep.as_mut().unwrap();
            if k.sig != Some(sig) {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.color_keep"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &k.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(color_pipeline);
                pass.set_bind_group(0, shown_bg, &[]);
                pass.draw(0..3, 0..1);
                drop(pass);
                k.sig = Some(sig);
            }
            view.keep_shown = true;
        } else if !self.color_keep || view.color_keep.as_ref().is_some_and(|k| k.size != px) {
            // Off, or the panel changed size: the old picture is of no use.
            view.color_keep = None;
        }

        // The timer ring's states, for the app's live-render panel (two bits a slot).
        if let Some(o) = &self.timer_states_out {
            let packed = view.timing.iter().take(16).enumerate().fold(0u32, |acc, (k, t)| {
                let st = match t.state {
                    TimingState::Idle => 0,
                    TimingState::Recorded => 1,
                    TimingState::Mapping => 2,
                    TimingState::Ready => 3,
                };
                acc | (st << (2 * k))
            });
            o.store(packed, std::sync::atomic::Ordering::Relaxed);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(r) = resources.get::<Renderer>() {
            if let Some(view) = r.views.get(&self.view_id) {
                // The size this panel is drawn at: what the next frame's kept picture is made at.
                let vp = info.viewport_in_pixels();
                let px = [vp.width_px.max(0) as u32, vp.height_px.max(0) as u32];
                view.paint_px.store(((px[0] as u64) << 32) | px[1] as u64, std::sync::atomic::Ordering::Relaxed);
                // Progressive on-settle supersampling: present the running AVERAGE instead of a
                // single frame's color (see `MandelbrotParams::accum_present`). A plain blit of the
                // accumulator to the surface.
                if self.accum_present {
                    if let Some(a) = &view.accum {
                        render_pass.set_pipeline(&r.present_pipeline);
                        render_pass.set_bind_group(0, &a.present_bg[a.latest], &[]);
                        render_pass.draw(0..3, 0..1);
                        return;
                    }
                }
                // The kept picture (`ViewResources::color_keep`), when this frame's inputs are the
                // ones it was colored at and the panel is the size it was made at.
                if view.keep_shown {
                    if let Some(k) = view.color_keep.as_ref().filter(|k| k.size == px && k.sig.is_some()) {
                        render_pass.set_pipeline(&r.present_pipeline);
                        render_pass.set_bind_group(0, &k.bg, &[]);
                        render_pass.draw(0..3, 0..1);
                        return;
                    }
                }
                // Present-gate: while a composite builds invisibly in the live G-buffer, the
                // screen samples the HOLD snapshot instead (see `MandelbrotParams::display_hold`),
                // by the frame's own rule (`serves_hold`): a snapshot the app no longer verifies, or
                // of another view, is not shown, and the live texture is.
                let bg = match &view.hold {
                    Some(h) if serves_hold(self.display_hold, self.hold_verified, Some(h.stamp_ok)) => &h.bg,
                    _ => &view.color_bg,
                };
                render_pass.set_pipeline(r.color_pair_for(self.color_hook.as_ref().map(|h| h.key)).built(self.angle_lines()));
                render_pass.set_bind_group(0, bg, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
    }
}

/// Whether this device can run the live chunked (iteration-range) path — it granted the 48-byte
/// color-attachment limit the three state targets need. The app gates `chunk_range` on this;
/// below it, `prepare` clamps a chunk-requesting dispatch to its per-frame step instead.
pub fn chunking_available(device: &wgpu::Device) -> bool {
    device.limits().max_color_attachment_bytes_per_sample >= 48
}

/// Can the MODE-2 (floatexp) chunked path run here? It needs a FOURTH `Rgba32Float` state target,
/// because floatexp chunk state does not fit in three: δz mantissa (4 floats) + δz exponent (1) +
/// derivative mantissa (4) + derivative exponent (1) + status/iter (2) + `ref_n` (1) = 13 against the
/// 12 that three targets hold. Mode 2 does not need to store full `z` (it is reconstructible as
/// `reference[ref_n] + δz`), which frees one target — but the two floatexp exponents still compete
/// for a single free channel, and they cannot share one: an f32 holds integers exactly only to 2^24,
/// so two fields get 12 bits each, while at 1e1105 the binary exponent is already ≈ −3670 and needs
/// 13. Hence four targets, 64 bytes/sample.
///
/// Separate from [`chunking_available`] on purpose: a device that can do the 48-byte direct/mode-0
/// path but not 64 keeps that path and loses only this one, rather than losing both.
pub fn chunking_mode2_available(device: &wgpu::Device) -> bool {
    device.limits().max_color_attachment_bytes_per_sample >= 64
}

/// Storage buffers the renderer binds in one shader stage: the iteration pass's reference orbit and
/// counters, the color pass's two. A device that offers fewer cannot build the renderer (the app
/// checks before it tries, and says so: an OpenGL device asked for WebGL2's limits offered 0, the
/// 2026-11-08 laptop crash).
pub const STORAGE_BUFFERS_PER_STAGE: u32 = 2;

pub fn install_renderer(render_state: &egui_wgpu::RenderState) {
    install_prepared_renderer(render_state, prepare_renderer(&render_state.device, &render_state.queue, render_state.target_format));
}

/// The live renderer with its pipelines built, by [`prepare_renderer`], for [`install_prepared_renderer`].
pub struct PreparedRenderer(Renderer);

/// Build the live renderer: its pipelines are most of start-up's time, seconds when the driver's
/// shader cache is cold (10 s on the RTX 3080 and the RX 6800 XT after an update). Any thread but
/// OpenGL's may call it (see [`compile_custom_async`]), so the window can show itself meanwhile.
/// The product-fusion probe ([`detect_product_fusion`]) must have run on this device first.
pub fn prepare_renderer(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> PreparedRenderer {
    PreparedRenderer(Renderer::new(device, queue, format))
}

/// Give the window the renderer [`prepare_renderer`] built: from here on its paint callbacks draw.
pub fn install_prepared_renderer(render_state: &egui_wgpu::RenderState, prepared: PreparedRenderer) {
    render_state.renderer.write().callback_resources.insert(prepared.0);
}

/// Whether the window has its renderer yet ([`install_prepared_renderer`]).
pub fn renderer_installed(render_state: &egui_wgpu::RenderState) -> bool {
    render_state.renderer.read().callback_resources.get::<Renderer>().is_some()
}

/// A custom formula's pipelines, compiled off the render thread by [`compile_custom_async`].
pub struct PreparedCustom(CustomPipelines);

impl PreparedCustom {
    /// The shader key the pipelines were built from (`CustomShader::key`).
    pub fn key(&self) -> u64 {
        self.0.key
    }
}

/// The live renderer's whole-frame iterate pipeline for one precision mode, lent with the bind-group
/// layout it was built against, so the start-up speed probe can time passes through it
/// ([`render_iter_probe`]) instead of compiling its own.
#[derive(Clone)]
pub struct LiveIterPipeline {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) iter_bgl: wgpu::BindGroupLayout,
}

/// [`LiveIterPipeline`] for `mode` (the half that serves it where the pipelines are split by
/// precision mode, `iter_split`); `None` before the renderer is installed.
pub fn live_iter_pipeline(render_state: &egui_wgpu::RenderState, mode: u32) -> Option<LiveIterPipeline> {
    let guard = render_state.renderer.read();
    let r = guard.callback_resources.get::<Renderer>()?;
    Some(LiveIterPipeline { pipeline: r.iter_pipeline.for_mode(mode).clone(), iter_bgl: r.iter_bgl.clone() })
}

/// Compile `shader`'s pipelines on a worker thread, against the live renderer's own bind-group
/// layouts, and deliver them on the returned channel. The render thread otherwise builds them on
/// the first frame that draws the formula — ~0.8 s on the RTX 3080 before mode 2 (`fs_iterate`,
/// the chunk pass and its resolve; design/custom-formulas.md §5.1), more with the floatexp chunk
/// pair, a frozen window on every Apply. Another parameter value is the same module, compiled once
/// ([`custom_ready`]). `None` when the renderer is not installed yet, on OpenGL (see
/// the body), or the thread could not start (the render thread's own build still covers it).
pub fn compile_custom_async(
    render_state: &egui_wgpu::RenderState,
    shader: std::sync::Arc<custom::CustomShader>,
) -> Option<std::sync::mpsc::Receiver<PreparedCustom>> {
    // ⛔Not on OpenGL. wgpu's OpenGL backend holds one context behind a lock for every call and
    // PANICS when a thread waits more than a second for it (wgpu-hal 24, CONTEXT_LOCK_TIMEOUT_SECS),
    // and a worker linking these pipelines holds it for seconds on a slow driver: on Intel HD
    // Graphics 4400 the UI walk's formula-apply-async step died with "Could not lock adapter
    // context" (2026-11-10). There the render thread compiles them, as with no renderer installed
    // (the app's update, `prepare_custom_now`: 2.6 s on that card, a frozen window but no crash).
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return None;
    }
    let (iter_bgl, state_bgl, state_bgl4) = {
        let guard = render_state.renderer.read();
        let r = guard.callback_resources.get::<Renderer>()?;
        (r.iter_bgl.clone(), r.state_bgl.clone(), r.state_bgl4.clone())
    };
    let device = render_state.device.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("fd-custom-compile".into())
        .spawn(move || {
            let _ = tx.send(PreparedCustom(CustomPipelines::new(&device, &iter_bgl, &state_bgl, &state_bgl4, &shader)));
        })
        .ok()?;
    Some(rx)
}

/// Whether the renderer already holds `shader`'s pipelines: it drew this formula last, with
/// whatever parameter values.
pub fn custom_ready(render_state: &egui_wgpu::RenderState, shader: &custom::CustomShader) -> bool {
    let guard = render_state.renderer.read();
    guard.callback_resources.get::<Renderer>().is_some_and(|r| r.custom.as_ref().map(|p| p.key) == Some(shader.key))
}

/// Make sure the renderer holds `shader`'s pipelines, compiling them HERE, on the caller's thread,
/// if it does not — `true` when it compiled. For the ways into a custom formula that switch the
/// view at once (a saved session, a view file, `--formula`): the app calls this in its update and
/// knows the time was a compile, where the paint callback's own fallback build is an unexplained
/// ~1.4 s frame that the live renderer's stall guards read as a GPU pass in the lethal band.
pub fn prepare_custom_now(render_state: &egui_wgpu::RenderState, shader: &custom::CustomShader) -> bool {
    let layouts = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        if r.custom.as_ref().map(|p| p.key) == Some(shader.key) {
            return false;
        }
        (r.iter_bgl.clone(), r.state_bgl.clone(), r.state_bgl4.clone())
    };
    let built = CustomPipelines::new(&render_state.device, &layouts.0, &layouts.1, &layouts.2, shader);
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.custom = Some(built);
    }
    true
}

/// Make sure the live renderer holds `hook`'s color pipeline, building it HERE, on the caller's
/// thread, if it does not: `true` when it built. The app calls this in its update when the hook
/// changes (a load, a save of the file), so the paint callback never compiles. A color-only module:
/// milliseconds, not the iterate pipelines' seconds.
pub fn prepare_color_hook_now(render_state: &egui_wgpu::RenderState, hook: &color_hook::ColorHook) -> bool {
    let (layout, format) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        if r.hook.as_ref().map(|p| p.key) == Some(hook.key) {
            return false;
        }
        (r.color_layout.clone(), r.target_format)
    };
    let built = HookPipeline::new(&render_state.device, &layout, format, hook);
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.hook = Some(built);
    }
    true
}

/// Hand pipelines from [`compile_custom_async`] to the renderer: the next frame that draws that
/// formula uses them instead of compiling. They replace the renderer's current custom pipelines,
/// so install them in the same update that switches the view to their formula.
pub fn install_custom(render_state: &egui_wgpu::RenderState, prepared: PreparedCustom) {
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.custom = Some(prepared.0);
    }
}

pub fn add_mandelbrot(painter: &egui::Painter, rect: egui::Rect, params: MandelbrotParams) {
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, params));
}

