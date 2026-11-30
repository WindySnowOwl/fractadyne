use super::*;

/// ⛔Coloring plan A4: turning on Stripe's "Tail only" over a settled view left the frame exactly
/// as it was (`--uitest` stripe-tail-redraws: the toggled frame matched the tail-off frame pixel
/// for pixel), because the key a frame re-iterates on had no tail fields. The tail and its length
/// change what the iteration accumulates, so each must change the key.
#[test]
fn the_stripe_tail_changes_the_iteration_key() {
    let params = |tail: bool, len: u32| MandelbrotParams {
        color_method: fractadyne_core::coloring::ColorMethod::Stripe.gpu_id(),
        stripe_tail: tail,
        stripe_tail_len: len,
        ..MandelbrotParams::default()
    };
    let key = |p: MandelbrotParams| p.iter_key([64, 64], 0, 0);
    assert!(key(params(false, 16)) == key(params(false, 16)), "the same settings must give the same key");
    assert!(key(params(false, 16)) != key(params(true, 16)), "turning the tail on must re-iterate");
    assert!(key(params(true, 16)) != key(params(true, 4)), "a new tail length must re-iterate");
}

/// A custom formula's values are read from the uniform, so a new one is the same module
/// (`CustomShader::key`): the frame's key must go by the picture, or the old frame would stay.
#[test]
fn another_value_of_a_custom_formulas_parameter_changes_the_iteration_key() {
    let formula = fractadyne_core::ir::parse::parse("z = z^2 + p1*c").unwrap();
    let a = custom::build(&formula, &[(0.5, 0.0)]).unwrap();
    let b = a.with_params(&[(0.5, 1.0e-9)]).unwrap();
    let key = |c: Option<&custom::CustomShader>| MandelbrotParams { custom: c.cloned().map(Arc::new), ..MandelbrotParams::default() }.iter_key([64, 64], 0, 0);
    assert_eq!(a.key, b.key, "the control: one module");
    assert!(key(Some(&a)) == key(Some(&a.clone())), "the same values must give the same key");
    assert!(key(Some(&a)) != key(Some(&b)), "another value must re-iterate");
    assert!(key(None) != key(Some(&a)));
}

/// B2: the key holds what the iteration accumulates, not the method on screen. Smooth and
/// Distance accumulate nothing, so switching between them only recolors; a statistic's parameter
/// (stripe frequency and tail, trap shape) counts only while that statistic is accumulated.
#[test]
fn the_key_holds_what_is_accumulated_not_what_is_shown() {
    use fractadyne_core::coloring::{ColorMethod, Stat, StatSet, TrapType};
    let params = |m: ColorMethod, orbit_stats: StatSet, freq: f32, trap: TrapType| MandelbrotParams {
        color_method: m.gpu_id(),
        orbit_stats,
        stripe_freq: freq,
        trap_type: trap.gpu_id(),
        ..MandelbrotParams::default()
    };
    let key = |p: MandelbrotParams| p.iter_key([64, 64], 0, 0);
    let (none, point) = (StatSet::NONE, TrapType::Point);
    assert!(key(params(ColorMethod::Smooth, none, 1.0, point)) == key(params(ColorMethod::Distance, none, 1.0, point)));
    // A method that reads a statistic still re-iterates: it accumulates it.
    for m in [ColorMethod::Stripe, ColorMethod::TriangleIneq, ColorMethod::OrbitTrap, ColorMethod::Decomposition] {
        assert!(key(params(ColorMethod::Smooth, none, 1.0, point)) != key(params(m, none, 1.0, point)), "{m:?}");
        // …unless the Smooth frame accumulated it already.
        assert!(key(params(ColorMethod::Smooth, m.orbit_stats(), 1.0, point)) == key(params(m, none, 1.0, point)), "{m:?}");
    }
    // Parameters of a statistic not accumulated change nothing; accumulated, they re-iterate.
    let smooth = |freq, trap| key(params(ColorMethod::Smooth, none, freq, trap));
    assert!(smooth(1.0, point) == smooth(5.0, TrapType::Cross));
    let stripe = |freq| key(params(ColorMethod::Smooth, StatSet::of(Stat::Stripe), freq, point));
    assert!(stripe(1.0) != stripe(5.0));
    let trap = |t| key(params(ColorMethod::Smooth, StatSet::of(Stat::Trap), 1.0, t));
    assert!(trap(TrapType::Point) != trap(TrapType::Cross));
    let tail = |on: bool| {
        key(MandelbrotParams { stripe_tail: on, stripe_tail_len: 16, ..params(ColorMethod::Smooth, none, 1.0, point) })
    };
    assert!(tail(false) == tail(true), "the stripe tail counts only with the stripe accumulated");
    // The trap's placement (F4) likewise: a moved trap re-iterates a frame that accumulates the
    // trap, and changes nothing for one that does not.
    let moved = fractadyne_core::coloring::TrapPlace { center: [0.25, 0.0], rotation: 0.0, size: 1.0, phase: 0.0, ..fractadyne_core::coloring::TrapPlace::DEFAULT };
    let placed = |stats, place| {
        key(MandelbrotParams { trap_place: place, ..params(ColorMethod::Smooth, stats, 1.0, point) })
    };
    let at_origin = fractadyne_core::coloring::TrapPlace::DEFAULT;
    assert!(placed(StatSet::of(Stat::Trap), at_origin) != placed(StatSet::of(Stat::Trap), moved));
    assert!(placed(none, at_origin) == placed(none, moved), "the placement counts only with the trap accumulated");
    // The inside's own trap likewise.
    let inside = |stats, t: Option<(TrapType, fractadyne_core::coloring::TrapPlace)>| {
        key(MandelbrotParams { trap_in: t, ..params(ColorMethod::Smooth, stats, 1.0, point) })
    };
    let circle = Some((TrapType::Circle, at_origin));
    assert!(inside(StatSet::of(Stat::Trap), None) != inside(StatSet::of(Stat::Trap), circle));
    assert!(inside(none, None) == inside(none, circle), "the inside's trap counts only with the trap accumulated");
}
