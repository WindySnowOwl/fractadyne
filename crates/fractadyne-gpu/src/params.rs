//! The live view's parameter types: the reference offset, the accumulation sample, the interior shading words, and `MandelbrotParams` with its methods and its `Default`.

use super::*;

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
pub(crate) struct ExtSlot {
    pub(crate) upload: wgpu::Texture,
    pub(crate) frame: wgpu::TextureView,
    pub(crate) write_bg: wgpu::BindGroup,
    pub(crate) bg: [wgpu::BindGroup; 2],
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
    /// Whether the iteration texture holds a whole picture once this frame's pass has run: no
    /// settle tile and no pass of a walk is still to come. What the thumbnails may be drawn from
    /// ([`crate::atlas::view_picture`]). Read only on a frame that runs a pass; the app decides it,
    /// because only the app knows where its grid and its walk end. A split pass that is not its
    /// frame's last is accounted for here ([`Self::split`]).
    pub picture_whole: bool,
    /// Measure the step between neighboring pixels ([`CTR_GRAD_HIST`]) on the picture a whole-frame
    /// single pass leaves (`pixel_step`), or the last tile of a counted grid ([`Self::grid_tally`]): asked
    /// for by a still view, which has no later pass to do it. A chunked walk's resolve measures its own;
    /// any other tile, a split pass, Life and an L-system measure none.
    pub measure_step: bool,
    /// This tile's place in its settle grid, whose pieces then count into one reading of the picture
    /// they draw together (`grid_tally`), taken after the last. `None` for any other frame, and for a
    /// grid nobody asks a reading of: its counts are cleared with the next pass, as they were.
    pub grid_tally: Option<GridTally>,
    /// Sink for the grid the norm/gradient readings were counted over ([`GridTally::grid`]; 0: any
    /// other frame), stored before them like `norm_sig_out`. `None` disables it.
    pub grid_read_out: Option<Arc<std::sync::atomic::AtomicU64>>,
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
    /// Every mode (the shader applies them in the perturbation modes too). Part of the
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
    pub(crate) fn count_map_words(&self, base: u32) -> (f32, f32, f32, f32) {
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

    pub(crate) fn iter_key(&self, size: [u32; 2], life: u64, lsystem: u64) -> IterKey {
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
    pub(crate) fn rn_bla_k(&self) -> u32 {
        rn_bla_k(self.rn.len, self.orbit_len, self.rn_bla.len())
    }

    /// What goes right after the orbit in the reference buffer: the masses' momentum's `V` samples
    /// when there are any (design/masses.md §17: a frame with momentum takes no tree), else the BLA
    /// tree (empty without one). The shader reads either at `orbit_len`.
    pub(crate) fn after_orbit(&self) -> &[[f32; 4]] {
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
    pub(crate) fn outline_base(&self) -> usize {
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
    pub(crate) fn drum_table_modes(&self) -> [Option<([u32; 2], [u32; 2])>; 2] {
        drum_table_modes(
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

    pub(crate) fn crit_span(&self, limit_slots: u64) -> [u32; 2] {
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

    /// Which parts of this frame's reference upload a buffer of `limit_slots` holds ([`ref_fits`]).
    pub(crate) fn ref_fits(&self, limit_slots: u64) -> RefFits {
        ref_fits(
            self.orbit.len(),
            self.after_orbit().len(),
            if self.rn_bla_k() > 0 { self.rn_bla.len() } else { 0 },
            (self.outline_base(), self.outline.as_deref().map_or(0, |o| o.data.len())),
            limit_slots,
        )
    }

    /// The renormalized step's uniform, pointing at the u-space tree uploaded after the BLA tree
    /// (as `ExportRequest::rn_uniform` does), or at none when the buffer had no room for it
    /// (`tree_fits`).
    pub(crate) fn rn_uniform(&self, tree_fits: bool) -> Renorm {
        let mut rn = self.rn;
        let k = if tree_fits { self.rn_bla_k() } else { 0 };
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
    pub(crate) fn armed_provenance(&self) -> Provenance {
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
            picture_whole: true,
            measure_step: false,
            grid_tally: None,
            grid_read_out: None,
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
    pub(crate) fn angle_lines(&self) -> bool {
        angle_lines(self.angle.gpu_binary(), self.grid.gpu_on())
    }
}
