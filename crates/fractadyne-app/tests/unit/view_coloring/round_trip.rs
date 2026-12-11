//! A view's coloring through its own writer and reader (`view_coloring`): every setting comes
//! back, a default coloring writes nothing, a view that states its coloring resets what it leaves
//! out, and nothing the picture does not depend on is touched. The app's side (its fields to and
//! from `ViewColoring`, and a saved view rendering the same) is the selftest `view-coloring`.

use super::{TwoColor, ViewColoring, KEYS};
use crate::{ColorMethod, InteriorMode, TrapType};
use fractadyne_core::coloring::PeriodShade;

/// Read `text` the way the view reader does and apply it to `onto`.
fn load(text: &str, onto: &ViewColoring, states: bool) -> (ViewColoring, Vec<&'static str>) {
    let pairs: Vec<(String, String)> = crate::export::view_field_pairs(text)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let get = |k: &str| pairs.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let mut out = onto.clone();
    let mut clamped = Vec::new();
    // The reader's rules are the table's (`coloring_fields::apply_view`), on the spec.
    let mut spec = out.to_spec(&fractadyne_state::ColoringSpec::default());
    crate::coloring_fields::apply_view(&mut spec, &get, states, &mut clamped);
    out = ViewColoring::from_spec(&spec);
    (out, clamped)
}

/// A session with every setting away from its default and from every variant below, so a value
/// that did not travel shows.
fn scrambled() -> ViewColoring {
    ViewColoring {
        method: ColorMethod::Distance,
        stripe_freq: 17.0,
        stripe_tail: true,
        stripe_tail_len: 900,
        orbit_shape: fractadyne_core::coloring::ShapeKind::Area,
        shape_tail: true,
        shape_tail_len: 900,
        trap: TrapType::Circle,
        trap_place: crate::TrapPlace {
            center: [0.3, -0.45],
            rotation: 25.0,
            size: 0.6,
            phase: 0.0,
            harmonics: 20,
            sine_harmonics: 9,
            pivot: [0.0, 0.0],
            waves: fractadyne_core::coloring::TrapWaves::DEFAULT,
        },
        interior_trap: Some(TrapType::Cross),
        interior_trap_place: crate::TrapPlace {
            center: [-0.15, 0.35],
            rotation: -20.0,
            size: 1.5,
            phase: 0.0,
            harmonics: 7,
            sine_harmonics: 11,
            pivot: [-1.0, 0.75],
            waves: fractadyne_core::coloring::TrapWaves::DEFAULT,
        },
        trap_tail: true,
        trap_tail_len: 900,
        band_texture: fractadyne_core::coloring::BandTexture::Triangle,
        band_texture_amount: 5.0,
        band_texture_near: 40.0,
        stat_layer: fractadyne_core::coloring::BandTexture::Stripe,
        stat_layer_blend: fractadyne_core::coloring::BlendMode::Screen,
        stat_layer_contrast: 9.0,
        stat_layer_opacity: 0.3,
        stat_bump: fractadyne_core::coloring::BandTexture::Triangle,
        stat_bump_height: 11.0,
        stat_gloss: fractadyne_core::coloring::BandTexture::Stripe,
        stat_gloss_amount: 0.35,
        angle_phase: 2.25,
        binary_decomposition: true,
        binary_decomposition_strength: 0.85,
        light: true,
        light_angle: -1.25,
        light_height: 3.5,
        light_steep: true,
        light_steep_px: 40.0,
        light_highlight: 0.3,
        light_shininess: 200.0,
        light_highlight_color: [0.8, 0.6, 0.4],
        glow: true,
        glow_strength: 0.15,
        glow_width: 3.25,
        edge: true,
        edge_inside: true,
        edge_width: 5.5,
        edge_strength: 0.35,
        edge_curve: fractadyne_core::coloring::EdgeCurve::Hard,
        edge_color: [0.2, 0.3, 0.4],
        equipotentials: true,
        equipotential_spacing: 40.0,
        equipotential_width: 4.5,
        equipotential_strength: 0.3,
        equipotential_color: [0.7, 0.6, 0.5],
        equipotential_rays: true,
        two_color: TwoColor::Binary,
        lo: [0.9, 0.1, 0.1],
        hi: [0.1, 0.9, 0.1],
        normalize_live: false,
        normalize_fit: true,
        log_scale: true,
        transfer: fractadyne_core::coloring::Transfer::Linear,
        wrap: fractadyne_core::coloring::Wrap::Clamp,
        steps: 5,
        interior: Some(InteriorMode::Solid),
        interior_palette: "ice".into(),
        interior_color: [0.7, 0.1, 0.4],
        interior_fit: true,
        interior_period_shade: PeriodShade::Trap,
        interior_period_strength: 0.4,
        palette_aa: false,
        palette_brightness: -0.6,
        palette_contrast: 0.8,
        palette_saturation: 0.3,
        palette_oklab: true,
        julia_linked: true,
        equalize: 0.6,
    }
}

/// The colorings a view has to carry: every method, each with its settings away from the default,
/// the light, the glow, both two-color palettes, the normalization switches, and all at once.
fn variants() -> Vec<ViewColoring> {
    let d = ViewColoring::default();
    let mut v: Vec<ViewColoring> = ColorMethod::ALL
        .into_iter()
        .map(|m| ViewColoring { method: m, ..d.clone() })
        .collect();
    let stripe = ViewColoring { method: ColorMethod::Stripe, ..d.clone() };
    v.push(ViewColoring { stripe_freq: 9.5, ..stripe.clone() });
    v.push(ViewColoring { stripe_tail: true, ..stripe.clone() });
    v.push(ViewColoring { stripe_freq: 1.0, stripe_tail: true, stripe_tail_len: 4096, ..stripe.clone() });
    // The orbit's shape (F3): each kind, and the tail.
    for k in fractadyne_core::coloring::ShapeKind::ALL {
        v.push(ViewColoring {
            method: ColorMethod::OrbitShape,
            orbit_shape: k,
            ..d.clone()
        });
    }
    v.push(ViewColoring {
        method: ColorMethod::OrbitShape,
        shape_tail: true,
        shape_tail_len: 64,
        ..d.clone()
    });
    for t in TrapType::ALL {
        v.push(ViewColoring { method: ColorMethod::OrbitTrap, trap: t, ..d.clone() });
        // Placed (F4): moved, turned and sized, each shape writing what it uses (a wave its phase, the
        // square wave its harmonics, the vibrating ring its wave, lobes and amplitude, the ripples their
        // rings, the polygon its sides, edge mode and edges).
        let waves = fractadyne_core::coloring::TrapWaves {
            wave: fractadyne_core::coloring::RingWave::Running,
            lobes: 9,
            amplitude: 0.45,
            rings: 7,
            sides: 6,
            edge_mode: 2,
            edges: fractadyne_core::coloring::EdgeMotion::Alternate,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        };
        let place = crate::TrapPlace { center: [-0.75, 1.5], rotation: -40.0, size: 2.5, phase: 60.0, harmonics: 12, sine_harmonics: 5, pivot: [0.0, 0.0], waves }.for_shape(t);
        v.push(ViewColoring { method: ColorMethod::OrbitTrap, trap: t, trap_place: place, ..d.clone() });
    }
    // The trap method's inside with a trap of its own: a cross moved and turned, a circle sized.
    let turned = crate::TrapPlace { center: [0.25, -0.5], rotation: 30.0, size: 1.0, phase: 0.0, ..crate::TrapPlace::DEFAULT };
    let sized = crate::TrapPlace { center: [0.0, 0.125], rotation: 0.0, size: 0.5, phase: 0.0, ..crate::TrapPlace::DEFAULT };
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::Cross), interior_trap_place: turned, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::Circle), interior_trap_place: sized, ..d.clone() });
    // About a pivot (user 2026-12-08): the point, and the inside's own cross, turned around a point off
    // their centers (the pivot keys; the point's rotation and phase too, which a pivot gives it).
    let pivoted = crate::TrapPlace {
        center: [0.5, 0.0],
        rotation: 40.0,
        phase: 30.0,
        pivot: [0.25, -0.5],
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        trap: TrapType::Point,
        trap_place: pivoted,
        ..d.clone()
    });
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        interior_trap: Some(TrapType::Cross),
        interior_trap_place: pivoted,
        ..d.clone()
    });
    // The inside's own sine wave, shifted (its phase key).
    let phased = crate::TrapPlace { phase: -45.0, ..crate::TrapPlace::DEFAULT };
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::Sine), interior_trap_place: phased, ..d.clone() });
    // The inside's own sine wave with three harmonics overlaid (its sine harmonics key).
    let overlaid = crate::TrapPlace { sine_harmonics: 3, ..crate::TrapPlace::DEFAULT };
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::Sine), interior_trap_place: overlaid, ..d.clone() });
    // The inside's own vibrating ring, running with its own lobes and amplitude (coloring plan §12).
    let vibrating = crate::TrapPlace {
        waves: fractadyne_core::coloring::TrapWaves {
            wave: fractadyne_core::coloring::RingWave::Running,
            lobes: 4,
            amplitude: 0.2,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::RingWave), interior_trap_place: vibrating, ..d.clone() });
    // The inside's own ripples, with their own rings.
    let rippled = crate::TrapPlace {
        waves: fractadyne_core::coloring::TrapWaves {
            rings: 11,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        interior_trap: Some(TrapType::Ripples),
        interior_trap_place: rippled,
        ..d.clone()
    });
    // The inside's own vibrating polygon, its edges in turn in their third mode, at a smaller swing.
    let polygonal = crate::TrapPlace {
        waves: fractadyne_core::coloring::TrapWaves {
            sides: 8,
            edge_mode: 3,
            edges: fractadyne_core::coloring::EdgeMotion::InTurn,
            amplitude: 0.2,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        interior_trap: Some(TrapType::PolygonWave),
        interior_trap_place: polygonal,
        ..d.clone()
    });
    // The round drum: the method's in mode (6, 3), the inside's own all circles, (0, 4).
    let drum = |m: u32, n: u32| crate::TrapPlace {
        waves: fractadyne_core::coloring::TrapWaves {
            mode: [m, n],
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        trap: TrapType::Drum,
        trap_place: drum(6, 3),
        interior_trap: Some(TrapType::Drum),
        interior_trap_place: drum(0, 4),
        ..d.clone()
    });
    // The square plate: the method's (1, 4) with a second mode (3, 7), the inside's (5, 2) alone, then
    // the inside's (0, 6) with a second mode (4, 1).
    let plate = |mode: [u32; 2], mode2: Option<[u32; 2]>| crate::TrapPlace {
        phase: 25.0,
        waves: fractadyne_core::coloring::TrapWaves {
            drum: fractadyne_core::coloring::DrumShape::Square,
            mode,
            mode2,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        trap: TrapType::Drum,
        trap_place: plate([1, 4], Some([3, 7])),
        interior_trap: Some(TrapType::Drum),
        interior_trap_place: plate([5, 2], None),
        ..d.clone()
    });
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        interior_trap: Some(TrapType::Drum),
        interior_trap_place: plate([0, 6], Some([4, 1])),
        ..d.clone()
    });
    // The round drum with two modes (step 8): (3, 2) with (1, 3).
    let two = crate::TrapPlace {
        phase: 40.0,
        waves: fractadyne_core::coloring::TrapWaves {
            mode: [3, 2],
            mode2: Some([1, 3]),
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..crate::TrapPlace::DEFAULT
    };
    v.push(ViewColoring {
        method: ColorMethod::OrbitTrap,
        trap: TrapType::Drum,
        trap_place: two,
        ..d.clone()
    });
    // The inside's own square wave, of three harmonics (its harmonics key).
    let three = crate::TrapPlace { harmonics: 3, ..crate::TrapPlace::DEFAULT };
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_trap: Some(TrapType::SquareWave), interior_trap_place: three, ..d.clone() });
    // The Smooth method's band texture (E1): the stripe at its default strength, then the triangle
    // inequality at another; the stripe texture writes the stripe's density too.
    v.push(ViewColoring { band_texture: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    v.push(ViewColoring { band_texture: fractadyne_core::coloring::BandTexture::Stripe, stripe_freq: 11.0, ..d.clone() });
    v.push(ViewColoring { band_texture: fractadyne_core::coloring::BandTexture::Triangle, band_texture_amount: 0.75, ..d.clone() });
    // ...only near the set (E2).
    v.push(ViewColoring { band_texture: fractadyne_core::coloring::BandTexture::Stripe, band_texture_near: 6.0, ..d.clone() });
    // The statistic layer (E3): the stripe at its defaults (hard light, written as no key), the
    // triangle inequality under each other blend, a contrast and an opacity; and a layer beside a band
    // texture of the other statistic.
    v.push(ViewColoring { stat_layer: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    for b in [fractadyne_core::coloring::BlendMode::SoftLight, fractadyne_core::coloring::BlendMode::Overlay, fractadyne_core::coloring::BlendMode::Multiply, fractadyne_core::coloring::BlendMode::Screen] {
        v.push(ViewColoring { stat_layer: fractadyne_core::coloring::BandTexture::Triangle, stat_layer_blend: b, ..d.clone() });
    }
    v.push(ViewColoring { stat_layer: fractadyne_core::coloring::BandTexture::Stripe, stat_layer_contrast: 7.5, stat_layer_opacity: 0.25, ..d.clone() });
    v.push(ViewColoring { stat_layer: fractadyne_core::coloring::BandTexture::Triangle, band_texture: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    // The statistic bump (E4): the stripe at its default height, the triangle inequality at another,
    // and a bump beside a layer.
    v.push(ViewColoring { stat_bump: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    v.push(ViewColoring { stat_bump: fractadyne_core::coloring::BandTexture::Triangle, stat_bump_height: 14.0, ..d.clone() });
    v.push(ViewColoring { stat_bump: fractadyne_core::coloring::BandTexture::Stripe, stat_layer: fractadyne_core::coloring::BandTexture::Triangle, ..d.clone() });
    // The gloss (E5): the stripe at its default amount, the triangle inequality at another, and a
    // gloss beside a bump of the other statistic.
    v.push(ViewColoring { stat_gloss: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    v.push(ViewColoring { stat_gloss: fractadyne_core::coloring::BandTexture::Triangle, stat_gloss_amount: 0.6, ..d.clone() });
    v.push(ViewColoring { stat_gloss: fractadyne_core::coloring::BandTexture::Triangle, stat_bump: fractadyne_core::coloring::BandTexture::Stripe, ..d.clone() });
    // The trap's tail (F4 part 5): on at its default length, then at another; and on with only the
    // inside colored by the trap (Smooth outside).
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, trap_tail: true, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, trap_tail: true, trap_tail_len: 48, ..d.clone() });
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), trap_tail: true, trap_tail_len: 2000, ..d.clone() });
    v.push(ViewColoring { light: true, ..d.clone() });
    v.push(ViewColoring { light: true, light_angle: 0.3, light_height: 0.2, ..d.clone() });
    v.push(ViewColoring { light: true, light_steep: true, ..d.clone() });
    v.push(ViewColoring {
        light: true,
        light_steep: true,
        light_steep_px: 3.0,
        light_highlight: 0.0,
        light_shininess: 8.0,
        light_highlight_color: [0.2, 0.4, 1.0],
        ..d.clone()
    });
    v.push(ViewColoring { glow: true, ..d.clone() });
    v.push(ViewColoring { glow: true, glow_strength: 1.0, glow_width: 0.15, ..d.clone() });
    v.push(ViewColoring { edge: true, ..d.clone() });
    v.push(ViewColoring {
        edge: true,
        edge_width: 0.75,
        edge_strength: 0.5,
        edge_curve: fractadyne_core::coloring::EdgeCurve::Smooth,
        edge_color: [0.9, 0.9, 1.0],
        ..d.clone()
    });
    v.push(ViewColoring { edge: true, edge_inside: true, ..d.clone() });
    v.push(ViewColoring { equipotentials: true, ..d.clone() });
    v.push(ViewColoring {
        equipotentials: true,
        equipotential_spacing: 6.0,
        equipotential_width: 0.75,
        equipotential_strength: 0.25,
        equipotential_color: [1.0, 1.0, 1.0],
        ..d.clone()
    });
    // The angle colorings and the rays (D1), over more than one method: each alone, the rays at the
    // lines' settings with the lines off, and all together.
    v.push(ViewColoring { angle_phase: 1.0, ..d.clone() });
    v.push(ViewColoring { angle_phase: -0.5, method: ColorMethod::Distance, ..d.clone() });
    v.push(ViewColoring { binary_decomposition: true, ..d.clone() });
    v.push(ViewColoring { binary_decomposition: true, binary_decomposition_strength: 1.0, method: ColorMethod::Stripe, ..d.clone() });
    v.push(ViewColoring { equipotential_rays: true, equipotential_spacing: 12.0, equipotential_color: [1.0, 0.9, 0.8], ..d.clone() });
    v.push(ViewColoring {
        angle_phase: 0.25,
        binary_decomposition: true,
        binary_decomposition_strength: 0.4,
        equipotentials: true,
        equipotential_rays: true,
        ..d.clone()
    });
    for tc in TwoColor::ON {
        v.push(ViewColoring { two_color: tc, ..d.clone() });
        v.push(ViewColoring { two_color: tc, lo: [1.0, 0.5, 0.0], hi: [0.0, 0.25, 0.75], ..d.clone() });
    }
    // The inside (B5): chosen one way or the other, with its palette, under Smooth and the trap.
    v.push(ViewColoring { interior: Some(InteriorMode::Solid), ..d.clone() });
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), ..d.clone() });
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), trap: TrapType::Cross, interior_palette: "ember".into(), ..d.clone() });
    let turned = crate::TrapPlace { center: [0.5, 0.0], rotation: 15.0, size: 1.0, phase: 0.0, ..crate::TrapPlace::DEFAULT };
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), trap: TrapType::Cross, trap_place: turned, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior: Some(InteriorMode::Solid), ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_palette: "ember".into(), ..d.clone() });
    // A solid inside's own color (C1), and the same color under Duotone, where it does not show.
    v.push(ViewColoring { interior_color: [0.9, 0.2, 0.6], ..d.clone() });
    // The inside fitted to its range (C4), under Smooth and the trap's own inside.
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), interior_fit: true, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, interior_fit: true, ..d.clone() });
    // The inside by its period (D3): its shading and how much, and its palette.
    v.push(ViewColoring {
        interior: Some(InteriorMode::Period),
        interior_period_shade: PeriodShade::Trap,
        interior_period_strength: 0.3,
        ..d.clone()
    });
    v.push(ViewColoring {
        interior: Some(InteriorMode::Period),
        interior_palette: "ember".into(),
        ..d.clone()
    });
    v.push(ViewColoring { interior_color: [0.9, 0.2, 0.6], two_color: TwoColor::Duotone, ..d.clone() });
    // The inside colored by the trap, its edges shaded toward the inside's color.
    v.push(ViewColoring { interior: Some(InteriorMode::Trap), edge: true, edge_inside: true, interior_color: [0.9, 0.2, 0.6], ..d.clone() });
    // The palette point sampled (C8 anti-aliases it by default), under Smooth and under a method it
    // does not size from the distance, which still carries it.
    v.push(ViewColoring { palette_aa: false, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::Stripe, palette_aa: false, ..d.clone() });
    // The palette map's curve (under a fitted range, where it shows), the wrap and the steps (C2).
    v.push(ViewColoring { normalize_fit: true, transfer: fractadyne_core::coloring::Transfer::Sqrt, ..d.clone() });
    // Equalize colors (C6): written under Smooth, away from 0.
    v.push(ViewColoring { normalize_fit: true, equalize: 0.75, ..d.clone() });
    v.push(ViewColoring { wrap: fractadyne_core::coloring::Wrap::Mirror, ..d.clone() });
    v.push(ViewColoring { steps: 8, ..d.clone() });
    // The palette's brightness, contrast and saturation, each alone and all three.
    v.push(ViewColoring { palette_brightness: 0.5, ..d.clone() });
    v.push(ViewColoring { palette_contrast: -0.25, ..d.clone() });
    v.push(ViewColoring { palette_saturation: 0.0, ..d.clone() });
    v.push(ViewColoring { palette_brightness: -1.0, palette_contrast: 1.0, palette_saturation: 2.0, ..d.clone() });
    // The dual view's Julia pane on the set's map (C11).
    v.push(ViewColoring { julia_linked: true, ..d.clone() });
    // Blend in OKLab (C7).
    v.push(ViewColoring { palette_oklab: true, ..d.clone() });
    v.push(ViewColoring { normalize_live: false, ..d.clone() });
    v.push(ViewColoring { normalize_fit: true, log_scale: true, ..d.clone() });
    v.push(ViewColoring { method: ColorMethod::OrbitTrap, normalize_fit: true, log_scale: true, ..d.clone() });
    v.push(ViewColoring {
        method: ColorMethod::Stripe,
        stripe_freq: 3.0,
        stripe_tail: true,
        stripe_tail_len: 64,
        light: true,
        light_angle: 1.0,
        light_height: 0.8,
        glow: true,
        glow_strength: 0.4,
        glow_width: 0.7,
        two_color: TwoColor::Duotone,
        lo: [0.2, 0.3, 0.4],
        hi: [0.9, 0.8, 0.7],
        ..d.clone()
    });
    v
}

#[test]
fn the_default_coloring_writes_nothing() {
    // An ordinary view is written exactly as before the keys existed.
    assert_eq!(ViewColoring::default().lines(), "");
}

#[test]
fn every_coloring_comes_back_onto_a_different_session() {
    for v in variants() {
        let text = v.lines();
        let (got, clamped) = load(&text, &scrambled(), true);
        assert!(clamped.is_empty(), "{text:?} clamped {clamped:?}");
        // ⭐The writer emits exactly the settings the picture depends on, so equal lines mean every
        // one of them came back, the defaults included (a left-out key reset).
        assert_eq!(got.lines(), text, "a view written as {text:?} came back different");
        assert_eq!(
            (got.method, got.light, got.glow, got.two_color),
            (v.method, v.light, v.glow, v.two_color),
            "{text:?}"
        );
    }
}

#[test]
fn the_inside_color_is_written_whenever_the_edges_shade_toward_it() {
    // Edge shading toward the inside shades toward the inside's color whatever colors the inside
    // (the shader's edge mode 2). ⭐Asked of the writer directly: its reader shares the rule, so a
    // round trip of the lines passed while no view carried the color (self-test round-trip,
    // 2026-11-25).
    let d = ViewColoring::default();
    let c = [0.9, 0.2, 0.6];
    let has = |v: ViewColoring| v.lines().lines().any(|l| l.starts_with("interior_color"));
    let by_trap = ViewColoring { interior: Some(InteriorMode::Trap), interior_color: c, ..d.clone() };
    assert!(has(ViewColoring { edge: true, edge_inside: true, ..by_trap.clone() }), "the inside by the trap, edges toward it");
    assert!(
        has(ViewColoring { method: ColorMethod::OrbitTrap, interior: None, edge: true, edge_inside: true, interior_color: c, ..d.clone() }),
        "the trap method's own inside, edges toward it"
    );
    assert!(has(ViewColoring { interior_color: c, ..d.clone() }), "a solid inside");
    // Not in the picture: the edges toward their own color, or off; Duotone's dark color instead.
    assert!(!has(ViewColoring { edge: true, edge_inside: false, ..by_trap.clone() }), "edges toward their own color");
    assert!(!has(ViewColoring { edge: false, edge_inside: true, ..by_trap.clone() }), "edges off");
    assert!(
        !has(ViewColoring { edge: true, edge_inside: true, two_color: TwoColor::Duotone, ..by_trap.clone() }),
        "Duotone shades toward palette_lo"
    );
}

#[test]
fn what_the_picture_does_not_depend_on_is_left_alone() {
    // A default Smooth view, opened on a session tuned for everything else.
    let s = scrambled();
    let (got, _) = load("", &s, true);
    let d = ViewColoring::default();
    // What the view states, by leaving it out: Smooth, no light, no glow, no two-color palette,
    // and Smooth's normalization at its defaults.
    assert_eq!(got.method, ColorMethod::Smooth);
    assert!(!got.light && !got.glow);
    assert_eq!(got.two_color, TwoColor::Off);
    assert_eq!((got.normalize_live, got.normalize_fit, got.log_scale), (d.normalize_live, d.normalize_fit, d.log_scale));
    assert!(got.palette_aa, "a view that leaves the palette's anti-aliasing out has it on, the default");
    assert!(!got.julia_linked, "a Smooth view that leaves the Julia link out has it off, the default");
    // What it does not depend on keeps this session's values.
    assert_eq!(
        (got.stripe_freq, got.stripe_tail, got.stripe_tail_len),
        (17.0, true, 900)
    );
    assert_eq!(
        (got.orbit_shape, got.shape_tail, got.shape_tail_len),
        (fractadyne_core::coloring::ShapeKind::Area, true, 900)
    );
    assert_eq!(got.trap, TrapType::Circle);
    assert_eq!(got.trap_place, s.trap_place, "the trap's placement is the trap's");
    assert_eq!((got.light_angle, got.light_height), (-1.25, 3.5));
    assert_eq!((got.glow_strength, got.glow_width), (0.15, 3.25));
    assert_eq!((got.lo, got.hi), (s.lo, s.hi));
}

#[test]
fn a_location_that_states_no_coloring_changes_nothing() {
    let s = scrambled();
    assert_eq!(load("", &s, false).0, s);
}

#[test]
fn a_left_out_setting_resets_only_under_the_parent_the_file_names() {
    let (s, d) = (scrambled(), ViewColoring::default());
    let (got, _) = load("method=stripe\n", &s, true);
    assert_eq!((got.stripe_freq, got.stripe_tail), (d.stripe_freq, false));
    assert_eq!(got.stripe_tail_len, 900, "the tail's length is the tail's, and the tail is off");
    assert_eq!(got.trap, TrapType::Circle, "the trap shape is not the stripe method's");
    assert!(!got.normalize_live, "normalization's guard is Smooth's");

    let (got, _) = load("method=stripe\nstripe_tail=1\n", &s, true);
    assert_eq!((got.stripe_tail, got.stripe_tail_len), (true, d.stripe_tail_len));

    let (got, _) = load("method=trap\n", &s, true);
    assert_eq!(got.trap, d.trap);
    // The point (F4) uses its center, which resets, and neither the turn nor the size.
    assert_eq!(got.trap_place.center, d.trap_place.center);
    assert_eq!((got.trap_place.rotation, got.trap_place.size), (25.0, 0.6), "the point uses neither");
    assert_eq!((got.normalize_fit, got.log_scale), (false, false), "the trap fits its own range");

    let (got, _) = load("light=1\nglow=1\npalette_mode=duotone\n", &s, true);
    assert_eq!((got.light_angle, got.light_height), (d.light_angle, d.light_height));
    assert_eq!((got.glow_strength, got.glow_width), (d.glow_strength, d.glow_width));
    assert_eq!((got.two_color, got.lo, got.hi), (TwoColor::Duotone, d.lo, d.hi));
}

#[test]
fn out_of_range_values_are_clamped_and_named() {
    let text = "method=stripe\nstripe_freq=99\nstripe_tail=1\nstripe_tail_len=2\n\
                light=1\nlight_height=0\nlight_angle=inf\nglow=1\nglow_strength=5\nglow_width=0\n\
                palette_mode=binary\npalette_lo=2,-1,0.5\n";
    let (got, clamped) = load(text, &scrambled(), true);
    assert_eq!(got.stripe_freq, 24.0);
    assert_eq!(got.stripe_tail_len, 4);
    assert_eq!(got.light_height, 0.2);
    assert_eq!(got.light_angle, -1.25, "a value that is not finite keeps the session's");
    assert_eq!((got.glow_strength, got.glow_width), (1.0, 0.15));
    assert_eq!(got.lo, [1.0, 0.0, 0.5]);
    for name in ["stripe density", "tail length", "relief", "light angle", "glow", "band width", "palette colors"] {
        assert!(clamped.contains(&name), "{name:?} not reported in {clamped:?}");
    }
}

#[test]
fn an_unknown_method_keeps_the_session_and_says_where() {
    let s = scrambled();
    let (got, clamped) = load("method=angle\nstripe_freq=9\n", &s, true);
    assert_eq!(got.method, s.method, "never a silent Smooth");
    assert_eq!(got.stripe_freq, 9.0, "what the file does say still applies");
    assert_eq!((got.trap, got.normalize_live, got.normalize_fit), (s.trap, s.normalize_live, s.normalize_fit));
    assert!(clamped.is_empty());
    // The reader reports it with its line.
    let (report, _) = crate::export::inspect_view_text("center_re=0\ncenter_im=0\ncycle=0.2\nmethod=angle\n");
    let said = report.problems.join("; ");
    assert!(
        said.contains("line 4") && said.contains("method needs one of smooth, stripe, triangle, trap, distance, fringe, decomposition"),
        "{said}"
    );
}

#[test]
fn every_key_is_known_typed_and_written() {
    for k in KEYS {
        assert!(crate::export::KNOWN_VIEW_KEYS.contains(k), "{k} is written but the reader would call it unknown");
        let (report, _) = crate::export::inspect_view_text(&format!("center_re=0\ncenter_im=0\n{k}=@\n"));
        assert!(
            report.problems.iter().any(|p| p.contains(&format!("{k} needs"))),
            "an unreadable {k} is not reported: {:?}",
            report.problems
        );
    }
    // And the list is what the writer writes: every key appears in some coloring, none outside it.
    let mut written: Vec<String> = variants()
        .iter()
        .flat_map(|v| v.lines().lines().map(|l| l.split_once('=').unwrap().0.to_string()).collect::<Vec<_>>())
        .collect();
    written.sort();
    written.dedup();
    let mut keys: Vec<String> = KEYS.iter().map(|k| k.to_string()).collect();
    keys.sort();
    assert_eq!(written, keys);
}

#[test]
fn the_lines_read_as_a_person_would_write_them() {
    let v = ViewColoring {
        method: ColorMethod::Stripe,
        stripe_freq: 9.5,
        stripe_tail: true,
        stripe_tail_len: 64,
        light: true,
        light_angle: 0.5,
        two_color: TwoColor::Binary,
        hi: [1.0, 0.75, 0.0],
        ..ViewColoring::default()
    };
    assert_eq!(
        v.lines(),
        "method=stripe\nstripe_freq=9.5\nstripe_tail=1\nstripe_tail_len=64\nlight=1\nlight_angle=0.5\n\
         palette_mode=binary\npalette_hi=1,0.75,0\n"
    );
}
