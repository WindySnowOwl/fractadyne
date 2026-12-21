//! The self-test group `palette-fade` (`--selftest-filter palette-fade`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐THE PALETTE DISSOLVE BLENDS TWO MAPS OF ONE PICTURE (2026-10-21). When the palette map
    // changes kind mid-zoom ("Normalize deep colors" switching on or off, linear to log), the
    // color pass draws the frame under its own map and under the one it replaces, and mixes
    // them by `palette_fade.weight`. One iteration buffer colored three ways — map A, map B, and
    // A fading from B at a quarter — must give exactly 3/4 A + 1/4 B.
    pub(super) fn group_palette_fade(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let render = |req: &fractadyne_gpu::ExportRequest| st_render_iter(device, queue, req);
        let mut base = make(self, SX, SY, 1.0e2);
        base.aa_filter = 1;
        base.aa_palette = fractadyne_gpu::PaletteAa::Off;
        base.light = 0;
        base.de_on = 0;
        base.vignette.on = 0;
        let coloured = |req: &fractadyne_gpu::ExportRequest, iter: &[f32]| -> Option<Vec<f32>> {
            match fractadyne_gpu::color_iter_buffer(device, queue, req, iter) {
                Ok(r) => Some(r.pixels),
                Err(e) => {
                    crate::harness::selftest::gpu_error(&e, "color_iter_buffer");
                    None
                }
            }
        };
        let (a_req, mut b_req) = (base.clone(), base.clone());
        b_req.norm_mode = 1;
        b_req.norm_lo = 2.0;
        b_req.cycle = 0.41;
        b_req.offset = 0.27;
        let mut c_req = base.clone();
        c_req.palette_fade = fractadyne_gpu::PaletteFade { equalize: None, weight: 0.25, cycle: b_req.cycle, offset: b_req.offset, mode: 1, lo: b_req.norm_lo };
        let (err, apart) = match render(&base) {
            Some(iter) => match (coloured(&a_req, &iter), coloured(&b_req, &iter), coloured(&c_req, &iter)) {
                (Some(a), Some(b), Some(c)) => {
                    let mut err = 0.0f64;
                    let mut apart = 0.0f64;
                    for i in (0..a.len()).filter(|i| i % 4 != 3) {
                        let want = 0.75 * a[i] + 0.25 * b[i];
                        err = err.max((c[i] - want).abs() as f64);
                        apart = apart.max((a[i] - b[i]).abs() as f64);
                    }
                    (err, apart)
                }
                _ => (f64::INFINITY, 0.0),
            },
            None => (f64::INFINITY, 0.0),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "appearance",
            name: "a palette dissolve blends the two maps by its weight".to_string(),
            params: format!("seahorse 1e2x, {N}px, linear map fading from a log map at 0.25"),
            result: format!("max |color - (3/4 A + 1/4 B)| {err:.2e} (the two maps differ by up to {apart:.2})"),
            threshold: "< 1e-4, and the maps at least 0.2 apart",
            pass: err < 1.0e-4 && apart > 0.2,
        });
    }
}
