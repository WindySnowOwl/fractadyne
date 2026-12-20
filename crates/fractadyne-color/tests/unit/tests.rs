use super::*;

/// Each packed slot is `[r, g, b, pos]` — the order the GPU uniform expects.
#[test]
fn packed_slot_is_rgb_then_pos() {
    let p = Palette { id: "t", name: "t", stops: &[(0.0, [0.1, 0.2, 0.3]), (1.0, [0.4, 0.5, 0.6])] };
    let (out, n) = p.packed();
    assert_eq!(n, 2);
    assert_eq!(out[0], [0.1, 0.2, 0.3, 0.0]);
    assert_eq!(out[1], [0.4, 0.5, 0.6, 1.0]);
}

/// Unused trailing slots repeat the last real stop (so the shader's `stop_count` bound and the
/// padded array agree — reading past `n` still yields the terminal color, never garbage).
#[test]
fn trailing_slots_repeat_last_stop() {
    let p = Palette { id: "t", name: "t", stops: &[(0.0, [0.0; 3]), (0.5, [1.0; 3]), (1.0, [0.2; 3])] };
    let (out, n) = p.packed();
    assert_eq!(n, 3);
    assert_eq!(out[2], [0.2, 0.2, 0.2, 1.0]);
    for slot in &out[n as usize..] {
        assert_eq!(*slot, out[2]);
    }
}

/// The shapes people actually paste, all accepted.
#[test]
fn palette_text_accepts_common_shapes() {
    // CSS-ish hex list on one line.
    let c = parse_palette_text("#ff0000, #00ff00, #0000ff").unwrap();
    assert_eq!(c.len(), 3);
    // Pure red in sRGB is pure red in linear; the green/blue channels stay at zero.
    assert!((c[0][0] - 1.0).abs() < 1e-6 && c[0][1] == 0.0 && c[0][2] == 0.0);
    // Bare hex, one per line, mixed case.
    assert_eq!(parse_palette_text("ff0000\n00FF00\n").unwrap().len(), 2);
    // 3-digit shorthand: #f00 == #ff0000.
    assert_eq!(parse_palette_text("#f00").unwrap()[0], c[0]);
    // Fractint / KF .map triples, with a trailing comment line.
    let m = parse_palette_text("255 0 0\n0 255 0\n; a comment\n").unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[0], c[0]);
    // Several triples on one line.
    assert_eq!(parse_palette_text("255 0 0 0 255 0").unwrap().len(), 2);
}

/// ⭐⭐**A pasted color must render as the color that was pasted.** Stops are DISPLAY-referred
/// — the shader writes them straight into a non-sRGB framebuffer — so `#808080` is the stop
/// 128/255, NOT its linear decode.
///
/// This test previously asserted the opposite (0.2159, the sRGB→linear value) and so pinned a
/// real bug in place: measured end to end through `--render`, a uniform palette at 0.2159
/// rendered as **#373737**, while the control at 0.502 rendered as **#808080**. Every imported
/// palette was one sRGB decode too dark; the presets escaped it only because they were authored
/// by eye against the live view. See `srgb8_to_stop` and `design/palette-import.md`.
#[test]
fn palette_text_is_display_referred_not_linear() {
    let c = parse_palette_text("#808080").unwrap();
    assert!((c[0][0] - 128.0 / 255.0).abs() < 1e-6, "got {}", c[0][0]);
    // The value that used to be produced, named so the regression is unmistakable.
    assert!((c[0][0] - 0.2159).abs() > 0.2, "regressed to the linear decode: {}", c[0][0]);
    // A 0-255 triple must land on exactly the same stop as the equivalent hex.
    assert_eq!(parse_palette_text("128 128 128").unwrap()[0], c[0]);
}

/// ⭐⭐**A `.map` triple must not be read as three hex shorthands.** `168 168 168` is a real line
/// in Fractint's `default.map`, and each token is also three valid hex digits — so the
/// "hex tokens win" rule turned it into THREE `#114488` colors. Every `.map` line whose values
/// all land in 100–255 was silently mis-imported, in the format this parser advertises support
/// for. These are the exact grays and whites out of `default.map`.
#[test]
fn map_triples_beat_bare_hex_shorthand() {
    for (line, want) in [
        ("168 168 168", 168.0 / 255.0),
        ("128 128 128", 128.0 / 255.0),
        ("252 252 252", 252.0 / 255.0), // Fractint's white: 6-bit 63 x4, not 255
    ] {
        let c = parse_palette_text(line).unwrap();
        assert_eq!(c.len(), 1, "{line:?} produced {} colors, not one", c.len());
        for (ch, &v) in c[0].iter().enumerate() {
            assert!((v - want).abs() < 1e-6, "{line:?} ch{ch} = {v}");
        }
    }
    // A whole run of .map lines still yields one color per line.
    let m = parse_palette_text("168 168 168\n84 84 252\n252 252 252\n").unwrap();
    assert_eq!(m.len(), 3);
    // …while shorthand that CANNOT be a decimal triple keeps the hex reading.
    assert_eq!(parse_palette_text("f80").unwrap()[0], parse_palette_text("#ff8800").unwrap()[0]);
    assert_eq!(parse_palette_text("128").unwrap().len(), 1); // lone token: still hex shorthand
    assert!((parse_palette_text("128").unwrap()[0][0] - 17.0 / 255.0).abs() < 1e-6);
}

/// Malformed input is rejected with a reason rather than silently half-imported.
#[test]
fn palette_text_rejects_junk() {
    assert!(parse_palette_text("").is_err());
    assert!(parse_palette_text("hello there").is_err());
    assert!(parse_palette_text("300 0 0").is_err()); // out of 0-255 range
    assert!(parse_palette_text("#ff0000 nonsense").is_err()); // half-parsed line
    assert!(parse_palette_text("255 0").is_err()); // incomplete triple
}

/// Down-sampling keeps the ends and spans the middle, so a 256-entry .map keeps its shape
/// instead of importing only its dark end.
#[test]
fn resample_keeps_endpoints() {
    let src: Vec<[f32; 3]> = (0..256).map(|i| [i as f32 / 255.0; 3]).collect();
    let out = resample_colors(&src, MAX_STOPS);
    assert_eq!(out.len(), MAX_STOPS);
    assert_eq!(out[0], src[0]);
    assert_eq!(out[MAX_STOPS - 1], src[255]);
    // Monotonic: evenly spaced samples of a ramp stay a ramp.
    assert!(out.windows(2).all(|w| w[0][0] < w[1][0]));
    // Short lists pass through untouched.
    assert_eq!(resample_colors(&src[..3], MAX_STOPS).len(), 3);
}

/// A single-stop palette fills every slot with that stop (count 1, no out-of-bounds).
#[test]
fn single_stop_fills_all_slots() {
    let p = Palette { id: "t", name: "t", stops: &[(0.3, [0.7, 0.8, 0.9])] };
    let (out, n) = p.packed();
    assert_eq!(n, 1);
    assert!(out.iter().all(|s| *s == [0.7, 0.8, 0.9, 0.3]));
}

/// More stops than the GPU carries: the count saturates at `MAX_STOPS` and the first
/// `MAX_STOPS` stops are kept (no panic, no overflow).
#[test]
fn count_clamps_to_max_stops() {
    let p = Palette {
        id: "t",
        name: "t",
        stops: &[
            (0.0, [0.0; 3]), (0.1, [1.0; 3]), (0.2, [2.0; 3]), (0.3, [3.0; 3]),
            (0.4, [4.0; 3]), (0.5, [5.0; 3]), (0.6, [6.0; 3]), (0.7, [7.0; 3]),
            (0.8, [8.0; 3]), (0.9, [9.0; 3]), (1.0, [10.0; 3]),
        ],
    };
    let (out, n) = p.packed();
    assert_eq!(n as usize, MAX_STOPS);
    assert_eq!(out[MAX_STOPS - 1], [7.0, 7.0, 7.0, 0.7]);
}

/// A preset short enough for the packed form packs exactly; a longer one (a banded preset needs
/// two stops per edge) is no longer held to it — nothing but the tests packs a preset.
#[test]
fn presets_pack_within_bounds() {
    for p in PRESETS.iter().filter(|p| p.stops.len() <= MAX_STOPS) {
        let (out, n) = p.packed();
        assert_eq!(n as usize, p.stops.len(), "{}: a short preset packs every stop", p.name);
        let (pos, c) = p.stops[0];
        assert_eq!(out[0], [c[0], c[1], c[2], pos], "{}: first slot", p.name);
    }
}

/// Every shipped preset is a ring the app can draw and the gradient editor can open: it starts at
/// 0 and ends at 1 with positions ascending, two stops at most share a position (a hard edge), its
/// colors are display values in 0..1, it fits the editor (32 stops, `EDITOR_MAX_STOPS` in the
/// app), its name is its own, and it loops: a smooth preset ends on the color it starts with (a
/// mismatched pair is a hard seam every palette cycle), a banded one meets the seam at a hard edge
/// between two flat bands, like each of its other edges.
#[test]
fn presets_are_well_formed_rings() {
    let mut names = std::collections::HashSet::new();
    for p in PRESETS {
        let s = p.stops;
        assert!(names.insert(p.name), "{}: two presets share a name", p.name);
        assert!(!p.name.trim().is_empty() && p.name.trim() == p.name, "{:?}: name", p.name);
        assert!((2..=32).contains(&s.len()), "{}: {} stops", p.name, s.len());
        assert_eq!(s[0].0, 0.0, "{}: starts at 0", p.name);
        assert_eq!(s[s.len() - 1].0, 1.0, "{}: ends at 1", p.name);
        for w in s.windows(2) {
            assert!(w[1].0 >= w[0].0, "{}: positions descend at {}", p.name, w[1].0);
        }
        for w in s.windows(3) {
            assert!(!(w[0].0 == w[1].0 && w[1].0 == w[2].0), "{}: three stops at {}", p.name, w[0].0);
        }
        for (pos, c) in s {
            assert!(c.iter().all(|v| (0.0..=1.0).contains(v)), "{}: color at {pos} outside 0..1", p.name);
        }
        let seamless = s[0].1 == s[s.len() - 1].1;
        let banded_seam = s[0].1 == s[1].1 && s[s.len() - 1].1 == s[s.len() - 2].1;
        assert!(seamless || banded_seam, "{}: a smooth preset must end on the color it starts with", p.name);
    }
}

/// ⛔**A number an older build saved opens the palette it always did.** Files and sessions from
/// before ids name a preset by its old position; [`LEGACY_PRESET_ORDER`] keeps each number on its
/// palette whatever order [`PRESETS`] is in now. Pinned by NAME, so a renamed id or a reordered
/// table shows here as the palette that number would now open.
#[test]
fn legacy_numbers_keep_their_palettes() {
    const BY_NUMBER: &[&str] = &[
        "Ember", "Ice", "Nebula", "Grayscale", "Four Seasons", "Royalty", "Rave", "Emerald Isle",
        "Seventies", "Eighties", "Mondrian", "Dragon Scales", "Machine Age", "Bronze Age", "Unity",
        "Spice", "Veggies", "Mosaic", "Coral Reef", "Aurora", "Desert", "Candy", "Blueprint", "Sepia",
        "Thermal", "Stained Glass", "Noir", "Cherry Blossom", "Black Opal", "Lavender Fields",
        "Lunar New Year", "Valentine's Day", "Mardi Gras", "Holi", "Nowruz", "Eid al-Fitr", "Easter",
        "Vesak", "Midsummer", "Matariki", "Mid-Autumn", "Meskel", "Halloween", "Day of the Dead",
        "Diwali", "Thanksgiving", "Hanukkah", "Christmas", "Kwanzaa", "New Year's Eve",
    ];
    assert_eq!(LEGACY_PRESET_ORDER.len(), BY_NUMBER.len(), "the legacy table never grows or shrinks");
    for (n, want) in BY_NUMBER.iter().enumerate() {
        let i = preset_by_legacy_number(n).unwrap_or_else(|| panic!("number {n} opens no palette"));
        assert_eq!(PRESETS[i].name, *want, "number {n}");
        assert_eq!(legacy_number_of(i), Some(n), "{want} writes its number back");
    }
    assert_eq!(preset_by_legacy_number(BY_NUMBER.len()), None, "past the table is no palette");
}

/// Every id is unique, shaped to survive a view file's Latin-1 `key=value` line and a PNG text
/// chunk (lowercase ASCII letters, digits, single hyphens), and cannot be mistaken for another
/// preset's display name — `preset_by_spec` tries ids before names.
#[test]
fn preset_ids_are_unique_and_plain() {
    let mut seen = std::collections::HashSet::new();
    for p in PRESETS {
        assert!(seen.insert(p.id), "{}: two presets share the id", p.id);
        assert!(!p.id.is_empty() && p.id.len() <= 40, "{:?}: length", p.id);
        assert!(p.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{:?}: characters", p.id);
        assert!(!p.id.starts_with('-') && !p.id.ends_with('-') && !p.id.contains("--"), "{:?}: hyphens", p.id);
        assert!(p.id.parse::<usize>().is_err(), "{:?}: an id that is a number reads as an old file's number", p.id);
        for q in PRESETS {
            assert!(std::ptr::eq(p, q) || !q.name.eq_ignore_ascii_case(p.id), "{}'s id is {}'s name", p.name, q.name);
        }
    }
    for id in LEGACY_PRESET_ORDER {
        assert!(preset_by_id(id).is_some(), "{id}: an old number points at a palette that is gone");
    }
}

/// `--palette` and a tour's `palette =` take an id, a display name or an older build's number, in
/// any ASCII case, and nothing else.
#[test]
fn a_preset_is_found_by_id_name_or_number() {
    let want = preset_by_id("lunar-new-year").expect("lunar-new-year");
    for spec in ["lunar-new-year", "LUNAR-NEW-YEAR", "Lunar New Year", " lunar new year ", "30"] {
        assert_eq!(preset_by_spec(spec), Some(want), "{spec:?}");
    }
    assert_eq!(preset_by_spec("valentines-day").map(|i| PRESETS[i].name), Some("Valentine's Day"));
    assert_eq!(preset_by_spec("Valentine's Day").map(|i| PRESETS[i].id), Some("valentines-day"));
    for spec in ["", "999", "-1", "lunar", "no-such-palette"] {
        assert_eq!(preset_by_spec(spec), None, "{spec:?}");
    }
}

/// The holiday block the palette lists put under its own heading is the twenty holiday palettes,
/// Lunar New Year to New Year's Eve, and lies inside [`PRESETS`].
#[test]
fn the_holiday_block_holds_the_holiday_palettes() {
    let r = HOLIDAY_PRESETS;
    assert!(r.start < r.end && r.end <= PRESETS.len(), "{r:?} is outside the {} presets", PRESETS.len());
    assert_eq!(PRESETS[r.start].name, "Lunar New Year");
    assert_eq!(PRESETS[r.end - 1].name, "New Year's Eve");
    assert_eq!(r.len(), 20);
}

/// The collections the palette lists put under headings run back to back from the end of the
/// first thirty-one presets (Dawn Meadow the last of them) to the end of [`PRESETS`], twenty
/// palettes each, first and last pinned by name, and each is found where it starts (where a list
/// puts its heading) and nowhere else.
#[test]
fn the_collections_run_back_to_back_to_the_end() {
    const ENDS: &[(PresetGroup, &str, &str)] = &[
        (PresetGroup::Holidays, "Lunar New Year", "New Year's Eve"),
        (PresetGroup::Minerals, "Amethyst", "Pyrite"),
        (PresetGroup::Plants, "Sunflower", "Lichen"),
        (PresetGroup::Animals, "Peacock", "Scarab"),
        (PresetGroup::Food, "Coffee", "Bubble Tea"),
        (PresetGroup::Painters, "Botticelli", "Torres-García"),
        (PresetGroup::Biomes, "Rainforest", "Cave"),
        (PresetGroup::Places, "Paris", "St. Basil's"),
    ];
    assert_eq!(PRESET_GROUPS.len(), ENDS.len());
    assert_eq!(PRESETS[30].id, "dawn-meadow", "the last palette before the first heading");
    let mut next = 31;
    for ((g, r), (want, first, last)) in PRESET_GROUPS.iter().zip(ENDS) {
        assert_eq!(g, want);
        assert_eq!(r.start, next, "{g:?} starts where the one before ends");
        assert_eq!(r.len(), 20, "{g:?}");
        assert_eq!(PRESETS[r.start].name, *first, "{g:?}");
        assert_eq!(PRESETS[r.end - 1].name, *last, "{g:?}");
        assert_eq!(preset_group_starting_at(r.start), Some(*want), "a heading before {first}");
        next = r.end;
    }
    assert_eq!(next, PRESETS.len(), "the last collection ends the list");
    let headings = (0..=PRESETS.len()).filter(|&i| preset_group_starting_at(i).is_some()).count();
    assert_eq!(headings, ENDS.len(), "a heading at each collection's start and nowhere else");
    assert_eq!(HOLIDAY_PRESETS, PRESET_GROUPS[0].1, "the holiday block is the first collection");
}

// ---------------------------------------------------------------- line-ending hygiene

/// ⭐⭐**A palette file must parse the same whatever wrote its line endings.** `str::lines()` does
/// not treat a lone `\r` as a terminator, so before the hygiene layer a classic-Mac `.map` — and
/// there are plenty in the archives these palettes come from — arrived as ONE line and parsed as
/// zero colors, reported as "no colors found" for a file that was completely fine.
#[test]
fn every_importer_handles_cr_crlf_and_lf() {
    let map_unix = "  0   0   0\n255 128  64\n 12  34  56\n";
    let ggr_unix = "GIMP Gradient\nName: t\n1\n0.0 0.5 1.0 0 0 0 1 1 1 1 1 0 0\n";

    // ⚠Typed as fn pointers: an array of closures with different bodies is an array of different
    // TYPES, which is a compile error rather than the obvious-looking table it reads as.
    let cases: [(&str, fn(&str) -> String); 4] = [
        ("unix", |s| s.to_string()),
        ("dos", |s| s.replace('\n', "\r\n")),
        ("classic mac", |s| s.replace('\n', "\r")),
        ("mixed", |s| s.replacen('\n', "\r\n", 1)),
    ];
    for (name, transform) in cases {
        let m = crate::import::parse_map(&transform(map_unix))
            .unwrap_or_else(|e| panic!("{name} .map failed: {e}"));
        assert_eq!(m.colors.len(), 3, "{name} .map lost lines");

        let g = crate::import::parse_ggr(&transform(ggr_unix))
            .unwrap_or_else(|e| panic!("{name} .ggr failed: {e}"));
        assert_eq!(g.segments.len(), 1, "{name} .ggr lost segments");

        let p = crate::parse_palette_text(&transform(map_unix))
            .unwrap_or_else(|e| panic!("{name} palette text failed: {e}"));
        assert_eq!(p.len(), 3, "{name} palette text lost lines");
    }
}

/// ⚠And the paste repairs reach the importers too — a palette copied out of a web page arrives
/// with the hyphens and quotes a browser or word processor substituted.
#[test]
fn a_pasted_palette_survives_smart_punctuation() {
    // A no-break space between columns is what a copy out of an HTML table looks like.
    let pasted = "\u{FEFF}  0\u{00A0}  0   0\n255 128  64\n";
    let m = crate::import::parse_map(pasted).expect("a pasted .map must still parse");
    assert_eq!(m.colors.len(), 2);
    assert_eq!(m.colors[1], [1.0, 128.0 / 255.0, 64.0 / 255.0]);
}
