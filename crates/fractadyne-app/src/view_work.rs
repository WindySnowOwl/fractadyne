//! What a view is working on, in words: the status bar's item, there while the spinner in the view's
//! corner turns, and the performance panel's FPS row.

use super::*;
use crate::i18n::{id, Arg, Catalog};

/// What a view's picture is waiting for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Work {
    /// The graphics driver builds the shaders it needs, for this many seconds so far.
    Shaders { seconds: u64 },
    /// A tile grid is due and has not sent its first tile.
    Arming,
    /// The grid's tiles drawn, and about how many seconds the rest takes.
    Tiles { done: u32, total: u32, left: u64 },
    /// A picture iterated a part at a time: the percent done.
    Walk { percent: f64 },
    /// Its reference orbit is being computed.
    Reference,
}

impl Work {
    /// The longest text of each kind: what the status bar's slot is as wide as. (A grid has at most
    /// 4,096 tiles, `render::tile_limit`.)
    pub(crate) const WIDEST: [Work; 5] = [
        Work::Shaders { seconds: MOST_SECONDS },
        Work::Arming,
        Work::Tiles { done: 9_999, total: 9_999, left: MOST_LEFT },
        Work::Walk { percent: 100.0 },
        Work::Reference,
    ];

    /// In the language in use.
    pub(crate) fn text(self) -> String {
        self.text_in(&crate::i18n::active())
    }

    pub(crate) fn text_in(self, c: &Catalog) -> String {
        match self {
            Work::Shaders { seconds } => {
                c.format(id::status_work_shaders, &[("seconds", Arg::from(seconds.min(MOST_SECONDS)))])
            }
            Work::Arming => c.text(id::app_perf_refining_arming),
            Work::Tiles { done, total, left } => {
                let left = left.min(MOST_LEFT);
                let eta = format!("{}:{:02}", left / 60, left % 60);
                c.format(
                    id::app_perf_refining_tiles,
                    &[("done", Arg::from(done)), ("total", Arg::from(total)), ("eta", Arg::from(eta))],
                )
            }
            Work::Walk { percent } => {
                c.format(id::app_perf_refining_percent, &[("percent", Arg::from(crate::i18n::decimal(percent, 1)))])
            }
            Work::Reference => c.text(id::app_perf_building_reference),
        }
    }
}

/// The most seconds of waiting, and of work left (99:59), the texts show.
const MOST_SECONDS: u64 = 999;
const MOST_LEFT: u64 = 99 * 60 + 59;

impl FractadyneApp {
    /// What view `v` is working on: `Some` whenever [`Self::view_working`] is true.
    pub(crate) fn view_work(&self, v: usize) -> Option<Work> {
        let p = &self.perf;
        if let Some(seconds) = self.shader_wait_seconds(v) {
            Some(Work::Shaders { seconds })
        } else if p.tile_pending[v] {
            Some(match p.tile_state[v].as_ref().and_then(|g| Some((g.next, g.geo?))) {
                Some((next, (res, _, side))) => {
                    let total = res[0].div_ceil(side).max(1) * res[1].div_ceil(side).max(1);
                    let done = next.min(total);
                    // A tile a frame, at the pace frames come: `frame_ms` leaves out the frame cap's
                    // sleep, and with it 736 tiles of 13 s read as one second (2026-12-25).
                    let left = f64::from(total - done) * p.frame_period_ms.max(p.frame_ms) / 1000.0;
                    Work::Tiles { done, total, left: left.max(0.0).ceil() as u64 }
                }
                None => Work::Arming,
            })
        } else if p.chunk_pending[v] {
            let ask = p.chunk_sig[v].ask().max(1);
            Some(Work::Walk { percent: 100.0 * f64::from(p.chunk_cursor[v].min(ask)) / f64::from(ask) })
        } else if self.recompute_rx[v].is_some() {
            Some(Work::Reference)
        } else {
            None
        }
    }

    /// The status bar's words for the spinner: what the view it turns in is working on (the first
    /// one's, where both panes of a dual view are). In a slot of one width whether it shows or not:
    /// ⚠the bar's layout must not change with it (see the limit slot in `draw_status_bar`).
    /// Returns the text drawn, for the bar's record.
    pub(crate) fn work_item(&mut self, ui: &mut egui::Ui) -> String {
        let now = ui.input(|i| i.time);
        let panes = if self.dual { 2 } else { 1 };
        let work = (0..panes).filter(|&v| self.spinner_up(v, now)).find_map(|v| Some((v, self.view_work(v)?)));
        self.perf.bar_work = work.map(|(v, _)| v);
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let mut slot = egui::Vec2::ZERO;
        let mut widest = String::new();
        for w in Work::WIDEST {
            let text = w.text();
            let size = ui.fonts(|f| f.layout_no_wrap(text.clone(), font.clone(), egui::Color32::WHITE).size());
            if size.x > slot.x {
                widest = text;
            }
            slot = slot.max(size);
        }
        // Its separator from the readouts before it, the same width either way, unseen with it: drawn
        // in the bar itself, so it wraps as every separator there does (`animating_item`).
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke.color;
        if work.is_none() {
            ui.visuals_mut().widgets.noninteractive.bg_stroke.color = egui::Color32::TRANSPARENT;
        }
        ui.separator();
        ui.visuals_mut().widgets.noninteractive.bg_stroke.color = stroke;
        let (text, color) = match work {
            Some((_, w)) => (w.text(), ui.visuals().text_color()),
            None => (widest, egui::Color32::TRANSPARENT),
        };
        let r = ui
            .allocate_ui_with_layout(slot, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                // The slot keeps its width under a shorter text too.
                ui.set_min_size(slot);
                ui.add(
                    egui::Label::new(egui::RichText::new(&text).monospace().color(color))
                        .wrap_mode(egui::TextWrapMode::Extend),
                )
            })
            .inner;
        if work.is_some() {
            r.on_hover_text(tr!(status_work_hover));
        }
        text
    }
}

#[cfg(test)]
#[path = "../tests/unit/view_work/tests.rs"]
mod tests;
