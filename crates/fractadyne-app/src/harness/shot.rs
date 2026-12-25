//! `--shot` — regenerate the site/marketing screenshot from a saved location, unattended.
//!
//! The hero image on fractadyne.org is a picture of the INTERFACE, so it goes stale every time the
//! interface changes — and it did: the one published before 0.2.40 still showed a `beta.104` title
//! bar, the previous icon set and control labels sitting after their controls. A screenshot nobody
//! can regenerate cheaply is a screenshot that will be wrong.
//!
//! ```text
//! fractadyne --shot local/hero.fdn --out hero.png --size 1920x1200
//! ```
//!
//! Loads the location, turns on the things the shot is meant to show (dual view, minimap, control
//! panel), waits for the deep reference orbit to FINISH building rather than for a fixed time, then
//! captures the whole window and exits. The wait matters: the same gate `--uitest` uses, because a
//! timed wait screenshots a half-built preview on a slow machine and a correct frame on a fast one,
//! which is how you end up publishing a black rectangle.
//!
//! Capture is egui's `ViewportCommand::Screenshot` round-trip — the reply lands a frame later as
//! `Event::Screenshot`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Minimum quiet period on the reference-orbit length before a deep view counts as resolved.
const REF_QUIET: Duration = Duration::from_millis(900);
/// Floor on how long to let the picture settle, even when nothing is building. Also covers
/// the frame or two winit takes to apply the requested window size.
const MIN_SETTLE: Duration = Duration::from_millis(2_000);
/// How long a finished picture's colors may still move before the shot is taken all the same.
const COLORS_ARRIVE_MAX: Duration = Duration::from_secs(6);

pub(crate) struct Shot {
    pub(crate) location: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) size: (f32, f32),
    applied: bool,
    start: Instant,
    /// Hard cap: a wedged build must not hang an unattended run forever.
    deadline: Instant,
    ref_len_seen: u32,
    ref_changed_at: Instant,
    pending: bool,
    /// Since when everything but the colors was ready (`None` until then).
    colors_since: Option<Instant>,
    /// `--svg`: an L-system view's SVG drawing, written when the shot is taken.
    pub(crate) svg: Option<PathBuf>,
    /// `--image`: the view's image export (File ▸ Export image), written when the shot is taken.
    pub(crate) image: Option<PathBuf>,
    /// `--export-live`: the same export, but by the Export dialog's own route (`start_export_to`:
    /// the reference off-thread, the render on a worker) with the live view drawing meanwhile, as
    /// when someone presses Export; the shot waits for it and logs how long it took. `--image`
    /// renders synchronously and holds the live view still, so the two together tell what the live
    /// view costs an export.
    pub(crate) export_live: Option<PathBuf>,
    /// When the `--export-live` export was started (`None` before, and after it finished).
    live_t0: Option<Instant>,
    /// `--shot-then KEY=VALUE`: once the shot is written, set one coloring key of the view (as a
    /// `.fdn` line would), wait for the picture again by the same gate, and write a second shot
    /// beside the first (`<name>-then.png`). Whether a coloring change restarts the progressive
    /// average is visible only this way: the average runs under no other harness.
    pub(crate) then: Option<(String, String)>,
}

impl Shot {
    pub(crate) fn new(location: PathBuf, out: PathBuf, size: (f32, f32), budget_s: u64) -> Self {
        let now = Instant::now();
        Self {
            location,
            out,
            size,
            applied: false,
            start: now,
            deadline: now + Duration::from_secs(budget_s),
            ref_len_seen: 0,
            ref_changed_at: now,
            pending: false,
            colors_since: None,
            svg: None,
            image: None,
            export_live: None,
            live_t0: None,
            then: None,
        }
    }
}

/// `<dir>/<stem>-then.<ext>` for `--shot-then`'s second shot.
pub(crate) fn then_path(out: &std::path::Path) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "shot".into());
    let ext = out.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "png".into());
    out.with_file_name(format!("{stem}-then.{ext}"))
}

impl crate::FractadyneApp {
    /// One frame of the `--shot` state machine, driven from `update()`.
    pub(crate) fn shot_frame(&mut self, ctx: &egui::Context, gpu: &(eframe::wgpu::Device, eframe::wgpu::Queue)) {
        // Unattended: there is no user input to wake the loop. While an `--export-live` export runs
        // the app's own export poll paces it, as for someone waiting on the Export dialog.
        if self.harness.shot.as_ref().is_some_and(|s| s.live_t0.is_some()) {
            crate::request_export_poll(ctx);
        } else {
            ctx.request_repaint();
        }

        // ---- one-time setup -----------------------------------------------------------------
        if !self.harness.shot.as_ref().is_some_and(|s| s.applied) {
            let (loc, size) = {
                let s = self.harness.shot.as_ref().unwrap();
                (s.location.clone(), s.size)
            };
            let text = match std::fs::read_to_string(&loc) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("fractadyne: --shot: cannot read {}: {e}", loc.display());
                    crate::exit(2);
                }
            };
            // Same allow-listed, clamped loader the Open dialog uses — a location file is
            // untrusted input whether a person or a script hands it over.
            let load = self.load_view_metadata(&text);
            // `--mass` wins over the file's masses, or its having none.
            self.keep_cli_masses();
            if let Some(v) = load.newer {
                eprintln!(
                    "fractadyne: --shot: {} declares format_version {v}, newer than this \
                     build understands; unknown fields were ignored",
                    loc.display()
                );
            }
            // A clamped field means the picture is NOT the one the file describes, which
            // matters when the output is going to be published.
            if !load.clamped.is_empty() {
                eprintln!("fractadyne: --shot: clamped {}", load.clamped.join(", "));
            }
            // ⛔A view the loader could not apply is REFUSED, not captured. The problems were never
            // printed here, so a Life view whose fields did not load was shot as whatever was on
            // screen (the default Mandelbrot), exited 0, and passed its logcheck — a published
            // picture of the wrong thing that every check called fine. Missing keys stay allowed:
            // an L-system or Life view without a center is framed at home on purpose.
            if !load.problems.is_empty() {
                for p in &load.problems {
                    eprintln!("fractadyne: --shot: {}: {p}", loc.display());
                }
                eprintln!("fractadyne: --shot: the view did not load as written; not capturing it");
                crate::exit(2);
            }
            if !load.unknown.is_empty() {
                eprintln!("fractadyne: --shot: ignored unknown field(s): {}", load.unknown.join(", "));
            }
            // What the shot is supposed to show. Set explicitly rather than inherited from a
            // session, so the image does not depend on how the app was last left.
            self.dual = self.fractal.supports_julia();
            self.dialogs.minimap = true;
            self.dialogs.right_panel_open = true;
            self.fullscreen = false;
            self.anim.palette_anim = crate::PaletteAnim::Off; // a moving palette is not reproducible
            self.effects.light_anim = false;
            self.coloring.trap_phase_anim = false; // a clock, as the two above
            // `--size` is in PIXELS, which is what someone sizing an image means, but
            // `InnerSize` is in logical POINTS. On this 1.5x display a requested
            // 1920x1200 first came out as a 2880x1800 file — silently scaled, and the
            // sort of wrong that survives review because the picture looks right.
            let ppp = ctx.pixels_per_point().max(0.1);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                size.0 / ppp,
                size.1 / ppp,
            )));

            let now = Instant::now();
            let s = self.harness.shot.as_mut().unwrap();
            s.applied = true;
            s.start = now;
            s.ref_changed_at = now;
            return;
        }

        // ---- harvest a capture already in flight ---------------------------------------------
        if self.harness.shot.as_ref().is_some_and(|s| s.pending) {
            let image = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            let Some(image) = image else { return }; // reply lands next frame
            let (w, h) = (image.size[0] as u32, image.size[1] as u32);
            let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
            for px in &image.pixels {
                bytes.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
            }
            let out = self.harness.shot.as_ref().unwrap().out.clone();
            if let Some(dir) = out.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match fractadyne_export::write_png_rgba8(&out, w, h, &bytes, None) {
                Ok(()) => {
                    println!("--shot: wrote {} ({w}x{h})", out.display());
                    // `--shot-then`: one coloring change, then the same wait and a second shot.
                    if let Some((key, value)) = self.harness.shot.as_mut().and_then(|s| s.then.take()) {
                        let mut spec = self.coloring_spec();
                        let mut clamped = Vec::new();
                        match crate::coloring_fields::read_key(&mut spec, &key, &value, &mut clamped) {
                            Some(true) => {}
                            Some(false) => {
                                eprintln!("fractadyne: --shot-then: {key}={value}: the value does not read");
                                crate::exit(2);
                            }
                            None => {
                                eprintln!("fractadyne: --shot-then: {key} is not a coloring key of a view");
                                crate::exit(2);
                            }
                        }
                        self.apply_coloring_spec(&spec);
                        let msg = format!("then: set {key}={value}");
                        println!("--shot: {msg}");
                        crate::diag::log_line("harness", &msg);
                        let now = Instant::now();
                        let s = self.harness.shot.as_mut().unwrap();
                        s.out = then_path(&out);
                        s.pending = false;
                        s.start = now;
                        s.ref_changed_at = now;
                        s.svg = None;
                        s.image = None;
                        return;
                    }
                    crate::exit(0);
                }
                Err(e) => {
                    eprintln!("fractadyne: --shot: write {}: {e}", out.display());
                    crate::exit(2);
                }
            }
        }

        // ---- `--export-live`: wait for the background export, the live view drawing meanwhile ------
        if let Some(t0) = self.harness.shot.as_ref().and_then(|s| s.live_t0) {
            if self.export.task.is_some() || self.export.prep.is_some() {
                return;
            }
            let msg = format!(
                "export-live: finished in {:.1} s: {}",
                t0.elapsed().as_secs_f64(),
                self.export.status.clone().unwrap_or_default()
            );
            println!("--shot: {msg}");
            crate::diag::log_line("harness", &msg);
            let s = self.harness.shot.as_mut().unwrap();
            s.live_t0 = None;
            s.pending = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            return;
        }

        // ---- wait for the picture to be worth capturing ---------------------------------------
        let now = Instant::now();
        let orbit = self.perf.last_orbit_len;
        // What the picture still waits for, named so a shot taken at the deadline can say which
        // (2026-11-14: "work still in flight" alone took a trace to tell that supersampling had
        // stalled at sample 2).
        let mut waiting: Vec<String> = Vec::new();
        if self.recompute_rx[0].is_some() {
            waiting.push("a reference build".into());
        }
        if self.waiting_for_shaders(0) || (self.dual && self.waiting_for_shaders(1)) {
            waiting.push("its shaders".into());
        }
        if self.perf.tile_pending[0] {
            waiting.push("a settle grid".into());
        }
        if self.perf.chunk_pending[0] {
            waiting.push("a chunked walk".into());
        }
        // Progressive on-settle supersampling: wait for the running average to converge before
        // capturing, so the shot shows the de-speckled result, not the first (single) sample.
        if self.perf.accum_active[0] && self.perf.accum_count[0] < self.perf.accum_goal(0) {
            waiting.push(format!("supersampling at {} of {} samples", self.perf.accum_count[0], self.perf.accum_goal(0)));
        }
        // ...and for a due run to BEGIN. Between the settle and `accum: begin` nothing is in
        // flight and no run is active, and this gate once passed there: a shot at 9.3e78× was
        // written 80 ms after `begin`, one unaveraged sample (2026-10-07).
        if self.perf.accum_due[0] {
            waiting.push("supersampling to begin".into());
        }
        let building = !waiting.is_empty();
        // The colors fade to a finished picture's range over a second or two, and a view that is not
        // averaged is done before that: a shot at 1e4 was written half-way between two palettes
        // (2026-12-22).
        let colors_moving = self.palette_moving(0) || (self.dual && self.palette_moving(1));
        let s = self.harness.shot.as_mut().unwrap();
        if orbit != s.ref_len_seen {
            s.ref_len_seen = orbit;
            s.ref_changed_at = now;
        }
        let out_of_time = now >= s.deadline;
        let settled = now >= s.start + MIN_SETTLE
            && !building
            && now >= s.ref_changed_at + REF_QUIET;
        if !(settled || out_of_time) {
            s.colors_since = None;
            return;
        }
        if colors_moving && !out_of_time && now < *s.colors_since.get_or_insert(now) + COLORS_ARRIVE_MAX {
            return;
        }
        if out_of_time {
            // Say so rather than quietly publishing whatever was on screen.
            let what = if waiting.is_empty() {
                // Only the reference-quiet / minimum-settle clocks were left to run.
                "the view still settling".to_string()
            } else {
                waiting.join(", ")
            };
            eprintln!(
                "fractadyne: --shot: capturing after the {}s budget with work still in flight ({what}) — \
                 the image may be unresolved",
                s.deadline.saturating_duration_since(s.start).as_secs()
            );
        }
        if let Some(path) = s.export_live.take() {
            // Pressing Export: the dialog's route, left to run while the live view goes on drawing.
            // The shot is taken once it has finished (above).
            s.live_t0 = Some(now);
            let msg = format!("export-live: started → {}", path.display());
            println!("--shot: {msg}");
            crate::diag::log_line("harness", &msg);
            self.start_export_to(ctx, gpu.0.clone(), gpu.1.clone(), path);
            if self.export.task.is_none() && self.export.prep.is_none() {
                eprintln!(
                    "fractadyne: --shot: --export-live did not start: {}",
                    self.export.status.clone().unwrap_or_default()
                );
                crate::exit(2);
            }
            return;
        }
        s.pending = true;
        let (svg, image) = (s.svg.clone(), s.image.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        if let Some(path) = image {
            // The view's image export, at the Export dialog's settings (as File ▸ Export image).
            // Synchronous offscreen work, not a live dispatch: the frame tripwire must not read this
            // frame's interval as a GPU frame (`render::tripwire_dt`).
            let t0 = Instant::now();
            let result = self.render_to_file(ctx, &gpu.0, &gpu.1, &path);
            self.perf.offscreen_ms += t0.elapsed().as_secs_f64() * 1000.0;
            match result {
                Ok(m) => println!("--shot: {m}"),
                Err(e) => {
                    eprintln!("fractadyne: --shot: --image {}: {e}", path.display());
                    crate::exit(2);
                }
            }
        }
        if let Some(path) = svg {
            if self.fractal != crate::FractalKind::LSystem {
                eprintln!("fractadyne: --shot: --svg is for an L-system view; this is {}", self.fractal.name());
                crate::exit(2);
            }
            match std::fs::write(&path, self.lsystem_svg_of_view()) {
                Ok(()) => println!("--shot: wrote {}", path.display()),
                Err(e) => {
                    eprintln!("fractadyne: --shot: write {}: {e}", path.display());
                    crate::exit(2);
                }
            }
        }
    }
}
