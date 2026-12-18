//! Color ▸ Turn off extras (design/command-palette.md §4.11, stage B11): every extra laid over the
//! picture switched off at once, and one click to put them back. The extras are the layers (band
//! texture, layer, bump, gloss, binary decomposition), the effects (relief lighting, the glow, edge
//! shading, equipotential lines, rays), the seven animations of `animating`, and what is drawn on
//! top (the orbit overlay, the masses' distortion grid and trails). The fractal, the view, the
//! method, the palette, the inside, iterations and quality, the masses and the mirrors and lenses
//! themselves, and the instruments stay as they are.
//!
//! ⭐**Only the switches change.** A slider keeps its value, so an effect switched back on looks as
//! it did; a layer that is a choice in a list is set to None, and the undo puts that choice back.
//! ⭐**The undo is exact and short-lived**: Turn extras back on switches on exactly the ones that were
//! on, and is there only while nothing has changed since: a switch changed by hand, another fractal
//! or a view opened (`load_view_metadata`) drops it. Kept in memory only, not saved.

use crate::{FractadyneApp, FractalKind, PaletteAnim};
use fractadyne_core::coloring::BandTexture;

/// The extras' switches as they are. A switch that has nothing to switch here (the masses' with no
/// masses, Life's away from a Life view) is `None`: it is neither on nor off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Extras {
    // The layers: a choice in a list, None when off.
    pub(crate) band_texture: BandTexture,
    pub(crate) layer: BandTexture,
    pub(crate) bump: BandTexture,
    pub(crate) gloss: BandTexture,
    pub(crate) binary: bool,
    // The effects.
    pub(crate) relief: bool,
    pub(crate) glow: bool,
    pub(crate) edge: bool,
    pub(crate) lines: bool,
    pub(crate) rays: bool,
    // The animations.
    pub(crate) palette: PaletteAnim,
    pub(crate) light_spin: bool,
    pub(crate) glow_flow: bool,
    pub(crate) trap_phase: bool,
    pub(crate) orbit_dot: bool,
    pub(crate) masses_playing: Option<bool>,
    pub(crate) life_playing: Option<bool>,
    // On top.
    pub(crate) orbits: bool,
    pub(crate) mass_grid: Option<bool>,
    pub(crate) mass_trails: Option<bool>,
}

impl Extras {
    /// The same switches, every extra off.
    pub(crate) fn off(self) -> Extras {
        let none = BandTexture::None;
        let off = |s: Option<bool>| s.map(|_| false);
        Extras {
            band_texture: none,
            layer: none,
            bump: none,
            gloss: none,
            binary: false,
            relief: false,
            glow: false,
            edge: false,
            lines: false,
            rays: false,
            palette: PaletteAnim::Off,
            light_spin: false,
            glow_flow: false,
            trap_phase: false,
            orbit_dot: false,
            masses_playing: off(self.masses_playing),
            life_playing: off(self.life_playing),
            orbits: false,
            mass_grid: off(self.mass_grid),
            mass_trails: off(self.mass_trails),
        }
    }

    /// Whether any extra is on. ⭐A switch counts even under one that is off (Rotate light with the
    /// relief light off): Turn off extras switches it off too, so the parent switched on later
    /// brings no animation back with it.
    pub(crate) fn any_on(self) -> bool {
        self != self.off()
    }
}

/// What Turn extras back on puts back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ExtrasUndo {
    /// The extras as they were before Turn off extras.
    pub(crate) before: Extras,
    /// The fractal they were on.
    pub(crate) fractal: FractalKind,
}

impl ExtrasUndo {
    /// Whether it still applies: every extra as Turn off extras left it, on the same fractal. Any
    /// switch changed since (by hand, or by a view opened) means the picture is the user's again.
    pub(crate) fn holds(&self, now: Extras, fractal: FractalKind) -> bool {
        fractal == self.fractal && now == self.before.off()
    }
}

/// The Color menu's item, by what a click does now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ExtrasItem {
    /// Turn off extras.
    TurnOff,
    /// Turn extras back on.
    TurnBackOn,
    /// Nothing to turn off and nothing to put back: grayed.
    NothingOn,
}

/// The item for the extras `now` on `fractal`, with `undo` kept from the last Turn off extras.
pub(crate) fn extras_item(undo: Option<&ExtrasUndo>, now: Extras, fractal: FractalKind) -> ExtrasItem {
    if undo.is_some_and(|u| u.holds(now, fractal)) {
        ExtrasItem::TurnBackOn
    } else if now.any_on() {
        ExtrasItem::TurnOff
    } else {
        ExtrasItem::NothingOn
    }
}

/// A click on the item: the extras to set, and the undo kept after it. `None`: nothing to do.
pub(crate) fn press_extras(undo: Option<ExtrasUndo>, now: Extras, fractal: FractalKind) -> Option<(Extras, Option<ExtrasUndo>)> {
    match extras_item(undo.as_ref(), now, fractal) {
        ExtrasItem::TurnBackOn => undo.map(|u| (u.before, None)),
        ExtrasItem::TurnOff => Some((now.off(), Some(ExtrasUndo { before: now, fractal }))),
        ExtrasItem::NothingOn => None,
    }
}

impl FractadyneApp {
    /// The extras' switches as they are now.
    pub(crate) fn extras(&self) -> Extras {
        let masses = self.masses.is_some();
        let c = &self.coloring;
        let e = &self.effects;
        Extras {
            band_texture: c.band_texture,
            layer: c.stat_layer,
            bump: c.stat_bump,
            gloss: c.stat_gloss,
            binary: c.binary_decomposition,
            relief: e.light,
            glow: e.de,
            edge: e.edge,
            lines: e.grid,
            rays: c.rays,
            palette: self.anim.palette_anim,
            light_spin: e.light_anim,
            glow_flow: e.de_anim,
            trap_phase: c.trap_phase_anim,
            orbit_dot: self.anim.orbit_anim,
            masses_playing: masses.then_some(self.mass_play.playing),
            life_playing: (self.fractal == FractalKind::Life).then_some(self.life.playing),
            orbits: self.anim.show_orbits,
            mass_grid: masses.then_some(self.mass_play.grid),
            mass_trails: masses.then_some(self.mass_play.trails),
        }
    }

    /// Set the extras' switches to `x`, each as its own control sets it; nothing else changes.
    pub(crate) fn set_extras(&mut self, x: Extras) {
        let c = &mut self.coloring;
        c.band_texture = x.band_texture;
        c.stat_layer = x.layer;
        c.stat_bump = x.bump;
        c.stat_gloss = x.gloss;
        c.binary_decomposition = x.binary;
        c.rays = x.rays;
        c.trap_phase_anim = x.trap_phase;
        let e = &mut self.effects;
        e.light = x.relief;
        e.de = x.glow;
        e.edge = x.edge;
        e.grid = x.lines;
        e.light_anim = x.light_spin;
        e.de_anim = x.glow_flow;
        self.anim.palette_anim = x.palette;
        self.anim.orbit_anim = x.orbit_dot;
        self.anim.show_orbits = x.orbits;
        if let Some(on) = x.masses_playing.filter(|&on| on != self.mass_play.playing) {
            self.play_masses(on);
        }
        if let Some(on) = x.mass_grid {
            self.mass_play.grid = on;
        }
        if let Some(on) = x.mass_trails {
            self.mass_play.trails = on;
        }
        if x.life_playing.is_some_and(|on| on != self.life.playing) {
            self.life_toggle_play();
        }
    }

    /// The Color menu's item and the palette's command, by what a click does now.
    pub(crate) fn extras_item(&self) -> ExtrasItem {
        extras_item(self.extras_undo.as_ref(), self.extras(), self.fractal)
    }

    /// Turn off extras, or Turn extras back on.
    pub(crate) fn press_extras(&mut self) {
        if let Some((set, undo)) = press_extras(self.extras_undo, self.extras(), self.fractal) {
            self.set_extras(set);
            self.extras_undo = undo;
        }
    }

    /// Once a frame: the undo goes once a switch has changed or the fractal has.
    pub(crate) fn forget_extras_undo(&mut self) {
        if self.extras_undo.is_some_and(|u| !u.holds(self.extras(), self.fractal)) {
            self.extras_undo = None;
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/extras/tests.rs"]
mod tests;
