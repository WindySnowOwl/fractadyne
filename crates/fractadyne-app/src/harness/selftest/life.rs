//! The self-test group `life` (`--selftest-filter life`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- Life (design/automata.md): the GPU tile stepper equals the CPU one cell for cell
    // (10 rule kinds × plane / torus / bounded), the tile set follows a glider, a full pool
    // stops instead of dropping cells, LifeWiki's long-run facts hold on the GPU, and the
    // display pass writes the values it is defined to. Integer automata: every check exact.
    // Life's colorings (§12): the cells' counters equal a CPU model batch by batch, the pattern's
    // center the CPU's, and every coloring's texels the core's definition (within f32 ulps). ----
    pub(super) fn group_life(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        if fractadyne_gpu::life::life_available(device) {
            use fractadyne_gpu::life::check;
            let mut outcomes = check::stepper_matches_cpu(device, queue);
            outcomes.extend(check::tile_set_and_pool(device, queue));
            outcomes.extend(check::known_facts(device, queue));
            outcomes.extend(check::display(device, queue));
            outcomes.extend(check::counters_and_center(device, queue));
            outcomes.extend(check::display_colorings(device, queue));
            for o in outcomes {
                let (pass, result) = match o.result {
                    Ok(s) => (true, s),
                    Err(e) => (false, e),
                };
                // A coloring's texels are floats (GPU log2 and division): within 2e-5 of the
                // core's definition. Everything else is integers, or f64 sums of them.
                let threshold = if o.name.starts_with("Life coloring") {
                    "every texel within 2e-5 of the core's value"
                } else {
                    "exact"
                };
                push_check(
                    &mut suite.checks,
                    &mut suite.last_check_t,
                    SelfCheck {
                        category: "Life",
                        name: o.name,
                        params: o.params,
                        result,
                        threshold,
                        pass,
                    },
                );
            }
        } else {
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Life",
                name: "the device runs the Life stepper".into(),
                params: "compute shaders, 7 storage buffers".into(),
                result: "this adapter has no compute shaders (a GL backend?)".into(),
                threshold: "available",
                pass: false,
            });
        }
    }
}
