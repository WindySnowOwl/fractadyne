//! The bind group layouts (iterate, color, gather, accumulation, present, state), the state textures and their bind groups, and the hold and content gates the passes are judged by (`seed_allowed`, `content_after_frame`, `pixels_after_pass`, `serves_hold`, `resumes_without_state`).

use super::*;

/// A fragment-visible uniform buffer at `binding` 0 — shared by both bind-group layouts.
fn uniform_bgl_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        // The vertex stage too: a split refresh's tile geometry (`vs_split_tiles`) reads the
        // resolution and the split from the iterate uniform.
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Bind-group layout for the **iterate** pass: uniforms (0) + the read-only reference/BLA orbit
/// storage buffer (1) + the event-counter atomics (2). Identical for the live view and every
/// export path.
pub(crate) fn iter_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.iter_bgl"),
        entries: &[
            uniform_bgl_entry(),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **color** pass: uniforms (0) + the iteration texture (1) + the aux
/// statistics texture (2) + the baked palette LUT (3). Identical for the live view and every
/// export path — and shared with the seed pass, which binds all four and reads only the textures.
pub(crate) fn color_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.color_bgl"),
        entries: &[
            uniform_bgl_entry(),
            tex_entry(1),
            tex_entry(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **scattered-gather** iterate pass: the pixel-coordinate list the
/// tiny gather texture indexes, at `@group(1) @binding(4)`.
///
/// ⚠It shares `@group(1)` with the chunk-state textures (bindings 0..2, plus 3 for mode 2) but
/// declares only binding 4, because a pipeline layout need cover only what its entry point reads —
/// `fs_iterate_gather` reads no state texture and no chunk entry point reads the coordinate list.
/// Group 0, which every iterate pipeline in the app shares (live view included), stays untouched.
pub(crate) fn gather_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.gather_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// May a resized iteration texture be SEEDED from the content it already holds, rather than
/// cleared? Only when that content is this same view at another size.
///
/// Seeding exists so a resolution change mid-settle refines in place instead of against black.
/// Across a VIEW change it instead copies another location into the texture the settle is about to
/// refine, and the tiles that follow overwrite only what they cover — so whatever they miss stays
/// on screen and is then folded into the progressive average at full weight as sample 0. Pure so
/// the test pins it; see [`ViewResources::content_stamp`] for the field report behind it.
pub(crate) fn seed_allowed(
    rendered: bool,
    tiled: bool,
    content_stamp: Option<u64>,
    content_foreign: bool,
    view_stamp: u64,
) -> bool {
    rendered && tiled && content_stamp == Some(view_stamp) && !content_foreign
}

/// The texture's provenance after a frame: which view its newest pixels were drawn at, and whether
/// anything older may still sit under them.
///
/// "Foreign" means pixels from ANOTHER VIEW may remain, not that the frame is unfinished — whether
/// a tiled settle has finished is the app's question and it already answers it with `tile_pending`.
/// Keeping the two apart is what lets a deep view accumulate at all: a cleared texture is blank,
/// not foreign, so the tiles that fill it stay clean and the app folds once its grid drains.
///
/// A FULL-frame pass rewrites every pixel, so nothing older survives it. A TILE rewrites only its
/// rect, so it inherits whatever it did not cover: blank or this same view stays clean, another
/// view stays foreign. A REPROJECTION is the previous view's pixels warped to fit this one — the
/// viewport is current, the pixels are not — so it is foreign by construction, which is exactly the
/// combination the viewport tripwire cannot see.
pub(crate) fn content_after_frame(
    prev_stamp: Option<u64>,
    prev_foreign: bool,
    view_stamp: u64,
    whole_frame: bool,
    reproject: bool,
) -> (Option<u64>, bool) {
    if reproject {
        return (Some(view_stamp), true);
    }
    if whole_frame {
        return (Some(view_stamp), false);
    }
    match prev_stamp {
        // Blank, or more of the same view: the tile exposes nothing that is not ours.
        None => (Some(view_stamp), prev_foreign),
        Some(s) if s == view_stamp => (prev_stamp, prev_foreign),
        // Another view is still under what this tile did not cover.
        Some(_) => (Some(view_stamp), true),
    }
}

/// W6: which view a texture's PIXELS wholly are after an iterate pass (`ViewResources::pixels_stamp`).
/// A full-frame pass (a chunk pass resolves the whole frame too) makes them wholly this view. A tile
/// rewrites only its rect: over this same view they stay wholly it; over blank or another view they
/// are mixed. A reprojection does not write them and is not a pass.
pub(crate) fn pixels_after_pass(prev: Option<u64>, view_stamp: u64, whole_frame: bool) -> Option<u64> {
    if whole_frame {
        Some(view_stamp)
    } else {
        prev.filter(|&s| s == view_stamp)
    }
}

/// What a view's iteration texture holds, for what is drawn from it beside the view (the palette
/// browser's and the method sheet's thumbnails).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ViewPicture {
    /// Which picture it last held whole, from 1; 0 before any. Another supersampling sample is the
    /// same picture.
    pub id: u64,
    /// It holds that picture now. Otherwise a pass has begun to draw over it: a walk's texture
    /// shows only what has escaped so far, and the rest in the inside's color.
    pub whole: bool,
}

impl ViewPicture {
    /// After a pass that leaves the texture `whole` or not, of supersampling sample `sample` (0:
    /// the picture itself).
    pub(crate) fn after_pass(self, whole: bool, sample: u32) -> Self {
        let new = whole && (sample == 0 || self.id == 0);
        ViewPicture { id: self.id + u64::from(new), whole }
    }
}

/// Does the display serve the hold snapshot? Only while the app asks for it (`display_hold`), the app
/// verified it as a picture (`hold_verified`), and a snapshot exists whose pixels were the view the app
/// named for them (`stamp_ok`: `None` = no snapshot). Otherwise the display shows the live texture. The ONE
/// rule: the frame's gate (its uniforms and `hold_out`), the kept picture's inputs and `paint` all ask it.
/// ⛔`paint` and the kept picture asked only for a snapshot and `display_hold`, so a snapshot the app had
/// stopped verifying stayed on screen while the rest of the frame was set up for the live texture: stage 3's
/// reveal, which un-verifies the walk at rest's coarse value picture once the walk has converged, never
/// showed, and on PLUTO's RTX 3070 the coarse picture stood ~24 s after let-go (2026-12-02).
pub(crate) fn serves_hold(display_hold: bool, hold_verified: bool, stamp_ok: Option<bool>) -> bool {
    display_hold && hold_verified && stamp_ok == Some(true)
}

/// How much wider the panel `now` is than the one a frozen frame was drawn for (`then`), at one height:
/// the width the color pass fits that frame in (`ColorUniforms::out_res`), so that it keeps its
/// proportions. The app places a frozen frame by one scale, the ratio of the two views' heights, which
/// is the width's as well only while the panel keeps its shape. 1 where either is not known.
///
/// Without it a window made wider showed the last picture stretched sideways until the new one was
/// whole: 15 s and more for a grid of many tiles (2026-12-25, 680x870 px to 1530x980).
pub(crate) fn held_fit(now: [u32; 2], then: [u32; 2]) -> f32 {
    if now == then || now.contains(&0) || then.contains(&0) {
        return 1.0;
    }
    ((f64::from(now[0]) * f64::from(then[1])) / (f64::from(now[1]) * f64::from(then[0]))) as f32
}

/// The pixels a frozen frame covers of the viewport `vp` (left, top, width, height), inside `clip`, as
/// `[left, top, width, height]`: where the color pass samples it rather than fills in the average.
/// `place` is that pass's own, `[uv_off.x, uv_off.y, scale x, scale y]`, unturned.
pub(crate) fn held_rect(place: [f32; 4], vp: [i32; 4], clip: [i32; 4]) -> [u32; 4] {
    let axis = |i: usize| {
        let (off, k) = (f64::from(place[i]), f64::from(place[i + 2]).max(1.0e-9));
        let (start, size) = (f64::from(vp[i]), f64::from(vp[i + 2]));
        // A pixel is covered when its center is, by more than a rounding of the shader's.
        let edge = |e: f64| start + (0.5 + (e + off) / k) * size - 0.5;
        let lo = ((edge(-0.5) + 0.01).ceil() as i32).max(clip[i]).max(0);
        let hi = ((edge(0.5) - 0.01).floor() as i32).saturating_add(1).min(clip[i].saturating_add(clip[i + 2]));
        (lo as u32, hi.saturating_sub(lo).max(0) as u32)
    };
    let ((x, w), (y, h)) = (axis(0), axis(1));
    [x, y, w, h]
}

/// Does this pass resume a walk whose per-pixel state the view does not hold ([`ran_why::NO_STATE`])?
/// A walk's first pass starts at 0 and makes its own state; every later one, its empty tail too,
/// loads what the pass before it stored. `fits`: a state of this pass's size and kind is there.
pub(crate) fn resumes_without_state(range: Option<[u32; 2]>, fits: bool) -> bool {
    range.is_some_and(|[start, _]| start > 0) && !fits
}

#[cfg(test)]
#[path = "../tests/unit/layouts/content_stamp_tests.rs"]
mod content_stamp_tests;
#[cfg(test)]
#[path = "../tests/unit/layouts/resume_state_tests.rs"]
mod resume_state_tests;
#[cfg(test)]
#[path = "../tests/unit/layouts/hold_gate_tests.rs"]
mod hold_gate_tests;
#[cfg(test)]
#[path = "../tests/unit/layouts/held_fit_tests.rs"]
mod held_fit_tests;
#[cfg(test)]
#[path = "../tests/unit/layouts/view_picture_tests.rs"]
mod view_picture_tests;

/// Bind-group layout for the progressive-SSAA **accumulate** pass (`fs_accum`): the running-mean
/// uniform (0), this frame's freshly-shaded color (1), and the previous running average (2).
pub(crate) fn accum_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.accum_bgl"),
        entries: &[uniform_bgl_entry(), tex_entry(1), tex_entry(2)],
    })
}

/// Bind-group layout for the **present** pass (`fs_present`): the running-average texture to blit,
/// at binding 2 — the slot `fs_present` reuses from `fs_accum`'s `accum_prev`.
pub(crate) fn present_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.present_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// Bind-group layout for the iteration-range state inputs (`@group(1)` in the chunk/resolve
/// entries): the per-pixel state textures a resumable pass reads. `targets == 3` is the
/// direct/mode-0 layout — z (df32), dz (df32), and (iter, status, smit); `targets == 4` adds the
/// floatexp derivative exponent mode-2 chunking needs (see `chunking_mode2_available`). Bound
/// alongside the normal iterate group(0).
///
/// ⚠A pipeline layout may declare bindings its entry point never reads, but not the reverse — and
/// a bind GROUP must match its pipeline's layout exactly. So `fs_resolve` is compiled against both
/// widths (it reads bindings 0..2 either way) rather than the 4-target chunk state being rebound
/// through a narrower group.
pub(crate) fn state_bind_group_layout_n(device: &wgpu::Device, targets: u32) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..targets).map(tex_entry).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(if targets >= 4 { "fractadyne.state_bgl4" } else { "fractadyne.state_bgl" }),
        entries: &entries,
    })
}

/// The three-target layout (direct + mode-0 chunking) — what every existing caller wants.
pub(crate) fn state_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    state_bind_group_layout_n(device, 3)
}

/// One set of iteration-range state textures (z / dz / info, plus the mode-2 exponent target when
/// `targets == 4`), sized to the iteration grid. Written as render attachments by the chunk entry
/// points, read via `textureLoad` by the next chunk and by `fs_resolve` — the same
/// attachment+sampled ping-pong `seeded_resize` uses (no STORAGE_BINDING, so no extra device
/// features).
///
/// ⚠These are ping-ponged, so a set costs `W·H·16·targets·2` bytes: at 4K, 796 MB at three targets
/// and 1,062 MB at four. That is why mode 2 gets its own entry point instead of every mode paying
/// for a fourth target it never reads.
pub(crate) fn make_state_textures(
    device: &wgpu::Device,
    size: [u32; 2],
    targets: usize,
) -> Vec<wgpu::TextureView> {
    // ⭐⭐**THE HEIGHT IS ROUNDED UP TO EVEN, AND IT IS WORTH ~23×.** An ODD row count on these
    // attachments costs a fixed ~21 ms per chunk pass on this backend — measured with
    // `--chunk-sweep`'s parity axis at 320×275, 219 passes: **4601.9 ms unpadded → 199.3 ms
    // padded**, while its even twin 320×274 is ~200 ms either way. The penalty is
    // PER-PASS, not per-pixel: quadrupling `chunk_iters` (a quarter the passes) cut the odd total
    // ~4× while the worst single window stayed ~40 ms regardless of how much work it contained,
    // and the odd cost barely moved across a 16× span in AREA. That is the shape of a driver
    // fast-clear/compression path that an odd row count disqualifies, forcing every window to
    // clear and store these targets the slow way.
    //
    // ⭐Padding is safe BY CONSTRUCTION here, which is why it belongs in this helper rather than at
    // the call sites: these textures are only ever ping-pong STATE. Nothing resolves or reads them
    // back at their own size — the resolve pass renders into separate `w×h` targets and the
    // readback copies `w×h` — so the extra row/column is written and never observed. The image is
    // unchanged, which the bit-identity selftests and the F3 corpus both gate.
    //
    // ⚠This does NOT round the RENDER resolution. Rounding live resolutions to even would hide the
    // defect while leaving every other consumer of odd targets slow, which the TODO entry
    // explicitly forbids; this changes only the scratch attachments' allocation.
    // ⭐⭐**BOTH dimensions are padded to even, and WIDTH is worth the same ~200×.** Only HEIGHT
    // was padded originally (only height parity had been measured); the 2026-09-11 period-3 bulb
    // crawl ran a **1441-wide** render target and paid it. `--deviceloss-repro`'s parity axis at
    // the field geometry, 1003 floor windows: **1440×1102 = 4.5 ms/pass, 1441×1102 = 948 ms/pass,
    // 1442×1102 = 5.1 ms** — the odd-WIDTH penalty is the same driver fast-clear disqualification
    // as the odd-HEIGHT one. Padding width is safe for the same reason height is: the extra column
    // at x=w is written by the pad fragment but never read (the resolve reads only [0,w)).
    let size = state_texture_size(size);
    let mk = |label: &str| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    };
    const LABELS: [&str; 4] = [
        "fractadyne.state_z",
        "fractadyne.state_dz",
        "fractadyne.state_info",
        "fractadyne.state_exp",
    ];
    (0..targets.min(LABELS.len())).map(|i| mk(LABELS[i])).collect()
}

/// The size [`make_state_textures`] allocates for a `size` grid: both sides rounded up to even.
pub(crate) fn state_texture_size(size: [u32; 2]) -> [u32; 2] {
    [size[0].max(1).next_multiple_of(2), size[1].max(1).next_multiple_of(2)]
}

/// The bind group for one side of the ping-pong. `state.len()` must equal the `targets` the
/// layout was built with — 3 for direct/mode-0, 4 for mode 2.
pub(crate) fn make_state_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    state: &[wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = state
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.state_bg"),
        layout,
        entries: &entries,
    })
}
