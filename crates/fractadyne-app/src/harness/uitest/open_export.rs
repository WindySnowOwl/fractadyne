//! The `--uitest` screens of one family: the export, script, tour, zoom-video and render-farm windows (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_export(&mut self, _ctx: &egui::Context, s: Screen) {
        match s {
            Screen::Export | Screen::ExportJpg | Screen::ExportAvif | Screen::ExportGif => {
                self.export.open = true;
                self.export.format = match s {
                    Screen::ExportJpg => crate::ExportFormat::Jpeg,
                    Screen::ExportAvif => crate::ExportFormat::Avif,
                    Screen::ExportGif => crate::ExportFormat::Gif,
                    _ => crate::ExportFormat::Png,
                };
                // A two-card machine, so the walk photographs "Use all graphics cards".
                self.worker_cards = Some(vec![(1, self.gpu_name.clone()), (2, "AMD Radeon RX 6800 XT".into())]);
                self.worker_cards_rx = None;
            }
            Screen::ScriptExport => self.dialogs.script_export_open = true,
            // ⚠⚠Seeded: opening the flag alone photographed an EMPTY screen and passed — the
            // dialog read its tour from the player, and the walk plays none (found 2026-10-04).
            Screen::TourRender => self.uitest_seed_tour_render(),
            Screen::ZoomVideo => self.uitest_seed_zoom_video(),
            Screen::ZoomVideoRefused => self.uitest_seed_zoom_video_refused(),
            Screen::ZoomVideoAbout => self.uitest_seed_zoom_video_about(),
            Screen::ZoomVideoStats => self.uitest_seed_zoom_video_stats(),
            Screen::ZoomVideoPeriod => self.uitest_seed_zoom_video_period(),
            Screen::ZoomVideoAngle => self.uitest_seed_zoom_video_angle(),
            Screen::FarmClient => self.uitest_seed_farm_client(),
            Screen::FarmClientGpus => self.uitest_seed_farm_client_gpus(),
            Screen::FarmClientFind => self.uitest_seed_farm_client_find(),
            Screen::FarmController => self.uitest_seed_farm_controller(),
            Screen::FarmControllerZoom => self.uitest_seed_farm_controller_zoom(false),
            Screen::FarmControllerZoomAssembling => self.uitest_seed_farm_controller_zoom(true),
            _ => unreachable!("{s:?} is not one of the export screens"),
        }
    }
}
