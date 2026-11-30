use super::*;

#[test]
fn a_source_round_trips_through_one_line() {
    for src in [
        "z^2 + c",
        "t = sqr(z)\nz = t*t + c ; comment",
        "z = z^3 - p1*z + c\r\nz = z + p2\r",
        "back\\slash and \\n literally",
        "a written \\u{41} escape stays written",
        "z = z^2 + c ; √ variant, café, tab\there, 😀",
        "",
    ] {
        let line = escape_line(src);
        assert!(!line.contains('\n') && !line.contains('\r'), "{line:?}");
        // ASCII and printable: the line rides in PNG tEXt and EXR attributes (Latin-1 only).
        assert!(line.chars().all(|c| c.is_ascii() && !c.is_ascii_control()), "{line:?}");
        let normalised = src.replace("\r\n", "\n").replace('\r', "\n");
        assert_eq!(unescape_line(&line), normalised, "{src:?}");
    }
    assert_eq!(escape_line("√ é\t😀"), "\\u{221a} \\u{e9}\\u{9}\\u{1f600}");
}

#[test]
fn a_malformed_escape_in_a_hand_edited_file_is_kept_as_written() {
    for (line, read) in [
        ("\\u{zz}", "\\u{zz}"),
        ("\\u{110000}", "\\u{110000}"), // past the last character
        ("\\u{d800}", "\\u{d800}"),     // a surrogate is not a character
        ("\\u{1234567}", "\\u{1234567}"),
        ("\\u{}", "\\u{}"),
        ("\\u{41", "\\u{41"),
        ("\\u41", "\\u41"),
        ("\\u", "\\u"),
        ("x\\u{41}y\\u{221A}", "xAy√"),
    ] {
        assert_eq!(unescape_line(line), read, "{line:?}");
    }
}

#[test]
fn parameters_round_trip_and_bad_ones_are_refused() {
    let f = CustomFormula::compile("z^2 + p1*z + p2", &[(0.25, -0.5), (1e-17, 3.0)]).unwrap();
    assert_eq!(f.params_used(), 2);
    let line = f.params_line();
    assert_eq!(parse_params_line(&line).unwrap(), vec![(0.25, -0.5), (1e-17, 3.0)]);
    assert_eq!(parse_params_line("").unwrap(), vec![]);
    assert_eq!(parse_params_line("1,2;x,3"), None);
    assert_eq!(parse_params_line("1,inf"), None);
    assert_eq!(parse_params_line("1"), None);
}

/// A value given is kept as it is, inside its slider's range or not; one not given is its slider's
/// default, and 0 without a slider. Another value keeps the compiled module.
#[test]
fn values_not_given_are_the_sliders_defaults_and_another_value_keeps_the_module() {
    let text = "z = z^2 + p1*c + p3\n; @param p1 \"a\" 0 2 0.5\n; @param p3.im \"b\" -4 2\n; @param p3 \"broken\" 1 0";
    let f = CustomFormula::compile(text, &[]).unwrap();
    assert_eq!(f.params, [(0.5, 0.0), (0.0, 0.0), (0.0, -1.0), (0.0, 0.0), (0.0, 0.0)]);
    let given = [(7.5, -3.0), (0.0, 0.0), (9.0, 9.0)];
    let g = CustomFormula::compile(text, &given).unwrap();
    assert_eq!(g.params[..3], given);
    assert_eq!(CustomFormula::compile(text, &given[..1]).unwrap().params[2], (0.0, -1.0), "only the missing ones");
    let h = f.with_params(&given).unwrap();
    assert_eq!((h.params, &h.source, h.shader.picture), (g.params, &f.source, g.shader.picture));
    assert_eq!(h.shader.key, f.shader.key);
    assert!(std::sync::Arc::ptr_eq(&h.shader.source, &f.shader.source));
    assert!(h.shader.picture != f.shader.picture);
    // What the sliders say is no part of the module: only of what a value not given is.
    let plain = CustomFormula::compile("z = z^2 + p1*c + p3", &given).unwrap();
    assert_eq!((plain.shader.key, plain.shader.picture), (g.shader.key, g.shader.picture));
    assert!(f.with_params(&[(1.0e39, 0.0)]).err().is_some_and(|e| e.contains("outside the GPU's range")));
}

#[test]
fn compile_reports_parse_errors_with_their_place() {
    let err = CustomFormula::compile("z = z^2 +", &[]).err().unwrap();
    assert!(err.contains("line 1"), "{err}");
    let f = CustomFormula::compile("z^2 + c", &[]).unwrap();
    assert_eq!(f.params.len(), fractadyne_core::ir::parse::MAX_PARAMS);
    // Every step deep-zooms but one whose power has a varying exponent, which renders direct and
    // says so — and the dialog's note (of the typed text) agrees with the shader the renderer
    // selects its mode by.
    for (src, deep, why) in [
        ("z^2 + c", true, ""),
        ("sin(z) + c", true, ""),
        ("z^2 + 1/c", true, ""),
        ("z*z*tanh(z) + exp(z)/c", true, ""),
        ("log(z) + c", true, ""),
        ("sqrt(z) + c", true, ""),
        ("z^2.5 + c", true, ""),
        ("z^c + c", false, "a power whose exponent varies"),
    ] {
        let f = CustomFormula::compile(src, &[]).unwrap();
        let note = depth_note_for(&f.formula);
        assert_eq!(note.contains("Deep zoom by perturbation"), deep, "{src}: {note}");
        assert_eq!(f.shader.perturbation.is_ok(), deep, "{src}: the renderer disagrees with the note");
        assert!(deep || (note.contains("single-precision step of c") && note.contains(why)), "{src}: {note}");
    }
    // Different parameters, the same module: the picture key tells two renders apart.
    let a = CustomFormula::compile("z^2 + p1", &[(0.1, 0.0)]).unwrap();
    let b = CustomFormula::compile("z^2 + p1", &[(0.2, 0.0)]).unwrap();
    assert_eq!(a.shader.key, b.shader.key);
    assert_ne!(a.shader.picture, b.shader.picture);
}
