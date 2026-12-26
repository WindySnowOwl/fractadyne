//! The live palette mapping: the norm, trap and inside window drains and their pace, the norm maps and equalization, and the pure norm, palette-fade, phase-carry and window-feed functions with their tests.

use super::*;

/// The live half of "the palette mapping moves while the image resolves": decide the
/// mapping ONCE per view and hold it while that view refines. The signature is the set of
/// inputs whose change makes it a genuinely different picture (view center, depth, and the
/// count its pixels run to — a longer run extends real escapes, so re-deciding there is honest);
/// everything else that produces a fresh reading — supersampling stages, tiles, walk
/// refreshes — shares the signature and is held. Pure, so the state machine is testable
/// without a GPU. Rhymes with the offline sequence fix: decide from the VIEW, never from
/// render history.
/// The live-normalization view signature: center, depth, the count the pixels run to and the
/// rotation's bits (`fractadyne_core::rotation_bits`: 0 unturned, which leaves the signature as it
/// was).
///
/// ⭐**The count they RUN to (`pixels_run_to`), not the ask.** A deep view opens on a truncated
/// reference and gets the whole one seconds later, under one ask. With the ask in the signature the
/// first walk's finished reading (at corpus 14, 256,000 of 564,914 iterations: no escapes at all)
/// passed for the view's, so the averaging began the moment the whole reference arrived; averaging
/// re-sends no missed reading, the color range never locked, and every shift of it restarted the
/// average — 350 times in 20 s, for as long as the view was open (2026-12-22).
///
/// ⭐**ONE definition, used by BOTH the frame that submits a reading and the frame that drains it.**
/// Two hand-rolled copies of this expression is how a producer and a consumer come to disagree
/// about what "the same view" means, and the disagreement is invisible until a stale reading adopts.
///
/// ⚠Never returns 0, because `0` is the "nothing echoed back yet" sentinel on the readback sink.
/// The cost is that one signature value in 2^64 collides with another; the benefit is that a real
/// signature can never be mistaken for "no reading".
pub(crate) fn norm_signature(cx: f64, cy: f64, log2mag: f64, run_to: u32, rot_bits: u64) -> u64 {
    let sig = cx.to_bits()
        ^ cy.to_bits().rotate_left(17)
        ^ log2mag.to_bits().rotate_left(34)
        ^ (run_to as u64).rotate_left(51)
        ^ rot_bits.rotate_left(7);
    if sig == 0 { 1 } else { sig }
}

/// Does this reading describe the view that is on screen NOW?
///
/// ⭐⭐**Attribution, not recovery.** The escape-range and gradient readings land 2-3 frames after
/// the render that produced them. Their signature used to be computed from the viewport AT DRAIN
/// TIME, so after a jump the OLD view's in-flight reading was attributed to the NEW view — and the
/// decide-once-and-hold mapping could lock onto a range measured somewhere else entirely. The field
/// case (2026-09-04, an e10000 Misiurewicz jump): a shallow `[6, 191]` adopted and LOCKED for a
/// view whose real escapes sit at `[181573, 182297]`, which under the log mapping is one flat
/// color. `norm_hold_break` heals that within one reading; this stops it happening.
///
/// ⭐**The race is not rare.** Measured over a real `--autodive 24`: 1,569 fresh readings, and
/// **63% carried a signature different from the view on screen**. Nearly all of those are motion,
/// where they are accepted by design — but it is the same in-flight lag that bites when settled.
///
/// ⚠**While INTERACTING, every reading counts.** The view changes each frame, so no reading would
/// ever match and the normalization would starve exactly when it is chasing. Motion already uses
/// an EMA (`NormFeed::Chase`) precisely because its readings are approximate.
/// ⚠**`read_sig == 0` means nothing was echoed yet.** Both readings and their signature are
/// published by the same block of `CounterRead::pump`, so a fresh reading without one can only be a
/// frame armed before the first signature was ever computed. Accepting is the safe fallback for
/// that one startup case, and is what shipped before the signature existed.
pub(crate) fn norm_reading_is_current(read_sig: u64, live_sig: u64, interacting: bool) -> bool {
    interacting || read_sig == 0 || read_sig == live_sig
}

/// Whether a frame is a moving view's one-pass preview that stops short of its walk's end.
pub(crate) fn norm_short_preview(moving: bool, chunk_range: Option<[u32; 2]>, walk_end: u32) -> bool {
    moving && chunk_range.is_some_and(|[_, end]| end < walk_end)
}

/// The signature the readings of a short preview ([`norm_short_preview`]) of the view `view_sig`
/// ([`norm_signature`]) go out under: one of its own, which no still view has.
///
/// ⭐**A preview's reading is complete, and still not the view's.** It IS what the moving view shows,
/// and feeds the colors while it moves. But a reading lands two frames after its pass, so the last
/// preview's can land on the first still frame, under the same center, depth and ask: that view then
/// took it for its own and locked on it. The Julia pane beside corpus 14 opened on the range of a
/// 241x311 preview stopped at 256 iterations (its palette's top at 139 for the picture's 192) in 11 of
/// 12 runs, and a plain 1e4 view of 1,500 iterations with its top at 236 for 455 (2026-12-22).
/// ⚠Only for one that stops short: the still view must then run further, so a range of its own is
/// sure to follow. A preview that ran the whole walk may be the last pass there is.
/// ⚠The step between neighbors is NOT sure to follow: a walk's resolve measures it, and a still one-pass
/// frame has it measured (`MandelbrotParams::measure_step`), but a view drawn in tiles has one only once
/// its last tile is in, and one on a card that cannot run the measuring pass has none. So that much of
/// its own preview's reading is kept (`frame_budget`): thrown away, the alias guard ran on the moving
/// frames' average, and 1 opening in 4 of that 1e4 view came out unnormalized.
pub(crate) fn norm_preview_sig(view_sig: u64) -> u64 {
    const MARK: u64 = 0x5052_4556_4945_57A5;
    // Never the view's own (the mark is not 0), and never 0, "nothing echoed".
    let sig = view_sig ^ MARK;
    if sig == 0 { !view_sig } else { sig }
}

pub(crate) fn norm_feed_decision(sig: u64, prev_sig: u64, locked: bool, interacting: bool) -> NormFeed {
    if interacting {
        return NormFeed::Chase;
    }
    if sig == prev_sig && locked {
        return NormFeed::Hold;
    }
    NormFeed::Adopt
}

/// A held mapping is DEFEASIBLE. Refinement readings (supersampling stages, settle tiles,
/// chunk refreshes) always share the held frame's escape range — that is what makes holding
/// sound. A whole-frame reading DISJOINT from the held window, beyond a generous slack, is
/// therefore not refinement: it is evidence the hold is mapping a DIFFERENT PICTURE than the
/// one on screen, and holding on would freeze a wrong palette until the next signature
/// change. The field case (2026-09-04, an e10000 Misiurewicz jump): a stale in-flight
/// reading can be drained under the NEW view's signature — `nsig` is computed at drain time,
/// the reading belongs to a render submitted frames earlier — so a shallow range like
/// [6, 191] gets adopted and LOCKED for a view whose real escapes sit at [181573, 182297].
/// Under the log mapping that is ln(v−6) over a 0.4% band — ONE FLAT COLOR (linear merely
/// aliases, which is why "without log it works" was the report). The break re-adopts within
/// one reading, healing every variant of the wrong-adopt race; the structural fix (tagging
/// readings with the SUBMITTING frame's signature) is filed in TODO.md.
pub(crate) fn norm_hold_break(held: (f32, f32), reading: (f32, f32)) -> bool {
    let (hlo, hhi) = held;
    let slack = (hhi - hlo).max(1.0) * 4.0;
    reading.1 < hlo - slack || reading.0 > hhi + slack
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_hold.rs"]
mod norm_hold;
#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_attribution.rs"]
mod norm_attribution;

/// Is `target` another PICTURE rather than this one drifting? Then the glide takes it outright.
///
/// ⛔Two distance-based rules were tried first and both fired on ordinary zoom drift, making the
/// worst frame WORSE than no glide at all (449% of the window for `norm_hold_break`'s four widths,
/// 103% for a factor-of-eight ratio): at shallow depth a window 150 iterations wide legitimately
/// changes by a factor of ten across a few octaves. So only a midpoint moved by `JUMP_RATIO`, far
/// beyond any drift measured, counts — a backstop for a discontinuity the feed did not classify.
pub(crate) fn norm_glide_is_reacquire(shown: (f32, f32), target: (f32, f32)) -> bool {
    /// How many times the midpoint must move before this is another picture rather than this one
    /// drifting. Measured drift over an 8-octave glide at 4.0×: a factor of ten.
    const JUMP_RATIO: f32 = 20.0;
    let mid_s = ((shown.0 + shown.1) * 0.5).max(1.0);
    let mid_t = ((target.0 + target.1) * 0.5).max(1.0);
    (mid_t / mid_s).max(mid_s / mid_t) > JUMP_RATIO
}

/// One frame's step of the SHOWN palette window toward the fed target.
///
/// The target moves in steps — one per escape-range reading, every few frames — and each step
/// recolors the whole picture. Gliding turns a step into a drift. ⭐**How fast colors may drift is
/// a question about the EYE, so it is paced in TIME and measured in PALETTE CYCLES**
/// ([`window_change`]): the window closes on its target with a time constant of [`GLIDE_TAU_S`],
/// and no color anywhere in it moves faster than [`PALETTE_MAX_SPEED`] cycles a second.
///
/// ⛔**The glide this replaces was paced per FRAME in window WIDTHS** (15% of the gap, at most 6%
/// of the width, per frame). Six percent of the width is ~0.2 palette cycles at the window's ends
/// at the user's cycle, every frame: on the 2026-10-25 zoom, when the top leapt from 4,650 to
/// 77,527 in 0.8 s, the glide swept the picture through palette cycles at that rate — 6 cycles in
/// the worst second, the strobe in the user's video — and at 120 fps it ran twice as fast as at 60.
///
/// ⭐**A gap of more than [`GLIDE_CUT`] cycles is not glided at all**: sweeping it would pass the
/// picture through every color of the palette. It is taken outright, and the drawn map's change is
/// DISSOLVED (`palette_fade_step`), which passes through blends of two colors instead. Not while a
/// dissolve is still running (`pace.can_cut`), which a cut would cut short: then the glide crawls
/// at the speed limit until it ends.
///
/// ⚠**What snaps is decided by the FEED, not by how far the numbers moved.** The feed classifies
/// its own readings (`norm_feed_decision`): `Adopt` is a settled view deciding its mapping and a
/// hold-break is recovery from a mapping measured somewhere else (`snap`); `Chase` is a moving view
/// tracking its own drift. A snap arrives outright, and is dissolved downstream like a cut.
pub(crate) fn norm_glide_step(shown: Option<(f32, f32)>, target: (f32, f32), snap: bool, pace: NormPace) -> (f32, f32) {
    let Some((slo, shi)) = shown else { return target };
    if snap || !slo.is_finite() || !shi.is_finite() {
        return target;
    }
    if norm_glide_is_reacquire((slo, shi), target) {
        return target; // another picture, not this one drifting
    }
    let shown = (slo, shi);
    if pace.can_cut && window_change(shown, target, pace.shape) > GLIDE_CUT {
        return target; // swept, this would pass through the palette: cut, and dissolve the map
    }
    /// W6 (U58): the residual, as a fraction of the window's width, under which the glide lands
    /// exactly. Geometric alone only approaches, an f32 ulp at a time, and the SSAA average —
    /// whose color signature includes this window — could not begin until it stopped.
    const ARRIVE: f32 = 0.005;
    // A slow frame advances the glide no more than a tenth of a second.
    let dt = pace.dt_s.clamp(0.0, 0.1);
    let a = 1.0 - (-dt / GLIDE_TAU_S).exp();
    let mut next = (slo + (target.0 - slo) * a, shi + (target.1 - shi) * a);
    // The speed limit, in the map's own terms: scale the step down until no color in the window
    // moves faster (the change is nearly linear in a small step; three passes make it so).
    let budget = PALETTE_MAX_SPEED * dt;
    for _ in 0..3 {
        let moved = window_change(shown, next, pace.shape);
        if moved <= budget || moved <= 0.0 {
            break;
        }
        let k = budget / moved * 0.999;
        next = (slo + (next.0 - slo) * k, shi + (next.1 - shi) * k);
    }
    let width = (shi - slo).max(1.0);
    if (target.0 - next.0).abs() <= width * ARRIVE && (target.1 - next.1).abs() <= width * ARRIVE {
        return target;
    }
    next
}

/// One reading's distribution fed to Equalize colors' held one (coloring plan C6), under the window's
/// decision ([`NormFeed`]): adopted outright at rest or when a hold is broken, eased in knot by knot
/// while moving (the window's 0.3), left alone on a hold.
pub(crate) fn eq_feed(
    held: Option<Box<fractadyne_core::coloring::Quantiles>>,
    reading: fractadyne_core::coloring::Quantiles,
    nfeed: NormFeed,
    hold_broken: bool,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    match (nfeed, held) {
        (NormFeed::Hold, Some(h)) if !hold_broken => Some(h),
        (NormFeed::Chase, Some(mut h)) => {
            for (a, b) in h.iter_mut().zip(reading.iter()) {
                *a += 0.3 * (*b - *a);
            }
            Some(h)
        }
        _ => Some(Box::new(reading)),
    }
}

/// One frame of the distribution Equalize colors SHOWS (coloring plan C6), toward the fed one: each
/// knot closes on its target with the window's time constant ([`GLIDE_TAU_S`]), so a reading's step
/// reaches the screen as a drift; taken outright on a snap (the window's own), when nothing was
/// shown, and once within half a percent of the distribution's width, so it lands. `None` with
/// nothing fed, as the window is.
pub(crate) fn eq_glide(
    shown: Option<Box<fractadyne_core::coloring::Quantiles>>,
    fed: Option<&fractadyne_core::coloring::Quantiles>,
    snap: bool,
    dt_s: f32,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    let fed = fed?;
    let Some(mut q) = shown.filter(|_| !snap) else { return Some(Box::new(*fed)) };
    let width = (fed[fed.len() - 1] - fed[0]).abs().max(1.0);
    let a = 1.0 - (-dt_s.clamp(0.0, 0.1) / GLIDE_TAU_S).exp();
    let mut far = 0.0f32;
    for (s, t) in q.iter_mut().zip(fed.iter()) {
        *s += (*t - *s) * a;
        far = far.max((*t - *s).abs());
    }
    if far <= width * 0.005 {
        return Some(Box::new(*fed));
    }
    // Never decreasing, whatever rounding did.
    for i in 1..q.len() {
        q[i] = q[i].max(q[i - 1]);
    }
    Some(q)
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/eq_feed_tests.rs"]
mod eq_feed_tests;

/// Time constant of the palette window's glide, seconds: a reading's step is two-thirds closed in
/// this long. Short enough to track a zoom's own drift within a few percent of the window (the
/// user's 2026-10-25 dive grew its window ~8% a second), long enough that a step reads as a drift.
pub(crate) const GLIDE_TAU_S: f32 = 0.2;
/// The fastest the glide may move any color in the window, palette cycles per second. The user's
/// strobe moved them six times faster; a zoom's own drift moved them well under one.
pub(crate) const PALETTE_MAX_SPEED: f32 = 1.5;
/// A gap between the shown window and its target, in palette cycles, past which the glide cuts
/// (and the drawn map dissolves) rather than sweeping the picture through the palette.
pub(crate) const GLIDE_CUT: f32 = 1.0;

/// What a palette window's colors depend on besides the window: how many palette sweeps span it
/// (`0.5 + cycle·6`, as [`FractadyneApp::norm_map_for`]) and whether the log form is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormShape {
    pub(crate) sweeps: f32,
    /// The user's curve (C2); a linear one takes the log form past `NORM_LOG_AUTO_RATIO`.
    pub(crate) transfer: fractadyne_core::coloring::Transfer,
}

/// How one frame may move a palette window: its time step, the coloring, and whether it may cut
/// (no dissolve under way).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormPace {
    pub(crate) dt_s: f32,
    pub(crate) shape: NormShape,
    pub(crate) can_cut: bool,
}

/// The palette coordinate (cycles, without the user's offset) of escape value `v` under window `w`
/// — the map [`FractadyneApp::norm_map_for`] builds, linear or log.
pub(crate) fn window_phase(w: (f32, f32), v: f32, s: NormShape) -> f32 {
    let (mn, mx) = (w.0 as f64, w.1 as f64);
    let v = v as f64;
    let p = if let t @ (fractadyne_core::coloring::Transfer::Sqrt | fractadyne_core::coloring::Transfer::Cbrt | fractadyne_core::coloring::Transfer::Root4 | fractadyne_core::coloring::Transfer::Log | fractadyne_core::coloring::Transfer::LogLog | fractadyne_core::coloring::Transfer::Square) =
        norm_map_transfer(w.0, w.1, s.transfer)
    {
        let span = t.apply(mx - mn).max(1.0e-6);
        s.sweeps as f64 / span * t.apply(v - mn)
    } else {
        s.sweeps as f64 * (v - mn) / (mx - mn).max(1.0e-6)
    };
    p as f32
}

/// How far, in palette cycles, changing window `a` to `b` moves the color of the escape values
/// both describe, as the screen shows it: the phase is carried (`phase_carry_step`), so the change
/// at `b`'s middle value is not seen, and a window that only SLIDES moves no color at all. The
/// largest change relative to the middle's, over both windows' ends and points between, spaced
/// finely near the floor, where a log map is steepest.
pub(crate) fn window_change(a: (f32, f32), b: (f32, f32), s: NormShape) -> f32 {
    if a == b {
        return 0.0;
    }
    let (lo, hi) = (a.0.min(b.0), a.1.max(b.1));
    let mid = (b.0 + b.1) * 0.5;
    let at_mid = window_phase(b, mid, s) - window_phase(a, mid, s);
    const AT: [f32; 9] = [0.001, 0.003, 0.01, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9];
    [a.0, a.1, b.0, b.1]
        .into_iter()
        .chain(AT.iter().map(|x| lo + (hi - lo) * x))
        .map(|v| (window_phase(b, v, s) - window_phase(a, v, s) - at_mid).abs())
        .fold(0.0, f32::max)
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_glide.rs"]
mod norm_glide;

/// The palette window a view was last drawn with (`Perf::norm_drawn`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawnNorm {
    /// The window drawn, (lo, hi).
    pub(crate) win: (f32, f32),
    /// The window wanted when it was drawn, and whether a held picture wanted it.
    want: (f32, f32),
    held: bool,
    /// The drawn window reached the wanted one and follows it exactly from then on.
    tracking: bool,
}

impl DrawnNorm {
    /// The drawn window has reached the window its picture wants.
    pub(crate) fn arrived(&self) -> bool {
        self.tracking
    }
}

/// ⭐One frame of the drawn palette window. Each picture on screen wants a window: the live one
/// (`norm_shown`, which glides by itself), or a held picture's own frozen one (U43), which a worker
/// frame going into the hold brings with it. When the picture on screen changes source the wanted
/// window jumps, and drawing it at once snapped the palette: on a 16-octave glide at 2^103 with a
/// same-card worker, 12 frame-to-frame phase steps of more than 0.05 of a palette cycle (to 0.11),
/// each a worker frame entering the hold; without the worker, one of 0.25 where a held picture gave
/// way to a live one (2026-10-21, the `palette` trace). So a change of source glides at the live
/// window's own pace (`norm_glide_step`, `pace`) until it arrives — or, more than a palette cycle
/// away, is cut, and the drawn map dissolves (`palette_fade_step`) — and only then tracks the wanted
/// window exactly: a live view gains no lag. `None` wanted (classic coloring) draws no window.
pub(crate) fn drawn_norm_step(prev: Option<DrawnNorm>, want: Option<(f32, f32)>, held: bool, pace: NormPace) -> Option<DrawnNorm> {
    let want = want?;
    let Some(p) = prev else { return Some(DrawnNorm { win: want, want, held, tracking: true }) };
    // Another source: held for live or the other way, or a new held picture (a held one's window
    // never moves while it is served).
    let switched = p.held != held || (held && p.want != want);
    if p.tracking && !switched {
        return Some(DrawnNorm { win: want, want, held, tracking: true });
    }
    let win = norm_glide_step(Some(p.win), want, false, pace);
    Some(DrawnNorm { win, want, held, tracking: win == want })
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/drawn_norm.rs"]
mod drawn_norm;

/// How long a dissolve between two kinds of palette map takes, seconds.
pub(crate) const PALETTE_FADE_S: f32 = 0.4;

/// A view's palette maps for dissolving between them (`Perf::palette_fade`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaletteFadeState {
    /// The map the last frame was drawn under, whether it was a normalized one, and the user's
    /// coloring then (`norm_user_sig`).
    last: Option<(NormMap, bool, u64)>,
    /// The dissolve under way: the map it fades from, and that map's remaining weight.
    fade: Option<(NormMap, f32)>,
}

/// ⭐One frame of the palette dissolve. The drawn window (`drawn_norm_step`) glides within one kind
/// of map, but the KIND can change too: "Normalize deep colors" switches the normalized map on or
/// off as the field starts or stops aliasing, and a normalized map turns from linear to log as its
/// range grows heavy-tailed. No window joins two kinds, and interpolating their parameters would
/// sweep the colors through many palette cycles; drawn at once it is a cut, measured as one phase
/// step of 0.22–0.33 of a palette cycle near the end of a 16-octave glide (2026-10-21). So a change of
/// kind starts a dissolve from the last frame's map, which the color pass blends in with a weight
/// falling from 1 to 0 over [`PALETTE_FADE_S`]. The user's own coloring changing snaps instead, as
/// every color control does. Returns the new state and the fade this frame draws.
///
/// ⭐**So does a JUMP within one kind.** A normalized map whose window is cut (`norm_glide_step`
/// past [`GLIDE_CUT`], a settled view adopting its mapping, a hold broken, a held picture far from
/// the live one) recolors the picture by up to several palette cycles in one frame — the cut the
/// glide exists to avoid. Any frame whose map moves a color of the drawn window `win` by more than
/// [`PALETTE_JUMP`] cycles ([`map_change`]) dissolves from the last frame's map, unless a dissolve
/// more than half done is still running: restarting it then would drop most of ITS old map at once.
pub(crate) fn palette_fade_step(
    st: PaletteFadeState,
    map: NormMap,
    normalized: bool,
    user_sig: u64,
    dt_s: f32,
    win: Option<(f32, f32)>,
) -> (PaletteFadeState, fractadyne_gpu::PaletteFade) {
    // A slow frame advances the dissolve no more than a tenth of a second.
    let dt = dt_s.clamp(0.0, 0.1);
    let mut fade = st.fade.and_then(|(m, w)| {
        let w = w - dt / PALETTE_FADE_S;
        (w > 0.0).then_some((m, w))
    });
    if let Some((prev, was_normalized, sig)) = st.last {
        if sig != user_sig {
            fade = None;
        } else if was_normalized != normalized
            || prev.mode != map.mode
            || prev.eq.is_some() != map.eq.is_some()
            || (normalized
                && fade.is_none_or(|(_, w)| w < 0.5)
                && win.is_some_and(|w| map_change(&prev, &map, w) > PALETTE_JUMP))
        {
            fade = Some((prev, 1.0));
        }
    }
    let out = fade.map_or(fractadyne_gpu::PaletteFade::default(), |(m, w)| fractadyne_gpu::PaletteFade {
        weight: w,
        cycle: m.cycle,
        offset: m.offset,
        mode: m.mode,
        lo: m.lo,
        equalize: m.eq,
    });
    (PaletteFadeState { last: Some((map, normalized, user_sig)), fade }, out)
}

impl PaletteFadeState {
    /// The weight left to the dissolve under way, 0 with none.
    pub(crate) fn weight(&self) -> f32 {
        self.fade.map_or(0.0, |(_, w)| w)
    }
}

/// A frame-to-frame change of map, in palette cycles, past which the change is dissolved rather
/// than drawn: well above what the glide moves in a frame ([`PALETTE_MAX_SPEED`] × 1/60 s ≈ 0.025;
/// at 10 fps, 0.15), well below the cuts it exists for (the 2026-10-25 settle snapped 0.67).
pub(crate) const PALETTE_JUMP: f32 = 0.2;

/// A view's palette PHASE carried from frame to frame (`Perf::palette_phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PhaseCarry {
    /// The last frame's map before the carry, its window, and the user's coloring then.
    last: Option<(NormMap, (f32, f32), u64)>,
    /// Palette cycles added to the map's offset, within half a cycle either way.
    debt: f32,
}

impl PhaseCarry {
    /// The phase this view carries now, cycles.
    pub(crate) fn debt(&self) -> f32 {
        self.debt
    }
}

/// How fast a view at rest gives back the phase it carried while moving, palette cycles a second:
/// at most half a cycle, so a stop settles within a second.
pub(crate) const PHASE_SETTLE_SPEED: f32 = 0.6;

/// ⭐One frame of the carried palette PHASE. A normalized map pins the palette to its window's floor
/// (`norm_map_for`: the floor is palette position 0), so while a zoom slides the window up, every
/// color in the picture rotates through the palette even when nothing else about the picture
/// changes: on the 2026-10-25 path, two palette cycles a second of the drift were the window
/// SLIDING, a tenth of one its WIDENING. Only the window's width matters to what normalization is
/// for — the palette's DENSITY, cycles per iteration — and the palette repeats, so its phase is
/// free. So the phase is carried: each frame adds to the map's offset whatever keeps the color of
/// the window's middle value where the last frame drew it. A slide then recolors nothing (each
/// escape value keeps its color as its feature moves across the screen, as under a fixed palette);
/// a widening recolors values in proportion to their distance from the middle.
///
/// The carry is kept within half a cycle (a whole cycle is invisible), and a view at rest gives it
/// back at [`PHASE_SETTLE_SPEED`], so a still picture is colored by its view alone, the same
/// however it was reached — a uniform rotation of at most half a cycle after a stop. Classic
/// coloring, a change of map kind (dissolved by `palette_fade_step`) and the user's own coloring
/// changing carry nothing. Returns the new state and the phase to add to this frame's offset.
pub(crate) fn phase_carry_step(
    st: PhaseCarry,
    map: NormMap,
    win: Option<(f32, f32)>,
    user_sig: u64,
    at_rest: bool,
    dt_s: f32,
) -> (PhaseCarry, f32) {
    let Some(w) = win else { return (PhaseCarry::default(), 0.0) };
    // ⚠The map as the shader colors it, curve and all (`NormMap::coord`): read as linear, a
    // square-root map's middle value moved 0.08 of a cycle in one frame of a widening deep window
    // (2026-11-23, C2's curves).
    let coord = |m: &NormMap, v: f64| m.coord(v);
    let mut debt = match st.last {
        Some((prev, _, sig)) if sig == user_sig && prev.mode == map.mode && prev.eq.is_some() == map.eq.is_some() => {
            let mid = (w.0 as f64 + w.1 as f64) * 0.5;
            let d = coord(&prev, mid) + st.debt as f64 - coord(&map, mid);
            (d - d.round()) as f32
        }
        _ => 0.0,
    };
    if at_rest {
        let step = PHASE_SETTLE_SPEED * dt_s.clamp(0.0, 0.1);
        debt = if debt.abs() <= step { 0.0 } else { debt - step.copysign(debt) };
    }
    (PhaseCarry { last: Some((map, w, user_sig)), debt }, debt)
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/phase_carry.rs"]
mod phase_carry;

/// How far, in palette cycles, changing map `a` to `b` moves the color of the escape values in
/// window `w`: the largest change over its ends and points between, spaced finely near the floor.
/// Whole cycles are no change — the palette repeats, and the carried phase (`phase_carry_step`)
/// wraps by exactly one — so the change at the window's middle counts only to its nearest whole
/// cycle's distance.
pub(crate) fn map_change(a: &NormMap, b: &NormMap, w: (f32, f32)) -> f32 {
    // As the shader colors it (`NormMap::coord`): read as linear, a square-root map cut to another
    // floor changed by nothing and was drawn as a snap (2026-11-23).
    let coord = |m: &NormMap, v: f64| m.coord(v);
    let (lo, hi) = (w.0 as f64, w.1 as f64);
    let mid = (lo + hi) * 0.5;
    let whole = (coord(b, mid) - coord(a, mid)).round();
    const AT: [f64; 11] = [0.0, 0.001, 0.003, 0.01, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    AT.iter()
        .map(|x| lo + (hi - lo) * x)
        .map(|v| (coord(b, v) - coord(a, v) - whole).abs())
        .fold(0.0, f64::max) as f32
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/palette_fade.rs"]
mod palette_fade;

/// Lower bound for the held-frame reprojection scale — how far the last good frame may be MAGNIFIED
/// while a fresh reference builds. `jumped` means a jump stands between the held frame and the view
/// (`frame_plan::hold_jump_next`); see [`crate::tunables::HELD_JUMP_MAX_OCT`] for why the two cases
/// differ.
///
/// ⚠**One definition, one caller.** The freeze path, a worker frame's transform and the two
/// `hold_uv` snapshots (the settled hold gate and the pinned-refresh display gate) all describe the
/// SAME transform; if their floors disagreed the display would contradict its own bookkeeping, so
/// the policy lives here and all four take it through `frame_plan::hold_transform`
/// (`FractadyneApp::hold_transform_for`), which also says which bound applied. ⚠It bounds the
/// SCALE only: the offset stays at the true scale, or the bounded frame lands off the screen.
pub(crate) fn hold_scale_floor(jumped: bool) -> f32 {
    if jumped {
        (-crate::tunables::HELD_JUMP_MAX_OCT as f32).exp2()
    } else {
        9.094_947e-13 // 2^-40 — f32 has room to spare, and a dive must keep its true scale
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/hold_scale_floor_tests.rs"]
mod hold_scale_floor_tests;

/// ⭐**0.5 is Nyquist.** A palette step of more than half a period between neighboring pixels
/// cannot be resolved on screen — past that the banding IS noise. This is the per-PAIR limit; how
/// much of the frame must pass it before the guard engages is `tunables::ALIAS_FRACTION_LIMIT`.
pub(crate) const ALIAS_PHASE_LIMIT: f32 = 0.5;

/// The share of a frame's sampled pixel pairs whose palette step passes Nyquist — the statistic the
/// live-normalization guard decides on.
///
/// `hist` is the frame's step histogram as FRACTIONS of all sampled pairs (bucket 0 = steps under
/// one iteration, bucket `b ≥ 1` = `[2^(b-1), 2^b)`, the last open-ended; see
/// `fractadyne_gpu::CTR_GRAD_HIST`). A pair aliases when its step times `cycle` (palette periods per
/// iteration) exceeds `phase_limit` periods, i.e. when the step exceeds `phase_limit / cycle`. The
/// bucket that threshold falls in is split LOG-uniformly, which is what a log₂ bucket assumes.
///
/// ⭐⭐**Why a fraction and not a mean.** The mean step was diluted by any smooth region in the same
/// frame: a 1.08e66 Julia panel, half cream exterior and half dense body, measured a mean phase of
/// 0.494 against a 0.5 limit and was declined while visibly speckling (2026-09-19). A fraction does
/// not care what the rest of the frame is doing — a body that aliases is counted as aliasing.
pub(crate) fn alias_fraction(
    hist: &[f32; fractadyne_gpu::GRAD_HIST_BUCKETS],
    cycle: f32,
    phase_limit: f32,
) -> f32 {
    let n = fractadyne_gpu::GRAD_HIST_BUCKETS;
    if !(cycle > 0.0) || !(phase_limit > 0.0) {
        return 0.0; // no palette advance ⇒ no step can alias (and guards the division)
    }
    let step = phase_limit / cycle; // the Nyquist step, in iterations per pixel
    if !step.is_finite() {
        return 0.0;
    }
    // Which bucket the threshold falls in, and how much of that bucket lies above it.
    let (b, above_in_b) = if step < 1.0 {
        // Bucket 0 is [0, 1): linear, since a log split has no bottom to anchor to.
        (0usize, (1.0 - step).clamp(0.0, 1.0))
    } else {
        let lg = step.log2();
        let b = (1 + lg.floor() as usize).min(n - 1);
        // Upper edge of bucket b is 2^b; the open last bucket is treated as one more octave wide.
        let above = (b as f32 - lg).clamp(0.0, 1.0);
        (b, above)
    };
    hist[b] * above_in_b + hist[b + 1..].iter().sum::<f32>()
}

/// The aliasing share a view must pass to be normalized: `at_rest`, its colors decided from its own
/// finished picture; `was_normalized`, the verdict it last rested with.
///
/// ⭐**A moving view keeps the verdict it rested with** until its readings fall clearly below the limit
/// ([`ALIAS_FRACTION_KEEP`](crate::tunables::ALIAS_FRACTION_KEEP)). A moving frame is a preview, reduced
/// and cut short, and reads 0.7 to 0.8 of what its view does at rest: at one limit for both, a view just
/// over it took the classic colors as each motion began and gave them back as it ended (2026-12-23: 3
/// changes in 8 short taps of zoom). At rest the limit is the limit, so a still picture's colors never
/// depend on how the view was reached.
pub(crate) fn alias_limit(at_rest: bool, was_normalized: bool) -> f32 {
    if was_normalized && !at_rest {
        crate::tunables::ALIAS_FRACTION_KEEP
    } else {
        crate::tunables::ALIAS_FRACTION_LIMIT
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/alias_fraction_tests.rs"]
mod alias_fraction_tests;

pub(crate) fn norm_window_feed(
    acc: Option<(f32, f32)>,
    reading: (f32, f32),
    mid_walk: bool,
    ema: Option<(f32, f32)>,
) -> (Option<(f32, f32)>, Option<(f32, f32)>) {
    let widened = match acc {
        Some((amn, amx)) => (amn.min(reading.0), amx.max(reading.1)),
        None => reading,
    };
    if mid_walk {
        (Some(widened), ema)
    } else {
        let fed = match ema {
            Some((emn, emx)) => (emn + 0.3 * (widened.0 - emn), emx + 0.3 * (widened.1 - emx)),
            None => widened,
        };
        (None, Some(fed))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_window.rs"]
mod norm_window;

/// The escaped values' quantile function in an iteration buffer (channel 0 = smooth count, < 0 the
/// inside; coloring plan C6), from every pixel up to 2M of them and an even stride past that.
pub(crate) fn buffer_quantiles(pixels: &[f32]) -> Option<fractadyne_core::coloring::Quantiles> {
    const MAX_SAMPLES: usize = 2_000_000;
    let n = pixels.len() / 4;
    let stride = n.div_ceil(MAX_SAMPLES).max(1);
    let mut v: Vec<f32> = pixels.chunks_exact(4).step_by(stride).map(|p| p[0]).filter(|x| *x >= 0.0 && x.is_finite()).collect();
    v.sort_unstable_by(f32::total_cmp);
    fractadyne_core::coloring::quantiles_of_sorted(&v)
}

/// The escape range a reading may feed to the palette window.
///
/// A reading that describes the whole picture on screen (`complete` — see
/// `MandelbrotParams::norm_complete`) is taken as it is. A mid-walk one is not a smaller copy of
/// the frame's range: its FLOOR is exact (the lowest escapes finish in the first pass that escapes
/// anything) but its TOP is only as high as the walk has reached. Against `fed`, a window measured
/// at the same picture, it may therefore raise the top and never lower it. With nothing fed for
/// this picture there is nothing better, and it is taken as it is.
///
/// ⭐⭐This is what the "breathing" palette was (2026-09-19, a 2e13 autopilot dive, normalize on):
/// a moving view's chunked walk restarts at every refresh, so fed as whole-frame ranges its
/// readings made the window's top a sawtooth — 1,758 → 3,150 → 6,582 → 10,238, then back to
/// 1,758, about 2.5 times a second — and the EMA and the glide turned the sawtooth into a steady
/// swell and shrink of every color on screen.
pub(crate) fn norm_reading_bound(
    reading: (f32, f32),
    complete: bool,
    fed: Option<(f32, f32)>,
) -> (f32, f32) {
    match fed {
        Some((_, top)) if !complete => (reading.0, reading.1.max(top)),
        _ => reading,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_partial.rs"]
mod norm_partial;

/// One escape-range reading fed to a window under the feed's decision ([`NormFeed`]): the rules
/// the escape range has always followed, shared by the palette's window (`Perf::norm_pal`) so the
/// two lock, hold and re-adopt together.
/// - `Hold`: unchanged, unless the reading broke the hold (`hold_broken`, judged on the escape
///   range by [`norm_hold_break`]): then the reading, outright.
/// - `Adopt` of a reading covering the whole picture: the reading, outright.
/// - `Adopt` mid-walk: the view's range so far, widened against the window in force when that
///   window describes this picture ([`norm_reading_bound`]) — the same view, or one a zoom just
///   came to rest on — and taken as it is after a jump to somewhere else.
/// - `Chase`: the 0.3 EMA ([`norm_window_feed`]) of the reading, a mid-walk one only raising the top.
pub(crate) fn norm_feed_window(
    win: Option<(f32, f32)>,
    reading: (f32, f32),
    nfeed: NormFeed,
    complete: bool,
    same_view: bool,
    hold_broken: bool,
) -> Option<(f32, f32)> {
    match nfeed {
        NormFeed::Hold if hold_broken => Some(reading),
        NormFeed::Hold => win,
        NormFeed::Adopt if complete => Some(reading),
        NormFeed::Adopt => {
            let fed = win.filter(|&f| same_view || !norm_glide_is_reacquire(f, reading));
            Some(norm_reading_bound(reading, false, fed))
        }
        NormFeed::Chase => {
            let reading = norm_reading_bound(reading, complete, win);
            norm_window_feed(None, reading, false, win).1.or(win)
        }
    }
}

/// The palette window's TOP for a reading `[mn, mx]`: the escape value by which fraction `q`
/// (`NORM_TOP_QUANTILE`) of the frame's sampled pixels had escaped, from its fine histogram
/// (`fractadyne_gpu::CTR_NORM_HIST`), kept inside the reading. `q` = 1, no histogram, or too few
/// samples to be a statistic: `mx`, the top of the range.
///
/// ⭐⭐**The top was the slowest pixel, and with any interior in view the slowest pixels escape
/// just under the iteration ask.** A user's zoom to 2^127 (2026-10-25): from 2^93, where a minibrot
/// entered the view, the window's top sat at 91-100% of the ask while 99% of the picture escaped
/// within ~2,500 iterations of its bottom — 77,000 wide, so the picture sat in the first 12% of the
/// palette (black to dark red) and every rise of the ask re-spread it; the jump from 4,650 to 77,527
/// in 0.8 s is the strobe the user saw. The pixels above the quantile keep cycling through the
/// palette at the same density, as every value above a window always has.
pub(crate) fn norm_palette_top(mn: f32, mx: f32, hist: Option<&fractadyne_gpu::NormHist>, q: f64) -> f32 {
    /// Fewer samples than this and a quantile is not a statistic.
    const MIN_SAMPLES: u64 = 64;
    if !(q < 1.0) {
        return mx;
    }
    match hist.filter(|h| h.total() >= MIN_SAMPLES).and_then(|h| h.quantile(q)) {
        Some(t) if t.is_finite() => (t as f32).clamp(mn, mx),
        _ => mx,
    }
}

/// The fine escape histogram's quantiles for the `norm range` trace: where the picture escapes,
/// which the palette window's top is taken from.
pub(crate) fn norm_hist_summary(hist: Option<&fractadyne_gpu::NormHist>) -> String {
    match hist.filter(|h| h.total() > 0) {
        Some(h) => {
            let q = |p: f64| h.quantile(p).unwrap_or(0.0);
            format!(
                "q50 {:.0} q90 {:.0} q98 {:.0} q99 {:.0} q995 {:.0} n {} base {:.0}",
                q(0.5),
                q(0.9),
                q(0.98),
                q(0.99),
                q(0.995),
                h.total(),
                h.base
            )
        }
        None => "q none".to_string(),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_palette_top.rs"]
mod norm_palette_top;

/// The regional license: how many iterations one settled pass may cover in this cursor BAND.
/// A priced band licenses ×1.25 growth on its best accepted size; an unpriced band inherits HALF
/// its predecessor's license — a cliff can only halve into new territory, never jump — and the
/// very first band starts at the floor. (See `chunk_band_update` for how prices become licenses,
/// and the CHUNK_BANDS tunable for why the ledger is regional at all.)
/// The series-approximation skip this frame can actually USE, given its iteration budget.
///
/// ⭐⭐**SA IS ALL-OR-NOTHING.** It hands the shader the orbit state AT iteration `skip`, so the
/// shader seeds `iter = sa_skip` and then runs `loop { if (iter >= max_iter) { break; } … }`.
/// A skip at or past `max_iter` therefore breaks the loop on entry: every pixel exits with
/// `iter >= max_iter`, is classified as max-iter-exhausted, and colors as INTERIOR. **The whole
/// frame renders BLACK.**
///
/// ⛔That is a real field report (2026-08-25, dual view at 6.2e39×): toggling "Auto-scale
/// iterations with zoom" dropped the budget to **224,000** while the cached reference still
/// carried **`sa_skip = 266,796`**, and the Mandelbrot pane went solid black. The skip is computed
/// against the REFERENCE's orbit length (`series_skip(.., orbit_iter, ..)`), not against this
/// frame's budget, so any change that lowers the budget without rebuilding the reference can
/// invert the two.
///
/// ⭐**Refusing the skip is CORRECT, not a degradation**: without it the frame simply iterates
/// from 0 to `max_iter` the ordinary way and produces the right image, just more slowly. Clamping
/// the skip instead would be WRONG — the coefficients describe the orbit at `skip`, so a truncated
/// skip would seed the wrong state.
/// Does the auto-normalized palette map take the LOG form for this escape range?
///
/// The user's "Log color scale" forces it; a HEAVY-TAILED range takes it regardless. See the note
/// at the call site: linear is right for a narrow high band (the deep field the feature exists
/// for) and badly wrong for a skewed one, where it buries the whole visible exterior in a fraction
/// of a percent of the palette.
///
/// ⭐**Ratio, not span.** `[45075, 63736]` is wide in absolute terms and must stay LINEAR;
/// `[1, 7925]` is narrower in absolute terms and must not. Only the ratio separates them.
/// Whether a settled view with no tile grid for its current picture arms one now (`build_params`):
/// once its budget has converged, before it has any budget at all, whenever the iteration count is
/// the user's, and whenever the frame cannot walk (`walk_possible`: orbit statistics, a
/// non-resumable formula, a device without the state targets), for which tiles are the only way to
/// native resolution. An auto-iteration view that can walk waits for convergence, so its tiles do
/// not starve the adaptive boost of whole-frame readings. The reasons for each are at the call.
pub(crate) fn settle_grid_arms(budget_ok: bool, budget: u64, auto_iter: bool, walk_possible: bool) -> bool {
    budget_ok || budget == 0 || !auto_iter || !walk_possible
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/settle_grid_arms_tests.rs"]
mod settle_grid_arms_tests;

/// The orbit trap's palette window after a reading `new` (`fractadyne_gpu::trap_window`): taken
/// when there is none yet, or when either end moved by more than [`TRAP_WINDOW_HOLD`] of the
/// window; otherwise the window held is kept.
///
/// ⭐**Why it holds.** A view at rest refines by supersampling, which moves every sample a little
/// each frame, so the quantiles wobble by a bucket or two from frame to frame. Followed, each wobble
/// would be a new palette map, and the supersampled average restarts on any change of map
/// (`accum_color_sig`): it would never finish. A real change of view moves the ends far more.
///
/// ⭐⭐**At rest on the view it was taken for (`held`), only [`TRAP_WINDOW_BREAK`] moves it.** The
/// 0.5% and 99.5% quantiles sit in the histogram's thin tails, where the next value can be a long
/// way off: a Multibrot 8 view at 2^79 and 250,000 iterations read its top as 14.58 or 14.89 from
/// one supersample to the next, 6.5% of its 4.6-wide window, past the 5% hold every time. Each
/// flip glided the drawn window for a second, every frame of the glide restarted the average, and
/// the next flip came before it finished: the spinner never stopped (2026-11-07). A view at rest
/// is one picture, so its window is decided once and held, as the escape window is
/// (`norm_feed_decision`); a reading that moves an end by a quarter of the window is a different
/// picture (a window taken before the reference arrived) and replaces it.
pub(crate) fn trap_window_feed(old: Option<(f32, f32)>, new: (f32, f32), held: bool) -> (f32, f32) {
    match old {
        Some((lo, hi)) => {
            let share = if held { TRAP_WINDOW_BREAK } else { TRAP_WINDOW_HOLD };
            let tol = share * (hi - lo).max(1.0 / 16.0);
            if (new.0 - lo).abs() > tol || (new.1 - hi).abs() > tol {
                new
            } else {
                (lo, hi)
            }
        }
        None => new,
    }
}

/// A reading of the trap's or the inside's values, as far as its say over their window goes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueReading {
    /// Nothing is moving the view.
    pub at_rest: bool,
    /// It covers its frame's whole ask, not a walk part-way.
    pub whole: bool,
    pub rank: ReadingRank,
}

/// The trap's or the inside's window `old` after a reading `new`. `held`: the window was taken at rest
/// on this same view.
///
/// ⭐**The first whole reading of a view at rest is taken as it is**, as the escape range's is
/// (`norm_feed_decision`). The 5% a moving view's window may lag by ([`trap_window_feed`]) was kept once
/// it stopped, so a view's colors depended on the way there: 3% of the window apart, two openings of one
/// Orbit shape view differed by more than 24 levels on 65% of their pixels (2026-12-25).
pub(crate) fn value_window_feed(old: Option<(f32, f32)>, new: (f32, f32), held: bool, r: ValueReading) -> (f32, f32) {
    match (r.rank, old) {
        (ReadingRank::Decides, _) => new,
        (ReadingRank::Decided, Some(w)) if held => w,
        _ if r.at_rest && r.whole && !held => new,
        _ => trap_window_feed(old, new, held),
    }
}

/// The orbit trap's distribution Equalize colors holds after a reading (coloring plan C6c), under
/// its window's decision ([`trap_window_feed`]): the reading's when the window was taken with it
/// (`window_taken`) or none is held yet; else the one held (a held window's picture is decided, and
/// so is its spread of colors). A reading without a distribution changes nothing.
pub(crate) fn trap_dist_feed(
    held: Option<Box<fractadyne_core::coloring::Quantiles>>,
    reading: Option<fractadyne_core::coloring::Quantiles>,
    window_taken: bool,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    match (reading, held) {
        (Some(q), None) => Some(Box::new(q)),
        (Some(q), Some(_)) if window_taken => Some(Box::new(q)),
        (_, held) => held,
    }
}

/// How far either end of the orbit trap's window must move, as a share of the window, before a
/// reading replaces it ([`trap_window_feed`]).
pub(crate) const TRAP_WINDOW_HOLD: f32 = 0.05;

/// The palette sweeps the inside's fitted window spans (C4): the research prototype's 1.5, which
/// drew the point trap's concentric shading with its bright nuclei.
pub(crate) const INSIDE_FIT_CYCLES: f32 = 1.5;

/// The inside's palette map for its window `(lo, hi)` of trap values (C4): `(cycle, offset)` so
/// that `lo` lands at the palette's offset and `hi` [`INSIDE_FIT_CYCLES`] sweeps later. A window
/// narrower than one histogram bucket is taken as one bucket wide.
pub(crate) fn inside_fit_map(lo: f32, hi: f32, offset: f32) -> (f32, f32) {
    let cycle = INSIDE_FIT_CYCLES / (hi - lo).max(1.0 / fractadyne_gpu::TRAP_HIST_PER_UNIT);
    (cycle, offset - lo * cycle)
}

/// The same, for a view at rest on the view its window was taken for ([`trap_window_feed`]'s
/// `held`): a quarter of the window.
pub(crate) const TRAP_WINDOW_BREAK: f32 = 0.25;

#[cfg(test)]
#[path = "../../tests/unit/render/norm/trap_window_feed_tests.rs"]
mod trap_window_feed_tests;

/// Whether method `m` colors by values its frame's own histogram fits (`CTR_TRAP_HIST`, read in
/// `trap_window_drain`): the orbit trap's distances, and the orbit's shape, which shares the
/// histogram (coloring plan F3). The fit is on for it when [`FractadyneApp::own_fit_on`].
pub(crate) fn fits_own_values(m: crate::ColorMethod) -> bool {
    matches!(
        m,
        crate::ColorMethod::OrbitTrap | crate::ColorMethod::OrbitShape
    )
}

/// The palette windows, fed and shown, that COLOR a frame, and so the ones its supersampled average
/// restarts for (`FractadyneApp::accum_windows`): the escape windows, except under the orbit trap,
/// which colors by its own values — its window with "Always fit range" (`fit`), none without
/// (`FractadyneApp::live_norm_window`).
///
/// ⭐The escape window goes on being measured under the orbit trap and moves as the samples do;
/// counted, it restarted the average of a picture it did not color, and so did the trap's own
/// window with the box unticked (2026-11-07).
pub(crate) fn coloring_windows(
    orbit_trap: bool,
    fit: bool,
    escape: [Option<(f32, f32)>; 2],
    trap: [Option<(f32, f32)>; 2],
) -> [Option<(f32, f32)>; 2] {
    if !orbit_trap {
        escape
    } else if fit {
        trap
    } else {
        [None, None]
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/coloring_windows_tests.rs"]
mod coloring_windows_tests;

/// The curve a normalized map of `[mn, mx]` takes under the user's `t`: theirs, but for Linear
/// over a heavy-tailed range (past [`NORM_LOG_AUTO_RATIO`]), which takes the log form (it always
/// has: a linear map there spends the palette on a thin shell).
pub(crate) fn norm_map_transfer(mn: f32, mx: f32, t: fractadyne_core::coloring::Transfer) -> fractadyne_core::coloring::Transfer {
    if t == fractadyne_core::coloring::Transfer::Linear && mx > mn.max(1.0) * NORM_LOG_AUTO_RATIO {
        fractadyne_core::coloring::Transfer::Log
    } else {
        t
    }
}

/// The span of a normalized window `range` wide through the curve `t`, as its map divides the
/// sweeps by: log's as it always was (in f32), the others through `Transfer::apply`.
pub(crate) fn curve_span(range: f32, t: fractadyne_core::coloring::Transfer) -> f32 {
    match t {
        fractadyne_core::coloring::Transfer::Log => (range + 1.0).ln().max(1.0e-6),
        t => (t.apply(range as f64) as f32).max(1.0e-6),
    }
}

/// The window ratio (`mx / max(mn, 1)`) past which the normalized map takes the LOG form
/// ([`norm_map_is_log`]); zoom-video assembly dissolves between the two forms around it.
pub(crate) const NORM_LOG_AUTO_RATIO: f32 = 1000.0;

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_map_choice.rs"]
mod norm_map_choice;

/// `std::thread::spawn` with a NAME. Every `[crumb]` line and every crash report names the thread
/// that wrote it, and the reference-build workers were unnamed — so the watchdog's last-activity
/// line read `reference built [live]: … [?]`, and a breadcrumb could not be told from one written
/// on another thread. Same failure behavior as `thread::spawn` (it panics if the OS refuses).
pub(crate) fn spawn_named<F: FnOnce() + Send + 'static>(name: &str, f: F) {
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(f)
        .expect("failed to spawn thread");
}

/// Lower the calling thread's priority one step: the live view's reference work, so it cannot
/// starve the UI thread and the driver's present work on a machine with few cores
/// (`fractadyne_core::worker_priority`, installed at startup). Failure is ignored: the thread then
/// runs at normal priority, as it did before.
pub(crate) fn lower_this_thread_priority() {
    #[cfg(windows)]
    {
        const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
        }
        // SAFETY: GetCurrentThread returns a pseudo-handle for the calling thread that needs no
        // closing; SetThreadPriority only reads it.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Linux keeps a nice value per thread, addressed by its thread id. Raising it needs no
        // privilege; five steps is about a third of the CPU share against a thread at 0.
        // SAFETY: plain syscalls on the calling thread's own id.
        unsafe {
            let tid = libc::gettid() as libc::id_t;
            let nice = libc::getpriority(libc::PRIO_PROCESS, tid);
            libc::setpriority(libc::PRIO_PROCESS, tid, (nice + 5).min(19));
        }
    }
}

impl FractadyneApp {
    /// What the USER set that decides the palette-range map (not the measured window, which the
    /// map follows on its own): a held frame's frozen map gives way the moment this changes (W6, U43).
    pub(crate) fn norm_user_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let c = &self.coloring;
        c.cycle.to_bits().hash(&mut h);
        c.iter_div.hash(&mut h);
        c.offset.to_bits().hash(&mut h);
        self.shown_method().gpu_id().hash(&mut h);
        c.transfer.hash(&mut h);
        c.equalize.to_bits().hash(&mut h);
        c.normalize_live.hash(&mut h);
        c.normalize_fit.hash(&mut h);
        self.color_cycle().to_bits().hash(&mut h);
        h.finish()
    }
}

/// The orbit trap's two histograms of the frame `req` draws (the whole frame's, then the
/// inside's: `CTR_TRAP_HIST`, `CTR_TRAP_HIST_IN`), from a render of it at its own size without
/// supersampling ([`FractadyneApp::fit_trap_to_frame`]'s pre-pass). ⚠Never inlined: the render's
/// counters are inline in its result, some 23 KB, which would otherwise sit on the tour loop's
/// stack for the whole frame (a self-test that rendered a tour inside the self-test's own deep
/// stack overflowed the main thread's, 2026-11-26).
#[inline(never)]
pub(crate) fn trap_histograms(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<(Vec<u32>, Vec<u32>)> {
    use fractadyne_gpu::{CTR_TRAP_HIST, CTR_TRAP_HIST_IN, TRAP_HIST_BUCKETS};
    let mut pre = Box::new(req.clone());
    pre.width = req.width.max(16);
    pre.height = req.height.max(16);
    pre.ss = 1;
    // Unlit: the histograms need no light, and a lit export's tiles iterate an apron that
    // their neighbors iterate too, whose values the counters would then hold twice.
    pre.light = 0;
    let progress = std::sync::atomic::AtomicU32::new(0);
    let r = fractadyne_gpu::render_export(device, queue, &pre, &progress, cancel).ok()?;
    let hist = |at: usize| -> Vec<u32> { r.counters[at..at + TRAP_HIST_BUCKETS].iter().map(|&n| n.min(u64::from(u32::MAX)) as u32).collect() };
    Some((hist(CTR_TRAP_HIST), hist(CTR_TRAP_HIST_IN)))
}

/// What [`FractadyneApp::fit_trap_to_frame`] measured on a frame: the trap's palette window over
/// the whole frame and over the inside, and how many values it took them from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrapFrameFit {
    pub window: Option<(f32, f32)>,
    pub inside: Option<(f32, f32)>,
    pub samples: u64,
}

/// A resolved palette-range mapping: the affine `cycle`/`offset` the shader applies, plus which
/// transform to apply first (`mode` 0 = linear, 1 = log about `lo`, the other curves of C2), and the
/// histogram equalization mixed in after it (`eq`, coloring plan C6). A map with an `eq` measures
/// from `lo` in every mode, a linear one too, its offset the user's alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormMap {
    pub(crate) cycle: f32,
    pub(crate) offset: f32,
    pub(crate) mode: u32,
    pub(crate) lo: f32,
    pub(crate) eq: Option<fractadyne_gpu::Equalize>,
}

impl NormMap {
    /// The palette coordinate of escape value `v` under this map, before the wrap: the color pass's
    /// `coord_under` for the Smooth count, the CPU twin every frame-to-frame judgment of a map
    /// evaluates it with (the carried phase, the dissolve's jump test). A curve map (coloring plan
    /// C2) takes `v` to T(max(v − lo, 0)) (`Transfer::apply`, the shader's `transfer_of`); a linear
    /// one leaves it as it is.
    pub(crate) fn coord(&self, v: f64) -> f64 {
        let curve = fractadyne_core::coloring::Transfer::from_gpu_id(self.mode).filter(|_| self.mode != 0);
        if let Some(e) = self.eq.filter(|e| e.share > 0.0 && e.sweeps > 0.0) {
            // An equalized map (C6, the shader's `map_value`): from its floor, the remap mixed in.
            let d = v - self.lo as f64;
            let x = curve.map_or(d, |t| t.apply(d)) * self.cycle as f64;
            return fractadyne_core::coloring::equalized(x, e.share as f64, e.sweeps as f64, &e.knots) + self.offset as f64;
        }
        let x = match curve {
            Some(t) => t.apply(v - self.lo as f64),
            None => v,
        };
        x * self.cycle as f64 + self.offset as f64
    }

    /// This map one iteration on: a value `v` colors as `v + 1` does under `self` (coloring plan
    /// C11). The Julia count at z = c is the Mandelbrot count at c minus 1, exactly: measured in the
    /// app (`--render-iter`), 16.902029 against 15.902029 at c = -0.75+0.2i and 24.1249 against
    /// 23.1249 at -0.1+0.9i. Linear (`v·cycle + offset`): the offset gains one cycle. A curve, log
    /// or any other (`T(max(v − lo, 0))·cycle + offset`): the floor drops by one.
    pub(crate) fn one_iteration_on(self) -> NormMap {
        // ⚠Every curve measures from its floor (C2), not only log: a square-root map shifted by a
        // cycle colored z = c 0.15 of a cycle off the set's c (2026-11-23).
        if self.mode != 0 || self.eq.is_some() {
            NormMap { lo: self.lo - 1.0, ..self }
        } else {
            NormMap { offset: self.offset + self.cycle, ..self }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/norm/norm_map_tests.rs"]
mod norm_map_tests;

// ================================================================================================
// impl FractadyneApp - live palette auto-normalization
// ================================================================================================

impl FractadyneApp {
    /// The [`norm_signature`] of view `vb` at an ask of `ask`, as its reference stands now: made by
    /// the budget stage, and again by a frame that installs a reference after it.
    pub(crate) fn view_norm_sig(&self, vb: usize, center: (f64, f64), log2mag: f64, ask: u32, is_pert: bool) -> u64 {
        let rot = if vb == 1 { self.julia_viewport.rotation } else { self.viewport.rotation };
        let rc = &self.ref_cache[vb];
        let run_to = pixels_run_to(!is_pert, rc.ref_pt.is_some(), rc.partial, ask, rc.orbit_len);
        norm_signature(center.0, center.1, log2mag, run_to, fractadyne_core::rotation_bits(rot))
    }

    /// The live auto-normalized `(cycle, offset)` for view `vi`, when active: "Normalize deep
    /// colors" on, Smooth method, and a live-measured escaped smooth-iter range wider than the
    /// threshold. Maps the range to `0.5 + cycle·6` palette sweeps (the `--normalize` export
    /// formula) with the user's offset as a phase shift. `None` = classic coloring. Also consulted
    /// when building EXPORT requests so a GUI export matches the screen (WYSIWYG); headless CLI
    /// runs never render live frames, so `norm_range` stays `None` there and CLI/corpus renders
    /// keep their explicit `--normalize`-only semantics.
    /// The share of view `vi`'s sampled pixel pairs whose palette step passes Nyquist at the cycle
    /// the classic mapping is using right now — the statistic the normalization guard decides on,
    /// and the one its trace prints. `None` until a step histogram has arrived for the view.
    ///
    /// ⛔⭐⭐**Three statistics have been wrong here, and each looked right from its own side:**
    /// 1. An absolute escape SPAN (`NORM_RANGE_MIN`): shallow views span a hundred sweeps and look
    ///    perfect; deep dense fields alias on a far narrower span. Aliasing is LOCAL.
    /// 2. `mean step × SLIDER`: the slider is not what the shader multiplies by — it feeds
    ///    `color_cycle()` = `0.004 + slider·0.06` — so at the default slider of 0 the product was
    ///    identically zero and the guard could never engage, anywhere.
    /// 3. `mean step × color_cycle()`: the right units, and still wrong, because a MEAN is diluted by
    ///    any smooth region sharing the frame. A 1.08e66 Julia panel — half cream exterior, half dense
    ///    body — scored 0.494 against a 0.5 limit and was declined while visibly speckling
    ///    (2026-09-19). The old slider mis-scale (~15×) had been silently compensating for this.
    ///
    /// ⭐The fraction does not dilute: a body that aliases is counted as aliasing, whatever else is on
    /// screen. And because it is read from the stored DISTRIBUTION against the current cycle, moving
    /// the cycle slider re-decides immediately, without a new render.
    pub(crate) fn norm_alias_fraction(&self, vi: usize) -> Option<f32> {
        self.perf.norm_hist[vi.min(1)]
            .map(|h| alias_fraction(&h, self.color_cycle(), ALIAS_PHASE_LIMIT))
    }

    /// Whether "Normalize deep colors" finds that view `vi` aliases ([`alias_limit`]).
    pub(crate) fn norm_aliases(&self, vi: usize) -> bool {
        let vi = vi.min(1);
        let limit = alias_limit(self.perf.norm_locked[vi], self.perf.norm_rested[vi]);
        self.norm_alias_fraction(vi).is_some_and(|f| f > limit)
    }

    pub(crate) fn live_norm_cycle_offset(&self, vi: usize) -> Option<NormMap> {
        self.live_norm_window(vi).map(|(mn, mx)| self.norm_map_view(vi, mn, mx))
    }

    /// Whether the dual view's Julia pane is colored with the set's palette map, one iteration on
    /// (coloring plan C11): asked for, the dual view on, and the view colored by `method` the
    /// escape count. Only Smooth's value is the orbit's count; a stripe, a trap, a distance or an
    /// angle is each plane's own, and the two planes' differ.
    pub(crate) fn julia_linked_for(&self, method: crate::ColorMethod) -> bool {
        self.coloring.julia_linked && self.dual && method == crate::ColorMethod::Smooth
    }

    /// [`Self::julia_linked_for`] the method on screen (a method sheet preview included).
    pub(crate) fn julia_linked(&self) -> bool {
        self.julia_linked_for(self.shown_method())
    }

    /// The palette map an export colors with, `julia` its pane (WYSIWYG): the live view's
    /// normalized map while one is active (a headless run has no live range, so the classic map;
    /// `--normalize` keeps its own two-pass path), and a linked Julia pane the set's, one iteration
    /// on (C11). A tour's dual frames come here too.
    pub(crate) fn export_map(&self, julia: bool) -> NormMap {
        let own = |vi: usize| {
            self.live_norm_cycle_offset(vi).unwrap_or(NormMap {
                cycle: self.color_cycle_for(self.coloring.color_method),
                offset: self.coloring.offset,
                mode: 0,
                lo: 0.0,
                eq: None,
            })
        };
        let vi = (self.dual && julia) as usize;
        if vi == 1 && self.julia_linked_for(self.coloring.color_method) {
            own(0).one_iteration_on()
        } else {
            own(vi)
        }
    }

    /// Whether method `m` colors by the frame's own values through its own fit: the orbit's shape
    /// always (coloring plan F3), the orbit trap with "Always fit range" ([`fits_own_values`]).
    pub(crate) fn own_fit_on(&self, m: crate::ColorMethod) -> bool {
        m == crate::ColorMethod::OrbitShape
            || (m == crate::ColorMethod::OrbitTrap && self.coloring.normalize_fit)
    }

    /// Whether an offline frame fits the orbit trap's palettes to its own values, as the live view
    /// fits them to the screen's ([`Self::fit_trap_to_frame`]): the trap method with "Always fit
    /// range", the orbit's shape (always fitted, F3), or the inside colored by the trap with its fit
    /// (C4).
    pub(crate) fn trap_fit_wanted(&self) -> bool {
        let method = self.coloring.color_method;
        self.own_fit_on(method) || self.inside_fits(self.interior_shading_for(method))
    }

    /// Fit `req`'s orbit trap palettes to the frame it draws, as the live view fits them to the
    /// screen (user, 2026-11-26: a tour of a view with "Always fit range" and the inside's fit came
    /// out pale, its palettes at the fixed rate, where the screen spread them over the values in
    /// view). The frame is drawn once more at its own size without supersampling, for the trap's
    /// values on the shader's 4x4 grid (`CTR_TRAP_HIST`, and `CTR_TRAP_HIST_IN` for the inside):
    /// the windows the live view would read from them (`trap_window` at its quantiles, and
    /// Equalize colors' distribution) go where the live view keeps its own, for the time it takes
    /// to rebuild the request's colors through the same code an export uses (`export_map`,
    /// `interior_shade_for`), and are put back. ⭐A frame's colors are its own: no smoothing
    /// across frames, so a frame depends on its view and coloring alone, and a turning phase gives
    /// back the first frame after a whole turn (one turn rendered loops seamlessly). ⚠Its own size,
    /// not half: the window's top is the 99.5th percentile, out in the few closest approaches, and
    /// half the size read it 3.6% of the window low against the live view's (18.98 for 19.49, the
    /// user's scene at 975x735, 2026-11-26), its own size 1.2% (19.31), from as many values as the
    /// screen's; and a denser count steadies a tour's windows from frame to frame. The pre-pass
    /// costs about a quarter of a frame supersampled 2x2. `None` when it could not be drawn or
    /// measured; the request is then left at the fixed rate. A dual frame's panes each to its own
    /// values (`req.julia` says which pane's readings it stands in for), as the live view fits
    /// each pane's; the normalized path colors as before.
    pub(crate) fn fit_trap_to_frame(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &mut fractadyne_gpu::ExportRequest,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Option<TrapFrameFit> {
        let (all, inside) = trap_histograms(device, queue, req, cancel)?;
        let fit = TrapFrameFit {
            window: fractadyne_gpu::trap_window(&all, fractadyne_gpu::TRAP_WINDOW_QUANTILES),
            inside: fractadyne_gpu::trap_window(&inside, fractadyne_gpu::INSIDE_WINDOW_QUANTILES),
            samples: all.iter().map(|&n| u64::from(n)).sum(),
        };
        let eq = fractadyne_gpu::trap_quantiles(&all).map(Box::new);
        let vi = (self.dual && req.julia != 0) as usize;
        let saved = (
            self.perf.trap_pal[vi],
            self.perf.trap_shown[vi],
            self.perf.trap_eq_shown[vi].take(),
            self.perf.inside_pal[vi],
            self.perf.inside_shown[vi],
        );
        (self.perf.trap_pal[vi], self.perf.trap_shown[vi], self.perf.trap_eq_shown[vi]) = (fit.window, fit.window, eq);
        (self.perf.inside_pal[vi], self.perf.inside_shown[vi]) = (fit.inside, fit.inside);
        let m = self.export_map(req.julia != 0);
        (req.cycle, req.offset, req.norm_mode, req.norm_lo, req.equalize) = (m.cycle, m.offset, m.mode, m.lo, m.eq);
        req.interior = self.interior_shade_for(self.coloring.color_method, vi);
        (
            self.perf.trap_pal[vi],
            self.perf.trap_shown[vi],
            self.perf.trap_eq_shown[vi],
            self.perf.inside_pal[vi],
            self.perf.inside_shown[vi],
        ) = saved;
        Some(fit)
    }

    /// The escape window the live color map is built from ([`Self::live_norm_cycle_offset`]), or
    /// `None` for the classic coloring.
    pub(crate) fn live_norm_window(&self, vi: usize) -> Option<(f32, f32)> {
        // ⭐THE ORBIT TRAP fits its OWN values: "Always fit range" spreads the palette over the trap
        // values on screen (`trap_window_drain`); the aliasing guard below is Smooth's and stays
        // out of it. Off, the trap keeps its fixed scaling. The orbit's shape shares the histogram
        // and is always fitted (F3).
        if fits_own_values(self.shown_method()) {
            return if self.own_fit_on(self.shown_method()) {
                self.perf.trap_shown[vi.min(1)].or(self.perf.trap_pal[vi.min(1)])
            } else {
                None
            };
        }
        // ⭐⭐**THE PREDICATE IS AN ALIASING TEST, NOT A SPAN TEST.** It used to be
        // `mx - mn > NORM_RANGE_MIN` with `NORM_RANGE_MIN = 20_000` — an ABSOLUTE escape span,
        // which cannot decide this. Aliasing is LOCAL: what matters is how far the palette moves
        // between NEIGHBORING pixels, `mean|Δ smooth-iter| × cycle`. A shallow view spans a
        // hundred palette sweeps and still looks perfect, because neighbors differ by ≪1
        // iteration; a deep dense field turns to speckle on a far narrower span.
        //
        // ⛔The span test got a real user's 9.83e27 view wrong in exactly that way: measured span
        // 18,661 — just under the constant — so "Normalize deep colors" silently did nothing while
        // the exterior aliased into confetti. And the same constant, approached from the other
        // side, is what makes a shallow high-iteration view go FLAT GRAY (filed below): there the
        // span clears 20,000 on a handful of outlier pixels while the visible field needs no
        // normalization at all.
        //
        // ⭐The SHOWN window, not the fed one: the feed moves in steps (one per reading) and the
        // shown window glides between them (`norm_glide_step`). Before the first reading has
        // glided anywhere there is nothing shown yet, so fall back to the fed value — otherwise
        // the very first settled frame would paint unnormalized and then correct itself.
        let window = self.perf.norm_shown[vi.min(1)].or(self.perf.norm_pal[vi.min(1)]);
        match (window, self.perf.norm_grad[vi.min(1)]) {
            (Some((mn, mx)), Some(_))
                if (self.coloring.normalize_live || self.coloring.normalize_fit)
                    && self.shown_method() == crate::ColorMethod::Smooth
                    // A degenerate range would divide by ~0 below; the step histogram decides the rest.
                    && mx - mn > 1.0
                    // ⭐**Two questions, two controls.** "Always fit range" asks for the remap
                    // outright and skips the aliasing test entirely; `normalize_live` is the guard
                    // that decides for itself. Both still need a MEASURED range — neither invents one.
                    && (self.coloring.normalize_fit || self.norm_aliases(vi)) =>
            {
                // ⭐⭐**A HEAVY-TAILED RANGE TAKES THE LOG MAPPING EVEN IF THE USER DID NOT ASK
                // FOR IT.** Normalizing LINEARLY is right when the escaped values sit in a narrow
                // high band — the deep field this feature was built for (measured at 9.8e27×:
                // `[45075, 63736]`, a ratio of 1.4). It is badly wrong when the range is skewed:
                // escape counts near the boundary are heavy-tailed, so a shallow view with a large
                // iteration budget spans something like `[1, 7925]`. Two palette sweeps across THAT
                // put the whole visible exterior — which escapes in 1..30 — inside the first 0.4%
                // of the palette, i.e. one flat color, with only the boundary filaments lit.
                //
                // ⛔Reported 2026-08-25 as "coloring that looks like cities at night" at 19.88×
                // with 350,000 iterations, and it is the same defect as the older
                // flat-gray-at-shallow-zoom report. ⚠I had closed that item the day before on the
                // argument that the aliasing predicate would refuse to engage at shallow depth.
                // That was WRONG: the predicate engages correctly here (`phase/px 1.325`) because
                // the field genuinely aliases — the bug was never in WHETHER to normalize, it was
                // in WHICH mapping to use once you do.
                //
                // The log form is already implemented for the `log_palette` checkbox; a skewed
                // range simply routes to it. ⭐Ratio, not span: `[45075, 63736]` is wide in
                // absolute terms and must stay LINEAR, while `[1, 7925]` is narrower in absolute
                // terms and must not. (`norm_map_for` makes that choice.)
                Some((mn, mx))
            }
            _ => None,
        }
    }

    /// Feed view `vb`'s orbit-trap window from the GPU's latest reading (`Perf::trap_sink`), and
    /// glide the shown one toward it. Every frame, so the glide is one frame's step however sparse
    /// the readings; cleared when the method is not the orbit trap, so a later return starts from
    /// the picture then on screen rather than from a window measured somewhere else. `of`: what the
    /// reading may do to the window ([`value_window_feed`]).
    pub(crate) fn trap_window_drain(&mut self, vb: usize, of: ValueReading) {
        use std::sync::atomic::Ordering::SeqCst;
        let r = self.perf.trap_sink[vb].swap(u64::MAX, SeqCst);
        if !fits_own_values(self.shown_method()) {
            self.perf.trap_pal[vb] = None;
            self.perf.trap_shown[vb] = None;
            self.perf.trap_sig[vb] = 0;
            self.perf.trap_eq_fed[vb] = None;
            self.perf.trap_eq_shown[vb] = None;
            return;
        }
        if r != u64::MAX {
            let (lo, hi) = (f32::from_bits((r >> 32) as u32), f32::from_bits(r as u32));
            // The distribution published with this window, just before it (coloring plan C6c).
            let dist = self.perf.trap_dist_sink[vb].lock().ok().and_then(|mut g| g.take());
            if lo.is_finite() && hi.is_finite() && hi > lo {
                let before = self.perf.trap_pal[vb];
                let sig = self.perf.norm_sig[vb];
                let held = of.at_rest && self.perf.trap_sig[vb] == sig;
                let fed = value_window_feed(before, (lo, hi), held, of);
                self.perf.trap_pal[vb] = Some(fed);
                // ⚠Not of a moving view's reading: its last one can carry the resting view's signature,
                // and that view then held a preview's window.
                self.perf.trap_sig[vb] = if of.at_rest { sig } else { 0 };
                // Equalize colors' distribution, under the window's decision (C6c).
                let taken = of.rank == ReadingRank::Decides || Some(fed) != before;
                self.perf.trap_eq_fed[vb] = trap_dist_feed(self.perf.trap_eq_fed[vb].take(), dist, taken);
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "trap reading v={vb} f={}: [{lo:.4},{hi:.4}] window {before:?} → {:?}{}",
                            self.perf.frame_idx,
                            self.perf.trap_pal[vb],
                            match (of.rank, held) {
                                (ReadingRank::Decides, _) => " (the finished picture's)",
                                (_, true) => " (held: at rest on this view)",
                                _ if of.at_rest && of.whole => " (this view's first at rest)",
                                _ => "",
                            }
                        ),
                    );
                }
            }
        }
        // The distribution jumps with the window when the window takes another picture outright.
        let snap = matches!((self.perf.trap_shown[vb], self.perf.trap_pal[vb]), (Some(s), Some(t)) if norm_glide_is_reacquire(s, t));
        self.perf.trap_shown[vb] =
            self.perf.trap_pal[vb].map(|target| norm_glide_step(self.perf.trap_shown[vb], target, false, self.norm_pace(vb)));
        self.perf.trap_eq_shown[vb] =
            eq_glide(self.perf.trap_eq_shown[vb].take(), self.perf.trap_eq_fed[vb].as_deref(), snap, (self.perf.last_dt_ms / 1000.0) as f32);
    }

    /// Feed view `vb`'s INSIDE window (C4) from the GPU's latest reading (`Perf::inside_sink`) and
    /// glide the shown one toward it: [`Self::trap_window_drain`]'s rules (held at rest on the view
    /// it was taken for, unless [`TRAP_WINDOW_BREAK`] moves it).
    ///
    /// ⚠**Fed whenever the trap colors the inside, the fit on or not**, as the trap's own window is
    /// fed whenever the trap is shown: a settled view runs no new pass when the fit is ticked, so a
    /// window taken only while it was on never came (`--uitest` inside-fit, 2026-11-13: "window
    /// None"). It colors the frame, and restarts the average, only with the fit on
    /// (`inside_windows`). Cleared when neither the trap nor the orbit's shape (§15, always fitted)
    /// colors the inside.
    pub(crate) fn inside_window_drain(&mut self, vb: usize, of: ValueReading) {
        use std::sync::atomic::Ordering::SeqCst;
        let r = self.perf.inside_sink[vb].swap(u64::MAX, SeqCst);
        let m = self.shown_method();
        let inside = self.coloring.interior_of(m);
        // What the inside's histogram holds (the shader's `trap_hist_commit`): the trap's values
        // where the inside reads the trap, else under Orbit shape the shape's (§15), whatever colors
        // the inside now. ⚠Fed for the shape under a solid inside too: choosing the shape inside
        // then only recolors, no pass runs, and a window fed only once it colored the inside never
        // came (`--uitest` inside-shape, 2026-12-19: "window None").
        let shape = !self.coloring.inside_reads_trap(m) && m == crate::ColorMethod::OrbitShape;
        if inside != crate::InteriorMode::Trap && !shape {
            self.perf.inside_pal[vb] = None;
            self.perf.inside_shown[vb] = None;
            self.perf.inside_sig[vb] = 0;
            return;
        }
        if r != u64::MAX {
            let (lo, hi) = (f32::from_bits((r >> 32) as u32), f32::from_bits(r as u32));
            if lo.is_finite() && hi.is_finite() && hi > lo {
                let before = self.perf.inside_pal[vb];
                // ⭐⭐**DECIDED ONCE AT REST: no reading moves it there**, not even past the trap's
                // 25% break. The inside is a small, heavy-tailed population, and its 99th percentile
                // moves with the supersampling's jitter: at 1e30x with 1,500 iterations (2026-11-13)
                // the top read 8.24 and 9.36 by turns (a third of the window), every reading broke
                // the hold, each restarted the average, whose first samples gave the same two readings
                // again: no convergence in 119 s (`--shot`), against 3 s without the fit. The trap
                // fit's own lesson (2026-11-07): decide once at rest rather than size a hold for the
                // wobble. "The same view" is the escape signature AND the trap's shape, which it does
                // not hash and which changes every value (for the orbit's shape, its kind and tail).
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    if shape {
                        let c = &self.coloring;
                        (self.perf.norm_sig[vb], c.orbit_shape, c.shape_tail, c.shape_tail_len).hash(&mut h);
                    } else {
                        (self.perf.norm_sig[vb], self.coloring.trap().key_bits()).hash(&mut h);
                    }
                    h.finish()
                };
                // (But for a finished grid's, which decides once more, for good: `grid_colors`.)
                let held = of.at_rest && before.is_some() && self.perf.inside_sig[vb] == key && of.rank != ReadingRank::Decides;
                if !held {
                    self.perf.inside_pal[vb] = Some(value_window_feed(before, (lo, hi), false, of));
                    self.perf.inside_sig[vb] = if of.at_rest { key } else { 0 };
                }
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "inside reading v={vb} f={}: [{lo:.4},{hi:.4}] window {before:?} → {:?}{}",
                            self.perf.frame_idx,
                            self.perf.inside_pal[vb],
                            if held { " (held: at rest on this view)" } else { "" }
                        ),
                    );
                }
            }
        }
        self.perf.inside_shown[vb] =
            self.perf.inside_pal[vb].map(|target| norm_glide_step(self.perf.inside_shown[vb], target, false, self.norm_pace(vb)));
    }

    /// How the palette windows of view `vb` may move this frame (`norm_glide_step`): the frame's
    /// time step, the user's coloring, and whether a cut may be taken (no dissolve under way).
    pub(crate) fn norm_pace(&self, vb: usize) -> NormPace {
        NormPace {
            dt_s: (self.perf.last_dt_ms / 1000.0) as f32,
            shape: NormShape { sweeps: 0.5 + self.coloring.cycle * 6.0, transfer: self.coloring.transfer },
            can_cut: self.perf.palette_fade[vb.min(1)].weight() == 0.0,
        }
    }

    /// The normalized color map for an escape range `[mn, mx]` under the user's coloring (the
    /// mapping half of [`Self::live_norm_cycle_offset`], whose predicate decides whether to map at
    /// all): log for a heavy-tailed range or when asked, linear otherwise.
    pub(crate) fn norm_map_for(&self, mn: f32, mx: f32) -> NormMap {
        match norm_map_transfer(mn, mx, self.coloring.transfer) {
            fractadyne_core::coloring::Transfer::Linear => self.norm_map_linear(mn, mx),
            t => self.norm_map_curve(mn, mx, t),
        }
    }

    /// (The LOG mapping, the only curve before C2, is [`Self::norm_map_curve`] with `Transfer::Log`:
    /// the shader compresses to log(v − mn + 1), so the range spans log(mx − mn + 1). The shader
    /// subtracts `mn` itself, so the offset is the user's phase alone — no `−mn·cycle` term as in
    /// the linear case.)
    /// [`Self::norm_map_for`]'s mapping of `[mn, mx]` through the curve `t` (coloring plan C2): the
    /// shader takes v to T(v − mn), so the range spans T(mx − mn) and the window holds the same
    /// sweeps under every curve. Log's span is computed as it always was, bit for bit.
    pub(crate) fn norm_map_curve(&self, mn: f32, mx: f32, t: fractadyne_core::coloring::Transfer) -> NormMap {
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let span = curve_span(mx - mn, t);
        NormMap { cycle: sweeps / span, offset: self.coloring.offset, mode: t.gpu_id(), lo: mn, eq: None }
    }

    /// [`Self::norm_map_for`]'s LINEAR mapping of `[mn, mx]`.
    pub(crate) fn norm_map_linear(&self, mn: f32, mx: f32) -> NormMap {
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let c = sweeps / (mx - mn).max(1.0e-6);
        NormMap { cycle: c, offset: self.coloring.offset - mn * c, mode: 0, lo: 0.0, eq: None }
    }

    /// [`Self::norm_map_for`] with view `vi`'s Equalize colors (coloring plan C6): its held
    /// distribution remapped over the window, when one is held: the escape count's
    /// (`Perf::eq_shown`), or under the orbit trap its values' (`Perf::trap_eq_shown`, C6c).
    pub(crate) fn norm_map_view(&self, vi: usize, mn: f32, mx: f32) -> NormMap {
        let q = if fits_own_values(self.shown_method()) {
            &self.perf.trap_eq_shown
        } else {
            &self.perf.eq_shown
        };
        self.equalized_map(self.norm_map_for(mn, mx), mn, mx, q[vi.min(1)].as_deref())
    }

    /// `m`, the normalized map of the window `[mn, mx]`, with Equalize colors mixed in (coloring
    /// plan C6): the share asked for, of the remap of the escape values' distribution `q` over the
    /// window's fitted coordinate (`fractadyne_core::coloring::eq_knots`). As it is for a share of
    /// 0, a method other than Smooth and the orbit trap (C6c: `q` its values' distribution, the
    /// window its fit's), or no distribution. A linear map is rewritten about its floor (the same
    /// colors), which an equalized map needs.
    pub(crate) fn equalized_map(&self, m: NormMap, mn: f32, mx: f32, q: Option<&fractadyne_core::coloring::Quantiles>) -> NormMap {
        let share = self.coloring.equalize;
        let equalizes = matches!(
            self.shown_method(),
            crate::ColorMethod::Smooth
                | crate::ColorMethod::OrbitTrap
                | crate::ColorMethod::OrbitShape
        );
        let Some(q) = q.filter(|_| share > 0.0 && mx > mn && equalizes) else {
            return m;
        };
        let t = norm_map_transfer(mn, mx, self.coloring.transfer);
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let base = if m.mode == 0 {
            NormMap { cycle: sweeps / (mx - mn).max(1.0e-6), offset: self.coloring.offset, mode: 0, lo: mn, eq: None }
        } else {
            m
        };
        let knots = fractadyne_core::coloring::eq_knots(q, mn as f64, mx as f64, t);
        NormMap { eq: Some(fractadyne_gpu::Equalize { share, sweeps, knots }), ..base }
    }
}
