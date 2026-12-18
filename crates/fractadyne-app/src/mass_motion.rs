//! The masses' motion in the app (design/masses.md §9, §18): the masses where the motion has them at
//! its time, built once a start and stepped on as the time moves; the Motion row's play, pause, step
//! and reset; the presets.
//!
//! `FractadyneApp::masses` holds the masses where they START, with their motion (each mass's start
//! velocity and pin, and the time). Every frame iterates with them moved to that time
//! ([`FractadyneApp::masses_moved`], which `masses_now` reads): a time is a new formula, so a full
//! recalculation, live at shallow depth as a drag is (the picture follows the time) and frame by
//! frame deeper (the time moves on only once the picture has settled, by one frame's worth).

use crate::FractadyneApp;
use fractadyne_core::masses::motion::{self, Motion, Preset, State, Track, T_MAX};
use fractadyne_core::masses::{Masses, MASSES_MAX};
use std::time::{Duration, Instant};

/// The slowest and fastest playing speed, time a second, and the default.
pub(crate) const SPEED_MIN: f64 = 0.1;
pub(crate) const SPEED_MAX: f64 = 10.0;
pub(crate) const SPEED_DEFAULT: f64 = 1.0;
/// What one Step button press moves the time by, in seconds at the playing speed.
pub(crate) const STEP_SECONDS: f64 = 0.25;
/// Deeper than direct arithmetic each settled frame moves the time by this many seconds of play.
const FRAME_SECONDS: f64 = 1.0 / 30.0;
/// The longest wall-clock gap one frame of play may take up: a stall (a dialog, a slow frame) does not
/// make the masses jump.
const GAP_MAX: Duration = Duration::from_millis(100);

/// How far back a trail reaches, in time, and how many points it is drawn with.
pub(crate) const TRAIL_TIME: f64 = 30.0;
const TRAIL_POINTS: usize = 240;

/// Each mass's places along a trail, oldest first.
pub(crate) type Trail = Vec<[(f64, f64); MASSES_MAX]>;

/// What colors a trail (design/masses.md §21): white, as the window always drew it; the picture's own
/// palette; or a palette of the list (its index in `fractadyne_color::PRESETS`). A palette runs along
/// the trail, its start at the tail and its brightest color at the mass ([`TrailPalette`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrailColors {
    White,
    Picture,
    Preset(usize),
}

/// A trail's width at most and at least, in points, and its default: the window's line.
pub(crate) const TRAIL_WIDTH_MIN: f64 = 0.5;
pub(crate) const TRAIL_WIDTH_MAX: f64 = 16.0;
pub(crate) const TRAIL_WIDTH_DEFAULT: f64 = 1.0;
/// How much of a white trail covers the picture (the window's white line, 150 of 255); a palette's
/// colors cover it in full.
pub(crate) const TRAIL_WHITE_ALPHA: f32 = 150.0 / 255.0;
/// A comet's width along its trail is the width times this power of the way along (0 at the tail, 1
/// at the mass): fuller near the mass than a straight taper, so it reads as a comet's head.
const COMET_POWER: f64 = 0.5;

/// How the trails are drawn (design/masses.md §21; the user, 2026-12-14: "have the option to make the
/// trails have a palette and that can fade. For the trails, have an option to make them like comets
/// where they are wider near the mass and thin down towards the tail"): their colors, how much they
/// fade toward the tail (0: not at all, 1: to nothing), their width in points, and whether they thin
/// from that width at the mass to nothing at the tail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrailLook {
    pub(crate) colors: TrailColors,
    pub(crate) fade: f64,
    pub(crate) width: f64,
    pub(crate) comet: bool,
}

impl Default for TrailLook {
    fn default() -> Self {
        TrailLook {
            colors: TrailColors::White,
            fade: 0.0,
            width: TRAIL_WIDTH_DEFAULT,
            comet: false,
        }
    }
}

impl TrailLook {
    /// The width at `u` along the trail (0 at the tail, 1 at the mass), in points.
    pub(crate) fn width_at(&self, u: f64) -> f64 {
        if self.comet {
            self.width * u.clamp(0.0, 1.0).powf(COMET_POWER)
        } else {
            self.width
        }
    }

    /// How much of the trail shows at `u`, 0 to 1: its colors' cover, less toward the tail by the fade.
    pub(crate) fn alpha_at(&self, u: f64) -> f32 {
        let base = if self.colors == TrailColors::White {
            TRAIL_WHITE_ALPHA
        } else {
            1.0
        };
        base * (1.0 - self.fade.clamp(0.0, 1.0) * (1.0 - u.clamp(0.0, 1.0))) as f32
    }

    /// The look a tour glides to `b` by `ease`: the fade and the width; the colors and the comet step at
    /// the keyframe.
    pub(crate) fn toward(&self, b: &TrailLook, ease: f64) -> TrailLook {
        TrailLook {
            fade: self.fade + (b.fade - self.fade) * ease,
            width: self.width + (b.width - self.width) * ease,
            ..*self
        }
    }
}

/// A trail's palette (§21): its table, and how far along it the trail's mass reads its color, the
/// palette's brightest. The palettes are made to cycle, most starting and ending dark, so run whole
/// along a trail they put a dark color at the mass; a comet's head is its brightest part.
pub(crate) struct TrailPalette {
    pub(crate) lut: fractadyne_color::segment::Lut,
    pub(crate) head: f32,
}

/// The least of a palette a trail runs over: a palette brightest at its start still shades the trail.
const TRAIL_HEAD_MIN: f32 = 0.05;

impl TrailPalette {
    pub(crate) fn new(lut: fractadyne_color::segment::Lut) -> Self {
        let n = lut.entries.len().max(1);
        let lum = |c: &[f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let brightest = lut
            .entries
            .iter()
            .enumerate()
            .fold((0, f32::MIN), |(bi, bl), (i, c)| {
                if lum(c) > bl {
                    (i, lum(c))
                } else {
                    (bi, bl)
                }
            })
            .0;
        let head = ((brightest as f32 + 0.5) / n as f32).clamp(TRAIL_HEAD_MIN, 0.999);
        TrailPalette { lut, head }
    }

    /// The color at `u` along the trail, 0 at the tail and 1 at the mass, as displayed.
    pub(crate) fn at(&self, u: f64) -> [f32; 3] {
        let s = self.lut.sample(u.clamp(0.0, 1.0) as f32 * self.head);
        [s[0], s[1], s[2]]
    }
}

/// The colors a tour names (`mass_trail_colors`): `white`, `picture`, or a palette by id, name or an
/// older build's number (`fractadyne_color::preset_by_spec`), ASCII case ignored.
pub(crate) fn trail_colors_of(spec: &str) -> Option<TrailColors> {
    match spec.trim().to_ascii_lowercase().as_str() {
        "white" => Some(TrailColors::White),
        "picture" => Some(TrailColors::Picture),
        _ => fractadyne_color::preset_by_spec(spec).map(TrailColors::Preset),
    }
}

/// A motion's track, and the masses and their state at the time last asked; the trail behind them at
/// the time it was last drawn.
pub(crate) struct MassTrackEntry {
    track: Track,
    t: u64,
    moved: Masses,
    state: State,
    trail: Option<(u64, Trail)>,
}

/// Deeper than direct arithmetic, how long after moving the time a pane that shows nothing in flight
/// counts as settled anyway (a time whose frame never starts, say the masses all still).
const GRACE: Duration = Duration::from_millis(300);

/// The distortion grid's strength (design/masses.md §18 item 8): its reach and default.
pub(crate) const GRID_STRENGTH_MIN: f64 = 1.0;
pub(crate) const GRID_STRENGTH_MAX: f64 = 10.0;
pub(crate) const GRID_STRENGTH_DEFAULT: f64 = 3.0;
/// The soft caps on a mass's grid factor's exponent: a pull shrinks a point's distance to it by at most
/// e^1.4, a push grows it by at most e^0.35 (so a push cannot fold the grid), a swirl turns it at most
/// 0.8 radians.
const GRID_PULL_CAP: f64 = 1.4;
const GRID_PUSH_CAP: f64 = 0.35;
const GRID_TURN_CAP: f64 = 0.8;
/// How far from another mass, as a share of the distance between the two, a mass's move of the grid is
/// held back to half ([`grid_point`]).
const GRID_ASIDE: f64 = 0.5;

/// Where the distortion grid draws plane point `q` (design §18 item 8; the user, 2026-12-12: "an
/// optional grid overlay that shows the local distortion of space around the gravitational point").
/// One mass alone moves an orbit's point by its pull, q → p + (q − p)(1 − g/D^k) (`Masses::force`);
/// drawn with the factor exp(−G·g/D^k) instead, the same where small (times the strength G) and never
/// past the mass where large, its exponent softly capped. The masses' moves are added, each held back
/// near the others (to nothing at them, to half [`GRID_ASIDE`] of the way): plainly added, one mass's
/// pull drags the next one's pinch off it, and between two pulls the grid folds into a ribbon.
pub(crate) fn grid_point(masses: &Masses, (qx, qy): (f64, f64), strength: f64) -> (f64, f64) {
    let (mut ox, mut oy) = (0.0, 0.0);
    for (i, m) in masses.list().iter().enumerate() {
        let (ax, ay) = (qx - m.x, qy - m.y);
        let d = ax * ax + ay * ay + m.soft * m.soft;
        let w = match masses.falloff {
            fractadyne_core::masses::Falloff::Plane => strength / d,
            fractadyne_core::masses::Falloff::Space => strength / (d * d.sqrt()),
        };
        let (fr, fi) = (-m.pull * w, -m.swirl * w);
        let er = if fr < 0.0 {
            GRID_PULL_CAP * (fr / GRID_PULL_CAP).tanh()
        } else {
            GRID_PUSH_CAP * (fr / GRID_PUSH_CAP).tanh()
        };
        let ei = GRID_TURN_CAP * (fi / GRID_TURN_CAP).tanh();
        let (mr, mi) = (er.exp() * ei.cos() - 1.0, er.exp() * ei.sin());
        let mut here = 1.0;
        for (k, o) in masses.list().iter().enumerate() {
            let apart = (m.x - o.x).powi(2) + (m.y - o.y).powi(2);
            if k != i && apart > 0.0 {
                let u = (qx - o.x).powi(2) + (qy - o.y).powi(2);
                here *= u / (u + GRID_ASIDE * GRID_ASIDE * apart);
            }
        }
        ox += here * (ax * mr - ay * mi);
        oy += here * (ax * mi + ay * mr);
    }
    (qx + ox, qy + oy)
}

/// Whether the motion plays, how fast, and when the last frame of play was; deeper, when the time last
/// moved and whether a frame has been in flight since; whether the masses' trails and the distortion
/// grid are drawn, and the grid's strength.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MassPlay {
    pub(crate) playing: bool,
    pub(crate) speed: f64,
    pub(crate) trails: bool,
    /// How the window draws them (§21).
    pub(crate) trail_look: TrailLook,
    pub(crate) grid: bool,
    pub(crate) grid_strength: f64,
    /// The playing tour shows the masses' markers here (its keyframes' `mass_markers`); read only
    /// while one plays.
    pub(crate) tour_markers: bool,
    /// ...and the distortion grid's strength (`mass_grid`; 0: none).
    pub(crate) tour_grid: f64,
    /// ...and its trails, how they are drawn (`mass_trails` and the rest; `None`: none).
    pub(crate) tour_trails: Option<TrailLook>,
    last: Option<Instant>,
    moved_at: Option<Instant>,
    seen_busy: bool,
}

impl Default for MassPlay {
    fn default() -> Self {
        MassPlay {
            playing: false,
            speed: SPEED_DEFAULT,
            trails: true,
            trail_look: TrailLook::default(),
            grid: false,
            grid_strength: GRID_STRENGTH_DEFAULT,
            tour_markers: false,
            tour_grid: 0.0,
            tour_trails: None,
            last: None,
            moved_at: None,
            seen_busy: false,
        }
    }
}

impl MassPlay {
    /// Resume after Pause all (stage B10, `crate::animating`): the next tick times from now, so the
    /// time held is not played through at once.
    pub(crate) fn restart_clock(&mut self) {
        self.last = None;
        self.moved_at = None;
        self.seen_busy = false;
    }
}

impl FractadyneApp {
    /// The masses where they are now: the set ones moved to their motion's time, with no motion of
    /// their own (`Masses::moved`, the same bytes); the set ones themselves when they stand. The track
    /// is kept, so a time moving on steps on from the last one (and back, from a checkpoint).
    ///
    /// Only the places come from the track. The orbits' momentum and the mirrors and lenses do not
    /// move the masses, so a change to them keeps the track (`Track::is_for`), whose start still has
    /// them as they were when it was made: they come from the set masses themselves. (The user,
    /// 2026-12-16: a mirror added while the masses stood at a time past 0 never acted on the picture.)
    pub(crate) fn masses_moved(&self) -> Option<Masses> {
        let m = self.masses.as_ref()?;
        if m.motion().t == 0.0 {
            return Some(m.at_rest());
        }
        let moved = self.with_mass_track(m, |e| e.moved.clone());
        Some(
            Masses::new(moved.list().to_vec(), moved.falloff, m.momentum())
                .with_optics(m.optics().clone()),
        )
    }

    /// `f` of the cached track entry for `m` at its time, stepped there first if the cache is for
    /// another time or start.
    fn with_mass_track<R>(&self, m: &Masses, f: impl FnOnce(&mut MassTrackEntry) -> R) -> R {
        let t = m.motion().t;
        let mut cache = self.mass_track.borrow_mut();
        let fresh = cache
            .as_ref()
            .is_some_and(|e| e.t == t.to_bits() && e.track.is_for(m));
        if !fresh {
            let (mut track, trail) = match cache.take() {
                Some(e) if e.track.is_for(m) => (e.track, e.trail),
                _ => (Track::new(m), None),
            };
            let state = track.state_at(t);
            let moved = track.masses_of(&state);
            *cache = Some(MassTrackEntry {
                track,
                t: t.to_bits(),
                moved,
                state,
                trail,
            });
        }
        f(cache.as_mut().expect("just filled"))
    }

    /// Each mass's velocity now (design §18): its start velocity at time 0, else the motion's at its
    /// time; none for a pinned mass. By the masses' places in the list.
    pub(crate) fn mass_velocities_now(&self) -> [(f64, f64); MASSES_MAX] {
        let Some(m) = self.masses.as_ref() else {
            return [(0.0, 0.0); MASSES_MAX];
        };
        if m.motion().t == 0.0 {
            return m
                .motion()
                .bodies
                .map(|b| if b.pinned { (0.0, 0.0) } else { (b.vx, b.vy) });
        }
        self.with_mass_track(m, |e| e.state.v)
    }

    /// The trail behind the masses: each one's places over the last [`TRAIL_TIME`] (from 0 at
    /// first), oldest first. `None` at time 0 or without masses.
    pub(crate) fn mass_trail(&self) -> Option<Trail> {
        let m = self.masses.as_ref()?;
        let t = m.motion().t;
        if t == 0.0 {
            return None;
        }
        Some(self.with_mass_track(m, |e| {
            if let Some((_, trail)) = e.trail.as_ref().filter(|(at, _)| *at == t.to_bits()) {
                return trail.clone();
            }
            let points = e.track.path((t - TRAIL_TIME).max(0.0), t, TRAIL_POINTS);
            e.trail = Some((t.to_bits(), points.clone()));
            points
        }))
    }

    /// A trail's palette (§21), baked as the picture's is: `None` for white.
    pub(crate) fn trail_lut(&self, colors: TrailColors) -> Option<TrailPalette> {
        let g = match colors {
            TrailColors::White => return None,
            TrailColors::Picture => self.active_gradient(),
            TrailColors::Preset(i) => {
                let p = fractadyne_color::PRESETS.get(i)?;
                fractadyne_color::segment::Gradient::from_stops(p.name, p.stops)
            }
        };
        Some(TrailPalette::new(self.bake_palette(&g)))
    }

    /// The masses' motion as set (none without masses).
    pub(crate) fn mass_motion(&self) -> Motion {
        self.masses
            .as_ref()
            .map(|m| *m.motion())
            .unwrap_or_default()
    }

    /// Put the motion's time at `t` (held to 0..=`T_MAX`), the start kept.
    pub(crate) fn set_mass_time(&mut self, t: f64) {
        if let Some(m) = self.masses.take() {
            let motion = Motion { t, ..*m.motion() };
            self.masses = Some(m.with_motion(motion));
        }
    }

    /// The preset the masses start as, if any: their motion loops with its period.
    pub(crate) fn mass_preset(&self) -> Option<Preset> {
        self.masses.as_ref().and_then(Preset::of)
    }

    /// Put the preset's masses and motion in place of the masses, at time 0, playing.
    pub(crate) fn apply_mass_preset(&mut self, p: Preset) {
        let momentum = self.masses.as_ref().map_or(0.0, Masses::momentum);
        let optics = self.optics_now();
        let m = p.setup();
        let motion = *m.motion();
        self.masses = Some(
            Masses::new(m.list().to_vec(), m.falloff, momentum)
                .with_motion(motion)
                .with_optics(optics),
        );
        self.play_masses(true);
    }

    /// Play or pause the motion.
    pub(crate) fn play_masses(&mut self, on: bool) {
        self.mass_play.playing = on && self.masses.is_some();
        self.mass_play.last = None;
        self.mass_play.moved_at = None;
        self.mass_play.seen_busy = false;
    }

    /// The Step button: the time moved on by [`STEP_SECONDS`] of play, paused.
    pub(crate) fn step_masses(&mut self) {
        self.play_masses(false);
        let t = self.mass_motion().t + self.mass_play.speed * STEP_SECONDS;
        self.set_mass_time(self.wrapped_time(t));
    }

    /// The Reset button: back to time 0, paused.
    pub(crate) fn reset_masses(&mut self) {
        self.play_masses(false);
        self.set_mass_time(0.0);
    }

    /// The masses at their time made their new start (`motion::rebased`): what a drag at a time past
    /// 0 picks up. Nothing at time 0.
    pub(crate) fn rebase_masses(&mut self) {
        if let Some(m) = self.masses.as_ref().filter(|m| m.motion().t != 0.0) {
            self.masses = Some(motion::rebased(m));
        }
    }

    /// `t` wrapped into a preset's period (its motion loops), else held at `T_MAX`.
    fn wrapped_time(&self, t: f64) -> f64 {
        match self.mass_preset().and_then(Preset::period) {
            Some(p) if t >= p => t - p * (t / p).floor(),
            _ => t.min(T_MAX),
        }
    }

    /// Whether some pane draws by perturbation (not direct arithmetic): there a time is a new
    /// reference orbit, so play goes frame by frame.
    fn masses_deep(&self) -> bool {
        let deep = |vp: &fractadyne_core::Viewport, julia: bool| {
            !self
                .live_render_mode(self.fractal, julia, vp.magnification())
                .is_direct()
        };
        deep(&self.viewport, !self.dual && self.julia_mode)
            || (self.dual && deep(&self.julia_viewport, true))
    }

    /// One frame of play (from the frame loop): the time moved on by the wall-clock time since the
    /// last frame at the playing speed, or deeper by one frame's worth once every pane has settled;
    /// wrapped into a preset's period, stopped at `T_MAX`. Asks for the next frame while playing.
    pub(crate) fn mass_play_tick(&mut self, ctx: &egui::Context) {
        if !self.mass_play.playing {
            return;
        }
        if self.masses.is_none() || !self.fractal.takes_masses() || self.tour_playing() {
            self.play_masses(false);
            return;
        }
        // Held by Pause all (stage B10): still playing, the time where it is, and no frame asked for.
        // Resume times the next tick from then (`animating`).
        if self.animation_held(crate::animating::Animation::Masses) {
            return;
        }
        let now = Instant::now();
        let seconds = if self.masses_deep() {
            // Settled: nothing in flight, once a frame of the last time has been (or the grace ran
            // out without one starting).
            let idle = self.view_idle(0) && (!self.dual || self.view_idle(1));
            let play = &mut self.mass_play;
            play.seen_busy |= !idle;
            let waited = play
                .moved_at
                .is_none_or(|a| now.saturating_duration_since(a) > GRACE);
            if idle && (play.seen_busy || waited) {
                play.seen_busy = false;
                play.moved_at = Some(now);
                FRAME_SECONDS
            } else {
                0.0
            }
        } else {
            self.mass_play.last.map_or(0.0, |l| {
                now.saturating_duration_since(l).min(GAP_MAX).as_secs_f64()
            })
        };
        self.mass_play.last = Some(now);
        if seconds > 0.0 {
            let t = self.mass_motion().t + self.mass_play.speed * seconds;
            let next = self.wrapped_time(t);
            self.set_mass_time(next);
            if next >= T_MAX {
                self.play_masses(false);
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
#[path = "../tests/unit/mass_motion/tests.rs"]
mod tests;
