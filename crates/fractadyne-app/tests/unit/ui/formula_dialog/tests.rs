use super::{clipboard_text, FormulaDialog};
use crate::custom_formula::CustomFormula;
use crate::formula_library::SavedFormula;
use crate::formula_slice::Slice;
use fractadyne_core::ir::parse::parse;

const REAL: &str = "start;0.5,0;0,0;0,0";
const COMPLEX: &str = "start;0.35,0.35;0,0;0,0";

fn entry(source: &str, slice: &str) -> SavedFormula {
    SavedFormula { name: "entry".into(), source: source.into(), slice: slice.into(), ..Default::default() }
}

fn shown(source: &str, slice: &str) -> CustomFormula {
    CustomFormula::compile_sliced(source, &[], Slice::from_text(slice).unwrap()).unwrap()
}

/// The slice that Apply and Save would use.
fn used(d: &FormulaDialog, on_screen: &CustomFormula) -> Option<Slice> {
    Slice::from_text(&d.slice_line(Some(on_screen))).unwrap()
}

/// Entries that differ only in their slice: the one just loaded is applied and saved, not the one
/// on screen, though their text is the same.
#[test]
fn an_entry_loaded_is_applied_with_its_own_slice() {
    let f = "z = z^2 + c";
    for (on_screen, loaded) in [(REAL, COMPLEX), ("", REAL), (REAL, "")] {
        let now = shown(f, on_screen);
        let mut d = FormulaDialog::default();
        d.load_entry(&entry(f, loaded));
        assert_eq!(used(&d, &now), Slice::from_text(loaded).unwrap(), "{on_screen:?} on screen, {loaded:?} loaded");
        // Its text with a comment is still its formula, and another formula is not.
        d.source = format!("; a note\n{f}");
        assert_eq!(used(&d, &now), Slice::from_text(loaded).unwrap());
        d.source = "z = z^3 + c".into();
        assert_eq!(used(&d, &now), None);
    }
}

/// A loaded entry's slice is let go once that entry shows, so the panel's later changes are the
/// dialog's too. Another formula that shows meanwhile (an older Apply, only now compiled) does not
/// do that, whether it has another slice or none.
#[test]
fn the_dialog_follows_the_screen_once_the_entry_shows() {
    let f = "z = z^2 + c";
    let mut d = FormulaDialog::default();
    d.load_entry(&entry(f, COMPLEX));
    for older in [REAL, ""] {
        d.now_showing(&shown(f, older));
        assert_eq!(used(&d, &shown(f, older)), Slice::from_text(COMPLEX).unwrap(), "{older:?} showed");
    }
    // The entry itself, as its line reads back: written another way, it is the same slice.
    d.load_entry(&entry(f, "start; 0.350, 0.35; 0, 0; 0, 0"));
    d.now_showing(&shown(f, COMPLEX));
    let turned = shown(f, REAL);
    assert_eq!(used(&d, &turned), turned.slice, "the panel changed it after it showed");
    // A plain entry is let go too.
    d.load_entry(&entry(f, ""));
    d.now_showing(&shown(f, ""));
    assert_eq!(used(&d, &turned), turned.slice);
}

/// A change in the panel is later than what was loaded; another formula's change is not this one's.
#[test]
fn a_change_in_the_panel_goes_before_the_loaded_slice() {
    let f = "z = z^2 + c";
    let now = shown(f, REAL);
    let mut d = FormulaDialog::default();
    d.load_entry(&entry(f, COMPLEX));
    d.slice_changed("z = z^3 + c");
    assert_eq!(used(&d, &now), Slice::from_text(COMPLEX).unwrap(), "another formula's");
    d.slice_changed("z = z^2 + c ; the same formula");
    assert_eq!(used(&d, &now), now.slice);
}

/// Opened on the formula that was applied: it follows its slice on screen, and holds it while
/// another fractal is showing, as Apply would otherwise drop it.
#[test]
fn the_dialog_opened_on_the_applied_formula_has_its_slice() {
    let f = "z = z^2 + c";
    let applied = shown(f, REAL);
    let mut d = FormulaDialog::default();
    d.load_entry(&entry(f, COMPLEX)); // loaded earlier, never applied
    d.load_applied(&applied, false);
    assert_eq!(Slice::from_text(&d.slice_line(None)).unwrap(), applied.slice, "another fractal is showing");
    d.load_applied(&applied, true);
    let turned = shown(f, COMPLEX);
    assert_eq!(used(&d, &turned), turned.slice, "it is showing, and was turned since");
}

/// The control: with nothing loaded, the dialog's formula keeps the slice on screen while it is
/// the one showing.
#[test]
fn the_formula_on_screen_keeps_its_slice() {
    let now = shown("z = z^2 + c", REAL);
    let mut d = FormulaDialog { source: "z = z^2 + c".into(), ..Default::default() };
    assert_eq!(used(&d, &now), now.slice);
    d.source = "z = z^3 + c".into();
    assert_eq!(used(&d, &now), None);
    assert_eq!(d.slice_line(None), "");
}

#[test]
fn a_formula_without_parameters_copies_as_written() {
    assert_eq!(clipboard_text("z = z^2 + c\n\n", &[]), "z = z^2 + c");
    assert_eq!(clipboard_text("z = 1: z = cosh(z)/sinh(z^2) + c", &[]), "z = 1: z = cosh(z)/sinh(z^2) + c");
}

#[test]
fn its_parameters_copy_as_comments_and_the_text_reads_back_as_the_same_formula() {
    let src = "z = z^2 + p1*c + p2";
    let params = [("0.5".to_string(), " -0.25 ".to_string()), ("1".to_string(), String::new())];
    let text = clipboard_text(src, &params);
    assert_eq!(text, "z = z^2 + p1*c + p2\n; p1 = 0.5, -0.25\n; p2 = 1, 0");
    assert_eq!(parse(&text).expect("the copy reads"), parse(src).expect("the source reads"));
}
