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

/// One orbit-trap shape's row of the table.
#[derive(Debug)]
pub struct TrapSpec {
    /// The persisted key (session, view files, farm, `--trap`).
    pub key: &'static str,
    /// The name of the shader constant that carries its GPU number (`TRAP_CROSS`).
    pub wgsl: &'static str,
    /// A turn changes it ([`TrapPlace::rotation`]): not the point or the circle, which look the
    /// same turned.
    pub turns: bool,
    /// Its size changes it ([`TrapPlace::size`]): not the point, the cross or the line, which look
    /// the same at any size.
    pub sized: bool,
    /// A closed outline around its center (the circle, the polygons, the star): placed on a cycle
    /// point it keeps its center and is scaled to pass through it ([`TrapPlace::on_cycle`]); every
    /// other shape passes through its own center and is moved there.
    pub closed: bool,
    /// Which pipelines compile its shader code in ([`TrapTier`]): `Base` is in every one.
    pub tier: TrapTier,
    /// A phase shifts it along itself ([`TrapPlace::phase`]): the sine wave and the square wave, a full
    /// wave every 360°.
    pub phased: bool,
    /// ⭐Its turn repeats every `period` degrees, and a phase turns it (user 2026-12-08: "phase
    /// rotation like sin"): by phase × period / 360 on top of its rotation, so 360° of phase reaches the
    /// next position that looks the same, as 360° of a wave's phase reaches its next wave, and the
    /// phase's animation spins it. 0 where a phase does nothing (the point, the circle) or slides the
    /// shape instead (`phased`). [`TrapPlace::for_shape`] folds the turn into the rotation, so the
    /// shader, the keys and the BLA aggregates see one turn.
    pub period: f32,
    /// It is summed from a number of harmonics ([`TrapPlace::harmonics`]): the square wave.
    pub harmonic: bool,
    /// Its first harmonics can be drawn over it ([`TrapPlace::sine_harmonics`]): the sine wave.
    pub overlaid: bool,
}

/// Which of the shader's trap-shape switches compiles a shape's code in (`TRAP_EXTRA`, `TRAP_WAVES`,
/// `TRAP_NODAL`, `TRAP_CHLADNI`, `TRAP_EDGE_WAVES`, `TRAP_DRAWING` in mandelbrot.wgsl). A frame's iterate pipeline is the one for the highest tier among its traps, and
/// each tier's pipelines carry the lower tiers' shapes too, so one pipeline draws any pair. A frame
/// whose traps need no more than `Base` runs the code it ran before either switch existed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Hash)]
pub enum TrapTier {
    /// In every pipeline: the point, the cross, the circle.
    #[default]
    Base,
    /// `TRAP_EXTRA`: the shapes of F4 part 3, whose code present in every trap frame cost the point,
    /// cross and circle frames 2-3%.
    Extra,
    /// `TRAP_WAVES`, with `TRAP_EXTRA`: the sinc and the square wave (user 2026-11-25), kept out of
    /// the Extra pipelines so the six shapes there keep their speed (code added there for the F4.4
    /// outline cost them 7-10% on the RX 6800 XT, 2026-11-25).
    Waves,
    /// `TRAP_NODAL`, with the tiers below: the drum (coloring plan §12), whose code in the waves'
    /// pipelines slowed the ripples' frames 4.4% (108.3 to 113.1 ms, six alternated rounds on the RTX
    /// 3080, 2026-12-10). Below the polygon's, so its own pipelines never carry the polygon's.
    Drum,
    /// `TRAP_CHLADNI`, with the tiers below: the drum's Chladni figures, the square plate (coloring plan
    /// §12, step 7) and the round drum with a second mode (step 8; [`TrapType::tier_for`] reads the
    /// placement). The plate's code in the drum's pipelines slowed the round drum's frames 4.3% (144.5
    /// to 150.7 ms, six alternated rounds, RTX 3080, 2026-12-10); the polygon's frames, whose pipelines
    /// carry it, ran as before.
    Chladni,
    /// `TRAP_EDGE_WAVES`, with the tiers below: the vibrating polygon (coloring plan §12), whose code in
    /// the waves' pipelines slowed the ring's and the square wave's frames 9-10%, and which in the
    /// outline's ran 80% slower than in its own (RTX 3080, 2026-12-10). Below the outline, so the
    /// outline's pipelines carry it (+0.3% to the outline's frames) and its own never carry the outline.
    Polygon,
    /// `TRAP_DRAWING`, with the tiers below: a drawing's outline (coloring plan F4, part 4), whose
    /// cell lookup and segment loop live only in its own pipelines (in the Extra ones they slowed the
    /// six shapes there 7-10% on the RX 6800 XT, and the RTX 3070's trap matrix timed out).
    Outline,
}

impl TrapTier {
    /// Every tier, lowest first.
    pub const ALL: [TrapTier; 7] = [
        TrapTier::Base,
        TrapTier::Extra,
        TrapTier::Waves,
        TrapTier::Drum,
        TrapTier::Chladni,
        TrapTier::Polygon,
        TrapTier::Outline,
    ];
}

/// The radius of the polygon and star shapes' outer corners at size 1, and the star's inner ones
/// (the trap-shape study's 5-point star: 0.9 and 0.38).
pub const STAR_INNER: f64 = 0.38 / 0.9;
/// The sine wave's amplitude and angular frequency at size 1 (the study's: 0.3 and 4).
pub const SINE_AMP: f64 = 0.3;
pub const SINE_FREQ: f64 = 4.0;
/// The S curve's two bowls' radius at size 1: the curve spans −1..1 vertically.
pub const S_RADIUS: f64 = 0.5;
/// The sinc's angular frequency at size 1: y = sin(π·x)/(π·x), 1 at its center and 0 at every other
/// whole x.
pub const SINC_FREQ: f64 = std::f64::consts::PI;
/// How many odd harmonics the square wave sums ([`TrapPlace::harmonics`]): 1 is a sine wave, more make
/// its corners sharper and its sides steeper, each one more work in every step of every orbit. The
/// same range holds the sine wave's overlaid harmonics ([`TrapPlace::sine_harmonics`]), 1 the wave
/// alone.
pub const HARMONICS_MIN: u32 = 1;
pub const HARMONICS_MAX: u32 = 32;
pub const HARMONICS_DEFAULT: u32 = 5;

/// The trap's tail (coloring plan F4, part 5): how many iterations it takes a hit to count as
/// twice as far ([`Trap::tail`]). At depth every pixel's orbit follows the reference for all but its
/// last iterations, so the nearest approach of the whole orbit is reached in that shared stretch and
/// the picture is one value; aged by its distance from the orbit's end, a hit there loses to the
/// pixel's own late ones, and the trap draws again (the study, 2026-11-26: the seahorse at 1e20x, the
/// line trap's spread 0.000 whole and 8.1 at a tail of 256; a hard window of the last iterations
/// alone was noise there, the late orbits already chaotic).
pub const TRAP_TAIL_MIN: u32 = 4;
pub const TRAP_TAIL_MAX: u32 = 1 << 20;
pub const TRAP_TAIL_DEFAULT: u32 = 256;

/// How much a trap hit's distance grows each iteration under a tail of `tail` iterations (0: off,
/// 1, nothing ages): 2^(1/tail).
pub fn trap_tail_growth(tail: u32) -> f64 {
    if tail == 0 { 1.0 } else { (1.0 / f64::from(tail)).exp2() }
}

/// How much an aged hit grows over `span` iterations under a tail of `tail` (0: off, 1): the factor
/// a BLA skip of that span applies, 2^(span/tail), held at 2^126 so it stays finite in f32 (a hit
/// that old loses to any other), and what the shader's `aux_fold_run` applies.
pub fn trap_tail_factor(tail: u32, span: u32) -> f64 {
    if tail == 0 { 1.0 } else { (f64::from(span) / f64::from(tail)).min(126.0).exp2() }
}

/// What a trap's tail adds to a hit's distance before it grows ([`trap_tail_age`]): what the color
/// pass floors a distance at (`-log2(max(d, 1e-20))`), so only a hit nearer than it can draw.
pub const TRAP_TAIL_FLOOR: f64 = 1.0e-20;

/// A hit at distance `d` (or an aged one) once it has grown by `factor` ([`trap_tail_factor`]): as
/// `d` + [`TRAP_TAIL_FLOOR`] would, less the floor, so that aging in two parts or in one is the same
/// and a new hit is exactly `d`.
///
/// The tail forgets a hit by growing its distance, and by the plain product 0 only grew to 0: an
/// orbit that landed on the trap, or came nearer it than f32 can hold, stayed at 0 however long ago
/// that was. At two deep views of the corpus (1e124x and 1e148x) every pixel's value was 0 at every
/// length tried (2026-11-30). Nor is a hit of 1e-40 forgotten in time by the product alone: it takes
/// 133 tails to grow to 1, and with the floor 66. Distances far above the floor age as they did.
///
/// ⭐**Each step of the shader's is one multiply-add** (`aux_step`: the product is
/// `trap_tail_g`, the addend `trap_tail_b`), in place of the multiply. A `max` with the floor on top of
/// the multiply did as well, and cost the direct path 2.6% of its time with the tail off too (an RTX 3080 and an RTX
/// 3070, 2026-11-30).
pub fn trap_tail_age(d: f64, factor: f64) -> f64 {
    d * factor + TRAP_TAIL_FLOOR * (factor - 1.0)
}

/// Two consecutive runs' aged nearest approaches merged, `x` then `y` of `y_span` iterations: `x`'s
/// hits are `y_span` iterations older by the end of `y` ([`trap_tail_factor`], [`trap_tail_age`]).
/// Off, the plain minimum.
pub fn merge_trap_aged(x: f64, y: f64, y_span: u32, tail: u32) -> f64 {
    if tail == 0 { x.min(y) } else { trap_tail_age(x, trap_tail_factor(tail, y_span)).min(y) }
}

/// `deg` wrapped into [-180, 180).
pub fn wrap_degrees(deg: f32) -> f32 {
    let w = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if w.is_finite() { w } else { 0.0 }
}

/// An orbit-trap shape (the orbit-trap method's). Like [`ColorMethod`], the order gives the GPU
/// numbers for one build.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum TrapType {
    /// Distance to the origin, |z|.
    #[default]
    Point,
    /// Distance to the axes, min(|x|, |y|).
    Cross,
    /// Distance to the unit circle, ||z| - 1|.
    Circle,
    /// Distance to the real axis, |y| (coloring plan F4, part 3: the shapes from the trap-shape
    /// study, each its own picture in the seahorse valley).
    Line,
    /// A square inscribed in the unit circle, its sides parallel to the axes.
    Square,
    /// A regular hexagon inscribed in the unit circle, a corner on the real axis.
    Hexagon,
    /// A 5-point star, outer corners on the unit circle ([`STAR_INNER`] inside), a point up.
    Star,
    /// The sine wave y = [`SINE_AMP`]·sin([`SINE_FREQ`]·x) (its first-order distance), and over it,
    /// when [`TrapPlace::sine_harmonics`] asks, its next harmonics at the same height (the nearest).
    Sine,
    /// An S of two half-open bowls of radius [`S_RADIUS`], from y = −1 to 1 through the origin.
    SCurve,
    /// The sinc y = sin(π·x)/(π·x) (its first-order distance): a peak of 1 at x = 0, ripples that
    /// fade along the real axis (user 2026-11-25).
    Sinc,
    /// The square wave of height [`SINE_AMP`] and the sine wave's frequency, summed from its first
    /// [`TrapPlace::harmonics`] odd harmonics (its Fourier series; first-order distance; user
    /// 2026-11-25).
    SquareWave,
    /// A drawing's outline (coloring plan F4, part 4; [`crate::outline`]): the view's own, from an
    /// SVG file or a text, which this type does not carry. Measured with it by
    /// [`unit_dist_with`](Self::unit_dist_with); without it, as the point.
    Outline,
    /// The vibrating ring (coloring plan §12): r(θ) = 1 + a cos(nθ) cos φ, a ring in its n-th mode
    /// of vibration ([`TrapWaves::lobes`], [`TrapWaves::amplitude`]), a standing wave whose phase φ
    /// swells and shrinks alternate lobes in place; running ([`RingWave::Running`]), the lobes run
    /// round it, which is the ring turned ([`TrapPlace::for_shape`]). Its first-order distance, held
    /// to the band 1 ± a the ring lies in ([`ring_wave`]).
    RingWave,
    /// The ripples (coloring plan §12): circles every 1/N of the trap's size from its center out to
    /// the escape circle ([`TrapWaves::rings`] within the size), r_k = (k + φ/360°)/N; the phase moves
    /// them outward, one spacing every 360°, a new one growing from the center ([`ripples`]).
    Ripples,
    /// The vibrating polygon (coloring plan §12): a regular polygon, corners on the unit circle and an
    /// edge flat at the bottom, whose edges are strings pinned at the corners, each in its k-th mode
    /// ([`TrapWaves::sides`], [`TrapWaves::edge_mode`], [`TrapWaves::edges`]); the phase swings them
    /// ([`polygon_wave`]).
    PolygonWave,
    /// The round drum (coloring plan §12): the still lines of a drum's (m, n) mode,
    /// J_m(j_mn r) cos(mθ) = 0, its m diameters and its circles at j_mk / j_mn, k ≤ n, the n-th the
    /// rim ([`TrapWaves::mode`]); beyond the rim, the rim. Exact, with no Bessel function: its zeros
    /// are a table ([`BESSEL_ZEROS`], [`drum_round`]). The phase turns it, 180°/m every 360°.
    Drum,
}

const TRAPS: [TrapSpec; 16] = [
    TrapSpec { key: "point", wgsl: "TRAP_POINT", turns: false, sized: false, closed: false, tier: TrapTier::Base, phased: false, harmonic: false, overlaid: false, period: 0.0 },
    TrapSpec { key: "cross", wgsl: "TRAP_CROSS", turns: true, sized: false, closed: false, tier: TrapTier::Base, phased: false, harmonic: false, overlaid: false, period: 90.0 },
    TrapSpec { key: "circle", wgsl: "TRAP_CIRCLE", turns: false, sized: true, closed: true, tier: TrapTier::Base, phased: false, harmonic: false, overlaid: false, period: 0.0 },
    TrapSpec { key: "line", wgsl: "TRAP_LINE", turns: true, sized: false, closed: false, tier: TrapTier::Extra, phased: false, harmonic: false, overlaid: false, period: 180.0 },
    TrapSpec { key: "square", wgsl: "TRAP_SQUARE", turns: true, sized: true, closed: true, tier: TrapTier::Extra, phased: false, harmonic: false, overlaid: false, period: 90.0 },
    TrapSpec { key: "hexagon", wgsl: "TRAP_HEXAGON", turns: true, sized: true, closed: true, tier: TrapTier::Extra, phased: false, harmonic: false, overlaid: false, period: 60.0 },
    TrapSpec { key: "star", wgsl: "TRAP_STAR", turns: true, sized: true, closed: true, tier: TrapTier::Extra, phased: false, harmonic: false, overlaid: false, period: 72.0 },
    TrapSpec { key: "sine", wgsl: "TRAP_SINE", turns: true, sized: true, closed: false, tier: TrapTier::Extra, phased: true, harmonic: false, overlaid: true, period: 0.0 },
    TrapSpec { key: "s-curve", wgsl: "TRAP_S_CURVE", turns: true, sized: true, closed: false, tier: TrapTier::Extra, phased: false, harmonic: false, overlaid: false, period: 180.0 },
    TrapSpec { key: "sinc", wgsl: "TRAP_SINC", turns: true, sized: true, closed: false, tier: TrapTier::Waves, phased: false, harmonic: false, overlaid: false, period: 360.0 },
    TrapSpec { key: "square-wave", wgsl: "TRAP_SQUARE_WAVE", turns: true, sized: true, closed: false, tier: TrapTier::Waves, phased: true, harmonic: true, overlaid: false, period: 0.0 },
    TrapSpec { key: "outline", wgsl: "TRAP_OUTLINE", turns: true, sized: true, closed: false, tier: TrapTier::Outline, phased: false, harmonic: false, overlaid: false, period: 360.0 },
    // Standing: phased (the phase is its wave's). Running: `TrapType::phase_rule` turns it instead.
    TrapSpec {
        key: "ring-wave",
        wgsl: "TRAP_RING_WAVE",
        turns: true,
        sized: true,
        closed: true,
        tier: TrapTier::Waves,
        phased: true,
        harmonic: false,
        overlaid: false,
        period: 0.0,
    },
    // Round: no turn. Closed: Place on the cycle scales the size, the circle the rings are counted in.
    TrapSpec {
        key: "ripples",
        wgsl: "TRAP_RIPPLES",
        turns: false,
        sized: true,
        closed: true,
        tier: TrapTier::Waves,
        phased: true,
        harmonic: false,
        overlaid: false,
        period: 0.0,
    },
    // Phased: the phase swings its edges. Closed: Place on the cycle scales it through the point.
    TrapSpec {
        key: "polygon-wave",
        wgsl: "TRAP_POLYGON_WAVE",
        turns: true,
        sized: true,
        closed: true,
        tier: TrapTier::Polygon,
        phased: true,
        harmonic: false,
        overlaid: false,
        period: 0.0,
    },
    // Phased for the square plate and two modes (the plan's later steps); one round mode's phase is a
    // turn by its symmetry (`TrapType::phase_rule`). Closed: its rim, scaled through the cycle point.
    TrapSpec {
        key: "drum",
        wgsl: "TRAP_DRUM",
        turns: true,
        sized: true,
        closed: true,
        tier: TrapTier::Drum,
        phased: true,
        harmonic: false,
        overlaid: false,
        period: 0.0,
    },
];

/// J_m's first four positive zeros j_mk, m 0 to 8 (mpmath at 30 digits, checked against scipy,
/// 2026-12-10): a round drum's (m, n) mode is still on the circles r = j_mk / j_mn, k ≤ n.
pub const BESSEL_ZEROS: [[f64; 4]; 9] = [
    [
        2.404825557695773,
        5.520078110286311,
        8.653727912911013,
        11.791534439014281,
    ],
    [
        3.8317059702075125,
        7.015586669815619,
        10.173468135062722,
        13.323691936314223,
    ],
    [
        5.135622301840683,
        8.417244140399864,
        11.619841172149059,
        14.795951782351262,
    ],
    [
        6.380161895923983,
        9.76102312998167,
        13.015200721698434,
        16.223466160318768,
    ],
    [
        7.588342434503804,
        11.064709488501185,
        14.37253667161759,
        17.615966049804832,
    ],
    [
        8.771483815959954,
        12.338604197466944,
        15.70017407971167,
        18.98013387517992,
    ],
    [
        9.936109524217684,
        13.589290170541217,
        17.003819667816014,
        20.320789213566506,
    ],
    [
        11.086370019245084,
        14.821268727013171,
        18.287582832481725,
        21.6415410198484,
    ],
    [
        12.225092264004655,
        16.03777419088771,
        19.554536430997054,
        22.945173131874622,
    ],
];

/// The round drum's mode ([`TrapWaves::mode`]): m diameters, 0 to 8, and n circles with the rim, 1 to 4.
pub const DRUM_M_MIN: u32 = 0;
pub const DRUM_M_MAX: u32 = 8;
pub const DRUM_N_MIN: u32 = 1;
pub const DRUM_N_MAX: u32 = 4;

/// The round drum's still circles inside its rim for mode (m, n): j_mk / j_mn for k = 1 to n − 1,
/// the slots past them the rim's 1 (which the rim's own distance covers, so they add nothing). The
/// shader reads them from the drum's words ([`TrapWaves::words`]).
pub fn drum_radii(m: u32, n: u32) -> [f64; 3] {
    let row = BESSEL_ZEROS[m.clamp(DRUM_M_MIN, DRUM_M_MAX) as usize];
    let n = n.clamp(DRUM_N_MIN, DRUM_N_MAX) as usize;
    std::array::from_fn(|k| if k + 1 < n { row[k] / row[n - 1] } else { 1.0 })
}

/// The round drum's distance at size 1 ([`TrapType::Drum`]), mode (m, n) with the still circles
/// `radii` inside the rim ([`drum_radii`]): exactly, the nearest of its m diameters (cos mθ = 0, the
/// lines at θ = 90°/m + k·180°/m through the center, none for m = 0), its circles and its rim; beyond
/// the rim, the rim (the diameters end on it). The shader's `trap_drum` takes the same steps.
pub fn drum_round(x: f64, y: f64, m: u32, radii: [f64; 3]) -> f64 {
    let rho = x.hypot(y);
    if rho >= 1.0 {
        return rho - 1.0;
    }
    let mut d = 1.0 - rho;
    for r in radii {
        d = d.min((rho - r).abs());
    }
    let m = m.min(DRUM_M_MAX);
    if m > 0 {
        d = d.min(drum_diameter_dist(x, y, m));
    }
    d
}

/// The distance from (x, y) to the nearest of the round drum's m diameters (the lines at
/// θ = 90°/m + k·180°/m through the center; its foot inside the rim when (x, y) is): the line picked by
/// the angle, rounded as +0.5 and floor as the shader does, then the distance as the projection on its
/// normal, and on the vertical diameter (odd m) |x| exactly. ⛔Not ρ·|sin| of the angle from the line:
/// in the shader's f32 the angle near 90° steps by ~1e-7, so a point 3e-9 off the vertical diameter
/// read 0, and at a deep Burning Ship every pixel's nearest approach was 0 where the BLA's folded
/// reference minimum (this f64) read 3.4e-9: 92% of the pixels apart (the coloring matrix,
/// 2026-12-10). At the center, 0.
pub fn drum_diameter_dist(x: f64, y: f64, m: u32) -> f64 {
    let sector = std::f64::consts::PI / f64::from(m);
    let a = y.atan2(x) - 0.5 * sector;
    let k = (a / sector + 0.5).floor();
    let idx = (k as i64).rem_euclid(i64::from(m)) as u32;
    if !m.is_multiple_of(2) && 2 * idx + 1 == m {
        return x.abs();
    }
    let (s, c) = (0.5 * sector + k * sector).sin_cos();
    (c * y - s * x).abs()
}

/// J_m(x), the Bessel function of the first kind, by its power series: good to ~1e-9 for x up to the
/// drums' 23 in f64 (its largest terms are ~1e7 there). J_−1 = −J_1.
pub fn bessel_j(m: i32, x: f64) -> f64 {
    if m < 0 {
        return if m % 2 == 0 { 1.0 } else { -1.0 } * bessel_j(-m, x);
    }
    let m = m as u32;
    let mut term = (0.5 * x).powi(m as i32) / (1..=m).map(f64::from).product::<f64>();
    let mut sum = term;
    // Every term to 90: past x/2 they fall fast, and by 90 they are far under f64's reach at x = 23.
    for k in 1..90u32 {
        term *= -(0.25 * x * x) / (f64::from(k) * f64::from(k + m));
        sum += term;
    }
    sum
}

/// Samples in a round drum's radial table ([`drum_table`]), from the center to the rim.
pub const DRUM_TABLE_N: usize = 512;

/// A round drum mode's radial profile R(r) = J_m(j_mn r) and its slope R′(r) = j_mn J′_m(j_mn r)
/// (J′_m = (J_{m−1} − J_{m+1}) / 2), r from 0 at the center to 1 at the rim, where R is 0.
fn drum_profile([m, n]: [u32; 2], r: f64) -> (f64, f64) {
    let m = m.min(DRUM_M_MAX);
    let j = BESSEL_ZEROS[m as usize][n.clamp(DRUM_N_MIN, DRUM_N_MAX) as usize - 1];
    let x = j * r;
    let m = m as i32;
    (
        bessel_j(m, x),
        j * 0.5 * (bessel_j(m - 1, x) - bessel_j(m + 1, x)),
    )
}

/// The round drum's two modes' radial table, as the shader reads it from the reference buffer (coloring
/// plan §12, step 8): [`DRUM_TABLE_N`] samples r_k = k / (N − 1), each `[R₁, R₁′, R₂, R₂′]` in f32.
/// The shader and [`drum_round_two`] interpolate it the same way ([`drum_table_at`]).
pub fn drum_table(mode: [u32; 2], mode2: [u32; 2]) -> Vec<[f32; 4]> {
    (0..DRUM_TABLE_N)
        .map(|k| {
            let r = k as f64 / (DRUM_TABLE_N - 1) as f64;
            let ((a, da), (b, db)) = (drum_profile(mode, r), drum_profile(mode2, r));
            [a as f32, da as f32, b as f32, db as f32]
        })
        .collect()
}

/// The table at radius `r` (0 to 1): R₁ and R₂ by cubic Hermite from the samples and their slopes,
/// R₁′ and R₂′ linearly between them. The shader's `trap_drum_table` takes the same steps in f32.
pub fn drum_table_at(table: &[[f32; 4]], r: f64) -> [f64; 4] {
    let last = table.len() - 1;
    let t = r.clamp(0.0, 1.0) * last as f64;
    let k = (t.floor() as usize).min(last - 1);
    let u = t - k as f64;
    let h = 1.0 / last as f64;
    let (a, b) = (table[k].map(f64::from), table[k + 1].map(f64::from));
    let (h00, h10) = (
        (1.0 + 2.0 * u) * (1.0 - u) * (1.0 - u),
        u * (1.0 - u) * (1.0 - u),
    );
    let (h01, h11) = (u * u * (3.0 - 2.0 * u), u * u * (u - 1.0));
    [
        h00 * a[0] + h10 * h * a[1] + h01 * b[0] + h11 * h * b[1],
        a[1] + (b[1] - a[1]) * u,
        h00 * a[2] + h10 * h * a[3] + h01 * b[2] + h11 * h * b[3],
        a[3] + (b[3] - a[3]) * u,
    ]
}

/// `f` with the radial table of `mode` and `mode2` ([`drum_table`]), built once a thread for the last
/// few pairs asked for: a distance asked at every point of every orbit must not build it each time.
pub fn with_drum_table<R>(mode: [u32; 2], mode2: [u32; 2], f: impl FnOnce(&[[f32; 4]]) -> R) -> R {
    type Tables = Vec<(([u32; 2], [u32; 2]), std::rc::Rc<Vec<[f32; 4]>>)>;
    thread_local! {
        static TABLES: std::cell::RefCell<Tables> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let table = TABLES.with(|t| {
        let mut t = t.borrow_mut();
        if let Some((_, table)) = t.iter().find(|(k, _)| *k == (mode, mode2)) {
            return table.clone();
        }
        let table = std::rc::Rc::new(drum_table(mode, mode2));
        if t.len() >= 4 {
            t.remove(0);
        }
        t.push(((mode, mode2), table.clone()));
        table
    });
    f(&table)
}

/// The round drum with two modes at size 1 ([`TrapType::Drum`], [`TrapWaves::mode2`]): the still set of
/// f = cos φ R₁(r) cos(m₁θ) + sin φ R₂(r) cos(m₂θ), the phase blending one mode's figure into the
/// other's, to first order |f| / |∇f| (the gradient in polar form from the table's slopes), the nearer
/// of that and the rim; beyond the rim, the rim (both modes are still on it). `table` from
/// [`drum_table`] for the two modes; `phase` in radians. The shader's `trap_drum_two` takes the same
/// steps.
pub fn drum_round_two(x: f64, y: f64, table: &[[f32; 4]], [m1, m2]: [u32; 2], phase: f64) -> f64 {
    let rho = x.hypot(y);
    if rho >= 1.0 {
        return rho - 1.0;
    }
    let th = if rho == 0.0 { 0.0 } else { y.atan2(x) };
    let [r1, d1, r2, d2] = drum_table_at(table, rho);
    let (sp, cp) = phase.sin_cos();
    let (m1, m2) = (f64::from(m1.min(DRUM_M_MAX)), f64::from(m2.min(DRUM_M_MAX)));
    let ((s1, c1), (s2, c2)) = ((m1 * th).sin_cos(), (m2 * th).sin_cos());
    let f = cp * r1 * c1 + sp * r2 * c2;
    let fr = cp * d1 * c1 + sp * d2 * c2;
    let ft = -(cp * m1 * r1 * s1 + sp * m2 * r2 * s2) / rho.max(1.0e-6);
    (f.abs() / fr.hypot(ft).max(1.0e-30)).min(1.0 - rho)
}

/// The vibrating polygon's distance at size 1 ([`TrapType::PolygonWave`]): `n` sides, corners on the
/// unit circle and edge 0 flat at the bottom; edge j, from corner j to corner j + 1 counterclockwise,
/// a string of length L = 2 sin(π/n) pinned at both, its points moved out along its normal by
/// y(u) = A sin(kπu/L), A = a·L·s_j: s_j = cos φ together, cos φ·(−1)^j alternately, cos(φ − 2πj/n)
/// in turn. To first order |v − y| / √(1 + y′²) in the edge's frame (u along it, v out), and past a
/// corner (across the curve's normal there) the corner's distance; the edge whose sector the point's
/// angle is in and its nearer neighbor, the nearer of the two (the shader's `trap_polygon_wave`, the
/// same steps).
/// `motion`: 0 together, 1 alternately, 2 in turn.
pub fn polygon_wave(x: f64, y: f64, n: u32, k: u32, motion: u32, a: f64, phase: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    let nf = f64::from(n.max(3));
    let sector = TAU / nf;
    let first = -0.5 * PI - PI / nf;
    let half = (PI / nf).sin();
    let apothem = (PI / nf).cos();
    // At the very center the angle is undefined (WGSL leaves atan2(0, 0) to the implementation): 0.
    let ang = if x == 0.0 && y == 0.0 {
        0.0
    } else {
        y.atan2(x)
    };
    let s = (ang - first) / sector;
    let j = s.floor().rem_euclid(nf);
    let jn = if s - s.floor() < 0.5 {
        (j - 1.0).rem_euclid(nf)
    } else {
        (j + 1.0).rem_euclid(nf)
    };
    let edge = |j: f64| -> f64 {
        let (sn, cs) = (first + (j + 0.5) * sector).sin_cos();
        // The edge's frame: its middle's direction along +x, so the edge is x = apothem, y from −L/2.
        let (px, py) = (cs * x + sn * y, cs * y - sn * x);
        let swing = match motion {
            1 => phase.cos() * if j.rem_euclid(2.0) == 0.0 { 1.0 } else { -1.0 },
            2 => (phase - TAU * j / nf).cos(),
            _ => phase.cos(),
        };
        let amp = a * 2.0 * half * swing;
        let (u, v) = (py + half, px - apothem);
        let kl = f64::from(k) * PI / (2.0 * half);
        // ⭐Past a corner, the corner's distance; "past" across the CURVE's normal there, not the
        // straight edge's: across that line the first-order distance equals the corner's, so the
        // field is continuous. Across the straight edge's normal it jumped by the factor
        // √(1 + y′²), 27% at amplitude 0.3 (seen as straight lines from the corners in the prototype,
        // found 2026-12-10 by the symmetry test). y′ at the ends: amp·kπ/L and amp·kπ/L·cos kπ.
        let slope0 = amp * kl;
        let slope1 = if k.is_multiple_of(2) { slope0 } else { -slope0 };
        if u + v * slope0 < 0.0 {
            return v.hypot(u);
        }
        if (u - 2.0 * half) + v * slope1 > 0.0 {
            return v.hypot(u - 2.0 * half);
        }
        let (sw, cw) = (kl * u).sin_cos();
        let dy = amp * kl * cw;
        // Held to the band the edge's curve lies in, |v| ≤ |amp|, as the ring's: far from a wavy edge
        // the first-order form divides by the slope at the point's own u and falls short.
        ((v - amp * sw).abs() / (1.0 + dy * dy).sqrt()).max(v.abs() - amp.abs())
    };
    edge(j).min(edge(jn))
}

/// How far from the origin the escape circle reaches that the ripples fill: 2, the Mandelbrot and
/// Julia sets' escape radius (`ripples_fill.png`; a Multibrot's is smaller, and its few rings beyond
/// it are crossed once on the way out).
pub const ESCAPE_REACH: f64 = 2.0;

/// The ripples' last ring ([`TrapType::Ripples`]): the last of r_k = (k + off)/`rings`, off the
/// phase (radians) as a part of a spacing, inside `reach`, the escape circle's farthest point from
/// the trap's center in the trap's own units ([`TrapPlace::ripples_reach`]). ⛔Never unbounded: the
/// trap measures every point an orbit visits below the bailout (|z| up to 256), and rings without end
/// put each such point within half a spacing of one, so the outside turns to noise
/// (`ripples_fill.png`, 2026-12-08).
pub fn ripples_last(rings: u32, phase: f64, reach: f64) -> u32 {
    // (Clamped to 4095 rings: 32 of them within a size of 1e-4, out to 2, would be 640,000.)
    let off = (phase / std::f64::consts::TAU).rem_euclid(1.0);
    (reach * f64::from(rings.max(1)) - off)
        .floor()
        .clamp(0.0, 4095.0) as u32
}

/// The ripples' distance at size 1 ([`TrapType::Ripples`]): to the nearest of the circles
/// r_k = (k + off)/`rings`, k from 0 to `last` ([`ripples_last`]), off the phase (radians) as a part
/// of a spacing. Exact: the nearest circle by rounding, held to the first and the last. The shader's
/// `trap_ripples` rounds the same way (+0.5 and floor, not round's ties).
pub fn ripples(x: f64, y: f64, rings: u32, phase: f64, last: u32) -> f64 {
    let n = f64::from(rings.max(1));
    let off = (phase / std::f64::consts::TAU).rem_euclid(1.0);
    let rho = x.hypot(y);
    let k = (rho * n - off + 0.5).floor().clamp(0.0, f64::from(last));
    (rho - (k + off) / n).abs()
}

/// The vibrating ring's distance at size 1 ([`TrapType::RingWave`]): r(θ) = 1 + `amp`·cos(nθ),
/// `amp` the amplitude its phase leaves (a cos φ standing), to first order |ρ − r| / √(1 + (r′/ρ)²),
/// held to the band the ring lies in: every point of it is between 1 − |amp| and 1 + |amp| from the
/// center, so a point nearer the center or farther out is at least that far. ⭐The bound is the
/// center's distance: there r′/ρ grows without end and the first-order form fell to 0, so the
/// orbits passing near the center drew as on the ring (against a brute-force distance to the sampled
/// curve, 2026-12-10, `circular-waves/ring_dist_check.py`: twelve lobes' median error 0.29 bounded to
/// 0.04, three lobes' 95th percentile 0.62 to 0.18).
pub fn ring_wave(x: f64, y: f64, n: u32, amp: f64) -> f64 {
    let rho = x.hypot(y);
    // At the very center the angle is undefined: the ring's nearest point is 1 − |amp| away (the
    // shader's guard too, where atan2(0, 0) is the implementation's).
    if rho == 0.0 {
        return 1.0 - amp.abs();
    }
    let (s, c) = (f64::from(n) * y.atan2(x)).sin_cos();
    let r = 1.0 + amp * c;
    let dr = -amp * f64::from(n) * s;
    let first = (rho - r).abs() / (1.0 + (dr / rho.max(1.0e-30)).powi(2)).sqrt();
    let a = amp.abs();
    first.max((1.0 - a) - rho).max(rho - (1.0 + a))
}

/// The polygon and star shapes in their own frame: `(n, outer radius, inner radius, the first outer
/// corner's angle)`. A regular polygon's inner radius is its edge midpoint's, `cos(π/n)`.
fn star_params(t: TrapType) -> Option<(f64, f64, f64, f64)> {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    match t {
        TrapType::Square => Some((4.0, 1.0, (PI / 4.0).cos(), FRAC_PI_4)),
        TrapType::Hexagon => Some((6.0, 1.0, (PI / 6.0).cos(), 0.0)),
        TrapType::Star => Some((5.0, 1.0, STAR_INNER, FRAC_PI_2)),
        _ => None,
    }
}

/// The S curve's top bowl (the shader's `trap_s_bowl`): the arc of radius [`S_RADIUS`] about
/// `(0, S_RADIUS)` from angle 0 counterclockwise to 270 degrees, in its own frame.
fn s_bowl(x: f64, y: f64) -> f64 {
    use std::f64::consts::FRAC_1_SQRT_2;
    let r = S_RADIUS;
    let (px, py) = (x, y - r);
    let (qx, qy) = ((FRAC_1_SQRT_2 * (px + py)).abs(), FRAC_1_SQRT_2 * (py - px));
    let (sx, sy) = (FRAC_1_SQRT_2, -FRAC_1_SQRT_2);
    if sy * qx > sx * qy {
        return (qx - sx * r).hypot(qy - sy * r);
    }
    // The arc's distance from the unturned p, as the shader must take it (see `trap_s_bowl`).
    (px.hypot(py) - r).abs()
}

/// The sinc's height and slope at `x` (the shader's `trap_sinc`): sin(v)/v for v = [`SINC_FREQ`]·x,
/// and near the center its series, where the quotient's slope loses its digits to cancellation.
fn sinc(x: f64) -> (f64, f64) {
    let v = SINC_FREQ * x;
    let v2 = v * v;
    if v.abs() < 0.5 {
        let y = 1.0 - v2 / 6.0 * (1.0 - v2 / 20.0 * (1.0 - v2 / 42.0 * (1.0 - v2 / 72.0)));
        let dy = -v / 3.0 * (1.0 - v2 / 10.0 * (1.0 - v2 / 28.0 * (1.0 - v2 / 54.0 * (1.0 - v2 / 88.0))));
        return (y, SINC_FREQ * dy);
    }
    let (s, c) = v.sin_cos();
    (s / v, SINC_FREQ * (v * c - s) / v2)
}

/// The square wave's height and slope at `x` (the shader's `trap_square_wave`): its Fourier series
/// [`SINE_AMP`]·(4/π)·Σ sin((2k−1)·u)/(2k−1) over the first `n` odd harmonics, u = [`SINE_FREQ`]·x +
/// `phase`, each harmonic's angle the last one's turned by 2u, so one sine and cosine serve them all.
fn square_wave(x: f64, phase: f64, n: u32) -> (f64, f64) {
    let u = SINE_FREQ * x + phase;
    let (s1, c1) = u.sin_cos();
    let (s2, c2) = (2.0 * s1 * c1, c1 * c1 - s1 * s1);
    let (mut s, mut c) = (s1, c1);
    let (mut y, mut dy) = (0.0, 0.0);
    for k in 0..n {
        y += s / f64::from(2 * k + 1);
        dy += c;
        (s, c) = (s * c2 + c * s2, c * c2 - s * s2);
    }
    let h = SINE_AMP * 4.0 / std::f64::consts::PI;
    (h * y, h * SINE_FREQ * dy)
}

/// The sine wave with its first `n` harmonics overlaid (user 2026-11-25): how far `(x, y)` is from
/// the nearest of the curves y = [`SINE_AMP`]·sin(k·u), k = 1 to `n`, u = [`SINE_FREQ`]·x + `phase`,
/// each to first order (the shader's `trap_sine_overlaid`). Each harmonic's angle is the last one's
/// turned by u, so one sine and cosine serve them all; the first curve is the sine wave itself.
fn sine_overlaid(x: f64, y: f64, phase: f64, n: u32) -> f64 {
    let u = SINE_FREQ * x + phase;
    let (s1, c1) = u.sin_cos();
    let (mut s, mut c) = (s1, c1);
    let mut best = f64::INFINITY;
    for k in 1..=n {
        best = best.min(curve_dist(y, (SINE_AMP * s, SINE_AMP * SINE_FREQ * f64::from(k) * c)));
        (s, c) = (s * c1 + c * s1, c * c1 - s * s1);
    }
    best
}

/// How far `(x, y)` is from the curve whose height and slope at `x` are `(f, df)`, to first order.
fn curve_dist(y: f64, (f, df): (f64, f64)) -> f64 {
    (y - f).abs() / (1.0 + df * df).sqrt()
}

impl TrapType {
    /// Whether it reads the standing-wave settings ([`TrapPlace::waves`], coloring plan §12): the
    /// vibrating ring, the ripples, the vibrating polygon and the drum.
    pub fn reads_waves(self) -> bool {
        matches!(
            self,
            TrapType::RingWave | TrapType::Ripples | TrapType::PolygonWave | TrapType::Drum
        )
    }
    /// How a phase moves it placed with `waves` (coloring plan §12): `(phased, period)` as
    /// [`TrapSpec::phased`] and [`TrapSpec::period`] say, but a running ring turns, 360°/n every 360°
    /// of phase (a wave running round a ring is the ring turned, one lobe each full wave), where a
    /// standing one keeps its phase for its wave; and the round drum in one mode turns by its
    /// symmetry, 180°/m every 360° (cos mθ and sin mθ ring at one pitch, so every mix of the two is the
    /// mode turned), and with m = 0, all circles, a phase does nothing.
    pub fn phase_rule(self, waves: TrapWaves) -> (bool, f32) {
        let s = self.spec();
        if self == TrapType::RingWave && waves.wave == RingWave::Running {
            return (
                false,
                360.0 / waves.lobes.clamp(RING_LOBES_MIN, RING_LOBES_MAX) as f32,
            );
        }
        // The square plate's phase is its own (it mixes the plate's pair of figures, or two modes), and
        // so is a round drum's with two modes (it blends them).
        if self == TrapType::Drum && waves.drum == DrumShape::Round && waves.mode2.is_none() {
            let m = waves.mode[0].clamp(DRUM_M_MIN, DRUM_M_MAX);
            return (false, if m == 0 { 0.0 } else { 180.0 / m as f32 });
        }
        (s.phased, s.period)
    }
    /// Whether a phase changes it: it slides the waves along themselves (`TrapSpec::phased`) and
    /// turns every other shape that turns (`TrapSpec::period`). The panel offers the Phase slider and
    /// its animation exactly where this holds.
    pub fn takes_phase(self) -> bool {
        let s = self.spec();
        s.phased || s.period > 0.0
    }
    /// Every shape, in the table's order.
    pub const ALL: [TrapType; 16] = [
        TrapType::Point,
        TrapType::Cross,
        TrapType::Circle,
        TrapType::Line,
        TrapType::Square,
        TrapType::Hexagon,
        TrapType::Star,
        TrapType::Sine,
        TrapType::SCurve,
        TrapType::Sinc,
        TrapType::SquareWave,
        TrapType::Outline,
        TrapType::RingWave,
        TrapType::Ripples,
        TrapType::PolygonWave,
        TrapType::Drum,
    ];
    /// This shape's row of the table.
    pub const fn spec(self) -> &'static TrapSpec {
        &TRAPS[self as usize]
    }
    /// Its GPU number in this build. Never store it.
    pub const fn gpu_id(self) -> u32 {
        self as u32
    }
    /// The shape a GPU number stands for in this build.
    pub fn from_gpu_id(id: u32) -> Option<TrapType> {
        TrapType::ALL.get(id as usize).copied()
    }
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        self.spec().key
    }
    /// The shape a key names, if any.
    pub fn parse_key(s: &str) -> Option<TrapType> {
        TrapType::ALL.into_iter().find(|t| t.key() == s)
    }
    /// The shape a key names, or the point trap for one it does not know.
    pub fn from_key(s: &str) -> TrapType {
        TrapType::parse_key(s).unwrap_or_default()
    }
    /// [`unit_dist`](Self::unit_dist) with a wave shifted by `phase` radians along itself (the sine,
    /// `y = A·sin(F·x + phase)`, and the square wave), and `count` its count ([`TrapPlace::count`]):
    /// the square wave summed from that many odd harmonics, the sine wave with that many of its own
    /// overlaid (1, the wave alone, exactly as before); every other shape has neither.
    pub fn unit_dist_at(self, zx: f64, zy: f64, phase: f64, count: u32) -> f64 {
        let harmonics = count;
        match self {
            TrapType::Sine if count > 1 => sine_overlaid(zx, zy, phase, count),
            TrapType::Sine if phase != 0.0 => {
                let (s, c) = (SINE_FREQ * zx + phase).sin_cos();
                (zy - SINE_AMP * s).abs() / (1.0 + (SINE_AMP * SINE_FREQ * c).powi(2)).sqrt()
            }
            TrapType::SquareWave => curve_dist(zy, square_wave(zx, phase, harmonics)),
            _ => self.unit_dist(zx, zy),
        }
    }
    /// [`unit_dist_at`](Self::unit_dist_at) for a shape that reads the standing-wave settings
    /// `waves` too ([`Self::reads_waves`]): the vibrating ring with its lobes and its amplitude, a
    /// standing wave's swing a cos(`phase`) (a running ring's phase is already its turn, 0 here); the
    /// ripples with their rings, moved out by the phase, `last` the last one ([`ripples_last`], which
    /// the placement gives: [`TrapPlace::wave_words`]).
    pub fn unit_dist_waves(
        self,
        zx: f64,
        zy: f64,
        phase: f64,
        count: u32,
        waves: TrapWaves,
        last: u32,
    ) -> f64 {
        match self {
            TrapType::RingWave => ring_wave(
                zx,
                zy,
                waves.lobes,
                f64::from(waves.amplitude) * phase.cos(),
            ),
            TrapType::Ripples => ripples(zx, zy, waves.rings, phase, last),
            TrapType::PolygonWave => polygon_wave(
                zx,
                zy,
                waves.sides,
                waves.edge_mode,
                waves.edges_bits(),
                f64::from(waves.amplitude),
                phase,
            ),
            // The square plate: its phase mixes its figures (or its two modes).
            TrapType::Drum if waves.drum == DrumShape::Square => {
                drum_square(zx, zy, waves.mode, phase, waves.mode2)
            }
            // The round drum with two modes: its phase blends them, through their radial table.
            TrapType::Drum if waves.mode2.is_some() => {
                let m2 = waves.mode2.unwrap_or_default();
                with_drum_table(waves.mode, m2, |t| {
                    drum_round_two(zx, zy, t, [waves.mode[0], m2[0]], phase)
                })
            }
            // One round mode: its phase is already its turn.
            TrapType::Drum => drum_round(
                zx,
                zy,
                waves.mode[0],
                drum_radii(waves.mode[0], waves.mode[1]),
            ),
            _ => self.unit_dist_at(zx, zy, phase, count),
        }
    }
    /// How far `z` is from the unit shape at the origin, the outline's drawing for [`TrapType::Outline`]
    /// (without one, the point): the shader's distance in `aux_step`.
    pub fn unit_dist_with(self, outline: Option<&crate::outline::Outline>, zx: f64, zy: f64) -> f64 {
        match (self, outline) {
            (TrapType::Outline, Some(o)) => o.dist(zx, zy),
            _ => self.unit_dist(zx, zy),
        }
    }
    /// How far `z` is from the unit shape at the origin: the shader's distance in `aux_step`.
    pub fn unit_dist(self, zx: f64, zy: f64) -> f64 {
        use std::f64::consts::{FRAC_1_SQRT_2, PI};
        match self {
            TrapType::Cross => zx.abs().min(zy.abs()),
            TrapType::Circle => ((zx * zx + zy * zy).sqrt() - 1.0).abs(),
            TrapType::Point => (zx * zx + zy * zy).sqrt(),
            TrapType::Line => zy.abs(),
            // The shader's forms, with no angle taken (see `trap_extra_dist` in mandelbrot.wgsl).
            TrapType::Square => {
                let (qx, qy) = (zx.abs() - FRAC_1_SQRT_2, zy.abs() - FRAC_1_SQRT_2);
                (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)).abs()
            }
            TrapType::Hexagon => {
                let (kx, ky) = (-(3.0f64.sqrt()) / 2.0, 0.5);
                let (mut px, mut py) = (zx.abs(), zy.abs());
                let t = 2.0 * (kx * px + ky * py).min(0.0);
                (px, py) = (px - t * kx, py - t * ky);
                (px - px.clamp(-0.5, 0.5)).hypot(py - 3.0f64.sqrt() / 2.0)
            }
            TrapType::Star => {
                let (c, s) = ((PI / 5.0).cos(), (PI / 5.0).sin());
                let (k1, k2) = ((c, -s), (-c, -s));
                let (mut px, mut py) = (zx.abs(), zy);
                let t = 2.0 * (k1.0 * px + k1.1 * py).max(0.0);
                (px, py) = (px - t * k1.0, py - t * k1.1);
                let t = 2.0 * (k2.0 * px + k2.1 * py).max(0.0);
                (px, py) = (px - t * k2.0, py - t * k2.1);
                (px, py) = (px.abs(), py - 1.0);
                let (bx, by) = (STAR_INNER * s, STAR_INNER * c - 1.0);
                let h = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
                (px - bx * h).hypot(py - by * h)
            }
            TrapType::Sine => {
                let (s, c) = (SINE_FREQ * zx).sin_cos();
                (zy - SINE_AMP * s).abs() / (1.0 + (SINE_AMP * SINE_FREQ * c).powi(2)).sqrt()
            }
            TrapType::SCurve => s_bowl(zx, zy).min(s_bowl(-zx, -zy)),
            TrapType::Sinc => curve_dist(zy, sinc(zx)),
            TrapType::SquareWave => curve_dist(zy, square_wave(zx, 0.0, HARMONICS_DEFAULT)),
            // Its drawing is the view's, not this type's: `unit_dist_with` measures it.
            TrapType::Outline => (zx * zx + zy * zy).sqrt(),
            // At its default settings, standing at phase 0 ([`Self::unit_dist_waves`] otherwise).
            TrapType::RingWave => ring_wave(
                zx,
                zy,
                TrapWaves::DEFAULT.lobes,
                f64::from(TrapWaves::DEFAULT.amplitude),
            ),
            // Its default rings at phase 0, out to the escape circle from the origin, 2.
            TrapType::Ripples => {
                let n = TrapWaves::DEFAULT.rings;
                ripples(zx, zy, n, 0.0, ripples_last(n, 0.0, ESCAPE_REACH))
            }
            // Its default sides, mode and amplitude, together, at phase 0.
            TrapType::PolygonWave => {
                let w = TrapWaves::DEFAULT.for_shape(TrapType::PolygonWave);
                polygon_wave(
                    zx,
                    zy,
                    w.sides,
                    w.edge_mode,
                    w.edges_bits(),
                    f64::from(w.amplitude),
                    0.0,
                )
            }
            // Its default mode, unturned.
            TrapType::Drum => {
                let [m, n] = TrapWaves::DEFAULT.mode;
                drum_round(zx, zy, m, drum_radii(m, n))
            }
        }
    }

    /// Which pipelines must carry this shape placed at `place` ([`TrapTier`]): its row's tier, but the
    /// sine wave with harmonics overlaid is the waves' (its loop kept out of the Extra pipelines, as
    /// the square wave's is), and the drum as a square plate or with a second mode is the Chladni
    /// figures'.
    pub fn tier_for(self, place: TrapPlace) -> TrapTier {
        if self == TrapType::Sine && place.sine_harmonics > 1 {
            TrapTier::Waves
        } else if self == TrapType::Drum
            && (place.waves.drum == DrumShape::Square || place.waves.mode2.is_some())
        {
            TrapTier::Chladni
        } else {
            self.spec().tier
        }
    }

    /// The point of the shape, in its own frame at size 1, that Place on the cycle puts on the cycle
    /// ([`TrapPlace::on_cycle`]) for an open shape: its center, which every one but the sinc passes
    /// through; the sinc's peak.
    pub fn anchor(self) -> (f64, f64) {
        match self {
            TrapType::Sinc => (0.0, 1.0),
            _ => (0.0, 0.0),
        }
    }

    /// [`unit_radius`](Self::unit_radius) for the shape placed with `phase` (radians) and `waves`: the
    /// vibrating ring's own radius there, 1 + a cos(φ) cos(n·angle) (a running ring's turn is in the
    /// angle already, measured from its rotation); the vibrating polygon's, where the ray first leaves
    /// it, found by halving along the ray (Place on the cycle asks once a press).
    pub fn unit_radius_waves(self, angle: f64, phase: f64, waves: TrapWaves) -> Option<f64> {
        match self {
            // The square plate's outline is the square trap's square.
            TrapType::Drum if waves.drum == DrumShape::Square => {
                TrapType::Square.unit_radius(angle)
            }
            TrapType::RingWave => Some(
                1.0 + f64::from(waves.amplitude)
                    * phase.cos()
                    * (f64::from(waves.lobes) * angle).cos(),
            ),
            TrapType::PolygonWave => {
                // Inside, the signed distance along the ray is negative toward the outline: from the
                // center (inside, the bound keeps the bowed-in edges off it) out past the corners'
                // circle and the bowed-out edges (outside), the first crossing by bisection.
                let w = waves.for_shape(TrapType::PolygonWave);
                let d = |r: f64| {
                    polygon_wave(
                        r * angle.cos(),
                        r * angle.sin(),
                        w.sides,
                        w.edge_mode,
                        w.edges_bits(),
                        f64::from(w.amplitude),
                        phase,
                    )
                };
                let outside = |r: f64, h: f64| {
                    // Outside the outline when the straight edge's side plus its bow is passed: the
                    // first-order distance has no sign, so step out from the center and take the
                    // first radius where the distance stops falling and starts rising past 0. A
                    // radius within h/2 short of the outline reads as outside too (the distance h
                    // further on is past it and larger), so the halving below takes h = 1e-12: the
                    // scan's 1e-6 left the radius 5e-7 short (the unit test, 2026-12-10). ⛔Not a
                    // step that shrinks with the bracket: early on, wide, it takes a radius well short
                    // of the outline for the bracket's top, which no later halving tests again.
                    d(r) < 1e-12 || d(r + h) > d(r)
                };
                let (mut lo, mut hi) = (0.0, 0.0);
                let mut r = 0.0;
                while r < 3.0 {
                    if outside(r, 1e-6) {
                        hi = r;
                        break;
                    }
                    lo = r;
                    r += 0.01;
                }
                if hi == 0.0 {
                    return Some(1.0);
                }
                // The scan's radius reads outside with its step and may be up to half of it short;
                // one step further it is past the outline whatever the halving's step.
                hi += 1e-6;
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if outside(mid, 1e-12) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                Some(hi)
            }
            _ => self.unit_radius(angle),
        }
    }
    /// A closed shape's outline radius in direction `angle` at size 1 ([`TrapSpec::closed`]): how
    /// far from its center the ray at that angle meets it. `None` for an open shape.
    pub fn unit_radius(self, angle: f64) -> Option<f64> {
        // The ripples' size is the circle their rings are counted in; the drum's, its rim.
        if matches!(self, TrapType::Circle | TrapType::Ripples | TrapType::Drum) {
            return Some(1.0);
        }
        if matches!(self, TrapType::RingWave | TrapType::PolygonWave) {
            return self.unit_radius_waves(angle, 0.0, TrapWaves::DEFAULT);
        }
        let (n, ro, ri, a0) = star_params(self)?;
        let sector = std::f64::consts::TAU / n;
        let mut a = (angle - a0).rem_euclid(sector);
        if a > 0.5 * sector {
            a = sector - a;
        }
        // The ray (cos a, sin a) against the edge from (ro, 0) to ri·(cos, sin)(sector/2).
        let (sn, cs) = (0.5 * sector).sin_cos();
        let (bx, by) = (ri * cs, ri * sn);
        let (uy, ux) = a.sin_cos();
        let (vx, vy) = (bx - ro, by);
        // cross(u, A + t·V) = 0 for A = (ro, 0): t = uy·ro / (ux·vy − uy·vx).
        let t = uy * ro / (ux * vy - uy * vx);
        Some(ux * (ro + t * vx) + uy * (t * vy))
    }
}

/// Where the orbit trap sits, how it is turned and how large it is (coloring plan F4, part 1).
///
/// The shape's own coordinates are `w = R(−rotation)·(z − center) / size`; the distance is measured
/// there and scaled back, `size · shape(w)`, so it stays a distance in the orbit's plane: the point
/// trap is `|z − center|`, the cross is the two lines through `center` turned by `rotation`, and the
/// circle's radius is `size`.
///
/// A shape ignores what it does not use ([`TrapPlace::for_shape`]). The default is each shape as it
/// always was, and a placement at the default computes exactly as before, with no transform (on the
/// GPU too), so a view that never moved its trap keeps every bit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapPlace {
    /// The trap's center in the orbit's plane, `[re, im]`.
    pub center: [f32; 2],
    /// Its turn, in degrees counterclockwise.
    pub rotation: f32,
    /// Its size: the circle's radius. 1: the unit shape.
    pub size: f32,
    /// Its phase, in degrees: the wave shifted along itself, a full wave every 360°
    /// ([`TrapSpec::phased`]; user 2026-11-25). Wrapped into [-180, 180).
    pub phase: f32,
    /// How many odd harmonics the square wave sums ([`TrapSpec::harmonic`]; user 2026-11-25),
    /// [`HARMONICS_MIN`] to [`HARMONICS_MAX`].
    pub harmonics: u32,
    /// How many of the sine wave's harmonics are drawn, overlaid, at its height ([`TrapSpec::overlaid`];
    /// user 2026-11-25): 1, the wave alone, to [`HARMONICS_MAX`]. Its own count, not the square
    /// wave's, whose default of 5 would otherwise draw a sine wave picked after it five times over.
    pub sine_harmonics: u32,
    /// ⭐The point the shape turns around, as an offset from its center in the orbit's plane (user
    /// 2026-12-08: "allow rotation around a point offset from the shape center"); `[0, 0]`, its own
    /// center. Off its center, the rotation and the phase move the shape around it, every shape (the
    /// point and the circle too, which look the same turned in place), and the phase turns it a whole
    /// turn every 360°, so its animation goes round the pivot and loops with no jump.
    /// [`Self::for_shape`] folds it into the center and the turn.
    pub pivot: [f32; 2],
    /// The standing-wave shapes' settings (coloring plan §12): the vibrating ring's, the ripples',
    /// the drums' and the vibrating polygon's. Each at its own default where a shape ignores it
    /// ([`TrapWaves::for_shape`]).
    pub waves: TrapWaves,
}

/// The vibrating ring's wave (coloring plan §12): its lobes swelling and shrinking in place, or
/// running round it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum RingWave {
    #[default]
    Standing,
    Running,
}

impl RingWave {
    /// Both waves.
    pub const ALL: [RingWave; 2] = [RingWave::Standing, RingWave::Running];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            RingWave::Standing => "standing",
            RingWave::Running => "running",
        }
    }
    /// The wave a key names, if any.
    pub fn parse_key(s: &str) -> Option<RingWave> {
        RingWave::ALL.into_iter().find(|w| w.key() == s.trim())
    }
    /// The wave a key names: standing for an empty or unknown key.
    pub fn from_key(s: &str) -> RingWave {
        RingWave::parse_key(s).unwrap_or_default()
    }
}

/// The drum's outline (coloring plan §12): a round drum's still lines, or a square plate's Chladni
/// figure.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum DrumShape {
    #[default]
    Round,
    Square,
}

impl DrumShape {
    /// Both outlines.
    pub const ALL: [DrumShape; 2] = [DrumShape::Round, DrumShape::Square];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            DrumShape::Round => "round",
            DrumShape::Square => "square",
        }
    }
    /// The outline a key names, if any.
    pub fn parse_key(s: &str) -> Option<DrumShape> {
        DrumShape::ALL.into_iter().find(|d| d.key() == s.trim())
    }
    /// The outline a key names: round for an empty or unknown key.
    pub fn from_key(s: &str) -> DrumShape {
        DrumShape::parse_key(s).unwrap_or_default()
    }
}

/// The square plate's mode numbers ([`TrapWaves::mode`], [`TrapWaves::mode2`]): m and n each 0 to 8,
/// and never equal (with m = n the plate is still everywhere).
pub const PLATE_MODE_MAX: u32 = 8;
/// The second mode a square plate takes when it is first turned on: (2, 5), whose rings and diagonal
/// blend well with the first's default in the prototype (`circular-waves/defaults_square.py`).
pub const PLATE_MODE2_DEFAULT: [u32; 2] = [2, 5];
/// The second mode a round drum takes when it is first turned on: (1, 3), whose blend with the first's
/// default (3, 2) runs from three diameters through curves to one diameter and its circles
/// (`circular-waves/defaults_drum2.py`, 2026-12-10).
pub const DRUM_MODE2_DEFAULT: [u32; 2] = [1, 3];

/// Pairs of modes that blend well, the drum's panel offers them (the user: "a list of suggested pairs,
/// curated"; chosen at the prototype's four views at an even blend, 45°, each unlike the others,
/// `circular-waves/defaults_drum2.py`, 2026-12-10): the round drum's, then the square plate's.
pub const DRUM_PAIRS: [([u32; 2], [u32; 2]); 6] = [
    ([3, 2], [1, 3]),
    ([2, 1], [4, 2]),
    ([4, 2], [2, 3]),
    ([6, 1], [2, 2]),
    ([3, 1], [3, 3]),
    ([8, 1], [4, 3]),
];
pub const PLATE_PAIRS: [([u32; 2], [u32; 2]); 6] = [
    ([3, 2], [2, 5]),
    ([1, 2], [2, 5]),
    ([1, 3], [2, 4]),
    ([0, 2], [1, 4]),
    ([1, 4], [3, 5]),
    ([2, 4], [1, 7]),
];

/// A plate mode `[m, n]` in its range, its two numbers kept apart: with them equal, n moves up one (down
/// one from the top).
pub fn plate_mode(mode: [u32; 2]) -> [u32; 2] {
    let m = mode[0].min(PLATE_MODE_MAX);
    let n = mode[1].min(PLATE_MODE_MAX);
    if m != n {
        [m, n]
    } else if n < PLATE_MODE_MAX {
        [m, n + 1]
    } else {
        [m, n - 1]
    }
}

/// A drum's second mode in its range and kept apart from the first `mode`: a round drum's not equal to
/// it, a square plate's not equal to it either way round ((n, m)'s figure is (m, n)'s, negated). Either
/// would vanish at one phase of the blend and leave the whole drum still. Moved n by one until apart.
pub fn second_mode(drum: DrumShape, mode: [u32; 2], mode2: [u32; 2]) -> [u32; 2] {
    match drum {
        DrumShape::Round => {
            let mut m2 = [
                mode2[0].min(DRUM_M_MAX),
                mode2[1].clamp(DRUM_N_MIN, DRUM_N_MAX),
            ];
            if m2 == mode {
                m2[1] = if m2[1] < DRUM_N_MAX {
                    m2[1] + 1
                } else {
                    m2[1] - 1
                };
            }
            m2
        }
        DrumShape::Square => {
            let mut m2 = plate_mode(mode2);
            for _ in 0..4 {
                if m2 != mode && m2 != [mode[1], mode[0]] {
                    break;
                }
                m2 = plate_mode([m2[0], (m2[1] + 1) % (PLATE_MODE_MAX + 1)]);
            }
            m2
        }
    }
}

/// The square plate's half-side at size 1: the square trap's square, inscribed in the unit circle.
pub const PLATE_HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// One plate mode's classic figure F = A − B at (X, Y) across the plate (0 to 1 each), with its
/// derivatives in X and Y, and the other figure's G = A + B with its: A = cos(nπX) cos(mπY),
/// B = cos(mπX) cos(nπY). `[F, Fx, Fy, G, Gx, Gy]`.
fn plate_fields(x: f64, y: f64, [m, n]: [u32; 2]) -> [f64; 6] {
    use std::f64::consts::PI;
    let (mp, np) = (f64::from(m) * PI, f64::from(n) * PI);
    let (snx, cnx) = (np * x).sin_cos();
    let (smy, cmy) = (mp * y).sin_cos();
    let (smx, cmx) = (mp * x).sin_cos();
    let (sny, cny) = (np * y).sin_cos();
    let (a, b) = (cnx * cmy, cmx * cny);
    let (ax, ay) = (-np * snx * cmy, -mp * cnx * smy);
    let (bx, by) = (-mp * smx * cny, -np * cmx * sny);
    [a - b, ax - bx, ay - by, a + b, ax + bx, ay + by]
}

/// The square plate's distance at size 1 ([`TrapType::Drum`] with [`DrumShape::Square`]): its Chladni
/// figure's still lines, f = 0, to first order |f| / |∇f|, the nearer of that and its outline inside
/// the plate; outside it, the outline. One mode (`second` none): f = cos φ (A − B) + sin φ (A + B), the
/// classic figure at 0°, A's straight grid at 45°, the other figure at 90°, B's grid at 135°, the
/// same lines again from 180° (−f). Two modes: f = cos φ F₁ + sin φ F₂, their classic figures
/// blended. `phase` in radians. The shader's `trap_drum_square` takes the same steps.
pub fn drum_square(x: f64, y: f64, mode: [u32; 2], phase: f64, second: Option<[u32; 2]>) -> f64 {
    let s = PLATE_HALF;
    let (qx, qy) = (x.abs() - s, y.abs() - s);
    if qx.max(qy) > 0.0 {
        return qx.max(0.0).hypot(qy.max(0.0));
    }
    let (px, py) = ((x / s + 1.0) * 0.5, (y / s + 1.0) * 0.5);
    let one = plate_fields(px, py, mode);
    let (sp, cp) = phase.sin_cos();
    let (f, fx, fy) = match second {
        None => (
            cp * one[0] + sp * one[3],
            cp * one[1] + sp * one[4],
            cp * one[2] + sp * one[5],
        ),
        Some(m2) => {
            let two = plate_fields(px, py, m2);
            (
                cp * one[0] + sp * two[0],
                cp * one[1] + sp * two[1],
                cp * one[2] + sp * two[2],
            )
        }
    };
    // d/dx = d/dX · dX/dx, dX/dx = 1 / (2s); where the gradient vanishes (a crossing, an antinode) the
    // floor keeps the quotient finite, and the outline bounds it.
    let grad = fx.hypot(fy) / (2.0 * s);
    (f.abs() / grad.max(1.0e-30)).min(-qx.max(qy))
}

/// How the vibrating polygon's edges swing (coloring plan §12): all together, every other one the
/// other way (even sides only), or in turn round the polygon.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum EdgeMotion {
    #[default]
    Together,
    Alternate,
    InTurn,
}

impl EdgeMotion {
    /// The three motions.
    pub const ALL: [EdgeMotion; 3] = [
        EdgeMotion::Together,
        EdgeMotion::Alternate,
        EdgeMotion::InTurn,
    ];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            EdgeMotion::Together => "together",
            EdgeMotion::Alternate => "alternate",
            EdgeMotion::InTurn => "in-turn",
        }
    }
    /// The motion a key names, if any.
    pub fn parse_key(s: &str) -> Option<EdgeMotion> {
        EdgeMotion::ALL.into_iter().find(|m| m.key() == s.trim())
    }
    /// The motion a key names: together for an empty or unknown key.
    pub fn from_key(s: &str) -> EdgeMotion {
        EdgeMotion::parse_key(s).unwrap_or_default()
    }
}

/// The vibrating ring's lobes ([`TrapWaves::lobes`]).
pub const RING_LOBES_MIN: u32 = 2;
pub const RING_LOBES_MAX: u32 = 24;
/// The ring's (and the polygon's) amplitude ([`TrapWaves::amplitude`]).
pub const WAVE_AMPLITUDE_MAX: f32 = 0.9;
/// The ripples' rings within the trap's size ([`TrapWaves::rings`]).
pub const RIPPLE_RINGS_MIN: u32 = 1;
pub const RIPPLE_RINGS_MAX: u32 = 32;
/// The vibrating polygon's sides and its edges' mode ([`TrapWaves::sides`], [`TrapWaves::edge_mode`]).
pub const POLYGON_SIDES_MIN: u32 = 3;
pub const POLYGON_SIDES_MAX: u32 = 12;
pub const EDGE_MODE_MIN: u32 = 1;
pub const EDGE_MODE_MAX: u32 = 8;

/// The vibrating polygon's largest amplitude with `sides` sides, a part of an edge: three quarters of
/// where its edges, bowed in at their middles, would meet at the center, 1 / (2 tan(180°/n)) (and
/// never past [`WAVE_AMPLITUDE_MAX`]). ⭐Three quarters, not the prototype's 0.9: at 0.9 the triangle's
/// star at phase 180 collapsed onto its center and broke a minibrot's picture up
/// (`circular-waves/defaults_poly.py`, 2026-12-10); three quarters leaves it at 0.22, the prototype's
/// own choice for it (0.2), and every polygon from the square up at the shared default, 0.3.
pub fn polygon_amplitude_max(sides: u32) -> f32 {
    let n = f64::from(sides.clamp(POLYGON_SIDES_MIN, POLYGON_SIDES_MAX));
    ((0.75 / (2.0 * (std::f64::consts::PI / n).tan())) as f32).min(WAVE_AMPLITUDE_MAX)
}

/// The standing-wave shapes' settings (coloring plan §12), defaults from the NumPy prototype
/// (`circular-waves/defaults_ring.py`, looked at the overview, the seahorse valley, a minibrot and a
/// Julia set, 2026-12-10: six lobes and 0.3 read clearly everywhere, 0.15 is faint and 0.5 crowds;
/// four rings stay clean where eight and sixteen turn busy).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapWaves {
    /// The ring's wave: standing or running.
    pub wave: RingWave,
    /// The ring's lobes, its mode n ([`RING_LOBES_MIN`] to [`RING_LOBES_MAX`]).
    pub lobes: u32,
    /// The ring's amplitude, a part of its radius (0 to [`WAVE_AMPLITUDE_MAX`]); the polygon's, a part
    /// of an edge, clamped to its own bound.
    pub amplitude: f32,
    /// The ripples' rings within the trap's size ([`RIPPLE_RINGS_MIN`] to [`RIPPLE_RINGS_MAX`]).
    pub rings: u32,
    /// The drum's outline.
    pub drum: DrumShape,
    /// The drum's mode: (m, n) for the round drum, (n, m) for the square plate.
    pub mode: [u32; 2],
    /// A second mode, which the phase blends with the first; `None`, off.
    pub mode2: Option<[u32; 2]>,
    /// The vibrating polygon's sides.
    pub sides: u32,
    /// Each of its edges' mode k: the half waves along it.
    pub edge_mode: u32,
    /// How its edges swing.
    pub edges: EdgeMotion,
}

impl TrapWaves {
    /// Each setting at its default. The round drum's (3, 2) from `circular-waves/defaults_drum.py`
    /// (2026-12-10): three diameters and one circle inside the rim read clearly at all four views, (2, n)
    /// is plainer and (6, 3) on crowds; the square plate's is provisional until its step. The polygon's from `circular-waves/defaults_poly.py` (2026-12-10): five sides, each edge in
    /// its first mode, all together, read clearly as a rounded pentagon at phase 0 and a curved star at
    /// 180 at all four views, as the hexagon does; the triangle and the square are stronger.
    pub const DEFAULT: TrapWaves = TrapWaves {
        wave: RingWave::Standing,
        lobes: 6,
        amplitude: 0.3,
        rings: 4,
        drum: DrumShape::Round,
        mode: [3, 2],
        mode2: None,
        sides: 5,
        edge_mode: 1,
        edges: EdgeMotion::Together,
    };

    /// These settings as `shape` uses them: every one it ignores at its default, so a value carried
    /// from another shape never changes a picture or a key, and every one it reads in its range (an
    /// unreadable amplitude at its default, and no negative zero).
    pub fn for_shape(self, shape: TrapType) -> TrapWaves {
        let d = TrapWaves::DEFAULT;
        match shape {
            TrapType::RingWave => TrapWaves {
                wave: self.wave,
                lobes: self.lobes.clamp(RING_LOBES_MIN, RING_LOBES_MAX),
                amplitude: if self.amplitude.is_finite() {
                    self.amplitude.clamp(0.0, WAVE_AMPLITUDE_MAX) + 0.0
                } else {
                    d.amplitude
                },
                ..d
            },
            TrapType::Ripples => TrapWaves {
                rings: self.rings.clamp(RIPPLE_RINGS_MIN, RIPPLE_RINGS_MAX),
                ..d
            },
            // Its amplitude the ring's, held under its own bound; alternately only with even sides
            // (half the edges out as half go in), together otherwise.
            TrapType::PolygonWave => {
                let sides = self.sides.clamp(POLYGON_SIDES_MIN, POLYGON_SIDES_MAX);
                TrapWaves {
                    amplitude: if self.amplitude.is_finite() {
                        self.amplitude.clamp(0.0, polygon_amplitude_max(sides)) + 0.0
                    } else {
                        d.amplitude.min(polygon_amplitude_max(sides))
                    },
                    sides,
                    edge_mode: self.edge_mode.clamp(EDGE_MODE_MIN, EDGE_MODE_MAX),
                    edges: if self.edges == EdgeMotion::Alternate && sides % 2 == 1 {
                        EdgeMotion::Together
                    } else {
                        self.edges
                    },
                    ..d
                }
            }
            // The round drum's modes in its range, the square plate's in the plate's (m and n kept
            // apart); a second mode kept apart from the first ([`second_mode`]).
            TrapType::Drum => {
                let mode = match self.drum {
                    DrumShape::Round => [
                        self.mode[0].clamp(DRUM_M_MIN, DRUM_M_MAX),
                        self.mode[1].clamp(DRUM_N_MIN, DRUM_N_MAX),
                    ],
                    DrumShape::Square => plate_mode(self.mode),
                };
                TrapWaves {
                    drum: self.drum,
                    mode,
                    mode2: self.mode2.map(|m2| second_mode(self.drum, mode, m2)),
                    ..d
                }
            }
            _ => d,
        }
    }

    /// The count `shape` reads: the ring's lobes, the ripples' rings, the polygon's sides, the drum's
    /// diameters (its m); 0 for a shape that reads none.
    pub fn count_for(self, shape: TrapType) -> u32 {
        match shape {
            TrapType::RingWave => self.lobes,
            TrapType::Ripples => self.rings,
            TrapType::PolygonWave => self.sides,
            TrapType::Drum => self.mode[0],
            _ => 0,
        }
    }

    /// The edges' motion as the shader's two bits: together 0, alternately 1, in turn 2.
    fn edges_bits(self) -> u32 {
        match self.edges {
            EdgeMotion::Together => 0,
            EdgeMotion::Alternate => 1,
            EdgeMotion::InTurn => 2,
        }
    }

    /// The shader's words for these settings as `shape` reads them (`trap_wave` in mandelbrot.wgsl):
    /// `[amplitude's f32 bits, the counts, 0, 0]`, the counts packed as the shape's count
    /// ([`Self::count_for`], bits 0 to 7), the edge mode (8 to 11), the edges' motion (12 and 13) and a
    /// running wave (14). Each shape packs only what it reads, the rest 0: the ring its amplitude, its
    /// lobes and whether it runs; the ripples their rings (their last ring's index, the third word, is
    /// the placement's: [`TrapPlace::wave_words`]); the polygon its amplitude, sides, edge mode and
    /// motion; the round drum in one mode `[its first circle's radius, m | n << 8, its second's, its
    /// third's]` (f32 bits, [`drum_radii`]: the shader reads its circles and needs no table); the
    /// square plate `[0, m | n << 8 | 1 << 15, its second mode m | n << 8 | 1 << 16 or 0, 0]`. All zeros
    /// for a shape that reads none ([`TrapType::reads_waves`]), the words every frame had before.
    pub fn words(self, shape: TrapType) -> [u32; 4] {
        match shape {
            TrapType::RingWave => [
                self.amplitude.to_bits(),
                (self.count_for(shape) & 0xff) | u32::from(self.wave == RingWave::Running) << 14,
                0,
                0,
            ],
            TrapType::Ripples => [0, self.count_for(shape) & 0xff, 0, 0],
            TrapType::PolygonWave => [
                self.amplitude.to_bits(),
                (self.count_for(shape) & 0xff)
                    | (self.edge_mode & 0xf) << 8
                    | self.edges_bits() << 12,
                0,
                0,
            ],
            TrapType::Drum if self.drum == DrumShape::Square => [
                0,
                (self.mode[0] & 0xff) | (self.mode[1] & 0xf) << 8 | 1 << 15,
                self.mode2
                    .map_or(0, |[m, n]| (m & 0xff) | (n & 0xf) << 8 | 1 << 16),
                0,
            ],
            // The round drum with two modes: its second mode in the first word, bit 17 on, and the
            // third word its radial table's place in the reference buffer, which the frame fills in
            // (`fractadyne_gpu::trap_wave_rows`; 0 here, so a key does not change with the buffer's
            // layout).
            TrapType::Drum if self.mode2.is_some() => {
                let [m2, n2] = self.mode2.unwrap_or_default();
                [
                    (m2 & 0xff) | (n2 & 0xf) << 8,
                    (self.mode[0] & 0xff) | (self.mode[1] & 0xf) << 8 | 1 << 17,
                    0,
                    0,
                ]
            }
            TrapType::Drum => {
                let r = drum_radii(self.mode[0], self.mode[1]).map(|r| (r as f32).to_bits());
                [
                    r[0],
                    (self.count_for(shape) & 0xff) | (self.mode[1] & 0xf) << 8,
                    r[1],
                    r[2],
                ]
            }
            _ => [0; 4],
        }
    }
}

impl Default for TrapWaves {
    fn default() -> Self {
        TrapWaves::DEFAULT
    }
}

impl Default for TrapPlace {
    fn default() -> Self {
        TrapPlace::DEFAULT
    }
}

impl TrapPlace {
    /// Each shape as it always was: at the origin, unturned, of size 1.
    pub const DEFAULT: TrapPlace = TrapPlace {
        center: [0.0, 0.0],
        rotation: 0.0,
        size: 1.0,
        phase: 0.0,
        harmonics: HARMONICS_DEFAULT,
        sine_harmonics: 1,
        pivot: [0.0, 0.0],
        waves: TrapWaves::DEFAULT,
    };
    /// The sizes a placement computes with; [`for_shape`](Self::for_shape) clamps into them.
    pub const SIZE_MIN: f32 = 1.0e-4;
    pub const SIZE_MAX: f32 = 1.0e4;

    /// This placement as `shape` uses it: the turn and the size at their defaults where the shape
    /// ignores them, every number finite (an unreadable one at its default), the size clamped and
    /// no negative zero. What reaches the iteration, its keys and the BLA aggregates, so a setting the
    /// shape ignores never iterates a frame again or moves a bit.
    pub fn for_shape(self, shape: TrapType) -> TrapPlace {
        let spec = shape.spec();
        // `+ 0.0` turns −0.0 into 0.0, so a key from the bits sees one zero.
        let fin = |v: f32, d: f32| if v.is_finite() { v + 0.0 } else { d };
        // A pivot off the shape's center (`pivot`): the rotation and the phase turn every shape around it.
        let pivot = [fin(self.pivot[0], 0.0), fin(self.pivot[1], 0.0)];
        let pivoted = self.has_pivot();
        // A shape a phase turns (`TrapSpec::period`; about a pivot every shape but the waves, a whole
        // turn every 360°): its turn folded into the rotation, the phase then 0, so the shader, the keys
        // and the BLA aggregates see one turn, as from the Rotation slider. A phase of 0 leaves the
        // rotation exactly as it was. A running ring's phase is a turn too (`TrapType::phase_rule`).
        let (phased, spec_period) = shape.phase_rule(self.waves);
        let period = if phased {
            0.0
        } else if pivoted {
            360.0
        } else {
            spec_period
        };
        let turn = if period > 0.0 { wrap_degrees(fin(self.phase, 0.0)) * period / 360.0 } else { 0.0 };
        let base = if spec.turns || pivoted { fin(self.rotation, 0.0) } else { 0.0 };
        let theta = if turn == 0.0 { base } else { wrap_degrees(base + turn) + 0.0 };
        // ...and about the pivot the center goes round it by that turn: p + R(theta)(c - p), c - p
        // being minus the offset, the same counterclockwise turn the shader gives the shape.
        let mut center = [fin(self.center[0], 0.0), fin(self.center[1], 0.0)];
        if pivoted && theta != 0.0 {
            let (s, c) = f64::from(theta).to_radians().sin_cos();
            let (ox, oy) = (f64::from(pivot[0]), f64::from(pivot[1]));
            center = [
                (f64::from(center[0]) + ox - (c * ox - s * oy)) as f32 + 0.0,
                (f64::from(center[1]) + oy - (s * ox + c * oy)) as f32 + 0.0,
            ];
        }
        TrapPlace {
            center,
            rotation: if spec.turns { theta } else { 0.0 },
            size: if spec.sized { fin(self.size, 1.0).clamp(Self::SIZE_MIN, Self::SIZE_MAX) } else { 1.0 },
            phase: if phased { wrap_degrees(fin(self.phase, 0.0)) + 0.0 } else { 0.0 },
            harmonics: if spec.harmonic { self.harmonics.clamp(HARMONICS_MIN, HARMONICS_MAX) } else { HARMONICS_DEFAULT },
            sine_harmonics: if spec.overlaid { self.sine_harmonics.clamp(HARMONICS_MIN, HARMONICS_MAX) } else { 1 },
            pivot: [0.0, 0.0],
            waves: self.waves.for_shape(shape),
        }
    }
    /// Whether the shape turns around a point off its center ([`Self::pivot`]).
    pub fn has_pivot(self) -> bool {
        let p = |v: f32| v.is_finite() && v != 0.0;
        p(self.pivot[0]) || p(self.pivot[1])
    }
    /// Whether a turn changes `shape` placed here: the shapes that turn ([`TrapSpec::turns`]), and about
    /// a pivot every shape. The panel offers the Rotation slider exactly where this holds.
    pub fn turns(self, shape: TrapType) -> bool {
        shape.spec().turns || self.has_pivot()
    }
    /// Whether a phase changes `shape` placed here (as its waves have it, [`TrapType::phase_rule`]: a
    /// round drum with no diameters, all circles, takes none; and about a pivot every shape). The
    /// panel offers the Phase slider and its animation exactly where this holds.
    pub fn takes_phase(self, shape: TrapType) -> bool {
        let (phased, period) = shape.phase_rule(self.waves);
        phased || period > 0.0 || self.has_pivot()
    }
    /// The count `shape` draws with: the sine wave's overlaid harmonics, the vibrating ring's lobes,
    /// else the square wave's harmonics (what the shader's `trap_harm` words carry).
    pub fn count(self, shape: TrapType) -> u32 {
        if shape.spec().overlaid {
            self.sine_harmonics
        } else if shape.reads_waves() {
            self.waves.count_for(shape)
        } else {
            self.harmonics
        }
    }
    /// Each shape as it always was.
    pub fn is_default(self) -> bool {
        self == Self::DEFAULT
    }
    /// The numbers' bits, for keys: `[center re, center im, rotation, size, phase, harmonics, sine
    /// harmonics]`, then the standing-wave settings' four words as `shape` reads them
    /// ([`Self::wave_words`]: zeros for a shape that reads none). The keys are the app's own, held in
    /// memory only, so widening them changes no saved file.
    pub fn bits(self, shape: TrapType) -> [u32; 11] {
        let w = self.wave_words(shape);
        [
            self.center[0].to_bits(),
            self.center[1].to_bits(),
            self.rotation.to_bits(),
            self.size.to_bits(),
            self.phase.to_bits(),
            self.harmonics,
            self.sine_harmonics,
            w[0],
            w[1],
            w[2],
            w[3],
        ]
    }
    /// The shader's standing-wave words for `shape` placed here ([`TrapWaves::words`]), with what
    /// the placement decides: the ripples' last ring ([`ripples_last`], the third word), out to the
    /// escape circle from where the trap sits.
    pub fn wave_words(self, shape: TrapType) -> [u32; 4] {
        let mut w = self.waves.words(shape);
        if shape == TrapType::Ripples {
            w[2] = ripples_last(self.waves.rings, self.phase_radians(), self.ripples_reach());
        }
        w
    }
    /// How far the escape circle ([`ESCAPE_REACH`] about the origin) reaches from the trap's center,
    /// in the trap's own units: (2 + |center|) / size.
    pub fn ripples_reach(self) -> f64 {
        (ESCAPE_REACH + f64::from(self.center[0]).hypot(f64::from(self.center[1])))
            / f64::from(self.size)
    }
    /// The phase in radians.
    pub fn phase_radians(self) -> f64 {
        f64::from(self.phase).to_radians()
    }
    /// The turn's cosine and sine.
    pub fn turn(self) -> (f64, f64) {
        let r = f64::from(self.rotation).to_radians();
        (r.cos(), r.sin())
    }
    /// How far `z` is from `shape` placed here: what the shader's `trap_dist` computes in f32, and
    /// exactly [`TrapType::unit_dist`] at the default.
    pub fn dist(self, shape: TrapType, zx: f64, zy: f64) -> f64 {
        self.dist_with(shape, None, zx, zy)
    }
    /// [`dist`](Self::dist) with the view's outline, which [`TrapType::Outline`] measures from.
    pub fn dist_with(self, shape: TrapType, outline: Option<&crate::outline::Outline>, zx: f64, zy: f64) -> f64 {
        if self.is_default() {
            return shape.unit_dist_with(outline, zx, zy);
        }
        let (c, s) = self.turn();
        let (dx, dy) = (zx - f64::from(self.center[0]), zy - f64::from(self.center[1]));
        let k = f64::from(self.size);
        let (ux, uy) = ((c * dx + s * dy) / k, (c * dy - s * dx) / k);
        k * match (shape, outline) {
            (TrapType::Outline, Some(o)) => o.dist(ux, uy),
            _ => shape.unit_dist_waves(
                ux,
                uy,
                self.phase_radians(),
                self.count(shape),
                self.waves,
                self.wave_words(shape)[2],
            ),
        }
    }

    /// This trap moved onto a point of `cycle` (coloring plan F4, part 2; `crate::cycle`), its
    /// outline through it: an open shape is moved so that its [`anchor`](TrapType::anchor) is there
    /// (a point, a cross, a line, the waves and the S curve centered on it, the sinc's peak on it),
    /// keeping its turn and size; a closed one (a
    /// circle, a polygon, the star) keeps its center and turn and is scaled to pass through it. A trap
    /// already through one of the points moves on to the next in orbit order, so placing it again
    /// walks the whole cycle; one through none takes the nearest (to its center, or a closed one's to
    /// its outline). Returns the placement and
    /// the index taken. `cycle` must not be empty; the size is clamped as [`for_shape`](Self::for_shape)
    /// clamps it.
    pub fn on_cycle(self, shape: TrapType, cycle: &[[f64; 2]]) -> (TrapPlace, usize) {
        assert!(!cycle.is_empty(), "a cycle has a point");
        let place = self.for_shape(shape);
        let center = [f64::from(place.center[0]), f64::from(place.center[1])];
        let from = |z: [f64; 2]| (z[0] - center[0]).hypot(z[1] - center[1]);
        // An open shape's anchor in the orbit's plane, and the offset from it to the center.
        let (ax, ay) = shape.anchor();
        let (tc, ts) = place.turn();
        let ks = f64::from(place.size);
        let to_center = [-ks * (tc * ax - ts * ay), -ks * (ts * ax + tc * ay)];
        let from_anchor = |z: [f64; 2]| (z[0] + to_center[0] - center[0]).hypot(z[1] + to_center[1] - center[1]);
        // How far a cycle point is from the trap's outline, and the tolerance of f32 there.
        let closed = shape.spec().closed;
        let off = |z: [f64; 2]| if closed { place.dist(shape, z[0], z[1]) } else { from_anchor(z) };
        let tol = |z: [f64; 2]| 1.0e-6 * z[0].hypot(z[1]).max(1.0);
        let k = match (0..cycle.len()).find(|&k| off(cycle[k]) <= tol(cycle[k])) {
            Some(on) => (on + 1) % cycle.len(),
            None => (0..cycle.len()).min_by(|&i, &j| off(cycle[i]).total_cmp(&off(cycle[j]))).unwrap_or(0),
        };
        let z = cycle[k];
        let placed = if closed {
            // The outline's radius toward the point, in the shape's own frame.
            let angle = (z[1] - center[1]).atan2(z[0] - center[0]) - f64::from(place.rotation).to_radians();
            let unit = shape.unit_radius_waves(angle, place.phase_radians(), place.waves).unwrap_or(1.0).max(1.0e-9);
            TrapPlace { size: (from(z) / unit) as f32, ..place }
        } else {
            TrapPlace { center: [(z[0] + to_center[0]) as f32, (z[1] + to_center[1]) as f32], ..place }
        };
        (placed.for_shape(shape), k)
    }
}

/// What keys hash of a trap ([`Trap::key_bits`]): the shape's GPU number, the placement's bits
/// ([`TrapPlace::bits`]), the inside's own trap the same way, the outline's key and the tail.
pub type TrapKeyBits = (u32, [u32; 11], Option<(u32, [u32; 11])>, u64, u32);

/// The orbit trap as the iteration measures it: its shape and its placement as the shape uses it
/// ([`TrapPlace::for_shape`], applied by [`Trap::new`]). What the iteration's keys, the BLA
/// aggregates and their staleness checks compare, so two settings that measure alike are one trap.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Trap {
    pub shape: TrapType,
    pub place: TrapPlace,
    /// The inside's own trap, shape and placement as the shape uses it, when it has one: the trap
    /// method's inside colored by a trap of its own. The iteration then measures both; an interior
    /// pixel's lane holds this one, an escaped pixel's the trap above. `None`: the inside measures
    /// the trap above, as before.
    pub inside: Option<(TrapType, TrapPlace)>,
    /// The view's outline's key ([`crate::outline::Outline::key`]) when this trap or the inside's is
    /// [`TrapType::Outline`], else 0: so a new drawing changes the trap as a new shape does, for
    /// every key and cache that compares traps. The drawing itself travels beside the trap.
    pub outline: u64,
    /// The tail (F4 part 5, [`TRAP_TAIL_DEFAULT`]): every hit's distance doubles each `tail`
    /// iterations it lies before the orbit's end, the trap's and the inside's alike; 0, off, the
    /// nearest approach of the whole orbit, as before.
    pub tail: u32,
}

impl Trap {
    /// `shape` placed at `place`, as the shape uses it.
    pub fn new(shape: TrapType, place: TrapPlace) -> Trap {
        Trap { shape, place: place.for_shape(shape), inside: None, outline: 0, tail: 0 }
    }
    /// `shape` at the default placement: the trap as it was before F4.
    pub fn of(shape: TrapType) -> Trap {
        Trap { shape, place: TrapPlace::DEFAULT, inside: None, outline: 0, tail: 0 }
    }
    /// This trap with the inside's own, `shape` at `place` as the shape uses it; none when that is
    /// this trap itself, which the inside then measures anyway (no second statistic, every bit as
    /// without one).
    pub fn with_inside(self, shape: TrapType, place: TrapPlace) -> Trap {
        let place = place.for_shape(shape);
        let inside = (shape != self.shape || place != self.place).then_some((shape, place));
        Trap { inside, ..self }
    }
    /// Whether this trap or the inside's measures from the view's outline.
    pub fn uses_outline(self) -> bool {
        self.shape == TrapType::Outline || self.inside.is_some_and(|(s, _)| s == TrapType::Outline)
    }
    /// This trap with the view's outline's key (0: none), kept only where a trap measures from it.
    pub fn with_outline(self, key: u64) -> Trap {
        Trap { outline: if self.uses_outline() { key } else { 0 }, ..self }
    }
    /// This trap with a tail of `tail` iterations (0: off), clamped to its range.
    pub fn with_tail(self, tail: u32) -> Trap {
        Trap { tail: if tail == 0 { 0 } else { tail.clamp(TRAP_TAIL_MIN, TRAP_TAIL_MAX) }, ..self }
    }
    /// What keys hash: the shape's GPU number for this build and the placement's bits, the inside's
    /// own the same way, the outline's key and the tail.
    pub fn key_bits(self) -> TrapKeyBits {
        (
            self.shape.gpu_id(),
            self.place.bits(self.shape),
            self.inside.map(|(s, p)| (s.gpu_id(), p.bits(s))),
            self.outline,
            self.tail,
        )
    }
}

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

/// How a palette map shapes a value before the palette (coloring plan C2): the value's height above
/// the map's floor `lo`, d = max(v − lo, 0), becomes T(d), which the map's rate and Offset then place
/// on the palette. Every T is 0 at 0, so the floor keeps its color whatever the curve. A normalized
/// map (Normalize deep colors, Always fit range) takes its rate from T over the window's span, so
/// the window holds the same number of palette sweeps under every curve and only where the bands
/// fall changes: the roots and the logs widen the bands far from the set and narrow them near it,
/// where the counts crowd; Square does the opposite. Linear keeps v itself (`v·rate + offset`), as
/// the map always has.
///
/// ⚠The GPU numbers are fixed, not the table's order: 0 and 1 (linear, log) are what every frame
/// and video map was drawn with before the others existed (`ColorU.norm_mode`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Transfer {
    #[default]
    Linear,
    Sqrt,
    Cbrt,
    Root4,
    Log,
    LogLog,
    Square,
}

impl Transfer {
    /// Every curve, in the order a list shows them.
    pub const ALL: [Transfer; 7] =
        [Transfer::Linear, Transfer::Sqrt, Transfer::Cbrt, Transfer::Root4, Transfer::Log, Transfer::LogLog, Transfer::Square];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            Transfer::Linear => "linear",
            Transfer::Sqrt => "sqrt",
            Transfer::Cbrt => "cbrt",
            Transfer::Root4 => "root4",
            Transfer::Log => "log",
            Transfer::LogLog => "loglog",
            Transfer::Square => "square",
        }
    }
    /// The curve a key names, if any.
    pub fn parse_key(s: &str) -> Option<Transfer> {
        Transfer::ALL.into_iter().find(|t| t.key() == s)
    }
    /// Its GPU number (`norm_mode`): fixed, see the type.
    pub const fn gpu_id(self) -> u32 {
        match self {
            Transfer::Linear => 0,
            Transfer::Log => 1,
            Transfer::Sqrt => 2,
            Transfer::Cbrt => 3,
            Transfer::Root4 => 4,
            Transfer::LogLog => 5,
            Transfer::Square => 6,
        }
    }
    /// The curve a GPU number stands for.
    pub fn from_gpu_id(id: u32) -> Option<Transfer> {
        Transfer::ALL.into_iter().find(|t| t.gpu_id() == id)
    }
    /// T(d) for a height d ≥ 0 above the floor, as the color pass's `transfer_of` computes it
    /// (Linear: d itself; a map that is linear does not subtract its floor, see the type).
    pub fn apply(self, d: f64) -> f64 {
        let d = d.max(0.0);
        match self {
            Transfer::Linear => d,
            Transfer::Sqrt => d.sqrt(),
            Transfer::Cbrt => d.cbrt(),
            Transfer::Root4 => d.sqrt().sqrt(),
            Transfer::Log => (d + 1.0).ln(),
            Transfer::LogLog => ((d + 1.0).ln() + 1.0).ln(),
            Transfer::Square => d * d,
        }
    }
    /// dT/dd at d ≥ 0, as the color pass's `transfer_slope` (the palette anti-aliasing's footprint
    /// is the map's rate times it). The roots' slopes are taken at d ≥ 1e-6: unbounded at 0.
    pub fn slope(self, d: f64) -> f64 {
        let d = d.max(0.0);
        let r = d.max(1.0e-6);
        match self {
            Transfer::Linear => 1.0,
            Transfer::Sqrt => 0.5 / r.sqrt(),
            Transfer::Cbrt => r.powf(-2.0 / 3.0) / 3.0,
            Transfer::Root4 => 0.25 * r.powf(-0.75),
            Transfer::Log => 1.0 / (d + 1.0),
            Transfer::LogLog => 1.0 / ((d + 1.0) * ((d + 1.0).ln() + 1.0)),
            Transfer::Square => 2.0 * d,
        }
    }
    /// The height d ≥ 0 whose T(d) is `y` ≥ 0: [`Self::apply`]'s inverse, for a fitted window's
    /// coordinate back to its escape value (the equalizing table, C6).
    pub fn inverse(self, y: f64) -> f64 {
        let y = y.max(0.0);
        match self {
            Transfer::Linear => y,
            Transfer::Sqrt => y * y,
            Transfer::Cbrt => y * y * y,
            Transfer::Root4 => (y * y) * (y * y),
            Transfer::Log => y.exp_m1(),
            Transfer::LogLog => y.exp_m1().exp_m1(),
            Transfer::Square => y.sqrt(),
        }
    }
}

/// Intervals of the equalizing remap's table (coloring plan C6): `R(u)` is held at
/// u = j / `EQ_KNOTS`, j = 0..=`EQ_KNOTS`. 256 put the remap within 0.07 of a palette sweep of the
/// exact rank-order map on six views from 1x to 9.3e78x (the prototype, 2026-11-23); 128 left 0.25
/// at a shallow view whose fitted window is linear and most of whose pixels sit near its floor.
pub const EQ_KNOTS: usize = 256;

/// Intervals of the quantile function a view's escape values are held as ([`Quantiles`]).
pub const EQ_QUANTILES: usize = 256;

/// A view's escaped values held as their QUANTILE FUNCTION (coloring plan C6): `q[i]` is the value
/// by which share i / [`EQ_QUANTILES`] of the escaped pixels had escaped, `q[0]` the lowest and the
/// last the highest; never decreasing. Unlike a histogram it needs no base, so two can be blended
/// knot by knot, and a blend moves each share of the picture rather than each value: the live view
/// eases one reading into the next this way.
pub type Quantiles = [f32; EQ_QUANTILES + 1];

/// The [`Quantiles`] of `sorted` (ascending, finite), exactly: knot i at rank i / [`EQ_QUANTILES`]
/// of the way from the first value to the last, interpolated between the two values it falls
/// between. `None` for no values.
pub fn quantiles_of_sorted(sorted: &[f32]) -> Option<Quantiles> {
    let n = sorted.len();
    if n == 0 {
        return None;
    }
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    for (i, k) in q.iter_mut().enumerate() {
        let r = (n - 1) as f64 * i as f64 / EQ_QUANTILES as f64;
        let j = (r.floor() as usize).min(n - 1);
        let f = r - j as f64;
        let hi = sorted[(j + 1).min(n - 1)] as f64;
        *k = (sorted[j] as f64 + (hi - sorted[j] as f64) * f) as f32;
    }
    Some(q)
}

/// The [`Quantiles`] of weighted values (coloring plan C6b): `atoms` are `(value, weight)` pairs
/// (reordered by value here), each standing for `weight` of the picture at its value. Knot i is
/// the value by which share i / [`EQ_QUANTILES`] of the weight lies, each atom's weight centered on
/// its value (the midpoint rule) and linear between atoms; the first knot is `lo` and the last
/// `hi`, the lowest and highest values the atoms summarize. A zoom video reads a frame's
/// distribution this way from its strips' block summaries, a block's values weighted by the area
/// its texels cover in the frame. `None` when the atoms weigh nothing.
pub fn quantiles_of_weighted(atoms: &mut [(f32, f64)], lo: f32, hi: f32) -> Option<Quantiles> {
    atoms.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = atoms.iter().map(|a| a.1).sum();
    if !(total > 0.0) || !(hi >= lo) {
        return None;
    }
    // Each atom's weight centered on it: the share below its middle.
    let mut mid = Vec::with_capacity(atoms.len());
    let mut acc = 0.0;
    for a in atoms.iter() {
        mid.push((acc + a.1 / 2.0) / total);
        acc += a.1;
    }
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    q[0] = lo;
    q[EQ_QUANTILES] = hi;
    let (first, last) = (0, atoms.len() - 1);
    let mut j = 0usize;
    for (i, k) in q.iter_mut().enumerate().take(EQ_QUANTILES).skip(1) {
        let s = i as f64 / EQ_QUANTILES as f64;
        while j < mid.len() && mid[j] < s {
            j += 1;
        }
        let between = |a: f64, b: f64, sa: f64, sb: f64| a + (b - a) * ((s - sa) / (sb - sa).max(1.0e-300)).clamp(0.0, 1.0);
        *k = if j == first {
            between(lo as f64, atoms[first].0 as f64, 0.0, mid[first])
        } else if j > last {
            between(atoms[last].0 as f64, hi as f64, mid[last], 1.0)
        } else {
            between(atoms[j - 1].0 as f64, atoms[j].0 as f64, mid[j - 1], mid[j])
        } as f32;
    }
    // Never decreasing and inside [lo, hi], whatever rounding did.
    let mut floor = lo;
    for k in q.iter_mut() {
        *k = k.clamp(floor, hi);
        floor = *k;
    }
    Some(q)
}

/// Two held distributions combined knot by knot (coloring plan C6b): knot i of the result is
/// `f(a[i], b[i])`, kept never decreasing. With `f` a blend, each share of the picture moves from
/// its value in one to its value in the other, as the live view eases one reading into the next: a
/// tour blends its keyframes' distributions so, and a zoom video its octaves'.
pub fn quantiles_zip(a: &Quantiles, b: &Quantiles, f: impl Fn(f32, f32) -> f32) -> Quantiles {
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    let mut floor = f32::NEG_INFINITY;
    for (i, k) in q.iter_mut().enumerate() {
        *k = f(a[i], b[i]).max(floor);
        floor = *k;
    }
    q
}

/// The share of the escaped pixels at or below `v` under the held distribution `q`: the quantile
/// function inverted, linear between its knots; 0 below the lowest value, 1 from the highest. A run
/// of equal knots (many pixels at one value) counts whole once `v` reaches it.
pub fn cdf_at(q: &Quantiles, v: f64) -> f64 {
    let hi = q.partition_point(|&x| (x as f64) <= v);
    if hi == 0 {
        return 0.0;
    }
    if hi > EQ_QUANTILES {
        return 1.0;
    }
    let (a, b) = (q[hi - 1] as f64, q[hi] as f64);
    ((hi - 1) as f64 + (v - a) / (b - a)) / EQ_QUANTILES as f64
}

/// The equalizing remap of a fitted palette window (coloring plan C6), as its [`EQ_KNOTS`] + 1
/// knots: the fitted map puts value v at u in [0, 1] across the window `[lo, top]` (u = (v − lo) /
/// (top − lo) for `Transfer::Linear`, T(v − lo) / T(top − lo) for a curve); the knot at u is the
/// share of the picture at or below that v, as a share of what lies at or below `top`. So R(0) is 0
/// when the window starts at the lowest value, R(1) = 1, and R climbs fastest where the pixels
/// crowd: a palette laid on R gives each color about the same area of the picture.
/// An empty share at `top` (nothing measured below it) gives the identity, R(u) = u.
pub fn eq_knots(q: &Quantiles, lo: f64, top: f64, t: Transfer) -> [f32; EQ_KNOTS + 1] {
    let mut k = [0.0f32; EQ_KNOTS + 1];
    let span = top - lo;
    let c_top = cdf_at(q, top);
    if !(span > 0.0) || !(c_top > 0.0) {
        for (j, x) in k.iter_mut().enumerate() {
            *x = j as f32 / EQ_KNOTS as f32;
        }
        return k;
    }
    let t_span = t.apply(span);
    let mut last = 0.0f32;
    for (j, x) in k.iter_mut().enumerate() {
        let u = j as f64 / EQ_KNOTS as f64;
        let v = match t {
            Transfer::Linear => lo + u * span,
            t => lo + t.inverse(u * t_span),
        };
        // Never decreasing and inside [0, 1], whatever rounding did.
        last = ((cdf_at(q, v) / c_top) as f32).clamp(last, 1.0);
        *x = last;
    }
    k[EQ_KNOTS] = 1.0;
    k
}

/// R(u) from its knots ([`eq_knots`]): linear between them; outside [0, 1] it goes on at slope 1
/// from its ends, so values past the window keep cycling at the fitted rate, as they always have.
pub fn eq_remap(k: &[f32; EQ_KNOTS + 1], u: f64) -> f64 {
    if u <= 0.0 {
        return k[0] as f64 + u;
    }
    if u >= 1.0 {
        return k[EQ_KNOTS] as f64 + (u - 1.0);
    }
    let x = u * EQ_KNOTS as f64;
    let i = (x.floor() as usize).min(EQ_KNOTS - 1);
    let f = x - i as f64;
    k[i] as f64 + (k[i + 1] as f64 - k[i] as f64) * f
}

/// dR/du ([`eq_remap`]'s slope): the interval's, 1 outside [0, 1].
pub fn eq_slope(k: &[f32; EQ_KNOTS + 1], u: f64) -> f64 {
    if !(0.0..1.0).contains(&u) {
        return 1.0;
    }
    let i = ((u * EQ_KNOTS as f64).floor() as usize).min(EQ_KNOTS - 1);
    (k[i + 1] as f64 - k[i] as f64) * EQ_KNOTS as f64
}

/// The equalized coordinate (coloring plan C6, the color pass's `equalized`): `x` is the fitted
/// map's coordinate before its offset, `sweeps · u`; the result mixes it with the remap,
/// (1 − `share`) · x + `share` · sweeps · R(u). `share` 0 is the fitted map itself, 1 histogram
/// coloring.
pub fn equalized(x: f64, share: f64, sweeps: f64, k: &[f32; EQ_KNOTS + 1]) -> f64 {
    if !(sweeps > 0.0) {
        return x;
    }
    (1.0 - share) * x + share * sweeps * eq_remap(k, x / sweeps)
}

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

mod edge;
pub use edge::*;
/// How edge shading (coloring plan C3) fades out with the distance to the set. A texel `d` output
/// pixels from the set takes the edge color at the weight [`edge_weight`], `strength · (1 − f(x))`
/// with x = min(d / width, 1): all of it at the set, none `width` pixels out. Linear is Chéritat's
/// blend (t = d / (thickness · pixel)); Square root keeps the line thin with a long soft tail;
/// Square widens it; Smooth eases both ends; Hard is Chéritat's thickness test, every texel nearer
/// than `width` fully shaded (a supersampled pixel averages its texels, so even that line is
/// anti-aliased). The GPU numbers are the list's order (`ColorU.edge_curve`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum EdgeCurve {
    #[default]
    Linear,
    Sqrt,
    Square,
    Smooth,
    Hard,
}

impl EdgeCurve {
    /// Every curve, in the order a list shows them.
    pub const ALL: [EdgeCurve; 5] = [EdgeCurve::Linear, EdgeCurve::Sqrt, EdgeCurve::Square, EdgeCurve::Smooth, EdgeCurve::Hard];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            EdgeCurve::Linear => "linear",
            EdgeCurve::Sqrt => "sqrt",
            EdgeCurve::Square => "square",
            EdgeCurve::Smooth => "smooth",
            EdgeCurve::Hard => "hard",
        }
    }
    /// The curve a key names, if any.
    pub fn parse_key(s: &str) -> Option<EdgeCurve> {
        EdgeCurve::ALL.into_iter().find(|c| c.key() == s)
    }
    /// Its GPU number (`ColorU.edge_curve`, the shader's `edge_curve_of`).
    pub const fn gpu_id(self) -> u32 {
        match self {
            EdgeCurve::Linear => 0,
            EdgeCurve::Sqrt => 1,
            EdgeCurve::Square => 2,
            EdgeCurve::Smooth => 3,
            EdgeCurve::Hard => 4,
        }
    }
    pub fn from_gpu_id(id: u32) -> Option<EdgeCurve> {
        EdgeCurve::ALL.into_iter().find(|c| c.gpu_id() == id)
    }
    /// f(x) for x in 0..=1 (clamped into it): 0 at the set, 1 at the shading's width.
    pub fn apply(self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        match self {
            EdgeCurve::Linear => x,
            EdgeCurve::Sqrt => x.sqrt(),
            EdgeCurve::Square => x * x,
            EdgeCurve::Smooth => x * x * (3.0 - 2.0 * x),
            EdgeCurve::Hard => {
                if x >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// The narrowest edge shading, in output pixels (the shader divides by the width).
pub const EDGE_WIDTH_MIN: f32 = 0.05;

/// The share of the edge color in a texel `d_px` output pixels from the set (coloring plan C3), as
/// the color pass's `edge_shaded` mixes it: `strength · (1 − curve(min(d_px / width, 1)))`, 0 to 1.
pub fn edge_weight(d_px: f64, width: f64, strength: f64, curve: EdgeCurve) -> f64 {
    let x = (d_px / width.max(EDGE_WIDTH_MIN as f64)).clamp(0.0, 1.0);
    (strength * (1.0 - curve.apply(x))).clamp(0.0, 1.0)
}

// ---- Equipotential lines (coloring plan C10) ----
// Lines along the levels of the smooth count μ, drawn `width` output pixels wide and kept about
// `spacing` output pixels apart wherever they are: a texel's distance from the set d (output pixels)
// gives μ's gradient, |∇μ| = 1 / (d · ln p) (the stored distance, |z|·ln|z| / |dz/dc|, is G / |∇G| for
// the Green's function G, and μ = −log_p G + const), so a texel is d · ln p pixels from the level one
// count away. Each texel draws the lines at the multiples of 1/L, L the power of two that puts them
// `spacing` to twice that apart there, and fades in the next level's extra lines (2L) as the spacing
// widens toward 2 · spacing: the finer set holds the coarser one, so nothing pops as the view zooms,
// and the lines stay visible at every depth (the coloring research's level-of-detail grid: 1.1 to
// 1.5 px lines at eight depths in its prototype). The color pass's `grid_shaded` is this.

/// The narrowest spacing of the equipotential lines, in output pixels.
pub const GRID_SPACING_MIN: f32 = 1.0;
/// The smallest tap a line's coverage is filtered over, in output pixels (the shader divides by it).
pub const GRID_TAP_MIN: f64 = 1.0e-3;
/// The lines fade in from `GRID_SET_FADE.0` to `GRID_SET_FADE.1` output pixels from the set: nearer,
/// μ's levels crowd into the filaments' dust.
pub const GRID_SET_FADE: (f64, f64) = (0.5, 2.0);
/// The lines fade out as μ's own f32 step, in output pixels, grows from `GRID_PRECISION_FADE.0` to
/// `GRID_PRECISION_FADE.1`: the count is stored as an f32 (`iter + 1 − ν`), whose step is about
/// |μ| · 2^-23, so far from the set at a high count (a million iterations: 1/16 of one) a line's
/// position moves in steps of whole pixels, and it would be drawn as a staircase of blocks.
pub const GRID_PRECISION_FADE: (f64, f64) = (0.25, 1.0);

/// WGSL's `smoothstep`.
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of a tap `tap` output pixels across, centered `dist` output pixels from a line's
/// center, the line `width` pixels wide covers: the exact box-filtered line, so over any one line the
/// coverage adds up to its width whatever the tap (a supersampled pixel's texels, a progressive
/// sample's share), and the line keeps its width at every anti-aliasing level.
pub fn grid_cover(dist: f64, width: f64, tap: f64) -> f64 {
    let r = tap.max(GRID_TAP_MIN);
    let lo = (dist - 0.5 * r).max(-0.5 * width);
    let hi = (dist + 0.5 * r).min(0.5 * width);
    ((hi - lo) / r).clamp(0.0, 1.0)
}

/// The line color's share in a texel (coloring plan C10), as the color pass's `grid_shaded` mixes it:
/// `mu` its smooth count, `d_px` its distance from the set and `tap` its size, in output pixels;
/// `ln_p` the log of the formula's escape degree; the lines `spacing` and `width` output pixels, at
/// `strength`. 0 to 1.
pub fn grid_weight(mu: f64, d_px: f64, ln_p: f64, spacing: f64, width: f64, strength: f64, tap: f64) -> f64 {
    if ln_p <= 0.0 {
        return 0.0;
    }
    // Output pixels per count.
    let s = d_px * ln_p;
    let lev = (s / spacing.max(GRID_SPACING_MIN as f64)).max(1.0e-30).log2();
    let l0 = lev.floor().clamp(-60.0, 60.0);
    let fr = (lev - l0).clamp(0.0, 1.0);
    let lines = l0.exp2();
    let cover = |n: f64| {
        let f = ((n * mu + 0.5).rem_euclid(1.0) - 0.5).abs() / n;
        grid_cover(f * s, width, tap)
    };
    let c = cover(lines).max(smoothstep(0.0, 1.0, fr) * cover(2.0 * lines));
    let near = smoothstep(GRID_SET_FADE.0, GRID_SET_FADE.1, d_px);
    let q = mu.abs() * (-23.0f64).exp2() * s;
    let precise = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, q);
    (strength * c * near * precise).clamp(0.0, 1.0)
}

// ---- The escaping orbit's angle (coloring plan D1) ----
//
// Three colorings by the argument of z_N, the orbit's first iterate past the escape radius, over any
// method: Angle phase turns the palette along each band of the escape count (the palette position
// plus `phase` times the angle in turns), Binary decomposition darkens the half of each cell whose
// z_N is below the real axis, and the Rays are lines of constant external angle among the
// equipotential lines.
//
// How fast the angle turns on screen needs no lane of its own. The distance estimate is
// d = |z| ln|z| / |dz/dc|, and |grad arg z| = |dz/dc| / |z|, so |grad arg z| = ln|z_N| / d exactly.
// ln|z_N| comes from the count's fraction: the count is N + 1 - nu with nu = log_p(log2|z_N|), and
// the escape radius R puts nu within one of its floor log_p(log2 R) (`AngleForm::nu_floor`), so the
// fraction gives nu whatever whole number N, and the frame's count base, add.
//
// The rays. Far out z_N is the Böttcher coordinate's p^N-th power, so the angle in band N is
// a_N = p^N theta mod 1 of the external angle theta, and the rays theta = j/M are the lines
// a_N = i/K, K = M / p^N: p times fewer a turn in each band further in, where the angle turns p
// times faster, so each ray goes on from its own line in the band before. The levels are the powers
// of a base b of which p is a power (2 for degrees 2, 4 and 8, else p itself), so that a level's K
// is another level's in every band. A texel takes the K that puts its lines `spacing` to b times
// that apart and fades the next level in, as the equipotential lines do; K below 1 cannot be drawn
// without theta's higher digits, so those texels take the lines a_N = 0, faded by how many times too
// dense they are.

/// The most palette cycles a turn of the angle takes (Angle phase), either way round.
pub const ANGLE_PHASE_MAX: f32 = 4.0;
/// How much Binary decomposition darkens its half until it is set.
pub const BINARY_STRENGTH_DEFAULT: f32 = 0.5;

/// How much the period's shading darkens its colors inside by default (coloring plan D3): fully,
/// the prototype's look the user chose (2026-12-06).
pub const PERIOD_STRENGTH_DEFAULT: f32 = 1.0;
/// The angle lane's f32 step, in turns: where a step is a pixel or more the rays, which the angle
/// places, fade as the equipotential lines do for the count's ([`GRID_PRECISION_FADE`]).
pub const ANGLE_STEP: f64 = 1.0 / 8388608.0;
/// The most rays a turn (2^24): past it a whole number of lines is no longer an f32. The precision
/// fade has taken them out before that.
pub const RAYS_MAX: f64 = 16777216.0;

/// The angle of z_N in turns, 0 to 1 counterclockwise from the positive real axis, from the angle
/// lane (`atan2 / 2 pi + 0.5`); `None` where the lane is exactly 0, as in every texel of a frame that
/// carries no angle (the one real angle it stands for is the negative real axis approached from
/// below, to the last bit).
pub fn angle_turn(lane: f64) -> Option<f64> {
    (lane != 0.0).then(|| (lane + 0.5).rem_euclid(1.0))
}

/// What the angle colorings need of a formula ([`AngleForm::of`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngleForm {
    /// The log of its escape degree p, 0 where it has no distance estimate (no slope, no rays, and
    /// the binary half not filtered).
    pub ln_p: f64,
    /// The floor of nu = log_p(log2|z_N|) at its escape radius: nu is from here to one above.
    pub nu_floor: f64,
    /// The base of the rays' levels: 2 where p is a power of 2, else p (0 without a degree).
    pub ray_base: f64,
}

impl AngleForm {
    /// No degree: no distance estimate to take the angle's slope from.
    pub const NONE: AngleForm = AngleForm { ln_p: 0.0, nu_floor: 0.0, ray_base: 0.0 };

    /// Degree `power`, iterated to the escape radius `bailout`.
    pub fn new(power: u32, bailout: f64) -> Self {
        let ln_p = (power as f64).ln();
        let ray_base = if power.is_power_of_two() { 2.0 } else { power as f64 };
        AngleForm { ln_p, nu_floor: bailout.log2().ln() / ln_p, ray_base }
    }

    /// `formula`'s.
    pub fn of(formula: u32) -> Self {
        if crate::formula::caps(formula).distance_estimate {
            Self::new(crate::formula::power(formula), crate::formula::bailout(formula))
        } else {
            Self::NONE
        }
    }

    /// nu from the smooth count `mu`, known to any whole number (so stored less the frame's count
    /// base, too).
    pub fn nu(&self, mu: f64) -> f64 {
        self.nu_floor + ((-mu).rem_euclid(1.0) - self.nu_floor).rem_euclid(1.0)
    }

    /// How fast the angle turns at a texel `d_px` output pixels from the set, in turns an output
    /// pixel: ln|z_N| / (2 pi d). 0 without a degree.
    pub fn slope(&self, mu: f64, d_px: f64) -> f64 {
        if self.ln_p <= 0.0 {
            return 0.0;
        }
        std::f64::consts::LN_2 * (self.nu(mu) * self.ln_p).exp() / (std::f64::consts::TAU * d_px)
    }
}

/// How much of a tap that spans `w` turns, centered at `turn`, has z_N below the real axis (the
/// angle between a half and a whole turn): the box-filtered half, so a cell narrower than a pixel
/// comes out half covered rather than as noise.
pub fn binary_below(turn: f64, w: f64) -> f64 {
    if w < 0.25 {
        // How far inside the half the center is, negative outside it. Not the difference of
        // integrals below, which loses the edge of a cell thousands of pixels wide to rounding.
        let inside = 0.25 - ((turn - 0.25).rem_euclid(1.0) - 0.5).abs();
        return (0.5 + inside / w.max(1.0e-12)).clamp(0.0, 1.0);
    }
    let sum = |x: f64| 0.5 * x.floor() + (x.rem_euclid(1.0) - 0.5).max(0.0);
    ((sum(turn + 0.5 * w) - sum(turn - 0.5 * w)) / w).clamp(0.0, 1.0)
}

/// How many rays a turn level `k` draws: `base`^k, 1 for a level below 0, and for a level past
/// [`RAYS_MAX`] the last one under it. Multiplied out, not `exp`: a GPU's is a few rays off at the
/// fine levels, and a level must be a whole power for its rays to go on across the bands.
pub fn ray_lines(base: f64, k: f64) -> f64 {
    let mut n = 1.0;
    let mut i = 0.0;
    while i < k && n * base <= RAYS_MAX {
        n *= base;
        i += 1.0;
    }
    n
}

/// The line color's share in a texel under the rays, as the color pass's `grid_shaded` mixes it:
/// [`grid_weight`]'s terms, with `turn` the texel's angle. 0 to 1.
#[allow(clippy::too_many_arguments)] // a texel's three lanes and the lines' four settings
pub fn ray_weight(turn: f64, mu: f64, d_px: f64, form: &AngleForm, spacing: f64, width: f64, strength: f64, tap: f64) -> f64 {
    let slope = form.slope(mu, d_px);
    if slope <= 0.0 {
        return 0.0;
    }
    // K lines a turn are 1 / (K slope) pixels apart.
    let lev = -(slope * spacing.max(GRID_SPACING_MIN as f64)).ln() / form.ray_base.ln();
    let k0 = lev.floor();
    let fr = lev - k0;
    let cover = |k: f64| {
        let lines = ray_lines(form.ray_base, k);
        let f = ((lines * turn + 0.5).rem_euclid(1.0) - 0.5).abs() / lines;
        grid_cover(f / slope, width, tap) * form.ray_base.powf(k.min(0.0))
    };
    let c = cover(k0).max(smoothstep(0.0, 1.0, fr) * cover(k0 + 1.0));
    let near = smoothstep(GRID_SET_FADE.0, GRID_SET_FADE.1, d_px);
    // The count's step decides the level (through nu), the angle's where the line is.
    let count = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, mu.abs() * (-23.0f64).exp2() * d_px * form.ln_p);
    let angle = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, ANGLE_STEP / slope);
    (strength * c * near * count * angle).clamp(0.0, 1.0)
}

// ---- Relief lighting: the slope from the distance and the highlight (coloring plan C5) ----
//
// The relief light shades the surface whose horizontal direction of steepest ascent is the stored
// slope normal `n` (a unit 2-vector, the direction of z / (dz/dc)). With a slope `k` (rise over
// run) the surface normal is (k·n, 1), and the light, `light_angle` round and `h` up (the Relief
// setting: h = tan of the light's elevation), is (l, h). The diffuse shade is their dot product,
// scaled so a face turned to the light is 1: (k·(n·l) + h) / (k + h). At k = 1 that is the classic
// relief, (n·l + h) / (1 + h), exactly. From the distance, the slope is `steep_px / d` with d the
// distance from the set in output pixels: 45 degrees `steep_px` pixels from the set, steeper nearer
// and flat far away, so the shading gathers at the set's edges, the background stays evenly lit, and
// it looks the same at every depth. The highlight is Blinn-Phong on that surface, viewed from
// straight above: (N·H)^shininess, H halfway between the light and the eye. It sits where the
// surface tilts halfway toward the light, (90 degrees - the light's elevation) / 2, which a surface
// of one slope at 45 degrees never does at the default light; so the highlight goes with the slope
// from the distance.

/// The steepest slope the relief takes from the distance (a texel a millionth of `steep_px` from the
/// set): enough that the shade is the light's horizontal part alone.
pub const RELIEF_SLOPE_MAX: f64 = 1.0e6;

/// The relief's slope (rise over run) at `d_px` output pixels from the set: `steep_px / d_px`, or 1
/// everywhere (the classic relief) when `steep_px` is 0 or less. 0 where the distance is unknown
/// (`d_px` not finite: a flat, evenly lit surface).
pub fn relief_slope(d_px: f64, steep_px: f64) -> f64 {
    if steep_px <= 0.0 {
        return 1.0;
    }
    if !d_px.is_finite() {
        return 0.0;
    }
    (steep_px / d_px.max(1.0e-30)).clamp(0.0, RELIEF_SLOPE_MAX)
}

/// The diffuse shade, 0 to 1, of a slope `k` whose direction is at cosine `dn` to the light's, the
/// light `h` up (`light_height`): (k·dn + h) / (k + h), 1 on a face turned to the light.
pub fn relief_diffuse(dn: f64, k: f64, h: f64) -> f64 {
    ((k * dn + h) / (k + h)).clamp(0.0, 1.0)
}

/// The highlight, 0 to 1: Blinn-Phong (N·H)^shininess on the surface of slope `k` along the unit
/// direction `n`, the light at `light_angle` radians and `h` up, the eye straight above.
pub fn relief_highlight(n: [f64; 2], k: f64, light_angle: f64, h: f64, shininess: f64) -> f64 {
    let norm = |v: [f64; 3]| {
        let m = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / m, v[1] / m, v[2] / m]
    };
    let l = norm([light_angle.cos(), light_angle.sin(), h]);
    let half = norm([l[0], l[1], l[2] + 1.0]);
    let nn = norm([n[0] * k, n[1] * k, 1.0]);
    let c = (nn[0] * half[0] + nn[1] * half[1] + nn[2] * half[2]).max(0.0);
    c.powf(shininess)
}

/// Where the highlight peaks, in output pixels from the set, on a slope facing the light: the
/// distance at which the slope from the distance tilts halfway toward the light, `steep_px` /
/// tan((90 degrees - elevation) / 2), the elevation atan(`h`).
pub fn relief_highlight_at(steep_px: f64, h: f64) -> f64 {
    let tilt = 0.5 * (std::f64::consts::FRAC_PI_2 - h.atan());
    steep_px / tilt.tan()
}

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
