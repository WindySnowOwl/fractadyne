//! Coloring state: `ColoringConfig`, the method and trap helpers, the session mapping, palettes, LUTs and palette animation.

use super::*;

/// Palette cycles a period of the basins' count (coloring plan D4): the prototype's rate, a few
/// bands of the inside palette across each pool.
pub(crate) const BASIN_CYCLE: f32 = 0.35;
/// Palette cycles per doubling of the inside's distance to its edge (coloring plan G1, §13): one
/// sweep of the inside palette over 8 doublings, from a component's edge (about 1 pixel) toward its
/// middle (2^7 pixels in the cardioid at the overview), as the prototype's log ramp.
pub(crate) const DISTANCE_CYCLE: f32 = 0.125;
/// The early stop's cycle point and radius (coloring plan D4 point 3) for the Julia constant and
/// degree it was found for (`FractadyneApp::cycle_stop_cache`).
pub(crate) type CycleStopEntry = ((u64, u64, u32), Option<[f64; 3]>);

/// A coloring method's or trap shape's name in the language in use. The words are the app's; the
/// table (`fractadyne_core::coloring`) has only the keys.
pub(crate) trait ColoringLabel {
    fn label(self) -> String;
}

impl ColoringLabel for ColorMethod {
    fn label(self) -> String {
        match self {
            ColorMethod::Smooth => tr!(color_method_smooth),
            ColorMethod::Stripe => tr!(color_method_stripe),
            ColorMethod::TriangleIneq => tr!(color_method_triangle),
            ColorMethod::OrbitTrap => tr!(color_method_trap),
            ColorMethod::Distance => tr!(color_method_distance),
            ColorMethod::Fringe => tr!(color_method_fringe),
            ColorMethod::Decomposition => tr!(color_method_decomposition),
            ColorMethod::OrbitShape => tr!(color_method_orbit_shape),
        }
    }
}

impl ColoringLabel for TrapType {
    fn label(self) -> String {
        match self {
            TrapType::Point => tr!(trap_point),
            TrapType::Cross => tr!(trap_cross),
            TrapType::Circle => tr!(trap_circle),
            TrapType::Line => tr!(trap_line),
            TrapType::Square => tr!(trap_square),
            TrapType::Hexagon => tr!(trap_hexagon),
            TrapType::Star => tr!(trap_star),
            TrapType::Sine => tr!(trap_sine),
            TrapType::SCurve => tr!(trap_s_curve),
            TrapType::Sinc => tr!(trap_sinc),
            TrapType::SquareWave => tr!(trap_square_wave),
            TrapType::Outline => tr!(trap_outline),
            TrapType::RingWave => tr!(trap_ring_wave),
            TrapType::Ripples => tr!(trap_ripples),
            TrapType::PolygonWave => tr!(trap_polygon_wave),
            TrapType::Drum => tr!(trap_drum),
        }
    }
}

impl ColoringLabel for fractadyne_core::coloring::ShapeKind {
    fn label(self) -> String {
        use fractadyne_core::coloring::ShapeKind;
        match self {
            ShapeKind::Spike => tr!(orbit_shape_spike),
            ShapeKind::Swirl => tr!(orbit_shape_swirl),
            ShapeKind::Area => tr!(orbit_shape_area),
            ShapeKind::Swept => tr!(orbit_shape_swept),
            ShapeKind::Modulus => tr!(orbit_shape_modulus),
            ShapeKind::Step => tr!(orbit_shape_step),
            ShapeKind::Path => tr!(orbit_shape_path),
        }
    }
}

/// The ranges of the coloring panel's sliders, shared by the panel and the command line
/// (`apply_cli_render`), so a value one accepts the other can show. Each flag's help entry states
/// its range, pinned by a unit test.
pub(crate) mod slider_range {
    use std::ops::RangeInclusive;
    /// Cycle (`--cycle`).
    pub(crate) const CYCLE: RangeInclusive<f32> = 0.0..=1.0;
    /// Offset (`--offset`).
    pub(crate) const OFFSET: RangeInclusive<f32> = 0.0..=1.0;
    /// Relief (`--light-height`).
    pub(crate) const LIGHT_HEIGHT: RangeInclusive<f32> = 0.2..=4.0;
    /// The relief light's angle, degrees counterclockwise from the right (a whole turn).
    pub(crate) const LIGHT_ANGLE: RangeInclusive<f32> = 0.0..=360.0;
    /// Glow (`--glow-strength`).
    pub(crate) const GLOW_STRENGTH: RangeInclusive<f32> = 0.0..=1.0;
    /// Band width (`--glow-width`).
    pub(crate) const GLOW_WIDTH: RangeInclusive<f32> = 0.15..=4.0;
    /// Edge shading's width in output pixels and its strength (`--edge-width`, `--edge-strength`).
    pub(crate) const EDGE_WIDTH: RangeInclusive<f32> = 0.25..=32.0;
    pub(crate) const EDGE_STRENGTH: RangeInclusive<f32> = 0.0..=1.0;
    /// The equipotential lines' spacing and width in output pixels, and their strength
    /// (`--equipotential-spacing`, `--equipotential-width`, `--equipotential-strength`).
    pub(crate) const GRID_SPACING: RangeInclusive<f32> = 4.0..=64.0;
    pub(crate) const GRID_WIDTH: RangeInclusive<f32> = 0.5..=8.0;
    pub(crate) const GRID_STRENGTH: RangeInclusive<f32> = 0.0..=1.0;
    /// The relief's surface (coloring plan C5): how many output pixels from the set it is at 45
    /// degrees, the highlight's strength and its shininess (`--light-steep-px`, `--light-highlight`,
    /// `--light-shininess`).
    pub(crate) const RELIEF_STEEP_PX: RangeInclusive<f32> = 1.0..=256.0;
    pub(crate) const RELIEF_HIGHLIGHT: RangeInclusive<f32> = 0.0..=1.0;
    pub(crate) const RELIEF_SHININESS: RangeInclusive<f32> = 4.0..=512.0;
    /// Stripe density (`--stripe-freq`).
    pub(crate) const STRIPE_FREQ: RangeInclusive<f32> = 1.0..=24.0;
    /// The orbit trap's center (each coordinate), turn in degrees and size (`--trap-center`,
    /// `--trap-rotation`, `--trap-size`; coloring plan F4). The size's slider is logarithmic.
    pub(crate) const TRAP_CENTER: RangeInclusive<f32> = -4.0..=4.0;
    /// A trap's pivot, an offset from its center ([`fractadyne_core::coloring::TrapPlace::pivot`]).
    pub(crate) const TRAP_PIVOT: RangeInclusive<f32> = -4.0..=4.0;
    pub(crate) const TRAP_ROTATION: RangeInclusive<f32> = -180.0..=180.0;
    /// The waves' phase, degrees: a full wave.
    pub(crate) const TRAP_PHASE: RangeInclusive<f32> = -180.0..=180.0;
    /// The square wave's harmonics (`--trap-harmonics`).
    pub(crate) const TRAP_HARMONICS: RangeInclusive<u32> = fractadyne_core::coloring::HARMONICS_MIN..=fractadyne_core::coloring::HARMONICS_MAX;
    /// The vibrating ring's lobes and amplitude (`--trap-lobes`, `--trap-amplitude`; coloring plan §12).
    pub(crate) const TRAP_LOBES: RangeInclusive<u32> =
        fractadyne_core::coloring::RING_LOBES_MIN..=fractadyne_core::coloring::RING_LOBES_MAX;
    pub(crate) const TRAP_AMPLITUDE: RangeInclusive<f32> =
        0.0..=fractadyne_core::coloring::WAVE_AMPLITUDE_MAX;
    /// The ripples' rings within the trap's size (`--trap-rings`).
    pub(crate) const TRAP_RINGS: RangeInclusive<u32> =
        fractadyne_core::coloring::RIPPLE_RINGS_MIN..=fractadyne_core::coloring::RIPPLE_RINGS_MAX;
    /// The vibrating polygon's sides and edge mode (`--trap-sides`, `--trap-edge-mode`).
    pub(crate) const TRAP_SIDES: RangeInclusive<u32> =
        fractadyne_core::coloring::POLYGON_SIDES_MIN..=fractadyne_core::coloring::POLYGON_SIDES_MAX;
    pub(crate) const TRAP_EDGE_MODE: RangeInclusive<u32> =
        fractadyne_core::coloring::EDGE_MODE_MIN..=fractadyne_core::coloring::EDGE_MODE_MAX;
    /// The round drum's mode (m, n): its diameters and its circles (`--trap-mode M,N`).
    pub(crate) const TRAP_DRUM_M: RangeInclusive<u32> =
        fractadyne_core::coloring::DRUM_M_MIN..=fractadyne_core::coloring::DRUM_M_MAX;
    pub(crate) const TRAP_DRUM_N: RangeInclusive<u32> =
        fractadyne_core::coloring::DRUM_N_MIN..=fractadyne_core::coloring::DRUM_N_MAX;
    /// The square plate's m and n, its first mode's and its second's.
    pub(crate) const TRAP_PLATE_MODE: RangeInclusive<u32> =
        0..=fractadyne_core::coloring::PLATE_MODE_MAX;
    pub(crate) const TRAP_SIZE: RangeInclusive<f32> = 0.01..=10.0;
    /// The palette's brightness, contrast and saturation (`--palette-brightness`, ...;
    /// `fractadyne_color::adjust`).
    pub(crate) const PALETTE_BRIGHTNESS: RangeInclusive<f32> = fractadyne_color::adjust::BRIGHTNESS_RANGE;
    pub(crate) const PALETTE_CONTRAST: RangeInclusive<f32> = fractadyne_color::adjust::CONTRAST_RANGE;
    pub(crate) const PALETTE_SATURATION: RangeInclusive<f32> = fractadyne_color::adjust::SATURATION_RANGE;
    /// The stripe tail's length in iterations: what `--stripe-tail` and a view file accept. The
    /// panel's slider stops at 1024; past that only the command line goes.
    pub(crate) const STRIPE_TAIL_LEN: RangeInclusive<u32> = 4..=1 << 20;
    /// The trap's tail in iterations (F4 part 5): what `--trap-tail` and a view file accept; the
    /// panel's slider is [`TRAP_TAIL_PANEL`].
    pub(crate) const TRAP_TAIL_LEN: RangeInclusive<u32> =
        fractadyne_core::coloring::TRAP_TAIL_MIN..=fractadyne_core::coloring::TRAP_TAIL_MAX;
    pub(crate) const TRAP_TAIL_PANEL: RangeInclusive<u32> = 4..=16_384;
    /// The band texture's strength (coloring plan E1), palette cycles per unit of its statistic.
    pub(crate) const BAND_TEXTURE_AMOUNT: RangeInclusive<f32> = 0.0..=fractadyne_core::coloring::BAND_TEXTURE_AMOUNT_MAX;
    /// The band texture only near the set (E2): output pixels, 0 everywhere.
    pub(crate) const BAND_TEXTURE_NEAR: RangeInclusive<f32> = 0.0..=64.0;
    /// The statistic layer's contrast and opacity (coloring plan E3).
    pub(crate) const STAT_LAYER_CONTRAST: RangeInclusive<f32> = 0.0..=fractadyne_core::coloring::LAYER_CONTRAST_MAX;
    pub(crate) const STAT_LAYER_OPACITY: RangeInclusive<f32> = 0.0..=1.0;
    /// The statistic bump's height (coloring plan E4), output pixels per unit of its gray.
    pub(crate) const STAT_BUMP_HEIGHT: RangeInclusive<f32> = 0.0..=fractadyne_core::coloring::BUMP_HEIGHT_MAX;
    /// The gloss's amount (coloring plan E5): 0 the highlight whole, 1 the statistic's gray.
    pub(crate) const STAT_GLOSS_AMOUNT: RangeInclusive<f32> = 0.0..=1.0;
    /// Angle phase in palette cycles a turn (`--angle-phase`) and Binary decomposition's strength
    /// (`--binary-decomposition-strength`); coloring plan D1.
    pub(crate) const ANGLE_PHASE: RangeInclusive<f32> =
        -fractadyne_core::coloring::ANGLE_PHASE_MAX..=fractadyne_core::coloring::ANGLE_PHASE_MAX;
    pub(crate) const BINARY_STRENGTH: RangeInclusive<f32> = 0.0..=1.0;
    /// How much the period's shading darkens its colors inside (`--interior-period-strength`,
    /// coloring plan D3).
    pub(crate) const PERIOD_STRENGTH: RangeInclusive<f32> = 0.0..=1.0;
    /// Equalize colors' share of histogram coloring (`--equalize`, coloring plan C6).
    pub(crate) const EQUALIZE: RangeInclusive<f32> = 0.0..=1.0;
}

/// The largest step the trap phase animation takes at once, degrees: a view slower than this allows
/// turns slower than the Speed slider asks, never in jumps.
pub(crate) const TRAP_PHASE_STEP_MAX: f64 = 12.0;
/// How long the trap phase animation waits for a finished picture before stepping anyway, seconds:
/// a view that never finishes one (it never settles) still turns.
pub(crate) const TRAP_PHASE_WAIT_MAX: f64 = 4.0;

/// The trap phase animation's next step, degrees, or `None` to wait (user 2026-11-25: "it seems to
/// be blocky"): once the picture of the phase in force is finished (`ready`), or after
/// [`TRAP_PHASE_WAIT_MAX`] seconds without one, the turn the Speed slider's rate (cycles a second)
/// asks for over the `since` seconds since the last step, at most [`TRAP_PHASE_STEP_MAX`].
pub(crate) fn trap_phase_step(ready: bool, since: f64, speed: f32) -> Option<f32> {
    if !(speed > 0.0 && since.is_finite() && since >= 0.0) {
        return None;
    }
    if !ready && since < TRAP_PHASE_WAIT_MAX {
        return None;
    }
    Some((360.0 * f64::from(speed) * since).min(TRAP_PHASE_STEP_MAX) as f32)
}

/// Equalize colors' share as a spec or a file states it (C6): inside 0..=1, and 0 for a value that
/// is not a number.
pub(crate) fn equalize_of(v: f32) -> f32 {
    if v.is_finite() { v.clamp(*slider_range::EQUALIZE.start(), *slider_range::EQUALIZE.end()) } else { 0.0 }
}

/// The trap's placement a spec carries (coloring plan F4), clamped into the panel's ranges; an
/// unreadable number takes its default.
pub(crate) fn trap_place_of(s: &fractadyne_state::ColoringSpec) -> TrapPlace {
    TrapPlace {
        pivot: trap_pivot_from(s.trap_pivot_x, s.trap_pivot_y),
        waves: trap_waves_from(WaveSpec {
            wave: &s.trap_wave,
            lobes: s.trap_lobes,
            amplitude: s.trap_amplitude,
            rings: s.trap_rings,
            sides: s.trap_sides,
            edge_mode: s.trap_edge_mode,
            edges: &s.trap_edges,
            mode: [s.trap_mode_m, s.trap_mode_n],
            drum: &s.trap_drum,
            mode2: s.trap_mode2.then_some([s.trap_mode2_m, s.trap_mode2_n]),
        }),
        ..trap_place_from(
            s.trap_x,
            s.trap_y,
            s.trap_rotation,
            s.trap_size,
            s.trap_phase,
            [s.trap_harmonics, s.trap_sine_harmonics],
        )
    }
}

/// A pivot a spec carries ([`TrapPlace::pivot`]), clamped into the panel's range; an unreadable number
/// takes 0.
pub(crate) fn trap_pivot_from(x: f32, y: f32) -> [f32; 2] {
    let r = slider_range::TRAP_PIVOT;
    let c = |v: f32| {
        if v.is_finite() {
            v.clamp(*r.start(), *r.end())
        } else {
            0.0
        }
    };
    [c(x), c(y)]
}

/// The inside's own trap's placement a spec carries, as [`trap_place_of`].
pub(crate) fn interior_trap_place_of(s: &fractadyne_state::ColoringSpec) -> TrapPlace {
    TrapPlace {
        pivot: trap_pivot_from(s.interior_trap_pivot_x, s.interior_trap_pivot_y),
        waves: trap_waves_from(WaveSpec {
            wave: &s.interior_trap_wave,
            lobes: s.interior_trap_lobes,
            amplitude: s.interior_trap_amplitude,
            rings: s.interior_trap_rings,
            sides: s.interior_trap_sides,
            edge_mode: s.interior_trap_edge_mode,
            edges: &s.interior_trap_edges,
            mode: [s.interior_trap_mode_m, s.interior_trap_mode_n],
            drum: &s.interior_trap_drum,
            mode2: s
                .interior_trap_mode2
                .then_some([s.interior_trap_mode2_m, s.interior_trap_mode2_n]),
        }),
        ..trap_place_from(
            s.interior_trap_x,
            s.interior_trap_y,
            s.interior_trap_rotation,
            s.interior_trap_size,
            s.interior_trap_phase,
            [s.interior_trap_harmonics, s.interior_trap_sine_harmonics],
        )
    }
}

/// `counts`: the square wave's harmonics and the sine wave's overlaid ones.
fn trap_place_from(x: f32, y: f32, rotation: f32, size: f32, phase: f32, counts: [u32; 2]) -> TrapPlace {
    let clamp = |v: f32, r: std::ops::RangeInclusive<f32>, d: f32| if v.is_finite() { v.clamp(*r.start(), *r.end()) } else { d };
    TrapPlace {
        center: [clamp(x, slider_range::TRAP_CENTER, 0.0), clamp(y, slider_range::TRAP_CENTER, 0.0)],
        rotation: clamp(rotation, slider_range::TRAP_ROTATION, 0.0),
        size: clamp(size, slider_range::TRAP_SIZE, 1.0),
        phase: if phase.is_finite() { fractadyne_core::coloring::wrap_degrees(phase) } else { 0.0 },
        harmonics: counts[0].clamp(*slider_range::TRAP_HARMONICS.start(), *slider_range::TRAP_HARMONICS.end()),
        sine_harmonics: counts[1].clamp(*slider_range::TRAP_HARMONICS.start(), *slider_range::TRAP_HARMONICS.end()),
        pivot: [0.0, 0.0],
        waves: fractadyne_core::coloring::TrapWaves::DEFAULT,
    }
}

/// `waves` with the vibrating ring's options given after `prefix` (`--trap` or `--interior-trap`):
/// `-wave standing|running`, `-lobes N` (2 to 24) and `-amplitude A` (0 to 0.9), each clamped into its
/// range; an unreadable value is fatal, as every option's is (`arg_parse`).
pub(crate) fn cli_trap_waves<'a>(
    val: &impl Fn(&str) -> Option<&'a String>,
    prefix: &str,
    waves: fractadyne_core::coloring::TrapWaves,
) -> fractadyne_core::coloring::TrapWaves {
    use fractadyne_core::coloring as c;
    let mut w = waves;
    let flag = |s: &str| format!("{prefix}-{s}");
    if let Some(v) = val(&flag("wave")) {
        w.wave = match v.trim() {
            "standing" => c::RingWave::Standing,
            "running" => c::RingWave::Running,
            _ => {
                eprintln!(
                    "fractadyne: {}: cannot read \"{v}\" as standing or running.",
                    flag("wave")
                );
                crate::exit(2)
            }
        };
    }
    if let Some(n) =
        val(&flag("lobes")).map(|s| arg_parse::<u32>(&flag("lobes"), s, "a whole number, 2 to 24"))
    {
        w.lobes = n.clamp(c::RING_LOBES_MIN, c::RING_LOBES_MAX);
    }
    if let Some(a) = val(&flag("amplitude"))
        .map(|s| arg_parse::<f32>(&flag("amplitude"), s, "a number, 0 to 0.9"))
    {
        w.amplitude = if a.is_finite() {
            a.clamp(0.0, c::WAVE_AMPLITUDE_MAX)
        } else {
            c::TrapWaves::DEFAULT.amplitude
        };
    }
    // The ripples' rings (coloring plan §12).
    if let Some(n) =
        val(&flag("rings")).map(|s| arg_parse::<u32>(&flag("rings"), s, "a whole number, 1 to 32"))
    {
        w.rings = n.clamp(c::RIPPLE_RINGS_MIN, c::RIPPLE_RINGS_MAX);
    }
    // The vibrating polygon's sides, edge mode and edges' motion (coloring plan §12).
    if let Some(n) =
        val(&flag("sides")).map(|s| arg_parse::<u32>(&flag("sides"), s, "a whole number, 3 to 12"))
    {
        w.sides = n.clamp(c::POLYGON_SIDES_MIN, c::POLYGON_SIDES_MAX);
    }
    if let Some(n) = val(&flag("edge-mode"))
        .map(|s| arg_parse::<u32>(&flag("edge-mode"), s, "a whole number, 1 to 8"))
    {
        w.edge_mode = n.clamp(c::EDGE_MODE_MIN, c::EDGE_MODE_MAX);
    }
    if let Some(v) = val(&flag("edges")) {
        w.edges = c::EdgeMotion::parse_key(v).unwrap_or_else(|| {
            eprintln!(
                "fractadyne: {}: cannot read \"{v}\" as together, alternate or in-turn.",
                flag("edges")
            );
            crate::exit(2)
        });
    }
    // The drum (coloring plan §12): its outline, its mode M,N and the square plate's second mode. The
    // numbers are held to 0 to 8 here; the placement clamps them into the drum's own range
    // (`TrapWaves::for_shape`), whichever flag comes first.
    if let Some(v) = val(&flag("drum")) {
        w.drum = c::DrumShape::parse_key(v).unwrap_or_else(|| {
            eprintln!(
                "fractadyne: {}: cannot read \"{v}\" as round or square.",
                flag("drum")
            );
            crate::exit(2)
        });
    }
    let pair = |name: &str, v: &str| -> [u32; 2] {
        let parts: Vec<&str> = v.split(',').map(str::trim).collect();
        let read = match parts.as_slice() {
            [m, n] => m.parse::<u32>().ok().zip(n.parse::<u32>().ok()),
            _ => None,
        };
        let Some((m, n)) = read else {
            eprintln!(
                "fractadyne: {name}: cannot read \"{v}\" as M,N (the round drum's diameters 0 to 8 and circles 1 to 4; the square plate's m and n 0 to 8, apart)."
            );
            crate::exit(2)
        };
        [m.min(c::PLATE_MODE_MAX), n.min(c::PLATE_MODE_MAX)]
    };
    if let Some(v) = val(&flag("mode")) {
        w.mode = pair(&flag("mode"), v);
    }
    if let Some(v) = val(&flag("mode2")) {
        w.mode2 = if v.trim() == "off" {
            None
        } else {
            Some(pair(&flag("mode2"), v))
        };
    }
    w
}

/// The standing-wave shapes' settings a spec's fields carry (coloring plan §12), the trap's or the
/// inside's own ([`trap_waves_from`]).
struct WaveSpec<'a> {
    wave: &'a str,
    lobes: u32,
    amplitude: f32,
    rings: u32,
    sides: u32,
    edge_mode: u32,
    edges: &'a str,
    /// The drum's mode (m, n).
    mode: [u32; 2],
    /// The drum's outline's key, and its second mode, if on.
    drum: &'a str,
    mode2: Option<[u32; 2]>,
}

/// The standing-wave shapes' settings a spec carries (coloring plan §12): the vibrating ring's wave,
/// lobes and amplitude, the ripples' rings, the polygon's sides, edge mode and edges' motion, the
/// drum's outline, its mode and the square plate's second mode, clamped into their ranges (a round
/// drum's into its own, a square plate's into the plate's with m and n kept apart); an unreadable
/// amplitude takes its default.
fn trap_waves_from(s: WaveSpec<'_>) -> fractadyne_core::coloring::TrapWaves {
    use fractadyne_core::coloring as c;
    let d = c::TrapWaves::DEFAULT;
    // The drum's modes held to its outline's ranges, the second kept apart from the first.
    let drum = c::TrapWaves {
        drum: c::DrumShape::from_key(s.drum),
        mode: s.mode,
        mode2: s.mode2,
        ..d
    }
    .for_shape(c::TrapType::Drum);
    c::TrapWaves {
        wave: c::RingWave::from_key(s.wave),
        lobes: s.lobes.clamp(c::RING_LOBES_MIN, c::RING_LOBES_MAX),
        amplitude: if s.amplitude.is_finite() {
            s.amplitude.clamp(0.0, c::WAVE_AMPLITUDE_MAX)
        } else {
            d.amplitude
        },
        rings: s.rings.clamp(c::RIPPLE_RINGS_MIN, c::RIPPLE_RINGS_MAX),
        sides: s.sides.clamp(c::POLYGON_SIDES_MIN, c::POLYGON_SIDES_MAX),
        edge_mode: s.edge_mode.clamp(c::EDGE_MODE_MIN, c::EDGE_MODE_MAX),
        edges: c::EdgeMotion::from_key(s.edges),
        drum: drum.drum,
        mode: drum.mode,
        mode2: drum.mode2,
    }
}

/// The palette map's curve a spec names (coloring plan C2): its `transfer`, or, for a file written
/// before it existed (`transfer` absent, so linear), log when `log_palette` is on.
pub(crate) fn transfer_of_spec(s: &fractadyne_state::ColoringSpec) -> fractadyne_core::coloring::Transfer {
    match fractadyne_core::coloring::Transfer::parse_key(&s.transfer) {
        Some(t) if t != fractadyne_core::coloring::Transfer::Linear => t,
        _ if s.log_palette => fractadyne_core::coloring::Transfer::Log,
        _ => fractadyne_core::coloring::Transfer::Linear,
    }
}

/// The fringe's palette sweeps a turn of the slope's direction (coloring plan C9): a whole number,
/// so a turn closes on itself with no seam, one at the default Cycle and up to four.
pub(crate) fn fringe_sweeps(cycle: f32) -> f32 {
    (cycle * 4.0).round().clamp(1.0, 4.0)
}

/// The Smooth method's palette rate — palettes per iteration, what the shader multiplies the
/// smooth iteration count by — for Cycle slider `cycle` and "Divide iterations" `div`.
///
/// ⭐**Why a divisor and not a wider Cycle slider.** The slider's rate is `0.004 + cycle·0.06`, so
/// its slowest (cycle 0) is one palette per 250 iterations, and it cannot go lower: below that the
/// line runs through zero to negative rates. A view whose escape counts climb by hundreds between
/// neighboring pixels (kaludix's Dinkydau's Flake, escapes 29,000–34,000, at the default ~50
/// iterations per palette) is moiré at every slider position. Dividing scales the rate the slider
/// chose, by any factor, without changing what the slider means.
pub(crate) fn smooth_color_rate(cycle: f32, div: u32) -> f32 {
    (0.004 + cycle * 0.06) / div.max(1) as f32
}

/// How many iterations one trip through the palette takes at `rate` (palettes per iteration), for
/// the "Divide iterations" readout. `None` for a rate that is not positive.
pub(crate) fn iterations_per_palette(rate: f32) -> Option<f64> {
    (rate > 0.0 && rate.is_finite()).then(|| 1.0 / rate as f64)
}

/// Palette animation mode (continuously shifts the color offset).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PaletteAnim {
    Off,
    Forward,
    Reverse,
    PingPong,
    Random,
}

impl PaletteAnim {
    pub(crate) const ALL: [PaletteAnim; 5] = [
        PaletteAnim::Off,
        PaletteAnim::Forward,
        PaletteAnim::Reverse,
        PaletteAnim::PingPong,
        PaletteAnim::Random,
    ];
    /// The mode's name in the language in use.
    pub(crate) fn name(self) -> String {
        match self {
            PaletteAnim::Off => tr!(palette_anim_off),
            PaletteAnim::Forward => tr!(palette_anim_forward),
            PaletteAnim::Reverse => tr!(palette_anim_reverse),
            PaletteAnim::PingPong => tr!(palette_anim_pingpong),
            PaletteAnim::Random => tr!(palette_anim_random),
        }
    }
    pub(crate) fn key(self) -> &'static str {
        match self {
            PaletteAnim::Off => "off",
            PaletteAnim::Forward => "forward",
            PaletteAnim::Reverse => "reverse",
            PaletteAnim::PingPong => "pingpong",
            PaletteAnim::Random => "random",
        }
    }
    pub(crate) fn from_key(s: &str) -> PaletteAnim {
        match s {
            "forward" => PaletteAnim::Forward,
            "reverse" => PaletteAnim::Reverse,
            "pingpong" => PaletteAnim::PingPong,
            "random" => PaletteAnim::Random,
            _ => PaletteAnim::Off,
        }
    }
}

/// One frame of palette animation: the new `(offset, direction)` for `mode` after advancing by
/// `step` cycles. Split out of the per-frame update so "animates smoothly and stops cleanly when
/// disabled" (checklist step 59) can be checked over many simulated frames without a clock.
///
/// The offset stays inside `0..=1` in every mode — it is a palette PHASE, and a value that walked
/// out of range would either wrap visibly or freeze the animation at an end stop.
pub(crate) fn palette_anim_step(mode: PaletteAnim, offset: f32, dir: f32, step: f32) -> (f32, f32) {
    match mode {
        PaletteAnim::Forward => ((offset + step).fract(), dir),
        PaletteAnim::Reverse => ((offset - step).rem_euclid(1.0), dir),
        PaletteAnim::PingPong => {
            let o = offset + dir * step;
            if o >= 1.0 {
                (1.0, -1.0)
            } else if o <= 0.0 {
                (0.0, 1.0)
            } else {
                (o, dir)
            }
        }
        // Random walks its own state; Off holds still — the caller's business, not a phase step.
        PaletteAnim::Random | PaletteAnim::Off => (offset, dir),
    }
}
