//! `--uitest`'s look at what a thumbnail shows while the view under it refines, in the palette
//! browser (`palette-browser-refining`) and in the method sheet (`method-sheet-refining`): every
//! picture the one in use goes through.
//!
//! The thumbnails are drawn from the view's iteration texture, which every supersampling sample
//! calculates again from the start. Drawn part-way through a sample, a thumbnail shows only what has
//! escaped so far on the background, so it flashed at each one (user, 2026-12-25). The view shows
//! the running average meanwhile, so nothing but the thumbnails can tell.

use super::*;

/// The supersampling samples the step waits for: each is a chance to catch a half-drawn one.
const SAMPLES: u32 = 12;
/// The browser is opened once the view's average holds this many, part-way through the next.
const OPEN_AT: u32 = 3;
/// A pixel with no channel above this shows the inside's color (near black here, and no color of
/// the palette is as dark): what is not drawn yet, in a view with nothing of the inside in it.
const DARK: u8 = 16;
/// The largest share of such pixels a whole picture may have. Its own is 0.
const MOST_DARK: f64 = 0.01;

/// One picture the thumbnail showed.
struct Seen {
    px: Vec<u8>,
    /// The samples the view's average held when it was read, and whether supersampling had begun.
    samples: u32,
    sampling: bool,
}

/// What the step has seen.
#[derive(Default)]
pub(super) struct SheetWatch {
    /// This step's supersampling has begun: a run of the step before can still stand when it opens.
    began: bool,
    round: u32,
    size: [u32; 2],
    seen: Vec<Seen>,
    /// Frames in which a sample was part-way through its walk: with none, nothing could flash.
    walking: u32,
}

/// The share of `px`'s pixels (RGBA8) that are not drawn yet ([`DARK`]).
pub(super) fn dark_share(px: &[u8]) -> f64 {
    let dark = px.chunks_exact(4).filter(|p| p.iter().take(3).all(|c| *c <= DARK)).count();
    dark as f64 / (px.len() / 4).max(1) as f64
}

impl crate::FractadyneApp {
    /// The view under the window: deep enough to be supersampled at rest, and with an iteration
    /// limit (`max_iter`) that takes each sample several passes.
    pub(super) fn uitest_refining_view(&mut self, ctx: &egui::Context, max_iter: u32) {
        self.set_show_mode(crate::ShowMode::Set);
        self.set_fractal(crate::FractalKind::Mandelbrot);
        self.uitest_set_live(ctx, 12.0);
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = max_iter;
        self.render_cfg.aa = 2;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        self.coloring.use_custom_palette = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("diwali").unwrap_or(0);
    }

    /// Whether the step still waits for samples.
    pub(super) fn uitest_refining(&self, w: &SheetWatch) -> bool {
        !w.began || self.perf.accum_count[0] < SAMPLES
    }

    /// Once a frame: the thumbnail of the palette or method in use, if it has been drawn again. And
    /// opens the browser when it is time.
    pub(super) fn uitest_watch_sheet(&mut self, w: &mut SheetWatch) {
        let sampling = self.perf.accum_active[0];
        w.began |= sampling && self.perf.accum_count[0] == 0;
        let part_way = sampling && self.perf.chunk_pending[0];
        let methods = self.method_sheet.open;
        if !methods && !self.palette_browser.open {
            if w.began && part_way && self.perf.accum_count[0] >= OPEN_AT {
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside);
            }
            return;
        }
        w.walking += u32::from(part_way);
        let k = if methods { self.method_cell_in_use() } else { Some(self.coloring.palette_idx) };
        let Some(k) = k else { return };
        let round = if methods { self.method_sheet.fill.drawn_in(k) } else { self.palette_browser.fill[0].drawn_in(k) };
        if round == 0 || round == w.round {
            return;
        }
        let cell = if methods { self.method_cell(k) } else { self.browser_cell(0, k) };
        let Some((size, px)) = cell else { return };
        w.round = round;
        w.size = size;
        w.seen.push(Seen { px, samples: self.perf.accum_count[0], sampling });
    }

    /// The step's check: no picture the thumbnail showed is a half-drawn one, and once the colors had
    /// settled and it was up to date, no sample drew it again.
    pub(super) fn uitest_sheet_watch_check(&self, w: &SheetWatch, dir: &std::path::Path) -> Check {
        let (name, pics) = if self.method_sheet.open { ("sheet-refining", "refining-method") } else { ("browser-refining", "refining-palette") };
        let name = name.to_string();
        let Some(last) = w.seen.last() else {
            return Check { name, verdict: Verdict::Fail, detail: "no thumbnail was drawn".into() };
        };
        let shares: Vec<f64> = w.seen.iter().map(|s| dark_share(&s.px)).collect();
        let (at, worst) = shares.iter().copied().enumerate().fold((0, 0.0), |m, (i, s)| if s > m.1 { (i, s) } else { m });
        uitest_save_rgba(dir, &format!("{pics}-worst.png"), w.size, &w.seen[at].px);
        uitest_save_rgba(dir, &format!("{pics}-last.png"), w.size, &last.px);
        let repeats = w.seen.iter().filter(|s| s.sampling && s.samples >= 3).count();
        let list: Vec<String> = w
            .seen
            .iter()
            .zip(&shares)
            .map(|(s, x)| format!("{}{}:{:.1}%", if s.sampling { "s" } else { "-" }, s.samples, 100.0 * x))
            .collect();
        let detail = format!(
            "the thumbnail showed {} pictures over {} samples, {repeats} of them after the third sample (at most 1); the least drawn has \
             {:.1}% of its pixels in the inside's color (at most {:.0}%); {} frames part-way through a sample; each (s: while \
             sampling, samples held): {}",
            w.seen.len(),
            self.perf.accum_count[0],
            100.0 * worst,
            100.0 * MOST_DARK,
            w.walking,
            list.join(" ")
        );
        let exercised = w.walking > 0 && self.perf.accum_count[0] >= SAMPLES;
        let verdict = match (exercised, worst <= MOST_DARK && repeats <= 1) {
            (_, false) => Verdict::Fail,
            (true, true) => Verdict::Pass,
            // Every sample was one pass, or too few were taken: nothing was put to the test.
            (false, true) => Verdict::Warn,
        };
        Check { name, verdict, detail }
    }
}
