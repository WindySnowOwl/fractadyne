//! The self-test `round-trip` (user, 2026-11-25: "confirm that the drawing settings including all
//! coloring options round trip properly through the paths that export and import them").
//!
//! ⭐**Judged by the picture, not by the view's lines.** The view's writer and reader share one rule
//! for what a picture depends on (`coloring_fields`' `shows`), so a round trip of the lines agrees
//! with itself even when that rule is wrong: with the Orbit trap method and the inside Solid, the
//! trap's shape was left out of every view and the line comparison passed. Here each drawing is
//! rendered, sent out one way and read back in onto a session SCRAMBLED away from it in every
//! setting, and rendered again: the two pictures must match. A setting a way loses shows as the
//! scrambled session's value in the picture.
//!
//! The ways out and back in, each through the app's own writer and reader: the view text itself; a
//! `.fdn` file (Save location, File > Open); the Share text (copied, pasted); a bookmark (through
//! `bookmarks.toml`); an exported image in each format (PNG, JPG, AVIF, GIF, EXR: the view the export
//! embeds, read back by File > Open); and the session (the file a restart, and a farm child, reads:
//! `coloring_from_session` and `effects_from_session`, as start-up runs them). The session way
//! scrambles only the coloring and the masses, the parts of the session this test reads back.
//!
//! ⛔**The masses by their text too** (design/masses.md §15): at a drawing's depth a bit of a mass's
//! setting does not show, and past about 1e16x it is another picture, so every way must bring back the
//! masses' lines (`masses_metadata`) exactly as well as the picture. The scrambled session has other
//! masses, or none, so a way that keeps the ones on screen is seen too.

use super::{frame, SelfCheck};
use crate::{ColorMethod, ExportFormat, FractalKind, InteriorMode, TrapType};
use fractadyne_core::masses::{Falloff, Mass, Masses};
use fractadyne_core::optics::{Element, Optics, Shape, Side};
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The pictures' size: big enough to show every effect, small enough for 400 renders.
const W: u32 = 160;
const H: u32 = 120;

/// A way out and back in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Text,
    Fdn,
    Share,
    Bookmark,
    Image(ExportFormat),
    Session,
}

const WAYS: [Way; 10] = [
    Way::Text,
    Way::Fdn,
    Way::Share,
    Way::Bookmark,
    Way::Image(ExportFormat::Png),
    Way::Image(ExportFormat::Jpeg),
    Way::Image(ExportFormat::Avif),
    Way::Image(ExportFormat::Gif),
    Way::Image(ExportFormat::Exr),
    Way::Session,
];

impl Way {
    fn name(self) -> String {
        match self {
            Way::Text => "view text".into(),
            Way::Fdn => ".fdn file".into(),
            Way::Share => "Share text".into(),
            Way::Bookmark => "bookmark".into(),
            Way::Image(f) => format!("{} image", f.ext()),
            Way::Session => "session".into(),
        }
    }
}

/// One drawing: the family and view, the iterations and anti-aliasing, and the coloring.
struct Drawing {
    name: String,
    fractal: FractalKind,
    julia: Option<(f64, f64)>,
    center: (&'static str, &'static str),
    mag: f64,
    max_iter: u32,
    aa: u32,
    spec: fractadyne_state::ColoringSpec,
    /// The masses (design/masses.md), or none.
    masses: Option<Masses>,
}

/// Two masses whose settings have no short decimal (a pull with a swirl, a push), under 1/r²: what the
/// masses drawing places, and (other ones) what the scrambled session has. With them a one-way line
/// mirror and a spreading lens (design/optics.md step 5) whose numbers have no short decimal either,
/// at strength 0: every way must bring their lines back too, and the picture (the masses' alone) keeps
/// the masses' pipelines.
fn awkward_masses(other: bool) -> Masses {
    let k = if other { 1.5 } else { 1.0 };
    let elements = Optics::new(
        [
            Element {
                shape: Shape::Line {
                    ax: -1.05 * k,
                    ay: 0.1 + 0.2,
                    bx: -0.15,
                    by: 0.95 / k,
                },
                strength: 0.0,
                side: if other { Side::Back } else { Side::Front },
                bounce: 0.0,
            },
            Element {
                shape: Shape::Lens {
                    ax: -0.7,
                    ay: -0.6,
                    bx: -0.7,
                    by: 0.6 * k,
                    focal: -1.0 / 3.0,
                },
                strength: 0.0,
                side: Side::Both,
                bounce: 0.0,
            },
        ],
        if other { 0.5 } else { 0.30000000000000004 },
    );
    Masses::new(
        [
            Mass {
                x: (0.1 + 0.25) * k,
                y: -1.0 / 3.0,
                pull: 0.05 * k,
                swirl: 0.020000000000000004,
                soft: 0.05,
            },
            Mass {
                x: -0.7,
                y: 0.45 / k,
                pull: -0.04,
                swirl: -0.03 * k,
                soft: 0.06000000000000001,
            },
        ],
        if other {
            Falloff::Plane
        } else {
            Falloff::Space
        },
        0.0,
    )
    .with_optics(elements)
}

/// A preset other than `ice` and `ember` (the kitchen sink's palettes), for the scrambled session.
fn other_preset() -> (usize, &'static str) {
    fractadyne_color::PRESETS
        .iter()
        .enumerate()
        .find(|(_, p)| p.id != "ice" && p.id != "ember")
        .map_or((0, ""), |(i, p)| (i, p.id))
}

/// Every coloring setting away from its default; the method, the inside, the palette's mode and the
/// hook are set per drawing.
fn kitchen_sink() -> fractadyne_state::ColoringSpec {
    fractadyne_state::ColoringSpec {
        palette_idx: fractadyne_color::preset_by_id("ice").unwrap_or(1),
        palette_id: "ice".into(),
        cycle: 0.61,
        iter_div: 3,
        offset: 0.33,
        log_palette: false,
        transfer: "sqrt".into(),
        wrap: "mirror".into(),
        steps: 6,
        equalize: 0.5,
        palette_oklab: true,
        normalize_live: false,
        normalize_fit: true,
        light: true,
        light_angle: 1.25,
        light_height: 0.4,
        light_steep: true,
        light_steep_px: 12.0,
        light_highlight: 0.7,
        light_shininess: 96.0,
        light_highlight_color: [0.9, 0.85, 0.6],
        de: true,
        de_strength: 0.7,
        de_width: 2.5,
        edge: true,
        edge_inside: true,
        edge_width: 6.5,
        edge_strength: 0.45,
        edge_curve: "sqrt".into(),
        edge_color: [0.3, 0.2, 0.6],
        equipotentials: true,
        equipotential_spacing: 9.0,
        equipotential_width: 2.25,
        equipotential_strength: 0.8,
        equipotential_color: [0.95, 0.9, 0.2],
        color_method: ColorMethod::Smooth.key().into(),
        stripe_freq: 9.5,
        stripe_tail: true,
        stripe_tail_len: 64,
        orbit_shape: fractadyne_core::coloring::ShapeKind::Swept.key().into(),
        shape_tail: true,
        shape_tail_len: 300,
        trap_type: TrapType::Star.key().into(),
        trap_x: 0.3,
        trap_y: -0.45,
        trap_rotation: 25.0,
        trap_size: 0.6,
        interior_trap: TrapType::Cross.key().into(),
        interior_trap_x: -0.15,
        interior_trap_y: 0.35,
        interior_trap_rotation: -20.0,
        interior_trap_size: 1.5,
        // Shown only by the waves (`drawings`' last two).
        trap_phase: 30.0,
        interior_trap_phase: -45.0,
        trap_pivot_x: 0.25,
        trap_pivot_y: -0.5,
        interior_trap_pivot_x: -1.0,
        interior_trap_pivot_y: 0.5,
        trap_harmonics: 7,
        interior_trap_harmonics: 3,
        trap_sine_harmonics: 3,
        interior_trap_sine_harmonics: 4,
        // Shown only by the vibrating ring (coloring plan §12).
        trap_wave: "running".into(),
        interior_trap_wave: "running".into(),
        trap_lobes: 9,
        interior_trap_lobes: 4,
        trap_amplitude: 0.45,
        interior_trap_amplitude: 0.2,
        // Shown only by the ripples (coloring plan §12).
        trap_rings: 9,
        interior_trap_rings: 2,
        // ...and by the vibrating polygon.
        trap_sides: 6,
        interior_trap_sides: 4,
        trap_edge_mode: 3,
        interior_trap_edge_mode: 2,
        trap_edges: "alternate".into(),
        interior_trap_edges: "in-turn".into(),
        // ...and by the drum: the method's a square plate with a second mode, the inside's round. (A
        // second mode off keeps no numbers, so the other side's, off, has the defaults.)
        trap_mode_m: 5,
        trap_mode_n: 3,
        interior_trap_mode_m: 0,
        interior_trap_mode_n: 4,
        trap_drum: "square".into(),
        interior_trap_drum: "round".into(),
        trap_mode2: true,
        interior_trap_mode2: true,
        trap_mode2_m: 1,
        trap_mode2_n: 4,
        interior_trap_mode2_m: 6,
        interior_trap_mode2_n: 2,
        // Shown only by an outline trap (`drawings`' last): a triangle and a chevron (F4 part 4).
        trap_outline: "M -1 0 L 1 0 L 0 1 L -1 0 M -0.5 -0.8 L 0 -0.4 L 0.5 -0.8".into(),
        trap_outline_name: "triangle.svg".into(),
        // The trap's tail (F4 part 5), in every drawing the trap colors.
        trap_tail: true,
        trap_tail_len: 64,
        // The band texture (E1), in every Smooth drawing.
        band_texture: "stripe".into(),
        band_texture_amount: 3.0,
        band_texture_near: 6.0,
        stat_layer: "triangle".into(),
        stat_layer_blend: "soft-light".into(),
        stat_layer_contrast: 6.0,
        stat_layer_opacity: 0.6,
        stat_bump: "stripe".into(),
        stat_bump_height: 8.0,
        stat_gloss: "triangle".into(),
        stat_gloss_amount: 0.7,
        angle_phase: 1.5,
        binary_decomposition: true,
        binary_decomposition_strength: 0.35,
        equipotential_rays: true,
        custom_palette: vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]],
        custom_palette_flat: true,
        custom_segments: vec![fractadyne_state::PaletteSegment {
            left: 0.0,
            mid: 0.17,
            right: 1.0,
            left_color: [0.1, 0.2, 0.3, 1.0],
            right_color: [0.9, 0.8, 0.7, 0.5],
            blend: 2,
            space: 1,
            blend_params: [0.25, 0.9, 0.75, 0.1],
        }],
        use_custom_palette: true,
        use_duotone: false,
        use_binary: false,
        duotone_lo: [0.1, 0.2, 0.3],
        duotone_hi: [0.9, 0.8, 0.7],
        interior: InteriorMode::Trap.key().into(),
        interior_palette: "ember".into(),
        interior_color: [0.9, 0.2, 0.6],
        interior_fit: true,
        interior_period_shade: "trap".into(),
        interior_period_strength: 0.4,
        palette_aa: false,
        palette_brightness: -0.3,
        palette_contrast: 0.6,
        palette_saturation: 0.5,
        julia_linked: true,
        coloring_hook: String::new(),
        coloring_hook_params: vec![0.75, 0.25, 0.5, 1.0],
    }
}

/// The session every drawing is read back onto: away from the kitchen sink in every setting, and
/// in the method and the inside from `d`'s own.
fn scrambled_for(d: &fractadyne_state::ColoringSpec) -> fractadyne_state::ColoringSpec {
    let (idx, id) = other_preset();
    let distance = ColorMethod::Distance.key();
    fractadyne_state::ColoringSpec {
        palette_idx: idx,
        palette_id: id.into(),
        cycle: 0.2,
        iter_div: 1,
        offset: 0.05,
        log_palette: true,
        transfer: "linear".into(),
        wrap: "clamp".into(),
        steps: 0,
        equalize: 0.0,
        palette_oklab: false,
        normalize_live: true,
        normalize_fit: false,
        light: false,
        light_angle: -0.5,
        light_height: 2.0,
        light_steep: false,
        light_steep_px: 30.0,
        light_highlight: 0.2,
        light_shininess: 20.0,
        light_highlight_color: [0.2, 0.3, 0.4],
        de: false,
        de_strength: 0.3,
        de_width: 1.0,
        edge: false,
        edge_inside: false,
        edge_width: 3.0,
        edge_strength: 0.9,
        edge_curve: "hard".into(),
        edge_color: [0.7, 0.7, 0.1],
        equipotentials: false,
        equipotential_spacing: 20.0,
        equipotential_width: 1.0,
        equipotential_strength: 0.3,
        equipotential_color: [0.1, 0.1, 0.9],
        color_method: if d.color_method == distance { ColorMethod::Fringe.key() } else { distance }.into(),
        stripe_freq: 3.0,
        stripe_tail: false,
        stripe_tail_len: 900,
        orbit_shape: fractadyne_core::coloring::ShapeKind::Area.key().into(),
        shape_tail: false,
        shape_tail_len: 900,
        trap_type: TrapType::Circle.key().into(),
        trap_x: -0.2,
        trap_y: 0.1,
        trap_rotation: -60.0,
        trap_size: 1.8,
        interior_trap: TrapType::Line.key().into(),
        interior_trap_x: 0.2,
        interior_trap_y: -0.3,
        interior_trap_rotation: 45.0,
        interior_trap_size: 0.4,
        trap_phase: -100.0,
        interior_trap_phase: 120.0,
        trap_pivot_x: -0.75,
        trap_pivot_y: 1.25,
        interior_trap_pivot_x: 0.5,
        interior_trap_pivot_y: -0.25,
        trap_harmonics: 11,
        interior_trap_harmonics: 9,
        trap_sine_harmonics: 2,
        interior_trap_sine_harmonics: 6,
        trap_wave: "standing".into(),
        // The drawing's is running: this one differs (the check fails a field the two share).
        interior_trap_wave: "standing".into(),
        trap_lobes: 12,
        interior_trap_lobes: 2,
        trap_amplitude: 0.7,
        interior_trap_amplitude: 0.05,
        trap_rings: 16,
        interior_trap_rings: 5,
        trap_sides: 3,
        interior_trap_sides: 10,
        trap_edge_mode: 5,
        interior_trap_edge_mode: 1,
        trap_edges: "in-turn".into(),
        interior_trap_edges: "together".into(),
        trap_mode_m: 8,
        trap_mode_n: 1,
        interior_trap_mode_m: 2,
        interior_trap_mode_n: 3,
        trap_drum: "round".into(),
        interior_trap_drum: "square".into(),
        trap_mode2: false,
        interior_trap_mode2: false,
        trap_mode2_m: 2,
        trap_mode2_n: 5,
        interior_trap_mode2_m: 2,
        interior_trap_mode2_n: 5,
        trap_outline: "M -0.7 -0.7 L 0.7 -0.7 L 0.7 0.7 L -0.7 0.7 L -0.7 -0.7".into(),
        trap_outline_name: "square.svg".into(),
        trap_tail: false,
        trap_tail_len: 1000,
        band_texture: "triangle".into(),
        band_texture_amount: 0.5,
        band_texture_near: 0.0,
        stat_layer: "stripe".into(),
        stat_layer_blend: "screen".into(),
        stat_layer_contrast: 1.5,
        stat_layer_opacity: 0.4,
        stat_bump: "triangle".into(),
        stat_bump_height: 2.5,
        stat_gloss: "stripe".into(),
        stat_gloss_amount: 0.2,
        angle_phase: -0.75,
        binary_decomposition: false,
        binary_decomposition_strength: 0.9,
        equipotential_rays: false,
        custom_palette: vec![[0.0, 0.2, 0.9, 0.2], [1.0, 0.9, 0.9, 0.1]],
        custom_palette_flat: false,
        custom_segments: vec![fractadyne_state::PaletteSegment {
            left: 0.0,
            mid: 0.5,
            right: 1.0,
            left_color: [0.8, 0.1, 0.1, 1.0],
            right_color: [0.1, 0.1, 0.8, 1.0],
            blend: 0,
            space: 0,
            blend_params: [0.5, 0.5, 0.5, 0.5],
        }],
        use_custom_palette: !d.use_custom_palette,
        use_duotone: !d.use_duotone,
        use_binary: false,
        duotone_lo: [0.5, 0.1, 0.1],
        duotone_hi: [0.1, 0.5, 0.9],
        interior: if d.interior == InteriorMode::Trap.key() { InteriorMode::Solid } else { InteriorMode::Trap }.key().into(),
        interior_palette: String::new(),
        interior_color: [0.1, 0.8, 0.3],
        interior_fit: false,
        interior_period_shade: "multiplier".into(),
        interior_period_strength: 0.7,
        palette_aa: true,
        palette_brightness: 0.2,
        palette_contrast: -0.2,
        palette_saturation: 1.4,
        julia_linked: false,
        coloring_hook: String::new(),
        coloring_hook_params: vec![0.1, 0.9, 0.3, 0.2],
    }
}

/// The drawings: every method with each inside, the palette's four modes in turn (a gradient of
/// its own, Duotone, Binary, a preset); a coloring hook; a Julia view; Burning Ship; a deep view;
/// the waves, where the phase and the harmonics show (each wave outside and inside in turn); and a
/// drawing's outline (F4 part 4), which the view carries itself.
fn drawings() -> Vec<Drawing> {
    let sink = kitchen_sink();
    let overview = ("-0.6", "0");
    let base = |name: String, spec: fractadyne_state::ColoringSpec| Drawing {
        name,
        fractal: FractalKind::Mandelbrot,
        julia: None,
        center: overview,
        mag: 1.0,
        max_iter: 500,
        aa: 2,
        spec,
        masses: None,
    };
    let mut out = Vec::new();
    // Each method with each inside, in a gradient of its own (which shows every value the method
    // draws: Binary, say, shows only which side of a threshold it falls).
    for m in ColorMethod::ALL {
        for inside in InteriorMode::ALL {
            let spec = fractadyne_state::ColoringSpec { color_method: m.key().into(), interior: inside.key().into(), ..sink.clone() };
            out.push(base(format!("{}, inside {}", m.key(), inside.key()), spec));
        }
    }
    // The palette's other modes: Duotone, Binary, a preset.
    for (duo, bin, mode) in [(true, false, "Duotone"), (false, true, "Binary"), (false, false, "a preset")] {
        let spec = fractadyne_state::ColoringSpec { use_custom_palette: false, use_duotone: duo, use_binary: bin, ..sink.clone() };
        out.push(base(format!("smooth, inside trap, {mode}"), spec));
    }
    let hook = fractadyne_gpu::color_hook::EXAMPLES[1].1.replace("\r\n", "\n");
    out.push(base("a coloring hook".into(), fractadyne_state::ColoringSpec { coloring_hook: hook, ..sink.clone() }));
    // A hook that reads a statistic nothing else in the view draws, under plain Smooth: the view must
    // keep that statistic's settings for the hook alone (the stripe's density and tail; the orbit's
    // shape's kind and tail, Mean |z| here, 0.4.0-beta.2).
    let plain_smooth = fractadyne_state::ColoringSpec {
        color_method: ColorMethod::Smooth.key().into(),
        band_texture: "none".into(),
        stat_layer: "none".into(),
        stat_bump: "none".into(),
        stat_gloss: "none".into(),
        ..sink.clone()
    };
    let stripe_hook = "fn custom_color(l: Lanes) -> vec3<f32> {\n    if (l.inside) { return l.color; }\n    return palette(l.stripe * 1.5 + palette_offset());\n}\n";
    out.push(base(
        "a hook that reads the stripe, under plain Smooth".into(),
        fractadyne_state::ColoringSpec {
            coloring_hook: stripe_hook.into(),
            ..plain_smooth.clone()
        },
    ));
    let mean_z = fractadyne_gpu::color_hook::EXAMPLES
        .iter()
        .find(|(n, _)| *n == "mean-z.wgsl")
        .map_or(String::new(), |(_, t)| t.replace("\r\n", "\n"));
    out.push(base(
        "a hook that reads the orbit's shape (Mean |z|), under plain Smooth".into(),
        fractadyne_state::ColoringSpec {
            coloring_hook: mean_z,
            orbit_shape: fractadyne_core::coloring::ShapeKind::Modulus.key().into(),
            ..plain_smooth
        },
    ));
    out.push(Drawing {
        name: "a Julia view".into(),
        julia: Some((-0.8, 0.156)),
        center: ("0", "0"),
        ..base(String::new(), fractadyne_state::ColoringSpec { color_method: ColorMethod::OrbitTrap.key().into(), ..sink.clone() })
    });
    out.push(Drawing {
        name: "Burning Ship, stripes".into(),
        fractal: FractalKind::BurningShip,
        center: ("-0.5", "-0.5"),
        ..base(String::new(), fractadyne_state::ColoringSpec { color_method: ColorMethod::Stripe.key().into(), ..sink.clone() })
    });
    out.push(Drawing {
        name: "the seahorse at 2e3x".into(),
        center: ("-0.743643887037151", "0.131825904205330"),
        mag: 2.0e3,
        max_iter: 2_000,
        ..base(String::new(), sink.clone())
    });
    let waves = |outside: TrapType, inside: TrapType| fractadyne_state::ColoringSpec {
        color_method: ColorMethod::OrbitTrap.key().into(),
        trap_type: outside.key().into(),
        interior_trap: inside.key().into(),
        ..sink.clone()
    };
    out.push(base(
        "the trap a sine wave of 3 harmonics at 30 degrees, the inside's a square wave of 3 at -45".into(),
        waves(TrapType::Sine, TrapType::SquareWave),
    ));
    out.push(base(
        "the trap a square wave of 7 at 30 degrees, the inside's a sine wave of 4 harmonics at -45".into(),
        waves(TrapType::SquareWave, TrapType::Sine),
    ));
    // A drawing's outline (F4 part 4): the view carries the outline's text, and its name.
    out.push(base("the trap a drawing's outline, the inside's a star".into(), waves(TrapType::Outline, TrapType::Star)));
    // Masses (design/masses.md §15): two whose settings have no short decimal, under 1/r². Smooth with
    // a plain inside: the drawing is for the masses, and the kitchen sink's coloring with them compiled
    // the largest pipelines there are, cold on every new build (the group 413 s against 273).
    let plain = fractadyne_state::ColoringSpec {
        color_method: ColorMethod::Smooth.key().into(),
        interior: InteriorMode::Solid.key().into(),
        ..sink.clone()
    };
    out.push(Drawing {
        masses: Some(awkward_masses(false)),
        ..base("two masses, 1/r²".into(), plain.clone())
    });
    // Their motion (design/masses.md §18): the figure eight at a time with no short decimal. Every
    // way must bring back the start, the velocities and the time bit for bit, or the masses stand
    // somewhere else.
    let eight = fractadyne_core::masses::motion::Preset::Eight.setup();
    let t = 0.1 + 0.2 + 7.0;
    let motion = fractadyne_core::masses::motion::Motion {
        t,
        ..*eight.motion()
    };
    out.push(Drawing {
        masses: Some(eight.with_motion(motion)),
        ..base(
            "three masses moving, the figure eight at an awkward time".into(),
            plain,
        )
    });
    out
}

/// The settings that are the same in a drawing and the session it is read back onto, over every
/// drawing: none may be, or a way could lose it unseen.
fn unexercised(all: &[Drawing]) -> Vec<String> {
    let fields = |s: &fractadyne_state::ColoringSpec| match serde_json::to_value(s) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let mut same: Vec<String> = fields(&kitchen_sink()).keys().cloned().collect();
    for d in all {
        let (a, b) = (fields(&d.spec), fields(&scrambled_for(&d.spec)));
        same.retain(|k| a.get(k) == b.get(k));
    }
    same
}

/// A value cut for a message.
fn short(v: &str) -> String {
    if v.chars().count() > 40 {
        format!("{}...", v.chars().take(40).collect::<String>())
    } else {
        v.to_string()
    }
}

impl crate::FractadyneApp {
    /// The view, as it is set, drawn at `W`x`H` (8-bit sRGB).
    fn rt_render(&self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Option<Vec<u8>> {
        let mut vp = Viewport::new(W as f64, H as f64);
        vp.set_center_mag(self.viewport.center_x.clone(), self.viewport.center_y.clone(), self.viewport.magnification());
        vp.precision = self.viewport.precision.max(64);
        let req = self.current_export_request_for(&vp, self.julia_mode);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()
            .map(|r| fractadyne_export::to_srgb8_dithered(&r.pixels, r.width))
    }

    /// Set the session to drawing `d`.
    fn rt_set(&mut self, d: &Drawing) {
        self.dual = false;
        self.fractal = d.fractal;
        self.julia_mode = d.julia.is_some();
        if let Some(c) = d.julia {
            self.julia_c = c;
        }
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = d.max_iter;
        self.render_cfg.aa = d.aa;
        let at = |t: &str| fractadyne_core::parse_bf_prec(t, 128).expect("a drawing's center");
        self.viewport.set_center_mag(at(d.center.0), at(d.center.1), d.mag);
        self.anim.palette_anim = crate::PaletteAnim::Off;
        self.apply_coloring_spec(&d.spec);
        self.effects.light_anim = false;
        self.effects.de_anim = false;
        self.masses = d.masses.clone();
    }

    /// Scramble the session away from drawing `d`: its coloring, and (`whole`) the family, the view,
    /// the iterations and the anti-aliasing too.
    fn rt_scramble(&mut self, d: &Drawing, whole: bool) {
        self.apply_coloring_spec(&scrambled_for(&d.spec));
        if whole {
            self.fractal = if d.fractal == FractalKind::Mandelbrot { FractalKind::Tricorn } else { FractalKind::Mandelbrot };
            self.julia_mode = d.julia.is_none();
            self.julia_c = (0.285, 0.01);
            self.render_cfg.max_iter = d.max_iter + 333;
            self.render_cfg.aa = if d.aa == 1 { 2 } else { 1 };
            let at = |t: &str| fractadyne_core::parse_bf_prec(t, 128).expect("the scrambled center");
            self.viewport.set_center_mag(at("0.25"), at("0.5"), 3.0);
            // Other masses than the drawing's, or none where it has some.
            self.masses = if d.masses.is_some() {
                None
            } else {
                Some(awkward_masses(true))
            };
        }
    }

    /// Out by `way` and back in onto a session scrambled away from `d`: what the import said, if
    /// anything; Err when the way itself failed.
    fn rt_trip(&mut self, d: &Drawing, way: Way, dir: &std::path::Path) -> Result<Option<String>, String> {
        let checked = |app: &mut Self, text: &str, source: &str| -> Result<Option<String>, String> {
            app.load_view_checked(text, source.into()).map(|r| r.note()).ok_or_else(|| "its checksum did not match".to_string())
        };
        match way {
            Way::Text => {
                let t = self.view_metadata();
                self.rt_scramble(d, true);
                Ok(self.load_view_metadata(&t).note())
            }
            Way::Fdn => {
                // As the Share dialog's Save writes this view, and File > Open reads a `.fdn`.
                let p = dir.join("round-trip.fdn");
                let text = crate::export::wrap_view_text(&format!("{}\n", self.view_metadata()));
                fractadyne_state::durable::write_atomic(&p, text.as_bytes()).map_err(|e| e.to_string())?;
                self.rt_scramble(d, true);
                let read = crate::txt_location::read_location_text(&p).map_err(|e| format!("{e:?}"))?;
                checked(self, &read.text, "round-trip.fdn")
            }
            Way::Share => {
                self.rebuild_share_text();
                let t = self.share.text.clone();
                self.rt_scramble(d, true);
                // As Apply reads the box.
                let t = t.trim();
                crate::location_text_verdict(t)?;
                checked(self, t, "Share")
            }
            Way::Bookmark => {
                let file = crate::BookmarkFile {
                    bookmark: vec![crate::Bookmark { name: "round trip".into(), meta: self.view_metadata(), thumb: String::new() }],
                };
                let text = toml::to_string_pretty(&file).map_err(|e| e.to_string())?;
                self.rt_scramble(d, true);
                let back: crate::BookmarkFile = toml::from_str(&text).map_err(|e| e.to_string())?;
                let meta = back.bookmark.into_iter().next().map(|b| b.meta).ok_or("the bookmark did not come back")?;
                Ok(self.load_view_metadata(&meta).note())
            }
            Way::Image(format) => {
                // The view an export of the view on screen embeds, in a small picture of the format.
                let p = dir.join(format!("round-trip.{}", format.ext()));
                let meta = self.export_meta_live().main;
                let enc = crate::export::ExportEncoding { format, ..self.export_encoding() };
                enc.write(&p, 8, 8, &[0.5f32; 8 * 8 * 4], &meta).map_err(|e| e.to_string())?;
                self.rt_scramble(d, true);
                let read = match format {
                    ExportFormat::Png => fractadyne_export::read_png_metadata(&p),
                    ExportFormat::Jpeg => fractadyne_export::read_jpeg_metadata(&p),
                    ExportFormat::Avif => fractadyne_export::read_avif_metadata(&p),
                    ExportFormat::Gif => fractadyne_export::read_gif_metadata(&p),
                    ExportFormat::Exr => fractadyne_export::read_exr_metadata(&p),
                };
                let m = read.map_err(|e| e.to_string())?.ok_or("the file came back without a view")?;
                if !crate::export::looks_like_a_view(&m) {
                    return Err("the file's text is not a view".into());
                }
                checked(self, &m, &format!("round-trip.{}", format.ext()))
            }
            Way::Session => {
                // As the autosave writes the coloring and the masses, and start-up reads them back.
                let s = fractadyne_state::SessionState {
                    coloring: self.coloring_spec(),
                    light_anim: self.effects.light_anim,
                    de_anim: self.effects.de_anim,
                    coloring_hook_path: String::new(),
                    masses: self
                        .masses
                        .as_ref()
                        .map(crate::masses_text::lines)
                        .unwrap_or_default(),
                    ..Default::default()
                };
                let text = toml::to_string_pretty(&s).map_err(|e| e.to_string())?;
                self.rt_scramble(d, false);
                // The masses too, which the session keeps (design/masses.md §15).
                self.masses = if d.masses.is_some() {
                    None
                } else {
                    Some(awkward_masses(true))
                };
                let (mut back, load) = fractadyne_state::parse_with_status(&text);
                if load != fractadyne_state::StateLoad::Ok {
                    return Err(format!("the session read back as {load:?}"));
                }
                let fixed = crate::session_sanitize::sanitize(&mut back);
                self.coloring = crate::coloring_from_session(&back, &[]);
                self.effects = crate::effects_from_session(&back);
                self.restore_session_hook(&back.coloring.coloring_hook, &back.coloring.coloring_hook_params, &back.coloring_hook_path);
                if self.coloring.custom_segments.is_empty() && !self.coloring.custom_palette.is_empty() {
                    self.rebuild_segments_from_palette();
                }
                // As start-up reads them (`masses_text::read_text`): none when the text has none.
                self.masses = crate::masses_text::read_text(&back.masses).masses;
                Ok((!fixed.is_empty()).then(|| format!("start-up's sanitize changed {fixed:?}")))
            }
        }
    }

    /// What of the drawing is set now, to compare before and after a way: the coloring field by field
    /// (as a view of it, `coloring_spec`), and the family, the view, the iterations and the AA.
    fn rt_state(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = match serde_json::to_value(self.coloring_spec()) {
            Ok(serde_json::Value::Object(m)) => m.into_iter().map(|(k, v)| (k, v.to_string())).collect(),
            _ => Vec::new(),
        };
        out.push(("fractal".into(), format!("{:?}", self.fractal)));
        out.push(("julia".into(), format!("{} {:?}", self.julia_mode, self.julia_c)));
        out.push(("center".into(), format!("{} {}", fractadyne_core::to_decimal_string(&self.viewport.center_x), fractadyne_core::to_decimal_string(&self.viewport.center_y))));
        out.push(("magnification".into(), format!("{:.6e}", self.viewport.magnification())));
        out.push(("max_iter".into(), format!("{} auto {}", self.render_cfg.max_iter, self.render_cfg.auto_iter)));
        out.push(("aa".into(), self.render_cfg.aa.to_string()));
        out.push(("masses".into(), self.masses_metadata()));
        out
    }

    /// After a way brought `a`'s drawing back different: the coloring settings that, put back to what
    /// they were (`before`) one at a time, restore the picture (within 0.01 levels), each with how
    /// close it came. The session is left as the way left it.
    // `before` holds each value as its JSON text; the current one is rendered the same way to compare.
    #[allow(clippy::cmp_owned)]
    fn rt_culprits(&mut self, before: &[(String, String)], a: &[u8], device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<String> {
        let got = self.coloring_spec();
        let Ok(serde_json::Value::Object(now)) = serde_json::to_value(&got) else { return Vec::new() };
        let mut out = Vec::new();
        for (k, v) in before {
            let Some(cur) = now.get(k) else { continue };
            if cur.to_string() == *v {
                continue;
            }
            let Ok(was) = serde_json::from_str::<serde_json::Value>(v) else { continue };
            let mut m = now.clone();
            m.insert(k.clone(), was);
            let Ok(spec) = serde_json::from_value::<fractadyne_state::ColoringSpec>(serde_json::Value::Object(m)) else { continue };
            self.apply_coloring_spec(&spec);
            if let Some(b) = self.rt_render(device, queue) {
                let dist = frame::distance(a, &b);
                if dist <= 0.01 {
                    out.push(format!("{k} ({dist:.3})"));
                }
            }
        }
        self.apply_coloring_spec(&got);
        out
    }

    /// The checks: one per way, over every drawing, and the coverage of the scramble.
    pub(super) fn round_trip_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let was = (self.coloring_spec(), self.fractal, self.julia_mode, self.julia_c, self.viewport.clone(), self.dual);
        let was_masses = self.masses.clone();
        let was_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa);
        let dir = std::env::temp_dir().join(format!("fractadyne-round-trip-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let all = drawings();
        let mut checks = Vec::new();
        let same = unexercised(&all);
        checks.push(SelfCheck {
            category: "View format",
            name: "round trip: every coloring setting differs between a drawing and the session it is read onto".into(),
            params: format!("{} drawings; the kitchen sink and the scrambled session, field by field", all.len()),
            result: if same.is_empty() { "every setting differs in some drawing".into() } else { format!("never different: {}", same.join(", ")) },
            threshold: "none the same in every drawing (else a way could lose it unseen)",
            pass: same.is_empty(),
        });
        // Each drawing's own picture, and that the scramble changes it (else the trips see nothing).
        let mut base: Vec<Option<Vec<u8>>> = Vec::new();
        let mut vacuous: Vec<String> = Vec::new();
        for d in &all {
            self.rt_set(d);
            let a = self.rt_render(device, queue);
            self.rt_scramble(d, false);
            let s = self.rt_render(device, queue);
            match (&a, &s) {
                (Some(a), Some(s)) if frame::distance(a, s) >= 2.0 && frame::coherent(a) => {}
                (Some(a), Some(s)) => vacuous.push(format!("{} (the scramble moved it {:.2})", d.name, frame::distance(a, s))),
                _ => vacuous.push(format!("{} (did not render)", d.name)),
            }
            base.push(a);
        }
        checks.push(SelfCheck {
            category: "View format",
            name: "round trip: each drawing renders, and the scrambled coloring changes it".into(),
            params: format!("{} drawings at {W}x{H}", all.len()),
            result: if vacuous.is_empty() { "all".into() } else { vacuous.join("; ") },
            threshold: "every drawing coherent, and >= 2 levels from its scrambled coloring",
            pass: vacuous.is_empty(),
        });
        for way in WAYS {
            let mut bad: Vec<String> = Vec::new();
            let mut worst = 0.0f64;
            for (d, a) in all.iter().zip(&base) {
                self.rt_set(d);
                let before = self.rt_state();
                match self.rt_trip(d, way, &dir) {
                    Err(e) => bad.push(format!("{}: {e}", d.name)),
                    Ok(note) => {
                        if let Some(n) = note {
                            bad.push(format!("{}: the import said {n:?}", d.name));
                        }
                        // The masses by their text: every bit (design/masses.md §15).
                        let was = before
                            .iter()
                            .find(|(k, _)| k == "masses")
                            .map_or("", |(_, v)| v.as_str());
                        let now = self.masses_metadata();
                        if now != was {
                            bad.push(format!(
                                "{}: the masses came back {:?} where they were {:?}",
                                d.name,
                                now.trim(),
                                was.trim()
                            ));
                        }
                        match (a, self.rt_render(device, queue)) {
                            (Some(a), Some(b)) => {
                                let dist = frame::distance(a, &b);
                                worst = worst.max(dist);
                                if dist > 0.01 {
                                    let after = self.rt_state();
                                    let moved: Vec<String> = before
                                        .iter()
                                        .filter(|(k, v)| after.iter().find(|(k2, _)| k2 == k).is_none_or(|(_, v2)| v2 != v))
                                        .map(|(k, v)| {
                                            let now = after.iter().find(|(k2, _)| k2 == k).map_or("(gone)", |(_, v2)| v2.as_str());
                                            format!("{k} {} -> {}", short(v), short(now))
                                        })
                                        .collect();
                                    let culprits = self.rt_culprits(&before, a, device, queue);
                                    bad.push(format!(
                                        "{}: the picture came back {dist:.2} levels off; {}; changed: {}",
                                        d.name,
                                        if culprits.is_empty() { "no one coloring setting put back restores it".into() } else { format!("put back, these restore it: {}", culprits.join(", ")) },
                                        if moved.is_empty() { "nothing this test reads".into() } else { moved.join(", ") }
                                    ));
                                }
                            }
                            _ => bad.push(format!("{}: did not render", d.name)),
                        }
                    }
                }
            }
            checks.push(SelfCheck {
                category: "View format",
                name: format!("round trip through the {}: every drawing comes back the same", way.name()),
                params: format!("{} drawings, read back onto a scrambled session, {W}x{H}", all.len()),
                result: if bad.is_empty() { format!("all the same (worst meanΔ {worst:.4})") } else { bad.join("; ") },
                threshold: "every drawing's picture within 0.01 levels, and nothing said on import",
                pass: bad.is_empty(),
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
        self.apply_coloring_spec(&was.0);
        (self.fractal, self.julia_mode, self.julia_c, self.viewport, self.dual) = (was.1, was.2, was.3, was.4, was.5);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa) = was_cfg;
        self.masses = was_masses;
        checks
    }
}

impl crate::FractadyneApp {
    // ---- round-trip: every drawing and its coloring out and back in by every way (2026-11-25) ----
    // Judged by the picture after each way, read back onto a session scrambled away from it in
    // every setting (`round_trip`).
    pub(super) fn group_round_trip(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.round_trip_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
