/// The checked-in TOURS.md must match what the schema generates — regenerate it with
/// `fractadyne --dump-tour-schema > TOURS.md` after editing `TOUR_SCHEMA`. (Line endings are
/// normalized so a CRLF working copy still matches the LF the generator emits.)
#[test]
fn tour_schema_doc_current() {
    let generated = super::tour_schema_markdown();
    let committed = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../TOURS.md")).replace("\r\n", "\n");
    assert_eq!(
        generated, committed,
        "TOURS.md is stale — run `fractadyne --dump-tour-schema > TOURS.md` to regenerate"
    );
}

/// The `[[keyframe]]` table's field names, from the schema `--script-schema` prints: what a
/// script is ABLE to set. A keyframe field that writes one of the viewer's own settings must also
/// be handed back when the tour ends, and the only way to keep that true as fields are added is to
/// check the two lists against each other.
fn keyframe_field_names() -> Vec<&'static str> {
    super::TOUR_SCHEMA
        .iter()
        .find(|t| t.toml == "[[keyframe]]")
        .map(|t| t.fields.iter().map(|f| f.name).collect())
        .unwrap_or_default()
}

/// Checklist step 84, "close the tour player: playback stops and normal interactive control
/// returns". A tour may drive the viewer's own settings, and `PlaybackRestore` is what hands
/// them back — so the invariant worth pinning is COMPLETENESS: every keyframe field that
/// writes a session setting must have somewhere to be restored from. Add a keyframe field
/// without adding it here and a played tour silently edits the viewer's session.
#[test]
fn stopping_playback_restores_interaction() {
    // Keyframe fields a script may set, split by what happens when the tour ends. The
    // "kept" list is not laziness: where the tour LEFT you is the view you keep exploring
    // from, and resetting it would throw away the thing the tour was showing you.
    // The wave traps' phases go back with the viewer's whole coloring, as the palette does, and so
    // does a keyframe's coloring (format 6).
    const RESTORED: &[&str] = &[
        "max_iter",
        "palette",
        "dual_split",
        "orbits",
        "minimap",
        "trap_phase",
        "interior_trap_phase",
        // The viewer's whole coloring goes back, its offset with it.
        "palette_offset",
        "coloring",
    ];
    const KEPT: &[&str] = &[
        "id",
        "t",
        "hold",
        "ease",
        "transition",
        "transition_secs",
        "fade_out_secs",
        "location",
        "re",
        "im",
        "zoom",
        "fractal",
        // A tour that shows a custom formula leaves you on it, as it leaves you on its family: its
        // values and its slice with it.
        "formula",
        "formula_params",
        "formula_slice",
        "julia",
        "dual",
        "julia_re",
        "julia_im",
        "orbit_re",
        "orbit_im",
        // Read only while a tour plays, as the point is: after it the overlay follows the cursor again.
        "orbit_steps",
        "orbit_count",
        "orbit_to",
        "orbit_style",
        "orbit_unbent",
        // An L-system tour leaves you on its system, as a formula tour leaves you on its formula.
        "lsystem",
        "order",
        "angle",
        "draw",
        // A tour with masses leaves you on them, as one with a formula leaves you on its values
        // (design/masses.md §15); one without them leaves you without.
        "masses",
        "masses_falloff",
        "masses_momentum",
        // And at the masses' motion where it left them (§18), held there.
        "masses_time",
        "masses_preset",
        // The mirrors and lenses ride on the masses (design/optics.md step 5): kept as they are.
        "elements",
        "elements_softness",
        // Read only while a tour plays: after it the window draws its own markers and grid again.
        "mass_markers",
        "mass_grid",
        // ...and the trails' look (design/masses.md §21): the window's own Trails settings are untouched.
        "mass_trails",
        "mass_trail_colors",
        "mass_trail_fade",
        "mass_trail_width",
        "mass_trail_comet",
        // Where the tour left the view, turned as it was there: the view you keep exploring from.
        "rotate",
        // The Julia pane where the tour framed it, as the camera is left where it went.
        "julia_view_re",
        "julia_view_im",
        "julia_view_zoom",
        "julia_view_rotate",
    ];
    let fields = keyframe_field_names();
    for f in &fields {
        assert!(
            RESTORED.contains(f) || KEPT.contains(f),
            "keyframe field {f:?} is neither restored when a tour ends nor listed as \
                 deliberately kept — decide which, or a tour silently edits the session"
        );
    }
    for f in RESTORED {
        assert!(
            fields.contains(f),
            "{f:?} is restored but is no longer a keyframe field"
        );
    }
    // And the record itself carries a slot for each restored field. The palette is held as the
    // viewer's whole coloring (coloring plan B4): a keyframe's palette, a palette morph's gradient
    // and `[render.coloring]` all go back with it.
    let coloring = fractadyne_state::ColoringSpec { palette_idx: 3, use_custom_palette: true, ..Default::default() };
    let r = crate::scripting::PlaybackRestore {
        max_iter: 12_345,
        auto_iter: false,
        coloring: coloring.clone(),
        minimap: true,
        show_orbits: true,
        dual_split: 0.34,
    };
    assert_eq!(r.max_iter, 12_345);
    assert_eq!(r.coloring, coloring);
    assert!((r.dual_split - 0.34).abs() < 1.0e-6);
}
