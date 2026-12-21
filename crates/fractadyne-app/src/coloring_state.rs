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

/// How a pixel is *colored* (not animated): the active palette (preset index / custom gradient /
/// duotone / binary), the cycle-density & offset sliders, the two-color lo/hi endpoints, and the
/// coloring method + its per-method params. `palette_editor_open` / `palette_rev` are the editor's
/// transient UI + cache-invalidation companions; the rest persist via `SessionState`. (Phase 2a.)
pub(crate) struct ColoringConfig {
    /// Selected palette: its position in `fractadyne_color::PRESETS` in THIS build. A runtime
    /// handle only; what is saved is the preset's id (`Palette::id`) and its old number.
    pub(crate) palette_idx: usize,
    /// Color cycle density slider (0..1; mapped to a shader multiplier).
    pub(crate) cycle: f32,
    /// "Divide iterations" (`1..=ITER_DIV_MAX`, 1 = off): the Smooth method's iteration count is
    /// divided by this before coloring. See [`smooth_color_rate`].
    pub(crate) iter_div: u32,
    /// Palette offset slider (0..1).
    pub(crate) offset: f32,
    /// Custom gradient (editor): stops as `[pos, r, g, b]` (DISPLAY-space RGB). When `use_custom_palette`
    /// is set, this overrides the preset selection.
    pub(crate) custom_palette: Vec<[f32; 4]>,
    /// Read `custom_palette` as BANDS (flat, no interpolation) instead of gradient stops — what a
    /// Fractint `.map` import sets. See `fractadyne_color::import::MapPalette::bands`.
    pub(crate) custom_palette_flat: bool,
    /// A full segment gradient (a `.ggr` import), which WINS over `custom_palette` when non-empty.
    /// See `fractadyne_state::PaletteSegment` for why a stop list is not enough.
    ///
    /// ⚠**Every path that sets stops must `.clear()` this** — presets, paste, `.map`, `.ugr`,
    /// adding a stop. Leave it set and the `.ggr` keeps winning, so those edits appear to do
    /// nothing: the UI responds and the picture does not, which is the most confusing failure
    /// available. The editor also refuses to pretend, showing a "Convert to editable stops" button
    /// that says what it discards instead of silently flattening the gradient on the first click.
    pub(crate) custom_segments: Vec<fractadyne_state::PaletteSegment>,
    pub(crate) use_custom_palette: bool,
    /// Palette editor window open (transient UI).
    pub(crate) palette_editor_open: bool,
    /// ⭐⭐**P3′: the selection the whole editor is organized around.** Before it, every parameter
    /// of every segment was resident at once — 6 segments × 3 widgets — so nothing could be drawn
    /// large enough to read, which is what made the editor hard to use. The stop and the segment
    /// are selected separately because they are separately editable (a stop carries a color and a
    /// position; a segment carries a curve, a space and a midpoint), and clicking either one moves
    /// the other to match via `segment_for_stop`.
    /// ⚠Transient, and clamped against the live stop count on every frame — an import can shorten
    /// the gradient under a stale index.
    pub(crate) sel_stop: usize,
    pub(crate) sel_segment: usize,
    /// Which marker the pointer grabbed, for the length of one drag. `None` between drags, and set
    /// only on `drag_started` — re-hit-testing every frame would let a fast drag hand the pointer
    /// to whichever marker it swept past.
    /// ⚠⚠**Latched from the PRESS ORIGIN, not from the pointer position at `drag_started`.** See
    /// `gradient_strip::DRAG_THRESHOLD_PX`: that callback does not fire until the pointer has
    /// already moved — by an unbounded amount, since a flick covers tens of pixels in one frame —
    /// so hit-testing where it currently is grabs the neighboring stop, or, on a gradient with
    /// few widely-spaced stops, nothing at all, which cancels the drag silently. That was the
    /// reported "drag points sometimes hang up where they stop moving".
    pub(crate) drag_stop: Option<usize>,
    /// Which Bézier control point the pointer grabbed on the curve canvas (0 or 1), for the
    /// length of one drag. Latched from the press origin like `drag_stop`, and for the same
    /// reason.
    pub(crate) drag_handle: Option<u8>,
    /// A rotation drag in progress: the gradient position the pointer grabbed, and the segments as
    /// they were when it did.
    ///
    /// ⭐**A drag that grabbed no marker rotates the whole gradient** — in the bar and in the ring
    /// alike. It is a gesture that was doing nothing at all before, so it steals none, and a palette
    /// is cycled, which makes "where does the seam fall" a real question the user can only answer by
    /// moving everything at once.
    ///
    /// ⚠⚠**The baseline is why this stores the segments and not just an angle.** Each
    /// `Gradient::rotate` may split the segment left straddling the seam, so applying one small
    /// rotation per frame would split once per frame and a two-second drag would shred the gradient
    /// into hundreds of segments. Rotating the ORIGINAL by the total delta splits at most once, no
    /// matter how long the drag lasts. ⚠Latched from the PRESS ORIGIN for the same reason
    /// `drag_stop` is.
    pub(crate) rot_drag: Option<RotDrag>,
    /// An eyedropper pick in progress: sample the screen under the OS cursor until the user
    /// clicks or presses Escape. `None` when not picking.
    ///
    /// ⭐The colors people want in a palette are usually somewhere ELSE — a photo, another
    /// fractal program, a palette on a web page — so this reaches outside our own window.
    pub(crate) eyedrop: Option<crate::eyedropper::Pick>,
    /// Which color field asked for the pick, if not the selected stop. The sampled color is
    /// handed back through `Ui` memory at `<id>.with("picked")`.
    pub(crate) eyedrop_into: Option<egui::Id>,
    /// Keep the gradient SEAMLESS: the color at 1.0 held equal to the color at 0.0.
    ///
    /// ⭐The renderer takes `fract()` of the palette coordinate, so 1 and 0 are adjacent pixels on
    /// screen — a mismatch there is a hard edge on every sweep of a cycled palette. Held as an
    /// editing MODE rather than applied once, because any later edit to the first stop would
    /// otherwise re-open the seam silently.
    /// ⚠Transient by design: the fix lives in the COLORS, which persist. A stored flag would
    /// claim authority over a gradient that may since have been edited elsewhere.
    pub(crate) seamless: bool,
    /// Show the gradient as a RING rather than a bar.
    ///
    /// ⭐A palette is *cycled*, so it is topologically a circle: the ring is the only view in which
    /// the seam — the `1.0 → 0.0` join the renderer crosses on every sweep — is visible at all. A
    /// gradient that looks fine on a bar can have a hard edge there.
    pub(crate) ring_view: bool,
    /// The name in the Save field (transient; the saved copy carries its own).
    pub(crate) gradient_name: String,
    /// What **Cancel** restores. Captured the first frame the editor is open and cleared when it
    /// closes, so it is always "as it was when you opened it" rather than "as of some earlier edit".
    pub(crate) editor_baseline: Option<GradientBaseline>,
    /// Gradient editor's "Paste…" section: expanded, the pasted text, and the last result
    /// message. Session-transient by design — a half-typed import is not worth persisting.
    pub(crate) paste_open: bool,
    pub(crate) paste_text: String,
    pub(crate) paste_msg: Option<String>,
    /// Gradients read from an imported `.ugr`, waiting for the user to pick one.
    ///
    /// ⭐A `.ugr` holds MANY named gradients, so import cannot mean "load the gradient" the way
    /// `.map` can — it has to present a list. Transient by design: once a choice is applied it
    /// lives in `custom_palette` like any other, and a half-finished import is not worth
    /// persisting.
    pub(crate) ugr_choices: Vec<fractadyne_color::import::UgrGradient>,
    pub(crate) ugr_file: String,
    /// Bumps on every gradient/duotone edit so caches (e.g. the minimap thumbnail) refresh (transient).
    pub(crate) palette_rev: u32,
    /// The gradient a palette picker is previewing, shown in place of the chosen palette while the
    /// pointer rests on its row (transient). See [`crate::palette_preview`].
    pub(crate) palette_preview: crate::palette_preview::PalettePreview,
    /// The inside's palette the palette browser is previewing while it chooses for the inside
    /// (transient): the screen shows it in place of `interior_palette`, exports never do.
    pub(crate) interior_preview: crate::palette_preview::InsidePreview,
    /// Two-color palette modes sharing the `lo`/`hi` colors (DISPLAY-space RGB), overriding preset/custom:
    /// **duotone** maps the value to a smooth `lo → hi → lo` ramp; **binary** paints a flat `hi`
    /// exterior with a flat `lo` interior (just in-set vs out-of-set).
    pub(crate) use_duotone: bool,
    pub(crate) use_binary: bool,
    pub(crate) duotone_lo: [f32; 3],
    pub(crate) duotone_hi: [f32; 3],
    /// Coloring method (smooth / stripe / triangle-ineq / orbit-trap / distance / decomposition).
    pub(crate) color_method: ColorMethod,
    pub(crate) stripe_freq: f32,
    /// Stripe average over the tail only — an exponential window over the last `stripe_tail_len`
    /// iterations instead of the whole orbit; restores stripe contrast at extreme depth. Persisted.
    pub(crate) stripe_tail: bool,
    pub(crate) stripe_tail_len: u32,
    /// The orbit-shape method's kind (coloring plan F3). Persisted.
    pub(crate) orbit_shape: fractadyne_core::coloring::ShapeKind,
    /// Its tail window, as the stripe's ([`Self::lane_tail`]): the last `shape_tail_len`
    /// iterations weigh most. Off by default. Persisted.
    pub(crate) shape_tail: bool,
    pub(crate) shape_tail_len: u32,
    pub(crate) trap_type: TrapType,
    /// Where the trap sits, turned and sized (coloring plan F4), as set: the panel's rows edit it.
    /// What the iteration measures is [`ColoringConfig::trap`], which drops what the shape ignores.
    /// Persisted.
    pub(crate) trap_place: TrapPlace,
    /// The inside's own trap, when the trap method's inside is colored by a trap: its shape, or
    /// `None` for the method's trap. Effective only then ([`ColoringConfig::inside_trap_on`]).
    /// Persisted, with its placement.
    pub(crate) interior_trap: Option<TrapType>,
    pub(crate) interior_trap_place: TrapPlace,
    /// Cycle the sine wave trap's phase (the method's and the inside's) over time, at the palette's
    /// Speed (`advance_palette_anim`). Persisted.
    pub(crate) trap_phase_anim: bool,
    /// The view's trap outline (coloring plan F4, part 4): the drawing an Outline trap, the
    /// method's or the inside's, measures from ([`ColoringConfig::outline_for`]), the same drawing
    /// packed for the GPU (built once per drawing), and what it was loaded from. Persisted, as
    /// its text and name ([`ColoringConfig::set_outline`]).
    pub(crate) trap_outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    pub(crate) trap_outline_gpu: Option<std::sync::Arc<fractadyne_gpu::OutlineGpu>>,
    pub(crate) trap_outline_name: String,
    /// The trap's tail (coloring plan F4, part 5): its hits aged by their distance from the orbit's
    /// end, the method's trap and the inside's alike ([`ColoringConfig::trap`]), and its length in
    /// iterations. Persisted.
    pub(crate) trap_tail: bool,
    pub(crate) trap_tail_len: u32,
    /// What colors the inside of the set (coloring plan B5); `None`: the method's own
    /// (`InteriorMode::of_method`: the orbit trap its trap, every other method one color), so a view
    /// that never chose keeps its look whichever method it takes. Persisted.
    pub(crate) interior: Option<InteriorMode>,
    /// The interior palette, a preset; `None`: the outside palette. Persisted by its id.
    pub(crate) interior_palette: Option<usize>,
    /// The color of a solid inside, display-space RGB (C1): every palette's but Duotone's and
    /// Binary's, which keep their dark color there. Persisted.
    pub(crate) interior_color: [f32; 3],
    /// Fit the inside's palette to the trap values measured inside the set (C4, "Fit to the
    /// inside's range"): `Perf::inside_pal`. Persisted.
    pub(crate) interior_fit: bool,
    /// What shades the period's colors when the period colors the inside (coloring plan D3), and
    /// how much, 0 (flat) to 1. Persisted.
    pub(crate) period_shade: PeriodShade,
    pub(crate) period_strength: f32,
    /// Anti-alias the palette (C8): the distance-sized footprint ([`FractadyneApp::palette_aa`]).
    /// Persisted.
    pub(crate) palette_aa: bool,
    /// The palette's brightness, contrast and saturation, applied to every baked palette that
    /// colors a picture ([`FractadyneApp::bake_palette`]). Persisted.
    pub(crate) palette_adjust: fractadyne_color::adjust::PaletteAdjust,
    /// Blend in OKLab (coloring plan C7): every palette that colors a picture baked with its RGB
    /// segments blended in OKLab ([`FractadyneApp::bake_palette`]). Persisted.
    pub(crate) palette_oklab: bool,
    /// The dual view's Julia pane on the Mandelbrot pane's palette map, one iteration on (C11,
    /// [`FractadyneApp::julia_linked`]). Persisted.
    pub(crate) julia_linked: bool,
    /// Auto-normalize the palette cycle to the frame's escape-value range on export (`--normalize`).
    /// At extreme depth the smooth-iter counts are ~1e5–1e6 and a fixed `cycle` aliases a correct
    /// escape field into speckle; normalize maps the range to `cycle`-many palette sweeps. Export
    /// path only (transient; not persisted). See `render_export_normalized`.
    pub(crate) normalize: bool,
    /// LIVE auto-normalization: when a settled deep frame's escaped smooth-iter RANGE (read back
    /// from the GPU escape-range counters) is huge, remap the palette so the range spans
    /// `0.5 + cycle·6` sweeps — the live analog of `--normalize`, killing the "noise pools"
    /// a fixed cycle makes of dense 1e5-scale escape fields. Only active for the Smooth method
    /// and only past a range threshold, so ordinary views keep classic coloring. Persisted.
    pub(crate) normalize_live: bool,
    /// Fit the palette to the measured escape range REGARDLESS of whether the view aliases — the
    /// range-fit half of what users mean by "normalize". `normalize_live` above is a Nyquist
    /// aliasing guard and declines on a smooth view by design; this asks for the remap outright.
    /// Still needs a valid measured range, so it does nothing until a reading lands. Persisted.
    pub(crate) normalize_fit: bool,
    /// The palette map's curve (coloring plan C2), wherever normalization is active (live or
    /// `--normalize`): escape values crowd towards the high end at depth, so a linear map spends
    /// most of the palette on a thin shell. Log is what "Log color scale" was. Persisted.
    pub(crate) transfer: fractadyne_core::coloring::Transfer,
    /// How the palette continues past its end, and the flat bands a palette cycle is cut into (0:
    /// none), coloring plan C2. Persisted.
    pub(crate) wrap: fractadyne_core::coloring::Wrap,
    pub(crate) steps: u32,
    /// The Smooth method's band texture and its strength (coloring plan E1): a statistic of each
    /// orbit moves the band edges along its texture ([`fractadyne_core::coloring::BandTexture`]); the
    /// frame then accumulates it ([`ColoringConfig::orbit_stats_with`]). Persisted.
    pub(crate) band_texture: fractadyne_core::coloring::BandTexture,
    pub(crate) band_texture_amount: f32,
    /// The band texture only near the set (coloring plan E2): the distance in output pixels over
    /// which it fades into plain bands, 0 everywhere. Persisted.
    pub(crate) band_texture_near: f32,
    /// The Smooth method's statistic layer (coloring plan E3): a gray from an orbit statistic merged
    /// over the palette's colors by a blend mode, at a contrast and an opacity
    /// ([`fractadyne_gpu::StatLayering`]); the frame then accumulates the statistic
    /// ([`ColoringConfig::orbit_stats_with`]). Persisted.
    pub(crate) stat_layer: fractadyne_core::coloring::BandTexture,
    pub(crate) stat_layer_blend: fractadyne_core::coloring::BlendMode,
    pub(crate) stat_layer_contrast: f32,
    pub(crate) stat_layer_opacity: f32,
    /// The Smooth method's statistic bump (coloring plan E4): a statistic read as a height, its
    /// slope lit by the relief light ([`fractadyne_gpu::StatBump`]); the frame then accumulates the
    /// statistic. Persisted.
    pub(crate) stat_bump: fractadyne_core::coloring::BandTexture,
    pub(crate) stat_bump_height: f32,
    /// The Smooth method's gloss (coloring plan E5): a statistic's gray scaling the relief light's
    /// highlight ([`fractadyne_gpu::StatGloss`]); the frame then accumulates the statistic, as the
    /// bump's does, whether or not the highlight is drawn. Persisted.
    pub(crate) stat_gloss: fractadyne_core::coloring::BandTexture,
    pub(crate) stat_gloss_amount: f32,
    /// The colorings by the escaping orbit's angle, over any method (coloring plan D1): Angle phase
    /// in palette cycles a turn (0 off), Binary decomposition and how much it darkens its half
    /// ([`Self::angle_coloring`]). Any of them, and the rays, has the frame carry the final angle.
    /// Persisted.
    pub(crate) angle_phase: f32,
    pub(crate) binary_decomposition: bool,
    pub(crate) binary_strength: f32,
    /// The rays among the equipotential lines (coloring plan D1). An effect by its place in the panel
    /// (beside [`EffectsConfig::grid`], whose settings it shares), here because the iteration carries
    /// the final angle for it. Persisted.
    pub(crate) rays: bool,
    /// Equalize colors (coloring plan C6): the share of histogram coloring, 0 to 1, mixed into the
    /// fitted map wherever the Smooth palette is normalized ([`FractadyneApp::norm_map_for`]): each
    /// color then takes about the same area of the picture. 0 is the fitted map alone. Persisted.
    pub(crate) equalize: f32,
    /// What a harness's comparison render accumulates instead of the session's own choice: the
    /// coloring matrix's `gbuffer` check sets it around building ONE request and clears it at once.
    /// The method's own statistic is added regardless ([`Self::orbit_stats`]). Transient: never
    /// stored, never set by the UI.
    pub(crate) orbit_stats_override: Option<StatSet>,
    /// The coloring hook (coloring plan B10): a WGSL `custom_color` colors the view in place of the
    /// method, and the statistics it reads are accumulated whatever the method.
    pub(crate) hook: coloring_hook::HookState,
}

impl ColoringConfig {
    /// The orbit trap the iteration measures: the shape and its placement as the shape uses it
    /// (coloring plan F4). Every key, BLA lane and GPU request takes this, never the raw setting, so
    /// a turn or size the shape ignores re-iterates nothing.
    pub(crate) fn trap(&self) -> Trap {
        let t = Trap::new(self.trap_type, self.trap_place);
        let t = match self.interior_trap {
            Some(shape) if self.inside_trap_on(self.color_method) => t.with_inside(shape, self.interior_trap_place),
            _ => t,
        };
        t.with_outline(self.trap_outline.as_ref().map_or(0, |o| o.key()))
            .with_tail(if self.trap_tail { self.trap_tail_len } else { 0 })
    }

    /// The Smooth method's band texture as the GPU draws it (E1, E2).
    pub(crate) fn band_texturing(&self) -> fractadyne_gpu::BandTexturing {
        fractadyne_gpu::BandTexturing {
            texture: self.band_texture,
            amount: self.band_texture_amount,
            near_px: self.band_texture_near,
        }
    }

    /// The Smooth method's statistic layer as the GPU draws it (E3).
    pub(crate) fn stat_layering(&self) -> fractadyne_gpu::StatLayering {
        fractadyne_gpu::StatLayering {
            statistic: self.stat_layer,
            blend: self.stat_layer_blend,
            contrast: self.stat_layer_contrast,
            opacity: self.stat_layer_opacity,
        }
    }

    /// The Smooth method's statistic bump as the GPU draws it (E4).
    pub(crate) fn stat_bumping(&self) -> fractadyne_gpu::StatBump {
        fractadyne_gpu::StatBump { statistic: self.stat_bump, height: self.stat_bump_height }
    }

    /// The Smooth method's gloss as the GPU draws it (E5).
    pub(crate) fn stat_glossing(&self) -> fractadyne_gpu::StatGloss {
        fractadyne_gpu::StatGloss { statistic: self.stat_gloss, amount: self.stat_gloss_amount }
    }

    /// The angle colorings as the GPU draws them (D1).
    pub(crate) fn angle_coloring(&self) -> fractadyne_gpu::AngleColoring {
        fractadyne_gpu::AngleColoring {
            phase: self.angle_phase,
            binary: if self.binary_decomposition { self.binary_strength } else { 0.0 },
        }
    }

    /// The view's outline, when `trap` (the method's or the inside's) measures from it.
    pub(crate) fn outline_for(&self, trap: Trap) -> Option<std::sync::Arc<fractadyne_core::outline::Outline>> {
        self.trap_outline.clone().filter(|_| trap.uses_outline())
    }
    /// [`Self::outline_for`], packed for the GPU.
    pub(crate) fn outline_gpu_for(&self, trap: Trap) -> Option<std::sync::Arc<fractadyne_gpu::OutlineGpu>> {
        self.trap_outline_gpu.clone().filter(|_| trap.uses_outline())
    }
    /// ⭐What one step of a live frame in `mode` costs in plain steps (the live half of the trap
    /// windows, 2026-12-08; `fractadyne_gpu::trap_step_weight`): the trap's scan when the frame
    /// measures it and the inside's own trap's beside it, as the frame's params price it
    /// (`MandelbrotParams::trap_step_weight`). 1 for a frame without a trap.
    pub(crate) fn trap_price_weight(&self, mode: RenderMode, orbits: &render::SampleOrbits) -> f64 {
        let trap = self.trap();
        let outline = self.outline_for(trap);
        // An outline's step at what it reads on average along the view's sample orbits, under its own
        // placement (`Outline::orbit_scan`); any other shape's at its measured price as placed (its
        // count, the square plate's modes).
        let steps = |shape: TrapType, place: TrapPlace| match (shape, outline.as_deref()) {
            (TrapType::Outline, Some(o)) => {
                fractadyne_gpu::trap_outline_steps(render::outline_orbit_scan(o, place, orbits))
            }
            _ => fractadyne_gpu::trap_place_steps(shape, place),
        };
        let outside = if self.orbit_stats(mode).has(Stat::Trap) { steps(trap.shape, trap.place) } else { 0.0 };
        let inside = trap
            .inside
            .map_or(0.0, |(shape, place)| steps(shape, place));
        fractadyne_gpu::trap_step_weight_of(mode.to_u32(), outside + inside)
    }
    /// Whether the trap the frame measures, or the inside's own, is the view's outline (F4 part 4).
    pub(crate) fn trap_draws_outline(&self) -> bool {
        self.trap_outline.is_some() && self.trap().uses_outline()
    }
    /// Make `outline` the view's, under `name` (a file's or a text's); `None` clears it.
    pub(crate) fn set_outline(&mut self, outline: Option<fractadyne_core::outline::Outline>, name: String) {
        self.trap_outline_gpu = outline.as_ref().map(|o| std::sync::Arc::new(fractadyne_gpu::OutlineGpu::of(o)));
        self.trap_outline = outline.map(std::sync::Arc::new);
        self.trap_outline_name = name;
    }

    /// Whether the inside of `method`'s view has a trap of its own: the trap method, its inside
    /// colored by a trap, and a shape chosen for it. (`trap` drops one equal to the method's.)
    pub(crate) fn inside_trap_on(&self, method: ColorMethod) -> bool {
        method == ColorMethod::OrbitTrap
            && self.interior_trap.is_some()
            && self.interior_of(method) == InteriorMode::Trap
    }
    /// The orbit statistics a frame's iteration accumulates in a band, live and in exports: every
    /// rule about the iteration asks this, never the method (see the note at [`ColorMethod`]'s
    /// import). In floatexp a stripe, triangle or trap frame carries the whole G-buffer, so a switch
    /// among them recolors (`ColorMethod::orbit_stats_at`, coloring plan B3); the bundle changes
    /// none of the frame's rules, but every key and every check of the reference's BLA lanes must
    /// ask with the frame's own band, or a trap-shape change under a stripe frame would leave a
    /// stale trap lane for the switch to find.
    pub(crate) fn orbit_stats(&self, mode: RenderMode) -> StatSet {
        self.orbit_stats_of(self.color_method, mode)
    }
    /// What a frame colored with `method` would accumulate in `mode`, everything else as it is: the
    /// method list asks it of every method to say which switch recolors the frame on screen and which
    /// calculates it again (coloring plan B6, `ui::method_list`). [`Self::orbit_stats`] is this for
    /// the method in use.
    pub(crate) fn orbit_stats_of(&self, method: ColorMethod, mode: RenderMode) -> StatSet {
        self.orbit_stats_with(method, mode, self.interior_of(method))
    }
    /// [`Self::orbit_stats_of`] with the inside colored by `inside` (B5: the Inside list asks it to
    /// say which choice recolors the frame on screen).
    pub(crate) fn orbit_stats_with(&self, method: ColorMethod, mode: RenderMode, inside: InteriorMode) -> StatSet {
        self.orbit_stats_built(method, mode, inside, true)
    }
    /// The statistics an EXPORT of the view accumulates in `mode`: [`Self::orbit_stats`] without the
    /// deep G-buffer bundle ([`ColorMethod::orbit_stats_at`]), which serves only a live frame's switch
    /// between the methods that read it. An export colors with its one method, and each statistic
    /// accumulates on its own (`aux_step`: a lane's value does not depend on what else is
    /// accumulated), so its picture is the same; without the stripe and triangle sums a deep trap
    /// frame's export runs in iteration windows (`ExportRequest::trap_chunks`, 2026-12-03).
    pub(crate) fn export_orbit_stats(&self, mode: RenderMode) -> StatSet {
        self.orbit_stats_built(self.color_method, mode, self.interior_of(self.color_method), false)
    }
    /// [`Self::orbit_stats_with`], with the deep G-buffer bundle where `bundle` (a live frame) and the
    /// tunables allow it.
    fn orbit_stats_built(&self, method: ColorMethod, mode: RenderMode, inside: InteriorMode, bundle: bool) -> StatSet {
        // ⭐Never with an outline trap (2026-12-08): its scan makes each step up to a hundred plain
        // steps and more, so a stripe or triangle frame carrying it would pay that for a switch that
        // may never come, and a trap frame carrying the stripe and triangle sums could not walk
        // (`MandelbrotParams::trap_walks`). A switch among them then calculates the frame again.
        let bundle = bundle && !self.trap_draws_outline();
        let set = match self.orbit_stats_override {
            Some(s) => s.union(method.orbit_stats()),
            None => method.orbit_stats_at(bundle && mode.is_floatexp() && crate::tunables::cost().gbuffer_deep == 1),
        };
        // ...and what a coloring hook reads (B10), whatever the method...
        let set = set.union(self.hook.stats());
        // ...and what textures the Smooth method's bands (E1)...
        let set = match self.band_texture.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its statistic layer is made of (E3)...
        let set = match self.stat_layer.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its bump is the height of (E4)...
        let set = match self.stat_bump.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its gloss is made of (E5)...
        let set = match self.stat_gloss.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the final angle, for the angle colorings and the rays over any method (D1)...
        let set = if self.rays || self.angle_coloring().draws() { set.with(Stat::Angle) } else { set };
        // ...and what its inside is colored by: an interior colored by the trap needs the trap.
        let set = match inside.reads() {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the period's shading by the trap (D3), which measures with the trap.
        let set = match self
            .period_shade
            .reads()
            .filter(|_| inside == InteriorMode::Period)
        {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the orbit's shape takes the stripe's lane (F3): a hook's stripe then reads it.
        set.lanes_resolved()
    }
    /// The tail window of the lane statistic a frame colored with `method` holds, as the GPU's
    /// `stripe_tail` fields carry it: the orbit's shape's under its method or with a hook that reads
    /// it (it takes the stripe's lane, coloring plan F3), else the stripe's.
    pub(crate) fn lane_tail(&self, method: ColorMethod) -> (bool, u32) {
        if method == ColorMethod::OrbitShape || self.hook.stats().has(Stat::Shape) {
            (self.shape_tail, self.shape_tail_len)
        } else {
            (self.stripe_tail, self.stripe_tail_len)
        }
    }
    /// What beside `method` reads a statistic of each orbit as it runs: the Smooth method's band
    /// texture, layer, bump and gloss (coloring plan E1 to E5), an inside colored by one (B5, D4),
    /// and a coloring hook that reads one (B10); [`Self::orbit_stats_built`] adds what they read. A
    /// zoom video's strips keep none of it, so the zoom video window and assembly refuse them
    /// ([`crate::assemble::Unkept`]).
    pub(crate) fn unkept_by_strips(&self, method: ColorMethod) -> Vec<crate::assemble::Unkept> {
        use crate::assemble::Unkept;
        let mut found = Vec::new();
        if method == ColorMethod::Smooth {
            for (texture, what) in [
                (self.band_texture, Unkept::BandTexture),
                (self.stat_layer, Unkept::Layer),
                (self.stat_bump, Unkept::Bump),
                (self.stat_gloss, Unkept::Gloss),
            ] {
                if texture.stat().is_some() {
                    found.push(what);
                }
            }
        }
        let inside = self.interior_of(method);
        if inside.reads().is_some() {
            found.push(Unkept::Inside(inside));
        }
        if self.hook.stats().accumulates() {
            found.push(Unkept::Hook);
        }
        found
    }
    /// What colors the inside of a frame colored by `method` (B5): the view's choice, else the
    /// method's own.
    pub(crate) fn interior_of(&self, method: ColorMethod) -> InteriorMode {
        match self.interior.unwrap_or(InteriorMode::of_method(method)) {
            // ⭐The orbit's shape colors the inside under the Orbit shape method alone, whose measure
            // it is (coloring plan §15): it takes the stripe's lane, which Stripe, Smooth's stripe
            // texture or a hook would need for the outside. Elsewhere one color; the choice is kept,
            // so a return to Orbit shape brings it back.
            InteriorMode::Shape if method != ColorMethod::OrbitShape => InteriorMode::Solid,
            m => m,
        }
    }
    /// Whether the inside of `method`'s view reads the trap: colored by it (B5), or the period's
    /// colors shaded by it (D3). The trap's shape and place then matter to the inside.
    pub(crate) fn inside_reads_trap(&self, method: ColorMethod) -> bool {
        match self.interior_of(method) {
            InteriorMode::Trap => true,
            InteriorMode::Period => self.period_shade == PeriodShade::Trap,
            _ => false,
        }
    }
    /// Whether a live frame in `mode` must iterate whole, not in passes (coloring plan D3): the
    /// period colors the inside (in the direct and df32 loops, where it is found) and the live walk's
    /// three state targets have no room to keep the repeat check between passes, so a cycle longer
    /// than one pass would never be found. It then renders as a frame with statistics does. So does
    /// one whose inside is colored by its distance (G1), which the same walk finds.
    pub(crate) fn period_iterates_whole(&self, mode: RenderMode) -> bool {
        mode != RenderMode::Floatexp && self.interior_of(self.color_method).walks()
    }
    /// Whether a frame accumulates a statistic as the orbit runs ([`StatSet::accumulates`]; not the
    /// final angle alone, read off the final z): the same answer in every band, since the G-buffer
    /// only joins a frame that already accumulates one. The walks in passes and band BLA refuse
    /// such a frame (their state carries no statistics), and so do the corrector and the normalized
    /// export, which patch and read the main lane, and beside it the final angle alone.
    pub(crate) fn accumulates_as_it_runs(&self) -> bool {
        self.orbit_stats(RenderMode::Direct).accumulates()
    }
}

/// A band texture's strength as read (a session, a view, the command line): in its range, and the
/// default for a value that is not a number.
pub(crate) fn band_texture_amount_of(a: f32) -> f32 {
    let r = slider_range::BAND_TEXTURE_AMOUNT;
    if a.is_finite() { a.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BAND_TEXTURE_AMOUNT_DEFAULT }
}

/// The band texture's distance from the set as read (E2): in its range, and 0 (everywhere) for a
/// value that is not a number.
pub(crate) fn band_texture_near_of(d: f32) -> f32 {
    let r = slider_range::BAND_TEXTURE_NEAR;
    if d.is_finite() { d.clamp(*r.start(), *r.end()) } else { 0.0 }
}

/// The statistic layer's contrast as read (E3): in its range, and the default for a value that is
/// not a number.
pub(crate) fn stat_layer_contrast_of(c: f32) -> f32 {
    let r = slider_range::STAT_LAYER_CONTRAST;
    if c.is_finite() { c.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT }
}

/// The statistic bump's height as read (E4): in its range, and the default for a value that is not
/// a number.
pub(crate) fn stat_bump_height_of(h: f32) -> f32 {
    let r = slider_range::STAT_BUMP_HEIGHT;
    if h.is_finite() { h.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BUMP_HEIGHT_DEFAULT }
}

/// The gloss's amount as read (E5): 0 to 1, and the default for a value that is not a number.
pub(crate) fn stat_gloss_amount_of(a: f32) -> f32 {
    let r = slider_range::STAT_GLOSS_AMOUNT;
    if a.is_finite() { a.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::GLOSS_AMOUNT_DEFAULT }
}

/// Angle phase as read (D1): within its slider's range, and off for a value that is not a number.
pub(crate) fn angle_phase_of(p: f32) -> f32 {
    let r = slider_range::ANGLE_PHASE;
    if p.is_finite() { p.clamp(*r.start(), *r.end()) } else { 0.0 }
}

/// Binary decomposition's strength as read (D1): 0 to 1, and the default for a value that is not a
/// number.
pub(crate) fn binary_strength_of(s: f32) -> f32 {
    let r = slider_range::BINARY_STRENGTH;
    if s.is_finite() { s.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BINARY_STRENGTH_DEFAULT }
}

/// The period's shading strength (D3), in its range; not a number, the default.
pub(crate) fn period_strength_of(s: f32) -> f32 {
    let r = slider_range::PERIOD_STRENGTH;
    if s.is_finite() {
        s.clamp(*r.start(), *r.end())
    } else {
        fractadyne_core::coloring::PERIOD_STRENGTH_DEFAULT
    }
}

/// The statistic layer's opacity as read (E3): 0 to 1, and 1 for a value that is not a number.
pub(crate) fn stat_layer_opacity_of(o: f32) -> f32 {
    if o.is_finite() { o.clamp(0.0, 1.0) } else { 1.0 }
}

/// The coloring a session restores: at start-up, and a farm child's from its job's session
/// (`fractadyne_farm::RenderSettings::to_session`). Split out of `new_state` so the self-test
/// `round-trip` takes a coloring through this same reader (2026-11-25). The whole session, for the
/// trap phase's animation, kept beside the other animations' switches. `args` for `--normalize`
/// and `--log-palette`.
pub(crate) fn coloring_from_session(s: &fractadyne_state::SessionState, args: &[String]) -> ColoringConfig {
    let c = &s.coloring;
    // The view's outline from its saved text (one that is not one is set aside, logged).
    let outline = crate::trap_outline::outline_from_text(&c.trap_outline, &c.trap_outline_name).map(std::sync::Arc::new);
    ColoringConfig {
        // By id; a session saved before ids (or by a newer build, with a palette this one
        // lacks) falls back to its number, read through the frozen table.
        palette_idx: fractadyne_color::preset_by_id(&c.palette_id)
            .or_else(|| fractadyne_color::preset_by_legacy_number(c.palette_idx))
            .unwrap_or(0),
        cycle: c.cycle,
        iter_div: c.iter_div.clamp(1, fractadyne_state::ITER_DIV_MAX),
        offset: c.offset,
        custom_palette: c.custom_palette.clone(),
        custom_palette_flat: c.custom_palette_flat,
        // ⚠Migrated below by `rebuild_segments_from_palette` when a legacy session
        // carries stops but no segments — see that method.
        custom_segments: c.custom_segments.clone(),
        use_custom_palette: c.use_custom_palette,
        palette_editor_open: false,
        sel_stop: 0,
        sel_segment: 0,
        drag_stop: None,
        rot_drag: None,
        drag_handle: None,
        eyedrop: None,
        eyedrop_into: None,
        seamless: false,
        ring_view: false,
        gradient_name: String::new(),
        editor_baseline: None,
        paste_open: false,
        paste_text: String::new(),
        paste_msg: None,
        ugr_choices: Vec::new(),
        ugr_file: String::new(),
        palette_rev: 0,
        palette_preview: Default::default(),
        interior_preview: Default::default(),
        use_duotone: c.use_duotone,
        use_binary: c.use_binary,
        duotone_lo: c.duotone_lo,
        duotone_hi: c.duotone_hi,
        color_method: ColorMethod::from_key(&c.color_method),
        stripe_freq: c.stripe_freq,
        stripe_tail: c.stripe_tail,
        stripe_tail_len: c.stripe_tail_len.clamp(4, 1 << 20),
        orbit_shape: fractadyne_core::coloring::ShapeKind::parse_key(&c.orbit_shape)
            .unwrap_or_default(),
        shape_tail: c.shape_tail,
        shape_tail_len: c.shape_tail_len.clamp(4, 1 << 20),
        trap_type: TrapType::from_key(&c.trap_type),
        trap_place: trap_place_of(c),
        interior_trap: TrapType::parse_key(&c.interior_trap),
        interior_trap_place: interior_trap_place_of(c),
        trap_phase_anim: s.trap_phase_anim,
        // The same drawing packed for the GPU, once per drawing.
        trap_outline_gpu: outline.as_deref().map(|o| std::sync::Arc::new(fractadyne_gpu::OutlineGpu::of(o))),
        trap_outline: outline,
        trap_outline_name: c.trap_outline_name.clone(),
        trap_tail: c.trap_tail,
        trap_tail_len: c.trap_tail_len.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end()),
        interior: InteriorMode::parse_key(&c.interior),
        interior_palette: fractadyne_color::preset_by_id(&c.interior_palette),
        interior_color: c.interior_color,
        interior_fit: c.interior_fit,
        period_shade: PeriodShade::parse_key(&c.interior_period_shade).unwrap_or_default(),
        period_strength: period_strength_of(c.interior_period_strength),
        palette_aa: c.palette_aa,
        palette_adjust: fractadyne_color::adjust::PaletteAdjust {
            brightness: c.palette_brightness,
            contrast: c.palette_contrast,
            saturation: c.palette_saturation,
        }
        .clamped(),
        palette_oklab: c.palette_oklab,
        julia_linked: c.julia_linked,
        normalize: args.iter().any(|a| a == "--normalize"),
        normalize_live: c.normalize_live,
        normalize_fit: c.normalize_fit,
        transfer: {
            let asked = args.iter().any(|a| a == "--log-palette");
            // ⚠`--log-palette` only chooses HOW the normalized mapping spreads the
            // palette; with no normalization there is no mapping and it changes nothing.
            // Say so rather than letting a supplied option be silently inert — the same
            // rule the silent-CLI-defaults audit applied to every other option.
            if asked
                && !args.iter().any(|a| a == "--normalize")
                && !c.normalize_live
            {
                eprintln!(
                    "fractadyne: --log-palette has no effect without normalization — \
                     add --normalize (or enable Color ▸ Normalize deep colors)."
                );
            }
            if asked { fractadyne_core::coloring::Transfer::Log } else { transfer_of_spec(c) }
        },
        wrap: fractadyne_core::coloring::Wrap::parse_key(&c.wrap).unwrap_or_default(),
        band_texture: fractadyne_core::coloring::BandTexture::parse_key(&c.band_texture).unwrap_or_default(),
        band_texture_amount: band_texture_amount_of(c.band_texture_amount),
        band_texture_near: band_texture_near_of(c.band_texture_near),
        stat_layer: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_layer).unwrap_or_default(),
        stat_layer_blend: fractadyne_core::coloring::BlendMode::parse_key(&c.stat_layer_blend).unwrap_or_default(),
        stat_layer_contrast: stat_layer_contrast_of(c.stat_layer_contrast),
        stat_layer_opacity: stat_layer_opacity_of(c.stat_layer_opacity),
        stat_bump: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_bump).unwrap_or_default(),
        stat_bump_height: stat_bump_height_of(c.stat_bump_height),
        stat_gloss: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_gloss).unwrap_or_default(),
        stat_gloss_amount: stat_gloss_amount_of(c.stat_gloss_amount),
        angle_phase: angle_phase_of(c.angle_phase),
        binary_decomposition: c.binary_decomposition,
        binary_strength: binary_strength_of(c.binary_decomposition_strength),
        rays: c.equipotential_rays,
        steps: c.steps.min(fractadyne_core::coloring::MAX_STEPS),
        equalize: equalize_of(c.equalize),
        orbit_stats_override: None,
        hook: Default::default(),
    }
}

/// The effects a session restores (see [`coloring_from_session`]).
pub(crate) fn effects_from_session(s: &fractadyne_state::SessionState) -> EffectsConfig {
    EffectsConfig {
        light: s.coloring.light,
        light_angle: s.coloring.light_angle,
        light_height: s.coloring.light_height,
        light_anim: s.light_anim,
        light_steep: s.coloring.light_steep,
        light_steep_px: s.coloring.light_steep_px.clamp(*slider_range::RELIEF_STEEP_PX.start(), *slider_range::RELIEF_STEEP_PX.end()),
        light_highlight: s.coloring.light_highlight.clamp(*slider_range::RELIEF_HIGHLIGHT.start(), *slider_range::RELIEF_HIGHLIGHT.end()),
        light_shininess: s.coloring.light_shininess.clamp(*slider_range::RELIEF_SHININESS.start(), *slider_range::RELIEF_SHININESS.end()),
        light_highlight_color: s.coloring.light_highlight_color,
        de: s.coloring.de,
        de_strength: s.coloring.de_strength,
        de_width: s.coloring.de_width,
        de_anim: s.de_anim,
        de_phase: 0.0,
        edge: s.coloring.edge,
        edge_inside: s.coloring.edge_inside,
        edge_width: s.coloring.edge_width.clamp(*slider_range::EDGE_WIDTH.start(), *slider_range::EDGE_WIDTH.end()),
        edge_strength: s.coloring.edge_strength.clamp(0.0, 1.0),
        edge_curve: fractadyne_core::coloring::EdgeCurve::parse_key(&s.coloring.edge_curve).unwrap_or_default(),
        edge_color: s.coloring.edge_color,
        grid: s.coloring.equipotentials,
        grid_spacing: s.coloring.equipotential_spacing.clamp(*slider_range::GRID_SPACING.start(), *slider_range::GRID_SPACING.end()),
        grid_width: s.coloring.equipotential_width.clamp(*slider_range::GRID_WIDTH.start(), *slider_range::GRID_WIDTH.end()),
        grid_strength: s.coloring.equipotential_strength.clamp(0.0, 1.0),
        grid_color: s.coloring.equipotential_color,
    }
}

impl FractadyneApp {
    /// The coloring as saved and sent ([`fractadyne_state::ColoringSpec`], coloring plan B4): the
    /// one place the app's live settings (`ColoringConfig`, `EffectsConfig`) become it. The session
    /// saves it, and a farm job carries it.
    pub(crate) fn coloring_spec(&self) -> fractadyne_state::ColoringSpec {
        // The square plate's second modes, their numbers (2, 5) while off (they are not kept then).
        let second = |p: TrapPlace| {
            p.waves
                .mode2
                .unwrap_or(fractadyne_core::coloring::PLATE_MODE2_DEFAULT)
        };
        let (mode2, inside_mode2) = (
            second(self.coloring.trap_place),
            second(self.coloring.interior_trap_place),
        );
        fractadyne_state::ColoringSpec {
            palette_idx: fractadyne_color::legacy_number_of(self.coloring.palette_idx)
                .unwrap_or(self.coloring.palette_idx),
            palette_id: fractadyne_color::PRESETS
                [self.coloring.palette_idx.min(fractadyne_color::PRESETS.len() - 1)]
            .id
            .to_string(),
            cycle: self.coloring.cycle,
            iter_div: self.coloring.iter_div,
            offset: self.coloring.offset,
            // One form a curve (C2): log as older builds write and read it, `log_palette` (with
            // `transfer` linear); the others by key. A view never states the curve twice.
            log_palette: self.coloring.transfer == fractadyne_core::coloring::Transfer::Log,
            transfer: if self.coloring.transfer == fractadyne_core::coloring::Transfer::Log { fractadyne_core::coloring::Transfer::Linear.key() } else { self.coloring.transfer.key() }.to_string(),
            wrap: self.coloring.wrap.key().to_string(),
            band_texture: match self.coloring.band_texture {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            band_texture_amount: self.coloring.band_texture_amount,
            band_texture_near: self.coloring.band_texture_near,
            stat_layer: match self.coloring.stat_layer {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_layer_blend: match self.coloring.stat_layer_blend {
                fractadyne_core::coloring::BlendMode::HardLight => String::new(),
                b => b.key().to_string(),
            },
            stat_layer_contrast: self.coloring.stat_layer_contrast,
            stat_layer_opacity: self.coloring.stat_layer_opacity,
            stat_bump: match self.coloring.stat_bump {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_bump_height: self.coloring.stat_bump_height,
            stat_gloss: match self.coloring.stat_gloss {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_gloss_amount: self.coloring.stat_gloss_amount,
            angle_phase: self.coloring.angle_phase,
            binary_decomposition: self.coloring.binary_decomposition,
            binary_decomposition_strength: self.coloring.binary_strength,
            steps: self.coloring.steps,
            normalize_live: self.coloring.normalize_live,
            normalize_fit: self.coloring.normalize_fit,
            light: self.effects.light,
            light_angle: self.effects.light_angle,
            light_height: self.effects.light_height,
            light_steep: self.effects.light_steep,
            light_steep_px: self.effects.light_steep_px,
            light_highlight: self.effects.light_highlight,
            light_shininess: self.effects.light_shininess,
            light_highlight_color: self.effects.light_highlight_color,
            de: self.effects.de,
            de_strength: self.effects.de_strength,
            de_width: self.effects.de_width,
            edge: self.effects.edge,
            edge_inside: self.effects.edge_inside,
            edge_width: self.effects.edge_width,
            edge_strength: self.effects.edge_strength,
            edge_curve: self.effects.edge_curve.key().to_string(),
            edge_color: self.effects.edge_color,
            equipotentials: self.effects.grid,
            equipotential_spacing: self.effects.grid_spacing,
            equipotential_width: self.effects.grid_width,
            equipotential_strength: self.effects.grid_strength,
            equipotential_color: self.effects.grid_color,
            equipotential_rays: self.coloring.rays,
            color_method: self.coloring.color_method.key().to_string(),
            stripe_freq: self.coloring.stripe_freq,
            stripe_tail: self.coloring.stripe_tail,
            stripe_tail_len: self.coloring.stripe_tail_len,
            orbit_shape: self.coloring.orbit_shape.key().to_string(),
            shape_tail: self.coloring.shape_tail,
            shape_tail_len: self.coloring.shape_tail_len,
            trap_type: self.coloring.trap_type.key().to_string(),
            trap_x: self.coloring.trap_place.center[0],
            trap_y: self.coloring.trap_place.center[1],
            trap_rotation: self.coloring.trap_place.rotation,
            trap_size: self.coloring.trap_place.size,
            trap_phase: self.coloring.trap_place.phase,
            trap_pivot_x: self.coloring.trap_place.pivot[0],
            trap_pivot_y: self.coloring.trap_place.pivot[1],
            trap_harmonics: self.coloring.trap_place.harmonics,
            trap_sine_harmonics: self.coloring.trap_place.sine_harmonics,
            trap_wave: self.coloring.trap_place.waves.wave.key().to_string(),
            trap_lobes: self.coloring.trap_place.waves.lobes,
            trap_amplitude: self.coloring.trap_place.waves.amplitude,
            trap_rings: self.coloring.trap_place.waves.rings,
            trap_sides: self.coloring.trap_place.waves.sides,
            trap_edge_mode: self.coloring.trap_place.waves.edge_mode,
            trap_edges: self.coloring.trap_place.waves.edges.key().to_string(),
            trap_mode_m: self.coloring.trap_place.waves.mode[0],
            trap_mode_n: self.coloring.trap_place.waves.mode[1],
            trap_drum: self.coloring.trap_place.waves.drum.key().to_string(),
            trap_mode2: self.coloring.trap_place.waves.mode2.is_some(),
            trap_mode2_m: mode2[0],
            trap_mode2_n: mode2[1],
            interior_trap: self.coloring.interior_trap.map_or(String::new(), |t| t.key().to_string()),
            interior_trap_x: self.coloring.interior_trap_place.center[0],
            interior_trap_y: self.coloring.interior_trap_place.center[1],
            interior_trap_rotation: self.coloring.interior_trap_place.rotation,
            interior_trap_size: self.coloring.interior_trap_place.size,
            interior_trap_phase: self.coloring.interior_trap_place.phase,
            interior_trap_pivot_x: self.coloring.interior_trap_place.pivot[0],
            interior_trap_pivot_y: self.coloring.interior_trap_place.pivot[1],
            interior_trap_harmonics: self.coloring.interior_trap_place.harmonics,
            interior_trap_sine_harmonics: self.coloring.interior_trap_place.sine_harmonics,
            interior_trap_wave: self
                .coloring
                .interior_trap_place
                .waves
                .wave
                .key()
                .to_string(),
            interior_trap_lobes: self.coloring.interior_trap_place.waves.lobes,
            interior_trap_amplitude: self.coloring.interior_trap_place.waves.amplitude,
            interior_trap_rings: self.coloring.interior_trap_place.waves.rings,
            interior_trap_sides: self.coloring.interior_trap_place.waves.sides,
            interior_trap_edge_mode: self.coloring.interior_trap_place.waves.edge_mode,
            interior_trap_edges: self.coloring.interior_trap_place.waves.edges.key().to_string(),
            interior_trap_mode_m: self.coloring.interior_trap_place.waves.mode[0],
            interior_trap_mode_n: self.coloring.interior_trap_place.waves.mode[1],
            interior_trap_drum: self
                .coloring
                .interior_trap_place
                .waves
                .drum
                .key()
                .to_string(),
            interior_trap_mode2: self.coloring.interior_trap_place.waves.mode2.is_some(),
            interior_trap_mode2_m: inside_mode2[0],
            interior_trap_mode2_n: inside_mode2[1],
            trap_outline: self.coloring.trap_outline.as_ref().map_or_else(String::new, |o| o.text().to_string()),
            trap_outline_name: self.coloring.trap_outline_name.clone(),
            trap_tail: self.coloring.trap_tail,
            trap_tail_len: self.coloring.trap_tail_len,
            custom_palette: self.coloring.custom_palette.clone(),
            custom_palette_flat: self.coloring.custom_palette_flat,
            custom_segments: self.coloring.custom_segments.clone(),
            use_custom_palette: self.coloring.use_custom_palette,
            use_duotone: self.coloring.use_duotone,
            use_binary: self.coloring.use_binary,
            duotone_lo: self.coloring.duotone_lo,
            duotone_hi: self.coloring.duotone_hi,
            interior: self.coloring.interior.map(|m| m.key().to_string()).unwrap_or_default(),
            interior_palette: self
                .coloring
                .interior_palette
                .map(|i| fractadyne_color::PRESETS[i.min(fractadyne_color::PRESETS.len() - 1)].id.to_string())
                .unwrap_or_default(),
            interior_color: self.coloring.interior_color,
            interior_fit: self.coloring.interior_fit,
            interior_period_shade: self.coloring.period_shade.key().to_string(),
            interior_period_strength: self.coloring.period_strength,
            palette_aa: self.coloring.palette_aa,
            palette_brightness: self.coloring.palette_adjust.brightness,
            palette_contrast: self.coloring.palette_adjust.contrast,
            palette_saturation: self.coloring.palette_adjust.saturation,
            julia_linked: self.coloring.julia_linked,
            equalize: self.coloring.equalize,
            palette_oklab: self.coloring.palette_oklab,
            coloring_hook: self.coloring.hook.active.as_ref().map(|h| h.text.clone()).unwrap_or_default(),
            coloring_hook_params: match self.coloring.hook.active {
                Some(_) => self.coloring.hook.params.to_vec(),
                None => Vec::new(),
            },
        }
    }

    /// Put a [`fractadyne_state::ColoringSpec`] into the app's live settings: the inverse of
    /// [`Self::coloring_spec`] (B4), what a view's coloring and the harnesses set through. The
    /// palette resolves by its id, else by its older number; a changed custom gradient bumps
    /// `palette_rev`, as every gradient edit does. (Start-up reads the same fields from the session
    /// in `new`, where the command line's `--log-palette` joins in.)
    pub(crate) fn apply_coloring_spec(&mut self, s: &fractadyne_state::ColoringSpec) {
        let c = &mut self.coloring;
        let gradient_changed = c.custom_palette != s.custom_palette
            || c.custom_palette_flat != s.custom_palette_flat
            || c.custom_segments != s.custom_segments
            || c.use_custom_palette != s.use_custom_palette;
        c.palette_idx = fractadyne_color::preset_by_id(&s.palette_id)
            .or_else(|| fractadyne_color::preset_by_legacy_number(s.palette_idx))
            .unwrap_or(0);
        c.cycle = s.cycle;
        c.iter_div = s.iter_div.clamp(1, fractadyne_state::ITER_DIV_MAX);
        c.offset = s.offset;
        c.transfer = transfer_of_spec(s);
        c.wrap = fractadyne_core::coloring::Wrap::parse_key(&s.wrap).unwrap_or_default();
        c.band_texture = fractadyne_core::coloring::BandTexture::parse_key(&s.band_texture).unwrap_or_default();
        c.band_texture_amount = band_texture_amount_of(s.band_texture_amount);
        c.band_texture_near = band_texture_near_of(s.band_texture_near);
        c.stat_layer = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_layer).unwrap_or_default();
        c.stat_layer_blend = fractadyne_core::coloring::BlendMode::parse_key(&s.stat_layer_blend).unwrap_or_default();
        c.stat_layer_contrast = stat_layer_contrast_of(s.stat_layer_contrast);
        c.stat_layer_opacity = stat_layer_opacity_of(s.stat_layer_opacity);
        c.stat_bump = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_bump).unwrap_or_default();
        c.stat_bump_height = stat_bump_height_of(s.stat_bump_height);
        c.stat_gloss = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_gloss).unwrap_or_default();
        c.stat_gloss_amount = stat_gloss_amount_of(s.stat_gloss_amount);
        c.angle_phase = angle_phase_of(s.angle_phase);
        c.binary_decomposition = s.binary_decomposition;
        c.binary_strength = binary_strength_of(s.binary_decomposition_strength);
        c.rays = s.equipotential_rays;
        c.steps = s.steps.min(fractadyne_core::coloring::MAX_STEPS);
        c.equalize = equalize_of(s.equalize);
        c.normalize_live = s.normalize_live;
        c.normalize_fit = s.normalize_fit;
        c.color_method = ColorMethod::from_key(&s.color_method);
        c.stripe_freq = s.stripe_freq;
        c.stripe_tail = s.stripe_tail;
        c.stripe_tail_len = s.stripe_tail_len.clamp(4, 1 << 20);
        c.orbit_shape =
            fractadyne_core::coloring::ShapeKind::parse_key(&s.orbit_shape).unwrap_or_default();
        c.shape_tail = s.shape_tail;
        c.shape_tail_len = s.shape_tail_len.clamp(4, 1 << 20);
        c.trap_type = TrapType::from_key(&s.trap_type);
        c.trap_place = trap_place_of(s);
        c.interior_trap = TrapType::parse_key(&s.interior_trap);
        c.interior_trap_place = interior_trap_place_of(s);
        c.trap_tail = s.trap_tail;
        c.trap_tail_len = s.trap_tail_len.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end());
        // The outline, parsed again only when its text changed (that builds its grid).
        if c.trap_outline.as_ref().map_or("", |o| o.text()) == s.trap_outline {
            c.trap_outline_name = s.trap_outline_name.clone();
        } else {
            let o = crate::trap_outline::outline_from_text(&s.trap_outline, &s.trap_outline_name);
            c.set_outline(o, s.trap_outline_name.clone());
        }
        c.custom_palette = s.custom_palette.clone();
        c.custom_palette_flat = s.custom_palette_flat;
        c.custom_segments = s.custom_segments.clone();
        c.use_custom_palette = s.use_custom_palette;
        c.use_duotone = s.use_duotone;
        c.use_binary = s.use_binary;
        c.duotone_lo = s.duotone_lo;
        c.duotone_hi = s.duotone_hi;
        c.interior = InteriorMode::parse_key(&s.interior);
        c.interior_palette = fractadyne_color::preset_by_id(&s.interior_palette);
        c.interior_color = s.interior_color.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
        c.interior_fit = s.interior_fit;
        c.period_shade = PeriodShade::parse_key(&s.interior_period_shade).unwrap_or_default();
        c.period_strength = period_strength_of(s.interior_period_strength);
        c.palette_aa = s.palette_aa;
        c.palette_adjust = fractadyne_color::adjust::PaletteAdjust {
            brightness: s.palette_brightness,
            contrast: s.palette_contrast,
            saturation: s.palette_saturation,
        }
        .clamped();
        c.palette_oklab = s.palette_oklab;
        c.julia_linked = s.julia_linked;
        // The coloring hook (B10): another text replaces the hook in use (a view's or a job's hook
        // is not watched: it has no file); none turns it off; the same text keeps it, and its file.
        if s.coloring_hook.is_empty() {
            c.hook.turn_off();
        } else if c.hook.active.as_ref().is_some_and(|h| h.text == s.coloring_hook) {
            if s.coloring_hook_params.len() == c.hook.params.len() && s.coloring_hook_params.iter().all(|v| v.is_finite()) {
                c.hook.params.copy_from_slice(&s.coloring_hook_params);
            }
        } else if let Err(e) = c.hook.set_text(&s.coloring_hook, Some(&s.coloring_hook_params), None) {
            diag::log_line("hook", &format!("the coloring hook does not build, so it is off: {e}"));
            c.hook.turn_off();
        }
        if gradient_changed {
            c.palette_rev = c.palette_rev.wrapping_add(1);
        }
        let e = &mut self.effects;
        e.light = s.light;
        e.light_angle = s.light_angle;
        e.light_height = s.light_height;
        e.light_steep = s.light_steep;
        e.light_steep_px = s.light_steep_px;
        e.light_highlight = s.light_highlight;
        e.light_shininess = s.light_shininess;
        e.light_highlight_color = s.light_highlight_color;
        e.de = s.de;
        e.de_strength = s.de_strength;
        e.de_width = s.de_width;
        e.edge = s.edge;
        e.edge_inside = s.edge_inside;
        e.edge_width = s.edge_width;
        e.edge_strength = s.edge_strength;
        e.edge_curve = fractadyne_core::coloring::EdgeCurve::parse_key(&s.edge_curve).unwrap_or_default();
        e.edge_color = s.edge_color;
        e.grid = s.equipotentials;
        e.grid_spacing = s.equipotential_spacing;
        e.grid_width = s.equipotential_width;
        e.grid_strength = s.equipotential_strength;
        e.grid_color = s.equipotential_color;
    }
}

impl FractadyneApp {

    /// Palette-cycle scaling for the GPU. The bounded statistical methods (stripe /
    /// triangle-inequality / decomposition) produce a 0..1 value, so they want a few
    /// cycles across the palette; the unbounded ones (iteration / trap / distance) use
    /// the fine per-unit scaling, and the iteration count (Smooth) is also divided by
    /// "Divide iterations".
    ///
    /// ⭐Every fixed (not normalized) colorer reads its rate from here — the live view, exports,
    /// the farm's renders through the session, the Misiurewicz thumbnails — and so does the
    /// normalization guard, which judges aliasing at this rate. So dividing here is dividing
    /// everywhere, and the shader is unchanged: it already multiplies by the rate.
    /// The palette rate the view is colored at: the shown method's (a method sheet preview,
    /// `shown_method`). An export asks [`Self::color_cycle_for`] the chosen method.
    pub(crate) fn color_cycle(&self) -> f32 {
        self.color_cycle_for(self.shown_method())
    }

    /// The palette anti-aliasing a frame is colored with (coloring plan C8): the view's setting, the
    /// footprint from the distance estimate, unless `FRACTADYNE_PALETTE_AA` overrides it.
    pub(crate) fn palette_aa(&self) -> fractadyne_gpu::PaletteAa {
        crate::palette_aa_override().unwrap_or(if self.coloring.palette_aa {
            fractadyne_gpu::PaletteAa::Distance
        } else {
            fractadyne_gpu::PaletteAa::Off
        })
    }

    /// [`Self::color_cycle`] for another method, with the Cycle slider as it is: the method sheet
    /// colors each cell at the rate choosing that method would give it (coloring plan B7).
    pub(crate) fn color_cycle_for(&self, method: ColorMethod) -> f32 {
        match method {
            ColorMethod::Fringe => fringe_sweeps(self.coloring.cycle),
            m if m.bounded_value() => 0.5 + self.coloring.cycle * 4.0,
            ColorMethod::Smooth => smooth_color_rate(self.coloring.cycle, self.coloring.iter_div),
            _ => 0.004 + self.coloring.cycle * 0.06,
        }
    }

    /// Whether "Divide iterations" changes the picture: only the Smooth method colors the
    /// iteration count, and a range fit ("Always fit range") maps whatever the count is onto the
    /// same palette sweeps, so dividing it first changes nothing there.
    pub(crate) fn iter_div_applies(&self) -> bool {
        self.coloring.color_method == ColorMethod::Smooth && !self.coloring.normalize_fit
    }

    /// The palette in play, as a segment gradient.
    ///
    /// ⭐**Every palette source in the app converges here**, and nothing downstream branches on
    /// which one it was: the morphing random gradient, binary, duotone, the custom editor and the
    /// presets all become one [`Gradient`](fractadyne_color::segment::Gradient), which
    /// [`Self::active_lut`] bakes into the table the shader fetches from. That is the point of the
    /// design in `design/palette-import.md` §4 — the eight-stop uniform walk is gone, so a
    /// 256-band `.map` or a curved GIMP blend costs exactly what a preset costs.
    pub(crate) fn active_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.anim.palette_anim == PaletteAnim::Random {
            let (packed, n) = self.anim.random_palette.current();
            Gradient::from_packed("Random", &packed, n)
        } else {
            self.chosen_gradient()
        }
    }

    /// The palette the user CHOSE — preset, custom, duotone or binary — whatever the random morph
    /// is doing. What "Edit gradient…" copies in when it opens on something other than a custom
    /// gradient.
    pub(crate) fn chosen_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.coloring.use_binary {
            // Flat exterior: one color everywhere (interior uses `lo`). A single stop makes a
            // flat gradient, which bakes to a nearest-fetch LUT — no interpolation to smear.
            Gradient::from_stops("Binary", &[(0.0, self.coloring.duotone_hi)])
        } else if self.coloring.use_duotone {
            // Smooth two-color ramp lo → hi → lo (seamless under cycling).
            let (lo, hi) = (self.coloring.duotone_lo, self.coloring.duotone_hi);
            Gradient::from_stops("Duotone", &[(0.0, lo), (0.5, hi), (1.0, lo)])
        } else if self.coloring.use_custom_palette {
            self.custom_gradient()
        } else {
            let p = &fractadyne_color::PRESETS[self.coloring.palette_idx];
            Gradient::from_stops(p.name, p.stops)
        }
    }

    /// The picker row being previewed, if it still names a gradient (a saved one can go away).
    pub(crate) fn previewed_row(&self) -> Option<crate::palette_preview::PaletteRow> {
        use crate::palette_preview::PaletteRow;
        self.coloring.palette_preview.shown().filter(|r| match *r {
            PaletteRow::Preset(i) => i < fractadyne_color::PRESETS.len(),
            PaletteRow::Saved(i) => i < self.saved_gradients.len(),
        })
    }

    /// The gradient a palette picker is previewing, built as choosing its row would build it.
    fn previewed_gradient(&self) -> Option<fractadyne_color::segment::Gradient> {
        use crate::palette_preview::PaletteRow;
        Some(match self.previewed_row()? {
            PaletteRow::Preset(i) => {
                let p = &fractadyne_color::PRESETS[i];
                fractadyne_color::segment::Gradient::from_stops(p.name, p.stops)
            }
            PaletteRow::Saved(i) => {
                let sg = &self.saved_gradients[i];
                segments_to_gradient(&sg.name, &sg.segment)
            }
        })
    }

    /// Settle the palette pickers' hover preview for this frame. Called after the menu bar and the
    /// panel have drawn (they are where the pickers report from) and BEFORE the central view builds
    /// its frame, so a preview shows in the frame its pause ran out in.
    pub(crate) fn settle_palette_preview(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let s = self.coloring.palette_preview.end_frame(now);
        // The inside's picker (the palette browser choosing for the inside), by the same rules.
        let inside = self.coloring.interior_preview.end_frame(now);
        let s = crate::palette_preview::Settle {
            changed: s.changed || inside.changed,
            wake_in: match (s.wake_in, inside.wake_in) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        };
        if s.changed {
            // The view below draws the change this frame (its LUT is baked every frame). The
            // overview map was refreshed earlier in the frame, so it catches up on the next one
            // (`update_minimap` keys on the preview too).
            ctx.request_repaint();
        }
        if let Some(t) = s.wake_in {
            crate::diag::repaint_after(ctx, std::time::Duration::from_secs_f64(t.max(0.0)));
        }
    }

    /// `g` baked into the table the GPU colors with: blended in OKLab under Blend in OKLab (C7,
    /// `Gradient::bake_oklab`), then the palette's brightness, contrast and saturation applied
    /// (`fractadyne_color::adjust`; neutral leaves the table as baked). Every bake that colors a
    /// picture goes through here: the view, the inside's palette, exports, the overview map, the
    /// palette browser's and the method sheet's thumbnails. The interface's swatches show a palette
    /// as it is.
    pub(crate) fn bake_palette(&self, g: &fractadyne_color::segment::Gradient) -> fractadyne_color::segment::Lut {
        let mut lut = if self.coloring.palette_oklab {
            g.bake_oklab(fractadyne_color::segment::LUT_SIZE)
        } else {
            g.bake(fractadyne_color::segment::LUT_SIZE)
        };
        self.coloring.palette_adjust.apply(&mut lut);
        lut
    }

    /// [`Self::bake_palette`]'s table with the blend between the display values whatever Blend in
    /// OKLab says: the uitest's control for that switch (C7).
    pub(crate) fn bake_palette_plain(&self, g: &fractadyne_color::segment::Gradient) -> Vec<[f32; 4]> {
        let mut lut = g.bake(fractadyne_color::segment::LUT_SIZE);
        self.coloring.palette_adjust.apply(&mut lut);
        lut.entries
    }

    /// Color ▸ Reset coloring settings (user, 2026-11-20): the numbers and switches one tunes, back
    /// to a new session's values: Cycle, Divide iterations, Offset, Brightness, Contrast, Saturation,
    /// Blend in OKLab (C7), Equalize (C6), "Normalize deep colors" with its two switches, the palette's anti-aliasing, and its animation
    /// and speed. The choices stay as they are: the method, the palettes (a custom gradient
    /// included), the inside and the trap's shape, the dual view's Julia link (C11), and the Effects
    /// section's settings.
    pub(crate) fn reset_coloring_settings(&mut self) {
        let d = fractadyne_state::ColoringSpec::default();
        let c = &mut self.coloring;
        c.cycle = d.cycle;
        c.iter_div = d.iter_div;
        c.offset = d.offset;
        c.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        c.palette_oklab = d.palette_oklab;
        c.normalize_live = d.normalize_live;
        c.normalize_fit = d.normalize_fit;
        // The Scale with the normalization switches it belongs to (C2; what the log checkbox was).
        // Wrap and Steps are choices, as the palette is: they stay.
        c.transfer = transfer_of_spec(&d);
        // Equalize colors with the Scale it mixes into (C6): a tuned value.
        c.equalize = d.equalize;
        c.palette_aa = d.palette_aa;
        self.anim.palette_anim = PaletteAnim::Off;
        self.anim.palette_anim_speed = fractadyne_state::SessionState::default().palette_anim_speed;
    }

    /// The palette's adjustment and its blend, hashed: zero bits for neutral values keep a signature
    /// what it was, and Blend in OKLab (C7) joins only when it is on.
    pub(crate) fn palette_adjust_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let a = self.coloring.palette_adjust;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (a.brightness.to_bits(), a.contrast.to_bits(), a.saturation.to_bits()).hash(&mut h);
        if self.coloring.palette_oklab {
            "oklab".hash(&mut h);
        }
        h.finish()
    }

    /// The baked palette handed to the GPU: `(entries, smooth)`.
    ///
    /// Baked on demand rather than cached — 1024 evaluations of a handful of segments is a few
    /// microseconds, and a cache would have to be invalidated by the random-palette animator, the
    /// editor, every preset swap and every duotone toggle. A stale palette cache is exactly the
    /// class of bug that is invisible until someone reports "the colors don't change".
    pub(crate) fn active_lut(&self) -> (std::sync::Arc<Vec<[f32; 4]>>, bool) {
        let lut = self.bake_palette(&self.active_gradient());
        (std::sync::Arc::new(lut.entries), lut.smooth)
    }

    /// How the inside of a frame colored by `method` is shaded (coloring plan B5): the view's
    /// interior for that method, and its palette baked whenever one is chosen, whatever the
    /// shading, so an atlas cell of another method finds it in the view's LUT buffer
    /// (`fractadyne_gpu::atlas`). The interior's rate is the orbit trap method's, its offset the
    /// palette's: an interior in the outside palette is colored as the trap method colors it.
    /// This is the CHOSEN inside, for exports; the screen reads [`Self::view_interior_shade`].
    pub(crate) fn interior_shade_for(&self, method: ColorMethod, view: usize) -> fractadyne_gpu::InteriorShade {
        self.interior_shade_with(method, view, self.coloring.interior_palette)
    }

    /// [`Self::interior_shade_for`] as the SCREEN shows it: with the inside's palette a picker is
    /// previewing ([`Self::shown_interior_palette`]). The live views and the overview map read this.
    pub(crate) fn view_interior_shade(&self, method: ColorMethod, view: usize) -> fractadyne_gpu::InteriorShade {
        self.interior_shade_with(method, view, self.shown_interior_palette())
    }

    /// The inside's palette the screen shows: the one a picker previews while it chooses for the
    /// inside, else the chosen one. ⭐A preview is never a choice (`crate::palette_preview`): exports,
    /// saved views and the session read `interior_palette`.
    pub(crate) fn shown_interior_palette(&self) -> Option<usize> {
        use crate::palette_preview::InsideRow;
        match self.coloring.interior_preview.shown() {
            Some(InsideRow::Same) => None,
            Some(InsideRow::Preset(i)) if i < fractadyne_color::PRESETS.len() => Some(i),
            _ => self.coloring.interior_palette,
        }
    }

    fn interior_shade_with(&self, method: ColorMethod, view: usize, palette: Option<usize>) -> fractadyne_gpu::InteriorShade {
        let lut = palette.map(|i| {
            let p = &fractadyne_color::PRESETS[i.min(fractadyne_color::PRESETS.len() - 1)];
            self.bake_palette(&fractadyne_color::segment::Gradient::from_stops(p.name, p.stops))
        });
        // Fitted (C4): the view's measured inside window over `INSIDE_FIT_CYCLES` sweeps; until one
        // is measured, and in a render with no live view, the fixed rate.
        let shading = self.interior_shading_with(method, palette);
        let (cycle, offset) = match self.inside_window(view).filter(|_| self.inside_fits(shading)) {
            Some((lo, hi)) => render::inside_fit_map(lo, hi, self.coloring.offset),
            // The basins' count is in periods (D4): its own rate, the prototype's.
            None if shading == InteriorShading::Basin => (BASIN_CYCLE, self.coloring.offset),
            // The distance's log2 in pixels (G1): its own rate.
            None if shading == InteriorShading::Distance => (DISTANCE_CYCLE, self.coloring.offset),
            // The orbit's shape (§15) until its window is measured: the method's own rate.
            None if shading == InteriorShading::Shape => (self.color_cycle_for(ColorMethod::OrbitShape), self.coloring.offset),
            None => (self.color_cycle_for(ColorMethod::OrbitTrap), self.coloring.offset),
        };
        // The period's shading by the trap (D3): across the inside's measured window of trap values
        // where there is one (the trap inside's fit's, C4), else a fixed window.
        let period_trap = match self
            .inside_window(view)
            .filter(|_| shading == InteriorShading::PeriodTrap)
        {
            Some((lo, hi)) => [
                lo,
                1.0 / (hi - lo).max(1.0 / fractadyne_gpu::TRAP_HIST_PER_UNIT),
            ],
            None => fractadyne_gpu::PERIOD_TRAP_WINDOW,
        };
        fractadyne_gpu::InteriorShade {
            shading,
            lut_smooth: lut.as_ref().is_none_or(|l| l.smooth),
            lut: lut.map(|l| std::sync::Arc::new(l.entries)),
            cycle,
            offset,
            period_strength: self.coloring.period_strength,
            period_trap,
        }
    }

    /// The inside's trap window view `view`'s fit spans (C4): the shown one, else the one fed.
    pub(crate) fn inside_window(&self, view: usize) -> Option<(f32, f32)> {
        self.perf.inside_shown[view.min(1)].or(self.perf.inside_pal[view.min(1)])
    }

    /// Whether the inside's fit colors the frame on screen: the inside of the shown method fits its
    /// own range ([`Self::inside_fits`]). Its windows then count as the frame's coloring.
    pub(crate) fn inside_fit_active(&self) -> bool {
        self.inside_fits(self.interior_shading_shown(self.shown_method()))
    }

    /// Whether an inside shaded `shading` spans its palette over its own measured range (the 1st to
    /// 99th percentiles of `CTR_TRAP_HIST_IN`): the trap's with its fit ticked (C4), the orbit's
    /// shape always, as the Orbit shape method's outside is (§15).
    pub(crate) fn inside_fits(&self, shading: InteriorShading) -> bool {
        shading == InteriorShading::Shape || (self.coloring.interior_fit && shading == InteriorShading::Trap)
    }

    /// [`Self::interior_shade_for`]'s shading alone, as chosen.
    pub(crate) fn interior_shading_for(&self, method: ColorMethod) -> InteriorShading {
        self.interior_shading_with(method, self.coloring.interior_palette)
    }

    /// The shading as the screen shows it ([`Self::shown_interior_palette`]): an atlas cell's, which
    /// takes the view's palette.
    pub(crate) fn interior_shading_shown(&self, method: ColorMethod) -> InteriorShading {
        self.interior_shading_with(method, self.shown_interior_palette())
    }

    /// The shading for `method` with the inside palette `palette`: the trap method's own inside
    /// keeps its exact path unless the inside has colors of its own (a palette, or its fit).
    pub(crate) fn interior_shading_with(&self, method: ColorMethod, palette: Option<usize>) -> InteriorShading {
        let own_colors = palette.is_some() || self.coloring.interior_fit || self.coloring.trap().inside.is_some() && self.coloring.inside_trap_on(method);
        InteriorShading::for_view(
            self.coloring.interior_of(method),
            method,
            own_colors,
            self.coloring.period_shade,
        )
    }

    /// In-set (interior) color for the GPU. Binary/duotone use the chosen `lo` color so the
    /// set reads as one solid color; otherwise the view's own (C1). ⚠A Life universe and an
    /// L-system draw their background with it, so they keep the near-black they always had.
    pub(crate) fn interior_color(&self) -> [f32; 4] {
        let [r, g, b] = if self.coloring.use_binary || self.coloring.use_duotone {
            self.coloring.duotone_lo
        } else {
            self.family_interior_color()
        };
        [r, g, b, 1.0]
    }

    /// The solid inside of a palette that is not Duotone or Binary: the view's chosen color for an
    /// escape-time family, the old near-black for a Life universe or an L-system.
    fn family_interior_color(&self) -> [f32; 3] {
        if self.fractal.is_escape_time() {
            self.coloring.interior_color
        } else {
            fractadyne_state::default_interior_color()
        }
    }

    /// The palette the SCREEN shows: [`Self::active_lut`], unless a palette picker is previewing a
    /// row.
    ///
    /// ⚠⚠**Only the on-screen views and the overview map read this; exports, snapshots and
    /// bookmark thumbnails read `active_lut`.** A preview is not a choice: a shortcut pressed while
    /// the pointer rests on a row would otherwise save a picture in a palette the user never picked,
    /// beside settings that say otherwise.
    /// ⚠Below the random morph, as a pick is: a preview shows what choosing the row WOULD show.
    pub(crate) fn view_lut(&self) -> (std::sync::Arc<Vec<[f32; 4]>>, bool) {
        match self.previewed_gradient() {
            Some(g) if self.anim.palette_anim != PaletteAnim::Random => {
                let lut = self.bake_palette(&g);
                (std::sync::Arc::new(lut.entries), lut.smooth)
            }
            _ => self.active_lut(),
        }
    }

    /// The interior color the SCREEN shows: a previewed row is shown as choosing it would show it,
    /// which leaves Binary/Duotone and their interior color too. See [`Self::view_lut`].
    pub(crate) fn view_interior_color(&self) -> [f32; 4] {
        if self.previewed_row().is_some() {
            let [r, g, b] = self.family_interior_color();
            [r, g, b, 1.0]
        } else {
            self.interior_color()
        }
    }
}

impl FractadyneApp {
    /// Whether a wave trap's phase is turning on screen: Animate the phase on, at a Speed above 0,
    /// with a trap that has a phase drawn, and not held by Pause all (stage B10). Each step is a new
    /// picture to calculate, so the settle's supersampling stays at 1x meanwhile, as during a tour
    /// (`aa_target`); held, the picture settles in full.
    pub(crate) fn trap_phase_animating(&self) -> bool {
        self.animation_on(animating::Animation::TrapPhase)
            && !self.animation_held(animating::Animation::TrapPhase)
    }

    /// Whether the picture shows a trap with a phase (the sine wave, the square wave): the coloring
    /// reads the trap (the Orbit trap method, or an inside colored by the trap) and its shape, or the
    /// inside's own, has one. What the phase animation needs to be worth a frame.
    pub(crate) fn phased_trap_drawn(&self) -> bool {
        let c = &self.coloring;
        let reads = c.color_method == ColorMethod::OrbitTrap || c.inside_reads_trap(c.color_method);
        let t = c.trap();
        // The settings themselves for the pivot: the trap's placement has it folded into its center.
        reads
            && (c.trap_place.takes_phase(t.shape)
                || t.inside
                    .is_some_and(|(s, _)| c.interior_trap_place.takes_phase(s)))
    }

    /// Advance the palette animation for this frame (offset shift, or random morph), and the glow's,
    /// the light's and a trap phase's. One held by Pause all (stage B10, `animating`) neither moves
    /// nor asks for a frame.
    pub(crate) fn advance_palette_anim(&mut self, ctx: &egui::Context) {
        use animating::Animation as A;
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1) as f32;
        // Distance-estimate glow cycling — flows the contour bands (independent of the
        // palette animation; its own Speed since stage B5). Phase is in cycles, period 1.
        if self.animation_on(A::Glow) && !self.animation_held(A::Glow) {
            self.effects.de_phase = (self.effects.de_phase + self.anim.glow_flow_speed * dt).rem_euclid(1.0);
            self.schedule_repaint(ctx);
        }
        // Rotate the relief light direction (cheap — it's a color-pass param), at its own Speed.
        if self.animation_on(A::Light) && !self.animation_held(A::Light) {
            self.effects.light_angle = (self.effects.light_angle + self.anim.light_spin_speed * dt * 360.0).rem_euclid(360.0);
            self.schedule_repaint(ctx);
        }
        // Cycle a wave trap's phase (user 2026-11-25): a trap setting, so every step iterates the
        // view again, the method's trap and the inside's own alike.
        //
        // ⭐ONE STEP PER FINISHED PICTURE (user 2026-11-25: "it seems to be blocky"). Stepped every
        // frame, the trap changed under every frame: each one re-armed the settle grid, so only its
        // coarse arm frame was ever drawn, priced like a frame of motion (one refresh's worth of
        // steps) — measured on the user's session, 1042x632 of a 1575x956 panel, and half the
        // panel's resolution in their larger window. Now the phase steps once every view shown has
        // finished a grid for the phase in force (`Perf::grid_done`) with nothing of it left in the
        // GPU queue; meanwhile the last finished picture stays on screen while the next one forms.
        // The step covers the time since the last one at the phase's own Speed, up to
        // `TRAP_PHASE_STEP_MAX` so a slow view turns slowly rather than in jumps.
        if self.trap_phase_animating() {
            let now = ctx.input(|i| i.time);
            let views: &[usize] = if self.dual { &[0, 1] } else { &[0] };
            let ready = views.iter().all(|&v| {
                self.perf.grid_done[v].is_some() && self.perf.grid_done[v] != self.anim.phase_stepped[v] && self.perf.view_outstanding(v) == 0
            });
            // After Resume (stage B10): this frame only starts the clock, so the time held is not a
            // step's worth. ⚠Not a step of 0 now: that would spend the finished picture it waits
            // for, and a phase that does not change draws no new one, so it stalled until
            // `TRAP_PHASE_WAIT_MAX` (the `animating-resume` walk step, 2026-12-18).
            if self.anim.phase_step_at.is_nan() {
                self.anim.phase_step_at = now;
            } else if let Some(step) = trap_phase_step(ready, now - self.anim.phase_step_at, self.anim.trap_phase_speed) {
                for (shape, place) in [
                    (Some(self.coloring.trap_type), &mut self.coloring.trap_place),
                    (self.coloring.interior_trap, &mut self.coloring.interior_trap_place),
                ] {
                    if shape.is_some_and(|s| place.takes_phase(s)) {
                        place.phase = fractadyne_core::coloring::wrap_degrees(place.phase + step);
                    }
                }
                self.anim.phase_stepped = self.perf.grid_done;
                self.anim.phase_step_at = now;
            }
            self.schedule_repaint(ctx);
        }
        if !self.animation_on(A::Palette) || self.animation_held(A::Palette) {
            return;
        }
        let step = self.anim.palette_anim_speed * dt;
        match self.anim.palette_anim {
            PaletteAnim::Random => self.anim.random_palette.advance(dt, self.anim.palette_anim_speed),
            mode => {
                let (o, d) = palette_anim_step(mode, self.coloring.offset, self.anim.anim_dir, step);
                self.coloring.offset = o;
                self.anim.anim_dir = d;
            }
        }
        self.schedule_repaint(ctx);
    }

    /// Advance the orbit racing-dot animation (position along the path + hue).
    pub(crate) fn advance_orbit_anim(&mut self, ctx: &egui::Context) {
        use animating::Animation as A;
        if !self.animation_on(A::OrbitDot) || self.animation_held(A::OrbitDot) {
            return;
        }
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1) as f32;
        self.anim.orbit_phase = (self.anim.orbit_phase + self.anim.orbit_anim_speed * dt) % 1.0e6;
        self.anim.orbit_hue = (self.anim.orbit_hue + 0.22 * dt).fract(); // ~4.5 s per color cycle
        self.schedule_repaint(ctx);
    }
}
