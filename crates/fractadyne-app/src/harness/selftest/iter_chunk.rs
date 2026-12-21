//! The self-test group `iter-chunk` (`--selftest-filter iter-chunk`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- iteration-range tiling: the chunked resumable path must be BIT-IDENTICAL to the
    // single-pass fs_iterate for direct mode (it replicates the arithmetic and order exactly,
    // carrying full df32 state between bounded dispatches). An odd chunk size forces many
    // passes plus a partial final one; the home view mixes interior (full-count grind) and
    // escaped pixels, the seahorse is escape-heavy. This is what makes it safe to route a
    // watchdog-threatening direct frame through the chunked path: same picture, many short
    // dispatches. ----
    pub(super) fn group_iter_chunk(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let render = |req: &fractadyne_gpu::ExportRequest| st_render_iter(device, queue, req);
        let bit_exact = |a: &[f32], b: &[f32]| -> (usize, f32) {
            let mut diffs = 0usize;
            let mut maxd = 0.0f32;
            for (x, y) in a.iter().zip(b.iter()) {
                if x.to_bits() != y.to_bits() {
                    diffs += 1;
                    maxd = maxd.max((x - y).abs());
                }
            }
            (diffs, maxd)
        };
        // (view, mag, max_iter, chunk, truncate, expected mode, desc) — direct mode
        // (mag < 1e4), df32 perturbation (mag ≥ 1e4; mode 0 resumes δz + the floatexp
        // derivative + ref_n, rebasing across chunk boundaries) and floatexp perturbation
        // (mode 2, four state targets). The truncated-orbit cases force an end-of-orbit rebase
        // STORM — the 99-sample-reference grind regime of the 197k× spar, in miniature, and the
        // 250k-against-119,563 shape of the 2026-08-18 field device loss.
        //
        // ⚠The expected mode is CHECKED, not assumed. `make`'s `mag` is 3/4 of the view
        // magnification (a 3-unit span against REFERENCE_HEIGHT = 4), so a mode-2 case written
        // at 1e28 would render in mode 0 and this group would quietly become five more mode-0
        // checks — the same silent-downgrade shape as a harness that runs a config it isn't.
        //
        // The mode-2 rows split 21,000 iterations into 2, 3 and 7 passes over the same view, so
        // the boundaries land at different absolute iterations each time; with a rebase every
        // ~97 steps in the truncated row, boundaries land ON rebases across the grid rather than
        // by luck at one hand-picked iteration.
        // ⚠Mode 2 needs a coordinate with enough DIGITS, not just a big magnification. The
        // 15-digit seahorse above is garbage past ~1e15×: at 1e30× its reference escapes after
        // 3090 samples and SA seeds every pixel at 3088, so the pixels escape ~2 iterations
        // later and the "chunked" render agrees trivially — zero rebases, zero BLA skips, and
        // nothing of the chunk path exercised. Corpus loc 07 (44 digits) and the 38-digit
        // minibrot nucleus are the real deep points the numeric battery uses.
        const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
        const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;
        const NX: &str = "-0.74364388703715887077806454349323251348";
        const NY: &str = "0.131825904205312292821097354874199108694";
        const CHUNK_FAMILY_COUNTS_MIN: usize = 20;
        let mandel: &[(&str, &str, f64, u32, u32, bool, u32, &str)] = &[
            ("-0.5", "0.0", 1.0, 2_000, 137, false, 1, "home 1×, 2000 iter, chunk 137"),
            (SX, SY, 2.0e3, 2_000, 137, false, 1, "seahorse 2e3×, 2000 iter, chunk 137"),
            ("-0.5", "0.0", 1.0, 50_000, 7_000, false, 1, "home 1×, 50k iter, chunk 7000"),
            (SX, SY, 2.0e4, 3_000, 517, false, 0, "mode0 seahorse 2e4×, 3000 iter, chunk 517"),
            (SX, SY, 2.0e4, 20_000, 700, true, 0, "mode0 97-sample ref (rebase storm), 20k iter, chunk 700"),
            (CRX, CRY, 1.0e30, 21_000, 10_500, false, 2, "mode2 corpus07 1.3e30×, 21k iter, 2 passes"),
            (CRX, CRY, 1.0e30, 21_000, 7_000, false, 2, "mode2 corpus07 1.3e30×, 21k iter, 3 passes"),
            (CRX, CRY, 1.0e30, 21_000, 3_000, false, 2, "mode2 corpus07 1.3e30×, 21k iter, 7 passes"),
            (NX, NY, 1.0e30, 21_000, 3_000, false, 2, "mode2 nucleus 1.3e30× (interior), 21k iter, 7 passes"),
            (CRX, CRY, 1.0e30, 21_000, 2_600, true, 2, "mode2 97-sample ref (orbit wraps), 21k iter, chunk 2600"),
        ];
        type ChunkCase = (FractalKind, String, String, f64, u32, u32, bool, u32, String);
        let mut cases: Vec<ChunkCase> = mandel
            .iter()
            .map(|&(x, y, m, it, ch, tr, md, d)| (FractalKind::Mandelbrot, x.into(), y.into(), m, it, ch, tr, md, d.into()))
            .collect();
        // ⭐Multibrot 3–8 (design/power-families.md, phases 2–3): the chunk passes carry their
        // arms, which must be fs_iterate's to the bit in every mode — direct and df32 at a
        // `family_view` boundary (an f64 center is exact enough there), the rebase storm, and
        // floatexp at 1e30× on a `MULTIBROT_DEEP` point, where their mode-2 row must show BLA
        // skips as Mandelbrot's do AND escapes spread over many counts (below).
        for (kind, dx, dy) in MULTIBROT_DEEP {
            let f = kind.formula_id();
            let name = kind.name();
            let Some(at) = family_view(f, 2.0e4, N, 3_000) else {
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "IterChunk",
                    name: "chunked render is bit-identical".into(),
                    params: format!("{name}: a view"),
                    result: "no ray from 0 reaches a boundary with smooth escaping pixels at 2e4×".into(),
                    threshold: "a view to test at",
                    pass: false,
                });
                continue;
            };
            let (ax, ay) = (format!("{:.17}", at.0), format!("{:.17}", at.1));
            cases.push((kind, ax.clone(), ay.clone(), 2.0e3, 2_000, 137, false, 1, format!("{name} 2e3×, 2000 iter, chunk 137")));
            cases.push((kind, ax.clone(), ay.clone(), 2.0e4, 3_000, 517, false, 0, format!("mode0 {name} 2e4×, 3000 iter, chunk 517")));
            cases.push((kind, ax, ay, 2.0e4, 20_000, 700, true, 0, format!("mode0 {name} 97-sample ref (rebase storm), 20k iter, chunk 700")));
            cases.push((kind, dx.into(), dy.into(), 1.0e30, 21_000, 7_000, false, 2, format!("mode2 {name} deep boundary 1.3e30×, 21k iter, 3 passes")));
        }
        let prev_fractal = self.fractal;
        for (kind, cx, cy, mag, max_iter, chunk, truncate, want_mode, desc) in &cases {
            self.fractal = *kind;
            let mut req = make(self, cx, cy, *mag);
            req.max_iter = *max_iter;
            if *truncate {
                // A deliberately useless reference: every pixel rebases at the orbit end
                // every ~97 steps, in BOTH renders — the chunked path must reproduce the
                // storm bit-for-bit across chunk boundaries.
                let short: Vec<[f32; 4]> = req.orbit.iter().take(97).copied().collect();
                req.orbit = std::sync::Arc::new(short);
                req.orbit_len = 97;
                req.sa_skip = 0;
                req.bla = std::sync::Arc::new(Vec::new());
                req.bla_on = 0;
            }
            let single = render(&req);
            note_request(&format!("render_iter_chunked, chunk {chunk}"), &req);
            let chunked = fractadyne_gpu::render_iter_chunked(device, queue, &req, *chunk)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_chunked"))
                .ok();
            let (pass, result) = if req.mode != *want_mode {
                // Not "the arithmetic differs" — the case did not test what it is named after,
                // and a bit-identity pass in the wrong mode is worse than a failure.
                (false, format!("ran in mode {} not {want_mode}", req.mode))
            } else {
                match (&single, &chunked) {
                    (Some(a), Some(r)) if a.len() == r.pixels.len() => {
                        let (diffs, maxd) = bit_exact(a, &r.pixels);
                        let bla = r.counters[fractadyne_gpu::CTR_BLA_SKIP];
                        let reb = r.counters[fractadyne_gpu::CTR_REBASE];
                        // ⚠Mode 2 is the only mode that traverses the BLA tree, and each chunk
                        // pass rebuilds its own table — so the untruncated mode-2 rows must SHOW
                        // skips, not merely agree. Bit-identity alone cannot certify this:
                        // if BLA silently switched off in BOTH renders they would still agree,
                        // and the chunked path would be running the beta.101 e100 pathology
                        // (0.04 Gsteps/s against 174 in the same frame) with a green gate.
                        // A Multibrot's deep row also shows the other thing a trivial agreement
                        // lacks: orbits that part — escapes over many counts.
                        let family = *kind != FractalKind::Mandelbrot;
                        let bla_ok = *want_mode != 2 || *truncate || bla > 0;
                        let mut counts: Vec<u32> =
                            a.iter().step_by(4).filter(|v| **v >= 0.0).map(|v| *v as u32).collect();
                        let escaped = counts.len();
                        counts.sort_unstable();
                        counts.dedup();
                        let spread_ok = !family || *want_mode != 2 || counts.len() >= CHUNK_FAMILY_COUNTS_MIN;
                        (
                            diffs == 0 && bla_ok && spread_ok,
                            format!(
                                "mode {} — {diffs} texels differ (max Δ {maxd:.3e}), bla_skip {bla}, rebase {reb}{}",
                                req.mode,
                                if family {
                                    format!(", {escaped} escaped over {} counts, sa_skip {}", counts.len(), req.sa_skip)
                                } else {
                                    String::new()
                                }
                            ),
                        )
                    }
                    _ => (false, "render failed".into()),
                }
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "chunked render is bit-identical".into(),
                params: desc.clone(),
                result,
                threshold: "0 texels differ (mode 2: and BLA engaged; a Multibrot's escapes over ≥ 20 counts)",
                pass,
            });
        }
        self.fractal = prev_fractal;
    }
}

impl crate::FractadyneApp {
    // (D4) The TILED chunked iterate — the per-tile windowed dispatch that fixed the 5K
    // export device loss (crash-1787292746). Same shaders as the battery above, but through
    // the tile loops' integration: scissored shared ping-pong state reused across tiles,
    // wall-priced windows (`ChunkPricer`), per-tile counter epochs, and `fs_resolve` into
    // each tile's G-buffer. `max_iter` is far above the 400k opening window and the 2e10
    // nominal tile bound, so every tile runs several windows and the frame runs 16 tiles —
    // both integrations must reproduce their single-dispatch control bit-for-bit.
    pub(super) fn group_iter_chunk_2(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let mag = 1.0e30;
        const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
        const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(CRX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(CRY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
        vp.precision = fractadyne_core::precision_for_magnification(mag);
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        let saved_method = self.coloring.color_method;
        self.render_cfg.max_iter = 4_000_000;
        self.render_cfg.auto_iter = false;
        // Aux methods are out of chunk scope by design; pin Smooth so the case exercises
        // the chunked path regardless of what the session left selected.
        self.coloring.color_method = crate::ColorMethod::Smooth;
        let mut req = self.current_export_request_for(&vp, false);
        req.width = N;
        req.height = N;
        req.ss = 1;
        // ⚠Since beta.150 a mode-2 tile is sized for GPU occupancy (1024 samples), and this
        // whole 220-px frame would be ONE tile — no cross-tile state reuse, no per-tile
        // counter epochs, nothing this case exists for. The pre-occupancy tile, 70 px
        // (sqrt(2e10 / 4M)), keeps it at 16 tiles. The occupancy tile itself is the next case.
        req.tile_px_max = Some(70);
        // ⭐The palette POINT SAMPLED for every bit-identity claim in this block (C8): anti-aliased,
        // the default, the Smooth color reads the distance estimate, whose last bits the paths
        // compared here round apart, more on some cards than others (RTX 3080: 773 texels of the
        // tiled export, 3.8e-6 at most; RX 6800 XT: 60,009 texels, 1.2e-4, and 255 of the occupancy
        // tile's, 2026-11-13). `aa_req` keeps the default for the one bounded comparison below.
        let aa_req = req.clone();
        req.aa_palette = fractadyne_gpu::PaletteAa::Off;
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        self.coloring.color_method = saved_method;
        let bit_exact = |a: &[f32], b: &[f32]| -> usize {
            a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count()
        };
        if req.mode != 2 {
            // The case did not test what it is named after (mode-2 fe chunking through the
            // tile loops) — a bit-identity pass in the wrong mode would be worse than a fail.
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "tiled chunked export is bit-identical".into(),
                params: "corpus07 1e30x, 4M iter, 16 tiles".into(),
                result: format!("ran in mode {} not 2", req.mode),
                threshold: "mode 2",
                pass: false,
            });
        } else {
            use std::sync::atomic::{AtomicBool, AtomicU32};
            let progress = AtomicU32::new(0);
            let cancel = AtomicBool::new(false);
            let both = |r: &fractadyne_gpu::ExportRequest| {
                let a = fractadyne_gpu::render_export(device, queue, r, &progress, &cancel)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export"))
                    .ok();
                let b = fractadyne_gpu::render_export_unchunked(device, queue, r, &progress, &cancel)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked"))
                    .ok();
                (a, b)
            };
            // Point sampled (`req`, see above) bit for bit; anti-aliased (`aa_req`) the differences
            // sit well inside the tiles, not at their edges, and are bounded below a 255th.
            let (a, b) = both(&req);
            let (aa_a, aa_b) = both(&aa_req);
            let (pass, result) = match (&a, &b, &aa_a, &aa_b) {
                (Some(a), Some(b), Some(x), Some(y)) if a.pixels.len() == b.pixels.len() && x.pixels.len() == y.pixels.len() => {
                    let diffs = bit_exact(&a.pixels, &b.pixels);
                    let aa_max = x.pixels.iter().zip(&y.pixels).map(|(p, q)| (p - q).abs()).fold(0.0f32, f32::max);
                    (
                        // The tile count is part of the claim: at one tile this case tests
                        // nothing it is named after (see `tile_px_max` above).
                        diffs == 0
                            && a.max_dispatch_ms > 0.0
                            && a.tiles_total == 16
                            && aa_req.aa_palette == fractadyne_gpu::PaletteAa::Distance
                            && aa_max <= 1.0e-3,
                        format!(
                            "{diffs} texels differ; {} tiles; max dispatch {:.0}ms vs control {:.0}ms; the palette anti-aliased: {} texels differ, by {aa_max:.1e} at most",
                            a.tiles_total,
                            a.max_dispatch_ms,
                            b.max_dispatch_ms,
                            bit_exact(&x.pixels, &y.pixels)
                        ),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "tiled chunked export is bit-identical".into(),
                params: "corpus07 1e30x, 4M iter, 16 tiles, colored, the palette point sampled and anti-aliased".into(),
                result,
                threshold: "0 texels differ point sampled; anti-aliased by the distance, within 1e-3 (a 255th is 3.9e-3)",
                pass,
            });

            // Same claim for `render_iter_tiled` (the normalized export's pass 1): raw
            // iteration buffer against the trusted single-dispatch `render_iter`.
            let t = fractadyne_gpu::render_iter_tiled(device, queue, &req, 20_000_000_000, None, None, None)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled"))
                .ok();
            let u = fractadyne_gpu::render_iter(device, queue, &req)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter"))
                .ok();
            let (pass, result) = match (&t, &u) {
                (Some(t), Some(u)) if t.pixels.len() == u.pixels.len() => {
                    let diffs = bit_exact(&t.pixels, &u.pixels);
                    (diffs == 0, format!("{diffs} texels differ"))
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "tiled chunked iter buffer is bit-identical".into(),
                params: "corpus07 1e30x, 4M iter, 16 tiles, raw".into(),
                result,
                threshold: "0 texels differ",
                pass,
            });

            // ⭐⭐(beta.150) THE OCCUPANCY TILE AND ITS STEP-BOUNDED PASSES. The same frame
            // unpinned is ONE tile (the old nominal sizing made it 16), and its passes stop each
            // pixel after `step_cap` executed steps and resume from state. Everything the claim
            // rests on is asserted, because each has a vacuous way to pass:
            // - one tile: otherwise occupancy sizing did not engage;
            // - more passes than tiles: otherwise no pass ever stopped a running pixel, and the
            //   resume path this exists to prove never ran;
            // - every pass within `STEP_MAX_PX_STEPS`: the bound that replaces the tile budget;
            // - bit-identical to the single-dispatch control: where passes split never
            //   changes a pixel.
            // ⚠512², not the 220² above: a pass's step cap is its pixel-step budget over its
            // AREA, and at 220² (≈2.7k steps) every pixel here finished inside ONE pass — the
            // case read "1 tile, 1 passes" and failed, correctly. At 512² (≈500 steps, still
            // one occupancy tile) the slow pixels must resume.
            const OCC_N: u32 = 512;
            let mut occ_req = req.clone();
            occ_req.tile_px_max = None;
            occ_req.width = OCC_N;
            occ_req.height = OCC_N;
            let o = fractadyne_gpu::render_export(device, queue, &occ_req, &progress, &cancel)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export, occupancy"))
                .ok();
            let occ_ctl =
                fractadyne_gpu::render_export_unchunked(device, queue, &occ_req, &progress, &cancel)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked, occupancy"))
                    .ok();
            let (pass, result) = match (&o, &occ_ctl) {
                (Some(o), Some(b)) if o.pixels.len() == b.pixels.len() => {
                    let diffs = bit_exact(&o.pixels, &b.pixels);
                    let bound = fractadyne_gpu::STEP_MAX_PX_STEPS as u64;
                    (
                        diffs == 0
                            && o.tiles_total == 1
                            && o.chunk_passes > o.tiles_chunked
                            && o.max_dispatch_work > 0
                            && o.max_dispatch_work <= bound,
                        format!(
                            "{diffs} texels differ; {} tile(s), {} passes; largest pass {} \
                                 pixel-steps (ceiling {bound})",
                            o.tiles_total, o.chunk_passes, o.max_dispatch_work
                        ),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "occupancy tile: step-bounded passes resume bit-identically".into(),
                params: "corpus07 1e30x, 4M iter, 512px in one tile".into(),
                result,
                threshold: "0 texels differ, 1 tile, passes > tiles, pass <= ceiling",
                pass,
            });

            // ⭐⭐PACKED TAILS (`Packer` in fractadyne-gpu's export.rs): once at most half of a
            // step-bounded tile runs, its running pixels iterate in a dense grid, and when that
            // grid thins out too they go back to the tile and pack again; the last grid is
            // written back before the resolve. The same frame with packing switched off must
            // match the packed render bit for bit, and the packed render must have packed
            // TWICE in its one tile — once proves the gather and the final write-back, the
            // second the repack between them; a tile that never thinned that far would pass
            // vacuously. 1024² is still one tile, and its smaller step cap (the pixel-step
            // ceiling over 1M samples) gives the slow pixels the passes to thin out over.
            const PACK_N: u32 = 1024;
            let mut pack_req = occ_req.clone();
            pack_req.width = PACK_N;
            pack_req.height = PACK_N;
            let packed = fractadyne_gpu::render_export(device, queue, &pack_req, &progress, &cancel)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export, packed"))
                .ok();
            fractadyne_gpu::set_tile_pack(false);
            let flat = fractadyne_gpu::render_export(device, queue, &pack_req, &progress, &cancel)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export, unpacked"))
                .ok();
            fractadyne_gpu::set_tile_pack(crate::tunables::cost().tile_pack == 1);
            // Twice through one device's cache (`ExportCache`: the method sheet's and the second
            // card's workers): the first export builds the packer's pipelines, the next finds
            // them, and both draw the packed picture (2026-12-04).
            let cache = fractadyne_gpu::ExportCache::new(device);
            let cached_a = fractadyne_gpu::render_export_cached(device, queue, &pack_req, &progress, &cancel, &cache)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_cached, first"))
                .ok();
            let packers_first = cache.packer_counts();
            let cached_b = fractadyne_gpu::render_export_cached(device, queue, &pack_req, &progress, &cancel, &cache)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_cached, second"))
                .ok();
            let packers = cache.packer_counts();
            let (pass, result) = match (&packed, &flat, &cached_a, &cached_b) {
                (Some(p), Some(f), Some(a), Some(b))
                    if p.pixels.len() == f.pixels.len() && a.pixels.len() == p.pixels.len() && b.pixels.len() == p.pixels.len() =>
                {
                    let diffs = bit_exact(&p.pixels, &f.pixels);
                    let (da, db) = (bit_exact(&p.pixels, &a.pixels), bit_exact(&p.pixels, &b.pixels));
                    (
                        diffs == 0
                            && p.tiles_total == 1
                            && p.packs >= 2
                            && f.packs == 0
                            && a.packs >= 2
                            && b.packs >= 2
                            && packers_first.0 == 1
                            && packers.0 == 1
                            && packers.1 > packers_first.1
                            && da == 0
                            && db == 0,
                        format!(
                            "{diffs} texels differ; {} tile(s), {} passes, packed {} times (unpacked twin: {}); through one cache: \
                                 packers built {} and found {}, then {} and {}, packed {} and {} times, {da} and {db} texels differ",
                            p.tiles_total,
                            p.chunk_passes,
                            p.packs,
                            f.packs,
                            packers_first.0,
                            packers_first.1,
                            packers.0,
                            packers.1,
                            a.packs,
                            b.packs
                        ),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "IterChunk",
                name: "packed tails: a packed tile matches its unpacked twin".into(),
                params: "corpus07 1e30x, 4M iter, 1024px in one tile, TILE_PACK 1 vs 0; packed twice more through one cache".into(),
                result,
                threshold: "0 texels differ, 1 tile, packed at least twice; through one cache the packer built once and found by the second export, 0 texels differ",
                pass,
            });
        }
    }
}

impl crate::FractadyneApp {
    pub(super) fn group_iter_chunk_3(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let mag = 1.0e24;
        const C6X: &str = crate::harness::corpus_view::SEAHORSE_RE_37;
        const C6Y: &str = crate::harness::corpus_view::SEAHORSE_IM;
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(C6X).unwrap();
        vp.center_y = fractadyne_core::parse_bf(C6Y).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
        vp.precision = fractadyne_core::precision_for_magnification(mag);
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        let saved_method = self.coloring.color_method;
        // Exactly the pricer's opening bound: `open(400_000) == 400_000`, which is NOT
        // `< max_iter`, so the lazy rule cannot fire on tile 0. See the note above.
        self.render_cfg.max_iter = 400_000;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        let mut req = self.current_export_request_for(&vp, false);
        req.width = N;
        req.height = N;
        req.ss = 2; // ss=1 here is a single tile, and a single tile cannot mix
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        self.coloring.color_method = saved_method;

        use std::sync::atomic::{AtomicBool, AtomicU32};
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);
        let r = if req.mode == 0 {
            fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export mode 0"))
                .ok()
        } else {
            None
        };
        let (pass, result) = match (&r, req.mode) {
            // Guard the VARIABLE UNDER TEST first: a mode drift would silently re-run the
            // mode-2 coverage the case above already has.
            (_, m) if m != 0 => (false, format!("ran in mode {m} not 0")),
            (None, _) => (false, "render failed".into()),
            (Some(r), _) => {
                let (t, c) = (r.tiles_total, r.tiles_chunked);
                if t <= 1 {
                    (false, format!("{t} tile — a single-tile render cannot mix"))
                } else if c == 0 {
                    // In chunk scope every tile must be chunked. 0 means the chunker was not
                    // built up front — the lazy build, or a device outside chunk scope. Fail
                    // loudly either way rather than report a vacuous pass.
                    (false, format!("{t} tiles, 0 chunked — chunker not built up front"))
                } else {
                    (c == t, format!("{c}/{t} tiles chunked"))
                }
            }
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "IterChunk",
            name: "mode-0 render uses ONE entry point".into(),
            params: "corpus06 1e24x, 400k iter, ss2, multi-tile".into(),
            result,
            threshold: "all tiles chunked",
            pass,
        });
    }
}
