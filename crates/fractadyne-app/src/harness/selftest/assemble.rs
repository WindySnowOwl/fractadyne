//! The self-test group `assemble` (`--selftest-filter assemble`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐ZOOM-VIDEO ASSEMBLY (`design/zoom-video.md` §7, phase E2's gate; `harness/assemble_check`):
    // every sample of an assembled frame reads the texel the CPU geometry names, and a real dive's
    // assembled frames agree with flat renders at least as well as a third-of-a-pixel shift does.
    pub(super) fn group_assemble(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved = (self.fractal, self.julia_mode);
        self.fractal = crate::fractal::FractalKind::Mandelbrot;
        self.julia_mode = false;
        let (result, pass) = match self.assemble_geometry_check(device, queue) {
            Ok(c) => (
                format!(
                    "{} frames ({} with the angle; {} pieces a strip at most), {} samples ({} angles checked): {} wrong{}, {} excused at a texel's edge; DE err {:.2e}, normal err {:.2e}",
                    c.frames,
                    c.angle_frames,
                    c.pieces,
                    c.samples,
                    c.angle_samples,
                    c.wrong.len(),
                    c.wrong.first().map(|w| format!(" ({w})")).unwrap_or_default(),
                    c.excused,
                    c.de_err,
                    c.normal_err
                ),
                c.pass(),
            ),
            Err(e) => (format!("could not assemble: {e}"), false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Zoom video",
            name: "an assembled frame reads the texel the geometry names".into(),
            params: "synthetic strips (each texel holds its own number, and its number over 2^24 as its angle) of a 96x54 dive, 24 strips; frames at 2^0, 2^2.37, 2^7.5, 2^11.91 turned 0.137, 2^18.25 and past the end, each at 1x1 and 2x2 samples, the window's strips whole and in 3 pieces (116, 116, 114 texels), each without and with the angle"
                .into(),
            result,
            threshold: "every sample the texel ExpMap::locate names (within 1e-3 texel of an edge either), in pieces as whole; with the angle, its aux (0, 0, 1e30, that texel's angle), and (0, 0, 1e30, 0) outside the dive; DE rescaled to the sample spacing within 1e-3 (log2); the normal turned with the frame within 1e-5",
            pass,
        });
        // ⭐design/zoom-video.md §8.6: a window holding only what the coloring reads, its strips
        // in pieces, makes the very frames the whole window makes.
        let (result, pass) = match self.assemble_window_check(device, queue, SX, SY, 2_000) {
            Ok(c) => (
                format!(
                    "{} frames, {} pixels: {} coloring(s) differ{}; {} pieces a strip; control: {} escaped samples of the count-only window differ in the normal or DE it leaves out, {} in the count; relief on it {}; the angle: {} escaped samples hold one, the colorings by it change {} pixels or more, on a window without it {}",
                    c.frames,
                    c.pixels,
                    c.differ.len(),
                    c.differ.first().map(|d| format!(" ({d})")).unwrap_or_default(),
                    c.pieces,
                    c.left_out_differ,
                    c.count_differ,
                    if c.refused { "refused" } else { "NOT refused" },
                    c.angle_held,
                    c.angle_drawn,
                    if c.angle_refused { "refused" } else { "NOT all refused" }
                ),
                c.pass(),
            ),
            Err(e) => (format!("could not assemble: {e}"), false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Zoom video",
            name: "a window holding only what the colouring reads, in pieces, makes the same frames".into(),
            params: format!("a dive into ({SX}, {SY}), 160x90 frames from 1x to 2^12, cap 2000; frames at 2^0, 2^3.3, 2^7.9 turned 0.21 and 2^12, smooth and distance coloring with and without glow and relief, smooth with the palette point sampled and anti-aliased, edge shading under a point-sampled smooth and under distance, equipotential lines under a point-sampled smooth, the relief's slope from the distance with a highlight under a point-sampled smooth; and by the final angle: Angle phase, Binary decomposition and the rays over smooth, and decomposition, each with the palette anti-aliased and point sampled; each in the window `WindowTexels::for_request` gives it (with the angle where `WindowLayout::reads_angle`); strips in 3 pieces (193, 193, 191)"),
            result,
            threshold: "every pixel bit-identical to the whole window's (with the angle, for the colorings by it) for all 19 colorings; the control: over 1000 escaped samples differ in what the count-only window leaves out and none in the count, and a relief coloring is refused on it; over 1000 escaped samples hold an angle, each coloring by it changes over 500 pixels of its frames, and a window without the angle refuses them all",
            pass,
        });
        let depths = [0.0, 4.5, 10.0, 15.5, 20.0];
        match self.assemble_flat_check(device, queue, SX, SY, (160, 90), 20.0, 3_000, &depths) {
            Ok(v) => {
                for c in v {
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Zoom video",
                        name: format!("an assembled frame at 2^{} is the flat render's picture", c.log2mag),
                        params: format!("a dive into ({SX}, {SY}), 160x90 frames from 1x to 2^20, cap 3000, 1x1 samples"),
                        result: format!(
                            "interior agrees {:.2}% (control {:.2}%); within 0.1 iteration {:.1}% (control {:.1}%); DE bias {:+.4}; color vs the export pass {}; the angle within 0.01 turn {:.1}% of {} (control {:.1}%), colored by it vs the export pass {}",
                            100.0 * c.interior_agree,
                            100.0 * c.control_interior_agree,
                            100.0 * c.close,
                            100.0 * c.control_close,
                            c.de_bias,
                            c.colour_diff,
                            100.0 * c.angle_close,
                            c.angle_samples,
                            100.0 * c.control_angle_close,
                            c.angle_color_diff
                        ),
                        threshold: "agrees with the flat render at least as well as the flat render moved (0.3, 0.2) px does (interior within 0.2 points, within-0.1 share within 1 point, final angles within 0.01 turn within 1 point, over 1000 samples); log2 DE bias under 0.01; colored identically to color_iter_buffer_ss, and by the angle (Angle phase, Binary decomposition and the rays over smooth; decomposition) to color_iter_aux_ss",
                        pass: c.pass(),
                    });
                }
            }
            Err(e) => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Zoom video",
                name: "an assembled frame is the flat render's picture".into(),
                params: format!("a dive into ({SX}, {SY}), 160x90 frames from 1x to 2^20"),
                result: format!("could not assemble: {e}"),
                threshold: "assembles",
                pass: false,
            }),
        }
        // ⭐A strip window the card cannot hold is an ERROR, not a crash: the user's 3840x2160 at
        // 2x (2026-10-28), ~17.6 GB on a 10 GB card, panicked in the uncaptured-error handler one
        // second in. Asked for twice the card's memory, `Assembler::new` must say so and name
        // the remedy, and the device must still assemble afterwards.
        let vram = self.sysinfo.vram_mb << 20;
        let lim = device.limits();
        let (w, rows) = (lim.max_texture_dimension_2d.min(32768), lim.max_texture_dimension_2d.min(4096));
        let shape = fractadyne_gpu::StripShape { width: w, rows, rows_per_octave: 400.0, sample_offset: 0.5, row_step: 1.7e-3, strips: 64 };
        let whole = fractadyne_gpu::WindowLayout::default();
        let layers = (((2 * vram).div_ceil(fractadyne_gpu::window_bytes(shape, 1, whole, lim.max_texture_dimension_2d)) + 1) as u32)
            .clamp(fractadyne_gpu::layers_for_frame(160, 90), lim.max_texture_array_layers);
        // ⭐What the card can REACH is more than its own memory on Windows: WDDM lets it overflow
        // into shared system memory, half of RAM. A driver that holds the ask there is right to,
        // and the window is then simply slow, not a crash: the RTX 3080 here has held all 23.6 GB
        // since 2026-11-14 (64 GB of RAM, driver 610.88; the installed 0.3.0-beta.27 the same),
        // where it refused it before. Only an ask past the card's own memory plus that share must
        // be refused, and the device must assemble after either answer.
        let shared = if cfg!(windows) { crate::sysinfo::total_memory().unwrap_or(0) / 2 } else { 0 };
        let asked = fractadyne_gpu::window_bytes(shape, layers, whole, lim.max_texture_dimension_2d);
        let (result, pass) = if vram == 0 {
            ("not exercised: this card's memory is unknown".to_string(), true)
        } else {
            let big = fractadyne_gpu::Assembler::new(device, shape, [160, 90], 1, layers).map(|_| ());
            let after = self.assemble_geometry_check(device, queue).map(|c| c.pass());
            let named = matches!(&big, Err(e) if e.to_string().contains("lower the size or the anti-aliasing"));
            let reachable = big.is_ok() && asked <= vram + shared;
            (
                format!(
                    "{:.1} GB asked of a {:.1} GB card{}: {}; then a 96x54 assembly {}",
                    asked as f64 / 1e9,
                    vram as f64 / 1e9,
                    if shared > 0 { format!(" (+{:.1} GB shared system memory)", shared as f64 / 1e9) } else { String::new() },
                    match &big {
                        Ok(()) if reachable => "held, within what the card can reach".to_string(),
                        Ok(()) => "ALLOCATED, past what the card can reach".to_string(),
                        Err(e) => e.to_string(),
                    },
                    match &after {
                        Ok(true) => "passed".to_string(),
                        Ok(false) => "FAILED".to_string(),
                        Err(e) => format!("could not run: {e}"),
                    }
                ),
                (named || reachable) && after == Ok(true),
            )
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Zoom video",
            name: "a strip window the card cannot hold is an error, not a crash".into(),
            params: format!("{layers} strips of {w}x{rows} (twice the card's memory)"),
            result,
            threshold: "Assembler::new returns the error naming the remedy, or holds a window within the card's memory \
                            plus its shared system memory; the geometry check passes after it",
            pass,
        });
        (self.fractal, self.julia_mode) = saved;
    }
}
