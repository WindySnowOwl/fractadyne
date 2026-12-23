use super::*;

const SOURCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pixel_step.wgsl"));

/// `pixel_step.wgsl` validates with naga and counts into the slots the readback takes the step from.
#[test]
fn the_measuring_shader_validates_and_shares_the_counter_slots() {
    use egui_wgpu::wgpu::naga;
    let module = naga::front::wgsl::parse_str(SOURCE).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SOURCE)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SOURCE)));
    let entry = module.entry_points.first().expect("an entry point");
    assert_eq!((entry.name.as_str(), entry.workgroup_size), ("cs_pixel_step", [GROUP, GROUP, 1]));
    for (name, slot) in [("CTR_GRAD_SUM", crate::CTR_GRAD_SUM), ("CTR_GRAD_N", crate::CTR_GRAD_N), ("CTR_GRAD_HIST", crate::CTR_GRAD_HIST)] {
        assert!(SOURCE.contains(&format!("const {name}: u32 = {slot}u;")), "{name} is slot {slot}");
    }
    assert!(SOURCE.contains(&format!("id.xy * {STRIDE}u * su.ss")), "samples every {STRIDE} pixels");
    // The top bucket is the histogram's last, and the resolve pass's tally of the same step.
    let bucket = |d: &str| format!("clamp(floor(log2({d})), 0.0, {}.0)", crate::GRAD_HIST_BUCKETS - 2);
    assert!(SOURCE.contains(&bucket("d")));
    let walk = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    for line in [bucket("d"), "u32(clamp(d * 16.0, 0.0, 4095.0))".to_string()] {
        assert!(walk.contains(&line) && SOURCE.contains(&line), "both shaders tally with {line}");
    }
}

/// The groups cover every sampled pixel, and no more than one group past them.
#[test]
fn the_groups_cover_the_picture() {
    for px in [1u32, 4, 31, 32, 33, 960, 1920, 8192, 32768] {
        let covered = groups(px) * GROUP * STRIDE;
        assert!(covered >= px && covered < px + GROUP * STRIDE, "{px} pixels, {covered} covered");
    }
}
