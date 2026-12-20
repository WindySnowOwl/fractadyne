//! The coloring field table (coloring plan B4): every coloring setting a view carries, one row each,
//! with what the `.fdn` writer and reader need — its key, its kind and range, the settings it hangs
//! off and when the picture depends on it. The writer ([`view_lines`]) and the reader
//! ([`apply_view`]) walk the table on a [`ColoringSpec`], the struct the session saves and a farm
//! job carries, so a setting gets its view key by gaining a row here.
//!
//! The rules are A1's (`view_coloring`, which is now a typed front on this table):
//! - ⭐**A view carries what its picture depends on, and nothing else.** A key is written only when
//!   its setting changes the picture ([`Field::shows`]) and differs from the default, so an ordinary
//!   Smooth view is written byte for byte as before these keys existed.
//! - ⭐**Reading follows `iter_div`.** A file that states its coloring (`cycle=`) and leaves a key
//!   out was written at that key's default, so the setting returns to it. A setting that hangs off
//!   others ([`Field::parents`]: the stripe density off the method, the light's angle off the light)
//!   returns to its default only when those were read from this file (or reset by it) and the
//!   picture depends on it; when one of them is unreadable (an unknown method), what hangs off it is
//!   left alone. A file that states no coloring leaves every setting it does not name alone.
//! - A value out of range is clamped and named; an unreadable one keeps the current setting.

use crate::{slider_range, ColorMethod, InteriorMode, TrapType};
use fractadyne_core::coloring::{PeriodShade, ShapeKind};
use fractadyne_core::coloring::{BandTexture, BlendMode};
use fractadyne_state::ColoringSpec;

/// How a row reads and writes its setting on a [`ColoringSpec`], by kind.
#[derive(Clone, Copy)]
pub(crate) enum Access {
    /// `1` or `0`.
    Flag(fn(&ColoringSpec) -> bool, fn(&mut ColoringSpec, bool)),
    /// A number, clamped into `lo..=hi` on reading (written with `{}`, the shortest decimal that
    /// reads back to the same bits).
    Real(fn(&ColoringSpec) -> f32, fn(&mut ColoringSpec, f32), f32, f32),
    /// A whole number, clamped into `lo..=hi` on reading.
    Count(fn(&ColoringSpec) -> u32, fn(&mut ColoringSpec, u32), u32, u32),
    /// One of the keys `choices` lists.
    Choice(fn(&ColoringSpec) -> &str, fn(&mut ColoringSpec, &str), fn() -> Vec<&'static str>),
    /// Three numbers `r,g,b` in 0..=1 (display space), clamped on reading.
    Rgb(fn(&ColoringSpec) -> [f32; 3], fn(&mut ColoringSpec, [f32; 3])),
}

/// One coloring setting a view carries.
pub(crate) struct Field {
    /// Its key in a view (`.fdn`, a bookmark, a Share text, an image's embedded view).
    pub(crate) key: &'static str,
    /// What a message calls it when its value had to be clamped.
    pub(crate) name: &'static str,
    /// What it does, for the tour schema (`TOURS.md`, `[render.coloring]`).
    pub(crate) doc: &'static str,
    pub(crate) access: Access,
    /// The rows it hangs off (earlier in the table): it is reset to its default only when they
    /// were read from the same file.
    pub(crate) parents: &'static [&'static str],
    /// Whether the picture depends on it, given the rest of the coloring.
    pub(crate) shows: fn(&ColoringSpec) -> bool,
}

/// The palette map curves' keys (C2).
fn transfer_keys() -> Vec<&'static str> {
    fractadyne_core::coloring::Transfer::ALL.iter().map(|t| t.key()).collect()
}

/// The choice fields whose stored key is none this build knows (a misspelled or a future key), as
/// the session's partial-load report names them: the enum readers (`from_key`, `parse_key(..)
/// .unwrap_or_default()`) take such a key as their default without a word, so a user saw another
/// picture and no warning (hygiene review 2026-12-19, CORE-10). A field's "none" is never unknown:
/// an empty key, or whatever a default spec reads for the field (`palette_mode` reads "off" for
/// the plain palette, which the writer leaves out and the choices do not list). Named by the
/// table's keys, the view file's (`coloring.trap`), which a session file spells `trap_type`.
pub(crate) fn unknown_choices(s: &ColoringSpec) -> Vec<String> {
    let none = ColoringSpec::default();
    FIELDS
        .iter()
        .filter_map(|f| match f.access {
            Access::Choice(get, _, choices) => {
                let v = get(s);
                (!v.is_empty() && v != get(&none) && !choices().contains(&v))
                    .then(|| format!("coloring.{} (unknown value {v:?})", f.key))
            }
            _ => None,
        })
        .collect()
}

/// The statistics' keys, for the band texture (E1) and the statistic layer (E3).
fn band_texture_keys() -> Vec<&'static str> {
    BandTexture::ALL.iter().map(|b| b.key()).collect()
}

/// The statistic layer's blend modes' keys (E3).
fn blend_keys() -> Vec<&'static str> {
    BlendMode::ALL.iter().map(|b| b.key()).collect()
}

/// The wraps' keys (C2).
fn wrap_keys() -> Vec<&'static str> {
    fractadyne_core::coloring::Wrap::ALL.iter().map(|w| w.key()).collect()
}

/// The edge shading's curves' keys (C3).
fn edge_curve_keys() -> Vec<&'static str> {
    fractadyne_core::coloring::EdgeCurve::ALL.iter().map(|c| c.key()).collect()
}

fn method(s: &ColoringSpec) -> ColorMethod {
    ColorMethod::from_key(&s.color_method)
}

/// The Smooth method's band texture (E1), by its key; none for an empty or unknown one.
fn band_texture(s: &ColoringSpec) -> BandTexture {
    BandTexture::parse_key(&s.band_texture).unwrap_or_default()
}

/// The Smooth method's statistic layer (E3), by its key; none for an empty or unknown one.
fn stat_layer(s: &ColoringSpec) -> BandTexture {
    BandTexture::parse_key(&s.stat_layer).unwrap_or_default()
}

/// The Smooth method's statistic bump (E4), by its key; none for an empty or unknown one.
fn stat_bump(s: &ColoringSpec) -> BandTexture {
    BandTexture::parse_key(&s.stat_bump).unwrap_or_default()
}

/// The Smooth method's gloss (E5), by its key; none for an empty or unknown one.
fn stat_gloss(s: &ColoringSpec) -> BandTexture {
    BandTexture::parse_key(&s.stat_gloss).unwrap_or_default()
}

/// A statistic layer is drawn over the Smooth method's colors (E3).
fn layer_on(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::Smooth && stat_layer(s) != BandTexture::None
}

/// A coloring hook reads `stat` (`l.stripe`, `l.shape`, ...), whatever the method.
fn hook_reads(s: &ColoringSpec, stat: fractadyne_core::coloring::Stat) -> bool {
    !s.coloring_hook.is_empty() && fractadyne_gpu::color_hook::reads(&s.coloring_hook).has(stat)
}

/// The stripe average is drawn: the stripe method, Smooth's bands textured (E1), layered (E3),
/// bumped (E4) or glossed (E5) by it, or a coloring hook that reads it. Its density and tail then
/// matter.
fn stripe_used(s: &ColoringSpec) -> bool {
    let stripe = BandTexture::Stripe;
    method(s) == ColorMethod::Stripe
        || (method(s) == ColorMethod::Smooth
            && (band_texture(s) == stripe || stat_layer(s) == stripe || stat_bump(s) == stripe || stat_gloss(s) == stripe))
        || hook_reads(s, fractadyne_core::coloring::Stat::Stripe)
}

/// The orbit's shape colors the outside (coloring plan F3), or a coloring hook reads it.
fn shape_used(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::OrbitShape || hook_reads(s, fractadyne_core::coloring::Stat::Shape)
}

/// The equipotential lines or the rays, which share their settings, are drawn (C10, D1).
fn grid_on(s: &ColoringSpec) -> bool {
    s.equipotentials || s.equipotential_rays
}

fn always(_: &ColoringSpec) -> bool {
    true
}

/// "Normalize deep colors" decides only for Smooth (`live_norm_window`).
fn uses_normalize_live(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::Smooth
}

/// The escape count colors the view: what the dual view's Julia link shifts (C11).
fn escape_count(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::Smooth
}

/// "Always fit range" and the log scale act on Smooth's escape range and on the orbit trap's values
/// (`live_norm_window`, `norm_map_for`).
fn uses_fit(s: &ColoringSpec) -> bool {
    matches!(method(s), ColorMethod::Smooth | ColorMethod::OrbitTrap)
}

/// The inside is colored by the trap (B5): chosen so, or the trap method's own.
fn interior_trap(s: &ColoringSpec) -> bool {
    interior(s) == InteriorMode::Trap
}

/// What colors the inside: the view's choice, else the method's own.
fn interior(s: &ColoringSpec) -> InteriorMode {
    InteriorMode::parse_key(&s.interior).unwrap_or(InteriorMode::of_method(method(s)))
}

/// The inside is colored through its own palette: by the trap, the basins (D4), the period (D3) or
/// the distance (G1).
fn interior_paletted(s: &ColoringSpec) -> bool {
    interior(s).paletted()
}

/// The inside is colored by the period (D3).
fn interior_period(s: &ColoringSpec) -> bool {
    interior(s) == InteriorMode::Period
}

/// The period's colors inside are shaded by the trap (D3), which then measures.
fn interior_period_trap(s: &ColoringSpec) -> bool {
    interior_period(s)
        && PeriodShade::parse_key(&s.interior_period_shade).unwrap_or_default() == PeriodShade::Trap
}

/// The trap is drawn: the trap method colors the outside by it, whatever colors the inside, and an
/// inside colored by the trap (any method's) is drawn by it. Its shape and place then matter.
/// (Fixed 2026-11-25: the trap's rows asked `interior_trap`, so the trap method with another
/// inside, a solid color, left them out of a view, which reopened on the session's trap.)
fn trap_drawn(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::OrbitTrap || interior_trap(s) || interior_period_trap(s)
}

/// A trap the picture depends on measures from the view's outline (coloring plan F4, part 4): the
/// method's trap while it is drawn, or the inside's own, is the outline. A view then carries the
/// outline (`trap_outline::outline_view_lines`).
pub(crate) fn outline_in_view(s: &ColoringSpec) -> bool {
    let outline = TrapType::Outline.key();
    (trap_drawn(s) && s.trap_type == outline) || (inside_own_trap(s) && s.interior_trap == outline)
}

/// The trap method's inside has a trap of its own (`interior_trap`).
/// The trap turns around a point off its center (`trap_pivot_x`, `trap_pivot_y`): every shape then
/// takes a rotation and a phase.
fn trap_pivoted(s: &ColoringSpec) -> bool {
    s.trap_pivot_x != 0.0 || s.trap_pivot_y != 0.0
}

/// The inside's own trap's, as [`trap_pivoted`].
fn interior_trap_pivoted(s: &ColoringSpec) -> bool {
    s.interior_trap_pivot_x != 0.0 || s.interior_trap_pivot_y != 0.0
}

fn inside_own_trap(s: &ColoringSpec) -> bool {
    method(s) == ColorMethod::OrbitTrap && interior_trap(s) && TrapType::parse_key(&s.interior_trap).is_some()
}

fn two_color_on(s: &ColoringSpec) -> bool {
    s.use_binary || s.use_duotone
}

/// The inside's solid color is in the picture: it colors a solid inside, and edge shading toward
/// the inside (`edge_inside`) shades toward it whatever colors the inside (the shader's edge mode
/// 2 reads `interior_col` in every case). Duotone and Binary use their dark color (`palette_lo`)
/// for both. (Fixed 2026-11-26, found by the self-test `round-trip`: with the inside colored by the
/// trap and the edges shaded toward it, no view carried the color, and one opened elsewhere shaded
/// its edges toward that session's.)
pub(crate) fn inside_color_used(s: &ColoringSpec) -> bool {
    !two_color_on(s) && (!interior_trap(s) || (s.edge && s.edge_inside))
}

/// The table, in the order a view writes its keys. A row's parents come before it.
pub(crate) const FIELDS: [Field; 114] = [
    Field {
        key: "method",
        name: "coloring method",
        doc: "The coloring method: smooth, stripe, triangle, trap, distance, fringe, decomposition or orbit-shape.",
        access: Access::Choice(|s| &s.color_method, |s, v| s.color_method = v.to_string(), || {
            ColorMethod::ALL.iter().map(|m| m.key()).collect()
        }),
        parents: &[],
        shows: always,
    },
    Field {
        key: "band_texture",
        name: "band texture",
        doc: "The Smooth method's band texture: a statistic of each orbit moves the band edges along its texture, \"stripe\" (the stripe average, at the stripe density: fur or flame) or \"triangle\" (the triangle inequality average: longer strands); \"none\" or left out: plain bands (method \"smooth\").",
        access: Access::Choice(|s| s.band_texture.as_str(), |s, v| s.band_texture = v.to_string(), band_texture_keys),
        parents: &["method"],
        shows: |s| method(s) == ColorMethod::Smooth,
    },
    Field {
        key: "band_texture_amount",
        name: "band texture strength",
        doc: "How far the band texture moves the bands: palette cycles per unit of the statistic, 0 to 8 (with `band_texture`).",
        access: Access::Real(
            |s| s.band_texture_amount,
            |s, v| s.band_texture_amount = v,
            *slider_range::BAND_TEXTURE_AMOUNT.start(),
            *slider_range::BAND_TEXTURE_AMOUNT.end(),
        ),
        parents: &["method", "band_texture"],
        shows: |s| method(s) == ColorMethod::Smooth && band_texture(s) != BandTexture::None,
    },
    Field {
        key: "band_texture_near",
        name: "band texture near the set",
        doc: "The band texture only near the set: the distance in output pixels over which it fades into plain bands, 0 to 64 (0 or left out: everywhere; with `band_texture`).",
        access: Access::Real(
            |s| s.band_texture_near,
            |s, v| s.band_texture_near = v,
            *slider_range::BAND_TEXTURE_NEAR.start(),
            *slider_range::BAND_TEXTURE_NEAR.end(),
        ),
        parents: &["method", "band_texture"],
        shows: |s| method(s) == ColorMethod::Smooth && band_texture(s) != BandTexture::None,
    },
    Field {
        key: "stat_layer",
        name: "statistic layer",
        doc: "The Smooth method's statistic layer: a gray from a statistic of each orbit merged over the palette's colors, \"stripe\" (the stripe average, at the stripe density) or \"triangle\" (the triangle inequality average); \"none\" or left out: no layer (method \"smooth\").",
        access: Access::Choice(|s| s.stat_layer.as_str(), |s, v| s.stat_layer = v.to_string(), band_texture_keys),
        parents: &["method"],
        shows: |s| method(s) == ColorMethod::Smooth,
    },
    Field {
        key: "stat_layer_blend",
        name: "statistic layer blend",
        doc: "How the statistic layer merges over the colors: \"hard-light\" (also when left out), \"soft-light\", \"overlay\", \"multiply\" or \"screen\" (with `stat_layer`).",
        access: Access::Choice(|s| s.stat_layer_blend.as_str(), |s, v| s.stat_layer_blend = v.to_string(), blend_keys),
        parents: &["method", "stat_layer"],
        shows: layer_on,
    },
    Field {
        key: "stat_layer_contrast",
        name: "statistic layer contrast",
        doc: "The statistic layer's contrast, relative to the picture: its gray's middle is the picture's median value of the statistic, and 4 spreads its 1st to 99th percentiles from black to white, 0 to 16 (4 when left out; with `stat_layer`).",
        access: Access::Real(
            |s| s.stat_layer_contrast,
            |s, v| s.stat_layer_contrast = v,
            *slider_range::STAT_LAYER_CONTRAST.start(),
            *slider_range::STAT_LAYER_CONTRAST.end(),
        ),
        parents: &["method", "stat_layer"],
        shows: layer_on,
    },
    Field {
        key: "stat_layer_opacity",
        name: "statistic layer opacity",
        doc: "How much of the merged layer shows, 0 to 1 (1 when left out; with `stat_layer`).",
        access: Access::Real(
            |s| s.stat_layer_opacity,
            |s, v| s.stat_layer_opacity = v,
            *slider_range::STAT_LAYER_OPACITY.start(),
            *slider_range::STAT_LAYER_OPACITY.end(),
        ),
        parents: &["method", "stat_layer"],
        shows: layer_on,
    },
    Field {
        key: "stat_bump",
        name: "statistic bump",
        doc: "The Smooth method's statistic bump: a statistic of each orbit read as a height, its slope lit by the relief light (with `light`, added to the relief's surface; without, lit alone), \"stripe\" (the stripe average, at the stripe density) or \"triangle\" (the triangle inequality average); \"none\" or left out: no bump (method \"smooth\").",
        access: Access::Choice(|s| s.stat_bump.as_str(), |s, v| s.stat_bump = v.to_string(), band_texture_keys),
        parents: &["method"],
        shows: |s| method(s) == ColorMethod::Smooth,
    },
    Field {
        key: "stat_bump_height",
        name: "statistic bump height",
        doc: "The statistic bump's height: output pixels per unit of the statistic's gray, 0 to 32 (6 when left out; with `stat_bump`).",
        access: Access::Real(
            |s| s.stat_bump_height,
            |s, v| s.stat_bump_height = v,
            *slider_range::STAT_BUMP_HEIGHT.start(),
            *slider_range::STAT_BUMP_HEIGHT.end(),
        ),
        parents: &["method", "stat_bump"],
        shows: |s| method(s) == ColorMethod::Smooth && stat_bump(s) != BandTexture::None,
    },
    Field {
        key: "stat_gloss",
        name: "gloss",
        doc: "The Smooth method's gloss: a statistic of each orbit whose gray sets how strong the relief light's highlight is (with `light`, `light_steep` and `light_highlight` above 0), \"stripe\" (the stripe average, at the stripe density) or \"triangle\" (the triangle inequality average); \"none\" or left out: no gloss (method \"smooth\").",
        access: Access::Choice(|s| s.stat_gloss.as_str(), |s, v| s.stat_gloss = v.to_string(), band_texture_keys),
        parents: &["method"],
        shows: |s| method(s) == ColorMethod::Smooth,
    },
    Field {
        key: "stat_gloss_amount",
        name: "gloss amount",
        doc: "How much the statistic sets the highlight's strength: 0 leaves the highlight as it is, 1 makes it the statistic's gray, 0 to 1 (1 when left out; with `stat_gloss`).",
        access: Access::Real(
            |s| s.stat_gloss_amount,
            |s, v| s.stat_gloss_amount = v,
            *slider_range::STAT_GLOSS_AMOUNT.start(),
            *slider_range::STAT_GLOSS_AMOUNT.end(),
        ),
        parents: &["method", "stat_gloss"],
        shows: |s| method(s) == ColorMethod::Smooth && stat_gloss(s) != BandTexture::None,
    },
    Field {
        key: "angle_phase",
        name: "angle phase",
        doc: "Angle phase: turns the palette along each band of the escape count by the angle of the orbit's final point, this many palette cycles a turn, -4 to 4 (0, the default: off), over any method. A whole number leaves no seam.",
        access: Access::Real(
            |s| s.angle_phase,
            |s, v| s.angle_phase = v,
            *slider_range::ANGLE_PHASE.start(),
            *slider_range::ANGLE_PHASE.end(),
        ),
        parents: &[],
        shows: always,
    },
    Field {
        key: "binary_decomposition",
        name: "binary decomposition",
        doc: "Binary decomposition: darkens the half of each cell whose orbit escaped below the real axis, by `binary_decomposition_strength`, over any method.",
        access: Access::Flag(|s| s.binary_decomposition, |s, v| s.binary_decomposition = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "binary_decomposition_strength",
        name: "binary decomposition strength",
        doc: "How much binary decomposition darkens its half: 0 not at all, 1 to black, 0 to 1 (0.5 when left out; with `binary_decomposition`).",
        access: Access::Real(
            |s| s.binary_decomposition_strength,
            |s, v| s.binary_decomposition_strength = v,
            *slider_range::BINARY_STRENGTH.start(),
            *slider_range::BINARY_STRENGTH.end(),
        ),
        parents: &["binary_decomposition"],
        shows: |s| s.binary_decomposition,
    },
    Field {
        key: "stripe_freq",
        name: "stripe density",
        doc: "Stripe average: the stripes' density (method \"stripe\").",
        access: Access::Real(
            |s| s.stripe_freq,
            |s, v| s.stripe_freq = v,
            *slider_range::STRIPE_FREQ.start(),
            *slider_range::STRIPE_FREQ.end(),
        ),
        parents: &["method"],
        shows: stripe_used,
    },
    Field {
        key: "stripe_tail",
        name: "stripe tail",
        doc: "Stripe average over the last `stripe_tail_len` iterations only, which keeps its contrast at depth (method \"stripe\").",
        access: Access::Flag(|s| s.stripe_tail, |s, v| s.stripe_tail = v),
        parents: &["method"],
        shows: stripe_used,
    },
    Field {
        key: "stripe_tail_len",
        name: "tail length",
        doc: "The tail's length in iterations (with `stripe_tail`).",
        access: Access::Count(
            |s| s.stripe_tail_len,
            |s, v| s.stripe_tail_len = v,
            *slider_range::STRIPE_TAIL_LEN.start(),
            *slider_range::STRIPE_TAIL_LEN.end(),
        ),
        parents: &["method", "stripe_tail"],
        shows: |s| stripe_used(s) && s.stripe_tail,
    },
    Field {
        key: "orbit_shape",
        name: "orbit shape",
        doc: "What the orbit's shape colors by (method \"orbit-shape\"): \"spike\" (how sharply each orbit turns), \"swirl\" (which way and how fast it turns), \"area\" (the area it encloses about 0, signed), \"swept\" (the area it sweeps about 0, either way), \"modulus\" (how far from 0 it stays, on average), \"step\" (how far it moves each step, on average) or \"path\" (the whole distance it travels, colored by its log).",
        access: Access::Choice(|s| &s.orbit_shape, |s, v| s.orbit_shape = v.to_string(), || {
            ShapeKind::ALL.iter().map(|k| k.key()).collect()
        }),
        parents: &["method"],
        shows: shape_used,
    },
    Field {
        key: "shape_tail",
        name: "orbit shape tail",
        doc: "The orbit's shape over the last `shape_tail_len` iterations only, for views so deep that the whole orbit's mean no longer varies (method \"orbit-shape\").",
        access: Access::Flag(|s| s.shape_tail, |s, v| s.shape_tail = v),
        parents: &["method"],
        shows: shape_used,
    },
    Field {
        key: "shape_tail_len",
        name: "orbit shape tail length",
        doc: "The orbit's shape's tail length in iterations (with `shape_tail`).",
        access: Access::Count(
            |s| s.shape_tail_len,
            |s, v| s.shape_tail_len = v,
            *slider_range::STRIPE_TAIL_LEN.start(),
            *slider_range::STRIPE_TAIL_LEN.end(),
        ),
        parents: &["method", "shape_tail"],
        shows: |s| shape_used(s) && s.shape_tail,
    },
    Field {
        key: "interior",
        name: "inside",
        doc: "What colors the inside of the set: \"solid\" (one color), \"trap\" (how near each orbit came to the orbit trap, through `interior_palette`), \"basin\" (how quickly each orbit settles onto the attracting cycle, in smooth bands through `interior_palette`: a Julia set's inside; elsewhere one color), \"period\" (the period of the cycle each orbit settles onto, one color of `interior_palette` a period, shaded by `interior_period_shade`; where no repeat is found within the iterations, and past about 1e28x, one color) or \"distance\" (how far each point lies from the edge of its bulb or minibrot, through `interior_palette`: the Mandelbrot and Multibrot sets where \"period\" finds a period; a Julia set's inside and elsewhere one color) or \"shape\" (each orbit's shape as `orbit_shape` measures it, through `interior_palette` fitted to the inside's own range: with method \"orbit-shape\" only, one color under any other). Left out: the method's own (method \"trap\" colors it by its trap, every other method one color).",
        access: Access::Choice(|s| &s.interior, |s, v| s.interior = v.to_string(), || {
            InteriorMode::ALL.iter().map(|m| m.key()).collect()
        }),
        parents: &[],
        shows: always,
    },
    Field {
        key: "interior_palette",
        name: "inside palette",
        doc: "The palette the trap colors the inside with, a preset's id (when the inside is colored by the trap). Left out: the outside palette.",
        access: Access::Choice(|s| &s.interior_palette, |s, v| s.interior_palette = v.to_string(), || {
            fractadyne_color::PRESETS.iter().map(|p| p.id).collect()
        }),
        parents: &["method", "interior"],
        shows: interior_paletted,
    },
    Field {
        key: "interior_fit",
        name: "inside fit",
        doc: "Fit the inside's palette to the trap values measured inside the set (when the inside is colored by the trap): on screen for the live view and its exports, each picture's own for a tour render and a `--render`.",
        access: Access::Flag(|s| s.interior_fit, |s, v| s.interior_fit = v),
        parents: &["method", "interior"],
        shows: interior_trap,
    },
    Field {
        key: "interior_period_shade",
        name: "inside period shading",
        doc: "What shades the period's colors when the period colors the inside: \"multiplier\" (each cycle's multiplier: light at a component's center, darker toward its edge) or \"trap\" (the orbit trap's value, as the trap inside measures it: light where the cycle comes nearest the trap).",
        access: Access::Choice(|s| &s.interior_period_shade, |s, v| s.interior_period_shade = v.to_string(), || {
            PeriodShade::ALL.iter().map(|m| m.key()).collect()
        }),
        parents: &["method", "interior"],
        shows: interior_period,
    },
    Field {
        key: "interior_period_strength",
        name: "inside period shading strength",
        doc: "How much that shading darkens the period's colors, 0 (flat) to 1 (when the period colors the inside).",
        access: Access::Real(
            |s| s.interior_period_strength,
            |s, v| s.interior_period_strength = v,
            *slider_range::PERIOD_STRENGTH.start(),
            *slider_range::PERIOD_STRENGTH.end(),
        ),
        parents: &["method", "interior"],
        shows: interior_period,
    },
    Field {
        key: "trap",
        name: "orbit trap",
        doc: "The orbit trap's shape: point, cross, circle, line, square, hexagon, star, sine, s-curve, sinc, square-wave, outline (a drawing's, which the view carries as `trap_outline`), ring-wave (a ring vibrating in its lobes), ripples (rings moving outward) or polygon-wave (a polygon whose edges vibrate) (method \"trap\", or an inside colored by the trap).",
        access: Access::Choice(|s| &s.trap_type, |s, v| s.trap_type = v.to_string(), || {
            TrapType::ALL.iter().map(|t| t.key()).collect()
        }),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_x",
        name: "trap center",
        doc: "Where the orbit trap sits in the orbit's plane, its real coordinate (with the trap).",
        access: Access::Real(
            |s| s.trap_x,
            |s, v| s.trap_x = v,
            *slider_range::TRAP_CENTER.start(),
            *slider_range::TRAP_CENTER.end(),
        ),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_y",
        name: "trap center",
        doc: "Where the orbit trap sits in the orbit's plane, its imaginary coordinate (with the trap).",
        access: Access::Real(
            |s| s.trap_y,
            |s, v| s.trap_y = v,
            *slider_range::TRAP_CENTER.start(),
            *slider_range::TRAP_CENTER.end(),
        ),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_rotation",
        name: "trap rotation",
        doc: "The trap's turn, in degrees counterclockwise (the shapes that turn: not the point or the circle).",
        access: Access::Real(
            |s| s.trap_rotation,
            |s, v| s.trap_rotation = v,
            *slider_range::TRAP_ROTATION.start(),
            *slider_range::TRAP_ROTATION.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && (TrapType::from_key(&s.trap_type).spec().turns || trap_pivoted(s)),
    },
    Field {
        key: "trap_pivot_x",
        name: "trap pivot",
        doc: "The point the trap turns around, as an offset from its center in the orbit's plane, its real part: 0, 0 is its own center; off it, the rotation and the phase move the shape around it (every shape, the point and the circle too).",
        access: Access::Real(|s| s.trap_pivot_x, |s, v| s.trap_pivot_x = v, *slider_range::TRAP_PIVOT.start(), *slider_range::TRAP_PIVOT.end()),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_pivot_y",
        name: "trap pivot",
        doc: "The trap's pivot offset, its imaginary part, as `trap_pivot_x`.",
        access: Access::Real(|s| s.trap_pivot_y, |s, v| s.trap_pivot_y = v, *slider_range::TRAP_PIVOT.start(), *slider_range::TRAP_PIVOT.end()),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_size",
        name: "trap size",
        doc: "The trap's size: the circle's radius, the polygons' and the star's outer corners' distance from its center, the waves' and the S curve's scale (the shapes with a size: not the point, the cross or the line).",
        access: Access::Real(
            |s| s.trap_size,
            |s, v| s.trap_size = v,
            *slider_range::TRAP_SIZE.start(),
            *slider_range::TRAP_SIZE.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type).spec().sized,
    },
    Field {
        key: "trap_phase",
        name: "trap phase",
        doc: "The trap's phase, in degrees: the sine wave and the square wave shifted along themselves, a full wave every 360; every other shape that turns turned on top of its rotation, to the next position where it looks the same every 360 (72 degrees for the star, 90 for the square and the cross); about a pivot, every shape a whole turn every 360.",
        access: Access::Real(|s| s.trap_phase, |s, v| s.trap_phase = v, *slider_range::TRAP_PHASE.start(), *slider_range::TRAP_PHASE.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && (TrapType::from_key(&s.trap_type).takes_phase() || trap_pivoted(s)),
    },
    Field {
        key: "trap_harmonics",
        name: "trap harmonics",
        doc: "How many odd harmonics the square wave trap sums, 1 (a sine wave) to 32: more make its corners sharper and its sides steeper (the shapes with harmonics: the square wave).",
        access: Access::Count(
            |s| s.trap_harmonics,
            |s, v| s.trap_harmonics = v,
            *slider_range::TRAP_HARMONICS.start(),
            *slider_range::TRAP_HARMONICS.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type).spec().harmonic,
    },
    Field {
        key: "trap_sine_harmonics",
        name: "trap sine harmonics",
        doc: "How many of the sine wave trap's harmonics are drawn over it at its height, 1 (the wave alone) to 32: the waves of two, three, ... times its frequency (the shapes with overlaid harmonics: the sine wave).",
        access: Access::Count(
            |s| s.trap_sine_harmonics,
            |s, v| s.trap_sine_harmonics = v,
            *slider_range::TRAP_HARMONICS.start(),
            *slider_range::TRAP_HARMONICS.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type).spec().overlaid,
    },
    Field {
        key: "trap_wave",
        name: "trap wave",
        doc: "The vibrating ring trap's wave: standing, whose phase swells and shrinks alternate lobes in place (the plain circle at 90 degrees), or running, whose phase runs the lobes round the ring, one lobe every 360 (the shapes with a wave: ring-wave).",
        access: Access::Choice(|s| &s.trap_wave, |s, v| s.trap_wave = v.to_string(), || {
            fractadyne_core::coloring::RingWave::ALL.iter().map(|w| w.key()).collect()
        }),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::RingWave,
    },
    Field {
        key: "trap_lobes",
        name: "trap lobes",
        doc: "The vibrating ring trap's lobes, 2 to 24 (ring-wave).",
        access: Access::Count(|s| s.trap_lobes, |s, v| s.trap_lobes = v, *slider_range::TRAP_LOBES.start(), *slider_range::TRAP_LOBES.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::RingWave,
    },
    Field {
        key: "trap_amplitude",
        name: "trap amplitude",
        doc: "How far the vibrating ring trap's lobes swing, as a part of its radius, 0 (a circle) to 0.9 (ring-wave); the vibrating polygon's edges, as a part of an edge, up to its own bound (polygon-wave).",
        access: Access::Real(
            |s| s.trap_amplitude,
            |s, v| s.trap_amplitude = v,
            *slider_range::TRAP_AMPLITUDE.start(),
            *slider_range::TRAP_AMPLITUDE.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && matches!(TrapType::from_key(&s.trap_type), TrapType::RingWave | TrapType::PolygonWave),
    },
    Field {
        key: "trap_rings",
        name: "trap rings",
        doc: "How many of the ripples trap's rings fit within its size, 1 to 32; they go on at that spacing out to the escape circle (ripples).",
        access: Access::Count(|s| s.trap_rings, |s, v| s.trap_rings = v, *slider_range::TRAP_RINGS.start(), *slider_range::TRAP_RINGS.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Ripples,
    },
    Field {
        key: "trap_sides",
        name: "trap sides",
        doc: "The vibrating polygon trap's sides, 3 to 12 (polygon-wave).",
        access: Access::Count(|s| s.trap_sides, |s, v| s.trap_sides = v, *slider_range::TRAP_SIDES.start(), *slider_range::TRAP_SIDES.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::PolygonWave,
    },
    Field {
        key: "trap_edge_mode",
        name: "trap edge mode",
        doc: "The vibrating polygon's edges' mode, 1 to 8: how many half waves each edge, pinned at its corners, swings in (polygon-wave).",
        access: Access::Count(
            |s| s.trap_edge_mode,
            |s, v| s.trap_edge_mode = v,
            *slider_range::TRAP_EDGE_MODE.start(),
            *slider_range::TRAP_EDGE_MODE.end(),
        ),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::PolygonWave,
    },
    Field {
        key: "trap_edges",
        name: "trap edges",
        doc: "How the vibrating polygon's edges swing: together, alternate (every other edge the other way; even sides only, together otherwise) or in-turn (the swell walks round the polygon, one edge every 360/n degrees of phase) (polygon-wave).",
        access: Access::Choice(|s| &s.trap_edges, |s, v| s.trap_edges = v.to_string(), || {
            fractadyne_core::coloring::EdgeMotion::ALL.iter().map(|m| m.key()).collect()
        }),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::PolygonWave,
    },
    Field {
        key: "trap_drum",
        name: "trap drum shape",
        doc: "The drum trap's outline: round (a drumhead's still diameters and circles) or square (a plate's Chladni figure) (drum).",
        access: Access::Choice(|s| &s.trap_drum, |s, v| s.trap_drum = v.to_string(), || {
            fractadyne_core::coloring::DrumShape::ALL.iter().map(|d| d.key()).collect()
        }),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum,
    },
    Field {
        key: "trap_mode_m",
        name: "trap drum mode m",
        doc: "The drum trap's mode, its m: a round drum's still diameters, 0 to 8 (the phase turns it 180/m degrees every 360); a square plate's m, 0 to 8, never equal to n, in A = cos(n pi X) cos(m pi Y) and B = cos(m pi X) cos(n pi Y) (drum).",
        access: Access::Count(|s| s.trap_mode_m, |s, v| s.trap_mode_m = v, *slider_range::TRAP_PLATE_MODE.start(), *slider_range::TRAP_PLATE_MODE.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum,
    },
    Field {
        key: "trap_mode_n",
        name: "trap drum mode n",
        doc: "The drum trap's mode, its n: a round drum's still circles with its rim, 1 to 4, at the zeros of the Bessel function J_m; a square plate's n, 0 to 8, never equal to m (drum).",
        access: Access::Count(|s| s.trap_mode_n, |s, v| s.trap_mode_n = v, *slider_range::TRAP_PLATE_MODE.start(), *slider_range::TRAP_PLATE_MODE.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum,
    },
    Field {
        key: "trap_mode2",
        name: "trap drum second mode",
        doc: "A second mode on the drum, which the phase blends with the first: cos(phase) times the first's figure plus sin(phase) times the second's; never the first again (nor, on the square plate, the first with m and n swapped) (drum).",
        access: Access::Flag(|s| s.trap_mode2, |s, v| s.trap_mode2 = v),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum,
    },
    Field {
        key: "trap_mode2_m",
        name: "trap drum second mode m",
        doc: "The drum's second mode's m, 0 to 8 (with `trap_mode2`): a round drum's diameters, a square plate's m, never equal to its n.",
        access: Access::Count(|s| s.trap_mode2_m, |s, v| s.trap_mode2_m = v, *slider_range::TRAP_PLATE_MODE.start(), *slider_range::TRAP_PLATE_MODE.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum && s.trap_mode2,
    },
    Field {
        key: "trap_mode2_n",
        name: "trap drum second mode n",
        doc: "The drum's second mode's n (with `trap_mode2`): a round drum's circles, 1 to 4, a square plate's n, 0 to 8, never equal to its m.",
        access: Access::Count(|s| s.trap_mode2_n, |s, v| s.trap_mode2_n = v, *slider_range::TRAP_PLATE_MODE.start(), *slider_range::TRAP_PLATE_MODE.end()),
        parents: &["method", "interior", "trap"],
        shows: |s| trap_drawn(s) && TrapType::from_key(&s.trap_type) == TrapType::Drum && s.trap_mode2,
    },
    Field {
        key: "trap_tail",
        name: "trap tail",
        doc: "The trap's hits aged by their distance from the orbit's end, each counting as twice as far for every `trap_tail_len` iterations before it, the trap's and the inside's own: draws the trap again at depth, where every orbit comes nearest it in the stretch all of them share (method \"trap\", or an inside colored by the trap).",
        access: Access::Flag(|s| s.trap_tail, |s, v| s.trap_tail = v),
        parents: &["method", "interior"],
        shows: trap_drawn,
    },
    Field {
        key: "trap_tail_len",
        name: "trap tail length",
        doc: "The trap tail's length in iterations (with `trap_tail`): over how many a hit's distance doubles.",
        access: Access::Count(
            |s| s.trap_tail_len,
            |s, v| s.trap_tail_len = v,
            *slider_range::TRAP_TAIL_LEN.start(),
            *slider_range::TRAP_TAIL_LEN.end(),
        ),
        parents: &["method", "interior", "trap_tail"],
        shows: |s| trap_drawn(s) && s.trap_tail,
    },
    Field {
        key: "interior_trap",
        name: "inside trap",
        doc: "The inside's own trap shape, point, cross, circle, line, square, hexagon, star, sine, s-curve, sinc, square-wave, outline, ring-wave, ripples or polygon-wave, when the trap method colors the inside by a trap (the inside's own placement in the keys after). Left out: the method's trap.",
        access: Access::Choice(|s| &s.interior_trap, |s, v| s.interior_trap = v.to_string(), || {
            TrapType::ALL.iter().map(|t| t.key()).collect()
        }),
        parents: &["method", "interior"],
        shows: |s| method(s) == ColorMethod::OrbitTrap && interior_trap(s),
    },
    Field {
        key: "interior_trap_x",
        name: "inside trap center",
        doc: "The inside's own trap's center, its real coordinate (with `interior_trap`).",
        access: Access::Real(|s| s.interior_trap_x, |s, v| s.interior_trap_x = v, *slider_range::TRAP_CENTER.start(), *slider_range::TRAP_CENTER.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: inside_own_trap,
    },
    Field {
        key: "interior_trap_y",
        name: "inside trap center",
        doc: "The inside's own trap's center, its imaginary coordinate (with `interior_trap`).",
        access: Access::Real(|s| s.interior_trap_y, |s, v| s.interior_trap_y = v, *slider_range::TRAP_CENTER.start(), *slider_range::TRAP_CENTER.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: inside_own_trap,
    },
    Field {
        key: "interior_trap_rotation",
        name: "inside trap rotation",
        doc: "The inside's own trap's turn, as `trap_rotation`.",
        access: Access::Real(|s| s.interior_trap_rotation, |s, v| s.interior_trap_rotation = v, *slider_range::TRAP_ROTATION.start(), *slider_range::TRAP_ROTATION.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && (TrapType::from_key(&s.interior_trap).spec().turns || interior_trap_pivoted(s)),
    },
    Field {
        key: "interior_trap_pivot_x",
        name: "inside trap pivot",
        doc: "The inside's own trap's pivot offset, its real part, as `trap_pivot_x`.",
        access: Access::Real(|s| s.interior_trap_pivot_x, |s, v| s.interior_trap_pivot_x = v, *slider_range::TRAP_PIVOT.start(), *slider_range::TRAP_PIVOT.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: inside_own_trap,
    },
    Field {
        key: "interior_trap_pivot_y",
        name: "inside trap pivot",
        doc: "The inside's own trap's pivot offset, its imaginary part, as `trap_pivot_x`.",
        access: Access::Real(|s| s.interior_trap_pivot_y, |s, v| s.interior_trap_pivot_y = v, *slider_range::TRAP_PIVOT.start(), *slider_range::TRAP_PIVOT.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: inside_own_trap,
    },
    Field {
        key: "interior_trap_size",
        name: "inside trap size",
        doc: "The inside's own trap's size, as `trap_size`.",
        access: Access::Real(|s| s.interior_trap_size, |s, v| s.interior_trap_size = v, *slider_range::TRAP_SIZE.start(), *slider_range::TRAP_SIZE.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap).spec().sized,
    },
    Field {
        key: "interior_trap_phase",
        name: "inside trap phase",
        doc: "The inside's own trap's phase, as `trap_phase`.",
        access: Access::Real(|s| s.interior_trap_phase, |s, v| s.interior_trap_phase = v, *slider_range::TRAP_PHASE.start(), *slider_range::TRAP_PHASE.end()),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && (TrapType::from_key(&s.interior_trap).takes_phase() || interior_trap_pivoted(s)),
    },
    Field {
        key: "interior_trap_harmonics",
        name: "inside trap harmonics",
        doc: "The inside's own trap's harmonics, as `trap_harmonics`.",
        access: Access::Count(
            |s| s.interior_trap_harmonics,
            |s, v| s.interior_trap_harmonics = v,
            *slider_range::TRAP_HARMONICS.start(),
            *slider_range::TRAP_HARMONICS.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap).spec().harmonic,
    },
    Field {
        key: "interior_trap_sine_harmonics",
        name: "inside trap sine harmonics",
        doc: "The inside's own sine wave's overlaid harmonics, as `trap_sine_harmonics`.",
        access: Access::Count(
            |s| s.interior_trap_sine_harmonics,
            |s, v| s.interior_trap_sine_harmonics = v,
            *slider_range::TRAP_HARMONICS.start(),
            *slider_range::TRAP_HARMONICS.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap).spec().overlaid,
    },
    Field {
        key: "interior_trap_wave",
        name: "inside trap wave",
        doc: "The inside's own vibrating ring's wave, as `trap_wave`.",
        access: Access::Choice(|s| &s.interior_trap_wave, |s, v| s.interior_trap_wave = v.to_string(), || {
            fractadyne_core::coloring::RingWave::ALL.iter().map(|w| w.key()).collect()
        }),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::RingWave,
    },
    Field {
        key: "interior_trap_lobes",
        name: "inside trap lobes",
        doc: "The inside's own vibrating ring's lobes, as `trap_lobes`.",
        access: Access::Count(
            |s| s.interior_trap_lobes,
            |s, v| s.interior_trap_lobes = v,
            *slider_range::TRAP_LOBES.start(),
            *slider_range::TRAP_LOBES.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::RingWave,
    },
    Field {
        key: "interior_trap_amplitude",
        name: "inside trap amplitude",
        doc: "The inside's own vibrating ring's amplitude, as `trap_amplitude`.",
        access: Access::Real(
            |s| s.interior_trap_amplitude,
            |s, v| s.interior_trap_amplitude = v,
            *slider_range::TRAP_AMPLITUDE.start(),
            *slider_range::TRAP_AMPLITUDE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && matches!(TrapType::from_key(&s.interior_trap), TrapType::RingWave | TrapType::PolygonWave),
    },
    Field {
        key: "interior_trap_rings",
        name: "inside trap rings",
        doc: "The inside's own ripples' rings, as `trap_rings`.",
        access: Access::Count(
            |s| s.interior_trap_rings,
            |s, v| s.interior_trap_rings = v,
            *slider_range::TRAP_RINGS.start(),
            *slider_range::TRAP_RINGS.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Ripples,
    },
    Field {
        key: "interior_trap_sides",
        name: "inside trap sides",
        doc: "The inside's own vibrating polygon's sides, as `trap_sides`.",
        access: Access::Count(
            |s| s.interior_trap_sides,
            |s, v| s.interior_trap_sides = v,
            *slider_range::TRAP_SIDES.start(),
            *slider_range::TRAP_SIDES.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::PolygonWave,
    },
    Field {
        key: "interior_trap_edge_mode",
        name: "inside trap edge mode",
        doc: "The inside's own vibrating polygon's edge mode, as `trap_edge_mode`.",
        access: Access::Count(
            |s| s.interior_trap_edge_mode,
            |s, v| s.interior_trap_edge_mode = v,
            *slider_range::TRAP_EDGE_MODE.start(),
            *slider_range::TRAP_EDGE_MODE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::PolygonWave,
    },
    Field {
        key: "interior_trap_edges",
        name: "inside trap edges",
        doc: "How the inside's own vibrating polygon's edges swing, as `trap_edges`.",
        access: Access::Choice(|s| &s.interior_trap_edges, |s, v| s.interior_trap_edges = v.to_string(), || {
            fractadyne_core::coloring::EdgeMotion::ALL.iter().map(|m| m.key()).collect()
        }),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::PolygonWave,
    },
    Field {
        key: "interior_trap_drum",
        name: "inside trap drum shape",
        doc: "The inside's own drum's outline, as `trap_drum`.",
        access: Access::Choice(|s| &s.interior_trap_drum, |s, v| s.interior_trap_drum = v.to_string(), || {
            fractadyne_core::coloring::DrumShape::ALL.iter().map(|d| d.key()).collect()
        }),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum,
    },
    Field {
        key: "interior_trap_mode_m",
        name: "inside trap drum mode m",
        doc: "The inside's own drum's mode m, as `trap_mode_m`.",
        access: Access::Count(
            |s| s.interior_trap_mode_m,
            |s, v| s.interior_trap_mode_m = v,
            *slider_range::TRAP_PLATE_MODE.start(),
            *slider_range::TRAP_PLATE_MODE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum,
    },
    Field {
        key: "interior_trap_mode_n",
        name: "inside trap drum mode n",
        doc: "The inside's own drum's mode n, as `trap_mode_n`.",
        access: Access::Count(
            |s| s.interior_trap_mode_n,
            |s, v| s.interior_trap_mode_n = v,
            *slider_range::TRAP_PLATE_MODE.start(),
            *slider_range::TRAP_PLATE_MODE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum,
    },
    Field {
        key: "interior_trap_mode2",
        name: "inside trap drum second mode",
        doc: "A second mode on the inside's own drum, as `trap_mode2`.",
        access: Access::Flag(|s| s.interior_trap_mode2, |s, v| s.interior_trap_mode2 = v),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum,
    },
    Field {
        key: "interior_trap_mode2_m",
        name: "inside trap drum second mode m",
        doc: "The inside's own drum's second mode's m, as `trap_mode2_m`.",
        access: Access::Count(
            |s| s.interior_trap_mode2_m,
            |s, v| s.interior_trap_mode2_m = v,
            *slider_range::TRAP_PLATE_MODE.start(),
            *slider_range::TRAP_PLATE_MODE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum && s.interior_trap_mode2,
    },
    Field {
        key: "interior_trap_mode2_n",
        name: "inside trap drum second mode n",
        doc: "The inside's own drum's second mode's n, as `trap_mode2_n`.",
        access: Access::Count(
            |s| s.interior_trap_mode2_n,
            |s, v| s.interior_trap_mode2_n = v,
            *slider_range::TRAP_PLATE_MODE.start(),
            *slider_range::TRAP_PLATE_MODE.end(),
        ),
        parents: &["method", "interior", "interior_trap"],
        shows: |s| inside_own_trap(s) && TrapType::from_key(&s.interior_trap) == TrapType::Drum && s.interior_trap_mode2,
    },
    Field {
        key: "light",
        name: "relief light",
        doc: "Relief lighting from the distance estimate.",
        access: Access::Flag(|s| s.light, |s, v| s.light = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "light_angle",
        name: "light angle",
        doc: "Where the light comes from, in degrees counterclockwise from the right (with `light`). Radians in a view file before format 6 and a tour before format 3, read as such.",
        access: Access::Real(|s| s.light_angle, |s, v| s.light_angle = v, f32::MIN, f32::MAX),
        parents: &["light"],
        shows: |s| s.light,
    },
    Field {
        key: "light_height",
        name: "relief",
        doc: "Relief strength: smaller is sharper (with `light`).",
        access: Access::Real(
            |s| s.light_height,
            |s, v| s.light_height = v,
            *slider_range::LIGHT_HEIGHT.start(),
            *slider_range::LIGHT_HEIGHT.end(),
        ),
        parents: &["light"],
        shows: |s| s.light,
    },
    Field {
        key: "light_steep",
        name: "relief slope from the distance",
        doc: "The relief's slope from the distance: steeper near the set and flat far from it, 45 degrees `light_steep_px` pixels from the set, instead of 45 degrees everywhere (with `light`).",
        access: Access::Flag(|s| s.light_steep, |s, v| s.light_steep = v),
        parents: &["light"],
        shows: |s| s.light,
    },
    Field {
        key: "light_steep_px",
        name: "relief steep within",
        doc: "How many output pixels from the set the relief's surface is at 45 degrees, 1 to 256 (with `light_steep`).",
        access: Access::Real(
            |s| s.light_steep_px,
            |s, v| s.light_steep_px = v,
            *slider_range::RELIEF_STEEP_PX.start(),
            *slider_range::RELIEF_STEEP_PX.end(),
        ),
        parents: &["light", "light_steep"],
        shows: |s| s.light && s.light_steep,
    },
    Field {
        key: "light_highlight",
        name: "relief highlight",
        doc: "The relief's highlight, 0 to 1: a glossy rim where the surface turns toward the light (with `light_steep`).",
        access: Access::Real(
            |s| s.light_highlight,
            |s, v| s.light_highlight = v,
            *slider_range::RELIEF_HIGHLIGHT.start(),
            *slider_range::RELIEF_HIGHLIGHT.end(),
        ),
        parents: &["light", "light_steep"],
        shows: |s| s.light && s.light_steep,
    },
    Field {
        key: "light_shininess",
        name: "relief shininess",
        doc: "The relief highlight's shininess, 4 to 512: higher is a smaller, sharper gleam (with `light_steep`).",
        access: Access::Real(
            |s| s.light_shininess,
            |s, v| s.light_shininess = v,
            *slider_range::RELIEF_SHININESS.start(),
            *slider_range::RELIEF_SHININESS.end(),
        ),
        parents: &["light", "light_steep"],
        shows: |s| s.light && s.light_steep,
    },
    Field {
        key: "light_highlight_color",
        name: "relief highlight color",
        doc: "The relief highlight's color, as display-space [r, g, b] (with `light_steep`).",
        access: Access::Rgb(|s| s.light_highlight_color, |s, v| s.light_highlight_color = v),
        parents: &["light", "light_steep"],
        shows: |s| s.light && s.light_steep,
    },
    Field {
        key: "glow",
        name: "distance glow",
        doc: "Distance glow along the set's edge.",
        access: Access::Flag(|s| s.de, |s, v| s.de = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "glow_strength",
        name: "glow",
        doc: "Glow strength (with `glow`).",
        access: Access::Real(
            |s| s.de_strength,
            |s, v| s.de_strength = v,
            *slider_range::GLOW_STRENGTH.start(),
            *slider_range::GLOW_STRENGTH.end(),
        ),
        parents: &["glow"],
        shows: |s| s.de,
    },
    Field {
        key: "glow_width",
        name: "band width",
        doc: "Glow band width (with `glow`).",
        access: Access::Real(
            |s| s.de_width,
            |s, v| s.de_width = v,
            *slider_range::GLOW_WIDTH.start(),
            *slider_range::GLOW_WIDTH.end(),
        ),
        parents: &["glow"],
        shows: |s| s.de,
    },
    Field {
        key: "edge",
        name: "edge shading",
        doc: "Edge shading: the colors near the set shaded toward `edge_color` (or the inside's color, `edge_inside`), fading out `edge_width` pixels from it.",
        access: Access::Flag(|s| s.edge, |s, v| s.edge = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "edge_inside",
        name: "edge inside color",
        doc: "Shade the edges toward the inside's color instead of `edge_color`: the set's edge smoothed by the distance (with `edge`).",
        access: Access::Flag(|s| s.edge_inside, |s, v| s.edge_inside = v),
        parents: &["edge"],
        shows: |s| s.edge,
    },
    Field {
        key: "edge_width",
        name: "edge width",
        doc: "How far from the set the edge shading reaches, in output pixels, 0.25 to 32 (with `edge`).",
        access: Access::Real(
            |s| s.edge_width,
            |s, v| s.edge_width = v,
            *slider_range::EDGE_WIDTH.start(),
            *slider_range::EDGE_WIDTH.end(),
        ),
        parents: &["edge"],
        shows: |s| s.edge,
    },
    Field {
        key: "edge_strength",
        name: "edge strength",
        doc: "The edge color's share at the set, 0 to 1 (with `edge`).",
        access: Access::Real(
            |s| s.edge_strength,
            |s, v| s.edge_strength = v,
            *slider_range::EDGE_STRENGTH.start(),
            *slider_range::EDGE_STRENGTH.end(),
        ),
        parents: &["edge"],
        shows: |s| s.edge,
    },
    Field {
        key: "edge_curve",
        name: "edge curve",
        doc: "How the edge shading fades out from the set: linear, sqrt (a thin line with a soft tail), square (a bold one), smooth or hard (a solid line `edge_width` wide) (with `edge`).",
        access: Access::Choice(|s| s.edge_curve.as_str(), |s, v| s.edge_curve = v.to_string(), edge_curve_keys),
        parents: &["edge"],
        shows: |s| s.edge,
    },
    Field {
        key: "edge_color",
        name: "edge color",
        doc: "The color the edges are shaded toward, as display-space [r, g, b] (with `edge`, unless `edge_inside`).",
        access: Access::Rgb(|s| s.edge_color, |s, v| s.edge_color = v),
        parents: &["edge", "edge_inside"],
        shows: |s| s.edge && !s.edge_inside,
    },
    Field {
        key: "equipotentials",
        name: "equipotential lines",
        doc: "Equipotential lines: lines along the levels of the escape count, `equipotential_width` pixels wide and at least `equipotential_spacing` apart at every depth, in `equipotential_color`.",
        access: Access::Flag(|s| s.equipotentials, |s, v| s.equipotentials = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "equipotential_rays",
        name: "rays",
        doc: "Rays: lines of constant external angle, with the equipotential lines' spacing, width, strength and color, with the equipotential lines (a mesh of near-square cells) or alone.",
        access: Access::Flag(|s| s.equipotential_rays, |s, v| s.equipotential_rays = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "equipotential_spacing",
        name: "equipotential spacing",
        doc: "The least distance between neighboring equipotential lines, in output pixels, 4 to 64; finer lines fade in as the gaps widen toward twice this (with `equipotentials` or `equipotential_rays`).",
        access: Access::Real(
            |s| s.equipotential_spacing,
            |s, v| s.equipotential_spacing = v,
            *slider_range::GRID_SPACING.start(),
            *slider_range::GRID_SPACING.end(),
        ),
        parents: &["equipotentials", "equipotential_rays"],
        shows: grid_on,
    },
    Field {
        key: "equipotential_width",
        name: "equipotential width",
        doc: "The equipotential lines' width in output pixels, 0.5 to 8 (with `equipotentials` or `equipotential_rays`).",
        access: Access::Real(
            |s| s.equipotential_width,
            |s, v| s.equipotential_width = v,
            *slider_range::GRID_WIDTH.start(),
            *slider_range::GRID_WIDTH.end(),
        ),
        parents: &["equipotentials", "equipotential_rays"],
        shows: grid_on,
    },
    Field {
        key: "equipotential_strength",
        name: "equipotential strength",
        doc: "The line color's share on an equipotential line, 0 to 1 (with `equipotentials` or `equipotential_rays`).",
        access: Access::Real(
            |s| s.equipotential_strength,
            |s, v| s.equipotential_strength = v,
            *slider_range::GRID_STRENGTH.start(),
            *slider_range::GRID_STRENGTH.end(),
        ),
        parents: &["equipotentials", "equipotential_rays"],
        shows: grid_on,
    },
    Field {
        key: "equipotential_color",
        name: "equipotential color",
        doc: "The equipotential lines' color, as display-space [r, g, b] (with `equipotentials` or `equipotential_rays`).",
        access: Access::Rgb(|s| s.equipotential_color, |s, v| s.equipotential_color = v),
        parents: &["equipotentials", "equipotential_rays"],
        shows: grid_on,
    },
    // Duotone or Binary: one choice (`palette_mode`), held in the session as two switches. Off is
    // the absence of the key, and never written; Binary wins when both are set, as
    // `chosen_gradient` reads them.
    Field {
        key: "palette_mode",
        name: "palette mode",
        doc: "Duotone or binary in place of the palette: \"duotone\" or \"binary\" (left out: the palette).",
        access: Access::Choice(
            |s| {
                if s.use_binary {
                    "binary"
                } else if s.use_duotone {
                    "duotone"
                } else {
                    "off"
                }
            },
            |s, v| {
                s.use_binary = v == "binary";
                s.use_duotone = v == "duotone";
            },
            || vec!["duotone", "binary"],
        ),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_lo",
        name: "palette colors",
        doc: "Duotone's shadow, Binary's color inside the set, as display-space [r, g, b] (with `palette_mode`).",
        access: Access::Rgb(|s| s.duotone_lo, |s, v| s.duotone_lo = v),
        parents: &["palette_mode"],
        shows: two_color_on,
    },
    Field {
        key: "palette_hi",
        name: "palette colors",
        doc: "Duotone's highlight, Binary's color outside the set, as display-space [r, g, b] (with `palette_mode`).",
        access: Access::Rgb(|s| s.duotone_hi, |s, v| s.duotone_hi = v),
        parents: &["palette_mode"],
        shows: two_color_on,
    },
    Field {
        key: "interior_color",
        name: "inside color",
        doc: "The color of a solid inside, as display-space [r, g, b], and the color `edge_inside` shades the edges toward whatever colors the inside (when the inside is solid or `edge_inside` is on; Duotone and Binary use `palette_lo`).",
        access: Access::Rgb(|s| s.interior_color, |s, v| s.interior_color = v),
        // ⚠Not a child of `edge_inside`: with the edges off that row is never settled, and a
        // solid inside's left-out color would then never reset. Its rule reads the edge rows,
        // which come before it.
        parents: &["method", "interior", "palette_mode"],
        shows: inside_color_used,
    },
    Field {
        key: "normalize_live",
        name: "normalize deep colors",
        doc: "Live view only: Normalize deep colors (method \"smooth\"). An offline render uses `[render]` `normalize`.",
        access: Access::Flag(|s| s.normalize_live, |s, v| s.normalize_live = v),
        parents: &["method"],
        shows: uses_normalize_live,
    },
    Field {
        key: "normalize_fit",
        name: "always fit range",
        doc: "Always fit the palette to the range in view: the escape range for method \"smooth\" (live view only; an offline render uses `[render]` `normalize`), the trap's values for method \"trap\" (on screen for the live view and its exports, each frame's own for a tour render).",
        access: Access::Flag(|s| s.normalize_fit, |s, v| s.normalize_fit = v),
        parents: &["method"],
        shows: uses_fit,
    },
    Field {
        key: "log_scale",
        name: "log color scale",
        doc: "Log color scale wherever the palette is normalized (method \"smooth\" or \"trap\").",
        access: Access::Flag(|s| s.log_palette, |s, v| s.log_palette = v),
        parents: &["method"],
        shows: uses_fit,
    },
    Field {
        key: "transfer",
        name: "color scale",
        doc: "The curve the palette is spread through wherever it is normalized (method \"smooth\" or \"trap\"): linear, sqrt, cbrt, root4, loglog or square; log is written `log_scale = true`, as older files have it (and `transfer = \"log\"` reads as log).",
        access: Access::Choice(|s| s.transfer.as_str(), |s, v| s.transfer = v.to_string(), transfer_keys),
        parents: &["method"],
        shows: uses_fit,
    },
    Field {
        key: "equalize",
        name: "equalize colors",
        doc: "Equalize colors, 0 to 1: the share of histogram coloring mixed into the palette map wherever it is normalized, so each color takes about the same area of the picture (method \"smooth\", and \"trap\" with normalize_fit; 0: the fitted map alone).",
        access: Access::Real(
            |s| s.equalize,
            |s, v| s.equalize = v,
            *slider_range::EQUALIZE.start(),
            *slider_range::EQUALIZE.end(),
        ),
        parents: &["method"],
        shows: uses_fit,
    },
    Field {
        key: "wrap",
        name: "palette wrap",
        doc: "How the palette continues past its end: repeat, mirror (run back the other way) or clamp (the last color held).",
        access: Access::Choice(|s| s.wrap.as_str(), |s, v| s.wrap = v.to_string(), wrap_keys),
        parents: &[],
        shows: always,
    },
    Field {
        key: "steps",
        name: "palette steps",
        doc: "Flat bands each palette cycle is cut into, each the color at its start (0: smooth; at most 64).",
        access: Access::Count(|s| s.steps, |s, v| s.steps = v, 0, fractadyne_core::coloring::MAX_STEPS),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_aa",
        name: "palette anti-aliasing",
        doc: "Anti-alias the palette: where its bands are finer than a pixel, the pixel shows their average color, over a footprint sized by the distance to the set (where the formula has none, by the next pixels' colors).",
        access: Access::Flag(|s| s.palette_aa, |s, v| s.palette_aa = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_brightness",
        name: "palette brightness",
        doc: "The palette's brightness, -1 to 1 (0: as the palette is): its midtones lighter or darker, black and white kept.",
        access: Access::Real(
            |s| s.palette_brightness,
            |s, v| s.palette_brightness = v,
            *slider_range::PALETTE_BRIGHTNESS.start(),
            *slider_range::PALETTE_BRIGHTNESS.end(),
        ),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_contrast",
        name: "palette contrast",
        doc: "The palette's contrast, -1 to 1 (0: as the palette is): its lightness spread from the middle or drawn toward it, black and white kept.",
        access: Access::Real(
            |s| s.palette_contrast,
            |s, v| s.palette_contrast = v,
            *slider_range::PALETTE_CONTRAST.start(),
            *slider_range::PALETTE_CONTRAST.end(),
        ),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_saturation",
        name: "palette saturation",
        doc: "The palette's saturation, 0 to 2 (1: as the palette is; 0: gray), hue and lightness kept.",
        access: Access::Real(
            |s| s.palette_saturation,
            |s, v| s.palette_saturation = v,
            *slider_range::PALETTE_SATURATION.start(),
            *slider_range::PALETTE_SATURATION.end(),
        ),
        parents: &[],
        shows: always,
    },
    Field {
        key: "palette_oklab",
        name: "palette blended in OKLab",
        doc: "Blend in OKLab: the palette's colors blended in OKLab, a perceptual space, rather than between their display (sRGB) values, so each blend steps evenly in lightness and one between two distant colors does not darken or gray in the middle (HSV segments and flat bands as they are).",
        access: Access::Flag(|s| s.palette_oklab, |s, v| s.palette_oklab = v),
        parents: &[],
        shows: always,
    },
    Field {
        key: "julia_linked",
        name: "linked Julia colors",
        doc: "Dual view: color the Julia pane with the set's palette map, one iteration on, so the Julia point z = c shows the color of the set's point c (method \"smooth\").",
        access: Access::Flag(|s| s.julia_linked, |s, v| s.julia_linked = v),
        parents: &["method"],
        shows: escape_count,
    },
];

/// Every key the table writes and reads, in its order. `export.rs`'s reader lists them too
/// (`KNOWN_VIEW_KEYS`, `TYPED_VIEW_KEYS`), and a unit test holds the lists together.
pub(crate) const KEYS: [&str; FIELDS.len()] = {
    let mut k = [""; FIELDS.len()];
    let mut i = 0;
    while i < FIELDS.len() {
        k[i] = FIELDS[i].key;
        i += 1;
    }
    k
};

impl Access {
    /// The setting as a view writes it.
    fn text(&self, s: &ColoringSpec) -> String {
        match *self {
            Access::Flag(get, _) => if get(s) { "1" } else { "0" }.to_string(),
            Access::Real(get, ..) => get(s).to_string(),
            Access::Count(get, ..) => get(s).to_string(),
            Access::Choice(get, ..) => get(s).to_string(),
            Access::Rgb(get, _) => {
                let c = get(s);
                format!("{},{},{}", c[0], c[1], c[2])
            }
        }
    }

    /// Whether `a` and `b` hold different values of this setting.
    fn differs(&self, a: &ColoringSpec, b: &ColoringSpec) -> bool {
        match *self {
            Access::Flag(get, _) => get(a) != get(b),
            Access::Real(get, ..) => get(a) != get(b),
            Access::Count(get, ..) => get(a) != get(b),
            Access::Choice(get, ..) => get(a) != get(b),
            Access::Rgb(get, _) => get(a) != get(b),
        }
    }

    /// Copy this setting from `from` into `to`.
    fn copy(&self, from: &ColoringSpec, to: &mut ColoringSpec) {
        match *self {
            Access::Flag(get, set) => set(to, get(from)),
            Access::Real(get, set, ..) => set(to, get(from)),
            Access::Count(get, set, ..) => set(to, get(from)),
            Access::Choice(get, set, _) => {
                let v = get(from).to_string();
                set(to, &v)
            }
            Access::Rgb(get, set) => set(to, get(from)),
        }
    }

    /// Read `text` into `to`: `Some(true)` when it was usable (clamped into range if it had to
    /// be, and named in `clamped` then), `Some(false)` when it was not (a number that is not
    /// finite is named too, as the cycle's reader does), and the setting is left alone.
    fn read(&self, text: &str, name: &'static str, to: &mut ColoringSpec, clamped: &mut Vec<&'static str>) -> bool {
        match *self {
            Access::Flag(_, set) => match text {
                "1" => {
                    set(to, true);
                    true
                }
                "0" => {
                    set(to, false);
                    true
                }
                _ => false,
            },
            Access::Real(_, set, lo, hi) => match text.parse::<f32>() {
                Ok(x) if x.is_finite() => {
                    let c = x.clamp(lo, hi);
                    if c != x {
                        clamped.push(name);
                    }
                    set(to, c);
                    true
                }
                Ok(_) => {
                    clamped.push(name);
                    false
                }
                Err(_) => false,
            },
            Access::Count(_, set, lo, hi) => match text.parse::<u64>() {
                Ok(n) => {
                    let c = n.clamp(u64::from(lo), u64::from(hi)) as u32;
                    if u64::from(c) != n {
                        clamped.push(name);
                    }
                    set(to, c);
                    true
                }
                Err(_) => false,
            },
            Access::Choice(_, set, choices) => {
                if choices().contains(&text) {
                    set(to, text);
                    true
                } else {
                    false
                }
            }
            Access::Rgb(_, set) => {
                let parts: Vec<Option<f32>> =
                    text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|x| x.is_finite())).collect();
                match parts.as_slice() {
                    [Some(r), Some(g), Some(b)] => {
                        let c = [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
                        if c != [*r, *g, *b] {
                            clamped.push(name);
                        }
                        set(to, c);
                        true
                    }
                    _ => false,
                }
            }
        }
    }
}

/// Every setting of the table from `from` into `to`, and nothing else (the palette, the cycle and
/// the offset travel apart, as `CARRIED_ELSEWHERE` in the tests names them): what a tour keyframe's
/// coloring starts from (`apply_sampled_settings`), whatever palette a keyframe has put on since.
pub(crate) fn copy_table_fields(from: &ColoringSpec, to: &mut ColoringSpec) {
    for f in &FIELDS {
        match f.access {
            Access::Flag(get, set) => set(to, get(from)),
            Access::Real(get, set, ..) => set(to, get(from)),
            Access::Count(get, set, ..) => set(to, get(from)),
            Access::Choice(get, set, _) => set(to, get(from)),
            Access::Rgb(get, set) => set(to, get(from)),
        }
    }
}

/// Read one key of the table into `spec`: `None` when the table has no such key, else whether the
/// value was usable (clamped into range if it had to be, and named in `clamped` then).
pub(crate) fn read_key(spec: &mut ColoringSpec, key: &str, text: &str, clamped: &mut Vec<&'static str>) -> Option<bool> {
    FIELDS.iter().find(|f| f.key == key).map(|f| f.access.read(text, f.name, spec, clamped))
}

/// A TOML value as the text a row reads: a flag from `true`/`false`, a number as written, a choice
/// from a string, three numbers `[r, g, b]` as `r,g,b`. `None` for any other shape.
pub(crate) fn toml_text(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::Boolean(b) => Some(if *b { "1" } else { "0" }.to_string()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(x) => Some(x.to_string()),
        toml::Value::String(t) => Some(t.clone()),
        toml::Value::Array(a) if a.len() == 3 => {
            let n: Vec<String> = a
                .iter()
                .filter_map(|x| match x {
                    toml::Value::Integer(i) => Some(i.to_string()),
                    toml::Value::Float(f) => Some(f.to_string()),
                    _ => None,
                })
                .collect();
            (n.len() == 3).then(|| n.join(","))
        }
        _ => None,
    }
}

impl Field {
    /// Its type as a tour writes it, for the schema.
    pub(crate) fn tour_type(&self) -> String {
        match self.access {
            Access::Flag(..) => "bool".to_string(),
            Access::Real(_, _, lo, _) if lo == f32::MIN => "float".to_string(),
            Access::Real(_, _, lo, hi) => format!("float, {lo} to {hi}"),
            Access::Count(_, _, lo, hi) => format!("int, {lo} to {hi}"),
            // The palettes' ids are too many to list in a table cell (the interior palette, B5).
            Access::Choice(_, _, choices) if choices().iter().copied().eq(fractadyne_color::PRESETS.iter().map(|p| p.id)) => {
                format!("string: a palette id, such as \"{}\"", fractadyne_color::PRESETS[0].id)
            }
            Access::Choice(_, _, choices) => format!("string: {}", choices().join(" \\| ")),
            Access::Rgb(..) => "[r, g, b], 0 to 1".to_string(),
        }
    }

    /// Its default as a tour writes it, for the schema.
    pub(crate) fn tour_default(&self) -> String {
        let d = ColoringSpec::default();
        match self.access {
            Access::Flag(get, _) => get(&d).to_string(),
            // A default no file writes (Duotone or Binary's "off") is the key left out.
            Access::Choice(get, _, choices) => {
                let v = get(&d);
                if choices().contains(&v) { format!("\"{v}\"") } else { "(left out)".to_string() }
            }
            Access::Rgb(get, _) => {
                let c = get(&d);
                format!("[{}, {}, {}]", c[0], c[1], c[2])
            }
            _ => self.access.text(&d),
        }
    }
}

/// The view lines for this coloring: each setting the picture depends on that differs from the
/// default, one `key=value` per line, in the table's order. Empty for the default coloring.
pub(crate) fn view_lines(spec: &ColoringSpec) -> String {
    let d = ColoringSpec::default();
    let mut out = String::new();
    for f in &FIELDS {
        if (f.shows)(spec) && f.access.differs(spec, &d) {
            out.push_str(f.key);
            out.push('=');
            out.push_str(&f.access.text(spec));
            out.push('\n');
        }
    }
    out
}

/// Hold a coloring that did not come from a view — the session file — to the rules a view is read
/// by: each setting the table has that would not be accepted from a view (not finite, out of its
/// range, not one of its choices) is clamped into range, or put back to its default, and named in
/// `fixed`. Review 2026-11-16 (finding 9): the session restore took these as written, so a value a
/// view could never set (a NaN light angle) survived every restart.
pub(crate) fn sanitize(spec: &mut ColoringSpec, fixed: &mut Vec<&'static str>) {
    let d = ColoringSpec::default();
    for f in &FIELDS {
        let text = f.access.text(spec);
        let mut clamped = Vec::new();
        let read = f.access.read(&text, f.name, spec, &mut clamped);
        // A choice whose default is no choice at all (`interior` empty = the method's own) is not
        // "unreadable" when it holds that default.
        if !read && f.access.differs(spec, &d) {
            f.access.copy(&d, spec);
            fixed.push(f.name);
        } else if !clamped.is_empty() {
            fixed.push(f.name);
        }
    }
}

/// Apply a view's coloring keys to `spec`, this session's coloring, by the rules at the top of this
/// module. `get` reads a key (`None` when the file does not have it); `states` says the file states
/// its coloring (it has `cycle=`). A value out of range is clamped and named in `clamped`; an
/// unreadable one keeps the current setting (the view reader's type table reports it with its line).
pub(crate) fn apply_view(spec: &mut ColoringSpec, get: &dyn Fn(&str) -> Option<String>, states: bool, clamped: &mut Vec<&'static str>) {
    let d = ColoringSpec::default();
    // The rows this file set (to its value, or back to the default).
    let mut settled: Vec<&'static str> = Vec::new();
    for f in &FIELDS {
        let read = match get(f.key) {
            Some(text) => f.access.read(&text, f.name, spec, clamped),
            None => {
                let reset = if f.parents.is_empty() {
                    states
                } else {
                    f.parents.iter().all(|p| settled.contains(p)) && (f.shows)(spec)
                };
                if reset {
                    f.access.copy(&d, spec);
                }
                reset
            }
        };
        if read {
            settled.push(f.key);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/coloring_fields/tests.rs"]
mod tests;
