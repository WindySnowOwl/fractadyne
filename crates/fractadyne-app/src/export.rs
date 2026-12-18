//! Export & view-state I/O: render-to-file (PNG/EXR, foreground + background worker),
//! the reloadable view-metadata blob (embedded in exports, also used by bookmarks/.fdn),
//! and Open-view. (The gallery browser stays with its UI in main.rs.)

use crate::{
    separate_paths, stitch_side_by_side, version_string, ExportFormat, ExportJob, FractadyneApp,
    FractalKind,
};

/// A deep single-view export whose bignum reference orbit is being built off the main thread (it can
/// take minutes at extreme depth). Held while `rx` is pending; when the reference lands the request
/// is assembled (reusing it — no rebuild) and the render dispatched to a worker. Keeps the UI
/// responsive instead of freezing the whole app during the reference build.
pub(crate) struct ExportPrep {
    /// The deep MAP-view reference, building off-thread.
    pub rx: std::sync::mpsc::Receiver<crate::render::RecomputeResult>,
    pub map_vp: fractadyne_core::Viewport,
    /// Single-view Julia flag (the dual map is always Mandelbrot, so `false` there).
    pub julia_mode: bool,
    /// `Some` ⇒ dual export: the Julia panel to render + combine (usually shallow → builds instantly).
    pub julia_vp: Option<fractadyne_core::Viewport>,
    pub dual_mode: crate::DualExport,
    pub path: std::path::PathBuf,
    /// The Julia parameter, and the export's width, height and supersampling, when Export was
    /// pressed. The requests are built only when the reference lands, which at depth is minutes
    /// later, and read the app as it is then: an unpinned Julia panel follows the cursor, so the
    /// export rendered wherever the mouse had wandered meanwhile (reported 2026-11-07).
    pub julia_c: (f64, f64),
    pub size: (u32, u32, u32),
}

/// The view text an export embeds in its file(s), for the view it was STARTED on (review
/// 2026-11-16, findings 4 and 8): `main` for the picture (a single view, or a dual view's
/// side-by-side picture, or a Separate export's map file — with the Julia pane's camera, so a reload
/// restores both panes), and `julia` for a Separate export's `_julia` file, which is a picture of the
/// Julia set alone and reopens as one.
#[derive(Clone)]
pub(crate) struct ExportMeta {
    pub main: String,
    pub julia: Option<String>,
}

impl ExportMeta {
    /// The text for a Separate export's `_julia` file (the main text when there is none).
    pub(crate) fn julia_file(&self) -> &str {
        self.julia.as_deref().unwrap_or(&self.main)
    }
}

/// Pre-rasterized "Fd" brand mark for stamping into exports: premultiplied **linear** RGBA at a
/// high resolution (downscaled per export). Built once on the main thread from the egui font atlas
/// (same glyphs as the live-view watermark), then blended by the export worker — which has no egui
/// context — via [`stamp_watermark`].
#[derive(Clone)]
pub(crate) struct WmOverlay {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>, // premultiplied, linear
}

/// Rasterize the "Fd" mark (F in brand text, d in amber) from the egui font atlas into a
/// premultiplied-linear overlay with a soft dark halo (so it stays legible on any background).
pub(crate) fn build_watermark_overlay(ctx: &egui::Context) -> Option<WmOverlay> {
    let ppp = ctx.pixels_per_point();
    let pts = 40.0_f32; // layout size in points; rasterized at pts*ppp texels, downscaled per export
    let galley =
        ctx.fonts(|f| f.layout_job(crate::theme::brand_mark_job(pts, crate::theme::BRAND_TEXT, crate::theme::BRAND_ACCENT)));
    let pad = (pts * ppp * 0.20).ceil() as i32;
    let gw = (galley.size().x * ppp).ceil() as i32;
    let gh = (galley.size().y * ppp).ceil() as i32;
    let w = (gw + 2 * pad).max(1) as usize;
    let h = (gh + 2 * pad).max(1) as usize;
    // Straight-alpha linear glyph layer: rgb = linear color, a = coverage.
    let mut glyph = vec![[0.0f32; 4]; w * h];
    ctx.fonts(|f| {
        let atlas = f.image();
        let aw = atlas.size[0];
        for row in &galley.rows {
            for g in &row.glyphs {
                let uv = g.uv_rect;
                if uv.max[0] <= uv.min[0] || uv.max[1] <= uv.min[1] {
                    continue;
                }
                let lin = egui::Rgba::from(
                    galley.job.sections.get(g.section_index as usize)
                        .map(|s| s.format.color).unwrap_or(egui::Color32::WHITE),
                );
                let ox = ((g.pos.x + uv.offset.x) * ppp).round() as i32 + pad;
                let oy = ((g.pos.y + uv.offset.y) * ppp).round() as i32 + pad;
                for ty in uv.min[1]..uv.max[1] {
                    for tx in uv.min[0]..uv.max[0] {
                        let cov = atlas.pixels[ty as usize * aw + tx as usize];
                        if cov <= 0.0 {
                            continue;
                        }
                        let dx = ox + (tx - uv.min[0]) as i32;
                        let dy = oy + (ty - uv.min[1]) as i32;
                        if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 {
                            continue;
                        }
                        let p = &mut glyph[dy as usize * w + dx as usize];
                        if cov > p[3] {
                            *p = [lin.r(), lin.g(), lin.b(), cov];
                        }
                    }
                }
            }
        }
    });
    // Soft halo = box-blurred glyph coverage; composite the glyph over a translucent black halo.
    let radius = (pts * ppp * 0.09).round().max(1.0) as i32;
    let halo = blur_coverage(&glyph, w, h, radius);
    let mut px = vec![[0.0f32; 4]; w * h];
    for i in 0..w * h {
        let ga = glyph[i][3];
        let ha = (halo[i] * 0.60).min(1.0); // dark halo strength
        // glyph (premult) over black halo (premult rgb = 0): rgb = glyph.rgb*ga; a = ga + ha(1-ga)
        px[i] = [glyph[i][0] * ga, glyph[i][1] * ga, glyph[i][2] * ga, ga + ha * (1.0 - ga)];
    }
    Some(WmOverlay { w, h, px })
}

/// Separable box blur of the coverage (alpha) channel — the halo footprint.
fn blur_coverage(src: &[[f32; 4]], w: usize, h: usize, r: i32) -> Vec<f32> {
    let mut a: Vec<f32> = src.iter().map(|p| p[3]).collect();
    let mut tmp = vec![0.0f32; w * h];
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for k in -r..=r {
                let xx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                s += a[y * w + xx];
            }
            tmp[y * w + x] = s * norm;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for k in -r..=r {
                let yy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                s += tmp[yy * w + x];
            }
            a[y * w + x] = s * norm;
        }
    }
    a
}

/// Alpha-blend the pre-rasterized mark into the lower-right of a **linear** RGBA export buffer.
/// Height scales to ~2.6% of the image (matching the live view); area-averaged downscale.
pub(crate) fn stamp_watermark(pixels: &mut [f32], w: u32, h: u32, ov: &WmOverlay) {
    if ov.w == 0 || ov.h == 0 || w == 0 || h == 0 {
        return;
    }
    // Below h=80 the 16-px floor exceeds the 20% ceiling — clamp panics on min > max.
    // (Found by the v0.2.7 panic hook's first catch: a 64×36 CLI render.)
    let th_max = (h as f32) * 0.2;
    let th = (h as f32 * 0.026).clamp(16.0f32.min(th_max), th_max);
    let scale = th / ov.h as f32; // < 1 (downscale)
    let tw = (ov.w as f32 * scale).round() as i32;
    let th = th.round() as i32;
    if tw <= 0 || th <= 0 {
        return;
    }
    let margin_x = (w as f32 * 0.012).round() as i32;
    let margin_y = (h as f32 * 0.012).round() as i32;
    let x0 = w as i32 - tw - margin_x;
    let y0 = h as i32 - th - margin_y;
    let inv = ov.w as f32 / tw as f32; // source texels per dest pixel
    for dy in 0..th {
        for dx in 0..tw {
            // Area-average the source footprint for this dest pixel.
            let sx0 = (dx as f32 * inv) as i32;
            let sx1 = (((dx + 1) as f32 * inv) as i32).max(sx0 + 1).min(ov.w as i32);
            let sy0 = (dy as f32 * inv) as i32;
            let sy1 = (((dy + 1) as f32 * inv) as i32).max(sy0 + 1).min(ov.h as i32);
            let (mut acc, mut n) = ([0.0f32; 4], 0.0f32);
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let s = ov.px[sy as usize * ov.w + sx as usize];
                    acc[0] += s[0]; acc[1] += s[1]; acc[2] += s[2]; acc[3] += s[3];
                    n += 1.0;
                }
            }
            if n == 0.0 {
                continue;
            }
            let src = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n]; // premultiplied linear
            let (px_, py) = (x0 + dx, y0 + dy);
            if px_ < 0 || py < 0 || px_ >= w as i32 || py >= h as i32 {
                continue;
            }
            let idx = (py as usize * w as usize + px_ as usize) * 4;
            let ia = 1.0 - src[3];
            pixels[idx] = src[0] + pixels[idx] * ia;
            pixels[idx + 1] = src[1] + pixels[idx + 1] * ia;
            pixels[idx + 2] = src[2] + pixels[idx + 2] * ia;
            // leave alpha channel (export is opaque)
        }
    }
}

/// Version of the reloadable view-metadata format (the `format_version=` field shared by
/// exports, `.fdn` locations and bookmarks). Bump ONLY on a breaking change to an existing
/// field's meaning or units — purely additive new keys don't need it (the allow-list reader
/// ignores unknown keys and defaults missing ones, so old and new builds interoperate).
/// A file whose `format_version` exceeds this is from a newer build: we still load the
/// fields we recognize, but warn the user that newer settings/semantics may not apply.
///
/// 2 — `fractal=Custom`, with `formula=` / `formula_params=`. Written ONLY by a Custom view
/// ([`VIEW_FORMAT_PLAIN`] otherwise), so every other file is format 1 byte for byte and loads
/// without a word in every build. Bumped although the keys are additive because an older reader
/// cannot honor the new `fractal` value and does not fail: v0.3.0-beta.9 keeps the family it is
/// showing when the name is unknown, so a shared custom view opened as, say, Mandelbrot at those
/// coordinates, with only an "unknown key: formula" note. Format 2 makes it say "saved by a newer
/// Fractadyne" instead. A view of a power family ("Burning Ship 3", design/power-families.md)
/// writes it for the same reason: a build without that family keeps showing another.
///
/// 3 — `fractal=Life` (design/automata.md), with `rule=`, `pattern=`, `pattern_generation=`,
/// `generation=`, `pattern_name=`. Written only by a Life view, for the same reason as 2: an older
/// build would show some escape-time family at the coordinates of a universe.
///
/// 4 — `fractal=L-system` (design/lsystems.md), with `lsystem=` (the system's text, one escaped
/// line), `lsystem_order=`, `lsystem_angle=`, `lsystem_width=`, `lsystem_colour=`. Written only by
/// an L-system view, for the same reason again.
///
/// 5 — a coloring hook (coloring plan B10): `coloring_hook=` (its WGSL text, one escaped line) and
/// `coloring_hook_params=` (p1..p4). Written only by a view colored through one, for the same reason:
/// an older build would show the method's colors and say only "unknown key".
///
/// 6 — `light_angle=` in degrees, counterclockwise from the right (radians before; user,
/// 2026-11-28). Written only by a view that writes the key (the relief light on); a file of an
/// earlier format holds radians, which the reader converts.
///
/// 7 — `rotation=` (degrees, positive turning the picture counterclockwise; design/view-rotation.md)
/// and `julia_view_rotation=` for a dual view's Julia pane. Written only by a turned view, for the
/// reason of 2: an older build would show it unturned and say only "unknown key". A file without
/// the key is unturned: the reader sets 0, never keeps the rotation on screen.
///
/// 8 — `formula_slice=` (a custom formula's slice, `formula_slice::Slice::line`). Written only by a
/// sliced view, for the reason of 2: an older build would draw the formula untilted. A file
/// without the key has none.
///
/// 9 — `mass1=` .. `mass4=` and `masses_falloff=` (design/masses.md §15, `masses_text`): the masses
/// that pull, push or swirl the orbits, each number exact. Written only by a view with masses, for
/// the reason of 2: an older build would draw the plain set. A file without the keys has none: the
/// reader never keeps the masses on screen.
///
/// 10 — `masses_momentum=` (design/masses.md §17): the momentum an orbit keeps of its last pull.
/// Written only with momentum, for the reason of 2: an older build would draw the masses without it.
///
/// 11 — the masses' motion (design/masses.md §18): each `massN=` line's sixth to eighth numbers (the
/// start velocity and the pin) and `masses_time=`. Written only by masses that move, for the reason
/// of 2: an older build would draw them where they start.
///
/// 12 — `element1=` .. `element4=` and `elements_softness=` (design/optics.md step 5, `masses_text`):
/// the mirrors and lenses, each in the command line's form with every number exact and its side when
/// it acts from one side only. Written only by a view with elements, for the reason of 2: an older
/// build would draw the picture without them.
pub(crate) const VIEW_FORMAT_VERSION: u32 = 12;
/// What a view with mirrors or lenses writes (format 12), whatever else it is.
pub(crate) const VIEW_FORMAT_OPTICS: u32 = 12;
/// What a view with masses writes (format 9), whatever else it is.
pub(crate) const VIEW_FORMAT_MASSES: u32 = 9;
/// What a view whose masses have momentum writes (format 10), whatever else it is.
pub(crate) const VIEW_FORMAT_MOMENTUM: u32 = 10;
/// What a view whose masses move writes (format 11), whatever else it is.
pub(crate) const VIEW_FORMAT_MOTION: u32 = 11;
/// What a sliced view writes (format 8), whatever else it is.
pub(crate) const VIEW_FORMAT_SLICE: u32 = 8;
/// What a turned view writes (format 7), whatever else it is.
pub(crate) const VIEW_FORMAT_ROTATION: u32 = 7;

/// A view file's rotation key: absent, unturned (0); a number, wrapped into (−180, 180]; anything
/// else, unturned and reported.
fn read_rotation(value: Option<String>, report: &mut ViewLoad) -> f64 {
    match value.map(|s| s.trim().parse::<f64>()) {
        None => 0.0,
        Some(Ok(d)) if d.is_finite() => fractadyne_core::wrap_rotation(d),
        Some(_) => {
            report.clamped.push("rotation");
            0.0
        }
    }
}
/// What a view with the relief light's angle in it writes (format 6), whatever else it is.
pub(crate) const VIEW_FORMAT_LIGHT_DEGREES: u32 = 6;
/// What an L-system view writes (format 4, unchanged by format 5).
pub(crate) const VIEW_FORMAT_LSYSTEM: u32 = 4;
/// What a view colored through a coloring hook writes (format 5), whatever its family.
pub(crate) const VIEW_FORMAT_HOOK: u32 = 5;
/// What a Life view writes (format 3, unchanged by format 4).
pub(crate) const VIEW_FORMAT_LIFE: u32 = 3;
/// What a custom-formula or power-family view writes (format 2, unchanged by format 3).
pub(crate) const VIEW_FORMAT_CUSTOM: u32 = 2;
/// The format a view that is not a custom formula writes: nothing in it needs format 2.
pub(crate) const VIEW_FORMAT_PLAIN: u32 = 1;
/// The largest pattern a view file carries inline (RLE characters), well inside what a location
/// text may be (`SHARE_MAX`); a larger universe is saved as a pattern file instead.
pub(crate) const MAX_VIEW_PATTERN: usize = 128 * 1024;

/// Largest zoom depth (octaves = log2 of magnification) accepted from an untrusted view
/// file. Past this the bignum working precision (∝ octaves) would balloon into a memory
/// DoS, so a hostile/garbage `upp_log2` is clamped here. ~10× the deepest validated zoom
/// (`--validate-deep` reaches 1e1000000× ≈ 3.3e6 octaves), so no real location is affected.
pub(crate) const MAX_LOAD_OCTAVES: f64 = 3.4e7;

/// Upper bound on `max_iter` accepted from an untrusted view file (an absurd value would
/// make an export grind for hours / exhaust the iteration budget). Well above any real use.
const MAX_LOAD_ITER: u32 = 10_000_000;

/// Wall-clock budget for an export's multi-reference glitch-correction loop. Correction runs
// (The 120 s `GLITCH_CORRECT_BUDGET` wall clock lived here until v0.2.41-beta.11. A
// wall-clock cut made corrected output load-dependent — two runs of the same binary at
// e4000 differed by 3–101 bytes — so the bound is now WORK, admission-priced: see
// `render::CorrectionBudget` and the `GLITCH_CPU_BUDGET`/`GLITCH_GPU_BUDGET` tunables.)

/// Report from restoring view metadata, so callers can surface anything noteworthy
/// (a newer file format, clamped values, unrecognized fields) instead of loading silently.
#[derive(Default)]
pub(crate) struct ViewLoad {
    /// `Some(v)` if the file's `format_version` exceeds this build's (loaded best-effort).
    pub(crate) newer: Option<u32>,
    /// Human-readable names of fields whose value was out of range and clamped/rejected.
    pub(crate) clamped: Vec<&'static str>,
    /// Unrecognized keys present in the file (a typo, or a newer format's new fields).
    pub(crate) unknown: Vec<String>,
    /// ⭐**Positional complaints**: a line that is not a comment and carries no `=`, a value
    /// that is not the number its key requires, a duplicated key. Each names the LINE and
    /// COLUMN, because "invalid file" is not something a person can act on and "line 7, col 11:
    /// center_re is not a number" is.
    pub(crate) problems: Vec<String>,
    /// A summary of copy-and-paste damage that was repaired on the way in (smart quotes, a
    /// Unicode minus sign, a zero-width space). ⭐Reported even though the load SUCCEEDED — the
    /// user needs to know their clipboard is mangling data, because it will happen again.
    pub(crate) repairs: Option<String>,
    /// The text carried a BEGIN marker but no END: almost certainly a truncated paste.
    pub(crate) truncated: bool,
    /// Essential keys the text did not contain at all — what is MISSING, so a partial paste
    /// says what to go back for.
    pub(crate) missing: Vec<&'static str>,
}

impl ViewLoad {
    /// A short summary of anything noteworthy, or `None` when the load was fully clean.
    pub(crate) fn note(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(v) = self.newer {
            parts.push(format!(
                "saved by a newer Fractadyne (format v{v}); some settings may not apply — consider updating"
            ));
        }
        if !self.clamped.is_empty() {
            parts.push(format!("clamped out-of-range {}", self.clamped.join(", ")));
        }
        if !self.unknown.is_empty() {
            parts.push(format!("ignored unknown field(s): {}", self.unknown.join(", ")));
        }
        // ⚠Ordered worst-first: a truncated paste explains every other complaint below it, so
        // it must not be buried under a list of missing fields it already accounts for.
        if self.truncated {
            parts.insert(
                0,
                "the text ends before the END marker — the paste looks truncated".to_string(),
            );
        }
        if !self.missing.is_empty() {
            parts.push(format!("missing: {}", self.missing.join(", ")));
        }
        if !self.problems.is_empty() {
            parts.push(self.problems.join("; "));
        }
        if let Some(r) = &self.repairs {
            parts.push(r.clone());
        }
        (!parts.is_empty()).then(|| parts.join("; "))
    }
}

/// Keys the view-metadata reader understands; anything else in a file is reported as unknown.
pub(crate) const KNOWN_VIEW_KEYS: &[&str] = &[
    "app", "version", "format_version", "saved_unix", "saved", "notes", "fractal", "julia",
    "julia_c_re", "julia_c_im", "center_re", "center_im", "upp", "upp_log2", "zoom", "max_iter",
    "auto_iter", "palette", "palette_id", "cycle", "offset", "aa", "palette_custom", "thumb", "checksum",
    // "Divide iterations", written only when it is not 1 (so an ordinary view is byte-identical to
    // one written before the key existed).
    "iter_div",
    // The center's source EXPRESSION and its offset from that anchor, when the center was entered
    // as a re-derivable expression. Optional and written IN ADDITION to `center_re`/`center_im`, so
    // an older reader still lands on the resolved decimal; a newer one re-derives at the view's
    // precision so a deeper zoom of the same file stays exact. See `CenterExpr`.
    "center_re_expr", "center_im_expr", "center_re_offset", "center_im_offset",
    // Pre-v0.2.20 spellings, still read. See `LEGACY_VIEW_KEYS`.
    "center_x", "center_y",
    // A custom formula's source text (one line, `\n`/`\\` escaped) and its parameters p1…p5 as
    // `re,im;re,im;…`. Written only with `fractal=Custom`, so a built-in view is unchanged.
    "formula", "formula_params",
    // Its slice, where it has one (format 8).
    "formula_slice",
    // The masses (format 9, `masses_text`): `X,Y,PULL,SWIRL,SOFT` each, and how their pull falls off.
    "mass1",
    "mass2",
    "mass3",
    "mass4",
    "masses_falloff",
    // Their momentum (format 10, design/masses.md §17).
    "masses_momentum",
    // Their motion's time (format 11, design/masses.md §18; the velocities ride on the mass lines).
    "masses_time",
    // The mirrors and lenses (format 12, design/optics.md): one an element, and their softness.
    "element1",
    "element2",
    "element3",
    "element4",
    "elements_softness",
    // A Life universe (format 3): the rule, the cells as one line of RLE runs at
    // `pattern_generation` (their top-left at `pattern_origin`), and the generation on screen —
    // reached again by running the difference, which Life's determinism makes exact.
    "rule", "pattern", "pattern_origin", "pattern_generation", "generation", "pattern_name",
    // Its coloring (design/automata.md §12), written only when it is not State.
    "life_coloring",
    "life_coloring_setting",
    // An L-system (format 4): the system's text (one line, `\n`/`\\` escaped), the order (`auto` or
    // fixed), the angle slider's override, the line width, the coloring.
    "lsystem", "lsystem_order", "lsystem_angle", "lsystem_width", "lsystem_colour",
    // The coloring beyond the palette (`view_coloring`, coloring plan step A1): the method and its
    // settings, the relief light, the distance glow, Duotone or Binary with their two colors, and
    // the live normalization. Each written only when the picture depends on it and it is not the
    // default, so an ordinary view is byte-identical to one written before the keys existed.
    "method", "stripe_freq", "stripe_tail", "stripe_tail_len", "interior", "interior_palette", "interior_fit", "trap",
    // The orbit's shape (coloring plan F3).
    "orbit_shape",
    "shape_tail",
    "shape_tail_len",
    // The inside by its period (coloring plan D3).
    "interior_period_shade",
    "interior_period_strength",
    // The trap's placement (coloring plan F4).
    "trap_x", "trap_y", "trap_rotation", "trap_size", "trap_phase", "trap_harmonics", "trap_sine_harmonics",
    "trap_pivot_x", "trap_pivot_y", "interior_trap_pivot_x", "interior_trap_pivot_y",
    // The vibrating ring's wave, lobes and amplitude (coloring plan §12), the method's trap and the inside's.
    "trap_wave",
    "trap_lobes",
    "trap_amplitude",
    "interior_trap_wave",
    "interior_trap_lobes",
    "interior_trap_amplitude",
    // The ripples' rings (coloring plan §12).
    "trap_rings",
    "interior_trap_rings",
    // The vibrating polygon's sides, edge mode and edges' motion (coloring plan §12).
    "trap_sides",
    "trap_edge_mode",
    "trap_edges",
    "interior_trap_sides",
    "interior_trap_edge_mode",
    "interior_trap_edges",
    // The drum's outline, its mode (m, n) and the square plate's second mode (coloring plan §12).
    "trap_drum",
    "trap_mode_m",
    "trap_mode_n",
    "trap_mode2",
    "trap_mode2_m",
    "trap_mode2_n",
    "interior_trap_drum",
    "interior_trap_mode_m",
    "interior_trap_mode_n",
    "interior_trap_mode2",
    "interior_trap_mode2_m",
    "interior_trap_mode2_n",
    // The trap's tail (coloring plan F4, part 5), the method's trap and the inside's.
    "trap_tail", "trap_tail_len",
    // The inside's own trap (the trap method's inside colored by a trap of its own).
    "interior_trap", "interior_trap_x", "interior_trap_y", "interior_trap_rotation", "interior_trap_size", "interior_trap_phase",
    "interior_trap_harmonics", "interior_trap_sine_harmonics",
    "light", "light_angle", "light_height", "light_steep", "light_steep_px", "light_highlight", "light_shininess", "light_highlight_color",
    "glow", "glow_strength", "glow_width",
    "palette_mode", "palette_lo", "palette_hi", "interior_color",
    "normalize_live", "normalize_fit", "log_scale", "palette_aa",
    "palette_brightness", "palette_contrast", "palette_saturation", "palette_oklab", "julia_linked",
    // The palette map's curve, its wrap and its steps (coloring plan C2); Equalize colors (C6).
    "transfer", "wrap", "steps", "equalize",
    // The Smooth method's band texture (coloring plan E1).
    "band_texture", "band_texture_amount", "band_texture_near",
    // Its statistic layer (coloring plan E3).
    "stat_layer", "stat_layer_blend", "stat_layer_contrast", "stat_layer_opacity",
    // Its statistic bump (coloring plan E4).
    "stat_bump", "stat_bump_height",
    // Its gloss (coloring plan E5).
    "stat_gloss", "stat_gloss_amount",
    // The angle colorings, over any method (coloring plan D1).
    "angle_phase", "binary_decomposition", "binary_decomposition_strength",
    // Edge shading (coloring plan C3).
    "edge", "edge_inside", "edge_width", "edge_strength", "edge_curve", "edge_color",
    // Equipotential lines (coloring plan C10).
    "equipotentials", "equipotential_spacing", "equipotential_width", "equipotential_strength", "equipotential_color",
    // ...and the rays among them (coloring plan D1).
    "equipotential_rays",
    // The dual view (2026-11-16, review finding 8): the layout and the Julia pane's own camera,
    // written only for a dual view, so a single view is byte-identical to one written before.
    "dual", "dual_split", "julia_view_center_re", "julia_view_center_im", "julia_view_upp_log2",
    // The view's rotation and the Julia pane's (format 7, design/view-rotation.md), degrees,
    // written only when turned.
    "rotation", "julia_view_rotation",
    // A coloring hook (format 5): its WGSL text (one line, `\n`/`\\` escaped) and its parameters
    // p1..p4. Written only for a view colored through one.
    "coloring_hook", "coloring_hook_params",
    // The trap's outline (coloring plan F4, part 4): its text (`fractadyne_core::outline`) and what
    // it was loaded from. Written only when a trap the picture uses is the outline.
    "trap_outline", "trap_outline_name",
];

/// Without these a "view" is not a view. Their absence is reported by NAME, so a paste that
/// lost its tail says what to go back for instead of silently landing somewhere else.
pub(crate) const ESSENTIAL_VIEW_KEYS: &[&str] = &["center_re", "center_im"];

/// Keys a PREVIOUS version of Fractadyne wrote, mapped to their current names: `(old, new)`.
///
/// ⛔⭐⭐**A rename without an alias orphans every file already written.** `v0.2.20` moved the
/// center from `center_x`/`center_y` to `center_re`/`center_im` — the right call, since Re/Im
/// is what the deep-zoom community and our own `.kfr` output use — but it changed the writer
/// AND the reader in one step and left nothing to read the old spelling. Every `.fdn`, and
/// every exported PNG and EXR, written before that release therefore loaded with its
/// COORDINATES SILENTLY DROPPED: zoom, palette and iteration count applied, and the view stayed
/// wherever it happened to be. Our own shipped sample location was one of them, unnoticed for
/// fifty-two releases, and it is the file the README points new users at.
///
/// ⭐**Read-only.** The writer emits the current names and only those; this exists so old data
/// keeps working, not so the format has two spellings going forward.
///
/// ⚠**The new name wins when both are present**, so a file carrying both (nothing we write,
/// but a hand-merged one might) is read as the version that wrote the newer key.
pub(crate) const LEGACY_VIEW_KEYS: &[(&str, &str)] =
    &[("center_x", "center_re"), ("center_y", "center_im")];

/// What each key's value has to BE, so an unreadable one is reported with a position instead of
/// being silently skipped.
///
/// ⛔⭐⭐**This is the `.and_then(|s| s.parse().ok())` trap, one layer out.** That idiom makes an
/// unreadable value indistinguishable from an absent one — the defect closed in `01add37` across
/// ~20 CLI options. Every numeric key here is still parsed that way at its own call site (so a
/// bad value keeps the current setting rather than aborting the load), and this table is what
/// makes the difference VISIBLE.
const TYPED_VIEW_KEYS: &[(&str, ValueKind)] = &[
    ("format_version", ValueKind::Uint),
    ("saved_unix", ValueKind::Uint),
    ("julia", ValueKind::Flag),
    ("auto_iter", ValueKind::Flag),
    ("julia_c_re", ValueKind::Float),
    ("julia_c_im", ValueKind::Float),
    ("center_re", ValueKind::BigFloat),
    ("center_im", ValueKind::BigFloat),
    ("center_re_expr", ValueKind::Expr),
    ("center_im_expr", ValueKind::Expr),
    ("center_re_offset", ValueKind::BigFloat),
    ("center_im_offset", ValueKind::BigFloat),
    // The pre-v0.2.20 spellings get the same scrutiny as the current ones.
    ("center_x", ValueKind::BigFloat),
    ("center_y", ValueKind::BigFloat),
    ("upp", ValueKind::Float),
    ("upp_log2", ValueKind::Float),
    ("rotation", ValueKind::Float),
    ("julia_view_rotation", ValueKind::Float),
    ("max_iter", ValueKind::Uint),
    ("palette", ValueKind::Uint),
    ("palette_id", ValueKind::Id),
    ("cycle", ValueKind::Float),
    ("iter_div", ValueKind::Uint),
    ("offset", ValueKind::Float),
    ("aa", ValueKind::Uint),
    ("method", ValueKind::Method),
    ("stripe_freq", ValueKind::Float),
    ("stripe_tail", ValueKind::Flag),
    ("stripe_tail_len", ValueKind::Uint),
    ("orbit_shape", ValueKind::OrbitShape),
    ("shape_tail", ValueKind::Flag),
    ("shape_tail_len", ValueKind::Uint),
    ("interior", ValueKind::Interior),
    ("interior_palette", ValueKind::Id),
    ("interior_fit", ValueKind::Flag),
    ("interior_period_shade", ValueKind::PeriodShade),
    ("interior_period_strength", ValueKind::Float),
    ("trap", ValueKind::Trap),
    ("trap_x", ValueKind::Float),
    ("trap_y", ValueKind::Float),
    ("trap_rotation", ValueKind::Float),
    ("trap_size", ValueKind::Float),
    ("trap_phase", ValueKind::Float),
    ("trap_harmonics", ValueKind::Uint),
    ("trap_sine_harmonics", ValueKind::Uint),
    ("trap_pivot_x", ValueKind::Float),
    ("trap_pivot_y", ValueKind::Float),
    ("interior_trap_pivot_x", ValueKind::Float),
    ("interior_trap_pivot_y", ValueKind::Float),
    ("trap_wave", ValueKind::RingWave),
    ("trap_lobes", ValueKind::Uint),
    ("trap_amplitude", ValueKind::Float),
    ("interior_trap_wave", ValueKind::RingWave),
    ("interior_trap_lobes", ValueKind::Uint),
    ("interior_trap_amplitude", ValueKind::Float),
    ("trap_rings", ValueKind::Uint),
    ("interior_trap_rings", ValueKind::Uint),
    ("trap_sides", ValueKind::Uint),
    ("trap_edge_mode", ValueKind::Uint),
    ("trap_edges", ValueKind::EdgeMotion),
    ("interior_trap_sides", ValueKind::Uint),
    ("interior_trap_edge_mode", ValueKind::Uint),
    ("interior_trap_edges", ValueKind::EdgeMotion),
    ("trap_drum", ValueKind::DrumShape),
    ("trap_mode_m", ValueKind::Uint),
    ("trap_mode_n", ValueKind::Uint),
    ("trap_mode2", ValueKind::Flag),
    ("trap_mode2_m", ValueKind::Uint),
    ("trap_mode2_n", ValueKind::Uint),
    ("interior_trap_drum", ValueKind::DrumShape),
    ("interior_trap_mode_m", ValueKind::Uint),
    ("interior_trap_mode_n", ValueKind::Uint),
    ("interior_trap_mode2", ValueKind::Flag),
    ("interior_trap_mode2_m", ValueKind::Uint),
    ("interior_trap_mode2_n", ValueKind::Uint),
    ("trap_tail", ValueKind::Flag),
    ("trap_tail_len", ValueKind::Uint),
    ("interior_trap", ValueKind::Trap),
    ("interior_trap_x", ValueKind::Float),
    ("interior_trap_y", ValueKind::Float),
    ("interior_trap_rotation", ValueKind::Float),
    ("interior_trap_size", ValueKind::Float),
    ("interior_trap_phase", ValueKind::Float),
    ("interior_trap_harmonics", ValueKind::Uint),
    ("interior_trap_sine_harmonics", ValueKind::Uint),
    ("light", ValueKind::Flag),
    ("light_angle", ValueKind::Float),
    ("light_height", ValueKind::Float),
    ("light_steep", ValueKind::Flag),
    ("light_steep_px", ValueKind::Float),
    ("light_highlight", ValueKind::Float),
    ("light_shininess", ValueKind::Float),
    ("light_highlight_color", ValueKind::Rgb),
    ("glow", ValueKind::Flag),
    ("glow_strength", ValueKind::Float),
    ("glow_width", ValueKind::Float),
    ("palette_mode", ValueKind::PaletteMode),
    ("palette_lo", ValueKind::Rgb),
    ("palette_hi", ValueKind::Rgb),
    ("interior_color", ValueKind::Rgb),
    ("normalize_live", ValueKind::Flag),
    ("normalize_fit", ValueKind::Flag),
    ("log_scale", ValueKind::Flag),
    ("palette_aa", ValueKind::Flag),
    ("palette_brightness", ValueKind::Float),
    ("palette_contrast", ValueKind::Float),
    ("palette_saturation", ValueKind::Float),
    ("palette_oklab", ValueKind::Flag),
    ("julia_linked", ValueKind::Flag),
    ("transfer", ValueKind::Transfer),
    ("wrap", ValueKind::Wrap),
    ("band_texture", ValueKind::BandTexture),
    ("band_texture_amount", ValueKind::Float),
    ("band_texture_near", ValueKind::Float),
    ("stat_layer", ValueKind::BandTexture),
    ("stat_layer_blend", ValueKind::BlendMode),
    ("stat_layer_contrast", ValueKind::Float),
    ("stat_layer_opacity", ValueKind::Float),
    ("stat_bump", ValueKind::BandTexture),
    ("stat_bump_height", ValueKind::Float),
    ("stat_gloss", ValueKind::BandTexture),
    ("stat_gloss_amount", ValueKind::Float),
    ("angle_phase", ValueKind::Float),
    ("binary_decomposition", ValueKind::Flag),
    ("binary_decomposition_strength", ValueKind::Float),
    ("steps", ValueKind::Uint),
    ("equalize", ValueKind::Float),
    ("edge", ValueKind::Flag),
    ("edge_inside", ValueKind::Flag),
    ("edge_width", ValueKind::Float),
    ("edge_strength", ValueKind::Float),
    ("edge_curve", ValueKind::EdgeCurve),
    ("edge_color", ValueKind::Rgb),
    ("equipotentials", ValueKind::Flag),
    ("equipotential_spacing", ValueKind::Float),
    ("equipotential_width", ValueKind::Float),
    ("equipotential_strength", ValueKind::Float),
    ("equipotential_color", ValueKind::Rgb),
    ("equipotential_rays", ValueKind::Flag),
    ("dual", ValueKind::Flag),
    ("dual_split", ValueKind::Float),
    ("julia_view_center_re", ValueKind::BigFloat),
    ("julia_view_center_im", ValueKind::BigFloat),
    ("julia_view_upp_log2", ValueKind::Float),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    Uint,
    Float,
    /// `0` or `1`.
    Flag,
    /// A full-precision decimal, read by `parse_bf`.
    BigFloat,
    /// A coordinate expression (a rational, or one built from `cos`/`sin`/`pi`/`sqrt`/…), read by
    /// `parse_bf` — which also accepts a plain decimal, so this is a strict superset of `BigFloat`
    /// that just reports itself differently when unreadable.
    Expr,
    /// A palette id (`fractadyne_color::Palette::id`): ASCII letters, digits and hyphens.
    Id,
    /// A coloring method's key (`ColorMethod::key`).
    Method,
    /// An orbit trap's key (`TrapType::key`).
    Trap,
    /// What colors the inside (`InteriorMode::key`).
    Interior,
    /// What shades the period's colors inside (`PeriodShade::key`, coloring plan D3).
    PeriodShade,
    /// What the orbit's shape colors by (`ShapeKind::key`, coloring plan F3).
    OrbitShape,
    /// `duotone` or `binary` (`view_coloring::TwoColor`).
    PaletteMode,
    /// A color: three numbers separated by commas.
    Rgb,
    /// A palette map curve's key (`Transfer::key`, C2).
    Transfer,
    /// A wrap's key (`Wrap::key`, C2).
    Wrap,
    /// A statistic of the Smooth method's, for its band texture (E1) and its layer (E3)
    /// (`BandTexture::key`).
    BandTexture,
    /// The statistic layer's blend (`BlendMode::key`, coloring plan E3).
    BlendMode,
    /// An edge shading curve's key (`EdgeCurve::key`, C3).
    EdgeCurve,
    /// The vibrating ring's wave (`RingWave::key`, coloring plan §12).
    RingWave,
    /// How the vibrating polygon's edges swing (`EdgeMotion::key`, coloring plan §12).
    EdgeMotion,
    /// The drum's outline (`DrumShape::key`, coloring plan §12).
    DrumShape,
}

impl ValueKind {
    fn accepts(self, v: &str) -> bool {
        match self {
            // ⚠`f64` accepts "inf" and "NaN"; those are hostile values, not unreadable ones, and
            // the clamping at each call site is what deals with them. Shape only, here.
            ValueKind::Uint => v.parse::<u64>().is_ok(),
            ValueKind::Float => v.parse::<f64>().is_ok(),
            ValueKind::Flag => v == "0" || v == "1",
            ValueKind::BigFloat | ValueKind::Expr => fractadyne_core::parse_bf(v).is_some(),
            ValueKind::Id => {
                !v.is_empty() && v.len() <= 64 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }
            ValueKind::Method => crate::ColorMethod::ALL.iter().any(|m| m.key() == v),
            ValueKind::Trap => crate::TrapType::ALL.iter().any(|t| t.key() == v),
            ValueKind::Interior => crate::InteriorMode::parse_key(v).is_some(),
            ValueKind::PeriodShade => crate::PeriodShade::parse_key(v).is_some(),
            ValueKind::OrbitShape => fractadyne_core::coloring::ShapeKind::parse_key(v).is_some(),
            ValueKind::PaletteMode => crate::view_coloring::TwoColor::from_key(v).is_some(),
            ValueKind::Transfer => fractadyne_core::coloring::Transfer::parse_key(v).is_some(),
            ValueKind::Wrap => fractadyne_core::coloring::Wrap::parse_key(v).is_some(),
            ValueKind::BandTexture => fractadyne_core::coloring::BandTexture::parse_key(v).is_some(),
            ValueKind::BlendMode => fractadyne_core::coloring::BlendMode::parse_key(v).is_some(),
            ValueKind::EdgeCurve => fractadyne_core::coloring::EdgeCurve::parse_key(v).is_some(),
            ValueKind::RingWave => fractadyne_core::coloring::RingWave::parse_key(v).is_some(),
            ValueKind::EdgeMotion => fractadyne_core::coloring::EdgeMotion::parse_key(v).is_some(),
            ValueKind::DrumShape => fractadyne_core::coloring::DrumShape::parse_key(v).is_some(),
            ValueKind::Rgb => {
                let parts: Vec<&str> = v.split(',').collect();
                parts.len() == 3 && parts.iter().all(|p| p.trim().parse::<f32>().is_ok())
            }
        }
    }

    /// What the value has to be. ⭐The named kinds list their choices from the enums themselves, so
    /// a method added later is offered here without an edit.
    fn describe(self) -> String {
        let one_of = |keys: Vec<&str>| format!("one of {}", keys.join(", "));
        match self {
            ValueKind::Uint => "a whole number".into(),
            ValueKind::Float => "a number".into(),
            ValueKind::Flag => "0 or 1".into(),
            ValueKind::BigFloat => "a decimal number".into(),
            ValueKind::Expr => "a coordinate expression".into(),
            ValueKind::Id => "a palette name such as lunar-new-year".into(),
            ValueKind::Method => one_of(crate::ColorMethod::ALL.iter().map(|m| m.key()).collect()),
            ValueKind::Trap => one_of(crate::TrapType::ALL.iter().map(|t| t.key()).collect()),
            ValueKind::Transfer => one_of(fractadyne_core::coloring::Transfer::ALL.iter().map(|t| t.key()).collect()),
            ValueKind::Wrap => one_of(fractadyne_core::coloring::Wrap::ALL.iter().map(|w| w.key()).collect()),
            ValueKind::BandTexture => one_of(fractadyne_core::coloring::BandTexture::ALL.iter().map(|b| b.key()).collect()),
            ValueKind::BlendMode => one_of(fractadyne_core::coloring::BlendMode::ALL.iter().map(|b| b.key()).collect()),
            ValueKind::EdgeCurve => one_of(fractadyne_core::coloring::EdgeCurve::ALL.iter().map(|c| c.key()).collect()),
            ValueKind::RingWave => one_of(fractadyne_core::coloring::RingWave::ALL.iter().map(|w| w.key()).collect()),
            ValueKind::EdgeMotion => one_of(fractadyne_core::coloring::EdgeMotion::ALL.iter().map(|m| m.key()).collect()),
            ValueKind::DrumShape => one_of(fractadyne_core::coloring::DrumShape::ALL.iter().map(|d| d.key()).collect()),
            ValueKind::Interior => one_of(crate::InteriorMode::ALL.iter().map(|m| m.key()).collect()),
            ValueKind::PeriodShade => {
                one_of(crate::PeriodShade::ALL.iter().map(|m| m.key()).collect())
            }
            ValueKind::OrbitShape => one_of(
                fractadyne_core::coloring::ShapeKind::ALL
                    .iter()
                    .map(|k| k.key())
                    .collect(),
            ),
            ValueKind::PaletteMode => one_of(
                crate::view_coloring::TwoColor::ON
                    .iter()
                    .filter_map(|m| m.key())
                    .collect(),
            ),
            ValueKind::Rgb => "three numbers separated by commas, such as 0.04,0.05,0.12".into(),
        }
    }
}

/// What a view's palette fields ask for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ViewPalette {
    /// This preset (its position in `fractadyne_color::PRESETS`).
    Preset(usize),
    /// A palette this build does not have: the view keeps the one it has, and says so.
    NotInThisBuild,
    /// Neither field: the view keeps its palette, silently.
    Absent,
}

/// ⭐**By id when the file has one.** An older file has only `palette=`, a number, read through the
/// frozen table (`fractadyne_color::LEGACY_PRESET_ORDER`) so it opens the palette it was saved with
/// wherever that palette now sits in the list. An id this build does not know is a palette from a
/// newer build, and then the number beside it means nothing here either (it may be a newer palette's
/// position), so it is not consulted.
pub(crate) fn view_palette(palette_id: Option<&str>, palette: Option<&str>) -> ViewPalette {
    let found = match (palette_id, palette) {
        (Some(id), _) => fractadyne_color::preset_by_id(id),
        (None, Some(n)) => match n.trim().parse::<usize>() {
            Ok(n) => fractadyne_color::preset_by_legacy_number(n),
            // Unreadable: reported by its type (`TYPED_VIEW_KEYS`), not as a missing palette.
            Err(_) => return ViewPalette::Absent,
        },
        (None, None) => return ViewPalette::Absent,
    };
    found.map_or(ViewPalette::NotInThisBuild, ViewPalette::Preset)
}

/// The line that opens a shareable view, and the one that closes it.
///
/// ⭐⭐**They exist for the clipboard, not the parser.** A location travels through forum posts
/// and chat messages, where it gets selected by hand and arrives with the first or last line
/// missing. The markers tell a person exactly what to select, and let the reader say "this is
/// truncated" instead of loading a half-view and leaving them somewhere unexplained.
///
/// ⚠⚠**No `=` in either marker.** A reader older than this format finds no `=` on the line and
/// skips it; put an `=` in and every one of those builds reports a bogus unknown key instead.
pub(crate) const VIEW_BEGIN_MARKER: &str = "# ----- BEGIN FRACTADYNE VIEW -----";
pub(crate) const VIEW_END_MARKER: &str = "# ----- END FRACTADYNE VIEW -----";

/// Whether a view's `checksum` field agrees with the data beside it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum ChecksumState {
    /// No `checksum` field — every file written before the field existed, and every view read
    /// out of a PNG chunk. ⭐Not a failure: absence is the norm for older files and must stay
    /// silent, or the warning becomes noise and gets ignored.
    #[default]
    Absent,
    Match,
    Mismatch {
        found: String,
        computed: String,
    },
}

/// The digest a view carries, over a CANONICAL form of its fields.
///
/// ⭐⭐**Canonical, NOT the raw bytes, and that distinction is the whole design.** A location
/// travels by clipboard: through chat clients that reflow whitespace, forum software that
/// rewrites line endings, editors that add or remove a trailing newline. Hashing the raw text
/// would flag every one of those as corruption — and a checksum that cries wolf is worse than
/// none, because people learn to click through it. So the digest is taken over the FIELDS:
/// sorted by key, value trimmed, joined with a newline. Whitespace, key order, comments, line
/// endings and the markers themselves can all change without disturbing it, while a changed
/// digit or a dropped line cannot.
///
/// ⚠**`thumb` is excluded**, and not to save time: a thumbnail is the one field a person might
/// reasonably strip to shorten a paste, and a view that still describes the right place should
/// not be called corrupt for having lost its picture. The thumbnail does not need covering
/// anyway — it is a PNG, and every PNG chunk already carries its own CRC-32, so a damaged one
/// fails to decode and is simply not shown.
///
/// ⚠**`checksum` excludes itself**, obviously, or it could never be computed.
///
/// ⛔**FNV-1a, and the threat model is ACCIDENT.** Truncated pastes, a dropped character, a
/// mangled encoding. It is not a signature and must never be described as one: anyone editing a
/// view by hand can recompute it. A cryptographic hash would need a dependency and would still
/// not make the file trustworthy, because the file was never signed.
pub(crate) fn view_digest<'a>(fields: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut pairs: Vec<(&str, &str)> = fields
        .filter(|(k, _)| *k != "checksum" && *k != "thumb")
        .collect();
    pairs.sort_unstable();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let byte = |b: u8, h: &mut u64| {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for (k, v) in pairs {
        for b in k.as_bytes() {
            byte(*b, &mut h);
        }
        byte(b'=', &mut h);
        for b in v.as_bytes() {
            byte(*b, &mut h);
        }
        byte(b'\n', &mut h);
    }
    format!("{h:016x}")
}

/// Split view text into `(key, value)` pairs the same way the reader does — comments and
/// markers skipped, values trimmed.
///
/// ⭐**Shared by the writer and the verifier deliberately.** Two implementations of "what counts
/// as a field" would drift, and the symptom would be every file reporting itself corrupt.
pub(crate) fn view_field_pairs(meta: &str) -> Vec<(&str, &str)> {
    fractadyne_text::numbered_lines(meta)
        .into_iter()
        .filter_map(|(_, raw)| {
            let t = raw.trim();
            if t.is_empty() || t.starts_with('#') {
                return None;
            }
            raw.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
        })
        .collect()
}

/// Check a view's checksum WITHOUT applying it — so a caller can ask before changing anything.
///
/// ⚠⚠**The clipboard repair runs first, exactly as it does on load.** If a chat client turned a
/// hyphen into a Unicode minus sign, `clean` puts it back and the digest MATCHES — which is
/// right: the data survived. Only damage that could not be repaired reaches the comparison.
pub(crate) fn view_checksum_state(meta: &str) -> ChecksumState {
    let cleaned = fractadyne_text::clean(meta);
    let pairs = view_field_pairs(&cleaned.text);
    let Some((_, found)) = pairs.iter().find(|(k, _)| *k == "checksum") else {
        return ChecksumState::Absent;
    };
    let computed = view_digest(pairs.iter().copied());
    if found.eq_ignore_ascii_case(&computed) {
        ChecksumState::Match
    } else {
        ChecksumState::Mismatch { found: (*found).to_string(), computed }
    }
}

/// Wrap bare view metadata as a shareable document: guidance, markers, and a checksum.
///
/// ⭐**Only for the surfaces a HUMAN copies from** — the `.fdn` file and the Share dialog. The
/// copy embedded in a PNG or EXR stays bare: nobody selects it by hand, so the markers would be
/// bytes in every exported image for no one's benefit.
/// Decode a view's embedded thumbnail to `(width, height, rgba8)`, or `None` if it has none.
///
/// ⚠**Every failure is a `None`, never a panic or a placeholder.** This runs over files a user
/// dropped in a folder: a truncated base64 value, a corrupt PNG, a thumbnail from a future
/// version. The gallery simply shows that entry without a picture, which is exactly what it
/// already does for an image it cannot decode.
///
/// ⭐The PNG carries a CRC-32 per chunk, so a damaged thumbnail fails HERE rather than being
/// drawn as garbage — which is why the view checksum deliberately does not cover this field.
pub(crate) fn decode_embedded_thumbnail(meta: &str) -> Option<(u32, u32, Vec<u8>)> {
    let cleaned = fractadyne_text::clean(meta);
    let (_, b64) = view_field_pairs(&cleaned.text)
        .into_iter()
        .find(|(k, _)| *k == "thumb")?;
    let png = fractadyne_text::base64::decode(b64)?;
    fractadyne_export::read_png_rgba8_bytes(&png).ok()
}

/// Does this metadata blob look like a VIEW at all?
///
/// ⛔⭐⭐**A PNG `tEXt` chunk under our keyword is not necessarily a view.** The golden images
/// use the same `Fractadyne` keyword to store the command line that reproduces them, which is the
/// right thing for a golden and indistinguishable from a view to `read_png_metadata`. Without this
/// check, opening one reported "missing: center_re, center_im" — a complaint about a file that
/// was never claiming to be a location.
///
/// ⭐The rule is the gallery's own, which already had to solve this: the blob must carry
/// `app=Fractadyne`.
pub(crate) fn looks_like_a_view(meta: &str) -> bool {
    view_field_pairs(meta)
        .into_iter()
        .any(|(k, v)| k == "app" && v == "Fractadyne")
}

/// Parse and DIAGNOSE view text without applying any of it.
///
/// ⭐⭐**Split out so a file can be checked without moving the view.** `load_view_metadata`
/// jumps the camera and records history as it parses, which makes it useless for answering
/// "would this file load cleanly?" — the question a shipped-data gate has to ask of every
/// location in the repo.
///
/// Returns the report so far and the parsed fields as `(key, value, line, value column)`.
/// ⚠`clamped` stays empty: clamping is something APPLYING does, and this does not apply.
pub(crate) fn inspect_view_text(meta: &str) -> (ViewLoad, Vec<(String, String, usize, usize)>) {
    let mut report = ViewLoad::default();
    // ⭐⭐**Repair the clipboard first, parse second.** A location that has been through a chat
    // client or a word processor comes back with a Unicode minus sign where a hyphen was, or a
    // zero-width space inside a number — invisible changes that make a perfectly good
    // coordinate unparseable. `clean` also normalizes CR / CRLF / LF, so a file saved on any
    // platform (or mangled by a transfer that rewrote endings) reads the same.
    let cleaned = fractadyne_text::clean(meta);
    report.repairs = cleaned.summary();
    let meta = cleaned.text.as_str();

    // One pass, keeping WHERE each field came from. The old reader re-scanned every line for
    // every key and kept no positions, so it could not say anything about a bad line beyond
    // ignoring it.
    let mut fields: Vec<(String, String, usize, usize)> = Vec::new();
    let (mut saw_begin, mut saw_end) = (false, false);
    for (n, raw) in fractadyne_text::numbered_lines(meta) {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#') {
            // ⚠Check BEGIN first: neither marker is a substring of the other, but relying on
            // that silently is how a renamed marker becomes a mystery.
            if t.contains("BEGIN FRACTADYNE VIEW") {
                saw_begin = true;
            } else if t.contains("END FRACTADYNE VIEW") {
                saw_end = true;
            }
            continue;
        }
        let Some((k, v)) = raw.split_once('=') else {
            // ⚠Named, not silently dropped — this is usually a wrapped long line from a paste,
            // and the user can only fix what they are told about.
            if report.problems.len() < 8 {
                let shown: String = t.chars().take(32).collect();
                report.problems.push(format!(
                    "line {n}: no \u{27}=\u{27} and not a comment, ignored ({shown:?})"
                ));
            }
            continue;
        };
        let key = k.trim().to_string();
        // 1-based CHARACTER column of the first character of the value — what an editor shows,
        // which a byte offset is not.
        let col = k.chars().count() + 1 + v.chars().take_while(|c| c.is_whitespace()).count() + 1;
        if fields.iter().any(|(existing, _, _, _)| *existing == key) && report.problems.len() < 8
        {
            report.problems.push(format!(
                "line {n}: {key:?} appears more than once; the first one is used"
            ));
        }
        fields.push((key, v.trim().to_string(), n, col));
    }
    // ⚠⚠BEGIN with no END is the shape a truncated paste takes. No BEGIN at all is NOT a
    // problem: bare metadata is what lives in a PNG chunk and in every file written before the
    // markers existed.
    report.truncated = saw_begin && !saw_end;

    // ⭐⭐**Fold the pre-v0.2.20 spellings in HERE**, before anything else looks at `fields`, so
    // every consumer — the essential-key check, the apply stage, the shipped-file gate — sees
    // one vocabulary. Doing it at each read site instead is how one of them gets missed.
    for (old, new) in LEGACY_VIEW_KEYS {
        let has_new = fields.iter().any(|(k, _, _, _)| k == new);
        if has_new {
            continue;
        }
        if let Some((_, v, line, col)) = fields.iter().find(|(k, _, _, _)| k == old).cloned() {
            fields.push(((*new).to_string(), v, line, col));
        }
    }

    let field = |key: &str| fields.iter().find(|(k, _, _, _)| k == key);

    // ⭐Every typed key that is PRESENT but unreadable, named with its position. The apply
    // stage still uses `.parse().ok()` and keeps the current value on failure — this is what
    // stops that being invisible.
    for (key, kind) in TYPED_VIEW_KEYS {
        if let Some((_, v, line, col)) = field(key) {
            if !kind.accepts(v) && report.problems.len() < 8 {
                let shown: String = v.chars().take(24).collect();
                // A coordinate that failed to evaluate says WHY (and where in the value) — the
                // same message the Go-to dialog gives, so a hand-edited file is as diagnosable.
                let why = match kind {
                    ValueKind::BigFloat | ValueKind::Expr => fractadyne_core::parse_real_expr(v, 0)
                        .err()
                        .map(|e| format!(" — {e}"))
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                report.problems.push(format!(
                    "line {line}, col {col}: {key} needs {} but found {shown:?}{why}",
                    kind.describe()
                ));
            }
        }
    }
    for key in ESSENTIAL_VIEW_KEYS {
        if field(key).is_none() {
            report.missing.push(key);
        }
    }

    // A file with no `format_version` predates the field but is format-1 compatible.
    let file_ver = field("format_version")
        .and_then(|(_, v, _, _)| v.parse::<u32>().ok())
        .unwrap_or(VIEW_FORMAT_PLAIN);
    report.newer = (file_ver > VIEW_FORMAT_VERSION).then_some(file_ver);

    // Keys we do not recognize (capped, so a junk file cannot flood the report).
    for (k, _, line, _) in &fields {
        if !k.is_empty()
            && !KNOWN_VIEW_KEYS.contains(&k.as_str())
            && !report.unknown.iter().any(|u| u.starts_with(k.as_str()))
        {
            report.unknown.push(format!("{k} (line {line})"));
            if report.unknown.len() >= 8 {
                break;
            }
        }
    }
    (report, fields)
}

/// Whether two view texts describe the same view: the same fields with the same values, apart from
/// when and by which build they were written (`saved`, `saved_unix`, `version`) and what is not the
/// view (`checksum`, `thumb`). Each is repaired as the reader repairs it first. For the Share
/// dialog's Save, which writes the box's location when it is another view than this one.
pub(crate) fn same_view(a: &str, b: &str) -> bool {
    let fields = |t: &str| {
        let c = fractadyne_text::clean(t).text;
        let mut v: Vec<(String, String)> = view_field_pairs(&c)
            .into_iter()
            .filter(|(k, _)| !matches!(*k, "saved" | "saved_unix" | "version" | "checksum" | "thumb"))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        v.sort();
        v
    };
    fields(a) == fields(b)
}

pub(crate) fn wrap_view_text(bare: &str) -> String {
    // ⭐The digest of the text AS THE READER WILL SEE IT, repaired (`fractadyne_text::clean`), as
    // `view_checksum_state` computes it (review finding 7). Over the raw text, a no-break space in
    // the notes or a curly quote in a Life pattern's name — which the reader straightens — made the
    // app's own file report itself damaged.
    let digest = view_digest(view_field_pairs(&fractadyne_text::clean(bare).text).into_iter());
    let mut out = String::with_capacity(bare.len() + 320);
    out.push_str("# Fractadyne view. Open it with File \u{25B8} Open view, or paste it into\n");
    out.push_str("# File \u{25B8} Share location. Copy the BEGIN and END lines too.\n");
    out.push_str("# Lines starting with # are comments and are ignored.\n");
    out.push_str(VIEW_BEGIN_MARKER);
    out.push('\n');
    out.push_str(bare);
    if !bare.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("# Detects accidental damage in transit; it is not a signature.\n");
    out.push_str(&format!("checksum={digest}\n"));
    out.push_str(VIEW_END_MARKER);
    out.push('\n');
    out
}

/// The largest embedded gradient, shared by the writer and the reader. ⭐**One constant, both
/// ends** — a writer that emits more than the reader accepts produces files that only fail on
/// somebody else's machine.
pub(crate) const MAX_EMBEDDED_SEGMENTS: usize = 512;

/// Encode the custom gradient as ONE Latin-1, single-line field for view metadata.
///
/// ⭐⭐**A `.fdn` that restores the view but not the colors does not restore the IMAGE**, which is
/// the thing people share. The view fields have always traveled; the gradient did not, so a
/// carefully built palette arrived as whatever preset the recipient happened to be on.
///
/// ⚠**One line, ASCII, and no `=`** — this rides in PNG `tEXt` beside the view fields, which is a
/// Latin-1 key=value format. Segments are separated by `;` and fields by `,`.
///
/// ⛔**The blend/space numbers are the SAME FILE FORMAT as `.ggr` and the session** — GIMP's
/// numbering, append-only. They go through `as_u8`, never a cast, for the reason recorded on
/// `PaletteSegment`: renumbering silently re-interprets every saved gradient.
///
/// ⭐**Plain `{}` on the floats, not a fixed precision.** Rust's `Display` for `f32` emits the
/// shortest decimal that parses back to the identical bits, so this is both exact and shorter than
/// any `{:.N}` that would also be exact. A fixed `{:.9}` was the first attempt and it is subtly
/// worse: it is exact only while every value stays inside `0..1`.
fn encode_palette_segments(segs: &[fractadyne_state::PaletteSegment]) -> String {
    let mut out = String::new();
    for (i, s) in segs.iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            s.left, s.mid, s.right,
            s.left_color[0], s.left_color[1], s.left_color[2], s.left_color[3],
            s.right_color[0], s.right_color[1], s.right_color[2], s.right_color[3],
            s.blend, s.space,
            s.blend_params[0], s.blend_params[1], s.blend_params[2], s.blend_params[3],
        ));
    }
    out
}

/// Decode [`encode_palette_segments`]. Untrusted input: a malformed segment is DROPPED rather than
/// defaulted, and the whole field is refused unless what survives still covers `0..1` in order — a
/// half-parsed gradient would render as a color nobody chose.
fn decode_palette_segments(v: &str) -> Option<Vec<fractadyne_state::PaletteSegment>> {
    let mut out: Vec<fractadyne_state::PaletteSegment> = Vec::new();
    for part in v.split(';').filter(|p| !p.trim().is_empty()) {
        let f: Vec<&str> = part.split(',').map(|t| t.trim()).collect();
        if f.len() != 17 {
            return None;
        }
        let n: Vec<f32> = f.iter().map(|t| t.parse::<f32>().unwrap_or(f32::NAN)).collect();
        if n.iter().any(|x| !x.is_finite()) {
            return None;
        }
        out.push(fractadyne_state::PaletteSegment {
            left: n[0], mid: n[1], right: n[2],
            left_color: [n[3], n[4], n[5], n[6]],
            right_color: [n[7], n[8], n[9], n[10]],
            blend: f[11].parse::<u8>().ok()?,
            space: f[12].parse::<u8>().ok()?,
            blend_params: [n[13], n[14], n[15], n[16]],
        });
    }
    // ⚠Shape, not just syntax: covering 0..1 in order is what `Gradient::eval` assumes, and a
    // gradient that does not is a black band nobody asked for.
    if out.is_empty() || out.len() > MAX_EMBEDDED_SEGMENTS {
        return None;
    }
    if (out[0].left - 0.0).abs() > 1.0e-4 || (out[out.len() - 1].right - 1.0).abs() > 1.0e-4 {
        return None;
    }
    if out.windows(2).any(|w| (w[1].left - w[0].right).abs() > 1.0e-4) {
        return None;
    }
    if out.iter().any(|s| s.right <= s.left) {
        return None;
    }
    // ⚠The midpoint too: `Gradient::eval` divides by the distance to it, and a `mid` outside
    // its own segment is the one malformed shape the checks above still let through.
    if out.iter().any(|s| s.mid < s.left || s.mid > s.right) {
        return None;
    }
    Some(out)
}

/// The precision band a request's `mode` is, as `view.json` names it (`--render-lanes`).
pub(crate) fn lanes_band(mode: u32) -> &'static str {
    match crate::RenderMode::from_u32(mode) {
        crate::RenderMode::Direct => "direct",
        crate::RenderMode::Df32Pert => "df32",
        crate::RenderMode::Floatexp => "floatexp",
    }
}

impl FractadyneApp {
    /// Reloadable view-state metadata embedded in exports. The center is stored as
    /// full-precision decimal so deep-zoom positions round-trip exactly. `center_re`/`center_im`
    /// name the complex plane's real/imaginary axes (the domain convention, matching Fraktaler-3
    /// and Kalles Fraktaler); they hold the viewport's geometric `center_x`/`center_y`.
    pub(crate) fn view_metadata(&self) -> String {
        self.view_metadata_of(
            &self.viewport,
            self.julia_mode,
            self.dual.then_some((&self.julia_viewport, self.dual_split)),
            true,
        )
    }

    /// The view text for the picture at `vp` (in Julia mode when `julia_mode`), with this session's
    /// fractal, coloring and Julia constant; `dual_pane` = the Julia pane's camera and the split
    /// (the left pane's share of the width) when the picture is the dual view, so a reload restores
    /// both panes. They are the picture's own, not read from the session: a tour frame's split and
    /// Julia pane are the script's (`render_tour_to_dir`). `main_view` is false for the Julia pane of a
    /// dual view written as a picture of its own (a Separate export's `_julia` file), which the
    /// center's expression does not describe.
    ///
    /// ⭐Takes the viewport rather than reading `self.viewport` because an export's pixels are the
    /// view it was STARTED on (`ExportPrep`), and a deep one's reference builds for minutes while the
    /// user keeps exploring: the embedded view was read from the live viewport when the reference
    /// landed, so the PNG reopened wherever the user had wandered to (review 2026-11-16, finding 4).
    pub(crate) fn view_metadata_of(
        &self,
        vp: &crate::Viewport,
        julia_mode: bool,
        dual_pane: Option<(&crate::Viewport, f32)>,
        main_view: bool,
    ) -> String {
        let (jcx, jcy) = self.julia_c;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // Single-line notes, max 120 characters, in any script. ⭐Repaired as the READER repairs
        // (`fractadyne_text::clean`), so a no-break space or a curly quote typed into them does not
        // make the app's own file fail its checksum (review finding 7). ⭐No longer Latin-1 only
        // (finding 12): PNG falls back to iTXt, `.fdn` is UTF-8 and EXR carries UTF-8 too
        // (`fractadyne_export`), so Cyrillic or Japanese notes were dropped for nothing.
        let notes: String = fractadyne_text::clean(&self.export.notes)
            .text
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect::<String>()
            .trim()
            .to_string();
        // ⛔A number that is not finite is never written (finding 6): `upp_log2=NaN` read back as a
        // NaN zoom, a black screen that reproduced itself through every bookmark and export of it.
        // Left out, the reader keeps the zoom (or the constant) it has instead.
        let upp_log2 = vp.units_per_pixel.log2();
        let scale = if upp_log2.is_finite() {
            format!("upp={:.17e}\nupp_log2={upp_log2:.17e}\nzoom={}\n", vp.units_per_pixel.to_f64(), crate::fmt_zoom_field(vp.log2_magnification()))
        } else {
            crate::diag::log_line("view", &format!("view text written WITHOUT its zoom: the viewport's scale is not a number ({upp_log2})"));
            String::new()
        };
        // The view's rotation (format 7, design/view-rotation.md), only when it is turned: an
        // unturned view's text is byte-identical to what it was before the key existed.
        let scale = if vp.rotation != 0.0 && vp.rotation.is_finite() { format!("{scale}rotation={:?}\n", vp.rotation) } else { scale };
        let julia_c = if jcx.is_finite() && jcy.is_finite() {
            format!("julia_c_re={jcx:.17e}\njulia_c_im={jcy:.17e}\n")
        } else {
            String::new()
        };
        // The dual view (finding 8): the layout and the Julia pane's own camera.
        let dual = match dual_pane.filter(|_| self.fractal.supports_julia()) {
            Some((j, split)) if j.units_per_pixel.log2().is_finite() => format!(
                "dual=1\ndual_split={}\njulia_view_center_re={}\njulia_view_center_im={}\njulia_view_upp_log2={:.17e}\n{}",
                split,
                fractadyne_core::to_decimal_string(&j.center_x),
                fractadyne_core::to_decimal_string(&j.center_y),
                j.units_per_pixel.log2(),
                // The Julia pane's own rotation (format 7), only when it is turned.
                if j.rotation != 0.0 && j.rotation.is_finite() { format!("julia_view_rotation={:?}\n", j.rotation) } else { String::new() },
            ),
            _ => String::new(),
        };
        // The method, the light, the glow, Duotone or Binary, the live normalization (see below).
        let coloring_text = if self.fractal.is_escape_time() {
            let spec = self.coloring_spec();
            format!("{}{}", crate::coloring_fields::view_lines(&spec), crate::trap_outline::outline_view_lines(&spec))
        } else {
            String::new()
        };
        let format = if self.fractal == FractalKind::LSystem {
            VIEW_FORMAT_LSYSTEM
        } else if self.fractal == FractalKind::Life {
            VIEW_FORMAT_LIFE
        } else if !self.coloring_hook_metadata().is_empty() {
            VIEW_FORMAT_HOOK
        } else if self.custom_formula_metadata().is_empty() && self.fractal.power_family().is_none() {
            VIEW_FORMAT_PLAIN
        } else {
            VIEW_FORMAT_CUSTOM
        };
        // The light's angle in degrees (format 6): only a view that writes it says so.
        let format = if coloring_text.lines().any(|l| l.starts_with("light_angle=")) { format.max(VIEW_FORMAT_LIGHT_DEGREES) } else { format };
        // A turned view (format 7): only a view that writes a rotation says so.
        let format = if scale.contains("rotation=") || dual.contains("julia_view_rotation=") { format.max(VIEW_FORMAT_ROTATION) } else { format };
        // A sliced formula (format 8): an older build would draw it untilted.
        let sliced = self.fractal == FractalKind::Custom && self.custom.as_ref().is_some_and(|c| c.slice.is_some());
        let format = if sliced { format.max(VIEW_FORMAT_SLICE) } else { format };
        // The masses (format 9): an older build would draw the plain set; their momentum (format 10):
        // an older build would draw them without it; their motion (format 11): an older build would
        // draw them where they start.
        let masses = self.masses_metadata();
        let moving = self
            .masses
            .as_ref()
            .is_some_and(fractadyne_core::masses::Masses::moving);
        let format = if masses.is_empty() {
            format
        } else if moving {
            format.max(VIEW_FORMAT_MOTION)
        } else if masses.contains(crate::masses_text::MOMENTUM_KEY) {
            format.max(VIEW_FORMAT_MOMENTUM)
        } else {
            format.max(VIEW_FORMAT_MASSES)
        };
        // The mirrors and lenses (format 12): an older build would draw the picture without them.
        let format = if masses.contains(crate::masses_text::SOFTNESS_KEY) {
            format.max(VIEW_FORMAT_OPTICS)
        } else {
            format
        };
        format!(
            "app=Fractadyne\nversion={}\nformat_version={}\nsaved_unix={}\nsaved={}\n\
             notes={}\nfractal={}\njulia={}\n{julia_c}\
             center_re={}\ncenter_im={}\n{scale}max_iter={}\nauto_iter={}\n\
             palette={}\npalette_id={}\ncycle={}\n{}offset={}\naa={}\n{dual}{masses}{}{}{}{}{}",
            version_string(),
            format,
            secs,
            Self::utc_date_string(secs),
            notes,
            self.fractal.name(),
            (julia_mode && self.fractal.supports_julia()) as u32,
            fractadyne_core::to_decimal_string(&vp.center_x),
            fractadyne_core::to_decimal_string(&vp.center_y),
            // (`scale` above: `upp` is the saturating f64, back-compat and human-readable;
            // `upp_log2` the extended-range scale deep views reload from exactly; `zoom` a scientific
            // string valid past f64's range, informational only — `zoom=inf` once showed there.)
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter as u32,
            // ⭐The palette twice: `palette_id` is what this build and later ones read; `palette` is
            // the number an older build knows the same palette by, so a shared view keeps its colors
            // there too. A preset added after the numbers were frozen has none an older build knows:
            // it gets its position, and such a build shows a palette of its own (it cannot have this one).
            fractadyne_color::legacy_number_of(self.coloring.palette_idx).unwrap_or(self.coloring.palette_idx),
            fractadyne_color::PRESETS[self.coloring.palette_idx.min(fractadyne_color::PRESETS.len() - 1)].id,
            self.coloring.cycle,
            // "Divide iterations", only when it divides: an ordinary view's metadata stays
            // byte-identical to what it was before the key existed.
            if self.coloring.iter_div > 1 { format!("iter_div={}\n", self.coloring.iter_div) } else { String::new() },
            self.coloring.offset,
            self.render_cfg.aa,
            // The method, the light, the glow, Duotone or Binary, the live normalization: only what
            // differs from the default and changes this picture (`coloring_fields`), so an ordinary
            // view's metadata is byte-identical to what it was before these keys existed. Not for a
            // Life or L-system view, which these settings do not color.
            // With the trap's outline, when a trap the picture uses is one (`trap_outline`).
            coloring_text,
            // The custom gradient, when there is one. Empty otherwise, so a preset view's
            // metadata is byte-identical to what it was before this field existed.
            if self.coloring.use_custom_palette
                && !self.coloring.custom_segments.is_empty()
                // ⚠⚠**The same cap the READER enforces.** Without it a gradient past the limit
                // would be written into every export and refused by our own loader — a field that
                // is always there and never works is worse than one that is absent, because the
                // absence is at least honest. Real gradients are well under this; an importer
                // producing hundreds of segments is the case that would trip it.
                && self.coloring.custom_segments.len() <= MAX_EMBEDDED_SEGMENTS
            {
                format!(
                    "palette_custom={}
",
                    encode_palette_segments(&self.coloring.custom_segments)
                )
            } else {
                String::new()
            },
            // The center's source expression + offset, when it was entered as one (empty otherwise,
            // so an ordinary view's metadata is byte-identical to before this existed). Only for
            // the main view: a Julia pane's picture is not centered on the expression.
            if main_view { self.center_expr_metadata_for(vp) } else { String::new() },
            // The custom formula, for a Custom view, and the coloring hook, for a view colored
            // through one (each empty otherwise, likewise).
            format!("{}{}", self.custom_formula_metadata(), self.coloring_hook_metadata()),
            // The universe, for a Life view (empty otherwise, likewise).
            self.life_metadata(),
        )
    }

    /// What an export of the view at `map_vp` (in Julia mode when `julia_mode`) embeds; in a dual view
    /// `julia_vp` is the Julia pane and `dual_mode` the layout. ⚠The Julia constant is read from
    /// `self.julia_c`: a caller exporting the view as it was when Export was pressed sets it to that
    /// first (`ExportPrep::julia_c`), as it does for the requests.
    pub(crate) fn export_meta(
        &self,
        map_vp: &crate::Viewport,
        julia_mode: bool,
        julia_vp: Option<&crate::Viewport>,
        dual_mode: crate::DualExport,
    ) -> ExportMeta {
        use crate::DualExport;
        match julia_vp {
            None => ExportMeta { main: self.view_metadata_of(map_vp, julia_mode, None, true), julia: None },
            // "Active pane": the map pane alone, a single view.
            Some(_) if dual_mode == DualExport::ActiveOnly => {
                ExportMeta { main: self.view_metadata_of(map_vp, false, None, true), julia: None }
            }
            Some(j) => ExportMeta {
                main: self.view_metadata_of(map_vp, false, Some((j, self.dual_split)), true),
                julia: (dual_mode == DualExport::Separate).then(|| self.view_metadata_of(j, true, None, false)),
            },
        }
    }

    /// [`Self::export_meta`] for the view on screen now.
    pub(crate) fn export_meta_live(&self) -> ExportMeta {
        self.export_meta(&self.viewport, self.julia_mode, self.dual.then_some(&self.julia_viewport), self.export.dual_mode)
    }

    /// The masses (`mass1=` .. and `masses_falloff=`, design/masses.md §15; their motion, §18) and the
    /// mirrors and lenses (`element1=` .., design/optics.md) for a family that takes them, whether or
    /// not one moves an orbit now: a view keeps what was placed in it. Empty otherwise, so a view
    /// without either is byte-identical to what it was before the keys existed.
    pub(crate) fn masses_metadata(&self) -> String {
        match self.masses.as_ref().filter(|_| self.fractal.takes_masses()) {
            Some(m) => crate::masses_text::lines(m),
            None => String::new(),
        }
    }

    /// `rule=`, `pattern=` … for a Life view, `lsystem=` … for an L-system view; empty for every
    /// other family.
    fn life_metadata(&self) -> String {
        match self.fractal {
            FractalKind::Life => self.life_lines(),
            FractalKind::LSystem => self.lsystem_lines(),
            _ => String::new(),
        }
    }

    /// Restore the universe from [`Self::life_lines`] text — the session's `life` — and, with
    /// `show`, switch to it.
    pub(crate) fn apply_life_lines(&mut self, text: &str, show: bool) -> Result<(), String> {
        let get = |k: &str| {
            let v = crate::meta_get(text, k);
            (!v.is_empty()).then_some(v)
        };
        self.apply_life_fields(get, show)
    }

    /// The universe from a Life view's fields: `pattern` (runs, top-left at `pattern_origin`, at
    /// generation `pattern_generation`) under `rule`, to be run on to `generation`.
    fn apply_life_fields(&mut self, get: impl Fn(&str) -> Option<String>, show: bool) -> Result<(), String> {
        let rule = get("rule").unwrap_or_else(|| "B3/S23".into());
        let Some(pattern) = get("pattern") else {
            return Err("the Life view carries no pattern (a universe too large to embed is saved as a pattern file)".into());
        };
        let origin = get("pattern_origin")
            .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<i64>().ok()?, b.trim().parse::<i64>().ok()?))))
            .unwrap_or((0, 0));
        let at = get("pattern_generation").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let shown = get("generation").and_then(|s| s.parse::<u64>().ok()).unwrap_or(at);
        let name = get("pattern_name").unwrap_or_else(|| "view".into());
        let text = format!("#CXRLE Pos={},{}\nx = 0, y = 0, rule = {rule}\n{pattern}!", origin.0, origin.1);
        let p = fractadyne_core::life::parse_rle(&text).map_err(|e| format!("the Life pattern does not read: {e}"))?;
        self.life_open_view(p, &rule, name, at, shown, show)?;
        // The view's coloring (design/automata.md §12): State where it names none.
        self.life.apply_coloring(
            get("life_coloring").as_deref(),
            get("life_coloring_setting").as_deref(),
        );
        Ok(())
    }

    /// The universe as the lines a Life view carries — what was last loaded on the GPU, at its
    /// generation, and the generation on screen. Also the session's `life`.
    pub(crate) fn life_lines(&self) -> String {
        let u = &self.life.loaded;
        let cells = u.cells();
        let (x0, y0) = cells.iter().fold((i64::MAX, i64::MAX), |(a, b), &(x, y, _)| (a.min(x), b.min(y)));
        let rle = fractadyne_core::life::write_rle(&cells, &u.rule().canonical(), u.rule().states() > 2, None, None);
        // The runs alone, on one line: everything after the header (`x = …`), without line breaks.
        let runs: String = rle.lines().skip_while(|l| !l.starts_with('x')).skip(1).collect();
        // Repaired as the reader repairs it (review finding 7): a curly quote or a dash in a pattern's
        // `#N` name is straightened on load, so written raw it failed the file's own checksum.
        let name: String =
            fractadyne_text::clean(&self.life.pattern_name).text.chars().filter(|c| !c.is_control()).take(120).collect();
        let coloring = self.life.coloring_lines();
        if runs.len() > MAX_VIEW_PATTERN {
            return format!(
                "rule={}\ngeneration={}\npattern_name={name}\n{coloring}",
                u.rule().canonical(),
                self.life.generation()
            );
        }
        format!(
            "rule={}\npattern={}\npattern_origin={},{}\npattern_generation={}\ngeneration={}\npattern_name={name}\n{coloring}",
            u.rule().canonical(),
            runs,
            if cells.is_empty() { 0 } else { x0 },
            if cells.is_empty() { 0 } else { y0 },
            u.generation(),
            self.life.generation(),
        )
    }

    /// This session's coloring as a view carries it, typed ([`crate::view_coloring`]).
    pub(crate) fn view_coloring(&self) -> crate::view_coloring::ViewColoring {
        crate::view_coloring::ViewColoring::from_spec(&self.coloring_spec())
    }

    /// Put a view's coloring into this session: the inverse of [`Self::view_coloring`]. The rest
    /// of the coloring (the palette, the cycle, the gradient) stays as it is.
    pub(crate) fn set_view_coloring(&mut self, v: &crate::view_coloring::ViewColoring) {
        let s = v.to_spec(&self.coloring_spec());
        self.apply_coloring_spec(&s);
    }

    /// `coloring_hook=` and `coloring_hook_params=` for a view colored through a coloring hook (B10);
    /// empty otherwise. The text, never the file: a view is shared.
    pub(crate) fn coloring_hook_metadata(&self) -> String {
        match self.color_hook_for(self.fractal) {
            Some(h) => format!(
                "coloring_hook={}\ncoloring_hook_params={}\n",
                crate::custom_formula::escape_line(&h.text),
                crate::coloring_hook::params_line(&self.coloring.hook.params),
            ),
            None => String::new(),
        }
    }

    /// `formula=`, `formula_params=` and perhaps `formula_slice=` for a Custom view; empty for a
    /// built-in family.
    pub(crate) fn custom_formula_metadata(&self) -> String {
        match self.custom.as_ref().filter(|_| self.fractal == FractalKind::Custom) {
            Some(c) => c.view_lines(),
            None => String::new(),
        }
    }

    /// The center's source expression and its offset from that anchor — the `center_re_expr` /
    /// `center_im_expr` (+ `center_re_offset` / `center_im_offset`) lines — when the center was
    /// entered as a re-derivable expression. Empty otherwise.
    ///
    /// Written IN ADDITION to the resolved `center_re`/`center_im`: an older reader (or one that
    /// never had an expression) still lands on the decimal center, while a current reader
    /// reconstructs `expression(re-derived at the view's precision) + offset`, so a deeper zoom of
    /// the reloaded file stays exact instead of freezing at the digits the decimal was written with.
    /// The offset is zero while the center still sits on the point and small while exploring near it;
    /// past the set's own ~8-unit span it cannot be a meaningful offset from the anchor (a discrete
    /// jump we failed to clear), so the expression is dropped and only the plain decimal is written.
    /// [`Self::center_expr_metadata`] relative to `vp`'s center: the live view's for a view or the
    /// session, the one an export was started on for its embedded view.
    pub(crate) fn center_expr_metadata_for(&self, vp: &crate::Viewport) -> String {
        let Some(ce) = self.center_expr.as_ref() else {
            return String::new();
        };
        let p = vp.precision.max(ce.prec);
        let (Some(anchor_re), Some(anchor_im)) = (
            fractadyne_core::parse_bf_prec(&ce.re, p),
            fractadyne_core::parse_bf_prec(&ce.im, p),
        ) else {
            return String::new();
        };
        let off_re = fractadyne_core::bf_sub(&vp.center_x, &anchor_re, p);
        let off_im = fractadyne_core::bf_sub(&vp.center_y, &anchor_im, p);
        if fractadyne_core::to_f64(&off_re).abs() >= 8.0 || fractadyne_core::to_f64(&off_im).abs() >= 8.0 {
            return String::new();
        }
        let mut s = format!("center_re_expr={}\ncenter_im_expr={}\n", ce.re, ce.im);
        if !off_re.is_zero() || !off_im.is_zero() {
            s.push_str(&format!(
                "center_re_offset={}\ncenter_im_offset={}\n",
                fractadyne_core::to_decimal_string(&off_re),
                fractadyne_core::to_decimal_string(&off_im),
            ));
        }
        s
    }

    /// The center's expression from a view's (or the session's) `center_re_expr` / `center_im_expr`
    /// (+ offset) fields: re-derived at the viewport's precision and the offset re-applied, replacing
    /// the decimal center. Clears the expression when the fields are absent or do not read.
    pub(crate) fn apply_center_expr_fields(&mut self, get: &dyn Fn(&str) -> Option<String>) {
        self.center_expr = None;
        if let (Some(re_expr), Some(im_expr)) = (get("center_re_expr"), get("center_im_expr")) {
            let target = self.viewport.precision + 64;
            if let (Some(anchor_re), Some(anchor_im)) = (
                fractadyne_core::parse_bf_prec(&re_expr, target),
                fractadyne_core::parse_bf_prec(&im_expr, target),
            ) {
                let off_re = get("center_re_offset")
                    .and_then(|s| fractadyne_core::parse_bf_prec(&s, target))
                    .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(0.0, target));
                let off_im = get("center_im_offset")
                    .and_then(|s| fractadyne_core::parse_bf_prec(&s, target))
                    .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(0.0, target));
                self.viewport.center_x = fractadyne_core::bf_add(&anchor_re, &off_re, target);
                self.viewport.center_y = fractadyne_core::bf_add(&anchor_im, &off_im, target);
                self.center_expr =
                    Some(crate::CenterExpr::loaded(re_expr, im_expr, anchor_re, anchor_im, target));
            }
        }
    }

    /// Put the Julia pane's camera at `center` and `upp_log2` (a view's or the session's): `true`
    /// when they read. A center that does not read, or a scale that is not a finite number within
    /// the deepest a file may open, leaves the pane as it is.
    pub(crate) fn apply_julia_pane(&mut self, re: Option<&str>, im: Option<&str>, upp_log2: Option<f64>) -> bool {
        let (Some(re), Some(im), Some(l)) = (re.and_then(fractadyne_core::parse_bf), im.and_then(fractadyne_core::parse_bf), upp_log2)
        else {
            return false;
        };
        if !l.is_finite() || l.abs() > MAX_LOAD_OCTAVES {
            return false;
        }
        let vp = &mut self.julia_viewport;
        vp.center_x = re;
        vp.center_y = im;
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(l);
        vp.precision = fractadyne_core::precision_for_octaves(vp.log2_magnification().max(0.0).ceil() as u64);
        true
    }

    /// Restore the view from view-state metadata (exported image, `.fdn`, or bookmark).
    /// Untrusted input: every field is allow-listed, parsed leniently, and clamped to a
    /// safe range; unknown keys are ignored and missing keys keep their current value.
    /// Returns whether the file's `format_version` is within this build's range so callers
    /// can warn on a forward-incompatible (newer) file.
    pub(crate) fn load_view_metadata(&mut self, meta: &str) -> ViewLoad {
        // A view opened brings its own extras: Turn extras back on would lay the last ones over
        // it (stage B11).
        self.extras_undo = None;
        // ⭐Parse and diagnose first, apply second — see `inspect_view_text`.
        let (mut report, fields) = inspect_view_text(meta);
        let field = |key: &str| fields.iter().find(|(k, _, _, _)| k == key);
        let get = |key: &str| -> Option<String> { field(key).map(|(_, v, _, _)| v.clone()) };
        let file_ver = report.newer.unwrap_or(VIEW_FORMAT_VERSION);
        match get("fractal").and_then(|s| FractalKind::from_name(&s)) {
            // A Custom view carries its formula; it is applied only if it compiles, and a view
            // that cannot be shown as written says so instead of rendering some other formula.
            Some(FractalKind::Custom) => {
                // Absent parameters are none; present but malformed ones are a problem (`None`).
                let params = match get("formula_params") {
                    None => Some(Vec::new()),
                    Some(s) => crate::custom_formula::parse_params_line(&s),
                };
                match (get("formula").filter(|s| !s.trim().is_empty()), params) {
                    (Some(src), Some(params)) => {
                        let src = crate::custom_formula::unescape_line(&src);
                        // A slice that does not read is a problem too, never the formula untilted.
                        let made = crate::formula_slice::Slice::from_text(&get("formula_slice").unwrap_or_default()).and_then(|slice| {
                            crate::custom_formula::CustomFormula::compile_sliced(&src, &params, slice)
                                .map_err(|e| format!("the custom formula does not compile: {e}"))
                        });
                        match made {
                            Ok(c) => {
                                crate::calibration::set_custom_factor(c.shader.cost_factor);
                                self.custom = Some(std::sync::Arc::new(c));
                                self.fractal = FractalKind::Custom;
                            }
                            Err(e) => report.problems.push(e),
                        }
                    }
                    (Some(_), None) => report.problems.push("formula_params is not a list of re,im pairs".into()),
                    (None, _) => report.problems.push("fractal=Custom, but the view carries no formula".into()),
                }
            }
            // A Life view carries its universe: the rule, the cells, the generations to run.
            Some(FractalKind::Life) => {
                if let Err(e) = self.apply_life_fields(get, true) {
                    report.problems.push(e);
                }
            }
            // An L-system view carries its system, order, angle, width and coloring.
            Some(FractalKind::LSystem) => {
                if let Err(e) = self.apply_lsystem_fields(get, true) {
                    report.problems.push(e);
                }
            }
            Some(f) => self.fractal = f,
            None => {}
        }
        self.julia_mode =
            get("julia").map(|s| s == "1").unwrap_or(false) && self.fractal.supports_julia();
        // The masses (format 9, design/masses.md §15) and the mirrors and lenses (format 12): the
        // file's, or none. A view without them never opens with the ones on screen, and a family that
        // takes none leaves the keys unread.
        let masses = crate::masses_text::read(get);
        if masses.repaired.iter().any(|k| !k.starts_with("element")) {
            report.clamped.push("masses");
        }
        if masses.repaired.iter().any(|k| k.starts_with("element")) {
            report.clamped.push("mirrors and lenses");
        }
        report.problems.extend(masses.problems);
        self.masses = masses.masses.filter(|_| self.fractal.takes_masses());
        // A view opens at its masses' time, held there (design/masses.md §18).
        self.play_masses(false);
        if let (Some(re), Some(im)) = (
            get("julia_c_re").and_then(|s| s.parse::<f64>().ok()),
            get("julia_c_im").and_then(|s| s.parse::<f64>().ok()),
        ) {
            // ⛔`f64` reads "NaN" and "inf" (review finding 6): a constant that is not a number
            // rendered garbage and was then saved into the session and restored on every launch.
            if re.is_finite() && im.is_finite() {
                self.julia_c = (re, im);
            } else {
                report.clamped.push("Julia constant");
            }
        }
        if let Some(cx) = get("center_re").and_then(|s| fractadyne_core::parse_bf(&s)) {
            self.viewport.center_x = cx;
        }
        if let Some(cy) = get("center_im").and_then(|s| fractadyne_core::parse_bf(&s)) {
            self.viewport.center_y = cy;
        }
        // Prefer the extended-range `upp_log2` (exact past 1e308×); fall back to the f64
        // `upp` for images saved before it existed. Clamp the depth so a hostile value
        // can't blow up the bignum working precision (memory DoS).
        if let Some(raw) = get("upp_log2").and_then(|s| s.parse::<f64>().ok()) {
            // ⛔`f64::clamp` passes NaN THROUGH (review finding 6): `upp_log2=NaN` became a NaN zoom
            // and a black screen, and the writer then wrote it into every bookmark and export of
            // that view. A NaN keeps the zoom the view has; ±inf clamps to the deepest/shallowest.
            if raw.is_nan() {
                report.clamped.push("zoom depth");
            } else {
                let l = raw.clamp(-MAX_LOAD_OCTAVES, MAX_LOAD_OCTAVES);
                if l != raw {
                    report.clamped.push("zoom depth");
                }
                self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(l);
            }
        } else if let Some(raw) = get("upp").and_then(|s| s.parse::<f64>().ok()) {
            if raw.is_finite() && raw > 0.0 {
                let l = raw.log2().clamp(-MAX_LOAD_OCTAVES, MAX_LOAD_OCTAVES);
                if l != raw.log2() {
                    report.clamped.push("zoom depth");
                }
                self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(l);
            } else {
                report.clamped.push("zoom depth");
            }
        } else if get("zoom").is_some() {
            // A file carrying ONLY `zoom` gets no depth at all: the view stays wherever it was,
            // which for a fresh load is the whole set. `zoom` is written for humans to read and
            // is an f64 — it cannot even represent the depths this app reaches, so it is not a
            // fallback. A hand-written location at 1e500x silently rendered the full Mandelbrot
            // until this said so (2026-08-29); the depth belongs in `upp_log2`.
            report.clamped.push("zoom (ignored — depth is read from upp_log2, not zoom)");
        }
        // The rotation (format 7). ⭐A file without the key is UNTURNED: the rotation on screen is
        // never kept, or a bookmark of an unturned view would open turned.
        self.viewport.rotation = read_rotation(get("rotation"), &mut report);
        if let Some(mi) = get("max_iter").and_then(|s| s.parse::<u32>().ok()) {
            let c = mi.clamp(1, MAX_LOAD_ITER);
            if c != mi {
                report.clamped.push("max_iter");
            }
            self.render_cfg.max_iter = c;
        }
        if let Some(ai) = get("auto_iter") {
            self.render_cfg.auto_iter = ai == "1";
        }
                // ⭐⭐**The custom gradient, if the file carries one.** Restored BEFORE the preset index
        // below so a file with both lands on the gradient it was saved with, and only falls back
        // to the preset when the gradient is absent or does not parse.
        //
        // ⚠Untrusted: `decode_palette_segments` refuses anything that does not cover 0..1 in
        // order, so a truncated or hostile field leaves the current palette alone rather than
        // rendering a color nobody chose.
        if let Some(segs) = get("palette_custom").and_then(|v| decode_palette_segments(&v)) {
            self.coloring.custom_segments = segs;
            self.coloring.custom_palette_flat = false;
            self.coloring.use_custom_palette = true;
            // ⚠Keep the derived stop list in step, exactly as every other path that installs
            // segments does — a loaded gradient must be indistinguishable from an edited one.
            let g = crate::segments_to_gradient(
                "Loaded gradient",
                &self.coloring.custom_segments.clone(),
            );
            self.store_segments(&g);
        } else if get("palette_custom").is_some() {
            report.clamped.push("custom palette");
        }
        let preset = view_palette(get("palette_id").as_deref(), get("palette").as_deref());
        match preset {
            ViewPalette::Preset(i) => self.coloring.palette_idx = i,
            ViewPalette::NotInThisBuild => report.clamped.push("palette"),
            ViewPalette::Absent => {}
        }
        // ⭐The rest of the coloring: the method and its settings, the light, the glow, Duotone or
        // Binary, the live normalization. `coloring_fields` holds the rules: a key left out of a view
        // that states its coloring (`cycle=`) goes back to its default, as `iter_div` below does,
        // and what the picture does not depend on is left alone. Not for a Life or L-system view,
        // which these settings do not color.
        if self.fractal.is_escape_time() {
            let states = get("cycle").is_some();
            let mut spec = self.coloring_spec();
            crate::coloring_fields::apply_view(&mut spec, &get, states, &mut report.clamped);
            // A view of an earlier format than 6 holds the light's angle in radians: the value it
            // read, converted (only when it read it, so a default put back is left as it is).
            let ver = get("format_version").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(VIEW_FORMAT_PLAIN);
            if ver < VIEW_FORMAT_LIGHT_DEGREES {
                if let Some(rad) = get("light_angle").and_then(|v| v.trim().parse::<f32>().ok()) {
                    if spec.light_angle == rad {
                        spec.light_angle = rad.to_degrees().rem_euclid(360.0);
                    }
                }
            }
            crate::trap_outline::apply_outline_view(&mut spec, &get, states, &mut report.problems);
            // The coloring hook (B10): a view that states its coloring and names none was colored
            // without one. One that does not build is said, and the view shows the method's colors.
            match get("coloring_hook").filter(|t| !t.trim().is_empty()) {
                Some(line) => {
                    let text = crate::custom_formula::unescape_line(&line);
                    match fractadyne_gpu::color_hook::build(&text) {
                        Ok(_) => {
                            spec.coloring_hook = text;
                            spec.coloring_hook_params = match get("coloring_hook_params") {
                                None => Vec::new(),
                                Some(p) => crate::coloring_hook::parse_params(&p).unwrap_or_else(|| {
                                    report.problems.push("coloring_hook_params is not four numbers".into());
                                    Vec::new()
                                }),
                            };
                        }
                        Err(e) => {
                            report.problems.push(format!("the coloring hook does not build ({e}), so the view shows its method's colors"));
                            spec.coloring_hook.clear();
                        }
                    }
                }
                None if states => spec.coloring_hook.clear(),
                None => {}
            }
            self.apply_coloring_spec(&spec);
            // The palette's mode, as the Color menu sets it: naming Duotone or Binary turns the
            // custom gradient off, and a view that states its coloring with neither and no gradient
            // was saved on its preset.
            let named_two_color = get("palette_mode")
                .is_some_and(|v| crate::view_coloring::TwoColor::from_key(&v).is_some());
            let on_preset = states
                && get("palette_mode").is_none()
                && get("palette_custom").is_none()
                && matches!(preset, ViewPalette::Preset(_));
            if named_two_color || on_preset {
                self.coloring.use_custom_palette = false;
            }
        }
        if let Some(c) = get("cycle").and_then(|s| s.parse::<f32>().ok()) {
            if c.is_finite() {
                let v = c.clamp(0.0, 1.0e6);
                if v != c {
                    report.clamped.push("cycle");
                }
                self.coloring.cycle = v;
            } else {
                report.clamped.push("cycle");
            }
        }
        // ⭐"Divide iterations" travels WITH the cycle. A file that states its coloring (`cycle=`)
        // and no divisor was written at 1 — every file from before the key existed, and every
        // view since that did not divide — so it resets to 1 rather than inheriting whatever this
        // session had. A file that states neither (a hand-written location) leaves the coloring
        // alone, as it leaves the cycle alone. An unreadable value is reported by its type
        // (`TYPED_VIEW_KEYS`) and keeps the current setting.
        match get("iter_div") {
            Some(d) => {
                if let Ok(n) = d.parse::<u32>() {
                    let v = n.clamp(1, fractadyne_state::ITER_DIV_MAX);
                    if v != n {
                        report.clamped.push("divide iterations");
                    }
                    self.coloring.iter_div = v;
                }
            }
            None if get("cycle").is_some() => self.coloring.iter_div = 1,
            None => {}
        }
        if let Some(o) = get("offset").and_then(|s| s.parse::<f32>().ok()) {
            if o.is_finite() {
                let v = o.clamp(-1.0e6, 1.0e6);
                if v != o {
                    report.clamped.push("offset");
                }
                self.coloring.offset = v;
            } else {
                report.clamped.push("offset");
            }
        }
        if let Some(a) = get("aa").and_then(|s| s.parse::<u32>().ok()) {
            let c = a.clamp(1, 16);
            if c != a {
                report.clamped.push("anti-aliasing");
            }
            self.render_cfg.aa = c;
        }
        if let Some(n) = get("notes") {
            self.export.notes = n;
        }
        // The dual view (review finding 8): `dual=1` brings the layout and the Julia pane's own
        // camera back. A view without the key leaves the layout as it is, as it always did.
        if get("dual").as_deref() == Some("1") && self.fractal.supports_julia() {
            self.dual = true;
            self.julia_mode = false;
            if let Some(f) = get("dual_split").and_then(|s| s.parse::<f32>().ok()).filter(|f| f.is_finite()) {
                self.dual_split = f.clamp(crate::DUAL_SPLIT_MIN, crate::DUAL_SPLIT_MAX);
            }
            let jl = get("julia_view_upp_log2").and_then(|s| s.parse::<f64>().ok());
            if !self.apply_julia_pane(
                get("julia_view_center_re").as_deref(),
                get("julia_view_center_im").as_deref(),
                jl,
            ) && (jl.is_some() || get("julia_view_center_re").is_some())
            {
                report.clamped.push("Julia pane");
            }
            // The pane's own rotation, unturned without the key, as the main view's.
            self.julia_viewport.rotation = read_rotation(get("julia_view_rotation"), &mut report);
        }
        // Match the viewport's working precision to the restored zoom; drop caches.
        self.viewport.precision = fractadyne_core::precision_for_octaves(
            self.viewport.log2_magnification().max(0.0).ceil() as u64,
        );
        // ⭐If the file carries the center's SOURCE EXPRESSION, re-derive it at that precision and
        // re-apply the saved offset — overriding the decimal `center_re`/`center_im` read above — so
        // the center is exact for THIS depth and for any deeper zoom from here, not frozen at the
        // digits the decimal was written with. Read after the depth so the precision is known; a
        // file with no expression keys is unchanged. See `CenterExpr` / `center_expr_metadata_for`.
        self.apply_center_expr_fields(&get);
        self.invalidate_refs();
        self.pointer.zoom_vel = 0.0;
        self.record_nav();
        // ⚠Unknown keys and `newer` are already in `report` — `inspect_view_text` produced them.
        // A second pass here would list every unrecognized key twice.
        let _ = file_ver;
        report
    }

    /// Open any Fractadyne view or shared location and jump to it (native dialog). Accepts an
    /// exported **PNG/EXR** (view restored from its embedded metadata), a **`.fdn`** share-location
    /// file, or a Kalles Fraktaler **`.kfr`** location — dispatched by extension. This is the single
    /// discoverable entry point; `.fdn` no longer needs the Share-location dialog.
    /// Load view text — unless its checksum says it arrived damaged, in which case park it and
    /// let the user decide.
    ///
    /// ⭐⭐**The check happens BEFORE anything is applied.** `load_view_metadata` jumps the view
    /// and records history as it parses; asking afterwards would mean asking about a move that
    /// had already happened.
    ///
    /// ⚠A file with no checksum loads normally and silently. Every view written before the
    /// field existed, and every view read out of a PNG chunk, is in that case — warning about
    /// them would make the warning worthless.
    ///
    /// Returns `None` when the load was deferred to the prompt.
    pub(crate) fn load_view_checked(&mut self, text: &str, source: String) -> Option<ViewLoad> {
        if let ChecksumState::Mismatch { found, computed } = view_checksum_state(text) {
            self.dialogs.pending_view = Some(crate::PendingView {
                text: text.to_string(),
                source,
                found,
                computed,
            });
            return None;
        }
        Some(self.load_view_metadata(text))
    }

    /// Load Fractadyne location text that passed [`crate::location_text_verdict`], and say how it went.
    fn apply_location_text(&mut self, t: &str, source: String, ctx: &egui::Context) {
        // `None` means the checksum failed and the prompt has it now.
        if let Some(report) = self.load_view_checked(t, source) {
            let zoom = crate::fmt_zoom_log2(self.viewport.log2_magnification());
            self.set_toast(
                match report.note() {
                    None => tr!(export_loaded_location, zoom = zoom),
                    Some(n) => tr!(export_loaded_location_note, zoom = zoom, note = n),
                },
                ctx,
            );
        }
    }

    /// File ▸ Open on a `.fdn` or a `.txt`: read it through the sanitizing reader (`txt_location`:
    /// bounded, encoding inferred, binary refused), then load it as the one format its content
    /// parses as. Both: park it and ask which program wrote it. Neither: park it and say why, with
    /// what was inferred — the encoding, the line endings, and each format's verdict
    /// (`draw_txt_choice_dialog`). Never a silent guess, never a bare "not a location".
    fn open_text_location(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        use crate::txt_location::{findings, read_error_message, read_location_text, shown_path};
        let source = shown_path(path);
        let d = match read_location_text(path) {
            Ok(d) => d,
            Err(e) => return self.set_toast(read_error_message(&e, &source), ctx),
        };
        let f = findings(&d.text);
        match f.kinds()[..] {
            [kind] => self.load_txt_as(kind, d.text, source, ctx),
            ref kinds => {
                let ask = !kinds.is_empty();
                self.dialogs.pending_txt = Some(crate::PendingTxt { text: d.text, source, info: d.info, findings: f, ask });
            }
        }
    }

    /// Load `.txt` text as `kind`'s location: the content's verdict, or the user's choice in the
    /// prompt. A choice the text does not parse as says so and changes nothing.
    pub(crate) fn load_txt_as(
        &mut self,
        kind: crate::txt_location::TxtKind,
        text: String,
        source: String,
        ctx: &egui::Context,
    ) {
        use crate::txt_location::TxtKind;
        match kind {
            TxtKind::Fractadyne => {
                // The `.fdn` gate, on the text as its loader will read it (line endings and
                // clipboard damage repaired by `clean`, as `load_view_metadata` repairs them).
                let cleaned = fractadyne_text::clean(&text);
                if cleaned.text.len() > crate::SHARE_MAX {
                    self.set_toast(tr!(export_file_too_large), ctx);
                } else if crate::location_text_verdict(&cleaned.text).is_ok() {
                    self.apply_location_text(&text, source, ctx);
                } else {
                    self.set_toast(tr!(export_not_location, path = source), ctx);
                }
            }
            TxtKind::KallesFraktaler => match self.load_kfr_text(&text) {
                Ok(m) => self.set_toast(m, ctx),
                Err(e) => self.set_toast(tr!(export_import_failed, error = e.to_string()), ctx),
            },
        }
    }

    pub(crate) fn open_view(&mut self, ctx: &egui::Context) {
        let path = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(export_filter_view), &["png", "jpg", "jpeg", "avif", "gif", "exr", "fdn", "kfr", "txt"])
            .add_filter(tr!(export_filter_image), &["png", "jpg", "jpeg", "avif", "gif", "exr"])
            .add_filter(tr!(export_filter_location), &["fdn", "kfr", "txt"])
            .set_directory(self.dialog_dir(Self::pictures_dir))
            .pick_file());
        let Some(path) = path else { return };
        self.remember_dir(&path);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            // Shared location: a plain-text view-metadata blob (same format embedded in exports), or
            // a location saved as `.txt` (a forum attachment). Both are read the same way — the
            // encoding inferred, the program told by the content, and a failure explained.
            "fdn" | "txt" => self.open_text_location(&path, ctx),
            // Kalles Fraktaler location import.
            "kfr" => match self.load_kfr_file(&path) {
                Ok(m) => self.set_toast(m, ctx),
                Err(e) => self.set_toast(tr!(export_import_failed, error = e.to_string()), ctx),
            },
            // Exported image: restore the view from its embedded metadata (PNG, JPG, AVIF, GIF or EXR).
            _ => {
                let meta = match ext.as_str() {
                    "exr" => fractadyne_export::read_exr_metadata(&path),
                    "jpg" | "jpeg" => fractadyne_export::read_jpeg_metadata(&path),
                    "avif" => fractadyne_export::read_avif_metadata(&path),
                    "gif" => fractadyne_export::read_gif_metadata(&path),
                    _ => fractadyne_export::read_png_metadata(&path),
                };
                match meta {
                    // ⚠Our keyword, but not necessarily a view: the golden images store a
                    // repro command line under it. Say so, rather than complaining that a
                    // location which never claimed to be one is missing its center.
                    Ok(Some(m)) if !looks_like_a_view(&m) => self.set_toast(
                        tr!(export_not_view, path = path.display().to_string()),
                        ctx,
                    ),
                    Ok(Some(m)) => {
                        if let Some(report) =
                            self.load_view_checked(&m, path.display().to_string())
                        {
                            self.set_toast(
                                match report.note() {
                                    None => tr!(export_loaded_view, path = path.display().to_string()),
                                    Some(n) => {
                                        tr!(export_loaded_view_note, path = path.display().to_string(), note = n)
                                    }
                                },
                                ctx,
                            );
                        }
                    }
                    Ok(None) => self.set_toast(
                        tr!(export_no_metadata),
                        ctx,
                    ),
                    Err(e) => {
                        self.set_toast(tr!(export_read_failed, path = path.display().to_string(), error = e.to_string()), ctx)
                    }
                }
            }
        }
    }


    pub(crate) fn export_ext(&self) -> &'static str {
        self.export.format.ext()
    }

    /// How an export is written now: the format, a JPG's or an AVIF's quality, and a GIF's palette.
    pub(crate) fn export_encoding(&self) -> ExportEncoding {
        ExportEncoding {
            format: self.export.format,
            jpeg_quality: self.export.jpeg_quality,
            avif_quality: self.export.avif_quality,
            gif_colors: self.export.gif_colors,
            gif_dither: self.export.gif_dither,
        }
    }

    /// Default timestamped export filename for the current fractal.
    pub(crate) fn export_default_name(&self) -> String {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        crate::export_file_name(self.fractal.name(), stamp, self.export_ext())
    }

    /// Start a background export, prompting for a path (modal Save dialog).
    pub(crate) fn start_export(&mut self, ctx: &egui::Context, device: eframe::wgpu::Device, queue: eframe::wgpu::Queue) {
        if self.export.task.is_some() || self.export.prep.is_some() {
            return;
        }
        if !self.fractal.is_escape_time() && self.fractal != FractalKind::LSystem {
            // Before the file dialog, not after it (see `start_export_to`).
            return self.start_export_to(ctx, device, queue, std::path::PathBuf::new());
        }
        let ext = self.export_ext();
        let start_dir = self
            .export.last_dir
            .clone()
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| self.dialog_dir(Self::pictures_dir));
        let path = crate::diag::modal(|| rfd::FileDialog::new()
            .set_directory(start_dir)
            .set_file_name(self.export_default_name())
            .add_filter(ext.to_uppercase(), &[ext])
            .save_file());
        let Some(path) = path else {
            self.export.status = Some(tr!(export_canceled));
            return;
        };
        self.start_export_to(ctx, device, queue, path);
    }

    /// Quick export (the Snapshot button's "full render"): no dialog — save to the last-used
    /// folder with an auto name, at the Export dialog's settings. A render that goes to the
    /// background says so in a toast, since the Export dialog (where the progress bar lives) is
    /// not open; a synchronous one toasts its result.
    pub(crate) fn quick_export(&mut self, ctx: &egui::Context, device: eframe::wgpu::Device, queue: eframe::wgpu::Queue) {
        if self.export.task.is_some() || self.export.prep.is_some() {
            self.set_toast(tr!(export_already_running), ctx);
            return;
        }
        let dir = self
            .export.last_dir
            .clone()
            .filter(|d| d.is_dir())
            .unwrap_or_else(Self::pictures_dir);
        let path = dir.join(self.export_default_name());
        self.start_export_to(ctx, device, queue, path);
        let msg = if self.export.task.is_some() || self.export.prep.is_some() {
            tr!(
                export_snapshot_background,
                size = format!("{}×{}", self.export.width.max(1), self.export_height())
            )
        } else {
            self.export.status.clone().unwrap_or_default()
        };
        if !msg.is_empty() {
            self.set_toast(msg, ctx);
        }
    }

    /// The Snapshot button (toolbar camera, File ▸ Snapshot, Ctrl+S): per the persisted choice —
    /// ask on the first press, or capture the screen, or start a full render.
    pub(crate) fn snapshot(&mut self, ctx: &egui::Context) {
        match self.snapshot_mode {
            crate::SnapshotMode::Ask => self.dialogs.snapshot_choice_open = true,
            crate::SnapshotMode::Screen => self.quick_screenshot(),
            crate::SnapshotMode::Render => {
                if let Some((dev, q)) = self.gpu.clone() {
                    self.quick_export(ctx, dev, q);
                } else {
                    self.set_toast(tr!(export_no_gpu), ctx);
                }
            }
        }
    }

    /// Screen-capture snapshot: save the central view exactly as it appears, at screen resolution.
    /// Two-phase like the bookmark thumbnails (request now, harvest the `egui::Event::Screenshot`
    /// reply next frame) — see `process_pending_snapshot`. Zero render work.
    pub(crate) fn quick_screenshot(&mut self) {
        self.snapshot_request = true;
    }

    /// Where a screen-capture snapshot goes: the last export folder (else Pictures), named like
    /// an export but always PNG — a screenshot is 8-bit by construction, so EXR would be a lie.
    fn snapshot_path(&self) -> std::path::PathBuf {
        let dir = self
            .export.last_dir
            .clone()
            .filter(|d| d.is_dir())
            .unwrap_or_else(Self::pictures_dir);
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dir.join(crate::export_file_name(self.fractal.name(), secs, "png"))
    }

    /// Fire a requested screen-capture snapshot and harvest its reply. The window screenshot is
    /// cropped to the central fractal panel (`central_rect_px`, the same crop the bookmark
    /// thumbnails use) and written as an 8-bit PNG carrying the view metadata, so the file
    /// reopens as a location like any export. One shot in flight at a time, and never while a
    /// bookmark thumbnail is — both harvest the one `Screenshot` event stream.
    pub(crate) fn process_pending_snapshot(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.snapshot_shot.clone() {
            let shot = ctx.input(|inp| {
                inp.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            let Some(img) = shot else { return };
            self.snapshot_shot = None;
            let (iw, ih) = (img.size[0] as u32, img.size[1] as u32);
            let (x0, y0, cw, chh) = crate::thumb_crop(self.central_rect_px, iw, ih);
            let mut rgba = Vec::with_capacity((cw * chh * 4) as usize);
            for y in y0..y0 + chh {
                let row = &img.pixels[(y * iw + x0) as usize..(y * iw + x0 + cw) as usize];
                for p in row {
                    rgba.extend_from_slice(&p.to_array());
                }
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let meta = self.view_metadata();
            // The breadcrumb stays English (it goes into a crash report); the notice is translated.
            let (crumb, msg) = match fractadyne_export::write_png_rgba8(&path, cw, chh, &rgba, Some(&meta)) {
                Ok(()) => {
                    self.remember_dir(&path);
                    if let Some(parent) = path.parent() {
                        self.export.last_dir = Some(parent.to_path_buf());
                    }
                    (
                        format!("Saved screen snapshot {cw}×{chh} → {}", path.display()),
                        tr!(export_snapshot_saved, size = format!("{cw}×{chh}"), path = path.display().to_string()),
                    )
                }
                Err(e) => (format!("Snapshot failed: {e}"), tr!(export_snapshot_failed, error = e.to_string())),
            };
            crate::diag::breadcrumb(crumb);
            self.export.status = Some(msg.clone());
            self.set_toast(msg, ctx);
            return;
        }
        if self.snapshot_request && self.thumb_shot.is_none() {
            self.snapshot_request = false;
            self.snapshot_shot = Some(self.snapshot_path());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }

    /// Stamp the "Fd" mark into a linear RGBA image buffer if the watermark is enabled and built.
    pub(crate) fn apply_watermark(&self, pixels: &mut [f32], w: u32, h: u32) {
        if self.watermark {
            if let Some(ov) = &self.watermark_overlay {
                stamp_watermark(pixels, w, h, ov);
            }
        }
    }

    }

/// Nominal work of an export, in iteration steps: samples (pixels × ss²) × iterations — the unit
/// every dispatch budget in this codebase is priced in. Saturating, so an absurd request cannot
/// wrap to "cheap".
pub(crate) fn export_nominal_steps(width: u32, height: u32, ss: u32, max_iter: u32) -> u64 {
    (width as u64)
        .saturating_mul(height as u64)
        .saturating_mul((ss as u64).saturating_mul(ss as u64))
        .saturating_mul(max_iter as u64)
}

/// Above this nominal work an export never takes the synchronous main-thread path, whatever its
/// depth. 5e11 steps is a few seconds at the ~1e11 steps/s a mid-range GPU manages in the
/// perturbation modes — the longest the window may plausibly freeze for a "quick" save — and it
/// is 3,400× below the 2026-09-12 field case (1.7e15) that froze the UI for seven minutes and
/// then lost the device. Reached at, e.g., 3840×2160 with 2× supersampling above ~15,000
/// iterations, or a 1080p export past ~240,000.
pub(crate) const SYNC_EXPORT_MAX_STEPS: u64 = 500_000_000_000;

/// Is this export too much work for the synchronous (main-thread, glitch-corrected) path?
pub(crate) fn export_is_heavy(nominal_steps: u64) -> bool {
    nominal_steps > SYNC_EXPORT_MAX_STEPS
}

impl FractadyneApp {
    /// Render one export view — glitch-corrected when enabled and applicable, else the plain path.
    /// `vp` + `julia` identify the view (correction maps glitched pixels back to coordinates to seed
    /// fresh references). Correction is synchronous (multi-pass GPU + readback), so this must run on
    /// the thread owning the device; it falls back to the plain render for aux coloring / oversized
    /// views / when nothing is glitched. The correction loop is wall-clock bounded by
    /// the correction work budget (its dispatches are tiled; see `render::CorrectionBudget`).
    #[allow(clippy::too_many_arguments)] // REFACTOR-PLAN Phase 2/4: fold the request params into a struct
    fn render_export_view(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &fractadyne_core::Viewport,
        julia: bool,
        req: &fractadyne_gpu::ExportRequest,
        progress: &std::sync::atomic::AtomicU32,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<fractadyne_gpu::ExportResult, fractadyne_gpu::GpuError> {
        // Auto-normalized coloring (`--normalize`): map the palette cycle to the frame's escape-value
        // range so extreme-depth views don't alias into speckle. Falls through to the normal path for
        // aux coloring / all-interior frames / oversized supersampled buffers.
        if self.coloring.normalize {
            // Single export: no prior-frame range to smooth against (`None`) → the frame's own range.
            if let Some((res, _range)) = self
                // Interactive single export: the standard export tile budget (not the tour's tighter
                // one — an on-screen export is a one-off, not a many-frame sequence).
                .render_export_normalized(device, queue, vp, julia, req.width, req.height, req.ss, crate::render::NormRange::OwnFrame, None, Some(req), 20_000_000_000)
            {
                return Ok(res);
            }
        }
        if self.correction_wanted(julia) {
            let budget = crate::render::CorrectionBudget::standard();
            if let Some(res) = self.render_export_corrected(device, queue, vp, julia, req.width, req.height, Some(req), budget) {
                // Said, not silent: `--gpus` opened other cards, and this render did not use them.
                if !self.export_extra.is_empty() {
                    crate::diag::log_line("render", "--gpus: multi-reference correction renders on the window's card only");
                }
                return Ok(res);
            }
        }
        if !self.export_extra.is_empty() {
            return self.render_export_split(device, queue, req, progress, cancel);
        }
        // `--shot … --image` renders at the Export dialog's settings, Use all graphics cards
        // included: the same split the dialog's own export thread makes (`spawn_export_worker`).
        if self.export.all_gpus && self.harness.shot.is_some() {
            if let Some(info) = self.render_state.as_ref().map(|rs| rs.adapter.get_info()) {
                let extra = crate::gpu_worker::open_other_cards(&info);
                if !extra.is_empty() {
                    return render_split((device, queue, &self.gpu_name), &extra, req, progress, cancel);
                }
            }
        }
        fractadyne_gpu::render_export(device, queue, req, progress, cancel)
    }

    /// The plain export across the window's card and `export_extra` (`--render … --gpus`), with a
    /// line saying who rendered what. A request the split cannot take (outside the chunked
    /// iterate) renders on the window's card, as `render_export_multi` decides and this says.
    fn render_export_split(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &fractadyne_gpu::ExportRequest,
        progress: &std::sync::atomic::AtomicU32,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<fractadyne_gpu::ExportResult, fractadyne_gpu::GpuError> {
        render_split((device, queue, &self.gpu_name), &self.export_extra, req, progress, cancel)
    }

    /// End-of-render perf + counter summary (D3.1/D3.2/D3.3): pure-GPU pass times, the
    /// nominal steps/s figure the Fraktaler-3 throughput gap is measured in, and the shader
    /// event counters (execution proof — a zero counter on a path the render claims to
    /// exercise means dead code). Logged un-gated per export (exports are rare) and appended
    /// to logs/perf.jsonl under FRACTADYNE_PERF=1. Each zoom-video strip logs one too.
    pub(crate) fn log_export_perf(
        kind: &str,
        req: &fractadyne_gpu::ExportRequest,
        r: &fractadyne_gpu::ExportResult,
    ) {
        let px = (r.width as u64 * r.height as u64).saturating_mul((r.ss as u64) * (r.ss as u64));
        let nominal = px.saturating_mul(req.max_iter as u64);
        let gsps = if r.iterate_ms > 0.0 {
            nominal as f64 / (r.iterate_ms / 1000.0) / 1.0e9
        } else {
            0.0
        };
        let c = &r.counters;
        // Step accounting (1-in-64 pixel grid): executed loop trips against iterations advanced,
        // and the share of full mode-2 steps taken in the df32 tail phase.
        let st = fractadyne_gpu::StepStats::from_u64_slots(c);
        let big_pct = if st.full > 0 { 100.0 * st.big as f64 / st.full as f64 } else { 0.0 };
        crate::diag::log_line(
            "perf",
            &format!(
                "{kind}: {}x{} ss={} mode={} iter={} gpu_iterate={:.1}ms gpu_color={:.1}ms \
                 max_dispatch={:.0}ms tiles={} passes={} ~{gsps:.2} Gsteps/s (nominal) | counters: \
                 rebase={} ext={} glitch={} bla_skip={} maxiter={} | steps (1/64 px): px={} \
                 executed={} iterations={} = {:.1} per step, full={} of which in df32 {big_pct:.1}%, renormalized px={}",
                r.width,
                r.height,
                r.ss,
                req.mode,
                req.max_iter,
                r.iterate_ms,
                r.color_ms,
                r.max_dispatch_ms,
                r.tiles_total,
                r.chunk_passes,
                c[fractadyne_gpu::CTR_REBASE],
                c[fractadyne_gpu::CTR_EXT_SAMPLE],
                c[fractadyne_gpu::CTR_GLITCH],
                c[fractadyne_gpu::CTR_BLA_SKIP],
                c[fractadyne_gpu::CTR_MAXITER],
                st.sampled_px,
                st.executed,
                st.iterations,
                st.iters_per_step(),
                st.full,
                st.renorm_px,
            ),
        );
        crate::diag::perf_jsonl(&format!(
            "\"kind\":\"{kind}\",\"w\":{},\"h\":{},\"ss\":{},\"mode\":{},\"iter\":{},\
             \"gpu_iterate_ms\":{:.3},\"gpu_color_ms\":{:.3},\"max_dispatch_ms\":{:.1},\
             \"tiles\":{},\"passes\":{},\"gsteps_nominal\":{gsps:.3},\
             \"ctr_rebase\":{},\"ctr_ext\":{},\"ctr_glitch\":{},\"ctr_bla\":{},\"ctr_maxiter\":{},\
             \"step_px\":{},\"step_executed\":{},\"step_iterations\":{},\"step_full\":{},\"step_big\":{},\"step_renorm\":{}",
            r.width,
            r.height,
            r.ss,
            req.mode,
            req.max_iter,
            r.iterate_ms,
            r.color_ms,
            r.max_dispatch_ms,
            r.tiles_total,
            r.chunk_passes,
            c[fractadyne_gpu::CTR_REBASE],
            c[fractadyne_gpu::CTR_EXT_SAMPLE],
            c[fractadyne_gpu::CTR_GLITCH],
            c[fractadyne_gpu::CTR_BLA_SKIP],
            c[fractadyne_gpu::CTR_MAXITER],
            st.sampled_px,
            st.executed,
            st.iterations,
            st.full,
            st.big,
            st.renorm_px,
        ));
    }

    /// The effective view a CLI render is about to draw, printed **un-gated** before any
    /// one-shot render (D4.2): a batch that silently renders the wrong location (F8 rendered
    /// the home view twenty times) announces itself on the first line. Center digits are
    /// elided past 48 chars — enough to distinguish locations at any depth.
    fn cli_render_manifest(&self, w: u32, h: u32, out: &std::path::Path) -> String {
        let elide = |s: String| -> String {
            if s.len() > 48 {
                format!("{}…({} digits)", &s[..48], s.len())
            } else {
                s
            }
        };
        let l2 = self.viewport.log2_magnification();
        let l10 = l2 * std::f64::consts::LOG10_2;
        format!(
            "center=({}, {}) zoom={:.4}e{}x iter={}{} size={}x{} ss={} glitch_correct={} out={}",
            elide(fractadyne_core::to_decimal_string(&self.viewport.center_x)),
            elide(fractadyne_core::to_decimal_string(&self.viewport.center_y)),
            10f64.powf(l10.fract().abs()),
            l10.floor() as i64,
            self.render_cfg.max_iter,
            if self.render_cfg.auto_iter { " (auto-capped)" } else { " (explicit)" },
            w,
            h,
            self.export.ss.max(1),
            self.render_cfg.glitch_correct,
            out.display(),
        )
    }

    /// Synchronously render the current view and write it to `path` (used by the
    /// headless `--render` CLI mode). Blocks until done; returns a status message.
    pub(crate) fn render_to_file(
        &mut self,
        ctx: &egui::Context,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        path: &std::path::Path,
    ) -> Result<String, crate::error::AppError> {
        use std::sync::atomic::AtomicBool;
        use std::sync::atomic::AtomicU32;
        let manifest = if self.fractal == FractalKind::LSystem {
            format!(
                "L-system \"{}\" order {} size={}x{} ss={} out={}",
                self.lsystem.system.name,
                self.lsystem.order_at(&self.viewport),
                self.export.width,
                self.export_height(),
                self.export.ss,
                path.display()
            )
        } else {
            self.cli_render_manifest(self.export.width, self.export_height(), path)
        };
        crate::diag::log_line("render", &manifest);
        crate::diag::breadcrumb(format!(
            "CLI render {}x{} → {}",
            self.export.width,
            self.export_height(),
            path.display()
        ));
        // A palette fitted to the picture's own values (the orbit trap with "Always fit range", the
        // orbit's shape always: coloring plan F3) is fitted to this frame, as a tour's frame is: a
        // headless run has no live window to take it from, and the fixed rate it fell back to drew
        // the orbit's shape nearly one color. The statistics the layer, the bump and the gloss draw
        // are fitted to it likewise (`layer_fit`).
        // A dual view's two panes each to its own values, as the live view fits each pane's.
        let fit = |app: &mut Self, req: &mut fractadyne_gpu::ExportRequest| {
            if app.trap_fit_wanted() {
                app.fit_trap_to_frame(device, queue, req, &AtomicBool::new(false));
            }
            app.fit_layer_to_frame(device, queue, req);
        };
        let job = match self.build_export_job() {
            ExportJob::Single(mut req) if self.fractal != FractalKind::LSystem => {
                fit(self, &mut req);
                ExportJob::Single(req)
            }
            ExportJob::SideBySide(mut a, mut b) => {
                fit(self, &mut a);
                fit(self, &mut b);
                ExportJob::SideBySide(a, b)
            }
            ExportJob::Separate(mut a, mut b) => {
                fit(self, &mut a);
                fit(self, &mut b);
                ExportJob::Separate(a, b)
            }
            j => j,
        };
        let progress = std::sync::Arc::new(AtomicU32::new(0));
        // Progress to stderr every ~2 s (D1.5): distinguishes "slow" from "hung" without
        // killing the process, and stamps the watchdog while tiles are moving.
        // (`&progress` deref-coerces to `&AtomicU32` at the call sites below.)
        let _pump = crate::diag::progress_pump("render", progress.clone());
        let cancel = AtomicBool::new(false);
        let meta = self.export_meta_live();
        let enc = self.export_encoding();
        let write = |p: &std::path::Path, w: u32, h: u32, mut px: Vec<f32>, meta: &str| {
            let t = std::time::Instant::now();
            self.apply_watermark(&mut px, w, h);
            let r = enc.write(p, w, h, &px, meta);
            // The file phase, on its own line so a benchmark can split it from the GPU phases:
            // a 4K PNG's encode is a CPU cost every renderer pays, and the one the `[fd-perf]
            // cli-render` line cannot see.
            crate::diag::log_line(
                "perf",
                &format!(
                    "file-write: {} {w}x{h} {} bytes in {:.1}ms (encode+write){}",
                    enc.format.ext(),
                    std::fs::metadata(p).map_or(0, |m| m.len()),
                    t.elapsed().as_secs_f64() * 1000.0,
                    if r.is_err() { " FAILED" } else { "" },
                ),
            );
            r
        };
        // An L-system draws through its segment pass (`lsystem_view::export`).
        if self.fractal == FractalKind::LSystem {
            let mut r = self.lsystem_export_job().render(device, queue, &progress, &cancel).map_err(crate::error::AppError::Message)?;
            if self.show_location {
                crate::scripting::stamp_location(ctx, &mut r.pixels, r.width, r.height, &self.viewport);
            }
            write(path, r.width, r.height, r.pixels, &meta.main)?;
            return Ok(format!("Saved {}×{}{} → {}", r.width, r.height, lsystem_export_note(r.stopped), path.display()));
        }
        // Each view is glitch-corrected when enabled + applicable (single and both dual panels).
        let view = |vp: &fractadyne_core::Viewport, julia: bool, req: &fractadyne_gpu::ExportRequest| {
            self.render_export_view(device, queue, vp, julia, req, &progress, &cancel)
        };
        match job {
            ExportJob::Single(req) => {
                let mut r = view(&self.viewport, self.julia_mode, &req)?;
                Self::log_export_perf("cli-render", &req, &r);
                if self.show_location {
                    crate::scripting::stamp_location(ctx, &mut r.pixels, r.width, r.height, &self.viewport);
                }
                write(path, r.width, r.height, r.pixels, &meta.main)?;
                Ok(format!("Saved {}×{} → {}", r.width, r.height, path.display()))
            }
            ExportJob::SideBySide(a, b) => {
                let ra = view(&self.viewport, false, &a)?;
                let rb = view(&self.julia_viewport, true, &b)?;
                Self::log_export_perf("cli-render-map", &a, &ra);
                Self::log_export_perf("cli-render-julia", &b, &rb);
                let (w, h, px) = stitch_side_by_side(&ra, &rb);
                write(path, w, h, px, &meta.main)?;
                Ok(format!("Saved {w}×{h} → {}", path.display()))
            }
            ExportJob::Separate(a, b) => {
                let (pmap, pjul) = separate_paths(path);
                let ra = view(&self.viewport, false, &a)?;
                write(&pmap, ra.width, ra.height, ra.pixels, &meta.main)?;
                let rb = view(&self.julia_viewport, true, &b)?;
                write(&pjul, rb.width, rb.height, rb.pixels, meta.julia_file())?;
                Ok(format!("Saved 2 files → {}", pmap.display()))
            }
        }
    }

    /// Render the **raw iteration texture** for the current view and write it as an EXR
    /// (`--render-iter`): four 32-bit float channels — R = smooth iteration (negative ⇒
    /// in-set/interior), G/B = slope normal (x, y), A = log₂(distance estimate in pixels).
    /// Lets a reviewer diff iteration data directly, removing coloring as a confound.
    /// Single-tile, clamped to the GPU's max texture dimension.
    pub(crate) fn render_iter_to_file(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        path: &std::path::Path,
    ) -> Result<String, crate::error::AppError> {
        crate::diag::log_line(
            "render",
            &self.cli_render_manifest(self.export.width, self.export_height(), path),
        );
        crate::diag::breadcrumb(format!("CLI iter render → {}", path.display()));
        let mut req = self.current_export_request_for(&self.viewport, self.julia_mode);
        // Raw counts are taken at pixel centers, one sample each. CHUNKED, as an export and the
        // audits iterate (2026-11-03): `render_iter` submits the whole ask in one dispatch, which
        // a heavy view can stretch past the GPU watchdog (the bench ladder's scene 59 runs 28.5M
        // iterations), and the bench kit's inspection pass asks for every scene's raw counts.
        req.ss = 1;
        let r = fractadyne_gpu::render_iter_tiled(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET, None, None, None)?;
        let meta = format!(
            "{}\n# iteration-data EXR: R=smooth_iter (<0 = interior), G=normal.x, \
             B=normal.y, A=log2(distance_estimate_px)",
            self.view_metadata()
        );
        // RAW, not the color writer: these channels are DATA (a smooth iteration count in the
        // hundreds of thousands, signed normals, a log2 distance estimate), and `write_exr`
        // clamps R/G/B to [0,1] and applies the sRGB transfer. Using it here left the iteration
        // channel a constant 1.0 — see `write_exr_raw`.
        fractadyne_export::write_exr_raw(path, r.width, r.height, &r.pixels, Some(&meta))?;
        Ok(format!("Saved iteration EXR {}×{} → {}", r.width, r.height, path.display()))
    }

    /// `--render-lanes DIR` (coloring plan B9): every lane of the view's G-buffer, exactly as the GPU
    /// computed it, as `.npy` files of 32-bit floats a Python prototype loads with `np.load`, at any
    /// depth: `count`, `normal_x`, `normal_y`, `de_log2` (the main plane, as `--render-iter` has it),
    /// one file per orbit statistic the frame accumulated (`stripe`, `triangle`, `trap`, `angle`: the
    /// method's own and any `--lanes` asks for), the baked palette (`palette.npy`, N×4 display RGBA)
    /// and the inside's when it has one, the view (`view.fdn`, which File ▸ Open view reopens) and
    /// `view.json`, which says what each lane holds and the palette map the method colors by.
    /// `scripts/lanes.py` loads the folder. One sample a pixel, as `--render-iter`.
    pub(crate) fn render_lanes_to_dir(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        dir: &std::path::Path,
    ) -> Result<String, crate::error::AppError> {
        crate::diag::log_line("render", &self.cli_render_manifest(self.export.width, self.export_height(), dir));
        crate::diag::breadcrumb(format!("CLI lanes render → {}", dir.display()));
        let vp = self.viewport.clone();
        let req = self.lanes_request_for(&vp, self.julia_mode, self.render_cli.lanes_stats);
        let r = fractadyne_gpu::render_lanes(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET)?;
        let (files, stats) = self.write_lanes(dir, &vp, &req, &r)?;
        Ok(format!(
            "Saved {} lanes {}×{} ({}, statistics: {stats}) → {}",
            files.iter().filter(|f| f.ends_with(".npy")).count(),
            r.width,
            r.height,
            lanes_band(req.mode),
            dir.display()
        ))
    }

    /// The request a lanes render of `vp` makes: the export's own, one sample a pixel, with the
    /// statistics `extra` names joined to the method's for this ONE request, as the coloring matrix's
    /// G-buffer check asks it (`orbit_stats_override`): every rule of the request (the series, BLA's
    /// lanes) then sees the set the frame accumulates.
    pub(crate) fn lanes_request_for(
        &mut self,
        vp: &crate::Viewport,
        julia: bool,
        extra: Option<fractadyne_core::coloring::StatSet>,
    ) -> fractadyne_gpu::ExportRequest {
        self.coloring.orbit_stats_override = extra;
        let mut req = self.current_export_request_for(vp, julia);
        self.coloring.orbit_stats_override = None;
        req.ss = 1;
        req
    }

    /// Write a lanes render `r` of `req` (the view `vp`) to `dir` ([`Self::render_lanes_to_dir`]'s
    /// files): the names written, and the statistics the frame accumulated.
    pub(crate) fn write_lanes(
        &self,
        dir: &std::path::Path,
        vp: &crate::Viewport,
        req: &fractadyne_gpu::ExportRequest,
        r: &fractadyne_gpu::ExportResult,
    ) -> Result<(Vec<String>, fractadyne_core::coloring::StatSet), crate::error::AppError> {
        use fractadyne_core::coloring::Stat;
        std::fs::create_dir_all(dir)?;
        let (w, h) = (r.width as usize, r.height as usize);
        let plane = |px: &[f32], ch: usize| px.chunks_exact(4).map(|t| t[ch]).collect::<Vec<f32>>();
        let mut files: Vec<String> = Vec::new();
        let mut save = |name: &str, shape: &[usize], data: &[f32]| -> Result<(), crate::error::AppError> {
            let file = format!("{name}.npy");
            fractadyne_export::write_npy_f32(&dir.join(&file), shape, data)?;
            files.push(file);
            Ok(())
        };
        for (ch, name) in ["count", "normal_x", "normal_y", "de_log2"].into_iter().enumerate() {
            save(name, &[h, w], &plane(&r.pixels, ch))?;
        }
        // Only the lanes the frame accumulated: the others hold `AUX_NONE`'s constants (the angle's
        // lane is written whenever any statistic is, but it is a lane only when asked for).
        let stats = req.iter_stats();
        for s in stats.iter() {
            let ch = match s {
                // The orbit's shape takes the stripe's lane (F3), its mean mapped (`shape_value`).
                Stat::Stripe | Stat::Shape => 0,
                Stat::Triangle => 1,
                Stat::Trap => 2,
                Stat::Angle => 3,
            };
            save(s.spec().key, &[h, w], &plane(&r.aux, ch))?;
        }
        let flat = |lut: &[[f32; 4]]| lut.iter().flatten().copied().collect::<Vec<f32>>();
        save("palette", &[req.lut.len(), 4], &flat(&req.lut))?;
        if let Some(lut) = req.interior.lut.as_ref() {
            save("inside_palette", &[lut.len(), 4], &flat(lut))?;
        }
        let julia = req.julia != 0;
        let view = self.view_metadata_of(vp, julia, None, true);
        fractadyne_state::durable::write_atomic(&dir.join("view.fdn"), crate::export::wrap_view_text(&format!("{view}\n")).as_bytes())?;
        files.push("view.fdn".into());
        let band = lanes_band(req.mode);
        let method = fractadyne_core::coloring::ColorMethod::from_gpu_id(req.color_method).unwrap_or_default();
        let trap = fractadyne_core::coloring::TrapType::from_gpu_id(req.trap_type).unwrap_or_default();
        let json = serde_json::json!({
            "format": "fractadyne-lanes",
            "format_version": 1,
            "app": crate::sysinfo::version_string(),
            "width": w,
            "height": h,
            "fractal": self.fractal.name(),
            "julia": julia,
            "center_re": fractadyne_core::to_decimal_string(&vp.center_x),
            "center_im": fractadyne_core::to_decimal_string(&vp.center_y),
            "log2_zoom": vp.log2_magnification(),
            "zoom": crate::fmt_zoom_field(vp.log2_magnification()),
            "max_iter": req.max_iter,
            "band": band,
            "bla": req.bla_on != 0,
            "series_skip": req.sa_skip,
            // The count lane holds each count less this (coloring plan D2): add it back, in f64.
            "count_base": r.count_base,
            "stats": stats.to_string(),
            "files": files,
            "lanes": {
                "count": "smooth iteration count less count_base: N + 1 - log_p(log2|z_N|) - count_base; -1 inside the set (or not escaped by max_iter), -2 a glitched pixel",
                "normal_x": "slope normal u = z/(dz/dc), normalized, x; 0 inside",
                "normal_y": "slope normal, y; 0 inside",
                "de_log2": "log2 of the distance estimate in pixels; 1e30 inside or where there is none",
                "stripe": "stripe average, 0..1, blended between the last two averages by the band position",
                "triangle": "triangle-inequality average, 0..1, blended as stripe",
                "trap": "the orbit's nearest approach to the trap shape, placed at coloring.trap_center, turned and sized (1e30 if never)",
                "angle": "the final z's angle, 0..1 (atan2/2pi + 0.5)",
                "shape": "the orbit's shape (coloring.orbit_shape), its window-weighted mean over the orbit (or the tail, coloring.stripe_tail_len while coloring.stripe_tail) mapped as the palette fit takes it: spike -8 + 76m, swirl 30 + 38m, area 30 + 9.2 asinh(30m), swept -8 + 18.4 asinh(30m), modulus -8 + 30.4m",
            },
            "coloring": {
                "method": method.key(),
                "cycle": req.cycle,
                "offset": req.offset,
                // The curve's key (C2): linear, log, sqrt, cbrt, root4, loglog or square.
                "norm_mode": fractadyne_core::coloring::Transfer::from_gpu_id(req.norm_mode).unwrap_or_default().key(),
                "norm_lo": req.norm_lo,
                "palette_entries": req.lut.len(),
                "palette_smooth": req.lut_smooth,
                "palette_aa": req.aa_palette.gpu_word(),
                "stripe_freq": req.stripe_freq,
                "stripe_tail": req.stripe_tail,
                "stripe_tail_len": req.stripe_tail_len,
                "orbit_shape": req.shape_kind.key(),
                "trap": trap.key(),
                // Where it sits, as the shape uses it (F4): a point has no turn or size.
                "trap_center": req.trap_place.center,
                "trap_rotation": req.trap_place.rotation,
                "trap_size": req.trap_place.size,
                "interior_color": req.interior_col,
                "inside_palette_smooth": req.interior.lut_smooth,
                "inside_cycle": req.interior.cycle,
                "inside_offset": req.interior.offset,
            },
            "palette_map": "t = mapped(v) * cycle + offset, mapped(v) = v (linear) or T(max(v - norm_lo, 0)) for the curve norm_mode names (log: ln(d + 1), sqrt, cbrt, root4: d^(1/4), loglog: ln(ln(d + 1) + 1), square: d^2), v the method's lane; the color is the palette at fract(t), linearly interpolated between entry centers when palette_smooth",
        });
        let text = serde_json::to_string_pretty(&json).map_err(|e| crate::error::AppError::Message(e.to_string()))?;
        fractadyne_state::durable::write_atomic(&dir.join("view.json"), format!("{text}\n").as_bytes())?;
        Ok((files, stats))
    }


    /// Whether an export glitch-corrects a view: the user's setting, EXCEPT for the holomorphic
    /// families in Mandelbrot mode (Mandelbrot, Multibrot 3–5), where it never runs.
    ///
    /// ⭐Measured, not assumed (`--glitch-audit`, 2026-09-28). The audit checks the pixels
    /// correction changes against the arbitrary-precision oracle, with a control set that has to
    /// agree first. Across four Mandelbrot corpus scenes and Multibrot 3 at 1e6×, 120 changed
    /// pixels:
    /// - correction repaired **none**;
    /// - it made **15** worse — pixels it left flagged after its 64-reference cap, painted as
    ///   interior;
    /// - the rest were unchanged in effect, or chaotic within ±0.001 px (neither render right).
    ///
    /// With Zhuoran rebasing, the Pauldelbrot flags on these families are false positives. The
    /// loop cost up to 5× the render (4.6e1105: 76 s against 15.6 s). The live view never ran it.
    ///
    /// Julia views and the non-holomorphic families keep the setting: the Burning Ship audit was
    /// inconclusive (nothing flagged at 1e5×; the deep views tried were noise, where no pixel can
    /// be judged).
    pub(crate) fn correction_wanted(&self, julia: bool) -> bool {
        correction_applies(self.render_cfg.glitch_correct, self.fractal.formula_id(), julia)
    }

    /// [`Self::correction_wanted`] for a whole job: the synchronous corrected path is all-or-nothing, so
    /// a dual job corrects only when both of its views would.
    fn job_wants_correction(&self, job: &ExportJob) -> bool {
        match job {
            ExportJob::Single(_) => self.correction_wanted(self.julia_mode),
            ExportJob::SideBySide(..) | ExportJob::Separate(..) => {
                self.correction_wanted(false) && self.correction_wanted(true)
            }
        }
    }

    /// Fully render + write a glitch-corrected export synchronously (main thread), for every job
    /// layout. `Some(status)` = handled (success message, or a write-error message); `None` = a view
    /// can't be corrected (aux coloring / oversized), so the caller falls back to the plain threaded
    /// path. Correction re-renders per reference, so it can't use the tiled worker's progress model.
    fn export_corrected_sync(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        path: &std::path::Path,
        job: &ExportJob,
        hud: Option<&crate::scripting::HudOverlay>,
    ) -> Option<Result<String, String>> {
        let meta = self.export_meta_live();
        let correct = |vp: &fractadyne_core::Viewport, julia: bool, req: &fractadyne_gpu::ExportRequest| {
            let budget = crate::render::CorrectionBudget::standard();
            self.render_export_corrected(device, queue, vp, julia, req.width, req.height, Some(req), budget)
        };
        let write = |p: &std::path::Path,
                     w: u32,
                     h: u32,
                     mut px: Vec<f32>,
                     meta: &str|
         -> Result<(), fractadyne_export::ExportError> {
            self.apply_watermark(&mut px, w, h);
            if let Some(ov) = hud {
                crate::scripting::blit_location_overlay(&mut px, w, h, ov);
            }
            self.export_encoding().write(p, w, h, &px, meta)
        };
        let status = |res: Result<(), fractadyne_export::ExportError>, ok: String| match res {
            Ok(_) => Ok(ok),
            Err(e) => Err(tr!(export_failed, error = e.to_string())),
        };
        match job {
            ExportJob::Single(req) => {
                let r = correct(&self.viewport, self.julia_mode, req)?;
                let (w, h) = (r.width, r.height);
                Some(status(
                    write(path, w, h, r.pixels, &meta.main),
                    tr!(export_saved_corrected, size = format!("{w}×{h}"), path = path.display().to_string()),
                ))
            }
            ExportJob::SideBySide(a, b) => {
                let ra = correct(&self.viewport, false, a)?;
                let rb = correct(&self.julia_viewport, true, b)?;
                let (w, h, px) = stitch_side_by_side(&ra, &rb);
                Some(status(
                    write(path, w, h, px, &meta.main),
                    tr!(export_saved_corrected, size = format!("{w}×{h}"), path = path.display().to_string()),
                ))
            }
            ExportJob::Separate(a, b) => {
                let ra = correct(&self.viewport, false, a)?;
                let rb = correct(&self.julia_viewport, true, b)?;
                let (pmap, pjul) = separate_paths(path);
                let w1 = write(&pmap, ra.width, ra.height, ra.pixels, &meta.main);
                let w2 = write(&pjul, rb.width, rb.height, rb.pixels, meta.julia_file());
                Some(status(w1.and(w2), tr!(export_saved_two_corrected, path = pmap.display().to_string())))
            }
        }
    }

    /// Render the current job on a worker thread and write to `path` (or, for dual
    /// "separate", to `path` + a sibling). The UI stays responsive; result via channel.
    pub(crate) fn start_export_to(
        &mut self,
        ctx: &egui::Context,
        device: eframe::wgpu::Device,
        queue: eframe::wgpu::Queue,
        path: std::path::PathBuf,
    ) {
        if self.export.task.is_some() || self.export.prep.is_some() {
            return;
        }
        // The export renderer iterates escape-time formulas; a Life universe goes through its own
        // display pass, which the export path does not have yet (design/automata.md, phase 2).
        // Refused in words rather than rendered as some formula under Life's name.
        if !self.fractal.is_escape_time() && self.fractal != FractalKind::LSystem {
            self.set_toast(tr!(export_life_unavailable), ctx);
            return;
        }
        // Start the export clock now — for a deep export this includes the (long) off-thread
        // reference build, which is part of the wait the user is timing.
        self.export.started = Some(std::time::Instant::now());

        // ⭐Remember where it is going, so the "open when done" option has a path that does not
        // depend on the wording of a status message.
        self.export.dest = Some(path.clone());
        if let Some(parent) = path.parent() {
            self.export.last_dir = Some(parent.to_path_buf());
        }
        self.remember_dir(&path);
        // An L-system draws through its segment pass, not the export renderer
        // (`lsystem_view::export`).
        if self.fractal == FractalKind::LSystem {
            let hud = self
                .show_location
                .then(|| crate::scripting::build_location_overlay(ctx, &self.viewport, self.export_height()))
                .flatten();
            self.spawn_lsystem_export(device, queue, path, hud);
            return;
        }
        // Deep export: build the (slow, bignum) MAP reference orbit OFF the main thread so the UI
        // stays responsive instead of freezing (at extreme depth the reference build alone is
        // minutes). The render dispatches once it lands — see the `export_prep` poll in `update()`.
        // Works for single AND dual (the dual Julia panel is usually shallow and builds instantly in
        // the poll). Glitch correction is skipped at this depth (its multi-pass re-render would
        // re-block the UI); shallower exports keep the synchronous path below (fast; correction applies).
        //
        // ⭐⭐**"Shallow" was a proxy for "fast", and the proxy failed.** Depth alone chose the path;
        // the cost is pixels × samples × iterations. Field case 2026-09-12: 4.4e21× (below the
        // threshold) at 5120×4035, ss 4, 5,223,168 iterations = 1.7e15 nominal steps went down the
        // synchronous path — seven minutes of "Not Responding" on the main thread, then a device
        // loss with no way to cancel. The gate is now depth OR estimated work (`export_is_heavy`):
        // a heavy export takes the worker path (progress + cancel), and like the deep path it skips
        // glitch correction, which is stated in the status rather than silently dropped.
        let (ew, eh, ess) = (self.export.width.max(1), self.export_height(), self.export.ss.max(1));
        let eiter = self.export_eff_iter(&self.viewport, !self.dual && self.julia_mode);
        let heavy = export_is_heavy(export_nominal_steps(ew, eh, ess, eiter));
        if self.viewport.magnification() >= crate::PERT_FE_THRESHOLD || heavy {
            let map_julia = !self.dual && self.julia_mode; // the dual map panel is Mandelbrot
            // The reference is for the view on screen, so the current settings are the right ones.
            let budget = crate::render::IterBudget::current(self);
            if let Some(rx) = self.spawn_export_reference(&self.viewport, map_julia, budget) {
                self.export.prep = Some(ExportPrep {
                    rx,
                    map_vp: self.viewport.clone(),
                    julia_mode: self.julia_mode,
                    julia_vp: self.dual.then(|| self.julia_viewport.clone()),
                    dual_mode: self.export.dual_mode,
                    path,
                    julia_c: self.julia_c,
                    size: (ew, eh, ess),
                });
                self.export.status = Some(if heavy {
                    tr!(export_large, size = format!("{ew}×{eh}"), ss = ess, iterations = eiter)
                } else {
                    tr!(export_preparing_deep)
                });
                return;
            }
        }
        let job = self.build_export_job();
        // Optional location HUD: rasterized here on the main thread (needs the egui font atlas), then
        // blitted by the sync/worker write paths (which have no context). Built from the map view;
        // it lands on the image's top-left — which for a side-by-side dual stitch is the map panel.
        let hud = self
            .show_location
            .then(|| crate::scripting::build_location_overlay(ctx, &self.viewport, self.export_height()))
            .flatten();
        // Glitch correction re-renders per reference (synchronous, main thread), so it runs here
        // rather than on the tiled worker. Handles single + dual layouts; falls back to the threaded
        // path for aux coloring methods or views past the ~32 MP / single-texture correction limit.
        // Never for a heavy export (see above): a direct-mode view has no reference to prepare, so
        // it lands here, and the synchronous path would freeze the UI for the whole render.
        if !heavy && self.job_wants_correction(&job) {
            let t0 = std::time::Instant::now();
            let done = self.export_corrected_sync(&device, &queue, &path, &job, hud.as_ref());
            // Synchronous offscreen work on the UI thread, whether or not it produced the image
            // (see `render::tripwire_dt`).
            self.perf.offscreen_ms += t0.elapsed().as_secs_f64() * 1000.0;
            if let Some(msg) = done {
                self.export.status = Some(self.finish_export_status(msg));
                return;
            }
        }
        let meta = self.export_meta_live();
        self.spawn_export_worker(device, queue, job, path, hud, meta);
    }

    /// Whether the cursor must leave the Julia parameter alone: the Export dialog is open, or an
    /// export is preparing or rendering.
    ///
    /// An unpinned Julia panel follows the cursor over the Mandelbrot panel, and with click-to-zoom
    /// on a plain click zooms rather than pins (Ctrl+click pins), so the panel is often unpinned.
    /// Reaching the dialog's controls, or simply moving the mouse while a deep export prepared,
    /// moved the Julia set on screen and in the file (reported 2026-11-07); it also re-rendered the
    /// Julia panel on the GPU the export was using.
    pub(crate) fn export_holds_julia(&self) -> bool {
        self.export.open || self.export.task.is_some() || self.export.prep.is_some()
    }

    /// Format an export duration compactly: `8.3s`, or `1m 04.0s` past a minute.
    pub(crate) fn fmt_export_duration(d: std::time::Duration) -> String {
        let s = d.as_secs_f64();
        if s < 60.0 {
            format!("{s:.1}s")
        } else {
            let m = (s / 60.0).floor() as u64;
            format!("{m}m {:04.1}s", s - m as f64 * 60.0)
        }
    }

    /// Finalize an export status line: on success append the total elapsed time; either way clear
    /// the timer. Cancel/failure messages pass through unchanged (no time — the run didn't finish).
    pub(crate) fn finish_export_status(&mut self, outcome: Result<String, String>) -> String {
        // ⭐⭐Every finished export funnels through here — both the synchronous glitch-corrected
        // path and the background worker — which is why the "open when done" hook lives here and
        // not at the two call sites.
        let dest = self.export.dest.take();
        // ⚠Success is the outcome's, never read from the wording: the wording is translated, and a
        // message in another language does not start with "Saved".
        let ok = outcome.is_ok();
        let msg = outcome.unwrap_or_else(|e| e);
        // ⚠Never during the scripted UI walk, which exports for real — the same exemption the
        // finish tone carries, and for the same reason: a gate must not spray the machine with
        // viewer windows.
        if ok && self.export.open_after && self.harness.uitest.is_none() {
            // ⚠Only a file that is actually there. A worker can report success for a stitched
            // pair whose reported path is the map half; either way, handing a missing path to the
            // shell opens a browser error, so check first and stay silent if it is not readable.
            if let Some(p) = dest.filter(|p| p.is_file()) {
                self.export.pending_open = Some(p);
            }
        }
        match self.export.started.take() {
            Some(t) if ok => format!("{msg}  {}", tr!(export_elapsed, duration = Self::fmt_export_duration(t.elapsed()))),
            _ => msg,
        }
    }

    /// Render an already-assembled export job (references built) on a background worker and write it
    /// (watermark + HUD applied). Shares the export status channel + progress/cancel. Used by the
    /// deep-export path once the reference has been built off the main thread (`export_prep`).
    /// An L-system view's export on a worker thread (`lsystem_view::export`): walked, drawn in tiles,
    /// colored, written — progress and cancel as for any export.
    fn spawn_lsystem_export(
        &mut self,
        device: eframe::wgpu::Device,
        queue: eframe::wgpu::Queue,
        path: std::path::PathBuf,
        hud: Option<crate::scripting::HudOverlay>,
    ) {
        use std::sync::atomic::Ordering::Relaxed;
        let job = self.lsystem_export_job();
        let meta = self.view_metadata();
        let format = self.export_encoding();
        self.export.progress.store(0, Relaxed);
        self.export.cancel.store(false, Relaxed);
        let progress = self.export.progress.clone();
        let cancel = self.export.cancel.clone();
        let wm = self.watermark.then(|| self.watermark_overlay.clone()).flatten();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export.task = Some(rx);
        self.export.status = Some(tr!(export_rendering));
        crate::diag::breadcrumb(format!("GUI L-system export → {}", path.display()));
        self.run_export_work(tx, true, move || {
            match job.render(&device, &queue, &progress, &cancel) {
                Err(_) if cancel.load(Relaxed) => Err(tr!(export_canceled)),
                Err(e) => Err(tr!(export_failed, error = e.to_string())),
                Ok(mut r) => {
                    progress.store(2000, Relaxed);
                    if let Some(ov) = &wm {
                        stamp_watermark(&mut r.pixels, r.width, r.height, ov);
                    }
                    if let Some(ov) = &hud {
                        crate::scripting::blit_location_overlay(&mut r.pixels, r.width, r.height, ov);
                    }
                    let written = format.write(&path, r.width, r.height, &r.pixels, &meta);
                    match written {
                        Ok(()) => {
                            let (size, path) = (format!("{}×{}", r.width, r.height), path.display().to_string());
                            Ok(if r.stopped {
                                tr!(export_saved_incomplete, size = size, segments = crate::lsystem_view::BUDGET, path = path)
                            } else {
                                tr!(export_saved, size = size, path = path)
                            })
                        }
                        Err(e) => Err(tr!(export_failed, error = e.to_string())),
                    }
                }
            }
        });
    }

    pub(crate) fn spawn_export_worker(
        &mut self,
        device: eframe::wgpu::Device,
        queue: eframe::wgpu::Queue,
        job: ExportJob,
        path: std::path::PathBuf,
        hud: Option<crate::scripting::HudOverlay>,
        // ⭐Taken by the caller for the view the pixels are of (review finding 4), not read here:
        // for a deep export this runs when the reference lands, minutes after Export was pressed.
        meta: ExportMeta,
    ) {
        use std::sync::atomic::Ordering::Relaxed;
        let format = self.export_encoding();
        self.export.progress.store(0, Relaxed);
        self.export.cancel.store(false, Relaxed);
        let progress = self.export.progress.clone();
        let cancel = self.export.cancel.clone();
        let wm = self.watermark.then(|| self.watermark_overlay.clone()).flatten();
        // Export ▸ Use all graphics cards: the thread opens the other cards and splits the image.
        let window = self.export.all_gpus.then(|| self.render_state.as_ref().map(|rs| rs.adapter.get_info())).flatten();
        let window_name = self.gpu_name.clone();
        let own_card = self.render_state.as_ref().map(|rs| rs.adapter.get_info());
        let gl = self.window_on_gl();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export.task = Some(rx);
        self.export.status = Some(tr!(export_rendering));
        crate::diag::breadcrumb(format!("GUI export → {}", path.display()));
        self.run_export_work(tx, false, move || {
            // On OpenGL no other card's device joins it (Use all graphics cards): more OpenGL
            // contexts busy beside the window's are what froze it on Eris before its passes were
            // sized from this card's measured cost (`fractadyne_gpu::set_card_step_ms`).
            //
            // ⭐⭐THE EXPORT RENDERS ON A DEVICE OF ITS OWN, on the window's card. On the window's
            // device, beside the frames the window goes on drawing from the UI thread, a few of
            // its tiles came out wrong in about half the exports: a Multibrot 8 side-by-side export
            // at 5.4e23× (2026-11-07, RTX 3080) differed from the same export rendered
            // synchronously in 0 to 40,738 pixels, speckled through one row of tiles early in the
            // render, with the same tiles, passes and request. Never synchronously (6 of 6), never
            // with the window held while the worker rendered (8 of 8), never on a device of its
            // own (8 of 8, half a second slower to start), nor with the live view's iteration
            // passes stopped (still 3 of 8). Two threads submitting to one wgpu device is where
            // wgpu has had synchronization hazards (gfx-rs/wgpu#6344). The fallback, should the
            // card refuse a second device, is the window's own, as before.
            let own = own_card.and_then(|card| {
                crate::gpu_worker::open_headless("same", &card, crate::gpu_choice::backends(), "fractadyne.export")
                    .map_err(|e| {
                        crate::diag::log_line(
                            "render",
                            &format!("export: no device of its own ({e}); rendering on the window's, beside its frames"),
                        )
                    })
                    .ok()
            });
            let (device, queue) = match &own {
                Some(h) => (h.device.clone(), h.queue.clone()),
                None => (device, queue),
            };
            let extra = window.as_ref().filter(|_| !gl).map(crate::gpu_worker::open_other_cards).unwrap_or_default();
            let render = |req: &fractadyne_gpu::ExportRequest| {
                if extra.is_empty() {
                    fractadyne_gpu::render_export(&device, &queue, req, &progress, &cancel)
                } else {
                    render_split((&device, &queue, &window_name), &extra, req, &progress, &cancel)
                }
            };
            let write = |p: &std::path::Path, w: u32, h: u32, mut px: Vec<f32>, meta: &str| {
                if let Some(ov) = &wm {
                    stamp_watermark(&mut px, w, h, ov);
                }
                if let Some(ov) = &hud {
                    crate::scripting::blit_location_overlay(&mut px, w, h, ov);
                }
                format.write(p, w, h, &px, meta)
            };
            let msg = (|| -> Result<String, crate::error::AppError> {
                match job {
                    ExportJob::Single(req) => {
                        let r = render(&req)?;
                        Self::log_export_perf("gui-export", &req, &r);
                        progress.store(2000, Relaxed);
                        let (rw, rh) = (r.width, r.height);
                        write(&path, rw, rh, r.pixels, &meta.main)?;
                        Ok(tr!(export_saved, size = format!("{rw}×{rh}"), path = path.display().to_string()))
                    }
                    ExportJob::SideBySide(a, b) => {
                        // Each panel's timing line, as the single view and the command line write
                        // theirs: without them a slow dual export left nothing in the log to say
                        // which panel the time went to.
                        let ra = render(&a)?;
                        Self::log_export_perf("gui-export-map", &a, &ra);
                        let rb = render(&b)?;
                        Self::log_export_perf("gui-export-julia", &b, &rb);
                        progress.store(2000, Relaxed);
                        let (w, h, px) = stitch_side_by_side(&ra, &rb);
                        write(&path, w, h, px, &meta.main)?;
                        Ok(tr!(export_saved, size = format!("{w}×{h}"), path = path.display().to_string()))
                    }
                    ExportJob::Separate(a, b) => {
                        let (pmap, pjul) = separate_paths(&path);
                        let ra = render(&a)?;
                        Self::log_export_perf("gui-export-map", &a, &ra);
                        write(&pmap, ra.width, ra.height, ra.pixels, &meta.main)?;
                        let rb = render(&b)?;
                        Self::log_export_perf("gui-export-julia", &b, &rb);
                        progress.store(2000, Relaxed);
                        write(&pjul, rb.width, rb.height, rb.pixels, meta.julia_file())?;
                        Ok(tr!(export_saved_two, path = pmap.display().to_string()))
                    }
                }
            })();
            match msg {
                Ok(m) => Ok(m),
                Err(crate::error::AppError::Gpu(fractadyne_gpu::GpuError::Canceled)) => Err(tr!(export_canceled)),
                Err(e) => Err(tr!(export_failed, error = e.to_string())),
            }
        });
    }

    /// The window's device is OpenGL's.
    pub(crate) fn window_on_gl(&self) -> bool {
        self.render_state.as_ref().is_some_and(|rs| rs.adapter.get_info().backend == eframe::wgpu::Backend::Gl)
    }

    /// Run an export's `work` (render and write; its outcome goes to `tx`, as `export.task`
    /// expects) on a thread of its own, or, where `on_window_device` and the window is on OpenGL,
    /// ON THIS ONE, once a notice saying so has been on the screen
    /// ([`Self::export_on_ui_thread_step`]).
    ///
    /// ⛔Why not on a thread with the window's device on OpenGL (2026-11-10): wgpu's OpenGL backend
    /// panics when a thread waits more than a second for its context, which a driver compiling an
    /// export pipeline holds for seconds (`render::speed_probe::recheck`). So an export drawing
    /// with the window's device (the L-system's) renders on the UI thread there, as `--render` and
    /// `--shot --image` always did: the window stops until it is done, and says so first. An export
    /// with a device of its own (the Export dialog's) has its own context and lock, and keeps its
    /// thread.
    fn run_export_work(
        &mut self,
        tx: std::sync::mpsc::Sender<Result<String, String>>,
        on_window_device: bool,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        if on_window_device && self.window_on_gl() {
            self.export.on_ui_thread = Some(OnUiThread { work: Box::new(work), tx, announced: self.perf.frame_idx });
            self.dialogs.export_notice = true;
            crate::diag::log_line("render", "export: on OpenGL it renders on the window's own thread; the window stops until it is done");
        } else {
            std::thread::spawn(move || {
                let _ = tx.send(work());
            });
        }
    }

    /// Each frame: an export waiting for the UI thread ([`Self::run_export_work`]) runs once its
    /// notice has been on the screen for `NOTICE_FRAMES` frames; its time is taken out of the
    /// frame interval it falls in, as a synchronous offscreen render's is.
    pub(crate) fn export_on_ui_thread_step(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.export.on_ui_thread else { return };
        if self.perf.frame_idx < w.announced + crate::render::speed_probe::NOTICE_FRAMES {
            ctx.request_repaint();
            return;
        }
        let OnUiThread { work, tx, .. } = self.export.on_ui_thread.take().expect("checked above");
        let t0 = std::time::Instant::now();
        let _ = tx.send(work());
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.perf.offscreen_ms += ms;
        self.perf.startup_probe_ms += ms;
        self.dialogs.export_notice = false;
        ctx.request_repaint();
    }

    /// The notice an export on the UI thread puts up before the window stops
    /// ([`Self::run_export_work`]). It closes when the export is done: the export's own status
    /// then says how it went. Nothing in it can be pressed while the window is stopped, so it has
    /// no close button.
    pub(crate) fn draw_export_notice(&mut self, ctx: &egui::Context) {
        if !self.dialogs.export_notice {
            return;
        }
        egui::Window::new(tr!(export_gl_title))
            .id(egui::Id::new("fractadyne.export_notice"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(tr!(export_gl_running));
            });
    }
}

/// An export waiting to run on the UI thread (OpenGL: `FractadyneApp::run_export_work`), with the
/// frame its notice went up on.
pub(crate) struct OnUiThread {
    work: Box<dyn FnOnce() -> Result<String, String> + Send>,
    tx: std::sync::mpsc::Sender<Result<String, String>>,
    announced: u64,
}

/// The export policy this audit produced (`FractadyneApp::correction_wanted` has the evidence):
/// glitch correction runs when the user's `setting` asks for it, EXCEPT for the holomorphic
/// families (Mandelbrot, Multibrot 3–5 — `FormulaCaps::export_glitch_correction` false) outside
/// Julia mode, where it repaired nothing and blackened what it gave up on.
pub(crate) fn correction_applies(setting: bool, formula_id: u32, julia: bool) -> bool {
    setting && (julia || fractadyne_core::formula::caps(formula_id).export_glitch_correction)
}

/// What an L-system export's command-line line adds when its walk stopped at the segment budget
/// (English, like all command-line output; the window's notice is `export-saved-incomplete`).
fn lsystem_export_note(stopped: bool) -> &'static str {
    if stopped {
        " (incomplete: past the 4,000,000-segment budget — lower the order)"
    } else {
        ""
    }
}

#[cfg(test)]
#[path = "../tests/unit/export/palette_embed.rs"]
mod palette_embed;
#[cfg(test)]
#[path = "../tests/unit/export/view_text.rs"]
mod view_text;
#[cfg(test)]
#[path = "../tests/unit/export/shipped_files.rs"]
mod shipped_files;

/// The plain export across the window's card and `extra` (`render_export_multi`), with a line
/// saying who rendered what. A request the split cannot take (outside the chunked iterate) renders
/// on the window's card, as the log says.
pub(crate) fn render_split(
    window: (&eframe::wgpu::Device, &eframe::wgpu::Queue, &str),
    extra: &[crate::gpu_worker::Headless],
    req: &fractadyne_gpu::ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<fractadyne_gpu::ExportResult, fractadyne_gpu::GpuError> {
    let (devices, names, adapters) = split_devices(window, extra);
    let limits: Vec<eframe::wgpu::Limits> = devices.iter().map(|(d, _)| d.limits()).collect();
    if !fractadyne_gpu::export_splits(&limits, req) {
        crate::diag::log_line("render", "this render cannot be split by tile (outside the chunked iterate): the window's card renders it");
    }
    let t = std::time::Instant::now();
    let (r, shares) = fractadyne_gpu::render_export_multi(&devices, &adapters, req, progress, cancel)?;
    log_split(&names, &shares, t);
    Ok(r)
}

/// The devices a split render takes: the window's card first, then each `extra` card still alive,
/// with their names and compile tags (`render_export_multi`'s `adapters`).
#[allow(clippy::type_complexity)]
pub(crate) fn split_devices<'a>(
    window: (&'a eframe::wgpu::Device, &'a eframe::wgpu::Queue, &str),
    extra: &'a [crate::gpu_worker::Headless],
) -> (Vec<(&'a eframe::wgpu::Device, &'a eframe::wgpu::Queue)>, Vec<String>, Vec<u64>) {
    let (device, queue, name) = window;
    let mut devices: Vec<(&eframe::wgpu::Device, &eframe::wgpu::Queue)> = vec![(device, queue)];
    let mut names = vec![name.to_string()];
    let mut adapters = vec![0];
    for h in extra.iter().filter(|h| h.alive.load(std::sync::atomic::Ordering::Relaxed)) {
        devices.push((&h.device, &h.queue));
        names.push(h.name.clone());
        adapters.push(h.compile_tag);
    }
    (devices, names, adapters)
}

/// The line a split render logs: who rendered what, and how long the split took.
pub(crate) fn log_split(names: &[String], shares: &[fractadyne_gpu::DeviceShare], t: std::time::Instant) {
    let words: Vec<String> = shares
        .iter()
        .zip(names)
        .map(|(s, n)| {
            format!(
                "{n}: {} tiles, {:.1} Mpx, GPU {:.0} ms{}",
                s.tiles,
                s.pixels as f64 / 1e6,
                s.iterate_ms + s.color_ms,
                s.error.as_ref().map_or(String::new(), |e| format!(" (stopped: {e})"))
            )
        })
        .collect();
    crate::diag::log_line(
        "render",
        &format!("split across {} card(s) in {:.0} ms — {}", shares.len(), t.elapsed().as_secs_f64() * 1000.0, words.join("; ")),
    );
}

/// How an export is written: its format, and the settings a JPG, an AVIF and a GIF take
/// (`FractadyneApp::export_encoding`), copied into the worker that writes it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExportEncoding {
    pub(crate) format: ExportFormat,
    pub(crate) jpeg_quality: u8,
    pub(crate) avif_quality: u8,
    pub(crate) gif_colors: u16,
    pub(crate) gif_dither: bool,
}

impl ExportEncoding {
    /// Write the renderer's display-space RGBA buffer to `p` in this format, with the view's
    /// metadata inside (every format carries it, so the file reopens the view).
    pub(crate) fn write(self, p: &std::path::Path, w: u32, h: u32, px: &[f32], meta: &str) -> Result<(), fractadyne_export::ExportError> {
        match self.format {
            ExportFormat::Png => fractadyne_export::write_png(p, w, h, px, Some(meta)),
            ExportFormat::Exr => fractadyne_export::write_exr(p, w, h, px, Some(meta)),
            ExportFormat::Jpeg => fractadyne_export::write_jpeg(p, w, h, px, Some(meta), self.jpeg_quality),
            ExportFormat::Avif => fractadyne_export::write_avif(p, w, h, px, Some(meta), self.avif_quality),
            ExportFormat::Gif => fractadyne_export::write_gif(p, w, h, px, Some(meta), self.gif_colors, self.gif_dither),
        }
    }
}
