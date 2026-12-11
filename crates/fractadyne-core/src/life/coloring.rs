//! Life's own colorings (design/automata.md §12): what a Life view's cells are colored by. Each maps a
//! cell to a palette coordinate `t` in (0, 1], or 0 for the interior (the dead-cell color); the
//! display pass (`life_display.wgsl`) writes the same numbers, and the GPU crate's checks compare it
//! with [`LifeColoring::cell_value`].

/// What a Life view's cells are colored by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LifeColoring {
    /// Alive one color, Generations' dying states fading, zoomed out the share of live cells: the
    /// look before the colorings.
    #[default]
    State,
    /// Generations a live cell has been alive without a break.
    Age,
    /// Live cells, and dead ones by how long ago they died, fading out.
    Trail,
    /// The generation a live cell was born in, cycling through the palette: growth rings.
    Birth,
    /// A live cell's live neighbors, 0 to 8.
    Neighbors,
    /// A live cell's distance from the pattern's center, in RMS radii.
    Distance,
}

/// A counter's ceiling (the GPU's `COUNT_MAX`): generations since a cell last turned alive or not
/// alive saturate here, and a cell never seen alive starts here.
pub const COUNTER_MAX: u16 = u16::MAX;

/// The low end of the colorings but State and Trail: the palette's darkest stretch is left out, which
/// a dark interior would swallow (design/automata.md §12, the prototype's first sheets).
pub const LIFT: f32 = 0.3;

fn lift(t: f32) -> f32 {
    LIFT + (1.0 - LIFT) * t
}

impl LifeColoring {
    pub const ALL: [LifeColoring; 6] = [
        LifeColoring::State,
        LifeColoring::Age,
        LifeColoring::Trail,
        LifeColoring::Birth,
        LifeColoring::Neighbors,
        LifeColoring::Distance,
    ];

    /// The name saved in view files and the session, and taken by `--life-coloring`.
    pub fn key(self) -> &'static str {
        match self {
            LifeColoring::State => "state",
            LifeColoring::Age => "age",
            LifeColoring::Trail => "trail",
            LifeColoring::Birth => "birth",
            LifeColoring::Neighbors => "neighbors",
            LifeColoring::Distance => "distance",
        }
    }

    pub fn from_key(key: &str) -> Option<LifeColoring> {
        LifeColoring::ALL
            .into_iter()
            .find(|c| c.key() == key.trim())
    }

    /// The display shader's number for it (`LifeView.coloring`).
    pub fn shader_id(self) -> u32 {
        LifeColoring::ALL
            .iter()
            .position(|&c| c == self)
            .expect("in ALL") as u32
    }

    /// Whether it reads the cells' counters, which the step then keeps.
    pub fn reads_counters(self) -> bool {
        matches!(
            self,
            LifeColoring::Age | LifeColoring::Trail | LifeColoring::Birth
        )
    }

    /// Its one setting's default, or `None` for a coloring without one: Age's span (generations for
    /// the whole palette), Trail's length (generations), Birth's cycle (generations a palette
    /// cycle), Distance's scale (RMS radii for the whole palette).
    pub fn default_setting(self) -> Option<f32> {
        match self {
            LifeColoring::Age => Some(1000.0),
            LifeColoring::Trail => Some(48.0),
            LifeColoring::Birth => Some(64.0),
            LifeColoring::Distance => Some(2.5),
            LifeColoring::State | LifeColoring::Neighbors => None,
        }
    }

    /// Its setting's range (inclusive), or `None`.
    pub fn setting_range(self) -> Option<(f32, f32)> {
        match self {
            LifeColoring::Age => Some((10.0, 65535.0)),
            LifeColoring::Trail => Some((2.0, 1000.0)),
            LifeColoring::Birth => Some((2.0, 4096.0)),
            LifeColoring::Distance => Some((0.5, 10.0)),
            LifeColoring::State | LifeColoring::Neighbors => None,
        }
    }

    /// `setting` kept in range: the default for a coloring that has one when it is not a finite
    /// number; 0 for one without.
    pub fn clamp_setting(self, setting: f32) -> f32 {
        match (self.setting_range(), self.default_setting()) {
            (Some((lo, hi)), Some(d)) => {
                if setting.is_finite() {
                    setting.clamp(lo, hi)
                } else {
                    d
                }
            }
            _ => 0.0,
        }
    }

    /// The palette coordinate of a cell, or 0 for the interior (the dead-cell color). `state` its
    /// state (1 alive), `counter` its generations since it last turned alive or not alive
    /// ([`COUNTER_MAX`] for never seen alive), `neighbors` its live neighbors, `distance` its
    /// center's distance from the pattern's center over the RMS radius (0 when the radius is),
    /// `gen_phase` the generation modulo Birth's cycle, `states` the rule's state count.
    /// Not State's: that is [`LifeColoring::state_value`].
    #[allow(clippy::too_many_arguments)]
    pub fn cell_value(
        self,
        setting: f32,
        state: u8,
        counter: u16,
        neighbors: u32,
        distance: f32,
        gen_phase: f32,
        states: u16,
    ) -> f32 {
        let alive = state == 1;
        let c = f32::from(counter);
        match self {
            LifeColoring::State => Self::state_value(state, states),
            LifeColoring::Trail => {
                if alive {
                    1.0
                } else if c < setting {
                    0.8 - 0.75 * c / setting
                } else {
                    0.0
                }
            }
            _ if !alive => 0.0,
            LifeColoring::Age => lift(((1.0 + c).log2() / (1.0 + setting).log2()).min(1.0)),
            LifeColoring::Birth => {
                if counter == COUNTER_MAX {
                    lift(0.0)
                } else {
                    let p = (gen_phase - c) / setting;
                    lift(p - p.floor())
                }
            }
            LifeColoring::Neighbors => lift(neighbors as f32 / 8.0),
            LifeColoring::Distance => lift((distance / setting).min(1.0)),
        }
    }

    /// State's value: 1 alive, a Generations dying state fading towards 0.1, 0 dead (the display's
    /// `intensity`). Every coloring shares State's palette map, half a cycle rotated by the Offset,
    /// so its top (t = 1) is State's live color and its low end the palette's dark start. (Spanning
    /// the whole palette fails: the app's palettes repeat, Ember starting and ending black, so a
    /// ramp over all of it meets itself. The first `--shot` sheets, 2026-12-11.)
    pub fn state_value(state: u8, states: u16) -> f32 {
        match state {
            0 => 0.0,
            1 => 1.0,
            _ if states <= 2 => 1.0,
            s => 1.0 - 0.9 * f32::from(s - 1) / f32::from(states - 1),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/life/coloring/tests.rs"]
mod tests;
