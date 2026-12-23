// How far the escape count steps from one pixel to the next, measured on a FINISHED picture
// (pixel_step.rs): what "Normalize deep colors" decides on, for a still view drawn in one pass.
//
// A chunked walk measures it in its resolve (`resolve_at`, mandelbrot.wgsl), from the walk's own
// state; a one-pass frame keeps no state, but its iteration texture holds the same counts. This
// tallies them the same way, into the same counters: at one sample a pixel the two agree exactly
// (self-test `pixel-step`).

struct StepU {
    res: vec2<u32>, // the iteration texture's size in texels
    ss: u32,        // texels across one pixel
    pad: u32,
};

@group(0) @binding(0) var iter_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> counters: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> su: StepU;

// The slots and their scale are mandelbrot.wgsl's and counters.rs's.
const CTR_GRAD_SUM: u32 = 8u;
const CTR_GRAD_N: u32 = 9u;
const CTR_GRAD_HIST: u32 = 10u;

@compute @workgroup_size(8, 8, 1)
fn cs_pixel_step(@builtin(global_invocation_id) id: vec3<u32>) {
    // Every fourth pixel each way, against the pixel to its right: one PIXEL apart whatever the
    // supersampling. The neighboring texel is a fraction of a pixel away, its step that much
    // smaller, and a 2x2 picture would read as half as rough as the same view at one sample.
    let p = id.xy * 4u * su.ss;
    let q = vec2<u32>(p.x + su.ss, p.y);
    if (q.x >= su.res.x || p.y >= su.res.y) { return; }
    let a = textureLoad(iter_tex, vec2<i32>(p), 0).x;
    let b = textureLoad(iter_tex, vec2<i32>(q), 0).x;
    // Two escaped pixels: the inside (and a glitched pixel) is stored below 0.
    if (!(a >= 0.0 && b >= 0.0)) { return; }
    let d = abs(b - a);
    atomicAdd(&counters[CTR_GRAD_SUM], u32(clamp(d * 16.0, 0.0, 4095.0)));
    atomicAdd(&counters[CTR_GRAD_N], 1u);
    // Steps under one iteration are not counted here: the readback knows them from the total
    // (`grad_hist_from_slots`).
    if (d >= 1.0) {
        atomicAdd(&counters[CTR_GRAD_HIST + 1u + u32(clamp(floor(log2(d)), 0.0, 10.0))], 1u);
    }
}
