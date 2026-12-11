// Life display pass (design/automata.md §4.3): cells -> the iteration texture, so the ordinary color
// pass (`fs_color`) colors them. Writes what an escape-time pass writes: main = (value, 0, 0, 1e30)
// with value < 0 for "interior" (a dead cell), aux = AUX_NONE; and commits the escape-range counters
// the live normalization reads.
//
// value: 1.0 for a live cell; a Generations dying state fades towards 0.1; zoomed out, the fraction
// of live cells under the texel. One palette position therefore means the same intensity at every
// zoom. That is the State coloring; Life's other colorings (design/automata.md §12) write their
// value t in (0, 1] under the same half-cycle palette map, so t = 1 is State's live color:
// `LifeColoring::cell_value` on the CPU is the definition, and the GPU checks compare the two.

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var clip = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var uv = array<vec2<f32>, 3>(vec2<f32>(0.0, 1.0), vec2<f32>(2.0, 1.0), vec2<f32>(0.0, -1.0));
    var out: VsOut;
    out.pos = vec4<f32>(clip[vi], 0.0, 1.0);
    out.uv = uv[vi];
    return out;
}

struct FragOut {
    @location(0) main: vec4<f32>,
    @location(1) aux: vec4<f32>,
};

const AUX_NONE: vec4<f32> = vec4<f32>(0.0, 0.0, 1.0e30, 0.0);
const INTERIOR: vec4<f32> = vec4<f32>(-1.0, 0.0, 0.0, 1.0e30);

// The iterate passes' event counters (group 0 = the view's iterate bind group; binding 2). Slot
// numbers and the 4x4 subsampling grid are `mandelbrot.wgsl`'s (CTR_ESC_MIN/MAX/COUNT), checked
// against the Rust constants by `life/tests.rs`.
@group(0) @binding(2) var<storage, read_write> counters: array<atomic<u32>>;
const CTR_ESC_MIN: u32 = 5u;
const CTR_ESC_MAX: u32 = 6u;
const CTR_ESC_COUNT: u32 = 7u;

struct LifeView {
    // Cell coordinates of texel (0, 0)'s top-left corner, relative to the top-left cell of grid
    // entry (0, 0); cells per texel.
    origin: vec2<f32>,
    step: f32,
    // 0: `grid` holds a pool slot per 64x64 tile (-1 = not stored, i.e. background);
    // 1: `grid` holds a density per bin of `bin` x `bin` cells (f32 bits).
    coarse: u32,
    grid: vec2<u32>,
    bin: f32,
    background: u32,
    states: u32,
    // The coloring (`LifeColoring::shader_id`): 0 State, 1 Age, 2 Trail, 3 Birth, 4 Neighbors,
    // 5 Distance. The host sends 0 for a counter coloring whose counters are not kept.
    coloring: u32,
    // Its setting: Age's span, Trail's length, Birth's cycle (generations), Distance's scale.
    setting: f32,
    // Birth: the generation modulo the cycle.
    gen_phase: f32,
    // Distance: the pattern's center in `origin`'s cell coordinates, and 1 / its RMS radius (0 when
    // the radius is 0).
    center: vec2<f32>,
    inv_radius: f32,
    _pad0: u32,
};

@group(1) @binding(0) var<uniform> L: LifeView;
@group(1) @binding(1) var<storage, read> pool: array<u32>;
@group(1) @binding(2) var<storage, read> grid: array<i32>;
// The cells' counters (life.wgsl's), a u16 each, two to a word, indexed like the pool; a stand-in
// unless a counter coloring is drawn.
@group(1) @binding(3) var<storage, read> cell_counters: array<u32>;

fn state_at(cx: i32, cy: i32) -> u32 {
    let tx = cx >> 6u;
    let ty = cy >> 6u;
    if (cx < 0 || cy < 0 || u32(tx) >= L.grid.x || u32(ty) >= L.grid.y) {
        return L.background;
    }
    let slot = grid[u32(ty) * L.grid.x + u32(tx)];
    if (slot < 0) {
        return L.background;
    }
    let i = u32(slot) * 4096u + u32(cy & 63) * 64u + u32(cx & 63);
    return (pool[i >> 2u] >> ((i & 3u) * 8u)) & 0xFFu;
}

// A state's intensity: alive 1, dying states fading, dead 0.
fn intensity(st: u32) -> f32 {
    if (st == 0u) {
        return 0.0;
    }
    if (st == 1u || L.states <= 2u) {
        return 1.0;
    }
    return 1.0 - 0.9 * f32(st - 1u) / f32(L.states - 1u);
}

// A cell's counter (65535, never seen alive, where no tile is stored). The fine grid only.
fn counter_at(cx: i32, cy: i32) -> u32 {
    let tx = cx >> 6u;
    let ty = cy >> 6u;
    if (cx < 0 || cy < 0 || u32(tx) >= L.grid.x || u32(ty) >= L.grid.y) {
        return 65535u;
    }
    let slot = grid[u32(ty) * L.grid.x + u32(tx)];
    if (slot < 0) {
        return 65535u;
    }
    let i = u32(slot) * 4096u + u32(cy & 63) * 64u + u32(cx & 63);
    return (cell_counters[i >> 1u] >> ((i & 1u) * 16u)) & 0xFFFFu;
}

fn lift(t: f32) -> f32 {
    return 0.3 + 0.7 * t;
}

// A cell's palette coordinate under the coloring, 0 for the interior: `LifeColoring::cell_value`.
fn colored(cx: i32, cy: i32) -> f32 {
    let alive = state_at(cx, cy) == 1u;
    if (L.coloring == 2u) {
        // Trail: live cells 1; the dead by how long ago they died, from 0.8 down over its length.
        if (alive) {
            return 1.0;
        }
        let c = f32(counter_at(cx, cy));
        if (c < L.setting) {
            return 0.8 - 0.75 * c / L.setting;
        }
        return 0.0;
    }
    if (!alive) {
        return 0.0;
    }
    if (L.coloring == 1u) {
        // Age: log2(1 + age) over log2(1 + span), capped.
        let c = f32(counter_at(cx, cy));
        return lift(min(log2(1.0 + c) / log2(1.0 + L.setting), 1.0));
    }
    if (L.coloring == 3u) {
        // Birth: (generation - age) mod cycle, over the cycle; born before the counters, the start.
        let k = counter_at(cx, cy);
        if (k == 65535u) {
            return lift(0.0);
        }
        let p = (L.gen_phase - f32(k)) / L.setting;
        return lift(p - floor(p));
    }
    if (L.coloring == 4u) {
        var n = 0u;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if (dx != 0 || dy != 0) {
                    n += select(0u, 1u, state_at(cx + dx, cy + dy) == 1u);
                }
            }
        }
        return lift(f32(n) / 8.0);
    }
    if (L.coloring == 5u) {
        // Distance: the cell's center from the pattern's, in RMS radii, over the scale, capped.
        let d = length(vec2<f32>(f32(cx) + 0.5, f32(cy) + 0.5) - L.center) * L.inv_radius;
        return lift(min(d / L.setting, 1.0));
    }
    return 1.0;
}

@fragment
fn fs_life(in: VsOut) -> FragOut {
    let p = in.pos.xy; // the texel center, in texels
    let c = L.origin + p * L.step;
    var v = 0.0;
    if (L.coarse == 1u) {
        let b = floor(c / L.bin);
        if (b.x >= 0.0 && b.y >= 0.0 && u32(b.x) < L.grid.x && u32(b.y) < L.grid.y) {
            v = bitcast<f32>(grid[u32(b.y) * L.grid.x + u32(b.x)]);
        }
    } else if (L.step <= 1.0) {
        let cx = i32(floor(c.x));
        let cy = i32(floor(c.y));
        if (L.coloring == 0u) {
            v = intensity(state_at(cx, cy));
        } else {
            v = colored(cx, cy);
        }
    } else {
        // Several cells under the texel: the mean intensity of up to 8 x 8 cells spread evenly over
        // its footprint (the same cells every frame, so a still pattern stays still). Another
        // coloring: the mean of the colored cells' values (interior where none is), at most 4 x 4
        // for Neighbors, whose cells read nine each.
        let n = min(u32(ceil(L.step)), select(8u, 4u, L.coloring == 4u));
        let lo = c - vec2<f32>(0.5 * L.step);
        let d = L.step / f32(n);
        var sum = 0.0;
        var hits = 0u;
        for (var j = 0u; j < n; j++) {
            for (var i = 0u; i < n; i++) {
                let q = lo + (vec2<f32>(f32(i), f32(j)) + 0.5) * d;
                let qx = i32(floor(q.x));
                let qy = i32(floor(q.y));
                if (L.coloring == 0u) {
                    sum += intensity(state_at(qx, qy));
                } else {
                    let t = colored(qx, qy);
                    if (t > 0.0) {
                        sum += t;
                        hits += 1u;
                    }
                }
            }
        }
        if (L.coloring == 0u) {
            v = sum / f32(n * n);
        } else if (hits > 0u) {
            v = sum / f32(hits);
        }
    }
    if (v <= 0.0) {
        return FragOut(INTERIOR, AUX_NONE);
    }
    let t = vec2<i32>(p);
    if ((t.x & 3) == 0 && (t.y & 3) == 0) {
        let b = bitcast<u32>(v);
        atomicMin(&counters[CTR_ESC_MIN], b);
        atomicMax(&counters[CTR_ESC_MAX], b);
        atomicAdd(&counters[CTR_ESC_COUNT], 1u);
    }
    return FragOut(vec4<f32>(v, 0.0, 0.0, 1.0e30), AUX_NONE);
}
