//! The live view's paint callback: `prepare` (the frame's uniforms, uploads and passes) and `paint` (the color pass), the `CallbackTrait` impl for `MandelbrotParams`.

use super::*;
use crate::grid_tally::{tally_step, TallyBins};

impl CallbackTrait for MandelbrotParams {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let r = match resources.get_mut::<Renderer>() {
            Some(r) => r,
            None => return Vec::new(),
        };

        // Ensure this panel's resources exist, then borrow shared layouts/pipeline
        // (disjoint fields) alongside the per-view resources.
        if !r.views.contains_key(&self.view_id) {
            let vr = ViewResources::new(device, &r.iter_bgl, &r.color_bgl);
            r.views.insert(self.view_id, vr);
        }
        // A custom formula iterates through its own module's pipelines (everything else is shared).
        if let Some(c) = self.custom.as_deref() {
            if r.custom.as_ref().map(|p| p.key) != Some(c.key) {
                r.custom = Some(CustomPipelines::new(device, &r.iter_bgl, &r.state_bgl, &r.state_bgl4, c));
            }
        }
        // A coloring hook colors through its own pipeline (the app normally prepared it already).
        if let Some(h) = self.color_hook.as_deref() {
            if r.hook.as_ref().map(|p| p.key) != Some(h.key) {
                r.hook = Some(HookPipeline::new(device, &r.color_layout, r.target_format, h));
            }
        }
        let hook_key = self.color_hook.as_ref().map(|h| h.key);
        // A Life frame steps and draws through the Life renderer, built on first use — where the
        // device runs compute shaders; elsewhere the frame says so and draws nothing new.
        if let Some(f) = self.life.as_deref() {
            if r.life.is_none() {
                if life::life_available(device) {
                    r.life = Some(life::LifeRenderer::new(device, &r.iter_bgl));
                } else if let Ok(mut s) = f.status.lock() {
                    s.available = false;
                    s.load_id = f.load_id;
                }
            }
        }
        if self.lsystem.is_some() && r.lsystem.is_none() {
            r.lsystem = Some(lsystem::LSystemRenderer::new(device, &r.iter_bgl));
        }
        if self.measure_step && r.pixel_step.is_none() && pixel_step::available(device) {
            r.pixel_step = Some(pixel_step::PixelStep::new(device));
        }
        let pixel_step = r.pixel_step.as_ref();
        let life_r = &mut r.life;
        let lsystem_r = &mut r.lsystem;
        let iter_bgl = &r.iter_bgl;
        let color_bgl = &r.color_bgl;
        // A frame that draws a trap shape above the base takes the pipelines of its tier, and one
        // whose inside is colored by the period those with its walk.
        let tier = self.trap_tier();
        let walk = self.period_walk();
        let shape = self.shape_pipelines();
        // And one with masses, those with their term (design/masses.md), and with the mirrors and
        // lenses' too where it has an active element (design/optics.md §13).
        let masses = self.mass_term();
        let (iter_pipeline, iter_split_pipeline) = match (self.custom.as_ref(), r.custom.as_ref()) {
            (Some(_), Some(p)) => p.iter_pair(device, tier, shape),
            // The half for this frame's mode, when split; the uniforms below carry the same `mode`.
            _ => {
                let (a, b) = if tier != TrapTier::Base || walk || shape || masses.on() {
                    // Built before this callback by the app (`prepare_trap_shapes_now`), so this build
                    // is the fallback for a caller that did not ask.
                    let x = r.iter_tiers[iter_slot(tier, walk, shape, masses)].get_or_init(|| {
                        build_trap_shapes(
                            device,
                            &r.iter_src,
                            "the paint callback",
                            tier,
                            walk,
                            shape,
                            masses,
                        )
                    });
                    (&x.0, &x.1)
                } else {
                    (&r.iter_pipeline, &r.iter_split_pipeline)
                };
                (a.for_mode(self.mode), b.for_mode(self.mode))
            }
        };
        let seed_pipeline = &r.seed_pipeline;
        // Mode 2 (floatexp) chunks through its OWN four-target pipelines; every other mode uses
        // the three-target pair. Resolved once here so the chunk block below stays mode-agnostic —
        // and note the fallback is the same one a 48-byte device already takes: if the mode-2 pair
        // is `None`, `chunk` resolves to `None` and this dispatch is clamped instead of split.
        // A custom formula chunks through its own module's pairs; the fixed module's would read
        // formula id 1000 and iterate the Mandelbrot step.
        // ⭐A trap frame's walk ([`MandelbrotParams::trap_walks`]): its own four-target pair in every
        // mode, the trap's running values in the fourth target. Built before this callback by the app
        // (`prepare_trap_walk_now`) or a worker, so this build is the fallback; a device without the
        // four targets has none, and the dispatch is clamped as a 48-byte device's is.
        let trap_walk = self.chunk_range.is_some() && self.trap_walks();
        let fe_walk = self.mode == 2;
        let trap_pair = if trap_walk {
            r.chunk_layout4.as_ref().map(|l| {
                r.trap_walk[trap_walk_slot(tier, fe_walk, masses)].get_or_init(|| {
                    build_trap_walk(
                        device,
                        r.iter_src.chunk_module(device, masses),
                        l,
                        tier,
                        fe_walk,
                        masses,
                        "the paint callback",
                    )
                })
            })
        } else {
            None
        };
        // ⭐…and a walk with masses but no trap, their term's own chunk pass (design/masses.md §14),
        // built by the app (`prepare_masses_chunk_now`) before this callback, so this build is the
        // fallback. Its resolve is the plain one.
        let masses_chunk = if self.chunk_range.is_some() && !trap_walk && masses.on() {
            let layout = if fe_walk {
                r.chunk_layout4.as_ref()
            } else {
                r.chunk_layout3.as_ref()
            };
            layout.map(|l| {
                r.masses_chunk[masses_chunk_slot(fe_walk, masses)].get_or_init(|| {
                    build_masses_chunk(
                        device,
                        r.iter_src.chunk_module(device, masses),
                        l,
                        fe_walk,
                        masses,
                        "the paint callback",
                    )
                })
            })
        } else {
            None
        };
        // ⭐…and a walk of a frame whose passes cannot carry its statistics (any accumulated as the
        // orbit runs, but the trap's alone in a frame `trap_walks` takes) has no chunk pipelines: its
        // dispatch is clamped, as on a device without the state targets, rather than resolved without
        // its lanes (`AUX_NONE`: one flat color, as the twin's frames were, 2026-11-18). The app asks
        // the same rule (`walk_carries_stats`) and never sends one; this says so once if it does.
        let walk_refused =
            self.chunk_range.is_some() && !trap_walk && self.iter_stats().accumulates();
        if walk_refused && !WALK_REFUSED_SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "[fd-gpu] a walk was asked of a frame whose passes cannot carry its statistics ({}): its pass is clamped",
                self.iter_stats()
            );
        }
        let (chunk_pipeline, resolve_pipeline, state_bgl, chunk_targets) =
            match (self.custom.as_ref(), r.custom.as_ref()) {
                _ if walk_refused => (None, None, &r.state_bgl, 3usize),
                _ if trap_walk => (
                    trap_pair.map(|p| &p.0),
                    trap_pair.map(|p| &p.1),
                    &r.state_bgl4,
                    4usize,
                ),
                (Some(_), Some(p)) if self.mode == 2 => {
                    let pair = p.chunk_fe.as_ref();
                    (
                        pair.map(|c| &c.0),
                        pair.map(|c| &c.1),
                        &r.state_bgl4,
                        4usize,
                    )
                }
                (Some(_), Some(p)) => {
                    let pair = p.chunk.as_ref();
                    (pair.map(|c| &c.0), pair.map(|c| &c.1), &r.state_bgl, 3usize)
                }
                // With masses: their chunk pass, or none (the dispatch clamped) where the device has
                // no layout for it; never the plain pass, which would iterate without their term.
                _ if masses.on() && fe_walk => (
                    masses_chunk,
                    r.resolve_fe_pipeline.as_ref(),
                    &r.state_bgl4,
                    4usize,
                ),
                _ if masses.on() => (
                    masses_chunk,
                    r.resolve_pipeline.as_ref(),
                    &r.state_bgl,
                    3usize,
                ),
                _ if self.mode == 2 => (
                    r.chunk_fe_pipeline.as_ref(),
                    r.resolve_fe_pipeline.as_ref(),
                    &r.state_bgl4,
                    4usize,
                ),
                _ => (
                    r.chunk_pipeline.as_ref(),
                    r.resolve_pipeline.as_ref(),
                    &r.state_bgl,
                    3usize,
                ),
            };
        let esc_min_seed = &r.esc_min_seed;
        // Progressive-SSAA passes (disjoint fields, borrowed alongside the per-view resources).
        // Field by field (not `color_pair_for`): `r` is borrowed in parts here. Binary decomposition
        // and the rays only in the twin that has them compiled in (`angle_lines`), built here the
        // first time if the start-up's worker has not (`warm_color_lines`).
        let lines = self.angle_lines();
        let color_pipeline = match (&r.hook, hook_key) {
            (Some(h), Some(k)) if h.key == k => h.pair.get(device, lines, "the paint callback"),
            _ => r.color.get(device, lines, "the paint callback"),
        };
        let accum_pipeline = &r.accum_pipeline;
        let present_pipeline = &r.present_pipeline;
        let accum_bgl = &r.accum_bgl;
        let present_bgl = &r.present_bgl;
        let accum_format = r.target_format;
        let view = r.views.get_mut(&self.view_id).unwrap();

        // Drain any timestamp readback armed on an earlier frame before this frame may re-arm it:
        // every timer of the ring moves on; the first publishes into the iterate sinks as it always
        // did, and the oldest finished extra into its own — one each a frame, since the app drains
        // one of each a frame (a second would overwrite the first unread).
        if view.timing.iter().any(|t| t.state == TimingState::Mapping) {
            let _ = device.poll(wgpu::Maintain::Poll);
        }
        for t in view.timing.iter_mut() {
            t.advance();
        }
        if let Some(t) = view.timing.first_mut() {
            t.publish(
                queue,
                self.iterate_ms.as_ref(),
                self.iterate_steps.as_ref(),
                self.iterate_frame.as_ref(),
                self.iterate_armed_us.as_ref(),
                self.iterate_prov.as_ref(),
            );
        }
        if let Some(t) = view.timing.iter_mut().skip(1).filter(|t| t.state == TimingState::Ready).min_by_key(|t| t.frame) {
            t.publish(queue, self.extra_ms.as_ref(), self.extra_steps.as_ref(), self.extra_frame.as_ref(), None, None);
        }
        if let Some(t) = view.live_timing.as_mut() {
            t.pump(
                device,
                queue,
                self.live_ms.as_ref(),
                self.live_steps.as_ref(),
                self.live_frame.as_ref(),
                None,
                self.live_prov.as_ref(),
            );
        }
        if self.pass_clock.is_some() && view.pass_clock.is_none() {
            view.pass_clock = PassClock::new(device);
        }
        if let Some(c) = view.pass_clock.as_mut() {
            c.pump(device, queue, self.pass_clock.as_ref());
        }
        // Same for the event-counter readback (adaptive iteration budget + live-normalize feedback).
        view.counter_read.pump(
            device,
            self.maxiter_count.as_ref(),
            self.norm_range.as_ref(),
            self.grad_range.as_ref(),
            self.grad_hist.as_ref(),
            self.work_counters.as_ref(),
            self.norm_sig_out.as_ref(),
            self.norm_complete_out.as_ref(),
            self.content_out.as_ref(),
            self.step_out.as_ref(),
            self.norm_hist_out.as_ref(),
            self.trap_window_out.as_ref(),
            self.trap_dist_out.as_ref(),
            self.inside_window_out.as_ref(),
            self.stat_fit_out.as_ref(),
            self.grid_read_out.as_ref(),
        );

        // The offscreen iteration texture is (resolution × ss). It must not exceed
        // the device's max 2D texture dimension (e.g. 8192) or wgpu fatally errors —
        // this happens on large/maximized windows. Drop supersampling first (keeps
        // native resolution), then clamp the base as a last resort.
        let max_dim = device.limits().max_texture_dimension_2d;
        let base = [
            self.resolution[0].clamp(1, max_dim),
            self.resolution[1].clamp(1, max_dim),
        ];
        let mut ss = self.ss.max(1);
        while ss > 1
            && (base[0].saturating_mul(ss) > max_dim || base[1].saturating_mul(ss) > max_dim)
        {
            ss -= 1;
        }
        let size = [(base[0] * ss).min(max_dim), (base[1] * ss).min(max_dim)];
        // Life: load / step / download now (the stepper submits its own work and waits for its
        // read-backs), and key the display on what it will draw.
        let life_key = match (self.life.as_deref(), life_r.as_mut()) {
            (Some(f), Some(l)) => l.update(device, queue, f, size, ss),
            _ => 0,
        };
        let lsystem_key = match (self.lsystem.as_deref(), lsystem_r.as_mut()) {
            (Some(f), Some(l)) => l.update(device, queue, f, size, ss),
            _ => 0,
        };
        let lsystem_on = self.lsystem.is_some() && lsystem_r.is_some();
        // Life or an L-system: a class whose picture is not an iterate (no iterate timers).
        let life_on = (self.life.is_some() && life_r.is_some()) || lsystem_on;
        // A zero-area tile is a "hold" frame (another view owns this frame's tile slot): render
        // nothing, keep the texture exactly as it is — like a reprojection with no translation.
        let hold = self.tile.is_some_and(|t| t[2] == 0 || t[3] == 0);
        // A frame from another device for the LIVE G-buffer (`adopt`), installed first: of these
        // very params it stands in for the iterate (`adopted`, recorded at this frame's key
        // below); of another view it is simply what the texture now holds — this frame's
        // reprojection shows it, a snapshot taken below copies it, and the next real frame renders
        // over it.
        let mut adopted = false;
        if let Some(f) = self.adopt.as_deref().filter(|_| !self.adopt_hold) {
            let exact = self.reproject != 1 && !hold && f.fits(size, ss);
            f.stage(encoder);
            view.adopt(device, encoder, color_bgl, seed_pipeline, f);
            if exact {
                adopted = true;
            } else {
                view.last_iter_key = None;
                view.last_tile = None;
                view.last_ss = f.ss;
                view.last_panel = self.display_res;
                view.rendered = true;
                view.writes += 1;
                view.picture = view.picture.after_pass(true, 0);
                // Another view's pixels: nothing may seed from them or average over them.
                view.content_stamp = None;
                view.content_foreign = true;
                // …yet wholly ONE view's, the one the app names for it (`adopt_stamp`).
                view.pixels_stamp = (self.adopt_stamp != 0).then_some(self.adopt_stamp);
            }
        }
        // Pan reprojection: keep the frozen iteration texture (only valid once something has
        // been rendered into it). Skip the resize so the texture isn't cleared, and color it
        // with the ss it was built at.
        let reproject = self.reproject == 1 && view.rendered;
        // Present-gating ("prefer detail" stage B): snapshot the current — complete — frame into
        // the hold pair BEFORE any compose pass lands this frame. A seed-pipeline draw is the
        // copy (the seeded_resize idiom; at equal size it is 1:1), so no texture-usage changes.
        // The compose passes below then rebuild the LIVE buffer invisibly while the color pass
        // serves the hold; when the app drops `display_hold`, the finished frame reveals whole.
        //
        // ⛔⭐⭐**BEFORE THE RESIZE, NOT AFTER IT.** This block used to sit below the resize, and a
        // pinned refresh that starts at a different resolution from the texture — the motion
        // resolution ladder changes it every second or so on a deep dive — resized the texture
        // first, which CLEARS it (the content stamp never matches mid-dive, so it cannot seed),
        // and then snapshotted the cleared texture: a black hold, served for the whole walk.
        // Lined up frame by frame against a user's recording (2026-09-20, 2^584 at 4×), that was
        // the black half of "the screen flashes and goes to a flat color". The snapshot is of
        // the frame that WAS there, at its own size (`HoldState::size` carries it, and the color
        // pass fits the hold by its own size), so it does not care what size the live texture is
        // about to become.
        if self.hold_copy && view.rendered {
            let ht = make_iter_texture(device, view.size);
            let ha = make_iter_texture(device, view.size);
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.hold_copy"),
                    color_attachments: &[attach(&ht), attach(&ha)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(seed_pipeline);
                pass.set_bind_group(0, &view.color_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            let bg = make_color_bg(device, color_bgl, &view.color_uniform, &view.lut_buf, &ht, &ha);
            // ⭐W6 (U42): the snapshot is of the pixels as they are — the app's transform displays
            // it from the view the app believes they are (`hold_stamp`); record whether they are.
            let stamp_ok = self.hold_stamp != 0 && view.pixels_stamp == Some(self.hold_stamp);
            view.hold = Some(HoldState {
                bg,
                size: view.size,
                ss: view.last_ss.max(1),
                panel: view.last_panel,
                count_base: view.last_count_base,
                stamp_ok,
            });
        }
        // …or for the HOLD (`adopt_hold`): it becomes what the display serves, over any snapshot.
        if let Some(f) = self.adopt.as_deref().filter(|_| self.adopt_hold && self.display_hold) {
            f.stage(encoder);
            view.hold = Some(view.hold_of(device, color_bgl, f, self.display_res));
        }
        if !reproject && !hold && !adopted && size != view.size {
            // ⛔**THE SEED MAY ONLY CARRY THIS VIEW'S OWN PIXELS.** Seeding exists so a resolution
            // change mid-settle refines in place instead of against black, which is right when the
            // content is this view at another size. Across a VIEW change it instead copies another
            // location into the texture the settle is about to refine, and the tiles that follow
            // only overwrite what they cover — so whatever they miss stays on screen, and is then
            // folded into the progressive average at full weight as sample 0 and carried through
            // every later sample. That is the "transparent overlay of another location" report,
            // and it passes every existing guard: the frame is not a reprojection, not held, not
            // mid-grid, and its VIEWPORT is the new one, so the fold tripwire stays silent.
            // The motion-resolution controller changes this size constantly during a dive, so the
            // window is not rare — one field session flipped its frame pricing 278 times.
            // Clearing costs one settle pass against black; seeding the wrong view costs an image
            // that is quietly wrong.
            let seedable = seed_allowed(
                view.rendered,
                self.tile.is_some(),
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
            );
            if seedable {
                view.seeded_resize(device, encoder, color_bgl, seed_pipeline, size);
                // Same pixels, resampled: still wholly this view.
            } else {
                // `resize` clears, which also clears the provenance: blank has nothing to bleed
                // through. The app sees the cleared stamp through `content_stamp_out` and logs it.
                view.resize(device, color_bgl, size);
            }
        }
        // The gate only engages while the app asserts it AND a snapshot exists (a cold start has
        // nothing to hold — composition shows live, the graceful fallback). A frame without the
        // flag drops the snapshot: memory back, display live.
        //
        // ⭐W6 (U59, U42): …and only a snapshot the app verified as a picture (`hold_verified`, its
        // first consumer that is not a `format!`) whose pixels are the view the app named. Otherwise
        // the display shows live — the cold-start fallback — and says why (`hold_out`).
        let stamp_ok = view.hold.as_ref().is_some_and(|h| h.stamp_ok);
        let gate = serves_hold(self.display_hold, self.hold_verified, view.hold.as_ref().map(|h| h.stamp_ok));
        if let Some(o) = &self.hold_out {
            let why = if !self.display_hold {
                0
            } else if view.hold.is_none() {
                hold_why::NO_SNAPSHOT
            } else {
                (if gate { hold_why::SERVED } else { 0 })
                    | (if self.hold_verified { 0 } else { hold_why::UNVERIFIED })
                    | (if stamp_ok { 0 } else { hold_why::STAMP })
            };
            o.store((self.pass_frame << 8) | why, std::sync::atomic::Ordering::SeqCst);
        }
        if !self.display_hold {
            view.hold = None;
        }
        // A held frame (reprojection, tile-hold, or the present-gate) displays an EXISTING
        // texture, so it must be colored at the ss and size that texture was built with.
        let held = reproject || hold;
        // The count base of the texture this frame colors (coloring plan D2), as the ss: the hold
        // snapshot's under the gate, else the view's texture's (a pass below that stores at another
        // base writes the uniform again).
        let color_base = if gate { view.hold.as_ref().map_or(0, |h| h.count_base) } else { view.last_count_base };
        let (map_offset, map_lo, fade_offset, fade_lo) = self.count_map_words(color_base);
        let color_ss = if gate {
            view.hold.as_ref().map(|h| h.ss).unwrap_or(1).max(1)
        } else if held {
            view.last_ss.max(1)
        } else {
            ss
        };

        // Coloring uniform is cheap — refresh every frame so recolor is instant. The LUT goes up
        // with it, and `write_lut` hands back the length it actually wrote so the count the shader
        // bounds its reads with can never disagree with the buffer's contents.
        let (lut_len, lut_smooth) = write_lut(queue, &view.lut_buf, &self.lut, self.lut_smooth);
        let iw = self.interior.upload(queue, &view.lut_buf);
        let eqw = eq_words(self.equalize.as_ref(), self.palette_fade.equalize.as_ref());
        // Each word helper once, its tuple read by field below (hygiene stage 4a, GPU-04).
        let band = band_texture_words(self.color_method, self.band_texture);
        let layer = stat_layer_words(self.color_method, self.stat_layer, &self.stat_fit);
        let bump = stat_bump_words(self.color_method, self.stat_bump, &self.stat_fit);
        let gloss = stat_gloss_words(self.color_method, self.stat_gloss, &self.stat_fit);
        // A frozen frame of a panel of another shape keeps its proportions (`held_fit`): its width in
        // `out_res`, its offset in its own widths, and the panel's pixels across it for the distance.
        let fit_w = if gate {
            view.hold.as_ref().map_or(1.0, |h| held_fit(self.display_res, h.panel))
        } else if reproject {
            held_fit(self.display_res, view.last_panel)
        } else {
            1.0
        };
        let cu = ColorUniforms {
            lut_len,
            cycle: self.cycle,
            offset: map_offset,
            ss: color_ss,
            light: self.light,
            light_angle: self.light_angle,
            light_height: self.light_height,
            de_on: self.de_on,
            de_strength: self.de_strength,
            de_width: self.de_width,
            de_phase: self.de_phase,
            color_method: self.color_method,
            aa_filter: self.aa_filter.max(1),
            // The present-gate displays the hold snapshot exactly like a reprojection — the
            // app supplies the uv transform that tracks the (frozen) view it was taken at.
            reproject: (reproject || gate) as u32,
            uv_offset: [self.uv_offset[0] * fit_w, self.uv_offset[1]],
            uv_scale: if self.uv_scale > 0.0 { self.uv_scale } else { 1.0 },
            vig_on: self.vignette.on,
            vig_dim: self.vignette.dim,
            vig_soft: self.vignette.soft,
            vig_center: self.vignette.center,
            vig_radius: self.vignette.radius,
            lut_smooth,
            interior_col: self.interior_col,
            // For a reprojection the frozen iteration texture may have been rendered at a REDUCED
            // resolution (motion `res_scale`) — which now happens mid-dive since v0.1.58/59 refresh
            // floatexp while moving. The color-pass aspect-fit is `fit = out_res / screen_dim` where
            // `screen_dim` is the frozen texture's base resolution; if `out_res` were the current
            // (native) frame size, `fit = 1/res_scale > 1` would shrink the frozen content into a
            // central patch ringed by the average color (a "circle" that resizes as `res_scale`
            // varies and slides with `uv_off` — the deep-zoom "jumping" artifact). Use the frozen
            // texture's own base resolution so `fit = 1` (identity) and the sampler upscales it to
            // fill the view. Native (settled) frozen frames are unchanged. A window resized under a
            // frozen frame is fitted by the two panels' own shapes instead (`fit_w`).
            out_res: if gate {
                let h = view.hold.as_ref().unwrap();
                [
                    (h.size[0] as f32 / color_ss as f32).max(1.0) * fit_w,
                    (h.size[1] as f32 / color_ss as f32).max(1.0),
                ]
            } else if held {
                [
                    (view.size[0] as f32 / color_ss as f32).max(1.0) * fit_w,
                    (view.size[1] as f32 / color_ss as f32).max(1.0),
                ]
            } else {
                [base[0] as f32, base[1] as f32]
            },
            norm_mode: self.norm_mode,
            norm_lo: map_lo,
            aa_palette: self.aa_palette.gpu_word(),
            fade_weight: self.palette_fade.weight,
            fade_mode: self.palette_fade.mode,
            fade_lo,
            fade_cycle: self.palette_fade.cycle,
            fade_offset,
            // The panel this view fills (`display_res`): a reduced motion frame's texels are larger
            // than its pixels, and a held frame's texture is not this frame's size.
            display_w: self.display_res[0] as f32 / fit_w,
            interior_mode: iw.mode,
            lut2_len: iw.lut2_len,
            lut2_smooth: iw.lut2_smooth,
            interior_cycle: iw.cycle,
            interior_offset: iw.offset,
            aa_ln_p: aa_ln_p(self.formula),
            aa_scale: aa_scale(self.aa_sample),
            tap_stride: 0,
            band_tex_center: band.2,
            hook_p: self.hook_params,
            wrap: self.wrap,
            steps: self.steps,
            edge_mode: self.edge.mode,
            edge_curve: self.edge.curve,
            edge_px: self.edge.width,
            edge_strength: self.edge.strength,
            band_tex: band.0,
            band_tex_amount: band.1,
            edge_col: [self.edge.color[0], self.edge.color[1], self.edge.color[2], 1.0],
            grid_on: self.grid.gpu_on(),
            grid_spacing: self.grid.spacing,
            grid_width: self.grid.width,
            grid_strength: self.grid.strength,
            grid_col: self.grid.gpu_color(),
            relief_steep_px: self.relief.gpu_steep_px(),
            relief_highlight: self.relief.gpu_highlight(),
            relief_shininess: self.relief.shininess,
            tile_apron: 0,
            relief_hl_col: self.relief.gpu_color(),
            eq: eqw.row,
            eq_knots: eqw.knots,
            fade_eq_knots: eqw.fade_knots,
            band_tex_near: band.3,
            layer_stat: layer.0,
            layer_blend: layer.1,
            layer_contrast: layer.2,
            layer_opacity: layer.3,
            layer_center: layer.4,
            uv_turn: self.uv_turn,
            bump_stat: bump.0,
            bump_height: bump.1,
            bump_center: bump.2,
            period_strength: iw.period_strength,
            gloss_stat: gloss.0,
            gloss_amount: gloss.1,
            gloss_center: gloss.2,
            count_base: color_base as f32,
            angle_phase: self.angle.gpu_phase(),
            binary_strength: self.angle.gpu_binary(),
            angle_nu_floor: angle_form_words(self.formula).0,
            ray_base: angle_form_words(self.formula).1,
            period_trap_lo: iw.period_trap[0],
            period_trap_k: iw.period_trap[1],
            bump_contrast: bump.3,
            gloss_contrast: gloss.3,
            shape_kind: self.shape_kind.gpu_id(),
            settles: u32::from(self.settled_lanes()),
            _pad_shape: [0; 2],
        };
        queue.write_buffer(&view.color_uniform, 0, bytemuck::bytes_of(&cu));
        view.last_cu = Some(cu);
        view.last_hook = hook_key;

        // Upload the reference orbit when it changed (app caches it). The BLA tree (if any) is
        // appended right after it in the same buffer, starting at index `orbit_len`.
        //
        // ⭐⭐**AND THE TREE WHEN IT CHANGED, under the same orbit.** The app rebuilds a reference's
        // tree when the view zooms out past the `dc_max` it was built for (render.rs, the live BLA
        // cache: `bla_id` keeps the orbit's id), and patches its aux lanes when a stripe or trap
        // slider moves — both a NEW tree for an unchanged `orbit_id`. Keyed on the orbit alone,
        // neither reached the buffer: the iterate kept a tree whose validity radii were reckoned for
        // a smaller view than the one it drew (seen in `--zoomtest 10 --zoomtest-then-log2 100`:
        // every frame of the second leg ran on the tree uploaded before the 13-octave jump out).
        let bla_ptr = if self.bla.is_empty() { 0 } else { std::sync::Arc::as_ptr(&self.bla) as usize };
        // A Julia view's critical orbit goes in after the reference (`crit_span`): with it, or
        // whenever it changes under the same orbit (it is built with the reference, so it should not).
        let crit_ptr = if self.crit.is_empty() { 0 } else { std::sync::Arc::as_ptr(&self.crit) as usize };
        let limit_slots = (device.limits().max_storage_buffer_binding_size as u64 / 16).max(1);
        let crit = self.crit_span(limit_slots);
        // Which of the parts after the orbit this GPU's buffer holds whole; the uniform below turns
        // the others off.
        let fits = self.ref_fits(limit_slots);
        let new_orbit = self.orbit_id != view.last_orbit_id;
        let new_tree = self.bla_on == 1 && bla_ptr != 0 && bla_ptr != view.last_bla_ptr;
        let new_crit = crit_ptr != view.last_crit_ptr;
        // The trap outline goes in after everything else (F4 part 4), also with no orbit at all (a
        // direct frame): written whenever the block runs, which it does for a new outline alone.
        let outline_base = self.outline_base();
        let outline = self.outline.as_deref();
        let new_outline = outline.map_or((0, 0), |o| (o.key, outline_base)) != view.last_outline;
        // ...and after it the two-mode round drums' radial tables (coloring plan §12, step 8), built
        // when their modes or their place change.
        let table_modes = self.drum_table_modes();
        let tables_base = self.drum_tables_base();
        let tables_len = drum_tables_len(table_modes);
        let tables_key = (drum_tables_key(table_modes), tables_base);
        let new_tables = tables_len > 0 && tables_key != view.last_drum_tables;
        if (new_orbit || new_tree || new_crit || new_outline || new_tables)
            && (!self.orbit.is_empty() || outline.is_some() || tables_len > 0)
        {
            let rn_bla: &[[f32; 4]] = if self.rn_bla_k() > 0 { self.rn_bla.as_slice() } else { &[] };
            let want = (tables_base + tables_len) as u64;
            if want > limit_slots {
                // The app sizes a reference to its buffer (`orbit_len_cap_for`), so this says that
                // sizing is wrong. `fits` below switches off what the shader must not walk cut short.
                eprintln!(
                    "[fd-gpu] the reference needs {want} buffer slots and this GPU holds {limit_slots}: orbit {}, tree {} ({}), u-space tree {} ({}), outline ({})",
                    self.orbit.len(),
                    self.after_orbit().len(),
                    if fits.tree { "in" } else { "left out" },
                    rn_bla.len(),
                    if fits.rn_tree { "in" } else { "left out" },
                    if fits.outline { "in" } else { "left out" },
                );
            }
            let total = want.min(limit_slots) as u32;
            // A grown buffer is a new, empty one: the orbit goes in again too.
            let grows = total > view.orbit_cap;
            view.ensure_orbit_capacity(device, iter_bgl, total);
            // ⛔Every write goes through here: one past the buffer's end is a validation error, which
            // closes the app.
            let (buf, cap) = (&view.orbit_buf, u64::from(view.orbit_cap));
            let put = |at: usize, data: &[[f32; 4]]| {
                let n = slots_that_fit(at, data.len(), cap);
                if n > 0 {
                    queue.write_buffer(buf, at as u64 * 16, bytemuck::cast_slice(&data[..n])); // 16 B per [f32;4]
                }
            };
            if new_orbit || grows {
                put(0, self.orbit.as_slice());
            }
            // The tree, or the masses' momentum's V samples (`after_orbit`; they come with the orbit).
            let after = self.after_orbit();
            put(self.orbit.len(), after);
            put(self.orbit.len() + after.len(), rn_bla);
            if crit[1] > 0 {
                put(crit[0] as usize, &self.crit[..crit[1] as usize]);
            }
            if let Some(o) = outline {
                put(outline_base, o.data.as_slice());
            }
            if tables_len > 0 {
                put(tables_base, drum_tables(table_modes).as_slice());
            }
            view.last_drum_tables = tables_key;
            view.last_orbit_id = self.orbit_id;
            view.last_bla_ptr = bla_ptr;
            view.last_crit_ptr = crit_ptr;
            view.last_outline = outline.map_or((0, 0), |o| (o.key, outline_base));
            view.last_iter_key = None; // force re-iterate against the new orbit / tree
        }

        // Re-iterate only when the view / orbit changed.
        let key = self.iter_key(size, life_key, lsystem_key);
        // Re-render when the key changed (new view/orbit/size) OR when a tiled settle advanced to a
        // new rect under an unchanged key — OR when a chunked progression advanced its iteration
        // range (same idea, on the iteration axis). A completed grid/progression keeps sending its
        // final rect/range, so the triple stops changing and the frame is served from the texture.
        if !reproject
            && !hold
            && !adopted
            && (view.last_iter_key != Some(key)
                || view.last_tile != self.tile
                || view.last_chunk != self.chunk_range
                || view.last_probe != self.probe_nonce
                || view.last_split != self.split)
        {
            // W6 (U14): this frame RAN a pass — say so, and why, before anything else is recorded.
            if let Some(o) = &self.ran_out {
                let why = match &view.last_iter_key {
                    None => ran_why::FORCED,
                    Some(k) if *k != key => ran_why::KEY,
                    Some(_) => 0,
                } | if view.last_tile != self.tile { ran_why::TILE } else { 0 }
                    | if view.last_chunk != self.chunk_range { ran_why::CHUNK } else { 0 }
                    | if view.last_probe != self.probe_nonce { ran_why::PROBE } else { 0 }
                    | if view.last_split != self.split { ran_why::SPLIT } else { 0 }
                    // The same test as the timer's `arm_ts` below: a chunk pass (the pipelines
                    // exist) whose range is empty.
                    | if matches!(
                        (self.chunk_range, chunk_pipeline, resolve_pipeline),
                        (Some([s, e]), Some(_), Some(_)) if s >= e
                    ) {
                        ran_why::EMPTY
                    } else {
                        0
                    }
                    // …and one that resumes a walk whose state is not there (freed below by any
                    // other pass, or never this size or kind): the chunk branch makes a blank one.
                    | if chunk_pipeline.is_some()
                        && resolve_pipeline.is_some()
                        && resumes_without_state(
                            self.chunk_range,
                            view.chunk_state
                                .as_ref()
                                .is_some_and(|s| s.size == size && s.targets == chunk_targets && s.aux == trap_walk),
                        )
                    {
                        ran_why::NO_STATE
                    } else {
                        0
                    };
                o.store((self.pass_frame << 8) | why, std::sync::atomic::Ordering::SeqCst);
            }
            // THE GRID'S COUNT (`grid_tally`): a tile that adds to its grid's bins its values as the
            // grid's first tile did, and any other pass ends the count.
            let bins = TallyBins { norm_sig: self.norm_sig, norm_base: self.norm_base, stat_hist: self.stat_hist };
            let (tally, adds) = tally_step(view.tally.take(), self.grid_tally.filter(|_| self.tile.is_some()), bins);
            view.tally = tally;
            let bins = tally.map_or(bins, |t| t.bins);
            // Per-texel step *mantissa*: span_mantissa (= span · 2^-delta_exp, already O(1))
            // divided by the texture dim. The shared exponent carries the true scale, so no
            // tiny span / huge 2^-delta_exp ever appears here → no underflow/overflow at depth.
            let split = |v: f64| -> (f32, f32) {
                let hi = v as f32;
                (hi, (v - hi as f64) as f32)
            };
            let (sxh, sxl) = split(self.span_mantissa.x / size[0] as f64);
            let (syh, syl) = split(self.span_mantissa.y / size[1] as f64);
            // Mode 0's fold, scanned once per orbit and iteration count.
            let fold = if self.mode != 0 {
                [0; 4]
            } else {
                let k = (self.orbit_id, self.orbit_len, self.max_iter);
                match view.fold_cache {
                    Some((ck, f)) if ck == k => f,
                    _ => {
                        let f = ref_fold(&self.orbit, self.orbit_len, self.max_iter);
                        view.fold_cache = Some((k, f));
                        f
                    }
                }
            };
            // The fold row's last two words: the critical orbit uploaded above (`crit_span`), any mode.
            let fold = [fold[0], fold[1], crit[0], crit[1]];
            let mut iu = IterUniforms {
                step: [sxh, sxl, syh, syl],
                ref_offset: self.ref_offset.to_array(),
                center: self.center,
                julia_c: self.julia_c,
                res: [size[0] as f32, size[1] as f32],
                // Sub-pixel grid shift for progressive SSAA (0 = classic). `jitter` is in DISPLAY
                // pixels; `px_offset` is in iteration-texture texels, so scale by `ss` — otherwise a
                // ±0.5 jitter only moves ±0.5/ss of a display pixel, inside the existing ss×ss box,
                // and the accumulated samples barely differ (no de-speckle).
                px_offset: [self.jitter[0] * ss as f32, self.jitter[1] * ss as f32],
                max_iter: self.max_iter,
                orbit_len: self.orbit_len,
                mode: self.mode,
                formula: self.formula,
                julia: self.julia,
                delta_exp: self.delta_exp,
                orbit_stats: self.iter_stats().bits(),
                stripe_freq: self.stripe_freq,
                trap_type: self.trap_type,
                aux_on: aux_on_word(
                    self.iter_stats().accumulates(),
                    self.stripe_tail,
                    self.stripe_tail_len,
                    self.shape_kind.gpu_id(),
                ),
                sa_skip: self.sa_skip,
                glitch_on: 0, // live view never runs glitch detection (single-ref + rebasing)
                sa_a: self.sa_a,
                sa_b: self.sa_b,
                sa_c: self.sa_c,
                sa_a_exp: self.sa_a_exp,
                sa_b_exp: self.sa_b_exp,
                sa_c_exp: self.sa_c_exp,
                bla_on: if fits.tree { self.bla_on } else { 0 },
                start_iter: 0,
                end_iter: 0,
                gather: [0; 2],
                tail: tail_word(
                    self.walks_period(),
                    self.interior.shading.walks_distance(),
                    self.settled_lanes(),
                ),
                rn: self.rn_uniform(fits.rn_tree),
                map: StripMap::default(),
                fold,
                trap: trap_uniform(self.trap_place),
                trap_in: trap_in_uniform(self.trap_type, self.trap_place, self.trap_in, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
                trap_in_row: trap_in_uniform(self.trap_type, self.trap_place, self.trap_in, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
                outline_row: outline_row(self.outline_base(), self.outline.as_deref(), fits.outline),
                trap_tail: trap_tail_row(self.trap_tail, self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
                count_row: count_row(0),
                view_rot: view_rot_row(self.rotation),
                basin_a: basin_rows(self.basin.as_ref()).0,
                basin_k: basin_rows(self.basin.as_ref()).1,
                cparam: custom::uniform_params(self.custom.as_deref()),
                cycle_stop: cycle_stop_row(self.cycle_stop),
                stat_hist: bins.stat_hist.row(),
                trap_wave: trap_wave_rows(
                    self.trap_type,
                    self.trap_place,
                    self.trap_in,
                    self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    self.drum_tables_base(),
                )
                .0,
                trap_in_wave: trap_wave_rows(
                    self.trap_type,
                    self.trap_place,
                    self.trap_in,
                    self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    self.drum_tables_base(),
                )
                .1,
                mass_head: mass_rows(self.masses.as_ref()).0,
                mass_rows: mass_rows(self.masses.as_ref()).1,
                optic_head: optic_rows(self.masses.as_ref(), self.orbit.len()).0,
                optic_soft: optic_rows(self.masses.as_ref(), self.orbit.len()).1,
                optic_rows: optic_rows(self.masses.as_ref(), self.orbit.len()).2,
            };
            // A split pass is a single full-frame pass by definition (`MandelbrotParams::split`).
            let split_on = self.split[0] > 1 && self.chunk_range.is_none() && self.tile.is_none();
            if split_on {
                iu.tail[2] = self.split[0];
                iu.tail[3] = self.split[1];
            }
            // Effective chunk: requested AND the resumable pipelines exist (the device granted the
            // 48-byte color-attachment limit). A device that couldn't grant it clamps THIS dispatch
            // to the app's per-frame step instead — a capped image beats a lost device, and the
            // app repeats the (reset) range each frame so the display stays live.
            let chunk = match (self.chunk_range, chunk_pipeline, resolve_pipeline) {
                (Some(cr), Some(_), Some(_)) => Some(cr),
                (Some(cr), _, _) => {
                    iu.max_iter = iu.max_iter.min(cr[1].max(1));
                    None
                }
                _ => None,
            };
            if let Some([cs, ce]) = chunk {
                iu.start_iter = cs;
                iu.end_iter = ce;
                // Only the mode-2 chunk pipelines stop on a step cap (a trap walk's four targets in
                // the other modes do not).
                if chunk_targets == 4 && fe_walk {
                    iu.tail[1] = self.step_cap;
                }
            }
            // THE RUNNING COUNT (`MandelbrotParams::chunk_walk`): a live mode-2 chunk pass that
            // iterates something counts the pixels it leaves running; its readback carries the walk.
            // Only the mode-2 (`fs_iterate_chunk_fe`) pipelines count, so any other pass reads back
            // `walk` 0 and the app learns nothing from it, rather than a zero that looks real (a trap
            // walk's four targets in the other modes do not count either).
            let count_walk = match chunk {
                Some([s, e]) if s < e && chunk_targets == 4 && fe_walk && self.chunk_walk != 0 => {
                    self.chunk_walk
                }
                _ => 0,
            };
            iu.rn.pad[0] = (count_walk != 0) as u32;
            // THE COUNT BASE (coloring plan D2; `MandelbrotParams::count_base`): the one asked for on
            // a pass that rewrites the whole texture from scratch (no tile, no split, a walk's first
            // window), else the texture's own, so a texture never holds counts at two bases (a walk's
            // later windows resolve counts its earlier ones stored). A frame a base cannot apply to
            // stores at 0 whatever the texture held: its module writes the count as it is.
            let whole = self.tile.is_none() && !split_on && chunk.is_none_or(|[s, _]| s == 0);
            let base = if !self.count_base_applies() {
                0
            } else if whole {
                self.count_base
            } else {
                view.last_count_base
            };
            iu.count_row = count_row(base);
            // The fine escape histogram's base (`CTR_NORM_HIST`; the shader's `norm_base`), less the
            // count base: the histogram measures the counts as the pass stores them.
            iu.rn.pad[1] = ((f64::from(bins.norm_base) - f64::from(base)) as f32).to_bits();
            queue.write_buffer(&view.iter_uniform, 0, bytemuck::bytes_of(&iu));
            // Bracket the iterate with GPU timestamps when nothing is already in flight. This is the
            // only measurement of the deep iterate that isn't contaminated by vsync, repaint
            // scheduling, pipeline setup, or the offscreen path's different cost profile.
            // …except a chunked walk's EMPTY tail (`[end, end)`), which iterates nothing: it has no
            // cost to measure, and on the RX 6800 XT its timestamps were the only readings the
            // app's timing witness proved impossible (2 of 1,505, 2026-09-27: 42.6 ms inside an
            // 18.9 ms window, 118.8 inside 104). Leaving it unarmed frees the timer for real work.
            // (A Life display pass is not an iterate: it arms no iterate timer.)
            // ⭐…and with a RING (`timer_slots` above 1) every such pass: a timer is idle again two
            // frames after its pass, so with a pass a frame the one timer timed every other one and
            // half of all pin passes were never priced (2026-10-18, `gpu` trace: a reading every
            // second frame). The first timer is armed exactly as before; an extra takes a pass only
            // when it is busy.
            let ts_slot = if !life_on && !matches!(chunk, Some([s, e]) if s >= e) {
                if view.timing.first().is_some_and(|t| t.state == TimingState::Idle) {
                    Some(0)
                } else {
                    view.timing
                        .iter()
                        .enumerate()
                        .skip(1)
                        .take((self.timer_slots.max(1) - 1) as usize)
                        .find(|(_, t)| t.state == TimingState::Idle)
                        .map(|(k, _)| k)
                }
            } else {
                None
            };
            let arm_ts = ts_slot.is_some();
            // A live refresh's own timer (see `MandelbrotParams::live_timing`): single passes only.
            let arm_live = !life_on
                && self.live_timing
                && chunk.is_none()
                && view.live_timing.as_ref().is_some_and(|t| t.state == TimingState::Idle);
            // The diagnostic pass clock, when asked for, brackets EVERY pass (its own ring); an
            // armed pricer then takes its reading from the clock's ticks for this same pass.
            let clock_k = if self.pass_clock.is_some() && !life_on {
                view.pass_clock.as_mut().and_then(PassClock::take)
            } else {
                None
            };
            // Arm the event-counter readback for FULL-frame iterates only (a scissored settle tile
            // covers part of the frame, so its counts aren't a frame fraction) when the app wants
            // it and nothing is in flight. Zero the counters so this pass's tallies stand alone,
            // unless it adds to its grid's, read below once the last tile is in (`grid_tally`).
            let arm_ctr = self.maxiter_count.is_some()
                && self.tile.is_none()
                && view.counter_read.state == TimingState::Idle;
            if !adds {
                encoder.clear_buffer(&view.counters_buf, 0, None);
                // Seed the escape-range MIN slot to u32::MAX (the clear zeroed it; a zero floor would
                // make atomicMin a no-op). Queued writes execute before this encoder's passes… but the
                // clear above is IN the encoder and would run after — so write via the encoder too.
                encoder.copy_buffer_to_buffer(
                    esc_min_seed,
                    0,
                    &view.counters_buf,
                    (CTR_ESC_MIN * 4) as u64,
                    4,
                );
            }
            // Tile rect in TEXTURE pixels (base px × ss), clamped inside the target. Fragment
            // coordinates are absolute in the texture, so a scissored draw fills exactly this
            // sub-rect with the values a full-frame draw would have put there.
            let tile_px = self.tile.map(|t| {
                let x = t[0].saturating_mul(ss).min(size[0]);
                let y = t[1].saturating_mul(ss).min(size[1]);
                let w = t[2].saturating_mul(ss).min(size[0] - x);
                let h = t[3].saturating_mul(ss).min(size[1] - y);
                [x, y, w, h]
            });
            if let Some(k) = clock_k {
                view.pass_clock.as_ref().unwrap().marker_pass(encoder, PASS_CLOCK_Q * k as u32 + 2);
            }
            if let (true, Some(l)) = (lsystem_on, lsystem_r.as_ref()) {
                // -------- L-system: the segments into the G-buffer, over "interior" --------
                view.chunk_state = None;
                let attach = |v, clear| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.lsystem_segments"),
                    color_attachments: &[
                        attach(&view.tex_view, lsystem::CLEAR_MAIN),
                        attach(&view.aux_view, lsystem::CLEAR_AUX),
                    ],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                l.draw(&mut pass, &view.iter_bg);
            } else if let (true, Some(l)) = (life_on, life_r.as_ref()) {
                // -------- Life: the universe's cells into the G-buffer --------
                view.chunk_state = None;
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.life_display"),
                    color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                l.draw(&mut pass, &view.iter_bg);
            } else if let Some([_, _]) = chunk {
                // -------- chunked resumable iterate (iteration-range tiling) --------
                // One bounded pass over [start_iter, end_iter) into the ping-pong state, then a
                // cheap resolve of the settled state into the display G-buffer. Full-frame only
                // (`tile` is ignored on chunked frames — chunking bounds the iteration axis, which
                // is the axis a scissor can't). Ensure the state pair exists at this size.
                // Rebuild on a size change OR a target-count change: the two widths encode
                // different things in the same channels, so reusing one as the other would resume
                // a floatexp orbit from df32 state (or the reverse) rather than fail loudly.
                let need = view.chunk_state.as_ref().is_none_or(|s| {
                    s.size != size || s.targets != chunk_targets || s.aux != trap_walk
                });
                if need {
                    let tex = [
                        make_state_textures(device, size, chunk_targets),
                        make_state_textures(device, size, chunk_targets),
                    ];
                    let bg = [
                        make_state_bg(device, state_bgl, &tex[0]),
                        make_state_bg(device, state_bgl, &tex[1]),
                    ];
                    view.chunk_state = Some(ChunkState {
                        tex,
                        bg,
                        size,
                        targets: chunk_targets,
                        aux: trap_walk,
                    });
                }
                let st = view.chunk_state.as_ref().unwrap();
                let write = (self.chunk_idx % 2) as usize;
                let read = 1 - write;
                {
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    });
                    // Timestamps bracket the CHUNK pass — the cost the budget controller adapts.
                    let ts_writes = match clock_k {
                        Some(k) => Some(wgpu::RenderPassTimestampWrites {
                            query_set: &view.pass_clock.as_ref().unwrap().qs,
                            beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32),
                            end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 1),
                        }),
                        None => ts_slot.map(|k| wgpu::RenderPassTimestampWrites {
                            query_set: &view.timing[k].qs,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }),
                    };
                    let attachments: Vec<_> =
                        st.tex[write].iter().map(attach).collect();
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.chunk_pass"),
                        color_attachments: &attachments,
                        depth_stencil_attachment: None,
                        timestamp_writes: ts_writes,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(chunk_pipeline.unwrap());
                    pass.set_bind_group(0, &view.iter_bg, &[]);
                    pass.set_bind_group(1, &st.bg[read], &[]);
                    pass.draw(0..3, 0..1);
                }
                {
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    });
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.resolve_pass"),
                        color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                        depth_stencil_attachment: None,
                        timestamp_writes: clock_k.map(|k| wgpu::RenderPassTimestampWrites {
                            query_set: &view.pass_clock.as_ref().unwrap().qs,
                            beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 6),
                            end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 7),
                        }),
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(resolve_pipeline.unwrap());
                    pass.set_bind_group(0, &view.iter_bg, &[]);
                    pass.set_bind_group(1, &st.bg[write], &[]);
                    pass.draw(0..3, 0..1);
                }
            } else {
                // -------- ordinary single-pass iterate --------
                // A normal frame ends any chunked progression; free its state textures (~96 B/px).
                view.chunk_state = None;
                // A tile must compose with the tiles (and seed) already in the texture, so it loads
                // rather than clears. Full frames clear, as before. (`view.rendered` guards the
                // cold-start corner: a brand-new texture is zero-initialized either way.)
                // …and so must a split pass, over the sets its sibling passes wrote.
                let load = if (tile_px.is_some() || split_on) && view.rendered {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                };
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                });
                // One query set brackets the pass: the pass clock's, else the live timer's (whose
                // ticks the iterate timer then shares), else the iterate timer's.
                let ts_writes = match clock_k {
                    Some(k) => Some(wgpu::RenderPassTimestampWrites {
                        query_set: &view.pass_clock.as_ref().unwrap().qs,
                        beginning_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32),
                        end_of_pass_write_index: Some(PASS_CLOCK_Q * k as u32 + 1),
                    }),
                    None if arm_live => Some(wgpu::RenderPassTimestampWrites {
                        query_set: &view.live_timing.as_ref().unwrap().qs,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    None => ts_slot.map(|k| wgpu::RenderPassTimestampWrites {
                        query_set: &view.timing[k].qs,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.iterate_pass"),
                    color_attachments: &[attach(&view.tex_view), attach(&view.aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts_writes,
                    occlusion_query_set: None,
                });
                if let Some(t) = tile_px {
                    pass.set_scissor_rect(t[0], t[1], t[2], t[3]);
                }
                pass.set_bind_group(0, &view.iter_bg, &[]);
                if split_on {
                    // One instanced quad per 16-texel tile of the texture; the vertex stage drops
                    // the tiles of the other sets (`vs_split_tiles`).
                    let tiles = size[0].div_ceil(16) * size[1].div_ceil(16);
                    pass.set_pipeline(iter_split_pipeline);
                    pass.draw(0..6, 0..tiles);
                } else {
                    pass.set_pipeline(iter_pipeline);
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some(k) = clock_k {
                view.pass_clock.as_ref().unwrap().marker_pass(encoder, PASS_CLOCK_Q * k as u32 + 4);
                let PassClock { qs, slots, missed, .. } = view.pass_clock.as_mut().unwrap();
                let missed = *missed;
                let s = &mut slots[k];
                s.ticks = if chunk.is_some() { 8 } else { 6 };
                let base = PASS_CLOCK_Q * k as u32;
                encoder.resolve_query_set(qs, base..base + s.ticks, &s.resolve, 0);
                encoder.copy_buffer_to_buffer(&s.resolve, 0, &s.read, 0, 8 * PASS_CLOCK_Q as u64);
                s.meta = PassClockReading {
                    frame: self.pass_frame,
                    missed,
                    chunk,
                    tiled: chunk.is_none() && tile_px.is_some(),
                    steps: self.nominal_steps,
                    priced: ts_slot == Some(0),
                    ..Default::default()
                };
                s.state = TimingState::Recorded;
                if arm_ts {
                    // The pricer's reading is this pass's iterate ticks, exactly as if it had
                    // bracketed the pass itself.
                    let t = &mut view.timing[ts_slot.unwrap()];
                    encoder.copy_buffer_to_buffer(&s.resolve, 0, &t.read, 0, 16);
                    t.steps = self.nominal_steps;
                    t.frame = self.pass_frame;
                    t.prov = self.armed_provenance();
                    t.armed_us = witness_stamp(device, self.now_us);
                    t.state = TimingState::Recorded;
                }
                if arm_live {
                    let lt = view.live_timing.as_mut().unwrap();
                    encoder.copy_buffer_to_buffer(&s.resolve, 0, &lt.read, 0, 16);
                    lt.steps = self.nominal_steps;
                    lt.frame = self.pass_frame;
                    lt.prov = self.armed_provenance();
                    lt.state = TimingState::Recorded;
                }
            } else if arm_live {
                let lt = view.live_timing.as_mut().unwrap();
                encoder.resolve_query_set(&lt.qs, 0..2, &lt.resolve, 0);
                encoder.copy_buffer_to_buffer(&lt.resolve, 0, &lt.read, 0, 16);
                lt.steps = self.nominal_steps;
                lt.frame = self.pass_frame;
                lt.prov = self.armed_provenance();
                lt.state = TimingState::Recorded;
                if arm_ts {
                    // The same ticks, for the frame budget — as if its own timer had bracketed it.
                    let live_resolve = &view.live_timing.as_ref().unwrap().resolve;
                    let t = &mut view.timing[ts_slot.unwrap()];
                    encoder.copy_buffer_to_buffer(live_resolve, 0, &t.read, 0, 16);
                    t.steps = self.nominal_steps;
                    t.frame = self.pass_frame;
                    t.prov = self.armed_provenance();
                    t.armed_us = witness_stamp(device, self.now_us);
                    t.state = TimingState::Recorded;
                }
            } else if let Some(k) = ts_slot {
                let t = &mut view.timing[k];
                encoder.resolve_query_set(&t.qs, 0..2, &t.resolve, 0);
                encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
                t.steps = self.nominal_steps; // pair the cost with the time it took
                t.frame = self.pass_frame;
                t.prov = self.armed_provenance();
                t.armed_us = witness_stamp(device, self.now_us);
                t.state = TimingState::Recorded;
            }
            // The picture's step between neighboring pixels, which a single pass cannot measure as it
            // draws: into the counters it has just written, before they are copied. A grid's, once its
            // last tile has made the picture whole.
            let grid_whole = view.tally.is_some_and(|t| t.whole);
            if self.measure_step && (arm_ctr || grid_whole) && chunk.is_none() && !split_on && !life_on && !lsystem_on {
                if let Some(m) = pixel_step {
                    m.measure(device, encoder, &view.tex_view, &view.counters_buf, size, ss);
                }
            }
            if arm_ctr {
                encoder.copy_buffer_to_buffer(
                    &view.counters_buf,
                    0,
                    &view.counter_read.read,
                    0,
                    (COUNTER_SLOTS * 4) as u64,
                );
                // A split pass counts only its own set's pixels, so its fractions (capped pixels,
                // escaped pixels) are taken over that set: an even share of the frame.
                view.counter_read.px = (size[0] as u64) * (size[1] as u64)
                    / if split_on { self.split[0] as u64 } else { 1 };
                view.counter_read.max_iter = self.max_iter;
                view.counter_read.norm_sig = self.norm_sig;
                view.counter_read.norm_complete = self.norm_complete;
                view.counter_read.norm_base = self.norm_base;
                view.counter_read.stat_hist = self.stat_hist;
                view.counter_read.count_base = base;
                view.counter_read.content_tag = self.content_tag;
                view.counter_read.content_cursor =
                    self.chunk_range.map_or(self.max_iter, |[_, e]| e);
                view.counter_read.walk = count_walk;
                view.counter_read.prov = self.armed_provenance();
                view.counter_read.grid = 0;
                view.counter_read.state = TimingState::Recorded;
            }
            view.last_iter_key = Some(key);
            view.last_tile = self.tile;
            view.last_chunk = self.chunk_range;
            view.last_probe = self.probe_nonce;
            view.last_split = self.split;
            view.last_ss = ss; // remember the ss this texture was built at (for reprojection)
            view.last_panel = self.display_res;
            view.last_count_base = base; // ...and the base its counts are stored at
            // A pass that stored at another base than the texture held: the frame shows what it
            // wrote (unless the gate shows the snapshot), so its colors take the new base.
            if base != color_base && !gate {
                if let Some(mut c) = view.last_cu {
                    (c.offset, c.norm_lo, c.fade_offset, c.fade_lo) = self.count_map_words(base);
                    c.count_base = base as f32;
                    queue.write_buffer(&view.color_uniform, 0, bytemuck::bytes_of(&c));
                    view.last_cu = Some(c);
                }
            }
            view.rendered = true; // the texture now holds a real frame (survives orbit swaps)
            view.writes += 1;
            let last_split = !split_on || self.split[1] + 1 >= self.split[0];
            view.picture = view.picture.after_pass(self.picture_whole && last_split, self.aa_sample);
            // Provenance of what now sits in the texture. A FULL-frame pass rewrites every pixel,
            // so the texture becomes wholly this view. A TILE rewrites only its rect, so whatever
            // it does not cover is still whatever was there — clean if that was already this view,
            // foreign otherwise. A chunked pass resolves the whole frame, so it counts as full.
            let (stamp, foreign) = content_after_frame(
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
                self.tile.is_none(),
                false,
            );
            view.content_stamp = stamp;
            view.content_foreign = foreign;
            view.pixels_stamp = pixels_after_pass(view.pixels_stamp, self.view_stamp, self.tile.is_none());
        }
        if adopted {
            view.last_iter_key = Some(key);
            view.last_tile = self.tile;
            view.last_chunk = self.chunk_range;
            view.last_probe = self.probe_nonce;
            view.last_split = self.split;
            view.last_ss = ss;
            view.last_panel = self.display_res;
            view.rendered = true;
            view.writes += 1;
            view.picture = view.picture.after_pass(true, self.aa_sample);
            // A whole frame of this view.
            view.content_stamp = Some(self.view_stamp);
            view.content_foreign = false;
            view.pixels_stamp = Some(self.view_stamp);
        }
        // A finished grid's reading: copied on the frame of its last tile, or, with an earlier reading
        // still on its way back then, on the first frame after that finds the copy free. (A pass in
        // between ends the count, and with it the reading.)
        if let Some(t) = view.tally.filter(|t| t.whole && view.counter_read.state == TimingState::Idle) {
            view.tally = None;
            encoder.copy_buffer_to_buffer(&view.counters_buf, 0, &view.counter_read.read, 0, (COUNTER_SLOTS * 4) as u64);
            let c = &mut view.counter_read;
            c.px = (view.size[0] as u64) * (view.size[1] as u64);
            c.max_iter = self.max_iter;
            c.norm_sig = t.bins.norm_sig;
            c.norm_complete = true;
            c.norm_base = t.bins.norm_base;
            c.stat_hist = t.bins.stat_hist;
            c.count_base = view.last_count_base;
            c.grid = t.grid;
            c.state = TimingState::Recorded;
        }
        if reproject {
            let (stamp, foreign) = content_after_frame(
                view.content_stamp,
                view.content_foreign,
                self.view_stamp,
                false,
                true,
            );
            view.content_stamp = stamp;
            view.content_foreign = foreign;
        }
        // Publish the provenance for the app to read next frame. `u64::MAX` means "do not start an
        // average on this": either older pixels may remain, or the newest writes were made at a
        // different view than the one now being asked about.
        if let Some(sink) = self.pixels_stamp_out.as_ref() {
            sink.store(view.pixels_stamp.unwrap_or(u64::MAX), std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(sink) = self.content_stamp_out.as_ref() {
            let clean = !view.content_foreign && view.content_stamp == Some(self.view_stamp);
            sink.store(
                if clean { self.view_stamp } else { u64::MAX },
                std::sync::atomic::Ordering::Relaxed,
            );
        }

        // ---- progressive on-settle supersampling: fold this frame into the running average ----
        // The app sets `accum_commit` only when the (jittered) frame in `tex_view` is COMPLETE, so
        // this pays no attention to tiling — it colors the finished frame and folds it. `accum_reset`
        // (sample 0 / view change) restarts the mean; with `inv_weight = 1` the first sample simply
        // becomes the average, so no explicit clear is needed.
        if self.accum_commit {
            view.ensure_accum(device, accum_bgl, present_bgl, accum_format, base);
            let (n, src) = {
                let a = view.accum.as_ref().unwrap();
                if self.accum_reset { (0u32, 0usize) } else { (a.count, a.latest) }
            };
            let dst = 1 - src;
            let inv = 1.0 / (n as f32 + 1.0);
            queue.write_buffer(
                &view.accum.as_ref().unwrap().uniform,
                0,
                bytemuck::bytes_of(&AccumU { inv_weight: inv, _pad: [0.0; 3] }),
            );
            {
                let a = view.accum.as_ref().unwrap();
                let target = |v| wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                };
                // This frame's color → the frame target (the live color pass, offscreen).
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_color"),
                        color_attachments: &[Some(target(&a.frame))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(color_pipeline);
                    pass.set_bind_group(0, &view.color_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
                // Fold: avg[dst] = avg[src] + (frame − avg[src]) · inv_weight.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_fold"),
                        color_attachments: &[Some(target(&a.avg[dst]))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(accum_pipeline);
                    pass.set_bind_group(0, &a.accum_bg[dst], &[]);
                    pass.draw(0..3, 0..1);
                }
            }
            let a = view.accum.as_mut().unwrap();
            a.count = n + 1;
            a.latest = dst;
            if let Some(c) = &self.accum_folds {
                c.store(a.count, std::sync::atomic::Ordering::Relaxed);
            }
        } else if let Some(sample) = &self.accum_external {
            // A sample from another device: upload its floats, write them into a `frame`-format
            // target through this device's own color write (see `AccumSample`), and fold that
            // exactly as a local sample is folded (the same pipeline and weight rule). Only into a
            // run already under way (sample 0 is always this device's), and only at its size.
            let fits = sample.rgba.len() == 4 * sample.width as usize * sample.height as usize;
            if let Some(a) =
                view.accum.as_mut().filter(|a| fits && a.count > 0 && a.size == [sample.width, sample.height])
            {
                if a.ext.is_none() {
                    let upload = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("fractadyne.accum_ext_upload"),
                        size: wgpu::Extent3d { width: a.size[0], height: a.size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    let uv = upload.create_view(&wgpu::TextureViewDescriptor::default());
                    let frame = make_target_texture(device, a.size, accum_format);
                    let write_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("fractadyne.accum_ext_write_bg"),
                        layout: present_bgl,
                        entries: &[wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&uv) }],
                    });
                    let bg = |prev: &wgpu::TextureView, label| {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some(label),
                            layout: accum_bgl,
                            entries: &[
                                wgpu::BindGroupEntry { binding: 0, resource: a.uniform.as_entire_binding() },
                                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&frame) },
                                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(prev) },
                            ],
                        })
                    };
                    let bgs = [bg(&a.avg[1], "fractadyne.accum_ext_bg0"), bg(&a.avg[0], "fractadyne.accum_ext_bg1")];
                    a.ext = Some(ExtSlot { upload, frame, write_bg, bg: bgs });
                }
                let ext = a.ext.as_ref().unwrap();
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &ext.upload,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&sample.rgba),
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(16 * sample.width), rows_per_image: None },
                    wgpu::Extent3d { width: sample.width, height: sample.height, depth_or_array_layers: 1 },
                );
                let (n, src) = (a.count, a.latest);
                let dst = 1 - src;
                queue.write_buffer(&a.uniform, 0, bytemuck::bytes_of(&AccumU { inv_weight: 1.0 / (n as f32 + 1.0), _pad: [0.0; 3] }));
                let target = |v| wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                };
                // The floats → the `frame`-format target: the present pipeline's blit, which is a
                // textureLoad and this device's color write, as `fs_color`'s output takes.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_ext_write"),
                        color_attachments: &[Some(target(&ext.frame))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(present_pipeline);
                    pass.set_bind_group(0, &ext.write_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fractadyne.accum_fold_ext"),
                        color_attachments: &[Some(target(&a.avg[dst]))],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(accum_pipeline);
                    pass.set_bind_group(0, &ext.bg[dst], &[]);
                    pass.draw(0..3, 0..1);
                }
                a.count = n + 1;
                a.latest = dst;
                if let Some(c) = &self.accum_folds {
                    c.store(a.count, std::sync::atomic::Ordering::Relaxed);
                }
            }
        } else if !self.accum_present {
            view.accum = None; // accumulation fully off → release the accumulator's textures
        }

        // ---- what shows around the hold snapshot while a settle grid's tiles land (see `Under`) ----
        let place = [cu.uv_offset[0], cu.uv_offset[1], cu.uv_scale * fit_w, cu.uv_scale];
        let panel = [0, 0, self.display_res[0] as i32, self.display_res[1] as i32];
        view.under = (gate
            && self.tile.is_some()
            && !reproject
            && self.uv_turn == [0.0, 0.0]
            && !view.content_foreign
            && view.content_stamp == Some(self.view_stamp)
            && held_rect(place, panel, panel) != [0, 0, self.display_res[0], self.display_res[1]])
            .then(|| {
                let live_ss = view.last_ss.max(1);
                let (offset, norm_lo, fade_offset, fade_lo) = self.count_map_words(view.last_count_base);
                let around = ColorUniforms {
                    ss: live_ss,
                    reproject: 0,
                    uv_offset: [0.0, 0.0],
                    uv_scale: 1.0,
                    out_res: std::array::from_fn(|i| (view.size[i] as f32 / live_ss as f32).max(1.0)),
                    display_w: self.display_res[0] as f32,
                    offset,
                    norm_lo,
                    fade_offset,
                    fade_lo,
                    count_base: view.last_count_base as f32,
                    ..cu
                };
                let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("fractadyne.under_uniform"),
                    size: std::mem::size_of::<ColorUniforms>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&around));
                Under { bg: make_color_bg(device, color_bgl, &uniform, &view.lut_buf, &view.tex_view, &view.aux_view), place }
            });

        // ---- the colored picture, kept (see `ViewResources::color_keep`) ----
        // The inputs as `paint` will color them: the hold snapshot's textures when it serves the
        // display (`serves_hold`, the choice `paint` makes), else the live ones.
        let packed = view.paint_px.load(std::sync::atomic::Ordering::Relaxed);
        let px = [(packed >> 32) as u32, packed as u32];
        let shown_bg = match &view.hold {
            Some(h) if serves_hold(self.display_hold, self.hold_verified, Some(h.stamp_ok)) => &h.bg,
            _ => &view.color_bg,
        };
        let sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            color_inputs_sig(&cu, self.lut.as_slice(), self.lut_smooth, &self.interior, view.writes, px).hash(&mut h);
            shown_bg.hash(&mut h);
            // The pipeline is the coloring hook's when there is one; its key says which hook, its
            // parameters are in `cu`, and it reads nothing else that moves (no time).
            color_pipeline.hash(&mut h);
            hook_key.hash(&mut h);
            h.finish()
        };
        // One frame unchanged arms it: a view that changes every frame (a move, palette cycling)
        // colors straight to the screen as it always did, and pays nothing extra.
        let steady = view.color_sig_last == Some(sig);
        view.color_sig_last = Some(sig);
        let accum_shown = self.accum_present && view.accum.is_some();
        view.keep_shown = false;
        if self.color_keep && steady && !accum_shown && view.under.is_none() && px[0] > 0 && px[1] > 0 {
            if view.color_keep.as_ref().is_none_or(|k| k.size != px) {
                let tv = make_target_texture(device, px, accum_format);
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("fractadyne.color_keep_bg"),
                    layout: present_bgl,
                    entries: &[wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&tv) }],
                });
                view.color_keep = Some(ColorKeep { view: tv, bg, size: px, sig: None });
            }
            let k = view.color_keep.as_mut().unwrap();
            if k.sig != Some(sig) {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fractadyne.color_keep"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &k.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(color_pipeline);
                pass.set_bind_group(0, shown_bg, &[]);
                pass.draw(0..3, 0..1);
                drop(pass);
                k.sig = Some(sig);
            }
            view.keep_shown = true;
        } else if !self.color_keep || view.color_keep.as_ref().is_some_and(|k| k.size != px) {
            // Off, or the panel changed size: the old picture is of no use.
            view.color_keep = None;
        }

        // The timer ring's states, for the app's live-render panel (two bits a slot).
        if let Some(o) = &self.timer_states_out {
            let packed = view.timing.iter().take(16).enumerate().fold(0u32, |acc, (k, t)| {
                let st = match t.state {
                    TimingState::Idle => 0,
                    TimingState::Recorded => 1,
                    TimingState::Mapping => 2,
                    TimingState::Ready => 3,
                };
                acc | (st << (2 * k))
            });
            o.store(packed, std::sync::atomic::Ordering::Relaxed);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(r) = resources.get::<Renderer>() {
            if let Some(view) = r.views.get(&self.view_id) {
                // The size this panel is drawn at: what the next frame's kept picture is made at.
                let vp = info.viewport_in_pixels();
                let px = [vp.width_px.max(0) as u32, vp.height_px.max(0) as u32];
                view.paint_px.store(((px[0] as u64) << 32) | px[1] as u64, std::sync::atomic::Ordering::Relaxed);
                // Progressive on-settle supersampling: present the running AVERAGE instead of a
                // single frame's color (see `MandelbrotParams::accum_present`). A plain blit of the
                // accumulator to the surface.
                if self.accum_present {
                    if let Some(a) = &view.accum {
                        render_pass.set_pipeline(&r.present_pipeline);
                        render_pass.set_bind_group(0, &a.present_bg[a.latest], &[]);
                        render_pass.draw(0..3, 0..1);
                        return;
                    }
                }
                // The kept picture (`ViewResources::color_keep`), when this frame's inputs are the
                // ones it was colored at and the panel is the size it was made at.
                if view.keep_shown {
                    if let Some(k) = view.color_keep.as_ref().filter(|k| k.size == px && k.sig.is_some()) {
                        render_pass.set_pipeline(&r.present_pipeline);
                        render_pass.set_bind_group(0, &k.bg, &[]);
                        render_pass.draw(0..3, 0..1);
                        return;
                    }
                }
                // Present-gate: while a composite builds invisibly in the live G-buffer, the
                // screen samples the HOLD snapshot instead (see `MandelbrotParams::display_hold`),
                // by the frame's own rule (`serves_hold`): a snapshot the app no longer verifies, or
                // of another view, is not shown, and the live texture is.
                let bg = match &view.hold {
                    Some(h) if serves_hold(self.display_hold, self.hold_verified, Some(h.stamp_ok)) => &h.bg,
                    _ => &view.color_bg,
                };
                render_pass.set_pipeline(r.color_pair_for(self.color_hook.as_ref().map(|h| h.key)).built(self.angle_lines()));
                // Around the snapshot, the texture its tiles land in (`Under`), and the snapshot over it
                // where it reaches. egui sets the scissor again for whatever it draws next.
                if let Some(u) = &view.under {
                    render_pass.set_bind_group(0, &u.bg, &[]);
                    render_pass.draw(0..3, 0..1);
                    let clip = info.clip_rect_in_pixels();
                    let [x, y, w, h] = held_rect(
                        u.place,
                        [vp.left_px, vp.top_px, vp.width_px, vp.height_px],
                        [clip.left_px, clip.top_px, clip.width_px, clip.height_px],
                    );
                    if w == 0 || h == 0 {
                        return;
                    }
                    render_pass.set_scissor_rect(x, y, w, h);
                }
                render_pass.set_bind_group(0, bg, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
    }
}
