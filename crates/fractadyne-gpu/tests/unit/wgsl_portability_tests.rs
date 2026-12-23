//! What a backend's shader compiler refuses that naga accepts. Each rule here was a module that
//! validated, ran on Vulkan and failed on another backend, where nothing but a run on that backend
//! would have shown it.

/// Every WGSL source the crate builds modules from.
const SOURCES: &[(&str, &str)] = &[
    ("mandelbrot.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"))),
    ("color_hook.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/color_hook.wgsl"))),
    ("strip.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/strip.wgsl"))),
    ("assemble.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/assemble.wgsl"))),
    ("life.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/life.wgsl"))),
    ("life_display.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/life_display.wgsl"))),
    ("lsystem.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lsystem.wgsl"))),
    ("pixel_step.wgsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pixel_step.wgsl"))),
];

/// ⛔No function returns an array. naga's HLSL for `fn f(..) -> array<vec3<f32>, 2>` declared `f` as
/// returning `float3` and returned the array, and DirectX 12's FXC refused the whole module (error
/// X3017, "cannot convert from 'const typedef float3[2]' to 'float3'"), so every DX12 start panicked
/// building its first pipeline (the square plate's `trap_plate_fields`, PLUTO dev.72's gputest,
/// 2026-12-10). Return a struct instead.
#[test]
fn no_function_returns_an_array() {
    for (name, src) in SOURCES {
        for (i, line) in src.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("fn ") && t.contains("-> array<") {
                panic!("{name}:{}: a function returns an array, which DirectX 12's FXC refuses: {t}", i + 1);
            }
        }
    }
}
