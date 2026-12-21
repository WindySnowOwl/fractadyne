//! The coloring methods, the orbit statistics and the orbit-trap shapes: one table each, read by
//! the app, the GPU crate and the shader (design/coloring-plan.md A10, B2).
//!
//! Outside the GPU a method or a trap is known by its **key**: session files, view files, the
//! farm's settings, the command line and every harness output store the key. Its **GPU number**
//! is its position in the table, and holds for one build only: the shader takes the numbers as
//! named constants generated from this table ([`wgsl_ids`]), and every Rust check asks the table
//! (`reads`, `bla_aggregate`, ...), so no number is written down twice and the table can be
//! reordered or extended without breaking a saved file.
//!
//! **What a frame accumulates is not what it shows** (B2). The iteration accumulates a set of
//! orbit statistics ([`StatSet`]) into the aux lane, and a method reads at most one of them
//! ([`ColorMethod::reads`]). Every rule about the iteration (series approximation, BLA, the
//! chunked walk, the corrector, the normalized export, the reference's aggregates) asks the set;
//! every rule about the picture (the color pass, strips, the fit range) asks the method.

use std::fmt::Write as _;

/// One coloring method's row of the table.
#[derive(Debug)]
pub struct MethodSpec {
    /// The persisted key (session, view files, farm, `--method`, harness outputs).
    pub key: &'static str,
    /// The name of the shader constant that carries its GPU number (`METHOD_STRIPE`).
    pub wgsl: &'static str,
    /// The orbit statistic it colors by, read from the aux lane: stripe, triangle inequality,
    /// orbit trap, decomposition (the final angle). `None` for the methods colored from the main
    /// lane (the count, the distance estimate).
    pub reads: Option<Stat>,
    /// It reads the distance estimate, which only a family with a derivative has
    /// (`FormulaCaps::distance_estimate`); elsewhere it colors the whole view one color.
    pub needs_distance_estimate: bool,
    /// Its colored value lies in 0..1 (stripe, triangle inequality, decomposition), so the palette
    /// takes a few cycles across that range instead of the per-unit rate of the unbounded values
    /// (iteration count, orbit trap, distance).
    pub bounded_value: bool,
    /// The heading it is listed under in the method box and the Color menu (coloring plan B6).
    pub group: MethodGroup,
}

/// The headings the method box and the Color menu list the methods under (coloring plan B6,
/// design §9.1), by what a method colors by. The order is the list's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MethodGroup {
    /// How fast a point escapes: the iteration count.
    EscapeCount,
    /// The distance estimate to the set.
    Distance,
    /// A statistic accumulated along the orbit (stripe, triangle inequality, the traps).
    OrbitStatistics,
    /// The orbit's final angle.
    Angle,
}

impl MethodGroup {
    /// Every heading, in the list's order.
    pub const ALL: [MethodGroup; 4] =
        [MethodGroup::EscapeCount, MethodGroup::Distance, MethodGroup::OrbitStatistics, MethodGroup::Angle];
    /// Its methods, in the table's order.
    pub fn methods(self) -> impl Iterator<Item = ColorMethod> {
        ColorMethod::ALL.into_iter().filter(move |m| m.group() == self)
    }
}

/// A coloring method. The variants' order is the table's order and gives the GPU numbers; the
/// order carries no meaning outside one build.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum ColorMethod {
    #[default]
    Smooth,
    Stripe,
    TriangleIneq,
    OrbitTrap,
    Distance,
    /// The fringe (coloring plan C9): the palette at the slope's direction, at the distance's
    /// lightness.
    Fringe,
    Decomposition,
    /// The orbit's shape (coloring plan F3): how it turns or what it encloses, by its
    /// [`ShapeKind`]; the palette always fitted to the frame's range of it.
    OrbitShape,
}

/// The table, in [`ColorMethod`]'s order.
const METHODS: [MethodSpec; 8] = [
    MethodSpec {
        key: "smooth",
        wgsl: "METHOD_SMOOTH",
        reads: None,
        needs_distance_estimate: false,
        bounded_value: false,
        group: MethodGroup::EscapeCount,
    },
    MethodSpec {
        key: "stripe",
        wgsl: "METHOD_STRIPE",
        reads: Some(Stat::Stripe),
        needs_distance_estimate: false,
        bounded_value: true,
        group: MethodGroup::OrbitStatistics,
    },
    MethodSpec {
        key: "triangle",
        wgsl: "METHOD_TRIANGLE",
        reads: Some(Stat::Triangle),
        needs_distance_estimate: false,
        bounded_value: true,
        group: MethodGroup::OrbitStatistics,
    },
    MethodSpec {
        key: "trap",
        wgsl: "METHOD_TRAP",
        reads: Some(Stat::Trap),
        needs_distance_estimate: false,
        bounded_value: false,
        group: MethodGroup::OrbitStatistics,
    },
    MethodSpec {
        key: "distance",
        wgsl: "METHOD_DISTANCE",
        reads: None,
        needs_distance_estimate: true,
        bounded_value: false,
        group: MethodGroup::Distance,
    },
    MethodSpec {
        key: "fringe",
        wgsl: "METHOD_FRINGE",
        // The main lane: the slope normal and the distance estimate, as relief lighting reads them.
        reads: None,
        needs_distance_estimate: true,
        // The slope's direction in turns, 0..1.
        bounded_value: true,
        group: MethodGroup::Distance,
    },
    MethodSpec {
        key: "decomposition",
        wgsl: "METHOD_DECOMPOSITION",
        reads: Some(Stat::Angle),
        needs_distance_estimate: false,
        bounded_value: true,
        group: MethodGroup::Angle,
    },
    MethodSpec {
        key: "orbit-shape",
        wgsl: "METHOD_ORBIT_SHAPE",
        reads: Some(Stat::Shape),
        needs_distance_estimate: false,
        // Its lane holds the mean mapped into the trap histogram's units (the GPU crate's
        // `shape_value`), and the palette is always fitted to the frame's window of them: before
        // the first window arrives it takes the trap's per-unit rate.
        bounded_value: false,
        group: MethodGroup::OrbitStatistics,
    },
];

impl ColorMethod {
    /// Every method, in the table's order.
    pub const ALL: [ColorMethod; 8] = [
        ColorMethod::Smooth,
        ColorMethod::Stripe,
        ColorMethod::TriangleIneq,
        ColorMethod::OrbitTrap,
        ColorMethod::Distance,
        ColorMethod::Fringe,
        ColorMethod::Decomposition,
        ColorMethod::OrbitShape,
    ];
    /// This method's row of the table.
    pub const fn spec(self) -> &'static MethodSpec {
        &METHODS[self as usize]
    }
    /// Its GPU number in this build (`IterUniforms`/`ColorUniforms::color_method`). Never store it.
    pub const fn gpu_id(self) -> u32 {
        self as u32
    }
    /// The method a GPU number stands for in this build.
    pub fn from_gpu_id(id: u32) -> Option<ColorMethod> {
        ColorMethod::ALL.get(id as usize).copied()
    }
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        self.spec().key
    }
    /// The method a key names, if any.
    pub fn parse_key(s: &str) -> Option<ColorMethod> {
        ColorMethod::ALL.into_iter().find(|m| m.key() == s)
    }
    /// The method a key names, or Smooth for one it does not know (an older or newer file's).
    /// Where an unknown key must be an error, use [`Self::parse_key`].
    pub fn from_key(s: &str) -> ColorMethod {
        ColorMethod::parse_key(s).unwrap_or_default()
    }
    /// See [`MethodSpec::reads`].
    pub const fn reads(self) -> Option<Stat> {
        self.spec().reads
    }
    /// It colors by an orbit statistic, read from the aux lane: a question about the PICTURE (what
    /// the color pass, strips and a window must keep). What the iteration carries is [`StatSet`]'s.
    pub const fn reads_aux(self) -> bool {
        self.spec().reads.is_some()
    }
    /// What a frame colored with this method accumulates unless asked for more: the statistic it
    /// reads, or nothing.
    pub const fn orbit_stats(self) -> StatSet {
        match self.spec().reads {
            Some(s) => StatSet::of(s),
            None => StatSet::NONE,
        }
    }
    /// What a frame colored with this method accumulates (coloring plan B3): what it reads, and in
    /// floatexp, when that is a statistic of the G-buffer, the whole G-buffer, so a switch among
    /// stripe, triangle and the traps recolors instead of iterating again: there an iteration can
    /// take minutes. The price, iterate time per frame (coloring matrix, median over 25 views,
    /// 2026-11-11): +2-4% on the RTX 3080 and 3070, +2-7% on the RX 6800 XT; the user chose to pay
    /// it in every deep frame (the app's `GBUFFER_DEEP` switch turns it off). In df32 and direct,
    /// where an iteration is cheap anyway, it would cost the NVIDIA cards 10-35% per frame, so there
    /// a frame carries only what its method reads.
    /// Decomposition is left as it is: its final angle alone iterates as Smooth does, with the
    /// series, BLA and the walk, which the G-buffer would take away ([`StatSet::GBUFFER`]).
    pub const fn orbit_stats_at(self, floatexp: bool) -> StatSet {
        let own = self.orbit_stats();
        match self.spec().reads {
            Some(s) if floatexp && StatSet::GBUFFER.has(s) => own.union(StatSet::GBUFFER),
            _ => own,
        }
    }
    /// See [`MethodSpec::needs_distance_estimate`].
    pub const fn needs_distance_estimate(self) -> bool {
        self.spec().needs_distance_estimate
    }
    /// See [`MethodSpec::bounded_value`].
    pub const fn bounded_value(self) -> bool {
        self.spec().bounded_value
    }
    /// See [`MethodSpec::group`].
    pub const fn group(self) -> MethodGroup {
        self.spec().group
    }
    /// Whether a frame colored with this method can be rendered through `c` ([`Capability`]): read
    /// off the rules the renderer follows, the statistics the method accumulates for the
    /// iteration's and [`Self::reads_aux`] for the picture's.
    pub const fn can(self, c: Capability) -> bool {
        let stats = self.orbit_stats();
        match c {
            Capability::GlitchCorrection | Capability::LiveWalk => !stats.accumulates(),
            // Only the methods colored by the escape count (Smooth), whose range it fits: any other
            // value is not in that range. Fitted to it, Decomposition came out one flat color and
            // Distance and Fringe lost their colors (2026-11-29). With Angle phase or the rays over
            // Smooth, the frame carries the angle and is fitted.
            Capability::NormalizedExport => matches!(self.spec().group, MethodGroup::EscapeCount),
            // A strip keeps the main lane and the final angle (its `T`), nothing the orbit
            // accumulates: Decomposition goes through, the running statistics do not.
            Capability::Strips => matches!(self.spec().reads, None | Some(Stat::Angle)),
            Capability::Series => !stats.blocks_iter_skip(),
            Capability::Bla => stats.rides_bla(),
        }
    }

    /// What a family with these capabilities lacks for this method, if anything: Distance needs the
    /// distance estimate, the methods that read the aux lane need the orbit's statistics.
    pub const fn lacks(self, caps: crate::formula::FormulaCaps) -> Option<Lacks> {
        if self.needs_distance_estimate() && !caps.distance_estimate {
            Some(Lacks::DistanceEstimate)
        } else if self.reads_aux() && !caps.orbit_statistics {
            Some(Lacks::OrbitStatistics)
        } else {
            None
        }
    }
    /// Whether a family with these capabilities offers this method: it lacks nothing the method
    /// needs. The one rule the method box, the Color menu and the coloring matrix
    /// (`--coloring-matrix`) share.
    pub const fn offered_for(self, caps: crate::formula::FormulaCaps) -> bool {
        self.lacks(caps).is_none()
    }
}

/// What a family can lack that a coloring method needs ([`ColorMethod::lacks`]): each has its own
/// reason in the method box and the Color menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lacks {
    /// The derivative the distance estimate comes from (`FormulaCaps::distance_estimate`).
    DistanceEstimate,
    /// The orbit's statistics (`FormulaCaps::orbit_statistics`): Newton's pixels converge to a root.
    OrbitStatistics,
}

/// A way of rendering that not every method can be drawn through (coloring plan B4): the capability
/// table, which the menus and dialogs read to gray a method out or say why ([`ColorMethod::can`]).
/// What a FAMILY lacks for a method is [`ColorMethod::lacks`]'s.
///
/// ⭐Each answer is derived from the rules the renderer follows, not written down beside them: the
/// iteration's from the method's statistics ([`StatSet`]), the picture's from [`ColorMethod::reads_aux`].
/// So the table cannot say a method can do something the renderer then refuses. (The deep G-buffer,
/// [`ColorMethod::orbit_stats_at`], changes none of these: it joins only a frame that already
/// accumulates, and changes none of its rules.)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Capability {
    /// A glitch-corrected export (a second reference for the pixels the first one failed): the
    /// corrector carries no running statistic, only the final angle (coloring plan D1).
    GlitchCorrection,
    /// The normalized export (`--normalize`, a tour's `normalize`) and a zoom video's fitted
    /// palette, which fit it to the range of the escape count: for the methods colored by it, as the
    /// live view's fit is. The export's range and color passes read the main lane, and the final
    /// angle beside it for the angle colorings (coloring plan D1).
    NormalizedExport,
    /// A picture assembled from strips (a zoom video, `--assemble`): strips keep the main lane and
    /// the final angle (coloring plan §11, item 4b), no running statistic.
    Strips,
    /// The live view's walk in passes (the chunked walk, band BLA): its state carries no
    /// statistics, so it serves a frame that accumulates none; its resolve writes the final angle.
    LiveWalk,
    /// Series approximation: skipping iterations would drop the running statistics' terms.
    Series,
    /// BLA: its nodes fold every running statistic, and the final angle needs no fold.
    Bla,
}

impl Capability {
    /// Every capability, in the table's order.
    pub const ALL: [Capability; 6] = [
        Capability::GlitchCorrection,
        Capability::NormalizedExport,
        Capability::Strips,
        Capability::LiveWalk,
        Capability::Series,
        Capability::Bla,
    ];

    /// A name for logs, tests and harness output.
    pub const fn key(self) -> &'static str {
        match self {
            Capability::GlitchCorrection => "glitch-correction",
            Capability::NormalizedExport => "normalized-export",
            Capability::Strips => "strips",
            Capability::LiveWalk => "live-walk",
            Capability::Series => "series",
            Capability::Bla => "bla",
        }
    }
}

/// One orbit statistic's row of the table: something a frame can carry in the aux lane, either
/// accumulated as the orbit runs (`aux_step` in the shader) or read off the final z at escape.
#[derive(Debug)]
pub struct StatSpec {
    /// A name for logs and tests (never stored: a frame's set is derived, not saved).
    pub key: &'static str,
    /// The name of the shader constant that carries its bit (`STAT_STRIPE`).
    pub wgsl: &'static str,
    /// Skipping iterations would change it: a running statistic (stripe, triangle inequality, trap
    /// minimum) would drop the skipped terms. Series approximation stays off while it is
    /// accumulated. Not the final angle (coloring plan B8, measured 2026-11-23): the series moves the
    /// final z within its tolerance, and in the coloring matrix the angle with the series on changed
    /// fewer pixels than a nudge of a thousandth of a pixel does (14% against 40% at the seahorse at
    /// 1e6x: decomposition's cell edges are that dense), with none unexplained, in every df32 view
    /// of Mandelbrot and Multibrot 3-8. (The ~15% the series once "moved" was those same pixels.)
    pub blocks_iter_skip: bool,
    /// Each BLA node carries its aggregate (the node's fourth vec4, `[span, trap min, sum TIA,
    /// sum stripe]`), so BLA may skip with it accumulated past 1e28x. The final angle has none and
    /// needs none ([`Self::at_escape`]).
    pub bla_aggregate: bool,
    /// Read off the final z where the pixel escapes, never accumulated: the frame iterates as one
    /// without statistics (no per-iteration work, the series and BLA as for Smooth, the walk in
    /// passes, whose resolve writes it from the state's z), and pays one `atan2` at escape. The
    /// final angle. BLA keeps it as the series does (B8, 2026-11-23: with BLA, and BLA and the
    /// series together, the angle changed fewer pixels than the nudge in every floatexp view of the
    /// matrix, Mandelbrot at 1e30x, 9.3e78x and 7.4e143x, Multibrot 3-8 at 1e30x and the sixteen
    /// folds at 2e28x, none unexplained).
    pub at_escape: bool,
}

/// An orbit statistic. The variants' order is the table's order and gives the bits; the order
/// carries no meaning outside one build.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stat {
    /// The stripe average (aux.x).
    Stripe,
    /// The triangle-inequality average (aux.y).
    Triangle,
    /// The orbit trap's nearest approach, for the session's trap shape (aux.z).
    Trap,
    /// The final angle (aux.w), decomposition's.
    Angle,
    /// The orbit's shape (coloring plan F3), the mean of its [`ShapeKind`]'s terms: in the stripe
    /// average's lane (aux.x), which every frame with this has free (only the orbit-shape method
    /// asks for it, and the stripe is the Stripe method's, the Smooth method's textures' or a
    /// hook's): [`StatSet::lanes_resolved`].
    Shape,
}

const STATS: [StatSpec; 5] = [
    StatSpec { key: "stripe", wgsl: "STAT_STRIPE", blocks_iter_skip: true, bla_aggregate: true, at_escape: false },
    StatSpec { key: "triangle", wgsl: "STAT_TRIANGLE", blocks_iter_skip: true, bla_aggregate: true, at_escape: false },
    StatSpec { key: "trap", wgsl: "STAT_TRAP", blocks_iter_skip: true, bla_aggregate: true, at_escape: false },
    StatSpec { key: "angle", wgsl: "STAT_ANGLE", blocks_iter_skip: false, bla_aggregate: false, at_escape: true },
    // Its sums fold over a BLA skip as the stripe's do: the node's stripe lanes carry them (the
    // stripe's sum and its tail's window, `AuxAggParams::shape`).
    StatSpec {
        key: "shape",
        wgsl: "STAT_SHAPE",
        blocks_iter_skip: true,
        bla_aggregate: true,
        at_escape: false,
    },
];

impl Stat {
    /// Every statistic, in the table's order.
    pub const ALL: [Stat; 5] = [
        Stat::Stripe,
        Stat::Triangle,
        Stat::Trap,
        Stat::Angle,
        Stat::Shape,
    ];
    /// This statistic's row of the table.
    pub const fn spec(self) -> &'static StatSpec {
        &STATS[self as usize]
    }
    /// Its bit in the GPU word ([`StatSet::bits`]) in this build. Never store it.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// A set of orbit statistics: what a frame's iteration accumulates into the aux lane (the
/// accumulate mask, coloring plan B2). See the module's note: the iteration's rules ask this, the
/// picture's ask [`ColorMethod::reads`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct StatSet(u32);

impl StatSet {
    /// Nothing: the iteration writes `AUX_NONE`.
    pub const NONE: StatSet = StatSet(0);
    /// The full G-buffer (coloring plan B3): every statistic BLA folds (stripe, triangle
    /// inequality, trap). Every one of them also blocks the series, so a frame that accumulates any
    /// of them runs under the same rules with these added: it pays only their operations, and a
    /// switch between the methods that read them can recolor. (Every such frame holds the final
    /// angle too: `aux_pack` writes it.) The final angle is not in it although BLA keeps it (B8): a
    /// Decomposition frame carrying the G-buffer would pay these three statistics' work on every
    /// iteration and lose the walk in passes, which the angle alone keeps.
    pub const GBUFFER: StatSet = StatSet::folded_by_bla();
    const fn folded_by_bla() -> StatSet {
        let mut set = StatSet::NONE;
        let mut i = 0;
        while i < Stat::ALL.len() {
            // Not the orbit's shape: it takes the stripe's lane and node lanes, so the bundle that
            // holds the stripe cannot hold it too (coloring plan F3).
            if Stat::ALL[i].spec().bla_aggregate && !matches!(Stat::ALL[i], Stat::Shape) {
                set = set.with(Stat::ALL[i]);
            }
            i += 1;
        }
        set
    }
    /// One statistic.
    pub const fn of(s: Stat) -> StatSet {
        StatSet(s.bit())
    }
    /// This set and `s`.
    pub const fn with(self, s: Stat) -> StatSet {
        StatSet(self.0 | s.bit())
    }
    /// Both sets.
    pub const fn union(self, other: StatSet) -> StatSet {
        StatSet(self.0 | other.0)
    }
    /// Whether `s` is accumulated.
    pub const fn has(self, s: Stat) -> bool {
        self.0 & s.bit() != 0
    }
    /// The set as the aux lanes hold it: the orbit's shape takes the stripe average's lane (aux.x)
    /// and its node lanes (coloring plan F3), so with both asked for the shape stays, the method's
    /// own statistic (only the orbit-shape method asks for it), and the stripe goes: a hook's
    /// `l.stripe` then reads the shape.
    pub const fn lanes_resolved(self) -> StatSet {
        if self.has(Stat::Shape) && self.has(Stat::Stripe) {
            StatSet(self.0 & !Stat::Stripe.bit())
        } else {
            self
        }
    }
    /// Whether nothing is: the frame needs no aux lane, and nothing about the iteration is
    /// restricted for coloring's sake.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    /// The GPU word (`IterUniforms::orbit_stats`): the statistics' bits for this build. Never
    /// store it.
    pub const fn bits(self) -> u32 {
        self.0
    }
    /// Skipping iterations would change a statistic in the set ([`StatSpec::blocks_iter_skip`]).
    pub const fn blocks_iter_skip(self) -> bool {
        let mut i = 0;
        while i < Stat::ALL.len() {
            if self.has(Stat::ALL[i]) && Stat::ALL[i].spec().blocks_iter_skip {
                return true;
            }
            i += 1;
        }
        false
    }
    /// BLA may skip with the set accumulated: it folds each statistic in it with the node's
    /// aggregate ([`StatSpec::bla_aggregate`]), or the statistic is read off the final z
    /// ([`StatSpec::at_escape`]). True for none.
    pub const fn rides_bla(self) -> bool {
        let mut i = 0;
        while i < Stat::ALL.len() {
            let s = Stat::ALL[i].spec();
            if self.has(Stat::ALL[i]) && !s.bla_aggregate && !s.at_escape {
                return false;
            }
            i += 1;
        }
        true
    }
    /// Some statistic in the set is accumulated as the orbit runs (not [`StatSpec::at_escape`]):
    /// the iteration carries the aux machinery (`aux_on` bit 0), and the walk in passes cannot
    /// serve the frame (its state carries no statistics). False for the final angle alone.
    pub const fn accumulates(self) -> bool {
        let mut i = 0;
        while i < Stat::ALL.len() {
            if self.has(Stat::ALL[i]) && !Stat::ALL[i].spec().at_escape {
                return true;
            }
            i += 1;
        }
        false
    }
    /// The trap is the only statistic in the set accumulated as the orbit runs (the final angle may
    /// be there too: it is read off the final z). A chunk pass can carry the trap's running values
    /// between passes (`fractadyne_gpu`'s `ExportRequest::trap_chunks`), not the stripe's or the
    /// triangle inequality's sums.
    pub const fn accumulates_trap_alone(self) -> bool {
        let mut any = false;
        let mut i = 0;
        while i < Stat::ALL.len() {
            let s = Stat::ALL[i];
            if self.has(s) && !s.spec().at_escape {
                if !matches!(s, Stat::Trap) {
                    return false;
                }
                any = true;
            }
            i += 1;
        }
        any
    }
    /// The statistics in the set, in the table's order.
    pub fn iter(self) -> impl Iterator<Item = Stat> {
        Stat::ALL.into_iter().filter(move |s| self.has(*s))
    }
}

impl std::fmt::Display for StatSet {
    /// `none`, or the keys joined by `+` (`stripe+trap`), for logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_empty() {
            return f.write_str("none");
        }
        for (i, s) in self.iter().enumerate() {
            if i > 0 {
                f.write_str("+")?;
            }
            f.write_str(s.spec().key)?;
        }
        Ok(())
    }
}

mod shape;
pub use shape::*;
/// What the orbit-shape method colors by (coloring plan F3; the prototype's definitions and
/// checks, `local/research_notes/Fractal coloring methods/prototype/orbitshape/`). With the step
/// `d_n = z_n − z_{n−1}` and the turn `θ_n = arg(d_n · conj d_{n−1})`, each a mean over the orbit
/// (Path length the weighted sum itself, [`ShapeKind::totals`]):
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum ShapeKind {
    /// `|θ| / π`: how sharply the orbit turns, 0 straight on, 1 straight back (the curvature
    /// average).
    #[default]
    Spike,
    /// `sin θ`: which way and how fast it turns, counterclockwise positive; 0 straight on and
    /// straight back alike (the plain signed angle drew seams where an orbit doubles back).
    Swirl,
    /// `½ Im(conj z_{n−1} · z_n)`: the signed area the orbit encloses about 0, a step.
    Area,
    /// `½ |Im(conj z_{n−1} · z_n)|`: the area it sweeps about 0 either way, a step.
    Swept,
    /// `|z_n|`: how far from 0 the orbit stays, on average (the mean |z| Jux colors by; asked for in
    /// the Fractal Forums thread on Julia outlines, 0.4.0-beta.2). Weighed as the areas are, so a
    /// settled orbit stops counting and the mean does not hang on the iteration limit.
    Modulus,
    /// `|d_n|`: how far the orbit moves a step, on average (coloring plan §15, the user's "total
    /// length of the orbits"). Weighed as the swept area is.
    Step,
    /// `Σ |d_n|`, NOT divided: the length of the whole path while it counts ([`Self::totals`]), its
    /// terms weighed as Mean step's. Colored by its log (`shape_value`).
    Path,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 7] = [
        ShapeKind::Spike,
        ShapeKind::Swirl,
        ShapeKind::Area,
        ShapeKind::Swept,
        ShapeKind::Modulus,
        ShapeKind::Step,
        ShapeKind::Path,
    ];
    /// The persisted key (session, view files, farm, `--orbit-shape`).
    pub const fn key(self) -> &'static str {
        match self {
            ShapeKind::Spike => "spike",
            ShapeKind::Swirl => "swirl",
            ShapeKind::Area => "area",
            ShapeKind::Swept => "swept",
            ShapeKind::Modulus => "modulus",
            ShapeKind::Step => "step",
            ShapeKind::Path => "path",
        }
    }
    /// Its statistic is the weighted sum itself, not the mean ([`ShapeSum::stat`]): Path length.
    pub const fn totals(self) -> bool {
        matches!(self, ShapeKind::Path)
    }
    pub fn parse_key(s: &str) -> Option<ShapeKind> {
        ShapeKind::ALL.into_iter().find(|k| k.key() == s)
    }
    /// Its GPU number (`IterUniforms::shape_kind`) in this build. Never store it.
    pub const fn gpu_id(self) -> u32 {
        self as u32
    }
    /// It reads the turn (spike, swirl): its terms start at the second step and weigh by both
    /// steps' lengths ([`shape_step_ramp`]). Else the area's or the modulus's: from the first step,
    /// by its one.
    pub const fn turning(self) -> bool {
        matches!(self, ShapeKind::Spike | ShapeKind::Swirl)
    }
    /// Its values have a sign (the way round: swirl, area); the mirror image `conj c` negates them.
    pub const fn signed(self) -> bool {
        matches!(self, ShapeKind::Swirl | ShapeKind::Area)
    }
}

/// The weight an orbit-shape term takes from each of its points: 1 while `|z| ≤ 2`, a smoothstep down
/// to 0 at `|z| = 4` (`mag2` = `|z|²`). An escaping orbit's terms so fade out continuously in `c`:
/// no band seams, and no blend at the escape's fraction as the stripe takes.
pub fn shape_window(mag2: f64) -> f64 {
    if mag2 <= 4.0 {
        return 1.0;
    }
    if mag2 >= 16.0 {
        return 0.0;
    }
    let t = (4.0 - mag2.sqrt()) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

/// The weight a term takes from a step, by its length against where it lands (`rel2` =
/// `|d|² / |z|²`): 0 for a step under 1e-5 of `|z|`, 1 over 1e-4 (a smoothstep in `log10 rel2`). An
/// orbit settling on a cycle so stops counting: its turns become rounding noise (in the shader's
/// f32 a step is only good to ~1e-7 of `|z|`), and every further area term, about 0 at weight 1,
/// would dilute the mean, which then hung on the iteration limit. (The prototype, in f64, ramped
/// the turns by absolute length and stopped the orbit at a fixed point instead.)
pub fn shape_step_ramp(rel2: f64) -> f64 {
    if rel2 >= 1.0e-8 {
        return 1.0;
    }
    if rel2 <= 1.0e-10 {
        return 0.0;
    }
    let t = (rel2.log10() + 10.0) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

/// `|d|² / |z|²` for a step `d` landing at `z`, as [`shape_step_ramp`] takes it (a step landing on
/// 0 counts as long).
pub fn shape_rel2(d: [f64; 2], z: [f64; 2]) -> f64 {
    (d[0] * d[0] + d[1] * d[1]) / (z[0] * z[0] + z[1] * z[1]).max(1.0e-30)
}

/// One orbit's running orbit-shape sums, as the shader's `aux_step` keeps them (the CPU twin: the
/// definitions' tests, the BLA nodes' lanes, the self-test's judge). [`Self::step`] folds each
/// point from the first after `z0`; [`Self::mean`] is the statistic.
#[derive(Clone, Copy, Debug)]
pub struct ShapeSum {
    pub kind: ShapeKind,
    /// The weighted sum of the terms, and the sum of their weights.
    pub sum: f64,
    pub weight: f64,
    prev: [f64; 2],
    prev_d: [f64; 2],
    /// [`shape_rel2`] of `d_{n−1}`, negative before the first step (no turn yet).
    prev_rel2: f64,
    /// The window at `z_{n−1}` and at `z_{n−2}`.
    w_prev: f64,
    w_prev2: f64,
    /// What each step keeps of the sums before it: 1 for the whole orbit, `1 − 1/length` with a
    /// tail window ([`Self::with_tail`]).
    keep: f64,
}

impl ShapeSum {
    /// Before the orbit's first step, from `z0`.
    pub fn new(kind: ShapeKind, z0: [f64; 2]) -> ShapeSum {
        ShapeSum {
            kind,
            sum: 0.0,
            weight: 0.0,
            prev: z0,
            prev_d: [0.0, 0.0],
            prev_rel2: -1.0,
            w_prev: shape_window(z0[0] * z0[0] + z0[1] * z0[1]),
            w_prev2: 1.0,
            keep: 1.0,
        }
    }

    /// Over a tail window of `len` iterations (the shader's with `aux_on`'s tail bit): each step
    /// keeps `1 − 1/len` of both sums before it, so the last `len` or so weigh most. 0: the whole
    /// orbit.
    pub fn with_tail(mut self, len: u32) -> ShapeSum {
        self.keep = if len == 0 {
            1.0
        } else {
            1.0 - 1.0 / f64::from(len.clamp(1, 1 << 20))
        };
        self
    }

    /// Fold the orbit's next point `z`.
    pub fn step(&mut self, z: [f64; 2]) {
        let (term, w) = shape_term(
            self.kind,
            self.prev,
            z,
            self.prev_d,
            self.prev_rel2,
            self.w_prev,
            self.w_prev2,
        );
        self.sum = self.sum * self.keep + w * term;
        self.weight = self.weight * self.keep + w;
        let d = [z[0] - self.prev[0], z[1] - self.prev[1]];
        self.w_prev2 = self.w_prev;
        self.w_prev = shape_window(z[0] * z[0] + z[1] * z[1]);
        self.prev = z;
        self.prev_d = d;
        self.prev_rel2 = shape_rel2(d, z);
    }

    /// The mean of the terms by their weights, or 0 when nothing has weighed (an orbit that left
    /// `|z| < 4` at once).
    pub fn mean(&self) -> f64 {
        if self.weight > 0.0 {
            self.sum / self.weight
        } else {
            0.0
        }
    }

    /// The statistic the kind colors by: the weighted sum for a kind that [`ShapeKind::totals`]
    /// (Path length), else [`Self::mean`]. The shader's lane holds it mapped (`shape_value`).
    pub fn stat(&self) -> f64 {
        if self.kind.totals() {
            self.sum
        } else {
            self.mean()
        }
    }
}

/// The term the step `p → z` adds to a `kind` sum, and its weight: `pd` the step before (`pd_rel2`
/// its [`shape_rel2`], negative for none), `w_p` and `w_pp` the windows at `p` and at the point
/// before it. The shader's `shape_term` is this in f32.
pub fn shape_term(
    kind: ShapeKind,
    p: [f64; 2],
    z: [f64; 2],
    pd: [f64; 2],
    pd_rel2: f64,
    w_p: f64,
    w_pp: f64,
) -> (f64, f64) {
    let wz = shape_window(z[0] * z[0] + z[1] * z[1]);
    let d = [z[0] - p[0], z[1] - p[1]];
    let ramp = shape_step_ramp(shape_rel2(d, z));
    if kind.turning() {
        if pd_rel2 < 0.0 {
            return (0.0, 0.0);
        }
        // d · conj(pd): the same argument as d / pd.
        let xr = d[0] * pd[0] + d[1] * pd[1];
        let xi = d[1] * pd[0] - d[0] * pd[1];
        let th = xi.atan2(xr);
        let w = w_pp * w_p * wz * ramp * shape_step_ramp(pd_rel2);
        let term = if kind == ShapeKind::Spike {
            th.abs() / std::f64::consts::PI
        } else {
            th.sin()
        };
        (term, w)
    } else if kind == ShapeKind::Modulus {
        // |z| where the step lands, weighed by that point alone.
        ((z[0] * z[0] + z[1] * z[1]).sqrt(), wz * ramp)
    } else if matches!(kind, ShapeKind::Step | ShapeKind::Path) {
        // The step's length, weighed by both its ends as the areas are.
        ((d[0] * d[0] + d[1] * d[1]).sqrt(), w_p * wz * ramp)
    } else {
        // Im(conj p · z): twice the signed triangle (0, p, z).
        let a = p[0] * z[1] - p[1] * z[0];
        let term = if kind == ShapeKind::Area {
            0.5 * a
        } else {
            0.5 * a.abs()
        };
        (term, w_p * wz * ramp)
    }
}

mod trap;
pub use trap::*;

mod interior;
pub use interior::*;

mod transfer;
pub use transfer::*;

mod layer;
pub use layer::*;

mod edge;
pub use edge::*;

#[cfg(test)]
#[path = "../tests/unit/coloring/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/equalize_tests.rs"]
mod equalize_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/transfer_tests.rs"]
mod transfer_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/edge_tests.rs"]
mod edge_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/grid_tests.rs"]
mod grid_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/angle_tests.rs"]
mod angle_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/relief_tests.rs"]
mod relief_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/layer_tests.rs"]
mod layer_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/shape_tests.rs"]
mod shape_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/trap_phase_tests.rs"]
mod trap_phase_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring/trap_wave_tests.rs"]
mod trap_wave_tests;
