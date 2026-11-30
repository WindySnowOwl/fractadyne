use super::*;

/// A number in its field is short whatever it is, so that no value widens the panel, and says the
/// number to four digits.
#[test]
fn a_number_is_short_and_right_to_four_digits() {
    for (v, want) in [
        (0.0, "0"), (-0.0, "0"), (0.2, "0.2"), (-0.95, "-0.95"), (1.0, "1"), (-2.0, "-2"), (100.0, "100"), (0.1 + 0.2, "0.3"),
        (1.0 / 3.0, "0.3333"), (9.99996, "10"), (-1234.56, "-1235"), (123456.7, "123457"), (1.0e6, "1.00e6"),
        (0.0012346, "0.001235"), (0.00012346, "1.23e-4"), (-4.6e-13, "-4.60e-13"), (f64::MAX, "1.80e308"), (5.0e-324, "4.94e-324"),
    ] {
        assert_eq!(short(v), want, "{v:e}");
    }
    let mut v = 1.234567e-20;
    while v < 1.0e20 {
        for n in [v, -v] {
            let s = short(n);
            assert!(s.len() <= 9, "{n:e}: {s}");
            let back: f64 = s.parse().unwrap();
            assert!((back - n).abs() <= 0.005 * n.abs(), "{n:e}: {s}");
        }
        v *= 1.37;
    }
}

/// Runs `number_field` for `frames` in a window of its own, with each frame's events, and returns what
/// each frame gave, and how narrow and how wide it was. `v` is what the field holds, until a frame
/// gives another. In a grid, as in the dialog, or by itself, as in the panel.
fn run_field(v: &mut f64, grid: bool, frames: Vec<Vec<egui::Event>>) -> (Vec<Option<f64>>, [f32; 2]) {
    let ctx = egui::Context::default();
    let (mut got, mut width) = (Vec::new(), [f32::MAX, 0.0]);
    let mut rect = egui::Rect::NOTHING;
    for (k, mut events) in std::iter::once(vec![]).chain(frames).enumerate() {
        // A click at 0, 0 is one on the field, wherever the first frame put it.
        for e in &mut events {
            if let egui::Event::PointerButton { pos, .. } | egui::Event::PointerMoved(pos) = e {
                if *pos == egui::Pos2::ZERO {
                    *pos = rect.center();
                }
            }
        }
        let input = egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), time: Some(k as f64), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut field = |ui: &mut egui::Ui| {
                    let out = ui.scope(|ui| number_field(ui, egui::Id::new("test"), *v));
                    rect = out.response.rect;
                    width = [width[0].min(rect.width()), width[1].max(rect.width())];
                    if let Some(n) = out.inner {
                        *v = n;
                    }
                    if k > 0 {
                        got.push(out.inner);
                    }
                };
                match grid {
                    true => drop(egui::Grid::new("grid").num_columns(3).show(ui, |ui| {
                        ui.label("p1");
                        field(ui);
                        ui.label("and more");
                        ui.end_row();
                    })),
                    false => field(ui),
                }
            });
        });
    }
    (got, width)
}

fn click(pos: egui::Pos2) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    vec![vec![egui::Event::PointerMoved(pos)], vec![button(true)], vec![button(false)], vec![], vec![]]
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    let e = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    vec![e(true), e(false)]
}

/// The field never changes a number that nobody changed: clicked and left, or left by Enter, it
/// keeps every digit, though it shows four. A number typed is taken whole, on Enter or on leaving,
/// and not before; Escape and text that is no number change nothing. And no number widens it.
#[test]
fn a_number_field_changes_nothing_unless_its_text_was_changed() {
    let on = egui::Pos2::ZERO;
    let off = egui::pos2(300.0, 250.0);
    let select_all = key(egui::Key::A, egui::Modifiers::COMMAND);
    let type_in = |text: &str| vec![select_all.clone(), vec![egui::Event::Text(text.into())], vec![]];
    let enter = vec![key(egui::Key::Enter, egui::Modifiers::NONE), vec![]];
    let mut widths = Vec::new();
    let starts = [5.0e-13, 0.1 + 0.2, 1.0 / 3.0, -4.6e-13, 123456.789, 0.0];
    for (start, grid) in starts.into_iter().flat_map(|s| [(s, false), (s, true)]) {
        let mut run = |parts: Vec<Vec<Vec<egui::Event>>>| {
            let mut v = start;
            let (got, w) = run_field(&mut v, grid, parts.into_iter().flatten().collect());
            widths.push(w);
            (got.into_iter().flatten().collect::<Vec<_>>(), v)
        };
        let untouched = (vec![], start);
        assert_eq!(run(vec![click(on), click(off)]), untouched, "{start:e}: clicked and left");
        assert_eq!(run(vec![click(on), enter.clone()]), untouched, "{start:e}: clicked, then Enter");
        // Typed: taken once, whole, though it would show as another's four digits.
        let typed = 0.123456789012345678;
        assert_eq!(run(vec![click(on), type_in("0.123456789012345678"), enter.clone()]), (vec![typed], typed), "{start:e}: Enter");
        assert_eq!(run(vec![click(on), type_in("0.123456789012345678"), click(off)]), (vec![typed], typed), "{start:e}: left");
        assert_eq!(run(vec![click(on), type_in("7")]), untouched, "{start:e}: still being typed");
        assert_eq!(run(vec![click(on), type_in("abc"), enter.clone()]), untouched, "{start:e}: no number");
        assert_eq!(run(vec![click(on), type_in("inf"), enter.clone()]), untouched, "{start:e}: not finite");
        let escape = vec![key(egui::Key::Escape, egui::Modifiers::NONE), vec![]];
        assert_eq!(run(vec![click(on), type_in("7"), escape]), untouched, "{start:e}: Escape");
    }
    let (lo, hi) = widths.iter().fold((f32::MAX, 0.0f32), |(a, b), w| (a.min(w[0]), b.max(w[1])));
    assert!((lo - NUMBER_W).abs() < 0.5 && (hi - NUMBER_W).abs() < 0.5, "the field was {lo} to {hi} wide, in a grid or out of one");
}

/// A new slider holds the value it starts from, with room on both sides, and its line reads back.
#[test]
fn a_new_slider_has_its_value_inside_its_range() {
    for v in [0.0, 0.5, -0.75, 1.0, 1.5, -3.25, 1.0e-9, 1234.5, -1.0e29, f64::MAX, f64::MIN, f64::NAN, f64::INFINITY] {
        let s = new_slider(3, Part::Im, v);
        assert_eq!((s.param, s.part, s.name.as_str()), (3, Part::Im, "p4.im"));
        assert!(s.min < s.default && s.default < s.max, "{v}: {s:?}");
        assert!(s.min >= -FIELD_MAX && s.max <= FIELD_MAX && s.max == -s.min, "{v}: {s:?}");
        if v.abs() <= 1.0e29 {
            assert_eq!(s.default, v);
        }
        let (read, bad) = lines::read(&lines::line(&s));
        assert_eq!((read, bad), (vec![s], vec![]), "{v}");
    }
    assert_eq!(new_slider(0, Part::Re, 0.5).max, 2.0);
    assert_eq!(new_slider(0, Part::Re, -3.25).max, 7.0);
}
