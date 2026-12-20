//! `--render-expmap DIR` (`design/zoom-video.md`, phase E0): a straight dive into the view,
//! rendered as EXPONENTIAL-MAP STRIPS (one octave of radius around the dive's center each), with a
//! manifest. The raw material of a zoom video: E1 writes what zoomasm reads from them, E2 assembles
//! frames in the app.
//!
//! A strip renders as an ordinary raw export ([`fractadyne_gpu::render_iter_tiled`]) of a view
//! sized to the strip's disk, with the shader placing texels on the strip's polar grid
//! ([`fractadyne_gpu::StripMap`]). Sizing the VIEW to the disk is what makes the rest follow: the
//! reference pick, the series radius and the BLA radius all read the view's span, and its half
//! diagonal is the strip's outer radius. Each strip is written atomically, so a strip present in
//! DIR is complete, and a rerun into the same DIR (the manifest must agree) renders only the rest.
//!
//! Supported in E0: Mandelbrot and Multibrot 3-8 (the formulas whose fraction and distance
//! estimate the strip output computes), not Julia, not custom formulas.

use fractadyne_core::{recommended_iterations, ExpMap, Viewport};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// The manifest's file name, in the strips' directory.
pub(crate) const MANIFEST: &str = "expmap.json";

/// The iteration cap over a dive (the user's decision, `design/zoom-video.md` §9.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CapMode {
    /// Each strip what its depth wants, never less than the strip before. The default.
    #[default]
    Rising,
    /// Every strip the deepest strip's cap: no step in the cap anywhere in the video.
    Fixed,
}

/// What the strips are written as (`--expmap-format`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum StripFormat {
    /// Fractadyne's own strips: conformal rows with an overlap, the renderer's raw channels.
    #[default]
    Fractadyne,
    /// Kalles Fraktaler's EXR layout, which zoomasm assembles (`expmap_kf.rs`).
    Zoomasm,
}

impl StripFormat {
    pub(crate) fn name(self) -> &'static str {
        match self {
            StripFormat::Fractadyne => "fractadyne",
            StripFormat::Zoomasm => "zoomasm",
        }
    }
}

/// The `--expmap-*` options as given.
#[derive(Clone, Debug)]
pub(crate) struct ExpmapCli {
    pub(crate) start_log2mag: f64,
    pub(crate) oversample: f64,
    pub(crate) cap: CapMode,
    /// `--expmap-strips A-B`, inclusive.
    pub(crate) strips: Option<(u64, u64)>,
    /// `--iter N` was given: N is the cap (fixed) or the base the caps grow from (rising).
    pub(crate) iter_given: bool,
    pub(crate) format: StripFormat,
    /// `--farm-child`: one run of a render farm's zoom video. Each strip is reported on stdout once
    /// it is on disk (`frame-done index=K …`), one already there included.
    pub(crate) farm_child: bool,
    /// `--expmap-plan`: write the dive's manifest and stop, rendering nothing (what a farm's
    /// controller sends every machine, `design/zoom-video.md` §8.5).
    pub(crate) plan_only: bool,
}

impl Default for ExpmapCli {
    fn default() -> Self {
        ExpmapCli {
            start_log2mag: 0.0,
            oversample: 1.0,
            cap: CapMode::Rising,
            strips: None,
            iter_given: false,
            format: StripFormat::Fractadyne,
            farm_child: false,
            plan_only: false,
        }
    }
}

impl ExpmapCli {
    /// Read the options from the command line; an unreadable one is fatal, never a default.
    pub(crate) fn from_args(args: &[String]) -> Self {
        let val = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        let flag = |name: &str| args.iter().any(|a| a == name);
        let mut o = ExpmapCli { iter_given: flag("--iter"), farm_child: flag("--farm-child"), plan_only: flag("--expmap-plan"), ..Default::default() };
        if let Some(s) = val("--expmap-start") {
            o.start_log2mag = crate::arg_parse("--expmap-start", s, "a log2 magnification");
        }
        if let Some(s) = val("--expmap-oversample") {
            let q: f64 = crate::arg_parse("--expmap-oversample", s, "a number of texels a pixel");
            if !(1.0..=8.0).contains(&q) {
                eprintln!("fractadyne: --expmap-oversample: {q} is outside 1 to 8.");
                crate::exit(2)
            }
            o.oversample = q;
        }
        if let Some(s) = val("--expmap-cap") {
            o.cap = match s.as_str() {
                "rising" => CapMode::Rising,
                "fixed" => CapMode::Fixed,
                _ => {
                    eprintln!("fractadyne: --expmap-cap: \"{s}\" is neither rising nor fixed.");
                    crate::exit(2)
                }
            };
        }
        if let Some(s) = val("--expmap-format") {
            o.format = match s.as_str() {
                "fractadyne" => StripFormat::Fractadyne,
                "zoomasm" => StripFormat::Zoomasm,
                _ => {
                    eprintln!("fractadyne: --expmap-format: \"{s}\" is neither fractadyne nor zoomasm.");
                    crate::exit(2)
                }
            };
        }
        if let Some(s) = val("--expmap-strips") {
            o.strips = Some(match parse_strip_range(s) {
                Some(r) => r,
                None => {
                    eprintln!("fractadyne: --expmap-strips: cannot read \"{s}\" as A-B (strip numbers, A <= B).");
                    crate::exit(2)
                }
            });
        }
        o
    }
}

/// `A-B` (or a single `A`) as an inclusive strip range.
pub(crate) fn parse_strip_range(s: &str) -> Option<(u64, u64)> {
    let (a, b) = match s.split_once('-') {
        Some((a, b)) => (a.trim().parse().ok()?, b.trim().parse().ok()?),
        None => {
            let a = s.trim().parse().ok()?;
            (a, a)
        }
    };
    (a <= b).then_some((a, b))
}

/// The depth a strip's cap is chosen for: the frame whose corner is the strip's INNER edge, the
/// deepest frame that still samples it at a pixel or more (`log2` magnification).
pub(crate) fn strip_depth(map: &ExpMap, k: u64, width_px: f64, height_px: f64) -> f64 {
    map.frame_log2mag(k, width_px, height_px) + 1.0
}

/// Every strip's iteration cap. `base` is `--iter`'s N when it was given, otherwise the session's
/// count. Rising: the app's depth rule (`recommended_iterations`: the base plus ~220 an octave) at
/// each strip's depth, never below the strip before. Fixed: N when `--iter` was given, otherwise
/// the deepest strip's rising cap, for every strip.
pub(crate) fn strip_caps(map: &ExpMap, strips: u64, width_px: f64, height_px: f64, base: u32, mode: CapMode, iter_given: bool) -> Vec<u32> {
    let mut caps = Vec::with_capacity(strips as usize);
    let mut floor = 0u32;
    for k in 0..strips {
        let c = recommended_iterations(base, strip_depth(map, k, width_px, height_px)).max(floor);
        floor = c;
        caps.push(c);
    }
    if mode == CapMode::Fixed {
        let all = if iter_given { base } else { caps.last().copied().unwrap_or(base) };
        caps.iter_mut().for_each(|c| *c = all);
    }
    caps
}

/// What a strip file says of itself (its EXR metadata): which strip of which size, at what cap, in
/// which arithmetic mode and format. A farm's controller reads it back (`check_strip_file`).
pub(crate) fn strip_meta(map: &ExpMap, k: u64, max_iter: u32, mode: u32, format: StripFormat) -> String {
    format!(
        "expmap_strip={k}\nouter_log2={}\nmax_iter={max_iter}\nmode={mode}\nwidth={}\nrows={}\nformat={}\n",
        map.outer_log2(k),
        map.width,
        map.rows,
        format.name(),
    )
}

/// Write strip `k` (rendered as `s`) to `path` in `format`, atomically.
pub(crate) fn write_strip_file(
    path: &Path,
    map: &ExpMap,
    k: u64,
    format: StripFormat,
    power: f64,
    centre: (&fractadyne_core::BigFloat, &fractadyne_core::BigFloat),
    s: &StripRender,
) -> Result<(), String> {
    let (r, req) = (&s.result, &s.req);
    // `max_iter` is the plan's cap, which a farm checks the strip against. A strip past the
    // dive reference's end, where the reference stopped without escaping, ran only to its last
    // sample (`partial_ref_cap`), and says so.
    let mut meta = strip_meta(map, k, s.cap, req.mode, format);
    if req.max_iter < s.cap {
        meta.push_str(&format!("rendered_max_iter={}\n", req.max_iter));
    }
    let written = match format {
        StripFormat::Fractadyne => {
            fractadyne_export::write_exr_channels(path, map.width, map.rows, strip_channels(&r.pixels, &r.aux), Some(&meta))
        }
        StripFormat::Zoomasm => {
            let centre = (fractadyne_core::to_f64(centre.0), fractadyne_core::to_f64(centre.1));
            let s = crate::expmap_kf::KfStrip { map, k, power, centre };
            let attrs = [
                ("Iterations", req.max_iter.min(i32::MAX as u32) as i32),
                ("IterationsBias", crate::expmap_kf::KF_ITERATIONS_BIAS),
            ];
            let ch = crate::expmap_kf::kf_channels(&r.pixels, &r.aux, &s);
            fractadyne_export::write_exr_channels_with(path, map.width, map.rows, ch, Some(&meta), &attrs)
        }
    };
    written.map_err(|e| format!("strip {k}: cannot write {}: {e}", path.display()))
}

/// A strip a render-farm machine returned (`design/zoom-video.md` §8.5), checked before it is
/// kept: its own metadata (`write_strip_file`'s) names strip `k`, the dive's strip size and the
/// plan's `cap` in Fractadyne's format, and the whole file decodes with every channel assembly reads
/// (`N` exactly, the rest as floats), each a full strip. The SHA-256 has already shown the file is
/// what its machine wrote; this shows that machine wrote the strip asked for.
pub(crate) fn check_strip_file(path: &Path, k: u64, map: &ExpMap, cap: u32) -> Result<(), String> {
    use fractadyne_export::ExrChannelData as D;
    let meta = fractadyne_export::read_exr_metadata(path).map_err(|e| format!("not a readable EXR: {e}"))?.ok_or("an EXR without a strip's description")?;
    let field = |key: &str| meta.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::trim);
    let num = |key: &str| field(key).and_then(|v| v.parse::<u64>().ok());
    if num("expmap_strip") != Some(k) {
        return Err(format!("it says it is strip {}, where strip {k} was asked for", field("expmap_strip").unwrap_or("(none)")));
    }
    if (num("width"), num("rows")) != (Some(map.width as u64), Some(map.rows as u64)) {
        return Err(format!("a {}x{} strip, where the dive's are {}x{}", field("width").unwrap_or("?"), field("rows").unwrap_or("?"), map.width, map.rows));
    }
    if num("max_iter") != Some(cap as u64) {
        return Err(format!("rendered at {} iterations, where the plan gives strip {k} {cap}", field("max_iter").unwrap_or("?")));
    }
    if field("format") != Some(StripFormat::Fractadyne.name()) {
        return Err(format!("a {} strip, where the job's are {}", field("format").unwrap_or("?"), StripFormat::Fractadyne.name()));
    }
    let (w, h, channels) = fractadyne_export::read_exr_all_channels(path).map_err(|e| format!("it does not decode: {e}"))?;
    if (w, h) != (map.width, map.rows) {
        return Err(format!("its pixels are {w}x{h}, where the dive's strips are {}x{}", map.width, map.rows));
    }
    let texels = w as usize * h as usize;
    for want in ["N", "NF", "T", "DE", "NX", "NY"] {
        let ok = channels.iter().any(|(name, d)| {
            name == want
                && match d {
                    D::U32(v) => want == "N" && v.len() == texels,
                    D::F32(v) => want != "N" && v.len() == texels,
                }
        });
        if !ok {
            return Err(format!("its {want} channel is missing or not a whole strip of the right type"));
        }
    }
    Ok(())
}

/// A dive into the view as strips: what `plan_dive` works out once for every strip.
pub(crate) struct DivePlan {
    pub(crate) map: ExpMap,
    /// The formula's power (2 for Mandelbrot, 3-8 for Multibrot 3-8).
    pub(crate) power: f64,
    pub(crate) strips: u64,
    pub(crate) caps: Vec<u32>,
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    /// The frames the strips are for, in pixels.
    pub(crate) frame: (f64, f64),
    pub(crate) start_log2mag: f64,
    pub(crate) end_log2mag: f64,
    pub(crate) oversample: f64,
    /// The manifest's `dive` object.
    pub(crate) dive: serde_json::Value,
}

/// One rendered strip: the raw targets, the request, and whether it reused the dive's reference.
pub(crate) struct StripRender {
    pub(crate) result: fractadyne_gpu::ExportResult,
    pub(crate) req: fractadyne_gpu::ExportRequest,
    pub(crate) reused: bool,
    /// The plan's iteration cap for the strip. `req.max_iter` is lower only where the reference
    /// stopped short of it without escaping (`partial_ref_cap`).
    pub(crate) cap: u32,
}

/// Strip `k`'s file name.
pub(crate) fn strip_file(k: u64) -> String {
    format!("strip_{k:06}.exr")
}

/// The view strip `k` renders as: the dive's center, `W × rows` texels, scaled so the rectangle's
/// half diagonal is the strip's outer radius. The renderer's view-derived radii (the reference
/// pick's span, the series and BLA radii) then cover the strip's disk; the texels themselves are
/// placed by the strip map, not by this rectangle's grid.
pub(crate) fn strip_view(map: &ExpMap, k: u64, cx: &fractadyne_core::BigFloat, cy: &fractadyne_core::BigFloat) -> Viewport {
    let (w, rows) = (map.width as f64, map.rows as f64);
    let mut vp = Viewport::new(w, rows);
    // upp = 2R / hypot(W, rows) and upp = (REFERENCE_HEIGHT / rows) · 2^-l2.
    let upp_log2 = map.outer_log2(k) + 1.0 - w.hypot(rows).log2();
    let l2 = (Viewport::REFERENCE_HEIGHT / rows).log2() - upp_log2;
    vp.set_center_log2mag(cx.clone(), cy.clone(), l2);
    vp
}

/// One strip's channels, from the raw main target (`smooth, nx, ny, de_log2`) and the strip aux
/// target (`iter >> 12, iter & 4095, fraction, final angle in turns`).
///
/// `N`: the escape count; `u32::MAX` never escaped (capped); 0 glitched or not computed.
/// `NF`: the smooth count's fraction `1 − nu` (the smooth count is `N + NF`).
/// `T`: the final z's angle, in turns, `[0, 1)`.
/// `DE`: log2 of the distance estimate in texels of this strip (each texel's own size).
/// `NX`, `NY`: the unit slope normal, in the plane's frame (real right, imaginary up).
pub(crate) fn strip_channels(main: &[f32], aux: &[f32]) -> Vec<fractadyne_export::ExrChannel> {
    use fractadyne_export::{ExrChannel, ExrChannelData};
    let n = main.len() / 4;
    let (mut nn, mut nf, mut t, mut de, mut nx, mut ny) =
        (vec![0u32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n]);
    for i in 0..n {
        let s = main[i * 4];
        de[i] = main[i * 4 + 3];
        nx[i] = main[i * 4 + 1];
        ny[i] = main[i * 4 + 2];
        if s >= 0.0 {
            nn[i] = (aux[i * 4] as u32) << 12 | aux[i * 4 + 1] as u32;
            nf[i] = aux[i * 4 + 2];
            t[i] = aux[i * 4 + 3];
        } else if s > -1.5 {
            nn[i] = u32::MAX; // interior: the cap was reached
        } // else glitched (-2): N stays 0
    }
    vec![
        ExrChannel { name: "N", data: ExrChannelData::U32(nn) },
        ExrChannel { name: "NF", data: ExrChannelData::F32(nf) },
        ExrChannel { name: "T", data: ExrChannelData::F32(t) },
        ExrChannel { name: "DE", data: ExrChannelData::F32(de) },
        ExrChannel { name: "NX", data: ExrChannelData::F32(nx) },
        ExrChannel { name: "NY", data: ExrChannelData::F32(ny) },
    ]
}

impl crate::FractadyneApp {
    /// Render strip `k` of `map` around `(cx, cy)` at `cap` iterations: the raw main target and
    /// the strip aux target (`ExportResult::aux`), with the request it was rendered from. The one
    /// way a strip is rendered — `--render-expmap` and the selftest's `expmap` group both call it.
    /// With `dive_ref` ([`Self::dive_reference`]) the strip REUSES the dive's one orbit and only its
    /// series and BLA are worked out for this strip's radius; without, it picks and builds its own.
    /// Leaves `render_cfg.max_iter`/`auto_iter` and `export.width` changed: the caller restores
    /// them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_strip(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        map: &ExpMap,
        k: u64,
        cx: &fractadyne_core::BigFloat,
        cy: &fractadyne_core::BigFloat,
        cap: u32,
        dive_ref: Option<&crate::render::ReuseRef>,
    ) -> Result<StripRender, String> {
        let vp = strip_view(map, k, cx, cy);
        // The cap is explicit per strip: auto-iterations would read the strip view's own depth
        // rule, which is not the dive's.
        self.render_cfg.max_iter = cap;
        self.render_cfg.auto_iter = false;
        self.export.width = map.width;
        let budget = crate::render::IterBudget { max_iter: cap, auto_iter: false };
        let mut reused = false;
        let floatexp_chunks = device.limits().max_color_attachment_bytes_per_sample >= 64;
        let mut req = self.with_strip_arithmetic(&vp, floatexp_chunks, |app| match (dive_ref, app.export_reference_inputs_for(&vp, false, budget)) {
            (Some(dr), Some(inputs)) => {
                let res = crate::render::build_reference_watching("fd-ref-expmap", inputs.with_reuse(dr.clone()), None);
                reused = res.was_reused();
                app.current_export_request_with_ref(&vp, false, Some(res))
            }
            // The direct path (no reference at all), or no dive reference: build as an export does.
            _ => app.current_export_request_for(&vp, false),
        });
        req.width = map.width;
        req.height = map.rows;
        req.ss = 1;
        let (m, e) = map.outer_scale(k);
        // The shader's texel center is at +0.5; the layout says where in the texel to sample.
        req.map = fractadyne_gpu::StripMap::strip(map.row_step(), map.sample_offset() - 0.5, m, e, req.delta_exp);
        let r = fractadyne_gpu::render_iter_tiled(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET, None, None, None)
            .map_err(|e| format!("strip {k}: {e}"))?;
        if r.aux.len() != r.pixels.len() {
            return Err(format!("strip {k}: the renderer returned no strip data (aux {} of {})", r.aux.len(), r.pixels.len()));
        }
        // A strip's count, fraction and angle are written by the chunked path's resolve only (the
        // shader's `strip_aux`); a tile that took the single pass would carry none of them.
        if r.tiles_total == 0 || r.tiles_chunked != r.tiles_total {
            return Err(format!(
                "strip {k}: {} of {} tiles took the chunked path this GPU needs for a strip",
                r.tiles_chunked, r.tiles_total
            ));
        }
        // Where a strip's time goes (GPU time, passes, BLA skips, rebases, capped texels and
        // iterations a loop trip): a deep dive's strips cost minutes each, and this says why.
        Self::log_export_perf(&format!("strip {k}"), &req, &r);
        Ok(StripRender { result: r, req, reused, cap })
    }

    /// The dive's ONE reference: built once for its deepest strip `k`, at that strip's cap and
    /// precision, which every shallower strip's view accepts (its precision is lower and the point
    /// is at its center). `None` when that strip renders on the direct path, which needs none.
    pub(crate) fn dive_reference(
        &mut self,
        map: &ExpMap,
        k: u64,
        cx: &fractadyne_core::BigFloat,
        cy: &fractadyne_core::BigFloat,
        cap: u32,
    ) -> Option<crate::render::ReuseRef> {
        let vp = strip_view(map, k, cx, cy);
        self.render_cfg.max_iter = cap;
        self.render_cfg.auto_iter = false;
        let inputs = self.export_reference_inputs_for(&vp, false, crate::render::IterBudget { max_iter: cap, auto_iter: false })?;
        crate::render::build_reference_watching("fd-ref-expmap", inputs, None).reuse_ref()
    }

    /// Run `f` (which builds a strip's request) with a STRIP'S ARITHMETIC in force: a strip in the
    /// df32 perturbation band (`1e4×` to `PERT_FE_THRESHOLD`) renders as floatexp perturbation, with
    /// BLA as `render_cfg.use_bla` says (`--bla` / `--no-bla`; the dialog's box, on by default); any
    /// other strip as an export at its depth would.
    ///
    /// ⭐Measured 2026-10-28, a user's 1080p dive at 2x (strips of 13842x1529, ~160,000 iterations):
    /// df32 strips ran on the corrector's iteration-sized tiles (`CORRECT_WORK_BUDGET` / cap: ~111 px,
    /// 1,800 tiles a strip, a few percent of the GPU each), 81-209 s a strip at depths 2^34-2^70.
    /// The floatexp path's occupancy-sized, step-bounded tiles (7 a strip, ≤240 ms a dispatch) take
    /// 26-45 s with BLA off — 3-5x — and its full steps are df32 too: 99.998% of texels came out
    /// identical, and against the bignum oracle every judged texel scored as the df32 strip's did.
    /// With BLA a strip is a different picture: 17-27 s at 2^45-2^70 (closer to the oracle than df32
    /// there), but 64 s at 2^34, off by up to 10 iterations on 5% of the texels near a minibrot
    /// where df32 matched the oracle. The user chose BLA on by default, as an option.
    ///
    /// `floatexp_chunks`: the device holds the floatexp chunk state (64 bytes a sample against
    /// df32's 48); without it the strip stays df32, which a strip must chunk in.
    pub(crate) fn with_strip_arithmetic<T>(&mut self, vp: &Viewport, floatexp_chunks: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        let as_floatexp = floatexp_chunks && self.render_mode(self.fractal, false, vp.magnification()) == crate::RenderMode::Df32Pert;
        let saved = self.strip_floatexp;
        self.strip_floatexp |= as_floatexp;
        let r = f(self);
        self.strip_floatexp = saved;
        r
    }

    /// The dive into the view, as `--render-expmap` and `--render-zoom-video` render it: the strips'
    /// map, their count and caps, the center and the manifest's description of the dive. Refuses
    /// what the strip path cannot render (`what` names the flag in the message).
    pub(crate) fn plan_dive(&self, format: StripFormat, what: &str) -> Result<DivePlan, String> {
        use crate::fractal::FractalKind as F;
        if self.julia_mode {
            return Err(format!("{what} does not render Julia sets yet (zoom video)"));
        }
        if !matches!(
            self.fractal,
            F::Mandelbrot | F::Multibrot3 | F::Multibrot4 | F::Multibrot5 | F::Multibrot6 | F::Multibrot7 | F::Multibrot8
        ) {
            return Err(format!("{what} renders Mandelbrot and Multibrot 3-8 only for now, not {} (zoom video)", self.fractal.name()));
        }
        let opts = self.render_cli.expmap_opts.clone();
        let (fw, fh) = (self.viewport.width_px, self.viewport.height_px);
        let end = self.viewport.log2_magnification();
        if end <= opts.start_log2mag {
            return Err(format!(
                "the view (2^{end:.2}) must be deeper than where the dive starts (--expmap-start {})",
                opts.start_log2mag
            ));
        }
        let map = match format {
            StripFormat::Fractadyne => ExpMap::for_frames(fw, fh, opts.oversample, opts.start_log2mag),
            StripFormat::Zoomasm => ExpMap::for_frames(fw, fh, opts.oversample, opts.start_log2mag).with_octave_rows(),
        };
        let power = match self.fractal {
            F::Multibrot3 => 3.0,
            F::Multibrot4 => 4.0,
            F::Multibrot5 => 5.0,
            F::Multibrot6 => 6.0,
            F::Multibrot7 => 7.0,
            F::Multibrot8 => 8.0,
            _ => 2.0,
        };
        let n = map.strips_to(end, fh);
        let caps = strip_caps(&map, n, fw, fh, self.render_cfg.max_iter, opts.cap, opts.iter_given);
        let (cx, cy) = (self.viewport.center_x.clone(), self.viewport.center_y.clone());
        let dive = serde_json::json!({
            "fractal": self.fractal.name(),
            "center_re": fractadyne_core::to_decimal_string(&cx),
            "center_im": fractadyne_core::to_decimal_string(&cy),
            "frame": [fw, fh],
            "format": format.name(),
            "oversample": opts.oversample,
            "start_log2mag": opts.start_log2mag,
            "end_log2mag": end,
            "width": map.width,
            "rows": map.rows,
            "r0_log2": map.r0_log2,
            "strips": n,
            "cap_mode": match opts.cap { CapMode::Rising => "rising", CapMode::Fixed => "fixed" },
            "caps": caps,
        });
        Ok(DivePlan { map, power, strips: n, caps, cx, cy, frame: (fw, fh), start_log2mag: opts.start_log2mag, end_log2mag: end, oversample: opts.oversample, dive })
    }

    /// `--render-expmap DIR`. Returns the summary line, or why it could not render.
    pub(crate) fn render_expmap_to_dir(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        dir: &Path,
    ) -> Result<String, String> {
        let opts = self.render_cli.expmap_opts.clone();
        let plan = self.plan_dive(opts.format, "--render-expmap")?;
        let (map, power, n, caps, cx, cy, dive) = (plan.map, plan.power, plan.strips, plan.caps, plan.cx, plan.cy, plan.dive);
        let (fw, fh) = plan.frame;
        let end = plan.end_log2mag;
        let (from, to) = opts.strips.unwrap_or((0, n - 1));
        if from >= n {
            return Err(format!("--expmap-strips starts at {from}, but this dive has {n} strips (0 to {})", n - 1));
        }
        let to = to.min(n - 1);
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        write_or_check_manifest(dir, &map, opts.format, &dive)?;
        if opts.plan_only {
            return Ok(format!("the plan of a dive in {n} strips of {}x{} → {}", map.width, map.rows, dir.join(MANIFEST).display()));
        }
        crate::diag::log_line(
            "expmap",
            &format!(
                "dive {} → 2^{end:.2} in {n} {} strips of {}x{} (r0 2^{:.3}, {:.2} rows an octave); strips {from}-{to}; caps {} {}..{}",
                opts.start_log2mag, opts.format.name(), map.width, map.rows, map.r0_log2, map.rows_per_octave(),
                match opts.cap { CapMode::Rising => "rising", CapMode::Fixed => "fixed" },
                caps[from as usize], caps[to as usize],
            ),
        );

        let progress = Arc::new(AtomicU32::new(0));
        let _pump = crate::diag::progress_pump("expmap", progress.clone());
        // A farm child tells its client when its reference build advances: the dive's reference,
        // built before the first strip, takes minutes when deep (`farm::reference_work_lines`).
        let _work_lines = opts.farm_child.then(crate::farm::reference_work_lines);
        let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.width);
        let result = (|| -> Result<(u64, u64), String> {
            let (mut rendered, mut kept) = (0u64, 0u64);
            // ⭐ONE reference for the whole dive, built for its deepest strip (that strip's cap and
            // precision serve every shallower one); each strip then works out only its own series
            // and BLA. A strip that cannot take it (the direct path, or a refusal) builds its own.
            // The DIVE's deepest strip, whatever range this run renders: a run of strips A-B built
            // its reference for B, so strips rendered in pieces (a farm's runs) were not quite the
            // strips one run renders. Now they are, bit for bit on one GPU (`design/zoom-video.md`
            // §8.5); a shallow range of a very deep dive pays the deep reference (the orbit cache
            // keeps it for the next run).
            let todo: Vec<u64> = (from..=to).filter(|&k| !dir.join(strip_file(k)).exists()).collect();
            let dive_ref = match todo.last() {
                Some(_) => {
                    let deepest = n - 1;
                    let t = std::time::Instant::now();
                    let r = self.dive_reference(&map, deepest, &cx, &cy, caps[deepest as usize]);
                    crate::diag::log_line(
                        "expmap",
                        &match &r {
                            Some(d) => format!(
                                "one reference for the dive, from strip {deepest}: {} samples at {} bits in {:.0} ms",
                                d.prefix.len(),
                                d.prec,
                                t.elapsed().as_secs_f64() * 1000.0
                            ),
                            None => "no dive reference: the deepest strip renders directly".into(),
                        },
                    );
                    r
                }
                None => None,
            };
            // A farm child says what became of each strip (`farm::parse_child_line`), a failure
            // included, so its client can tell the controller.
            let failed = |k: u64, e: String| {
                if opts.farm_child {
                    println!("frame-failed index={k} reason=\"{}\"", e.replace('"', "'"));
                }
                e
            };
            for k in from..=to {
                let path = dir.join(strip_file(k));
                if path.exists() {
                    // A farm run reports a strip it finds (a run cut short before its client sent
                    // it): skipping it silently would leave the run looking unfinished.
                    if opts.farm_child {
                        println!("{}", crate::scripting::frame_done_line(&path, k, 0, "none"));
                    }
                    kept += 1;
                    continue;
                }
                let t0 = std::time::Instant::now();
                let s = self.render_strip(device, queue, &map, k, &cx, &cy, caps[k as usize], dive_ref.as_ref()).map_err(|e| failed(k, e))?;
                let (r, req) = (&s.result, &s.req);
                write_strip_file(&path, &map, k, opts.format, power, (&cx, &cy), &s).map_err(|e| failed(k, e))?;
                if opts.farm_child {
                    let src = if req.mode == 1 { "none" } else if s.reused { "reused" } else { "fresh" };
                    println!("{}", crate::scripting::frame_done_line(&path, k, t0.elapsed().as_millis() as u64, src));
                }
                let escaped = r.pixels.chunks_exact(4).filter(|p| p[0] >= 0.0).count();
                crate::diag::log_line(
                    "expmap",
                    &format!(
                        "strip {k}/{n}: 2^{:.2}, cap {}, mode {}, {}, {:.1}% escaped, {:.0} ms",
                        map.frame_log2mag(k, fw, fh), req.max_iter, req.mode,
                        if req.mode == 1 { "direct" } else if s.reused { "the dive's reference" } else { "its own reference" },
                        100.0 * escaped as f64 / (r.pixels.len() / 4).max(1) as f64,
                        t0.elapsed().as_secs_f64() * 1000.0,
                    ),
                );
                rendered += 1;
                progress.store((((k - from + 1) * 1000) / (to - from + 1)) as u32, Ordering::Relaxed);
            }
            Ok((rendered, kept))
        })();
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.width) = saved;
        let (rendered, kept) = result?;
        Ok(format!(
            "{rendered} strip(s) rendered{} in {} ({n} in the dive, {}x{} each)",
            if kept > 0 { format!(", {kept} already there") } else { String::new() },
            dir.display(),
            map.width,
            map.rows,
        ))
    }
}

/// Write the manifest, or check that the one already in `dir` describes the same dive in the same
/// layout: a strip from another dive, or laid out another way, must never be taken for one of
/// this dive's.
pub(crate) fn write_or_check_manifest(dir: &Path, map: &ExpMap, format: StripFormat, dive: &serde_json::Value) -> Result<(), String> {
    let path: PathBuf = dir.join(MANIFEST);
    let (convention, channels) = manifest_convention(format);
    if let Ok(text) = std::fs::read_to_string(&path) {
        let old: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("{} is not a manifest this app can read: {e}", path.display()))?;
        if old.get("dive") != Some(dive) || old.get("convention").and_then(|c| c.as_str()) != Some(convention) {
            return Err(format!(
                "{} holds the strips of another dive, or laid out another way (its {} differs); use an empty directory",
                dir.display(),
                MANIFEST
            ));
        }
        return Ok(());
    }
    let manifest = serde_json::json!({
        "format": match format { StripFormat::Fractadyne => "fractadyne-expmap", StripFormat::Zoomasm => "kf-expmap" },
        "version": 1,
        "app": crate::sysinfo::version_string(),
        "convention": convention,
        "rows_per_octave": map.rows_per_octave(),
        "channels": channels,
        "files": "strip_NNNNNN.exr, one per strip, NNNNNN = k",
        "dive": dive,
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// What a manifest says of a format's layout (`convention`, checked when a folder is reused and
/// when one is assembled) and its channels.
pub(crate) fn manifest_convention(format: StripFormat) -> (&'static str, serde_json::Value) {
    match format {
        StripFormat::Fractadyne => (
            "texel (i, j) of strip k is at angle 2*pi*(i + 0.5)/width anticlockwise from the positive real axis and radius 2^(r0_log2 - k) * exp(-2*pi*(j + 0.5)/width) from the center; row 0 is outermost; strip k's last rows overlap strip k+1's first",
            serde_json::json!({
                "N": "escape count (uint32); 4294967295 = never escaped (the cap was reached), 0 = glitched",
                "NF": "fraction of the smooth count, 1 - nu; the smooth count is N + NF",
                "T": "angle of the final z, in turns [0, 1)",
                "DE": "log2 of the distance estimate in texels of this strip",
                "NX": "slope normal, real part (the plane's frame)",
                "NY": "slope normal, imaginary part",
            }),
        ),
        StripFormat::Zoomasm => (
            "Kalles Fraktaler's exponential map with the imaginary axis up (its ImagPointsUp: 1), for zoomasm: texel (i, j) of strip k is sampled at angle 2*pi*i/width CLOCKWISE from the positive real axis and radius 2^(r0_log2 - k - j/rows) from the center; row 0 is outermost; one octave a strip, no overlap; strip 0 is the outermost (zoom-in order: leave zoomasm's Reverse and Flip boxes unticked)",
            serde_json::json!({
                "N": "escape count + IterationsBias (uint32), escaping at |z| > 10^(4/power); 4294967295 = never escaped, 0 = not computed (N0 and N1 instead, low and high words, when a count passes 4294967294)",
                "NF": "1 - log_power(ln|z| / ln 10^(4/power)), in [0, 1); the smooth count is N - IterationsBias + NF",
                "T": "fract(power * arg z / 2pi)",
                "DEX": "distance estimate over KF's pixel (r * 2 / hypot(width, rows)), along the real axis",
                "DEY": "the same along the imaginary axis, pointing up",
            }),
        ),
    }
}

#[cfg(test)]
#[path = "../tests/unit/expmap_render/tests.rs"]
mod tests;
