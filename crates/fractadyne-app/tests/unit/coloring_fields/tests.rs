use super::*;

/// The spec's fields as a JSON object: what a field is called and holds, for comparing two specs
/// field by field without listing them.
fn fields_of(s: &ColoringSpec) -> serde_json::Map<String, serde_json::Value> {
    match serde_json::to_value(s).expect("a spec serializes") {
        serde_json::Value::Object(m) => m,
        v => panic!("a spec is not an object: {v}"),
    }
}

/// The spec fields that differ between `a` and `b`.
fn changed(a: &ColoringSpec, b: &ColoringSpec) -> Vec<String> {
    let (a, b) = (fields_of(a), fields_of(b));
    a.keys().filter(|k| a.get(*k) != b.get(*k)).cloned().collect()
}

/// A value for `f` other than the default's, as a view would write it.
fn other_value(f: &Field) -> &'static str {
    match f.access {
        Access::Flag(get, _) => {
            if get(&ColoringSpec::default()) {
                "0"
            } else {
                "1"
            }
        }
        // 2.5 clamps to the edge strength's default, 1.
        Access::Real(..) if f.key == "edge_strength" => "0.5",
        // ...as it does the statistic layer's opacity (E3).
        Access::Real(..) if f.key == "stat_layer_opacity" => "0.5",
        // ...and the gloss's amount (E5).
        Access::Real(..) if f.key == "stat_gloss_amount" => "0.5",
        // ...and the period's shading strength (D3), whose default is the top of its range.
        Access::Real(..) if f.key == "interior_period_strength" => "0.5",
        Access::Real(..) => "2.5",
        Access::Count(..) => "77",
        Access::Choice(..) => match f.key {
            "method" => "stripe",
            "trap" => "circle",
            "interior_trap" => "cross",
            "palette_mode" => "binary",
            "interior" => "trap",
            "interior_palette" => "ember",
            "transfer" => "sqrt",
            "wrap" => "mirror",
            "edge_curve" => "smooth",
            "band_texture" => "stripe",
            "stat_layer" => "triangle",
            "stat_layer_blend" => "screen",
            "stat_bump" => "stripe",
            "stat_gloss" => "triangle",
            "interior_period_shade" => "trap",
            "orbit_shape" => "area",
            "trap_wave" | "interior_trap_wave" => "running",
            "trap_edges" | "interior_trap_edges" => "in-turn",
            "trap_drum" | "interior_trap_drum" => "square",
            k => panic!("no other value for the choice {k}"),
        },
        Access::Rgb(..) => "0.25,0.5,0.75",
    }
}

/// The spec fields a view does not carry through the table: `export.rs` writes and reads them under
/// its older keys (`palette`/`palette_id`, `cycle`, `iter_div`, `offset`, `palette_custom`) and, for
/// a coloring hook, under `coloring_hook=` and `coloring_hook_params=` (format 5: the hook's text
/// is built before it is accepted, which a table row cannot do).
const CARRIED_ELSEWHERE: &[&str] = &[
    "palette_idx",
    "palette_id",
    "cycle",
    "iter_div",
    "offset",
    "custom_palette",
    "custom_palette_flat",
    "custom_segments",
    "use_custom_palette",
    "coloring_hook",
    "coloring_hook_params",
    // The trap's outline: its own lines (`trap_outline::outline_view_lines`).
    "trap_outline",
    "trap_outline_name",
];

/// ⭐**Every coloring setting the session saves is accounted for in a view** (coloring plan B4): it
/// has a row in the table, or it is one of the older keys `export.rs` carries. A field added to
/// [`ColoringSpec`] without either fails here, so a setting cannot be saved in the session and sent
/// to a farm yet silently left out of a `.fdn`, a bookmark or a Share text.
#[test]
fn every_spec_field_has_a_row_or_is_carried_elsewhere() {
    let d = ColoringSpec::default();
    let mut covered: Vec<String> = CARRIED_ELSEWHERE.iter().map(|s| s.to_string()).collect();
    for f in &FIELDS {
        // A choice tries each of its values (Duotone and Binary set different switches).
        let values: Vec<&str> = match f.access {
            Access::Choice(_, _, choices) => choices(),
            _ => vec![other_value(f)],
        };
        let mut touched: Vec<String> = Vec::new();
        for v in values {
            let mut s = d.clone();
            assert!(f.access.read(v, f.name, &mut s, &mut Vec::new()), "{} did not read {v:?}", f.key);
            touched.extend(changed(&d, &s));
        }
        touched.sort();
        touched.dedup();
        assert!(!touched.is_empty(), "{} changed no spec field", f.key);
        for t in touched {
            assert!(!covered.contains(&t), "{t} is set by two rows ({})", f.key);
            covered.push(t);
        }
    }
    covered.sort();
    covered.dedup();
    let mut all: Vec<String> = fields_of(&d).keys().cloned().collect();
    all.sort();
    assert_eq!(covered, all, "a coloring field has no view row and is not carried elsewhere");
}

/// A row's parents exist and come before it, which the reader relies on (it decides a row's reset
/// from the rows it has already read); the keys are unique.
#[test]
fn parents_come_first_and_keys_are_unique() {
    for (i, f) in FIELDS.iter().enumerate() {
        assert!(!FIELDS[..i].iter().any(|g| g.key == f.key), "{} twice", f.key);
        for p in f.parents {
            assert!(FIELDS[..i].iter().any(|g| g.key == *p), "{}'s parent {p} is not before it", f.key);
        }
    }
    assert_eq!(KEYS.len(), FIELDS.len());
    assert!(KEYS.iter().zip(&FIELDS).all(|(k, f)| *k == f.key));
}

/// The default coloring writes nothing (an ordinary view's metadata is what it was before these
/// keys existed), and each row written reads back to the same value onto a different coloring.
#[test]
fn the_default_writes_nothing_and_each_row_reads_back() {
    assert_eq!(view_lines(&ColoringSpec::default()), "");
    // Every row at once, with what each hangs off switched on.
    let mut s = ColoringSpec::default();
    for k in ["method=stripe", "stripe_tail=1", "interior=trap", "light=1", "glow=1", "palette_mode=duotone"] {
        let (key, v) = k.split_once('=').unwrap();
        let f = FIELDS.iter().find(|f| f.key == key).unwrap();
        assert!(f.access.read(v, f.name, &mut s, &mut Vec::new()));
    }
    for f in &FIELDS {
        if f.parents.is_empty() {
            continue;
        }
        assert!(f.access.read(other_value(f), f.name, &mut s, &mut Vec::new()), "{}", f.key);
    }
    let text = view_lines(&s);
    let lines: std::collections::HashMap<String, String> =
        text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut back = ColoringSpec { light: false, de: false, use_duotone: false, ..ColoringSpec::default() };
    let mut clamped = Vec::new();
    apply_view(&mut back, &|k| lines.get(k).cloned(), true, &mut clamped);
    assert!(clamped.is_empty(), "{clamped:?}");
    for f in &FIELDS {
        if (f.shows)(&s) {
            assert!(!f.access.differs(&s, &back), "{} did not read back ({text})", f.key);
        }
    }
}

/// The trap method draws the outside by its trap whatever colors the inside, so a view keeps the
/// trap's shape and place with every inside, and reads them back (found 2026-11-25: with the
/// inside Solid, `trap` and its placement were left out, and the view reopened on the session's
/// trap).
#[test]
fn the_trap_method_keeps_its_trap_with_any_inside() {
    for inside in crate::InteriorMode::ALL {
        let s = ColoringSpec {
            color_method: "trap".into(),
            interior: inside.key().into(),
            trap_type: "star".into(),
            trap_x: 0.25,
            trap_rotation: 30.0,
            trap_size: 1.5,
            ..Default::default()
        };
        let lines = view_lines(&s);
        for want in ["trap=star", "trap_x=0.25", "trap_rotation=30", "trap_size=1.5"] {
            assert!(lines.lines().any(|l| l == want), "inside {inside:?}: {want} missing from {lines:?}");
        }
        // Read back onto a session with another trap: the view's.
        let get = |k: &str| lines.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')).map(str::to_string));
        let mut got = ColoringSpec { trap_type: "cross".into(), trap_x: -1.0, ..Default::default() };
        apply_view(&mut got, &get, true, &mut Vec::new());
        assert_eq!((got.trap_type.as_str(), got.trap_x, got.trap_rotation, got.trap_size), ("star", 0.25, 30.0, 1.5), "inside {inside:?}");
    }
    // The sine wave's phase too (merged with the phase, 2026-11-25).
    let sine = ColoringSpec { color_method: "trap".into(), interior: "solid".into(), trap_type: "sine".into(), trap_phase: 60.0, ..Default::default() };
    assert!(view_lines(&sine).lines().any(|l| l == "trap_phase=60"), "{}", view_lines(&sine));
    // Another method with the inside not the trap draws no trap: none written.
    let smooth = ColoringSpec { color_method: "smooth".into(), trap_type: "star".into(), ..Default::default() };
    assert!(!view_lines(&smooth).contains("trap="), "{}", view_lines(&smooth));
}

/// A stored choice key this build does not know is named for the session's partial-load report
/// (CORE-10, 2026-12-19); a known key and an empty one (none, where a field allows it) are not.
#[test]
fn an_unknown_choice_key_is_named_and_a_known_or_empty_one_is_not() {
    let mut s = ColoringSpec::default();
    assert!(unknown_choices(&s).is_empty(), "{:?}", unknown_choices(&s));
    s.trap_type = "poitn".into();
    s.color_method = "smoth".into();
    s.band_texture = String::new();
    let u = unknown_choices(&s);
    assert_eq!(u.len(), 2, "{u:?}");
    // Named by the field table's keys, the view file's (`method`, `trap`), not the struct's.
    assert!(u.contains(&"coloring.method (unknown value \"smoth\")".to_string()), "{u:?}");
    assert!(u.contains(&"coloring.trap (unknown value \"poitn\")".to_string()), "{u:?}");
}
