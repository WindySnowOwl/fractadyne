//! Installing a finished reference: `install_recompute` and its immediate form, the deferred install, the view and plane it lands on, and the derate trigger.

use super::*;

impl DerateTrigger {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ClampLifted => "clamp lifted",
            Self::LengthJump => "length jump",
            Self::LengthCollapse => "length collapse",
        }
    }
}

/// What a reference install does to the view's frame budget `cur`: `Some(budget)` to derate it to,
/// `None` to leave it. `old_skipped` = the outgoing reference gave its pixels skipped iterations (a
/// series skip, a BLA tree, a renormalized step); `bootstrap_cap` is `TDR_BOOTSTRAP_STEPS`, `floor`
/// the budget floor.
///
/// ⛔⭐**AN UNMEASURED BUDGET (0) IS LEFT UNMEASURED.** Zero is "nothing measured in this mode yet",
/// and the next dispatch is sized by the opening guess (`pricing::bootstrap_steps`, never above
/// `bootstrap_cap`), which is already as far as a collapse caps a measured budget. The guard was
/// `cur == 0 || derated < cur`, and since beta.48 lowered the derate's floor from the bootstrap to
/// `TDR_MIN_STEPS` it turned 0 into `(0 / 8).max(floor)` = the FLOOR, 100× under the opening guess.
/// A mode switch leaves the budget at 0 and the new mode's first reference installs a frame later,
/// so every direct ↔ perturbation crossing whose new orbit differed in length by ×1.5 dropped the
/// view to 32×22 px of a 2941×1988 panel for seconds (user's log 2026-11-18 +51.1 s: "dispatch
/// ceiling released on v0: budget 4.000e6", five seconds to climb back).
///
/// ⭐**A JUMP OR A COLLAPSE PRICES A LOST SKIP, SO ONE FROM A REFERENCE THAT SKIPPED NOTHING DERATES
/// NOTHING.** The two length triggers exist because a budget measured while the reference let pixels
/// skip most of their iterations misprices the next frame when the new reference cannot
/// (crash-1786506241: millions → 90 samples, BLA coverage lost, a 3e11 budget at rebase-grind
/// cost). Where the outgoing reference skipped nothing, every pixel already ran each iteration it
/// counted, a different orbit cannot make a nominal step dearer beyond the cost of a rebase, and the
/// ceiling (`calibration`) still bounds the dispatch. Shallow references are short escaped orbits
/// whose length jitters by more than ×1.5 from one center to the next (134 → 222 → 153), and the
/// dual view's Julia panel re-picks one every frame while the cursor drives c: in the user's log
/// that took its budget from 7.4e10 to 5e7 in half a second (+38.7 s), and the panel to 98×115 px.
/// The clamp lift keeps its derate regardless (the 2.6e72× spar crash).
pub(crate) fn install_derate(
    cur: u64,
    trigger: DerateTrigger,
    old_skipped: bool,
    bootstrap_cap: u64,
    floor: u64,
) -> Option<u64> {
    if cur == 0 || (trigger != DerateTrigger::ClampLifted && !old_skipped) {
        return None;
    }
    let derated = match trigger {
        DerateTrigger::LengthCollapse => (cur / 8).min(bootstrap_cap).max(floor),
        DerateTrigger::ClampLifted | DerateTrigger::LengthJump => (cur / 8).max(floor),
    };
    (derated < cur).then_some(derated)
}
