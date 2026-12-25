//! The words for what a view is working on: the status bar's slot holds every one of them, in every
//! language, whatever its numbers.

use super::*;
use crate::i18n::Catalog;

/// Every language's file, English among them.
fn catalogs() -> Vec<(String, Catalog)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../i18n");
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir).expect("the i18n folder").flatten() {
        let file = e.path().join("fractadyne.ftl");
        let tag = e.file_name().to_string_lossy().into_owned();
        if !file.is_file() {
            continue;
        }
        let c = if tag == "en" {
            Catalog::english()
        } else {
            let text = std::fs::read_to_string(&file).expect("a language file");
            Catalog::from_text(&text.replace("\r\n", "\n"), &tag).unwrap_or_else(|e| panic!("{tag}: {e}"))
        };
        all.push((tag, c));
    }
    assert!(all.len() >= 15, "{} languages", all.len());
    all
}

/// The slot is as wide as the widest of `Work::WIDEST`, so a text longer than its kind's there would
/// wrap the bar, which restarts the picture the text is about (`draw_status_bar`).
#[test]
fn no_text_outgrows_the_slot() {
    let numbers = [0u32, 1, 9, 10, 64, 512, 999, 1_000, 4_096, 9_999];
    for (tag, c) in catalogs() {
        let len = |w: Work| w.text_in(&c).chars().count();
        let [shaders, _, tiles, walk, _] = Work::WIDEST.map(len);
        for &a in &numbers {
            for s in [0, 7, 59, 60, 600, 5_999, 1_000_000] {
                let t = Work::Shaders { seconds: s };
                assert!(len(t) <= shaders, "{tag}: {:?}", t.text_in(&c));
                let t = Work::Tiles { done: a, total: 9_999, left: s };
                assert!(len(t) <= tiles, "{tag}: {:?}", t.text_in(&c));
            }
            let t = Work::Walk { percent: f64::from(a) / 99.99 };
            assert!(len(t) <= walk, "{tag}: {:?}", t.text_in(&c));
        }
    }
}

/// Short in every language: the slot is part of the bar whether it shows or not.
#[test]
fn the_slot_is_short_in_every_language() {
    for (tag, c) in catalogs() {
        for w in Work::WIDEST {
            let t = w.text_in(&c);
            assert!(!t.is_empty() && !t.contains('{') && t.chars().count() <= 40, "{tag}: {t:?}");
        }
    }
}

#[test]
fn the_texts_say_how_far_it_has_got() {
    let c = Catalog::english();
    let text = |w: Work| w.text_in(&c);
    assert_eq!(text(Work::Shaders { seconds: 12 }), "preparing shaders 12 s");
    assert_eq!(text(Work::Tiles { done: 12, total: 64, left: 75 }), "refining 12/64 (~1:15)");
    assert_eq!(text(Work::Walk { percent: 35.52 }), "refining 35.5%");
    assert_eq!(text(Work::Reference), "building reference");
}
