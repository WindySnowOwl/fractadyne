//! What colors the inside of the set: `InteriorMode`, `PeriodShade`, `InteriorShading` and the shader ids.

use super::*;

/// What colors the inside of the set (coloring plan B5): a persisted choice, known by its key.
/// A view that makes none takes its method's own ([`InteriorMode::of_method`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum InteriorMode {
    /// One color.
    Solid,
    /// How near each orbit came to the orbit trap (its shape is the trap method's), through the
    /// interior palette.
    Trap,
    /// How fast each orbit settles onto the attracting cycle, smoothly (coloring plan D4,
    /// pauldelbrot's method): the periods until it first comes within a small disk of one fixed
    /// cycle point, plus the fraction its distance there says. A Julia set's inside only (every
    /// inside point of one Julia set settles onto the same cycle); elsewhere one color.
    Basin,
    /// The period of the cycle each orbit settles onto (coloring plan D3): one color of the inside
    /// palette per period, shaded by [`PeriodShade`]. Found by the exact-repeat check, so in the
    /// direct and df32 loops only, and only where the orbit repeats within the iterations; elsewhere
    /// one color (the rim at a component's edge, the floatexp range).
    Period,
    /// The distance to the component's edge (coloring plan G1, §13): how far each pixel is from the
    /// boundary of the hyperbolic component it lies in, estimated from the attracting cycle the period's
    /// walk finds ([`crate::cycle::interior_distance`]), through the interior palette by log2 of the
    /// distance in pixels. Where the period is found ([`InteriorMode::Period`]'s loops and families);
    /// elsewhere one color.
    Distance,
    /// Each orbit's shape (coloring plan §15), the Orbit shape method's own kind and tail, through
    /// the interior palette fitted to the inside's range. Under the Orbit shape method only: the
    /// shape takes the stripe's lane, so under any other method the app colors the inside one color
    /// (`interior_of`) and [`InteriorShading::for_view`] gives [`InteriorShading::Solid`].
    Shape,
}

const INTERIOR_KEYS: [&str; 6] = ["solid", "trap", "basin", "period", "distance", "shape"];

impl InteriorMode {
    /// Every mode, in the table's order.
    pub const ALL: [InteriorMode; 6] = [
        InteriorMode::Solid,
        InteriorMode::Trap,
        InteriorMode::Basin,
        InteriorMode::Period,
        InteriorMode::Distance,
        InteriorMode::Shape,
    ];
    /// Whether the iteration must find each interior pixel's attracting cycle (D3's walk after its
    /// repeat): the period colors it, or the distance it gives.
    pub const fn walks(self) -> bool {
        matches!(self, InteriorMode::Period | InteriorMode::Distance)
    }
    /// Whether the inside is colored through its own palette (every mode but one color).
    pub const fn paletted(self) -> bool {
        !matches!(self, InteriorMode::Solid)
    }
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        INTERIOR_KEYS[self as usize]
    }
    /// The mode a key names, if any.
    pub fn parse_key(s: &str) -> Option<InteriorMode> {
        InteriorMode::ALL.into_iter().find(|m| m.key() == s)
    }
    /// What `method` colors the inside with when the view chose nothing: the orbit trap its trap
    /// (it always has), every other method one color.
    pub const fn of_method(method: ColorMethod) -> InteriorMode {
        match method {
            ColorMethod::OrbitTrap => InteriorMode::Trap,
            _ => InteriorMode::Solid,
        }
    }
    /// The statistic the inside needs the frame to hold, if any. The basins' value travels in the
    /// trap's lane (an interior pixel's; the method's trap keeps the escaped ones'). The period's
    /// does not need one; shaded by the trap it does ([`PeriodShade::reads`]).
    pub const fn reads(self) -> Option<Stat> {
        match self {
            InteriorMode::Trap | InteriorMode::Basin => Some(Stat::Trap),
            // The method's own (only the Orbit shape method's inside is ever this: `interior_of`).
            InteriorMode::Shape => Some(Stat::Shape),
            InteriorMode::Solid | InteriorMode::Period | InteriorMode::Distance => None,
        }
    }
}

/// What shades the period's colors inside (coloring plan D3), a persisted choice known by its key.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum PeriodShade {
    /// The cycle's multiplier |λ|: light at a component's center (λ = 0, the nucleus), darker
    /// toward its edge (|λ| = 1), whatever the depth.
    #[default]
    Multiplier,
    /// The trap's value, as the Trap inside measures it (the trap method's shape; a point at 0 by
    /// default): light where the cycle comes nearest the trap.
    Trap,
}

const PERIOD_SHADE_KEYS: [&str; 2] = ["multiplier", "trap"];

impl PeriodShade {
    /// Every choice, in the list's order.
    pub const ALL: [PeriodShade; 2] = [PeriodShade::Multiplier, PeriodShade::Trap];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        PERIOD_SHADE_KEYS[self as usize]
    }
    /// The choice a key names, if any.
    pub fn parse_key(s: &str) -> Option<PeriodShade> {
        PeriodShade::ALL.into_iter().find(|m| m.key() == s)
    }
    /// The statistic this shading needs the frame to hold, if any.
    pub const fn reads(self) -> Option<Stat> {
        match self {
            PeriodShade::Trap => Some(Stat::Trap),
            PeriodShade::Multiplier => None,
        }
    }
}

/// How the color pass shades an interior pixel: the GPU's side of [`InteriorMode`]. Known to the
/// shader by the constants [`wgsl_ids`] generates (`INTERIOR_METHOD`, ...); its number holds for
/// one build only.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum InteriorShading {
    /// As the method does: the orbit trap colors it by its own coordinate, palette and range
    /// mapping (exactly as before B5); every other method, one color. A request built without a
    /// choice gets this, so it renders as it always has.
    #[default]
    Method,
    /// One color, whatever the method.
    Solid,
    /// The trap's value under the interior's own rate, through the interior palette (the second
    /// LUT), or the outside one when the request carries none.
    Trap,
    /// The basins' smooth count (D4), carried in the trap's lane, under the interior's own rate
    /// through the interior palette; one color where the orbit never settled.
    Basin,
    /// The period (D3), carried in the stripe's lane, through the interior palette at a step of the
    /// golden ratio per period, its lightness by the multiplier (the triangle's lane); one color
    /// where the orbit never repeated.
    Period,
    /// [`InteriorShading::Period`] with its lightness by the trap's value (the trap's lane).
    PeriodTrap,
    /// The distance to the component's edge (G1, §13): log2 of it in texels, carried in the
    /// triangle's lane where the period's walk leaves log2 |λ| (which this shading does not read),
    /// under the interior's own rate through the interior palette; one color where the walk found no
    /// period, or no distance.
    Distance,
    /// The orbit's shape (§15), its mapped value in the stripe's lane as the Orbit shape method
    /// colors the outside by it, under the inside's own fitted rate through the interior palette.
    Shape,
}

const SHADING_WGSL: [&str; 8] = [
    "INTERIOR_METHOD",
    "INTERIOR_SOLID",
    "INTERIOR_TRAP",
    "INTERIOR_BASIN",
    "INTERIOR_PERIOD",
    "INTERIOR_PERIOD_TRAP",
    "INTERIOR_DISTANCE",
    "INTERIOR_SHAPE",
];

impl InteriorShading {
    pub const ALL: [InteriorShading; 8] = [
        InteriorShading::Method,
        InteriorShading::Solid,
        InteriorShading::Trap,
        InteriorShading::Basin,
        InteriorShading::Period,
        InteriorShading::PeriodTrap,
        InteriorShading::Distance,
        InteriorShading::Shape,
    ];
    /// Its GPU number in this build. Never store it.
    pub const fn gpu_id(self) -> u32 {
        self as u32
    }
    /// How a frame colored by `method` shades its inside for the `mode` it shows, with or without
    /// colors of its own (a palette of its own, or its own fitted range, C4). The trap method's own
    /// interior, in the method's colors, keeps its exact path ([`InteriorShading::Method`]: its
    /// range mapping included).
    pub const fn for_view(mode: InteriorMode, method: ColorMethod, own_colors: bool, period: PeriodShade) -> InteriorShading {
        match (mode, method) {
            (InteriorMode::Solid, _) => InteriorShading::Solid,
            (InteriorMode::Trap, ColorMethod::OrbitTrap) if !own_colors => InteriorShading::Method,
            (InteriorMode::Trap, _) => InteriorShading::Trap,
            (InteriorMode::Basin, _) => InteriorShading::Basin,
            (InteriorMode::Period, _) => match period {
                PeriodShade::Multiplier => InteriorShading::Period,
                PeriodShade::Trap => InteriorShading::PeriodTrap,
            },
            (InteriorMode::Distance, _) => InteriorShading::Distance,
            (InteriorMode::Shape, ColorMethod::OrbitShape) => InteriorShading::Shape,
            // The shape is the Orbit shape method's alone (it takes the stripe's lane).
            (InteriorMode::Shape, _) => InteriorShading::Solid,
        }
    }
    /// Whether the iteration must find each interior pixel's period (the walk after its repeat).
    pub const fn walks(self) -> bool {
        matches!(
            self,
            InteriorShading::Period | InteriorShading::PeriodTrap | InteriorShading::Distance
        )
    }
    /// Whether the walk hands back the distance (G1) where it hands back log2 |λ| otherwise.
    pub const fn walks_distance(self) -> bool {
        matches!(self, InteriorShading::Distance)
    }
}

/// The shader constants for this build's GPU numbers: `const METHOD_STRIPE: u32 = 1u;` for every
/// method, `const TRAP_CROSS: u32 = 1u;` for every trap shape and `const STAT_TRAP: u32 = 4u;`
/// for every statistic's bit. The GPU crate appends this to the renderer's shader source; the
/// shader compares `color_method` and `trap_type` and masks `orbit_stats` only with these names,
/// never with a number.
pub fn wgsl_ids() -> String {
    let mut s = String::from(
        "\n// ---- Generated by fractadyne_core::coloring::wgsl_ids (design/coloring-plan.md A10, B2) ----\n\
         // The coloring methods', trap shapes' and statistics' GPU numbers for this build. Compare\n\
         // `color_method` and `trap_type`, and mask `orbit_stats`, with these names only.\n",
    );
    for m in ColorMethod::ALL {
        let _ = writeln!(s, "const {}: u32 = {}u;", m.spec().wgsl, m.gpu_id());
    }
    for t in TrapType::ALL {
        let _ = writeln!(s, "const {}: u32 = {}u;", t.spec().wgsl, t.gpu_id());
    }
    // The shapes' dimensions at size 1 (F4 part 3), so the shader's `trap_dist_of` and the BLA
    // aggregates (`TrapType::unit_dist`) measure the same outline.
    let _ = writeln!(s, "const TRAP_STAR_INNER: f32 = {:?};", STAR_INNER as f32);
    let _ = writeln!(s, "const TRAP_SINE_AMP: f32 = {:?};", SINE_AMP as f32);
    let _ = writeln!(s, "const TRAP_SINE_FREQ: f32 = {:?};", SINE_FREQ as f32);
    let _ = writeln!(s, "const TRAP_S_RADIUS: f32 = {:?};", S_RADIUS as f32);
    let _ = writeln!(s, "const TRAP_SINC_FREQ: f32 = {:?};", SINC_FREQ as f32);
    // The square wave sums at most this many harmonics, whatever reaches the shader.
    let _ = writeln!(s, "const TRAP_HARMONICS_MAX: u32 = {HARMONICS_MAX}u;");
    // The round drum draws at most this many diameters, and a two-mode drum's radial table has this many
    // samples.
    let _ = writeln!(s, "const TRAP_DRUM_M_MAX: u32 = {DRUM_M_MAX}u;");
    let _ = writeln!(s, "const TRAP_DRUM_TABLE_N: u32 = {DRUM_TABLE_N}u;");
    // The outline's grid (`crate::outline`): cells per side and the half-width of the square it covers.
    let _ = writeln!(s, "const OUTLINE_GRID: u32 = {}u;", crate::outline::GRID);
    let _ = writeln!(s, "const OUTLINE_DOMAIN: f32 = {:?};", crate::outline::DOMAIN as f32);
    let _ = writeln!(s, "const OUTLINE_SKIP_MARGIN: f32 = {:?};", crate::outline::SKIP_MARGIN as f32);
    for st in Stat::ALL {
        let _ = writeln!(s, "const {}: u32 = {}u;", st.spec().wgsl, st.bit());
    }
    for i in InteriorShading::ALL {
        let _ = writeln!(s, "const {}: u32 = {}u;", SHADING_WGSL[i as usize], i.gpu_id());
    }
    s
}
