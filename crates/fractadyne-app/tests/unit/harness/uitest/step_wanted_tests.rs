//! Which steps the walk takes (`step_wanted`): the full walk leaves out the named-only steps
//! (`NAMED_ONLY`), and `FRACTADYNE_UITEST_ONLY` takes the steps it names, those included.

use super::*;

#[test]
fn the_full_walk_takes_every_step_but_the_named_only_ones() {
    let ordinary = [
        "welcome",
        "formula-slider-deep-long",
        "formula-slider-deep-slow",
        "formula-slider-deep-inside",
    ];
    for name in ordinary {
        assert!(step_wanted(name, None), "{name}");
        // A blank setting is none.
        assert!(step_wanted(name, Some("  ")), "{name}");
        // As before: a setting of commas alone names nothing, so no step runs.
        assert!(!step_wanted(name, Some(" , ")), "{name}");
    }
    for name in NAMED_ONLY {
        assert!(!step_wanted(name, None), "{name}");
    }
}

#[test]
fn a_named_step_runs_when_asked_for_named_only_or_not() {
    let dual = "formula-slider-deep-dual";
    assert!(step_wanted(dual, Some(dual)));
    let held = "formula-slider-deep-held";
    assert!(step_wanted(held, Some("welcome, formula-slider-deep-held")));
    // A part of its name is enough; and only the steps asked for run.
    assert!(step_wanted(dual, Some("deep")));
    assert!(!step_wanted("welcome", Some(dual)));
}
