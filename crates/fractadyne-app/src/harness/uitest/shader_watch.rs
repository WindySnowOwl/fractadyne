//! `--uitest`'s look at a view whose shaders are still being built (`render::shader_wait`): the window
//! goes on, the last picture stays up where the view now is, and the new one follows.
//!
//! The builds are slowed (`fractadyne_gpu::slow_shader_builds`): the driver's cache answers the walk's
//! in milliseconds, where a user's first take up to a minute (one froze the window for 56 s,
//! 2026-12-25).

use super::*;

/// How much longer each build takes while `shader-wait` looks at the wait, ms.
const SLOW_MS: u64 = 4_000;
/// `shader-wait` is captured once the wait has lasted this long.
const LOOK_AT: std::time::Duration = std::time::Duration::from_millis(1_200);
/// The longest frame of the wait: its first waits up to 150 ms for the driver's cache.
const MOST_GAP_MS: f64 = 400.0;
/// The view is zoomed by this in the frame that needs the new shaders, so a held picture that did not
/// follow it shows.
const ZOOM: f64 = 1.5;
/// The most the held picture may differ from an export of what it shows, and the finished one from its
/// own (`uitest_canvas_diff`, levels). ⚠The held one is the smaller view's pixels, magnified.
const MOST_DIFF: f64 = 6.0;
/// The least two different pictures differ: the held picture and the one it waits for.
const LEAST_CHANGE: f64 = 12.0;

/// What the two steps have seen.
#[derive(Default)]
pub(super) struct ShaderWatch {
    /// The change was made: when, and an export of the picture on screen then, at the view it moved to.
    changed: Option<(Instant, Option<Vec<u8>>)>,
    last: Option<Instant>,
    /// The longest gap between two frames since.
    gap_ms: f64,
    /// Frames in which the view waited for its shaders.
    waited: u32,
}

impl ShaderWatch {
    /// Whether `shader-wait` may be captured.
    pub(super) fn look(&self) -> bool {
        self.changed.as_ref().is_some_and(|(at, _)| at.elapsed() >= LOOK_AT)
    }
}

impl crate::FractadyneApp {
    /// `shader-wait`: a lens on the home view, colored smoothly.
    pub(super) fn uitest_shader_wait_view(&mut self) {
        self.uitest_plain_home();
        self.uitest_shader_wait_zoom(1.0);
        self.viewport.rotation = 0.0;
        self.uitest_shader_wait_lens();
        self.invalidate_refs();
        self.pointer.settle_t = [-1.0e9, -1.0e9];
    }

    /// The lens. `shader-wait-done` puts it back: every step begins without masses and elements.
    pub(super) fn uitest_shader_wait_lens(&mut self) {
        use fractadyne_core::optics::{Kind, Optics};
        let lens = crate::ui::optics_panel::new_element(Kind::Lens, &[]);
        self.masses = Some(fractadyne_core::masses::Masses::default().with_optics(Optics::new(vec![lens], 0.25)));
    }

    fn uitest_shader_wait_zoom(&mut self, mag: f64) {
        let bf = |v| fractadyne_core::BigFloat::from_f64(v, 64);
        self.viewport.set_center_mag(bf(-0.5), bf(0.0), mag);
    }

    /// Once a frame of `shader-wait`: the change, once the first picture is up, and then what the
    /// frames of the wait are like.
    pub(super) fn uitest_watch_shaders(&mut self, w: &mut ShaderWatch, since_start: std::time::Duration) {
        if w.changed.is_none() {
            let p = &self.perf;
            if since_start.as_millis() < 700 || self.view_building(0) || p.tile_pending[0] || p.chunk_pending[0] {
                return;
            }
            self.uitest_shader_wait_zoom(ZOOM);
            let shown = self.uitest_export_view(self.uitest_canvas_size());
            fractadyne_gpu::slow_shader_builds(SLOW_MS);
            // The orbit's shape has pipelines of its own, and no step before this one draws it with a
            // lens.
            self.coloring.color_method = crate::ColorMethod::OrbitShape;
            w.changed = Some((Instant::now(), shown));
            w.last = Some(Instant::now());
            return;
        }
        let now = Instant::now();
        if let Some(last) = w.last.replace(now) {
            w.gap_ms = w.gap_ms.max(now.duration_since(last).as_secs_f64() * 1000.0);
        }
        w.waited += u32::from(self.waiting_for_shaders(0));
    }

    /// `shader-wait`'s check: the window went on, and shows the last picture where the view now is.
    pub(super) fn uitest_shader_wait_check(&self, w: &ShaderWatch, image: &egui::ColorImage) -> Check {
        let held = self.waiting_for_shaders(0);
        let from_last = w.changed.as_ref().and_then(|(_, e)| self.uitest_canvas_diff(image, e.as_ref()?));
        // The status bar says what the view waits for, as it was drawn.
        let words = self.shader_wait_seconds(0).map(|seconds| crate::view_work::Work::Shaders { seconds }.text());
        let said = self.perf.bar_work == Some(0) && words.as_ref().is_some_and(|w| self.perf.status_bar_texts.contains(w));
        let ok = held && said && w.waited > 1 && w.gap_ms <= MOST_GAP_MS && from_last.is_some_and(|d| d <= MOST_DIFF);
        Check {
            name: "a view keeps its picture, and the window goes on, while its shaders are built".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "waiting when captured: {held}, for {} frames; longest frame {:.0} ms (at most {MOST_GAP_MS}); the picture is {} levels \
                 from the last one at this view (at most {MOST_DIFF}); the status bar says {words:?}: {said}",
                w.waited,
                w.gap_ms,
                from_last.map_or("?".into(), |d| format!("{d:.2}")),
            ),
        }
    }

    /// `shader-wait-done`'s: once they are built the new picture is up.
    pub(super) fn uitest_shader_wait_done_check(&self, w: &ShaderWatch, image: &egui::ColorImage) -> Check {
        let from_new = self.uitest_export_view(self.uitest_canvas_size()).and_then(|e| self.uitest_canvas_diff(image, &e));
        let from_last = w.changed.as_ref().and_then(|(_, e)| self.uitest_canvas_diff(image, e.as_ref()?));
        let lens = self.masses_now().is_some_and(|m| m.optics().active());
        let ok = lens
            && !self.view_building(0)
            && self.perf.bar_work.is_none()
            && from_new.is_some_and(|d| d <= MOST_DIFF)
            && from_last.is_some_and(|d| d >= LEAST_CHANGE);
        let n = |d: Option<f64>| d.map_or("?".into(), |d| format!("{d:.2}"));
        Check {
            name: "the new picture is drawn once its shaders are built".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "a lens in it: {lens}; {} levels from an export of the new coloring (at most {MOST_DIFF}), {} from the picture before (at least {LEAST_CHANGE}); \
                 the status bar names work in view {:?}",
                n(from_new),
                n(from_last),
                self.perf.bar_work,
            ),
        }
    }
}
