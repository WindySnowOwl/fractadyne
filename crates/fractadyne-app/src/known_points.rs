//! The deep coordinates the harnesses and the scripting corpus type as text, once each (hygiene
//! stage 5, HRN-12 and ADV-03: they were typed in 24 places, the seahorse in three spellings).
//! A product module, not a harness one: the tour corpus in `scripting.rs` reads them too, and a
//! functional file must not reach into the harness tree (`scripts/check_test_layout.py`).
//!
//! ⚠The two seahorse spellings agree to `…5061147` and then read `707` and `74`: one point to
//! about 1e32x, two points past it. Which is canonical is a decision on its own; until it is taken
//! each use keeps the spelling it had, so no check's view moves. The 34-digit `…611477` at one
//! site stays where it is.

/// Corpus location 07 (`validation/corpus/locations/07-*.fdn`), as the self-test's groups type it.
pub(crate) const CORPUS_07_RE: &str = "-1.178853950372678747911373866849720956148855";
pub(crate) const CORPUS_07_IM: &str = "0.1853420232408490265512092752061929308714979";
/// The seahorse valley's center, the 37-digit spelling (16 uses) and the 36-digit one (10 uses).
pub(crate) const SEAHORSE_RE_37: &str = "-0.7436438870371587047521915061147707";
pub(crate) const SEAHORSE_RE_36: &str = "-0.743643887037158704752191506114774";
pub(crate) const SEAHORSE_IM: &str = "0.131825904205311970493132056385139";
