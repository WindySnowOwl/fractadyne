//! The frame's budget and presentation: `bp_frame_budget`, `bp_present_gate`, the held picture's transform and placement, and the live-no notes.

use super::*;

impl FractadyneApp {
    /// The held frame's display transform on view `v` (`frame_plan::hold_transform`):
    /// `[uv_off.x, uv_off.y, uv_scale]` for `gap_oct` octaves of zoom since it was rendered
    /// (`frozen − now`) and the view's center `off` from the held frame's, in spans of the view now
    /// along the plane's axes (turned here into the held frame's screen axes), the held frame
    /// rendered at `held_rot`; with the turn between the two (`[0, 0]`: none).
    /// ⭐The ONE site the hold transforms (the freeze, a worker frame, the two snapshots, a direct
    /// view's) take it from, so the bound they apply cannot differ — and the bound that applied goes
    /// into the frame record (`hold_floor`, U39: whether a jump clamp put the held frame on screen at
    /// a smaller magnification than the view's). `full`: at full size at most, and centered, as
    /// during a stepped Home.
    pub(crate) fn hold_transform_for(
        &mut self,
        v: usize,
        gap_oct: f64,
        off: (f64, f64),
        held_rot: f64,
        full: bool,
    ) -> ([f32; 3], [f32; 2]) {
        // `off` is along the plane's axes: the held frame's screen axes are turned by its own angle,
        // and the view's against them by the difference (`frame_plan::hold_turn`, the color pass's
        // `uv_turn`).
        let vp = if v == 1 { &self.julia_viewport } else { &self.viewport };
        let off = crate::render::frame_plan::plane_spans_on_screen(off, held_rot, vp.height_px / vp.width_px);
        let turn = crate::render::frame_plan::hold_turn(held_rot, vp.rotation);
        // U39: the jump floor only where a jump stands between the held frame and the view
        // (`frame_plan::hold_jump_next`), never inferred from a zoom velocity only Space writes.
        let jumped = self.perf.hold_jump[v.min(1)];
        let stepping = self.perf.hold_home_step[v.min(1)] || full;
        let (t, code) = crate::render::frame_plan::hold_transform(gap_oct, jumped, stepping, off);
        // The held picture keeps the colors it had when the jump came (`Perf::jump_win`), taken on
        // the jump's first held frame — before anything at the new view could feed the window — and
        // kept through a second click or a snap until the new picture replaces it.
        if jumped && self.perf.jump_win[v.min(1)].is_none() {
            let win = self.live_norm_window(v.min(1));
            self.perf.jump_win[v.min(1)] = Some((win, self.norm_user_sig()));
        }
        let p = &mut self.perf.hold_floor_pending[v.min(1)];
        *p = (*p).max(code);
        (t, turn)
    }

    /// View `v`'s picture drawn at `held` (`RefCache::drawn_view`), placed for the view at `center`
    /// and `2^l2` (its span as a mantissa over `2^delta_exp`): [`Self::hold_transform_for`].
    /// Unmoved when nothing has been drawn: the first picture is this view's. `direct`: the view
    /// now is (`frame_plan::direct_hold_full_size`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_held(
        &mut self,
        v: usize,
        held: Option<&crate::DrawnView>,
        center: &[fractadyne_core::BigFloat; 2],
        l2: f64,
        delta_exp: i32,
        span: (f64, f64),
        precision: usize,
        direct: bool,
    ) -> ([f32; 3], [f32; 2]) {
        let Some(held) = held else { return ([0.0, 0.0, 1.0], [0.0, 0.0]) };
        let gap = held.l2 - l2;
        let (octaves, part) = crate::render::frame_plan::offset_octaves_past_floor(gap);
        let off = |i: usize, span: f64| {
            let d = fractadyne_core::ref_offset_mantissa(&center[i], &held.center[i], delta_exp + octaves, precision);
            d / span * (-part).exp2()
        };
        let off = (off(0, span.0), off(1, span.1));
        let full = direct && crate::render::frame_plan::direct_hold_full_size(gap);
        self.hold_transform_for(v, gap, off, held.rot, full)
    }

    /// A moving df32 frame of view `lr` did not render live, for `why`: remember it, and under
    /// `FRACTADYNE_TRACE=live` say so once when that reason starts to apply (`detail` is built only
    /// then).
    pub(crate) fn note_live_no(&mut self, lr: usize, why: LiveNo, detail: impl FnOnce() -> String) {
        if self.perf.live_no[lr] == why as u8 {
            return;
        }
        self.perf.live_no[lr] = why as u8;
        if crate::diag::trace_on("live") {
            crate::diag::trace(
                "live",
                format!("live-refresh v={lr} f={} No: {why:?} {}", self.perf.frame_idx, detail()),
            );
        }
    }
}
