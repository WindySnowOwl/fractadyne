//! The palette lists' lookup tables (code hygiene round, stage 2: UI-05, UI-06, UI-07). Each list
//! drew every row's swatch from a fresh bake of its gradient every frame it was open (191 presets x
//! 1024 samples a frame, in Color ▸ Palette, the panel's Palette list and the inside's). The presets
//! are baked once for the program; a saved gradient once, until it changes.

use super::{preset_lut, SavedLutCache};
use fractadyne_color::segment::{Gradient, LUT_SIZE};
use fractadyne_state::PaletteSegment;

#[test]
fn every_preset_lut_is_its_fresh_bake() {
    for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
        let fresh = Gradient::from_stops(p.name, p.stops).bake(LUT_SIZE);
        assert_eq!(preset_lut(i), &fresh, "preset {i} ({})", p.name);
    }
}

fn saved(name: &str, hi: f32) -> crate::SavedGradient {
    crate::SavedGradient {
        name: name.into(),
        segment: vec![PaletteSegment {
            left: 0.0,
            mid: 0.5,
            right: 1.0,
            left_color: [0.0, 0.0, 0.0, 1.0],
            right_color: [hi, hi, hi, 1.0],
            blend: 0,
            space: 0,
            blend_params: [0.0; 4],
        }],
        tags: Vec::new(),
    }
}

#[test]
fn a_saved_gradient_is_baked_once_until_it_changes() {
    let mut cache = SavedLutCache::default();
    let a = saved("a", 1.0);
    let first = cache.lut(0, &a).clone();
    assert_eq!(first, crate::segments_to_gradient(&a.name, &a.segment).bake(LUT_SIZE));
    assert_eq!(cache.bakes, 1);
    // The same gradient at the same index, as every later frame asks: no bake.
    assert_eq!(cache.lut(0, &a), &first);
    assert_eq!(cache.bakes, 1);
    // Its colors edited: baked again, and the table follows.
    let b = saved("a", 0.5);
    let second = cache.lut(0, &b).clone();
    assert_eq!(cache.bakes, 2);
    assert_ne!(second, first);
    assert_eq!(second, crate::segments_to_gradient(&b.name, &b.segment).bake(LUT_SIZE));
    // A second saved gradient has a slot of its own; the first slot keeps its table.
    assert_eq!(cache.lut(1, &a), &first);
    assert_eq!(cache.bakes, 3);
    assert_eq!(cache.lut(0, &b), &second);
    assert_eq!(cache.bakes, 3);
}
