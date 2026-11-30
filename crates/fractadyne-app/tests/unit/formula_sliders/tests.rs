use super::*;

fn one(source: &str) -> FormulaSlider {
    let (s, bad) = read(source);
    assert!(bad.is_empty(), "{source}: {bad:?}");
    assert_eq!(s.len(), 1, "{source}: {s:?}");
    s.into_iter().next().unwrap()
}

fn slider(param: usize, part: Part, name: &str, min: f64, max: f64, default: f64) -> FormulaSlider {
    FormulaSlider { param, part, name: name.into(), min, max, default }
}

#[test]
fn a_line_gives_the_part_the_name_the_range_and_the_default() {
    assert_eq!(one("z = z^2 + p1*c\n; @param p1 \"Twist\" 0 2 0.5"), slider(0, Part::Re, "Twist", 0.0, 2.0, 0.5));
    assert_eq!(one("; @param p1.re \"Twist\" 0 2 0.5"), one("; @param p1 \"Twist\" 0 2 0.5"));
    assert_eq!(one("  ;@param P5.IM \"Lean a bit\" -1e-3 1e3"), slider(4, Part::Im, "Lean a bit", -1e-3, 1e3, 499.9995));
    assert_eq!(one("; @param p2 Twist -1 1 0"), slider(1, Part::Re, "Twist", -1.0, 1.0, 0.0), "one word needs no quotes");
    // Without a name the numbers follow at once, and the part is its name.
    assert_eq!(one("; @param p3 -4 4 1"), slider(2, Part::Re, "p3", -4.0, 4.0, 1.0));
    assert_eq!(one("; @param p3.im"), slider(2, Part::Im, "p3.im", 0.0, 1.0, 0.5));
    assert_eq!(one("; @param p3 \"  \" 2 4"), slider(2, Part::Re, "p3", 2.0, 4.0, 3.0));
    // A default outside the range is brought into it: it is what a double-click sets.
    assert_eq!(one("; @param p1 \"a\" 0 1 7").default, 1.0);
    // Both parts of one parameter are two sliders, in the order they are named.
    let (s, _) = read("; @param p1.im \"i\" 0 1\n; @param p1 \"r\" 0 1");
    assert_eq!(s.iter().map(|s| s.part).collect::<Vec<_>>(), [Part::Im, Part::Re]);
}

#[test]
fn other_comments_and_code_are_not_slider_lines() {
    for text in ["z = z^2 + c", "; p1 = 0.5, 0", "; @parameter p1 0 1", "; param p1 0 1", "z = z^2 + c ; @param p1 \"x\" 0 1", "", "@param p1 \"x\" 0 1"] {
        assert_eq!(read(text), (vec![], vec![]), "{text:?}");
    }
}

#[test]
fn a_line_that_does_not_read_is_reported_by_number_and_the_rest_still_read() {
    let bad = |spec: &str| {
        let text = format!("z = z^2 + p1\r\n; @param {spec}\r\n; @param p2 \"fine\" 0 1");
        let (s, bad) = read(&text);
        assert_eq!(s.len(), 1, "{spec}: {s:?}");
        assert_eq!(s[0].name, "fine");
        assert_eq!(bad.len(), 1, "{spec}");
        assert_eq!(bad[0].0, 2, "{spec}");
        // And the formula itself reads whatever its slider lines say.
        assert!(fractadyne_core::ir::parse::parse(&text).is_ok(), "{spec}");
        bad[0].1
    };
    for spec in ["", "p0 \"x\" 0 1", "p6 \"x\" 0 1", "p1.x \"x\" 0 1", "p1.re.im 0 1", "q1 \"x\" 0 1", "p \"x\" 0 1", "p11 0 1"] {
        assert_eq!(bad(spec), Problem::Parameter, "{spec}");
    }
    assert_eq!(bad("p1 \"Twist 0 1"), Problem::Quote);
    let ranges = [
        "p1 \"x\" 0", "p1 \"x\" 1 0", "p1 \"x\" 1 1", "p1 \"x\" 0 1 0.5 2", "p1 \"x\" a b", "p1 \"x\" nan 1", "p1 \"x\" 0 inf",
        "p1 \"x\" -1e308 1e308", "p1 0", "p1 two words 0 1",
    ];
    for spec in ranges {
        assert_eq!(bad(spec), Problem::Range, "{spec}");
    }
}

#[test]
fn a_later_line_for_the_same_part_replaces_the_earlier_one() {
    let (s, bad) = read("; @param p1 \"first\" 0 1\n; @param p2 \"other\" 0 1\n; @param P1.re \"last\" 2 3");
    assert!(bad.is_empty());
    assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["last", "other"]);
}

#[test]
fn a_written_line_reads_back_as_the_same_slider() {
    for s in [
        slider(0, Part::Re, "Twist", 0.0, 2.0, 0.5),
        slider(4, Part::Im, "Größe, √2 ; and more", -1e-300, 1e300, 1.0 / 3.0),
        slider(2, Part::Re, "0.5", 0.1, 0.1f64.next_up(), 0.1),
    ] {
        assert_eq!(one(&line(&s)), s, "{}", line(&s));
    }
    assert_eq!(one(&line(&slider(0, Part::Re, "a \"b\"\nc", 0.0, 1.0, 0.0))).name, "a 'b' c");
}

#[test]
fn setting_and_removing_a_slider_change_only_its_own_lines() {
    let text = "; top\nz = z^2 + p1*c  ; step\n; @param p1 \"a\" 0 1\n; @param p1.im \"b\" 0 1\n; @param p1.re \"c\" 0 1\n; end";
    let new = slider(0, Part::Re, "new", 5.0, 6.0, 5.5);
    let set_text = set(text, &new);
    assert_eq!(set_text, format!("; top\nz = z^2 + p1*c  ; step\n{}\n; @param p1.im \"b\" 0 1\n; end", line(&new)));
    assert_eq!(remove(text, 0, Part::Re), "; top\nz = z^2 + p1*c  ; step\n; @param p1.im \"b\" 0 1\n; end");
    // A part with no line gets one at the end; removing one it does not have changes nothing.
    assert_eq!(set("z = z^2 + p2", &slider(1, Part::Re, "n", 0.0, 1.0, 0.5)), "z = z^2 + p2\n; @param p2 \"n\" 0 1 0.5");
    assert_eq!(remove(text, 3, Part::Im), text);
    // A line for the part that does not read is the author's to fix: left alone.
    let broken = "z = z^2 + p1\n; @param p1 \"a\" 1 0";
    assert_eq!(remove(broken, 0, Part::Re), broken);
    assert!(set(broken, &new).starts_with(broken));
}

#[test]
fn a_parameter_given_no_value_takes_its_sliders_defaults() {
    let d = defaults("z = z^2 + p1 + p3\n; @param p1 \"a\" 0 2 0.5\n; @param p3.im \"b\" -4 2");
    assert_eq!(d, [(0.5, 0.0), (0.0, 0.0), (0.0, -1.0), (0.0, 0.0), (0.0, 0.0)]);
    assert_eq!(defaults("z = z^2 + p1"), [(0.0, 0.0); MAX_PARAMS]);
}
