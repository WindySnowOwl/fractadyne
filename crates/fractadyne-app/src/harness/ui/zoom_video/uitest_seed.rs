//! `--uitest`'s seed for the Render zoom video dialog: a deep view, normalized, with strips kept,
//! as if a render were part way through — so the walk photographs the summary, the memory and disk
//! lines and the progress bar. It starts no render.
//! Attached to `ui::zoom_video` (`#[path]`): it fills the window's fields.

use super::*;

impl FractadyneApp {
    /// The UI walk's view of this dialog: the e98 star dive at 1080p60, a third of the way through.
    pub(crate) fn uitest_seed_zoom_video(&mut self) {
        let z = &mut self.zoom_video;
        z.centre = ("-5.622026215230372127449695962629619e-1".into(), "6.428171490727752488996246566278309e-1".into());
        z.end_log2 = 331.1;
        z.fractal = "Mandelbrot".into();
        z.unsupported = None;
        // An absolute sample path: a default would show this machine's own folders.
        z.out = "C:/Users/robin/Videos/star-e98-dive.mp4".into();
        (z.width, z.height, z.custom_size, z.fps, z.speed, z.start_log2, z.rotate, z.ss) = (1920, 1080, false, 60.0, 1.0, 0.0, 0.0, 1);
        z.normalize = true;
        // A two-card machine, so the walk photographs "Use all graphics cards".
        (z.cards, z.cards_rx, z.all_gpus) = (Some(2), None, false);
        z.keep = true;
        z.keep_dir = "C:/Users/robin/Videos/star-e98-strips".into();
        z.progress = "frame 6624/19867  (11m02s elapsed, 22m04s left, 10.0 fps)".into();
        z.progress_frames = Some((6624, 19867));
        z.status = None;
        z.error = None;
        z.about_open = Some(false);
        z.open = true;
    }

    /// A video no card holds: 8K at 3x, ~50 GB even for smooth coloring — the dialog must say so
    /// and disable Render. (The user's first try, 5K at 2x, was refused for its strip's width until
    /// the window held strips in pieces; it now needs ~10 GB, so whether it is refused depends on the
    /// card the walk runs on.) No render, no progress.
    pub(crate) fn uitest_seed_zoom_video_refused(&mut self) {
        self.uitest_seed_zoom_video();
        let z = &mut self.zoom_video;
        (z.width, z.height, z.custom_size, z.ss) = (7680, 4320, false, 3);
        z.keep = false;
        z.progress.clear();
        z.progress_frames = None;
    }

    /// The dialog's refusal of a coloring the strips cannot give: the dialog opened over the view
    /// with the Smooth method's band texture on and the inside colored by the orbit trap, each read
    /// from a statistic a strip does not keep. Asked of the dialog's own rule
    /// (`zoom_video_refusal`), and the coloring is put back at once, so no later step draws with
    /// them. No render.
    pub(crate) fn uitest_seed_zoom_video_stats(&mut self) {
        self.uitest_seed_zoom_video();
        let c = &mut self.coloring;
        let was = (c.color_method, c.band_texture, c.interior);
        c.color_method = crate::ColorMethod::Smooth;
        c.band_texture = fractadyne_core::coloring::BandTexture::Stripe;
        c.interior = Some(crate::InteriorMode::Trap);
        let why = self.zoom_video_refusal(self.zoom_video.end_log2);
        let c = &mut self.coloring;
        (c.color_method, c.band_texture, c.interior) = was;
        let z = &mut self.zoom_video;
        z.unsupported = why;
        z.keep = false;
        z.progress.clear();
        z.progress_frames = None;
    }

    /// The dialog's refusal of the inside colored by the period (coloring plan D3), shaded by the
    /// trap so that it reads a statistic too: asked of the dialog's own rule, the coloring put back
    /// at once, as the step before. No render.
    pub(crate) fn uitest_seed_zoom_video_period(&mut self) {
        self.uitest_seed_zoom_video();
        let c = &mut self.coloring;
        let was = (c.color_method, c.interior, c.period_shade);
        c.color_method = crate::ColorMethod::Smooth;
        c.interior = Some(crate::InteriorMode::Period);
        c.period_shade = fractadyne_core::coloring::PeriodShade::Trap;
        let why = self.zoom_video_refusal(self.zoom_video.end_log2);
        let c = &mut self.coloring;
        (c.color_method, c.interior, c.period_shade) = was;
        let z = &mut self.zoom_video;
        z.unsupported = why;
        z.keep = false;
        z.progress.clear();
        z.progress_frames = None;
    }

    /// `f` asked with the colorings by the final angle on (`on`: Decomposition, with Angle phase,
    /// Binary decomposition and the rays) or with none of them (Smooth), then the coloring put back.
    pub(crate) fn uitest_with_angle_colorings<T>(
        &mut self,
        on: bool,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let c = &mut self.coloring;
        let was = (
            c.color_method,
            c.angle_phase,
            c.binary_decomposition,
            c.binary_strength,
            c.rays,
        );
        c.color_method = if on {
            crate::ColorMethod::Decomposition
        } else {
            crate::ColorMethod::Smooth
        };
        (
            c.angle_phase,
            c.binary_decomposition,
            c.binary_strength,
            c.rays,
        ) = if on {
            (0.8, true, 0.6, true)
        } else {
            (0.0, false, 0.5, false)
        };
        let out = f(self);
        let c = &mut self.coloring;
        (
            c.color_method,
            c.angle_phase,
            c.binary_decomposition,
            c.binary_strength,
            c.rays,
        ) = was;
        out
    }

    /// The dialog over a view colored by the final angle (coloring plan §11, item 4b): no refusal,
    /// asked of the dialog's own rule with those colorings on, then put back, as the steps before;
    /// and whether the window it prices holds the angle with them and without (for the step's check).
    /// No render.
    pub(crate) fn uitest_seed_zoom_video_angle(&mut self) {
        self.uitest_seed_zoom_video();
        let why = self.uitest_with_angle_colorings(true, |app| {
            app.zoom_video_refusal(app.zoom_video.end_log2)
        });
        let with = self.uitest_with_angle_colorings(true, |app| app.zoom_video_holds_angle());
        let without = self.uitest_with_angle_colorings(false, |app| app.zoom_video_holds_angle());
        self.harness.uitest_zoom_angle = Some((with, without));
        let z = &mut self.zoom_video;
        z.unsupported = why;
        z.keep = false;
        z.progress.clear();
        z.progress_frames = None;
    }

    /// The dialog with its "How it works, and when to use Render tour instead" section open, before
    /// any render: the walk checks the section's paragraphs fit the window. The section is closed
    /// again by the next seed (`about_open`), so later steps photograph the dialog as it opens.
    pub(crate) fn uitest_seed_zoom_video_about(&mut self) {
        self.uitest_seed_zoom_video();
        let z = &mut self.zoom_video;
        z.keep = false;
        z.progress.clear();
        z.progress_frames = None;
        z.about_open = Some(true);
    }
}
