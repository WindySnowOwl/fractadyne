//! The color pass's uniform and the coloring settings it packs: `ColorUniforms`, the palette's anti-aliasing and fade, equalization, edge shading, grid lines, relief light, accumulation and the vignette.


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
