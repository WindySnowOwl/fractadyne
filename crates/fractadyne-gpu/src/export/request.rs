//! `ExportRequest` (everything one offscreen frame needs) and its methods, and `ExportResult`.

use super::*;

/// Everything needed to render one frame offscreen at an arbitrary resolution.
/// Mirrors the live view's parameters (the app fills it from the current view).
#[derive(Clone)]
pub struct ExportRequest {
    pub width: u32,
    pub height: u32,
    pub ss: u32,
    /// Complex span *mantissa* (`span · 2^-delta_exp`, O(1)) — see [`fractadyne_core::GpuScale`].
    pub span_mantissa: fractadyne_core::SpanMantissa,
    pub center: [f32; 4],
    pub ref_offset: RefOffset,
    pub delta_exp: i32,
    /// Series-approximation skip (0 = none) + order-3 coeffs (complex df32 mantissa × 2^exp).
    pub sa_skip: u32,
    /// 1 = flag Pauldelbrot-glitched pixels with a `-2` sentinel in the iteration texture's `r`
    /// channel (multi-reference correction passes read this back). 0 for normal rendering.
    pub glitch_on: u32,
    /// Spotlight vignette (guided-tour exports); `on == 0` disables it.
    pub vignette: Vignette,
    pub sa_a: [f32; 4],
    pub sa_a_exp: i32,
    pub sa_b: [f32; 4],
    pub sa_b_exp: i32,
    pub sa_c: [f32; 4],
    pub sa_c_exp: i32,
    /// THE RENORMALIZED STEP for this reference and view ([`crate::Renorm`]; default = off).
    pub rn: crate::Renorm,
    /// The u-space BLA ([`fractadyne_core::renorm_bla_gpu`]) for `rn`; empty = plain u-steps.
    pub rn_bla: Arc<Vec<[f32; 4]>>,
    /// Where the texels go: the affine grid (default), or an exponential-map strip
    /// ([`crate::StripMap`]; `--render-expmap`).
    pub map: crate::StripMap,
    pub julia_c: [f32; 4],
    pub orbit: Arc<Vec<[f32; 4]>>,
    pub orbit_len: u32,
    /// A Julia view's critical orbit ([`crate::MandelbrotParams::crit`]); empty = none.
    pub crit: Arc<Vec<[f32; 4]>>,
    /// BLA tree (flattened) appended after the orbit; `bla_on = 1` enables the traversal.
    pub bla: Arc<Vec<[f32; 4]>>,
    pub bla_on: u32,
    /// The masses' momentum's `V` samples ([`crate::MandelbrotParams::masses_v`]), where the tree
    /// would go; empty = none.
    pub masses_v: Arc<Vec<[f32; 4]>>,
    pub max_iter: u32,
    pub mode: u32,
    pub formula: u32,
    /// A custom formula's generated shader module ([`crate::custom::build`]), rendered with
    /// `formula == fractadyne_core::formula::CUSTOM` in direct mode (1). `None` for the built-ins.
    pub custom: Option<Arc<crate::custom::CustomShader>>,
    /// A coloring hook ([`crate::color_hook`], coloring plan B10) the color pass colors through,
    /// and its parameters `p1`..`p4`. `None` for the method's own colors.
    pub color_hook: Option<Arc<crate::color_hook::ColorHook>>,
    pub hook_params: [f32; 4],
    /// The palette's Wrap (`Wrap::gpu_id`) and Steps (0: none), coloring plan C2.
    pub wrap: u32,
    pub steps: f32,
    /// The band texture — see `MandelbrotParams::band_texture`.
    pub band_texture: crate::BandTexturing,
    /// The statistic layer — see `MandelbrotParams::stat_layer`.
    pub stat_layer: crate::StatLayering,
    /// The statistic bump — see `MandelbrotParams::stat_bump`.
    pub stat_bump: crate::StatBump,
    /// The gloss — see `MandelbrotParams::stat_gloss`.
    pub stat_gloss: crate::StatGloss,
    /// The statistics' fit to the picture — see `MandelbrotParams::stat_fit`. A frame from the live
    /// view takes the screen's fit; an offline render measures its own picture first (the app's
    /// `fit_layer_to_frame`).
    pub stat_fit: crate::StatFits,
    /// Where the export's iterate bins the statistics' histograms ([`crate::CTR_STAT_HIST`], in
    /// `ExportResult::counters`); none by default. For a check of the live view's readings
    /// against a frame's own values (the self-test's `stat-layer-fit`).
    pub stat_hist: crate::StatHistRange,
    /// The angle colorings — see `MandelbrotParams::angle`.
    pub angle: crate::AngleColoring,
    /// Edge shading (coloring plan C3).
    pub edge: crate::EdgeShade,
    /// Equipotential lines (coloring plan C10).
    pub grid: crate::GridLines,
    /// The relief light's surface and highlight (coloring plan C5).
    pub relief: crate::ReliefLight,
    pub julia: u32,
    pub cycle: f32,
    pub offset: f32,
    /// Palette-range mapping: 0 = linear (`cycle`/`offset` alone), 1 = log about `norm_lo`.
    pub norm_mode: u32,
    pub norm_lo: f32,
    /// A dissolve from another palette map ([`crate::PaletteFade`]); none for an export.
    pub palette_fade: crate::PaletteFade,
    /// The map's histogram equalization ([`crate::Equalize`], coloring plan C6); none by default.
    pub equalize: Option<crate::Equalize>,
    /// Analytic palette anti-aliasing ([`crate::PaletteAa`]; `palette_box` in the shader). `Off` =
    /// point sample. Set identically to the live path so an export matches the view.
    pub aa_palette: crate::PaletteAa,
    /// The progressive supersampling sample this render is, for a sample a second device renders
    /// ([`crate::MandelbrotParams::aa_sample`]); 0 for an export.
    pub aa_sample: u32,
    /// The baked palette LUT and its fetch mode — see [`crate::RenderParams::lut`].
    /// ⚠Both `ColorU` definitions consume this; an export that kept the old shape would silently
    /// render through a different palette than the live view.
    pub lut: Arc<Vec<[f32; 4]>>,
    pub lut_smooth: bool,
    pub light: u32,
    pub light_angle: f32,
    pub light_height: f32,
    pub de_on: u32,
    pub de_strength: f32,
    pub de_width: f32,
    pub de_phase: f32,
    /// The method the color pass shows (`ColorMethod::gpu_id`).
    pub color_method: u32,
    /// The orbit statistics the iteration accumulates — see `MandelbrotParams::orbit_stats`; the
    /// iteration takes this and what `color_method` reads ([`Self::iter_stats`]).
    pub orbit_stats: fractadyne_core::coloring::StatSet,
    pub stripe_freq: f32,
    /// Stripe average over the tail only — see `MandelbrotParams::stripe_tail`.
    pub stripe_tail: bool,
    pub stripe_tail_len: u32,
    /// The orbit's shape's kind — see `MandelbrotParams::shape_kind`.
    pub shape_kind: fractadyne_core::coloring::ShapeKind,
    pub trap_type: u32,
    /// Where the trap sits, turned and sized — see `MandelbrotParams::trap_place`.
    pub trap_place: fractadyne_core::coloring::TrapPlace,
    /// The inside's own trap — see `MandelbrotParams::trap_in`.
    pub trap_in: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
    /// The view's trap outline (coloring plan F4, part 4), when a trap of the render measures from it.
    pub outline: Option<std::sync::Arc<crate::OutlineGpu>>,
    /// The trap's tail — see `MandelbrotParams::trap_tail`.
    pub trap_tail: u32,
    pub aa_filter: u32,
    pub interior_col: [f32; 4],
    /// What else may color the inside (coloring plan B5); the default, the method's own interior.
    pub interior: crate::InteriorShade,
    /// Per-tile nominal-work cap (`tile²·ss²·max_iter`) overriding the default `TILE_WORK_BUDGET`.
    /// `None` keeps the export default; a smaller value forces smaller tiles so no single GPU
    /// submission runs long enough to trip the OS watchdog. The offline tour path sets this
    /// (a shallow keyframe asking millions of iterations would otherwise issue one multi-second
    /// dispatch and lose the device — the live path bounds this via `fe_budget`, the tour didn't).
    /// With occupancy-sized tiles (`OCC_TILE_SAMPLES`) it bounds each chunk DISPATCH instead.
    pub work_budget: Option<u64>,
    /// The wall each pass is sized for, ms: `None` = the export's own sizing (step-bounded passes
    /// for [`STEP_TARGET_MS`], chunk windows held between `CHUNK_CHEAP_MS` and `CHUNK_HOT_MS`, the
    /// tile work budget where the iterate cannot chunk). The live view's second device sets it short
    /// for its settle samples (`WORKER_PASS_MS`): one pass is one draw the GPU does not interrupt, so
    /// on a card that also draws the window or the desktop a long pass holds up their presents.
    /// Where the passes split never changes a pixel (step caps and chunk windows), so neither does
    /// this.
    pub pass_ms: Option<f64>,
    /// Sub-pixel sample offset in DISPLAY pixels (`[0, 0]` = pixel centers), as the live view's
    /// `MandelbrotParams::jitter` — the progressive-supersampling sample position, so a sample
    /// rendered here on another device lands where the live view would place it. Honored by
    /// [`render_export`] (each tile's `px_offset` = its origin + `jitter · ss`, in texels).
    pub jitter: [f32; 2],
    /// The view's rotation, degrees, positive turning the picture counterclockwise
    /// ([`crate::MandelbrotParams::rotation`]). 0: unturned.
    pub rotation: f64,
    /// The cycle a Julia view's inside settles onto, or the parameter plane's
    /// ([`crate::MandelbrotParams::basin`]).
    pub basin: Option<crate::Basin>,
    /// The early stop for a Julia view's inside ([`crate::MandelbrotParams::cycle_stop`]).
    pub cycle_stop: Option<[f64; 3]>,
    /// The masses ([`crate::MandelbrotParams::masses`]): `None` or none active, the fractal's own
    /// step bit for bit ([`ExportRequest::masses_pipelines`]).
    pub masses: Option<fractadyne_core::masses::Masses>,
    /// Test hook: the largest tile side, output px, the tiled loops may use. `None` in production.
    /// The selftest's tile-loop cases pin the pre-occupancy tile with it, so a 220-px frame still
    /// runs several tiles — a single tile cannot exercise cross-tile state or mix entry points.
    pub tile_px_max: Option<u32>,
    /// How far below its value each escape count is stored ([`crate::CountBase`], coloring plan
    /// D2): `Auto` (the default) lets [`render_export`] and [`render_lanes`] measure the frame
    /// first when its counts can pass [`crate::COUNT_BASE_MIN`]; the raw planes read `Auto` as 0.
    pub count_base: crate::CountBase,
}

impl ExportRequest {
    /// The iterate uniform's rows every pass of this request shares: the view, the reference, the
    /// series and BLA terms, the tail, the renorm, the map, the count base, the rotation, the
    /// basins, the custom parameters, the cycle stop, the histogram. A pass states only its own
    /// rows over it (`IterUniforms { res: .., ..req.iter_uniforms_base() }`), zero elsewhere, as a
    /// zeroed uniform is (hygiene stage 4a, GPU-05: six literals carried these rows by hand).
    pub(crate) fn iter_uniforms_base(&self) -> IterUniforms {
        IterUniforms {
            ref_offset: self.ref_offset.to_array(),
            center: self.center,
            julia_c: self.julia_c,
            max_iter: self.max_iter,
            orbit_len: self.orbit_len,
            mode: self.mode,
            formula: self.formula,
            julia: self.julia,
            delta_exp: self.delta_exp,
            sa_skip: self.sa_skip,
            glitch_on: self.glitch_on,
            sa_a: self.sa_a,
            sa_b: self.sa_b,
            sa_c: self.sa_c,
            sa_a_exp: self.sa_a_exp,
            sa_b_exp: self.sa_b_exp,
            sa_c_exp: self.sa_c_exp,
            bla_on: self.bla_on,
            tail: crate::tail_word(self.walks_period(), self.interior.shading.walks_distance(), self.settled_lanes()),
            rn: self.rn_uniform(),
            map: self.map,
            count_row: crate::count_row(self.count_base_fixed()),
            view_rot: crate::view_rot_row(self.rotation),
            basin_a: crate::basin_rows(self.basin.as_ref()).0,
            basin_k: crate::basin_rows(self.basin.as_ref()).1,
            cparam: crate::custom::uniform_params(self.custom.as_deref()),
            cycle_stop: crate::cycle_stop_row(self.cycle_stop),
            stat_hist: self.stat_hist.row(),
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// The base this request's passes store the counts at: a `Fixed` one, or 0 for `Auto` (which
    /// [`render_export`] and [`render_lanes`] resolve before any pass runs).
    pub fn count_base_fixed(&self) -> u32 {
        match self.count_base {
            crate::CountBase::Fixed(b) if self.count_base_applies() => b,
            _ => 0,
        }
    }

    /// Whether this frame's counts may be stored less a base (coloring plan D2): the Smooth method,
    /// whose colors are the count's value, with a built-in escape-time formula (a custom formula's
    /// module writes its own count, and Newton's is a count of steps to a root), no coloring hook
    /// (its code reads the count as it is), on the affine grid (a zoom-video strip keeps its exact
    /// count in lanes of its own). Anywhere else the count is stored as it always was.
    pub fn count_base_applies(&self) -> bool {
        self.color_method == fractadyne_core::coloring::ColorMethod::Smooth.gpu_id()
            && self.custom.is_none()
            && self.color_hook.is_none()
            && self.formula != fractadyne_core::formula::NEWTON
            && self.map.mode == 0
    }

    /// `(offset, lo, fade offset, fade lo)`: the palette map's and the dissolve's, for the counts as
    /// this request's passes store them ([`Self::count_base_fixed`], [`crate::count_rebased_map`];
    /// an equalized map is one the shader equalizes, `eq_words`). Base 0: the request's own words.
    pub(crate) fn count_map_words(&self) -> (f32, f32, f32, f32) {
        let b = self.count_base_fixed();
        let eq = |e: Option<&crate::Equalize>| e.is_some_and(|e| e.share > 0.0 && e.sweeps > 0.0);
        let (o, lo) = crate::count_rebased_map(self.norm_mode, eq(self.equalize.as_ref()), self.cycle, self.offset, self.norm_lo, self.wrap, b);
        let f = &self.palette_fade;
        let (fo, flo) = crate::count_rebased_map(f.mode, eq(f.equalize.as_ref()), f.cycle, f.offset, f.lo, self.wrap, b);
        (o, lo, fo, flo)
    }

    /// What this frame's iteration accumulates ([`crate::iter_stats`]).
    pub fn iter_stats(&self) -> fractadyne_core::coloring::StatSet {
        crate::iter_stats(self.orbit_stats, self.color_method)
    }

    /// Whether the picture reads the final angle beside its method (coloring plan D1): the angle
    /// colorings, or rays that are drawn (with a distance estimate).
    pub fn draws_angle(&self) -> bool {
        self.angle.draws() || (self.grid.rays && self.grid.draws() && crate::aa_ln_p(self.formula) > 0.0)
    }

    /// Whether this request's color pass needs Binary decomposition and the rays compiled in
    /// ([`crate::angle_lines`], of the words [`color_uniforms_for`] gives its uniforms).
    pub(crate) fn angle_lines(&self) -> bool {
        crate::angle_lines(self.angle.gpu_binary(), self.grid.gpu_on())
    }

    /// Which trap shapes this request's iterate pipeline needs compiled in ([`crate::trap_tier`]).
    pub fn trap_tier(&self) -> fractadyne_core::coloring::TrapTier {
        crate::trap_tier(self.iter_stats(), self.trap_type, self.trap_place, self.trap_in)
    }

    /// Whether this request's iterate pipelines need the period's walk compiled in (`PERIOD_WALK`,
    /// coloring plan D3), as [`crate::MandelbrotParams::period_walk`] says for a live frame: its inside
    /// colored by the period or by the parameter plane's basins, on the fixed module.
    pub fn period_walk(&self) -> bool {
        self.walks_period() && self.custom.is_none()
    }

    /// Whether this request's iterate pipelines need the orbit's shape compiled in (`SHAPE`, coloring
    /// plan F3), as [`crate::MandelbrotParams::shape_pipelines`] says for a live frame.
    pub fn shape_pipelines(&self) -> bool {
        self.iter_stats()
            .has(fractadyne_core::coloring::Stat::Shape)
    }

    /// Whether this request's iterate pipelines need the masses' term compiled in (`MASSES`,
    /// design/masses.md), as [`crate::MandelbrotParams::masses_pipelines`] says for a live frame.
    /// ⛔Such a request iterates its tiles in one pass each: the chunk passes have no term
    /// ([`crate::chunk_constants`]).
    pub fn masses_pipelines(&self) -> bool {
        self.masses.as_ref().is_some_and(fractadyne_core::masses::Masses::active) && self.custom.is_none()
    }

    /// Which of the masses' terms this request's pipelines compile in ([`crate::MassTerm`]).
    pub fn mass_term(&self) -> crate::MassTerm {
        crate::MassTerm::of(self.masses.as_ref(), self.custom.is_some(), self.mode)
    }

    /// What one of this request's steps costs in the card's direct steps for its masses
    /// ([`masses_direct_steps`]): 1 without.
    pub fn masses_weight(&self) -> f64 {
        if self.masses_pipelines() {
            masses_direct_steps(self.mode, self.masses.as_ref())
        } else {
            1.0
        }
    }

    /// Whether an interior pixel's period is found ([`crate::MandelbrotParams::walks_period`]).
    pub fn walks_period(&self) -> bool {
        self.interior.shading.walks() || self.basin.is_some_and(|b| b.plane)
    }

    /// Whether its custom formula's settled orbits write their lanes ([`crate::settled_lanes`]).
    pub fn settled_lanes(&self) -> bool {
        crate::settled_lanes(self.custom.as_deref(), self.interior.shading)
    }

    /// Whether the trap's tail reaches the shader: set, and the trap accumulated, the rule of
    /// [`crate::trap_tail_row`]. ⛔Never the setting alone: a tail left on from an Orbit trap drawing
    /// stays in the request whatever the method, and a period frame that chose its passes by it took
    /// the plain windows, which keep no repeat check, and drew its inside black (main 8485,
    /// 2026-12-12).
    pub fn trap_tail_on(&self) -> bool {
        self.trap_tail != 0 && self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)
    }

    /// ⭐A trap frame whose tiles iterate in windows (2026-12-03, local plan trap-windows-2026-12-03):
    /// the trap is the only statistic accumulated as the orbit runs, so a chunk pass carries its
    /// running values in the fourth state target (`CHUNK_AUX` in the shader). Such a frame was one
    /// dispatch a tile over every iteration, and one pixel's chain bounded the pass whatever the tile's
    /// area: an outline's worst step cost ~14 us of it on an RTX 3080, ~1.4 s a trap at 100,000
    /// iterations, and a headless render lost the device. Not with the trap's tail (the single pass
    /// works its end out in closed form where it finds an orbit's repeat, which a pass split elsewhere
    /// finds later), a custom formula (its module replaces the chunk bodies), or the inside's own trap
    /// and the basins together (one slot for both; the app never has both).
    pub fn trap_chunks(&self) -> bool {
        self.iter_stats().accumulates_trap_alone()
            && !self.trap_tail_on()
            && self.custom.is_none()
            && !(self.trap_in.is_some() && self.basin.is_some())
    }

    /// A frame whose inside is colored by the period (coloring plan D3) iterates in windows through
    /// the same four-target passes as a trap frame: their fourth target keeps the repeat check
    /// between passes (`chunk_exp_kept` in the shader), which three targets have no room for, and a
    /// cycle longer than one pass is found as the single pass finds it. Direct and df32 only (mode 2
    /// has no repeat check and no period), not a custom formula's, and not with the trap's tail
    /// ([`Self::trap_tail_on`]).
    pub fn period_chunks(&self) -> bool {
        self.walks_period()
            && self.mode != 2
            && self.custom.is_none()
            && !self.trap_tail_on()
            && (!self.iter_stats().accumulates() || self.iter_stats().accumulates_trap_alone())
    }

    /// Whether this request's windows run through the four-target passes: a trap frame's
    /// ([`Self::trap_chunks`]) or a period frame's ([`Self::period_chunks`]).
    pub fn aux_chunks(&self) -> bool {
        self.trap_chunks() || self.period_chunks()
    }

    /// The traps one step measures, each as its scan's worst count of segments: an outline's longest
    /// cell list, 0 for any other shape (an outline without one measures as the point).
    fn trap_scans(&self) -> impl Iterator<Item = u32> + '_ {
        use fractadyne_core::coloring::TrapType;
        let longest = self.outline.as_deref().map_or(0, |o| o.longest);
        let scan = move |gpu_id: u32| if gpu_id == TrapType::Outline.gpu_id() { longest } else { 0 };
        let outside = self.iter_stats().has(fractadyne_core::coloring::Stat::Trap).then(|| scan(self.trap_type));
        let inside = self.trap_in.map(|(t, _)| scan(t.gpu_id()));
        outside.into_iter().chain(inside)
    }

    /// The most one iteration of a trap frame's chunk pass may cost along ONE pixel's chain, ms: what
    /// opens its first window (`ChunkPricer::with_serial`). The plain floor (`CHUNK_SERIAL_FLOOR_IPMS`)
    /// and each trap's worst: `TRAP_SEG_SERIAL_MS` a segment of an outline's longest list, else
    /// `TRAP_SHAPE_SERIAL_MS`.
    pub(crate) fn trap_serial_ms(&self) -> f64 {
        1.0 / CHUNK_SERIAL_FLOOR_IPMS
            + self
                .trap_scans()
                .map(|n| if n > 0 { f64::from(n) * TRAP_SEG_SERIAL_MS } else { TRAP_SHAPE_SERIAL_MS })
                .sum::<f64>()
    }

    /// The most one iteration with this request's masses may cost along ONE pixel's chain, ms
    /// ([`masses_serial_ms`]); 0 without.
    pub(crate) fn masses_serial_ms(&self) -> f64 {
        if self.masses_pipelines() {
            masses_serial_ms(self.mode, self.masses.as_ref())
        } else {
            0.0
        }
    }

    /// What a chunk pass's first window opens from (`ChunkPricer::with_serial`): a trap frame's
    /// traps ([`Self::trap_serial_ms`]) and the masses, whichever costs more along one chain.
    pub(crate) fn chunk_serial_ms(&self, trap: bool) -> f64 {
        let traps = if trap { self.trap_serial_ms() } else { 0.0 };
        traps.max(self.masses_serial_ms())
    }

    /// ⛔The guard for a request with masses that runs WHOLE (`chunked` false: one pass per tile over
    /// every iteration): `Err` when one pixel's chain could pass [`CHUNK_HOT_MS`] at
    /// [`masses_serial_ms`], whatever the tile. Without masses, or chunked, nothing to guard.
    pub(crate) fn masses_whole_guard(&self, chunked: bool) -> Result<(), GpuError> {
        match self.masses_whole_most(chunked) {
            Some(most) => Err(GpuError::MassesTooLong { iters: self.max_iter, most }),
            None => Ok(()),
        }
    }

    /// The most iterations a request with masses that runs WHOLE may open with, where it asks for more:
    /// [`Self::masses_whole_guard`]'s bound. An export's tiles open there and climb by what they measure
    /// ([`climb_ask`]).
    pub(crate) fn masses_whole_most(&self, chunked: bool) -> Option<u32> {
        let serial = self.masses_serial_ms();
        if chunked || serial <= 0.0 {
            return None;
        }
        let most = ((CHUNK_HOT_MS / serial) as u32).max(1);
        (self.max_iter > most).then_some(most)
    }

    /// The card's measured cost of one pixel-step in this request's mode (`card_step_ms`), with the
    /// most a trap frame's traps add to it: `TRAP_SEG_STEPS` of the card's direct steps a segment of an
    /// outline's longest list, else `TRAP_SHAPE_STEPS`. Plain where the frame does not chunk its trap.
    pub(crate) fn card_step_ms_priced(&self, trap: bool) -> Option<f64> {
        // With masses, the card's direct step times what one of theirs costs in it (`masses_weight`),
        // and every trap's extra: the mode's own measured step may be a BLA frame's, far below the
        // full steps a frame with masses runs (design/masses.md §13).
        if self.masses_pipelines() {
            let direct = card_step_ms(1)?;
            let traps: f64 = self
                .trap_scans()
                .map(|n| {
                    if n > 0 {
                        f64::from(n) * TRAP_SEG_STEPS
                    } else {
                        TRAP_SHAPE_STEPS
                    }
                })
                .sum();
            return Some(direct * (self.masses_weight() + traps));
        }
        let c = card_step_ms(self.mode)?;
        if !trap {
            return Some(c);
        }
        let direct = card_step_ms(1).unwrap_or(c);
        let steps: f64 = self.trap_scans().map(|n| if n > 0 { f64::from(n) * TRAP_SEG_STEPS } else { TRAP_SHAPE_STEPS }).sum();
        Some(c + steps * direct)
    }

    /// What goes right after the orbit: the masses' momentum's `V` samples, or else the BLA tree
    /// ([`crate::MandelbrotParams`]'s `after_orbit`: a frame with momentum takes no tree).
    fn after_orbit(&self) -> &[[f32; 4]] {
        if self.masses_v.is_empty() {
            self.bla.as_slice()
        } else {
            self.masses_v.as_slice()
        }
    }

    /// Where the trap outline starts in the reference buffer ([`Self::upload_reference`]): last.
    fn outline_base(&self) -> usize {
        let rn_bla = if self.rn_bla_k() > 0 { self.rn_bla.len() } else { 0 };
        self.orbit.len() + self.after_orbit().len() + rn_bla + self.crit_span()[1] as usize
    }

    /// The outline's uniform row ([`crate::outline_row`]).
    pub(crate) fn outline_row(&self) -> [u32; 4] {
        crate::outline_row(self.outline_base(), self.outline.as_deref(), true)
    }

    /// The modes of this request's round drums with two modes ([`crate::drum_table_modes`]).
    fn drum_table_modes(&self) -> [Option<([u32; 2], [u32; 2])>; 2] {
        crate::drum_table_modes(
            self.trap_type,
            self.trap_place,
            self.trap_in,
            self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
        )
    }

    /// Where their radial tables start in the reference buffer: after the outline, last.
    pub(crate) fn drum_tables_base(&self) -> usize {
        self.outline_base() + self.outline.as_deref().map_or(0, |o| o.data.len())
    }

    /// The reference storage buffer: the orbit, its BLA tree from index `orbit.len()`, then the
    /// u-space tree ([`Self::rn_uniform`] points the shader at it), then a Julia view's critical
    /// orbit ([`Self::crit_span`]; neither tree exists for one).
    pub(crate) fn upload_reference(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<wgpu::Buffer, GpuError> {
        let rn_bla: &[[f32; 4]] = if self.rn_bla_k() > 0 { self.rn_bla.as_slice() } else { &[] };
        let crit = self.crit_span();
        let outline = self.outline.as_deref().map_or(&[][..], |o| o.data.as_slice());
        // The two-mode round drums' radial tables after the outline (coloring plan §12, step 8).
        let tables = crate::drum_tables(self.drum_table_modes());
        let after = self.after_orbit();
        // ⛔A record cut short reads as zeros past its end: every pixel there loses its meetings.
        if self.mode != 1
            && self.mass_term().optics()
            && !crate::optics_record_whole(after, self.orbit.len(), self.masses.as_ref())
        {
            return Err(GpuError::OpticsRecordShort);
        }
        let tail = after.len() + rn_bla.len() + crit[1] as usize + outline.len() + tables.len();
        check_orbit_binding(device, self.orbit.len(), tail)?;
        let orbit_buf = make_orbit_buffer(device, (self.orbit.len() + tail).max(1) as u32);
        if !self.orbit.is_empty() {
            queue.write_buffer(&orbit_buf, 0, bytemuck::cast_slice(self.orbit.as_slice()));
        }
        if !after.is_empty() {
            let off = (self.orbit.len() * 16) as u64;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(after));
        }
        if !rn_bla.is_empty() {
            let off = ((self.orbit.len() + after.len()) * 16) as u64;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(rn_bla));
        }
        if crit[1] > 0 {
            let off = crit[0] as u64 * 16;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(&self.crit[..crit[1] as usize]));
        }
        if !outline.is_empty() {
            queue.write_buffer(&orbit_buf, self.outline_base() as u64 * 16, bytemuck::cast_slice(outline));
        }
        if !tables.is_empty() {
            queue.write_buffer(
                &orbit_buf,
                self.drum_tables_base() as u64 * 16,
                bytemuck::cast_slice(tables.as_slice()),
            );
        }
        Ok(orbit_buf)
    }

    /// Where the critical orbit goes in this request's reference buffer ([`crate::crit_span`]). No
    /// device limit here: `upload_reference` checks the whole buffer against the binding
    /// (`check_orbit_binding`), and the uniform's words must not depend on the device.
    fn crit_span(&self) -> [u32; 2] {
        let rn_bla = if self.rn_bla_k() > 0 {
            self.rn_bla.len()
        } else {
            0
        };
        crate::crit_span(
            self.julia,
            self.orbit.len(),
            self.after_orbit().len() + rn_bla,
            self.crit.len(),
            u64::MAX,
        )
    }

    /// The uniform's fold row: mode 0's fold of this request's reference, `[fold_end, period]`
    /// (`ref_fold` in the crate root; zeros in any other mode, or when the reference does not
    /// repeat), then the critical orbit's `[crit_at, crit_len]` in any mode ([`Self::crit_span`]).
    pub fn ref_fold(&self) -> [u32; 4] {
        let fold = if self.mode != 0 { [0; 4] } else { crate::ref_fold(&self.orbit, self.orbit_len, self.max_iter) };
        let crit = self.crit_span();
        [fold[0], fold[1], crit[0], crit[1]]
    }

    /// `K` of the u-space tree, or 0 when there is none for this orbit (see [`crate::rn_bla_k`]).
    pub(crate) fn rn_bla_k(&self) -> u32 {
        crate::rn_bla_k(self.rn.len, self.orbit_len, self.rn_bla.len())
    }

    /// The renormalized step's uniform, pointing at the u-space tree [`Self::upload_reference`]
    /// placed after the BLA tree (relative to `orbit_len`, where the shader's BLA base is).
    pub(crate) fn rn_uniform(&self) -> crate::Renorm {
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

    /// Whether the resumable chunk pass may iterate this frame: the formula family's capability,
    /// and for a custom formula its own shader's — one with Fractint's sections (an init section,
    /// variables kept from step to step) has state the chunk pass neither starts nor carries.
    pub fn resumable(&self) -> bool {
        // With masses too (design/masses.md step 4): an export's chunk passes compile their term in
        // (`chunk_constants`), carry no derivative, and the resolve writes no distance for them. A
        // frame with masses is latency bound, so only its iteration windows bound a dispatch.
        fractadyne_core::formula::caps(self.formula).resumable_passes
            && self.custom.as_ref().is_none_or(|s| s.resumable)
    }
}

/// The actual `(width, height)` an export produced after clamping to the GPU's
/// max texture dimension, plus the effective supersampling used.
pub struct ExportResult {
    pub width: u32,
    pub height: u32,
    pub ss: u32,
    /// Linear RGBA, row-major, `width*height*4` floats.
    pub pixels: Vec<f32>,
    /// The count base the frame was stored at ([`crate::CountBase`], coloring plan D2): a raw
    /// plane's or a G-buffer's count lane holds each count less this; 0 = the counts themselves.
    pub count_base: u32,
    /// Pure-GPU iterate-pass time summed across tiles (ms; 0.0 when TIMESTAMP_QUERY is
    /// unavailable). Unconditional since D3.1 — the export throughput metric.
    pub iterate_ms: f64,
    /// Pure-GPU color-pass time summed across tiles (ms; 0.0 when unavailable).
    pub color_ms: f64,
    /// Shader event counters for the whole render (D3.3): indices `CTR_*` in the crate
    /// root — rebases, extended-sample decodes, glitch flags, BLA skips, max-iter
    /// exhaustions. All zero when the readback failed. **u64**: the GPU-side slots are u32
    /// atomics, but a deep multi-tile export accumulates billions of events — `render_export`
    /// zeroes + reads them PER TILE and sums into these u64s so the whole-render total does
    /// not wrap (a single tile stays well under u32 by the tile work budget).
    pub counters: [u64; crate::COUNTER_SLOTS],
    /// Longest single GPU submission this render made, wall-clock ms (chunked paths measure per
    /// iteration window; unchunked tiled paths report the whole tile incl. readback as an upper
    /// bound; 0.0 = not measured on this path). The TDR-forensics figure: a render that stayed
    /// bounded shows a few hundred ms here no matter how long it ran in total.
    pub max_dispatch_ms: f64,
    /// Largest work bound any one iterate dispatch of the tiled loops was given: `samples ×
    /// iteration window` (nominal) for window passes and unchunked tiles, `samples × step_cap`
    /// (pixel-steps) for the step-bounded mode-2 passes. 0 = not a tiled path. The selftest checks
    /// the step-bounded case against `STEP_MAX_PX_STEPS`, the ceiling that bounds those passes.
    pub max_dispatch_work: u64,
    /// Chunk passes the tiled loops issued, summed over tiles (0 = nothing chunked). Above
    /// `tiles_chunked` it proves some tile needed more than one pass, i.e. that a step-bounded or
    /// windowed pass really stopped and resumed.
    pub chunk_passes: u32,
    /// Tiles this render issued, and how many of them took the CHUNKED entry point.
    ///
    /// ⭐**The invariant is `tiles_chunked == 0 || tiles_chunked == tiles_total`.** `fs_iterate`
    /// and `fs_iterate_chunk` are separately compiled entry points, and this backend does not fold
    /// them into identical arithmetic (measured: 279 differing pixels at corpus 06, and 378 with
    /// the chunk path forced into a single window — see the note on `chunker` in
    /// `render_export_impl`). A frame that MIXES the two is therefore a frame whose pixels depend
    /// on the tile budget and on where its expensive region happened to sit. `render_export`
    /// decides once, up front, from `chunk_scope` alone; these counters are how the selftest
    /// asserts it. `0/0` on the paths that do not tile.
    ///
    /// ⚠`render_iter_tiled` still builds its chunker LAZILY and so can still report a MIXED
    /// render here — deliberately, pending a cheaper way to hoist the setup out of the
    /// corrector's ~64 calls per render. The counters are what makes that visible.
    pub tiles_total: u32,
    pub tiles_chunked: u32,
    /// Times a step-bounded tile PACKED its running pixels into a dense grid (`Packer`), summed over
    /// tiles; a tile that packs twice has written its first grid back and packed again. The proof
    /// the selftest's packed-against-unpacked gate asserts. 0 = none.
    pub packs: u32,
    /// The AUX target, `width*height*4` floats like `pixels`: read back only by
    /// [`render_iter_tiled`] for an exponential-map strip (`req.map`), where it holds the exact
    /// count, its fraction and the final z's angle (`StripMap`); by [`render_lanes`], the statistics
    /// the frame asks for; and by [`render_iter_tiled_aux`], the final angle alone. Empty otherwise.
    pub aux: Vec<f32>,
}
