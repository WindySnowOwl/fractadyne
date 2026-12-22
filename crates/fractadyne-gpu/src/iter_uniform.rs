//! The iterate pass's uniform and the row packers that fill it: `IterUniforms`, the masses and optics rows, the trap, drum, outline and tail rows, the band and statistic words, the angle words, the count base, basins, the strip map, the renorm, and the shader switches.

use super::*;

/// The Rust/WGSL uniform-layout gate — see the module's own docs.
#[cfg(test)]
#[path = "../tests/unit/iter_uniform/uniform_layout_tests.rs"]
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
#[path = "../tests/unit/iter_uniform/basin_rows_tests.rs"]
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
#[path = "../tests/unit/iter_uniform/count_base_tests.rs"]
mod count_base_tests;
#[cfg(test)]
#[path = "../tests/unit/iter_uniform/angle_words_tests.rs"]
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
#[path = "../tests/unit/iter_uniform/ref_fold_tests.rs"]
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
#[path = "../tests/unit/iter_uniform/crit_span_tests.rs"]
mod crit_span_tests;

/// How many of `len` slots placed at slot `at` a reference buffer of `cap` slots holds.
pub(crate) fn slots_that_fit(at: usize, len: usize, cap: u64) -> usize {
    cap.saturating_sub(at as u64).min(len as u64) as usize
}

/// Which parts of a reference upload the buffer holds WHOLE ([`ref_fits`]). ⛔The shader takes its
/// next index and its step from a tree's nodes and an outline's cells, so a part cut short is one it
/// must not read at all: a node of zeros is a step of no iterations, taken forever.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RefFits {
    /// What follows the orbit: the BLA tree.
    pub(crate) tree: bool,
    /// The u-space tree after it.
    pub(crate) rn_tree: bool,
    /// The trap outline, at `outline_base`.
    pub(crate) outline: bool,
}

/// Which parts fit a buffer of `cap` slots, given each part's length and where the outline starts:
/// the uniform turns off the others, and the frame draws without them (more slowly without a tree,
/// round a point without an outline).
pub(crate) fn ref_fits(orbit: usize, tree: usize, rn_tree: usize, outline: (usize, usize), cap: u64) -> RefFits {
    let whole = |at: usize, len: usize| slots_that_fit(at, len, cap) == len;
    RefFits {
        tree: whole(orbit, tree),
        rn_tree: whole(orbit + tree, rn_tree),
        outline: whole(outline.0, outline.1),
    }
}

#[cfg(test)]
#[path = "../tests/unit/iter_uniform/ref_fits_tests.rs"]
mod ref_fits_tests;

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
