//! The command palette (design/command-palette.md, stage A1): its matching and ranking, the recent
//! list, the list of commands against the menu bar's own source (the drift guard), and its keys,
//! driven through a bare `egui::Context` as the formula editor's tests drive theirs.

use super::*;
use std::collections::HashSet;

fn entry(id: &str, name: &str, kind: Kind) -> Entry {
    Entry {
        id: id.into(),
        kind,
        name: name.into(),
        english: String::new(),
        hint: String::new(),
        place: String::new(),
        keys: "",
        state: None,
        unavailable: None,
        action: Action::Help(0),
    }
}

fn ids<'a>(es: &'a [Entry], order: &[usize]) -> Vec<&'a str> {
    order.iter().map(|&i| es[i].id.as_str()).collect()
}

// ---- matching ----------------------------------------------------------------------------------

#[test]
fn folding_drops_case_and_the_accents_of_the_apps_languages() {
    assert_eq!(fold("Lumière"), "lumiere");
    assert_eq!(fold("Größe"), "grosse");
    assert_eq!(fold("Zażółć"), "zazolc");
    assert_eq!(fold("Işık"), "isik");
    // Turkish capital İ lowercases to i and a combining dot: the dot goes.
    assert_eq!(fold("İstanbul"), "istanbul");
    assert_eq!(fold("Export image…"), "export image...");
    assert_eq!(fold("ズーム"), "ズーム");
    assert_eq!(fold("Палитра"), "палитра");
}

#[test]
fn the_tiers_rank_as_the_design_has_them() {
    let t = "export image...";
    assert_eq!(score_text("export", t), 1000, "the text starts with it");
    assert_eq!(score_text("image", t), 800, "a word starts with it");
    assert_eq!(score_text("xport", t), 600, "inside a word");
    assert_eq!(
        score_text("image export", t),
        500,
        "each word inside, in any order"
    );
    assert_eq!(
        score_text("exim", t),
        300,
        "letters in order from a word's start"
    );
    assert_eq!(score_text("zz", t), 0);
    // Letters in order must start at a word's start: "xim" does not.
    assert_eq!(score_text("xim", t), 0);
    // One letter is never taken as letters in order.
    assert_eq!(score_text("q", "a quick one"), 800);
    assert_eq!(score_text("k", "abc"), 0);
}

#[test]
fn letters_in_order_are_not_tried_for_a_script_without_spaces() {
    assert_eq!(score_text("ズーム", "ズームアウト"), 1000);
    assert_eq!(score_text("アウト", "ズームアウト"), 600);
    assert_eq!(score_text("ズト", "ズームアウト"), 0);
}

#[test]
fn the_name_beats_the_english_name_which_beats_the_hover_text() {
    let mut a = entry("a", "Galerie", Kind::Command);
    a.english = "Gallery".into();
    let mut b = entry("b", "Something else", Kind::Command);
    b.hint = "Shows the gallery's pictures".into();
    let c = entry("c", "Gallery", Kind::Command);
    let es = vec![a, b, c];
    assert_eq!(ids(&es, &rank(&es, "gallery", &[])), ["c", "a", "b"]);
    // Accents and case do not matter.
    assert_eq!(ids(&es, &rank(&es, "GALERIE", &[])), ["a"]);
}

#[test]
fn ties_go_to_the_recently_used_then_to_the_shorter_name() {
    let es = vec![
        entry("long", "Zoom out to full view", Kind::Command),
        entry("short", "Zoom in", Kind::Command),
    ];
    assert_eq!(ids(&es, &rank(&es, "zoom", &[])), ["short", "long"]);
    assert_eq!(
        ids(&es, &rank(&es, "zoom", &["long".into()])),
        ["long", "short"]
    );
}

#[test]
fn an_empty_query_lists_the_recent_ones_then_every_command() {
    let es = vec![
        entry("cmd.a", "A", Kind::Command),
        entry("fractal.x", "X", Kind::Fractal),
        entry("cmd.b", "B", Kind::Command),
        entry("place.y", "Y", Kind::Place),
    ];
    let recent = vec![
        "place.y".to_string(),
        "gone.z".to_string(),
        "cmd.b".to_string(),
    ];
    let order = rank(&es, "  ", &recent);
    // The recent ones in their order (an id no longer there skipped), then the commands not yet
    // listed; a fractal that was not used is not listed until something is typed.
    assert_eq!(ids(&es, &order), ["place.y", "cmd.b", "cmd.a"]);
    assert_eq!(recent_count(&es, &order, &recent), 2);
}

#[test]
fn the_recent_list_is_capped_newest_first_without_repeats() {
    let mut p = CommandPalette::default();
    for i in 0..10 {
        p.note_used(&format!("x{i}"));
    }
    p.note_used("x5");
    assert_eq!(p.recent.len(), RECENT_MAX);
    assert_eq!(p.recent[0], "x5");
    assert_eq!(p.recent[1], "x9");
    assert_eq!(p.recent.iter().filter(|r| *r == "x5").count(), 1);
}

// ---- the commands ------------------------------------------------------------------------------

#[test]
fn every_command_has_its_own_id_and_an_english_name() {
    let english = crate::i18n::english();
    let mut seen = HashSet::new();
    for c in Cmd::ALL {
        assert!(seen.insert(c.id()), "{c:?}: its id {} is taken", c.id());
        assert!(
            !english.text(c.name_id()).trim().is_empty(),
            "{c:?}: no English name"
        );
        if let Some(h) = c.hint_id() {
            assert!(
                !english.text(h).trim().is_empty(),
                "{c:?}: an empty hover text"
            );
        }
        // Ids are what the recent list keeps: plain, stable, no spaces.
        assert!(
            c.id()
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '.' || ch == '-'),
            "{c:?}: {}",
            c.id()
        );
    }
}

/// The message ids `tr!(...)` names on `line`, hyphenated as in the English file.
fn tr_ids(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("tr!(") {
        rest = &rest[i + 4..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            out.push(name.replace('_', "-"));
        }
    }
    out
}

/// The names `palette_entries` shows besides the commands' own (`Cmd::name_id`): the palette's
/// entries for Color ▸ Palette's last three rows and for Fractal ▸ Show. The drift guard counts them
/// as listed.
const OTHER_NAME_IDS: [Msg; 6] = [
    id::menu_color_custom,
    id::menu_color_duotone,
    id::menu_color_binary,
    id::menu_show_set,
    id::menu_show_julia,
    id::menu_show_both,
];

/// Menu-bar labels the palette deliberately does not list, each with why.
const NOT_LISTED: &[(&str, &str)] = &[
    ("menu-help-find", "opens the palette itself"),
    ("menu-help-find-hover", "opens the palette itself"),
    ("menu-toolbar-find-hover", "opens the palette itself"),
    (
        "menu-toolbar-julia",
        "the toolbar's Julia toggle: the Show entries (show.julia)",
    ),
    (
        "menu-toolbar-julia-hover",
        "the toolbar's Julia toggle: the Show entries (show.julia)",
    ),
    (
        "menu-toolbar-dual-hover",
        "the toolbar's dual toggle: the Show entries (show.both)",
    ),
    (
        "menu-toolbar-share-hover",
        "the toolbar's copy of Navigate ▸ Share location",
    ),
    (
        "menu-toolbar-gallery-hover",
        "the toolbar's copy of File ▸ Gallery…, its hover text its name",
    ),
    (
        "menu-toolbar-export-hover",
        "the toolbar's copy of File ▸ Export image…, its hover text its name",
    ),
    (
        "menu-toolbar-autopilot-hover",
        "the toolbar's copy of Tools ▸ Auto-zoom",
    ),
    (
        "menu-toolbar-autopilot-running-hover",
        "the toolbar's copy of Tools ▸ Auto-zoom",
    ),
    (
        "menu-toolbar-reset-hover",
        "the toolbar's copy of View ▸ Reset to default view",
    ),
    (
        "menu-toolbar-home-hover",
        "the toolbar's copy of View ▸ Zoom out to full view",
    ),
    (
        "menu-toolbar-bookmarks-hover",
        "the toolbar's copy of Navigate ▸ Bookmarks",
    ),
    (
        "menu-toolbar-click-zoom-hover",
        "Click to zoom's hover text, filled in with its factor",
    ),
    (
        "menu-toolbar-click-zoom-dual",
        "Click to zoom's hover text in the dual view",
    ),
    (
        "menu-toolbar-speed-hover",
        "the tour's speed while one plays: a setting, not a command",
    ),
    (
        "menu-tools-priority-speed",
        "auto-zoom's settings: stage B2 gives them one home in the panel",
    ),
    (
        "menu-tools-priority-quality",
        "auto-zoom's settings: stage B2 gives them one home in the panel",
    ),
    (
        "menu-tools-target-detail",
        "auto-zoom's settings: stage B2 gives them one home in the panel",
    ),
    (
        "menu-tools-target-misiurewicz",
        "auto-zoom's settings: stage B2 gives them one home in the panel",
    ),
    (
        "menu-settings-updates-stable-hover",
        "File ▸ Settings: the settings come with stage A2",
    ),
    (
        "menu-settings-updates-beta-hover",
        "File ▸ Settings: the settings come with stage A2",
    ),
    (
        "menu-color-normalize-hover",
        "the Color menu's copy of a panel setting: stage A2",
    ),
];

#[test]
fn every_menu_item_and_toolbar_button_is_in_the_palette() {
    const MENUS: &str = include_str!("../../../../src/ui/menus.rs");
    let start = MENUS
        .find("pub(crate) fn draw_menu_bar")
        .expect("draw_menu_bar");
    let end = start
        + MENUS[start..]
            .find("fn direct_precision_status")
            .expect("the menu bar's end");
    let listed: HashSet<&str> = Cmd::ALL
        .iter()
        .flat_map(|c| [Some(c.name_id()), c.hint_id()])
        .flatten()
        .chain(OTHER_NAME_IDS)
        .map(|m| id::NAMES[m.0 as usize])
        .collect();
    let controls = [
        ".button(",
        "checkbox(",
        "selectable_label(",
        "radio(",
        "radio_value(",
        "on_hover_text(tr!(menu_toolbar_",
    ];
    let mut missing = Vec::new();
    let mut found = 0;
    for line in MENUS[start..end].lines() {
        if !controls.iter().any(|p| line.contains(p)) {
            continue;
        }
        for name in tr_ids(line) {
            found += 1;
            if !listed.contains(name.as_str()) && !NOT_LISTED.iter().any(|(n, _)| *n == name) {
                missing.push(name);
            }
        }
    }
    // Anti-vacuity: the scan must find the menu bar's labels at all.
    assert!(
        found > 50,
        "only {found} labels found: the scan no longer reads the menu bar"
    );
    assert!(
        missing.is_empty(),
        "menu items with no palette entry (a `Cmd`, or NOT_LISTED with why): {missing:?}"
    );
}

#[test]
fn not_listed_names_only_labels_that_exist() {
    for (name, _) in NOT_LISTED {
        assert!(
            id::NAMES.contains(name),
            "NOT_LISTED names {name}, which the English file no longer has"
        );
    }
}

// ---- the keys ------------------------------------------------------------------------------------

fn key(k: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// One frame of the palette over `es`, with `events`.
fn frame(
    ctx: &egui::Context,
    p: &mut CommandPalette,
    es: &[Entry],
    events: Vec<egui::Event>,
) -> Outcome {
    let recent = p.recent.clone();
    let input = egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        focused: true,
        ..Default::default()
    };
    let mut out = Outcome::default();
    let _ = ctx.run(input, |ctx| {
        out = palette_ui(ctx, p, es, |q| rank(es, q, &recent));
    });
    out
}

fn three() -> Vec<Entry> {
    vec![
        entry("cmd.zoom-in", "Zoom in", Kind::Command),
        entry("cmd.zoom-out", "Zoom out", Kind::Command),
        entry("cmd.gallery", "Gallery…", Kind::Command),
    ]
}

#[test]
fn typing_then_down_then_enter_runs_the_second_match() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![]);
    let typed = frame(&ctx, &mut p, &es, vec![egui::Event::Text("zoom".into())]);
    assert_eq!(p.query, "zoom", "the field takes the text");
    assert_eq!(ids(&es, &typed.order), ["cmd.zoom-in", "cmd.zoom-out"]);
    frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
    );
    assert_eq!(p.selected, 1);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(
        out.run,
        Some((1, false)),
        "Enter runs the row chosen, on its press"
    );
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "Enter does not take the field's focus away"
    );
}

#[test]
fn ctrl_enter_says_so() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![egui::Event::Text("gal".into())]);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
    );
    assert_eq!(out.run, Some((2, true)));
}

#[test]
fn tab_stays_in_the_field_and_esc_closes() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![]);
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "the field has the keys once open"
    );
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    assert!(!out.close);
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "Tab does not move the focus off the field"
    );
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(out.close, "Esc closes the palette");
}

#[test]
fn up_stops_at_the_first_row_and_down_at_the_last() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::ArrowUp, egui::Modifiers::NONE)],
    );
    assert_eq!(p.selected, 0);
    for _ in 0..5 {
        frame(
            &ctx,
            &mut p,
            &es,
            vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        );
    }
    assert_eq!(p.selected, 2, "three commands listed");
}

#[test]
fn nothing_matching_lists_nothing_and_enter_runs_nothing() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![egui::Event::Text("qqq".into())]);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert!(out.order.is_empty());
    assert_eq!(out.run, None);
}
