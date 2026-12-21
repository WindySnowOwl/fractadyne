//! How the palette continues and layers: `Wrap`, `BandTexture`, `BlendMode`, `StatFit`, the gloss weight, the layer gray and `wrap_coord`.

use super::*;

/// How the palette continues past its end (coloring plan C2). Repeat starts it again; Mirror runs
/// it back the other way, so a palette whose two ends differ has no seam; Clamp holds the last
/// color (and the first below 0), so every color is used once across the map's range.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Wrap {
    #[default]
    Repeat,
    Mirror,
    Clamp,
}

impl Wrap {
    pub const ALL: [Wrap; 3] = [Wrap::Repeat, Wrap::Mirror, Wrap::Clamp];
    pub const fn key(self) -> &'static str {
        match self {
            Wrap::Repeat => "repeat",
            Wrap::Mirror => "mirror",
            Wrap::Clamp => "clamp",
        }
    }
    pub fn parse_key(s: &str) -> Option<Wrap> {
        Wrap::ALL.into_iter().find(|w| w.key() == s)
    }
    /// Its GPU number (`ColorU.wrap`).
    pub const fn gpu_id(self) -> u32 {
        match self {
            Wrap::Repeat => 0,
            Wrap::Mirror => 1,
            Wrap::Clamp => 2,
        }
    }
    pub fn from_gpu_id(id: u32) -> Option<Wrap> {
        Wrap::ALL.into_iter().find(|w| w.gpu_id() == id)
    }
}

/// What textures the Smooth method's bands (coloring plan E1, "statistic-warped bands"): a
/// statistic of each orbit shifts its palette position by `amount · (statistic − center)` palette
/// cycles, so the bands keep their colors and order while every band edge feathers along the field
/// lines: into fur or flame with the stripes, into fewer, longer strands with the triangle
/// inequality (the study, 2026-11-14: at the seahorse valley, amount 2, no new aliasing: 23.0% and
/// 22.7% of pixels with a palette footprint over half a cycle, against 22.8% for Smooth). The
/// statistic is accumulated as its own method accumulates it, the stripe at its density.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum BandTexture {
    #[default]
    None,
    Stripe,
    Triangle,
}

/// The band texture's strength in palette cycles per unit of the statistic: the panel's and a view's
/// range, and the study's 2.
pub const BAND_TEXTURE_AMOUNT_MAX: f32 = 8.0;
pub const BAND_TEXTURE_AMOUNT_DEFAULT: f32 = 2.0;

impl BandTexture {
    pub const ALL: [BandTexture; 3] = [BandTexture::None, BandTexture::Stripe, BandTexture::Triangle];
    pub const fn key(self) -> &'static str {
        match self {
            BandTexture::None => "none",
            BandTexture::Stripe => "stripe",
            BandTexture::Triangle => "triangle",
        }
    }
    pub fn parse_key(s: &str) -> Option<BandTexture> {
        BandTexture::ALL.into_iter().find(|t| t.key() == s)
    }
    /// What the iteration must accumulate for it (none for `None`).
    pub fn stat(self) -> Option<Stat> {
        match self {
            BandTexture::None => None,
            BandTexture::Stripe => Some(Stat::Stripe),
            BandTexture::Triangle => Some(Stat::Triangle),
        }
    }
    /// Its GPU number (`ColorU.band_tex`): 0 none, 1 the stripe average (`aux.r`), 2 the triangle
    /// inequality's (`aux.g`).
    pub const fn gpu_id(self) -> u32 {
        match self {
            BandTexture::None => 0,
            BandTexture::Stripe => 1,
            BandTexture::Triangle => 2,
        }
    }
    /// The statistic's value that leaves a band where it was: the stripe term's mean, 0.5 by its
    /// symmetry, and the triangle inequality's median at the seahorse valley, 0.34 (the study). Fixed,
    /// since a constant only moves every band alike, as the palette's offset does; held so that a
    /// change of strength does not.
    pub const fn center(self) -> f32 {
        match self {
            BandTexture::None => 0.0,
            BandTexture::Stripe => 0.5,
            BandTexture::Triangle => 0.34,
        }
    }
}

/// How the statistic layer merges over the Smooth method's colors (coloring plan E3, "two-layer
/// blend"): the merge modes of Ultra Fractal's layers and the W3C compositing spec, on the
/// display-encoded colors as those blend, the backdrop B the palette's color and the source S the
/// layer's gray. Hard light (Very Plotter's stripe over smooth) is the default.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum BlendMode {
    /// B·S: always darker, the gray's middle halves the color.
    Multiply,
    /// B + S − B·S: always lighter.
    Screen,
    /// Hard light with the roles swapped: the backdrop decides between multiply and screen.
    Overlay,
    /// Multiply by 2S where S ≤ ½, else screen by 2S − 1: the gray's middle leaves the color as it
    /// is, its darks and lights shade and light it.
    #[default]
    HardLight,
    /// A milder hard light (the W3C formula).
    SoftLight,
}

impl BlendMode {
    pub const ALL: [BlendMode; 5] =
        [BlendMode::HardLight, BlendMode::SoftLight, BlendMode::Overlay, BlendMode::Multiply, BlendMode::Screen];
    pub const fn key(self) -> &'static str {
        match self {
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::HardLight => "hard-light",
            BlendMode::SoftLight => "soft-light",
        }
    }
    pub fn parse_key(s: &str) -> Option<BlendMode> {
        BlendMode::ALL.into_iter().find(|m| m.key() == s)
    }
    /// Its GPU number (`ColorU.layer_blend`), for one build only.
    pub const fn gpu_id(self) -> u32 {
        match self {
            BlendMode::Multiply => 0,
            BlendMode::Screen => 1,
            BlendMode::Overlay => 2,
            BlendMode::HardLight => 3,
            BlendMode::SoftLight => 4,
        }
    }
    /// One channel merged, `b` the backdrop and `s` the source, both 0..1: the shader's `blended`.
    pub fn apply(self, b: f32, s: f32) -> f32 {
        let multiply = |b: f32, s: f32| b * s;
        let screen = |b: f32, s: f32| b + s - b * s;
        let hard = |b: f32, s: f32| if s <= 0.5 { multiply(b, 2.0 * s) } else { screen(b, 2.0 * s - 1.0) };
        match self {
            BlendMode::Multiply => multiply(b, s),
            BlendMode::Screen => screen(b, s),
            BlendMode::Overlay => hard(s, b),
            BlendMode::HardLight => hard(b, s),
            BlendMode::SoftLight => {
                if s <= 0.5 {
                    b - (1.0 - 2.0 * s) * b * (1.0 - b)
                } else {
                    let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                    b + (2.0 * s - 1.0) * (d - b)
                }
            }
        }
    }
}

/// The statistic layer's contrast: its gray is `0.5 + contrast · (statistic − center)`, clamped,
/// the statistic's center the gray's middle. 4 maps the stripe's 1st to 99th percentile at the
/// seahorse valley (0.37 to 0.62) about onto 0 to 1, where the hard light looked as the prototype's
/// stretch to those percentiles did (2026-11-26). With a [`StatFit`] of the picture the contrast is
/// relative to it: 4 is the fit's own stretch ([`StatFit::contrast`]).
pub const LAYER_CONTRAST_DEFAULT: f32 = 4.0;
pub const LAYER_CONTRAST_MAX: f32 = 16.0;

/// The narrowest spread a [`StatFit`] is taken at: an even picture is not stretched past this.
pub const STAT_FIT_MIN_WIDTH: f32 = 1.0e-5;

/// A statistic fitted to the picture it colors (the layer, the bump and the gloss; TODO of
/// 2026-12-09): the gray's middle at the picture's median, and the width of its 1st to 99th
/// percentiles over the escaped pixels, which the default contrast maps onto 0 to 1.
///
/// ⭐**Why the picture's own.** The fixed center and stretch were measured at the seahorse valley.
/// Deep, a whole orbit's average settles at a level the PLACE sets, its spread narrowing with depth,
/// and the gray clamped whole: at the e4000 spiral (a Misiurewicz point) the stripe's median was
/// 0.074 at 2^40 and 0.024 at 2^1661 (its 1st to 99th percentiles 0.0236 to 0.0261), every pixel
/// black; at a star-shaped target 0.75 to 0.78, every pixel white. Fitted, both show their structure
/// (the prototype, 2026-12-09), and the seahorse valley reads 0.51 and a stretch of 4.2, as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatFit {
    pub center: f32,
    pub width: f32,
}

impl StatFit {
    /// The fit of a window `(lo, hi)` centered on the median, as the app keeps and glides it.
    pub fn of_window((lo, hi): (f32, f32)) -> StatFit {
        StatFit {
            center: 0.5 * (lo + hi),
            width: hi - lo,
        }
    }
    /// The contrast the gray takes for a `contrast` relative to the fit ([`LAYER_CONTRAST_DEFAULT`]
    /// the fit's own stretch, the 1st to 99th percentiles onto 0 to 1).
    pub fn contrast(self, contrast: f32) -> f32 {
        let width = if self.width.is_finite() {
            self.width.max(STAT_FIT_MIN_WIDTH)
        } else {
            1.0 / LAYER_CONTRAST_DEFAULT
        };
        contrast / (LAYER_CONTRAST_DEFAULT * width)
    }
}

/// The statistic bump's height (coloring plan E4): output pixels of height per unit of the layer's
/// gray ([`layer_gray`] at the default contrast), the study's 6 (2026-11-26: at the seahorse valley
/// the bump's shade from each neighbor pixel's mean held 0.89 of its structure against a render
/// shifted a third of a pixel; from one sample a neighbor, 0.56).
pub const BUMP_HEIGHT_DEFAULT: f32 = 6.0;
pub const BUMP_HEIGHT_MAX: f32 = 32.0;

/// The gloss's amount (coloring plan E5) by default: the relief light's highlight scaled by the
/// statistic's gray alone. At the seahorse valley the prototype's highlight at 1 broke the C5
/// highlight's even sheen into strands along the field lines (2026-11-27,
/// `local/research_notes/.../combos/proto/e5_shine.py`); at 0.5 they were faint.
pub const GLOSS_AMOUNT_DEFAULT: f32 = 1.0;

/// The weight on the relief light's highlight under the gloss (coloring plan E5), for a pixel's
/// mean `gray` of the statistic ([`layer_gray`] at the default contrast): `1 − amount + amount ·
/// gray`, so amount 0 leaves the highlight as it is and 1 makes it the gray's. The shader's.
pub fn gloss_weight(gray: f32, amount: f32) -> f32 {
    let a = amount.clamp(0.0, 1.0);
    1.0 - a + a * gray.clamp(0.0, 1.0)
}

/// The gray of the statistic layer for a statistic value `s` (coloring plan E3): the shader's.
pub fn layer_gray(s: f32, center: f32, contrast: f32) -> f32 {
    (0.5 + contrast * (s - center)).clamp(0.0, 1.0)
}

/// The most steps a palette cycle may be cut into (`steps`; 0 is none).
pub const MAX_STEPS: u32 = 64;

/// A palette position `t` as the color pass looks it up under `steps` and `wrap` (its
/// `wrap_coord`): `steps` > 0 cuts each palette cycle into that many flat bands, each the color at
/// its start; then the position is folded into the palette, 0 to 1: Repeat by its fraction, Mirror
/// back and forth (period 2), Clamp held at the ends. The palette is then read at the result
/// (`fractadyne_color`'s LUT sample: wrapping for Repeat, clamped to the end texels otherwise).
pub fn wrap_coord(t: f64, wrap: Wrap, steps: u32) -> f64 {
    let t = if steps > 0 { (t * steps as f64).floor() / steps as f64 } else { t };
    match wrap {
        Wrap::Repeat => t - t.floor(),
        Wrap::Mirror => {
            let p = t - 2.0 * (t / 2.0).floor();
            if p > 1.0 {
                2.0 - p
            } else {
                p
            }
        }
        Wrap::Clamp => t.clamp(0.0, 1.0),
    }
}
