//! The self-test group `ref-reuse` (`--selftest-filter ref-reuse`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐⭐ONE COMPILED ENTRY POINT PER RENDER — the gate the corpus red at `06-seahorse-1e24`
    // actually needed, and the one the case above cannot provide.
    //
    // The case above asserts chunked == unchunked bit-for-bit. That claim is TRUE in mode 2 and
    // FALSE in mode 0 on this backend, and not because of a logic bug: `fs_iterate` and
    // `fs_iterate_chunk` are separate entry points compiled independently, and NVIDIA's Windows
    // backend folds them differently (the df32-EFT family again). Measured at corpus 06, ss=2:
    // 279 pixels and 47 rebases of 30.8M apart — and 378/67 apart with the chunk path forced
    // into ONE window carrying no state at all, so the boundary is innocent and the PROGRAM is
    // the variable. Re-asserting bit-identity here would just be a knowingly-red case.
    //
    // What IS enforceable, and what the fix establishes, is that a single render never MIXES
    // the two: the chunker is built up front from `chunk_scope` alone, so the entry point is a
    // property of the REQUEST and not of the tile budget, the adaptive cap, or where the
    // expensive region happened to sit. Under the old lazy build, location 06 rendered
    // `chunks=0` on one tile and `chunks=2` on eight — one image, two programs — which is why
    // its pixels moved when `TILE_WORK_BUDGET` moved.
    //
    // ⚠The case asserts `mode == 0`, `tiles_total > 1` and `tiles_chunked > 0` BEFORE the
    // invariant, because every one of those has been a false control in this investigation: a
    // single-tile render cannot mix, a render that never chunks cannot mix, and mode 2 is the
    // combination that already worked.
    //
    // ⭐⭐THE PARAMETERS ARE CHOSEN SO THE OLD CODE FAILS DETERMINISTICALLY, not incidentally.
    // `ChunkPricer::new().open(n) == min(400_000, n)` is a constant — no timing input — so the
    // lazy trigger `pricer.open(max_iter) < max_iter` is FALSE on the first tile for any ask at
    // or below 400k, and the old build therefore left tile 0 on `fs_iterate` no matter how fast
    // the machine was. `max_iter` is pinned at exactly 400_000 and `ss` at 2 so the frame is
    // several tiles: the old build then either mixes (a later hot tile teaches the pricer down,
    // `tiles_chunked < tiles_total`) or never chunks at all (`tiles_chunked == 0`), and BOTH
    // are red here. ⚠A 4M ask would NOT discriminate — the opening is 400k < 4M, so even the
    // lazy build chunks from tile 0 and reports a clean 26/26. That configuration was tried
    // first and passed on both builds; it is exactly the kind of check that looks like a gate
    // and is not one.
    //
    // ⚠What this case does NOT do is reproduce the historical corpus red. That needed the
    // 1280x720 ss=2 corpus geometry, where tile 0 landed at 415 ms against the pricer's 400 ms
    // threshold — i.e. a TIMING-marginal reproduction, unfit for a gate. The corpus itself
    // covers that; this case covers the structural property on every run.
    // (D5) ⭐⭐**Reference REUSE renders the same image as a fresh pick.** The GUI export
    // could skip `pick_reference` — documented as ~7 s of a ~15 s extreme-depth render — by
    // extending the reference the live view already holds, and `try_reuse_reference` exists to
    // do exactly that. Its doc claims perturbation is invariant to which valid in-view
    // reference is used, and then says the render "isn't perfectly invariant" at extreme
    // depth. Both cannot be true; nothing measured which.
    //
    // ⚠⚠**No other gate can see this.** The F3 corpus and the goldens run headless `--render`,
    // where there is no live view and `reuse` is always `None` — 38/38 maxD 0 stays green
    // however wrong the reuse path gets. This is the only thing standing under it.
    pub(super) fn group_ref_reuse(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let mag = 1.0e30;
        const RRX: &str = crate::harness::corpus_view::SEAHORSE_RE_36;
        const RRY: &str = crate::harness::corpus_view::SEAHORSE_IM;
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(RRX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(RRY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
        vp.precision = fractadyne_core::precision_for_magnification(mag);
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        self.render_cfg.max_iter = 200_000;
        self.render_cfg.auto_iter = false;
        let (pass, result) = self.selfcheck_reference_reuse(device, queue, &vp, N, 20_000);
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "RefReuse",
            name: "a reused reference renders the same as a fresh pick".into(),
            params: "corpus07 1e30x, 200k iter, extend vs fresh pick".into(),
            result,
            threshold: "reuse engaged AND 0 texels differ",
            pass,
        });
    }
}
