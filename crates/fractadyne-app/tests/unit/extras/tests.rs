//! Turn off extras' rules (design/command-palette.md §4.11, stage B11): what it switches off, what
//! the undo puts back, and what drops the undo. That the app's switches follow, the tuned values
//! untouched, and the pictures are the walk's (`extras-off`, `extras-back-on`).

use super::*;

/// Every extra on, each list's choice a different one, the masses' and Life's switches there.
fn all_on() -> Extras {
    Extras {
        band_texture: BandTexture::Stripe,
        layer: BandTexture::Triangle,
        bump: BandTexture::Stripe,
        gloss: BandTexture::Triangle,
        binary: true,
        relief: true,
        glow: true,
        edge: true,
        lines: true,
        rays: true,
        palette: PaletteAnim::PingPong,
        light_spin: true,
        glow_flow: true,
        trap_phase: true,
        orbit_dot: true,
        masses_playing: Some(true),
        life_playing: Some(true),
        orbits: true,
        mass_grid: Some(true),
        mass_trails: Some(true),
    }
}

#[test]
fn turn_off_extras_switches_off_every_one() {
    // ⭐Named field by field: an extra added to `Extras` does not compile here until it is listed.
    let Extras {
        band_texture,
        layer,
        bump,
        gloss,
        binary,
        relief,
        glow,
        edge,
        lines,
        rays,
        palette,
        light_spin,
        glow_flow,
        trap_phase,
        orbit_dot,
        masses_playing,
        life_playing,
        orbits,
        mass_grid,
        mass_trails,
    } = all_on().off();
    for (name, choice) in [("band texture", band_texture), ("layer", layer), ("bump", bump), ("gloss", gloss)] {
        assert_eq!(choice, BandTexture::None, "{name}");
    }
    for (name, on) in [
        ("binary decomposition", binary),
        ("relief lighting", relief),
        ("glow", glow),
        ("edge shading", edge),
        ("equipotential lines", lines),
        ("rays", rays),
        ("rotate light", light_spin),
        ("animate glow", glow_flow),
        ("trap phase", trap_phase),
        ("orbit dot", orbit_dot),
        ("orbit overlay", orbits),
    ] {
        assert!(!on, "{name} is still on");
    }
    assert_eq!(palette, PaletteAnim::Off);
    for (name, s) in [
        ("masses playing", masses_playing),
        ("Life playing", life_playing),
        ("distortion grid", mass_grid),
        ("trails", mass_trails),
    ] {
        assert_eq!(s, Some(false), "{name}");
    }
    assert!(!all_on().off().any_on());
}

#[test]
fn a_switch_with_nothing_to_switch_stays_so() {
    // No masses and not a Life view: their switches are neither on nor off, before or after.
    let x = Extras { masses_playing: None, life_playing: None, mass_grid: None, mass_trails: None, ..all_on() };
    let off = x.off();
    assert_eq!((off.masses_playing, off.life_playing, off.mass_grid, off.mass_trails), (None, None, None, None));
    assert!(!off.any_on());
}

#[test]
fn each_extra_on_alone_counts() {
    let plain = all_on().off();
    let one_by_one = [
        Extras { band_texture: BandTexture::Stripe, ..plain },
        Extras { gloss: BandTexture::Triangle, ..plain },
        Extras { binary: true, ..plain },
        Extras { rays: true, ..plain },
        Extras { palette: PaletteAnim::Random, ..plain },
        // Under a parent that is off, it still counts (`Extras::any_on`).
        Extras { light_spin: true, ..plain },
        Extras { life_playing: Some(true), ..plain },
        Extras { mass_trails: Some(true), ..plain },
    ];
    for x in one_by_one {
        assert!(x.any_on(), "{x:?}");
        assert_eq!(extras_item(None, x, FractalKind::Mandelbrot), ExtrasItem::TurnOff);
    }
}

#[test]
fn turn_extras_back_on_restores_exactly_what_was_on() {
    let fractal = FractalKind::Mandelbrot;
    // Some on, some off, and the lists' own choices: back on is this, not every extra.
    let was = Extras {
        band_texture: BandTexture::Triangle,
        palette: PaletteAnim::PingPong,
        relief: true,
        light_spin: true,
        edge: true,
        mass_trails: Some(true),
        ..all_on().off()
    };
    let (set, undo) = press_extras(None, was, fractal).expect("something is on");
    assert_eq!(set, was.off());
    assert_eq!(extras_item(undo.as_ref(), set, fractal), ExtrasItem::TurnBackOn);
    let (back, undo) = press_extras(undo, set, fractal).expect("the undo");
    assert_eq!(back, was);
    assert_eq!(undo, None, "the undo is spent");
    assert_eq!(extras_item(undo.as_ref(), back, fractal), ExtrasItem::TurnOff);
}

#[test]
fn a_switch_changed_by_hand_drops_the_undo() {
    let fractal = FractalKind::Mandelbrot;
    let was = Extras { relief: true, glow: true, ..all_on().off() };
    let (set, undo) = press_extras(None, was, fractal).unwrap();
    // Edge shading switched on by hand: the item turns extras off again, edge shading only, and
    // the relief light and the glow stay off.
    let now = Extras { edge: true, ..set };
    assert!(!undo.unwrap().holds(now, fractal));
    assert_eq!(extras_item(undo.as_ref(), now, fractal), ExtrasItem::TurnOff);
    let (set, undo) = press_extras(undo, now, fractal).unwrap();
    assert_eq!(set, was.off());
    assert_eq!(undo.map(|u| u.before), Some(now));
    // A list's choice changed is a switch changed too.
    let (set, undo) = press_extras(None, was, fractal).unwrap();
    let now = Extras { bump: BandTexture::Stripe, ..set };
    assert_eq!(extras_item(undo.as_ref(), now, fractal), ExtrasItem::TurnOff);
}

#[test]
fn another_fractal_drops_the_undo() {
    let was = Extras { relief: true, ..all_on().off() };
    let (set, undo) = press_extras(None, was, FractalKind::Mandelbrot).unwrap();
    assert_eq!(extras_item(undo.as_ref(), set, FractalKind::BurningShip), ExtrasItem::NothingOn);
    assert!(press_extras(undo, set, FractalKind::BurningShip).is_none());
}

#[test]
fn with_nothing_on_and_no_undo_the_item_is_grayed_and_does_nothing() {
    let plain = all_on().off();
    assert_eq!(extras_item(None, plain, FractalKind::Mandelbrot), ExtrasItem::NothingOn);
    assert!(press_extras(None, plain, FractalKind::Mandelbrot).is_none());
}
