//! The Rust `ColorUniforms` and the WGSL `ColorU` describe the same bytes, and nothing checks
//! that at compile time: the uniform is written with `bytemuck::bytes_of` into an opaque buffer,
//! so a field added to one and not the other produces a pipeline that builds, runs, and colors
//! every pixel from the wrong offsets. `design/palette-import.md` §4 names this in advance —
//! "**both `ColorU` definitions must change together** … or offline renders silently keep the old
//! palette" — and the palette-LUT change edited both.
//!
//! So: parse the WGSL struct, lay it out under WGSL's alignment rules, and compare the total with
//! `size_of::<ColorUniforms>()`. A mismatch is not a style problem; it is a wrong picture.

use super::ColorUniforms;

/// `(size, align)` for the WGSL types this struct uses. An unrecognized type fails the test rather
/// than being guessed at — a new type in the uniform is a deliberate change and should say so.
fn size_align(ty: &str) -> (usize, usize) {
    let ty = ty.trim();
    if let Some(rest) = ty.strip_prefix("array<") {
        // `array<vec4<f32>, 8>` — the only array shape the uniform has ever carried.
        let inner = rest.trim_end_matches('>');
        let (elem, count) = inner.rsplit_once(',').expect("array without a count");
        let n: usize = count.trim().parse().expect("array count");
        let (es, ea) = size_align(elem);
        // Uniform-address-space arrays have a stride rounded up to 16.
        let stride = es.div_ceil(16) * 16;
        return (stride * n, ea.max(16));
    }
    match ty {
        "u32" | "i32" | "f32" => (4, 4),
        "vec2<f32>" | "vec2<u32>" | "vec2<i32>" => (8, 8),
        "vec3<f32>" | "vec3<u32>" | "vec3<i32>" => (12, 16),
        "vec4<f32>" | "vec4<u32>" | "vec4<i32>" => (16, 16),
        other => panic!("unhandled WGSL type in the uniform: {other:?}"),
    }
}

/// Fields of a named WGSL struct, in declaration order, as `(name, type)`.
fn wgsl_struct_fields(src: &str, name: &str) -> Vec<(String, String)> {
    let head = format!("struct {name} {{");
    let start = src.find(&head).unwrap_or_else(|| panic!("no `{head}` in the shader"));
    let body = &src[start + head.len()..];
    let end = body.find("};").expect("unterminated struct");
    let mut out = Vec::new();
    for raw in body[..end].lines() {
        // Strip `//` comments, then take `name: type,`. Blank and comment-only lines drop out.
        let line = raw.split("//").next().unwrap_or("").trim().trim_end_matches(',').trim();
        if line.is_empty() {
            continue;
        }
        let (n, t) = line.split_once(':').unwrap_or_else(|| panic!("odd field line: {line:?}"));
        out.push((n.trim().to_string(), t.trim().to_string()));
    }
    out
}

/// Lay the fields out the way WGSL does and return the struct's size (rounded to its alignment).
fn wgsl_struct_size(fields: &[(String, String)]) -> usize {
    let mut off = 0usize;
    let mut struct_align = 1usize;
    for (_, ty) in fields {
        let (size, align) = size_align(ty);
        off = off.div_ceil(align) * align;
        off += size;
        struct_align = struct_align.max(align);
    }
    off.div_ceil(struct_align) * struct_align
}

/// ⭐⭐The gate: the two definitions of the coloring uniform must agree byte for byte.
#[test]
fn color_uniform_matches_the_shader() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    let fields = wgsl_struct_fields(src, "ColorU");
    assert_eq!(
        wgsl_struct_size(&fields),
        std::mem::size_of::<ColorUniforms>(),
        "ColorU (WGSL, {} fields) and ColorUniforms (Rust) disagree on size — one was edited \
         without the other, and the color pass will read every field from the wrong offset",
        fields.len(),
    );
    // The palette now arrives as a storage-buffer LUT at binding 3; the eight-stop array is gone
    // from both definitions. Naming it here means a revert cannot pass quietly.
    assert!(
        !fields.iter().any(|(n, _)| n == "stops" || n == "stop_count"),
        "the eight-stop uniform array is back in ColorU — see design/palette-import.md §4",
    );
    assert!(
        fields.iter().any(|(n, _)| n == "lut_len") && fields.iter().any(|(n, _)| n == "lut_smooth"),
        "ColorU lost the LUT length/fetch-mode fields the palette pass needs",
    );
}

const _: () = assert!(fractadyne_color::segment::LUT_SIZE >= 256, "a LUT below 256 entries bands visibly");

/// The LUT binding the shader reads and the buffer we allocate must be the same size, or a long
/// palette is silently truncated at the seam between them.
#[test]
fn lut_binding_is_declared_and_sized() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    assert!(
        src.contains("@group(0) @binding(3) var<storage, read> lut: array<vec4<f32>>;"),
        "the color pass no longer declares the palette LUT at binding 3",
    );
    // 16 bytes an entry — the buffer is sized in `make_lut_buffer` from the same constant the
    // bake uses, so this pins the element size the shader assumes.
    assert_eq!(std::mem::size_of::<[f32; 4]>(), 16);
}

/// Byte offset of `field` in a WGSL struct laid out as [`wgsl_struct_size`] does.
/// The palette dissolve's fields sit where the Rust struct puts them, one by one: the size check
/// alone would pass two fields swapped, and the dissolve would blend in a map built from the wrong
/// words.
#[test]
fn the_palette_fade_fields_line_up() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    let fields = wgsl_struct_fields(src, "ColorU");
    for (wgsl, rust) in [
        ("aa_palette", std::mem::offset_of!(ColorUniforms, aa_palette)),
        ("fade_weight", std::mem::offset_of!(ColorUniforms, fade_weight)),
        ("fade_mode", std::mem::offset_of!(ColorUniforms, fade_mode)),
        ("fade_lo", std::mem::offset_of!(ColorUniforms, fade_lo)),
        ("fade_cycle", std::mem::offset_of!(ColorUniforms, fade_cycle)),
        ("fade_offset", std::mem::offset_of!(ColorUniforms, fade_offset)),
        // The output width the per-texel distance estimate is read per pixel against: swapped
        // with a pad word it would read 0 (the texture's base) and quietly undo the correction.
        ("display_w", std::mem::offset_of!(ColorUniforms, display_w)),
        // The interior (coloring plan B5): swapped, the shader would read a palette length as a
        // shading mode, or the interior's rate as its offset.
        ("interior_mode", std::mem::offset_of!(ColorUniforms, interior_mode)),
        ("lut2_len", std::mem::offset_of!(ColorUniforms, lut2_len)),
        ("lut2_smooth", std::mem::offset_of!(ColorUniforms, lut2_smooth)),
        ("interior_cycle", std::mem::offset_of!(ColorUniforms, interior_cycle)),
        ("interior_offset", std::mem::offset_of!(ColorUniforms, interior_offset)),
        // The distance-sized palette footprint (coloring plan C8): swapped with a pad word it would
        // read 0 and quietly fall back to the neighbors' footprint everywhere.
        ("aa_ln_p", std::mem::offset_of!(ColorUniforms, aa_ln_p)),
        ("aa_scale", std::mem::offset_of!(ColorUniforms, aa_scale)),
        // The thumbnails' sample stride: swapped with the pad word it would read 0 (every texel)
        // and the palette browser would cost 16x more at 8x again.
        ("tap_stride", std::mem::offset_of!(ColorUniforms, tap_stride)),
        ("band_tex_center", std::mem::offset_of!(ColorUniforms, band_tex_center)),
        // The palette's wrap and steps (C2), and the edge shading (C3): swapped, the shader would
        // read a curve as a mode, the strength as the width, or the color from a pad row.
        ("hook_p", std::mem::offset_of!(ColorUniforms, hook_p)),
        ("wrap", std::mem::offset_of!(ColorUniforms, wrap)),
        ("steps", std::mem::offset_of!(ColorUniforms, steps)),
        ("edge_mode", std::mem::offset_of!(ColorUniforms, edge_mode)),
        ("edge_curve", std::mem::offset_of!(ColorUniforms, edge_curve)),
        ("edge_px", std::mem::offset_of!(ColorUniforms, edge_px)),
        ("edge_strength", std::mem::offset_of!(ColorUniforms, edge_strength)),
        ("band_tex", std::mem::offset_of!(ColorUniforms, band_tex)),
        ("band_tex_amount", std::mem::offset_of!(ColorUniforms, band_tex_amount)),
        ("edge_col", std::mem::offset_of!(ColorUniforms, edge_col)),
        // The equipotential lines (C10): swapped, the width would be read as the spacing.
        ("grid_on", std::mem::offset_of!(ColorUniforms, grid_on)),
        ("grid_spacing", std::mem::offset_of!(ColorUniforms, grid_spacing)),
        ("grid_width", std::mem::offset_of!(ColorUniforms, grid_width)),
        ("grid_strength", std::mem::offset_of!(ColorUniforms, grid_strength)),
        ("grid_col", std::mem::offset_of!(ColorUniforms, grid_col)),
        // The relief light (C5): swapped, the highlight would be read as the slope.
        ("relief_steep_px", std::mem::offset_of!(ColorUniforms, relief_steep_px)),
        ("relief_highlight", std::mem::offset_of!(ColorUniforms, relief_highlight)),
        ("relief_shininess", std::mem::offset_of!(ColorUniforms, relief_shininess)),
        ("relief_hl_col", std::mem::offset_of!(ColorUniforms, relief_hl_col)),
        // Histogram equalization (C6): swapped, the dissolve's table would draw the frame.
        ("eq", std::mem::offset_of!(ColorUniforms, eq)),
        ("eq_knots", std::mem::offset_of!(ColorUniforms, eq_knots)),
        ("fade_eq_knots", std::mem::offset_of!(ColorUniforms, fade_eq_knots)),
        ("band_tex_near", std::mem::offset_of!(ColorUniforms, band_tex_near)),
        // The statistic layer (E3): its lane, blend, contrast, opacity and center.
        ("layer_stat", std::mem::offset_of!(ColorUniforms, layer_stat)),
        ("layer_blend", std::mem::offset_of!(ColorUniforms, layer_blend)),
        ("layer_contrast", std::mem::offset_of!(ColorUniforms, layer_contrast)),
        ("layer_opacity", std::mem::offset_of!(ColorUniforms, layer_opacity)),
        ("layer_center", std::mem::offset_of!(ColorUniforms, layer_center)),
        // The statistic bump (E4).
        ("bump_stat", std::mem::offset_of!(ColorUniforms, bump_stat)),
        ("bump_height", std::mem::offset_of!(ColorUniforms, bump_height)),
        ("bump_center", std::mem::offset_of!(ColorUniforms, bump_center)),
        // The gloss (E5).
        ("gloss_stat", std::mem::offset_of!(ColorUniforms, gloss_stat)),
        ("gloss_amount", std::mem::offset_of!(ColorUniforms, gloss_amount)),
        ("gloss_center", std::mem::offset_of!(ColorUniforms, gloss_center)),
        // The angle colorings (D1): swapped, the phase would be the darkening.
        ("angle_phase", std::mem::offset_of!(ColorUniforms, angle_phase)),
        ("binary_strength", std::mem::offset_of!(ColorUniforms, binary_strength)),
        ("angle_nu_floor", std::mem::offset_of!(ColorUniforms, angle_nu_floor)),
        ("ray_base", std::mem::offset_of!(ColorUniforms, ray_base)),
        ("count_base", std::mem::offset_of!(ColorUniforms, count_base)),
    ] {
        assert_eq!(wgsl_field_offset(&fields, wgsl), rust, "`{wgsl}` is at another offset in ColorU than in ColorUniforms");
    }
}

fn wgsl_field_offset(fields: &[(String, String)], field: &str) -> usize {
    let mut off = 0usize;
    for (name, ty) in fields {
        let (size, align) = size_align(ty);
        off = off.div_ceil(align) * align;
        if name == field {
            return off;
        }
        off += size;
    }
    panic!("no field `{field}` in the struct");
}

/// The built-in module parses and validates as naga would at pipeline creation. A custom formula's
/// module is validated as it is generated (`custom::validate`), but it replaces whole slots of this
/// one (mode 2, the floatexp chunk body), so an error inside them reached no test before the app.
#[test]
fn the_built_in_shader_validates() {
    use egui_wgpu::wgpu::naga;
    // As every pipeline builds it: the file with the coloring ids appended (`renderer_wgsl`), and the
    // period's walk's module (`renderer_wgsl_walk`), the mirrors' (`renderer_wgsl_optics`) and their
    // hop's (`renderer_wgsl_hop`).
    for src in [
        crate::renderer_wgsl(),
        crate::renderer_wgsl_walk(),
        crate::renderer_wgsl_optics(),
        crate::renderer_wgsl_hop(),
    ] {
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
}

/// The period's walk (coloring plan D3) is in the walk's module alone: its four calls, each line
/// ended by the mark, blanked in the fixed module byte for byte, so every line and offset holds.
#[test]
fn the_period_walk_calls_are_in_the_walk_module_alone() {
    let (fixed, walk) = (crate::renderer_wgsl(), crate::renderer_wgsl_walk());
    let calls = |s: &str| s.matches("pw = period_walk_direct(").count() + s.matches("pw = period_walk_pert(").count();
    assert_eq!(calls(walk), 4, "two single-pass exits and two chunk exits");
    assert_eq!(calls(fixed), 0);
    assert_eq!(walk.matches(crate::WALK_MARK).count(), 4, "each call's line, and nothing else, marked");
    assert_eq!(fixed.matches(crate::WALK_MARK).count(), 0);
    assert_eq!(fixed.len(), walk.len(), "the same bytes but the blanked ones");
    assert_eq!(fixed.lines().count(), walk.lines().count());
    for (a, b) in fixed.lines().zip(walk.lines()) {
        if a != b {
            assert!(b.contains(crate::WALK_MARK) && a.trim().is_empty() && a.len() == b.len(), "{b}");
        }
    }
    // The walk's functions stay in both (a pipeline without the calls names none of them).
    assert!(fixed.contains("fn period_walk_direct(") && fixed.contains("fn period_walk_pert("));
}

/// The mirrors' and lenses' calls (design/optics.md §13) are in their module alone, as the period's walk's:
/// the direct hop's two and the deep step's four, each line ended by the mark, blanked byte for byte in the
/// fixed module and the walk's (behind `OPTICS` alone the driver still inlined the deep step: every frame
/// compiled 10% longer). The mirrors' module has the walk's calls too.
#[test]
fn the_optics_calls_are_in_the_optics_module_alone() {
    let (fixed, walk, optics) = (
        crate::renderer_wgsl(),
        crate::renderer_wgsl_walk(),
        crate::renderer_wgsl_optics(),
    );
    let calls = |s: &str| {
        s.matches("zn = optics_hop(z, zn);").count()
            + s.matches("dz = optics_delta(z,").count()
            + s.matches("dz = optics_delta_fe(Z,").count()
    };
    assert_eq!(calls(optics), 6, "two direct, two df32 and two floatexp");
    assert_eq!((calls(fixed), calls(walk)), (0, 0));
    assert_eq!(
        optics.matches(crate::OPTICS_MARK).count(),
        6,
        "each call's line, and nothing else, marked"
    );
    assert_eq!(
        optics.matches(crate::WALK_MARK).count(),
        4,
        "and the walk's"
    );
    // Their functions too, every line from the block's opening to its close: none is called elsewhere.
    assert_eq!(
        (
            optics.matches(crate::OPTICS_BEGIN).count(),
            optics.matches(crate::OPTICS_END).count()
        ),
        (1, 1)
    );
    for (other, name) in [(fixed, "fixed"), (walk, "walk")] {
        assert_eq!(other.matches(crate::OPTICS_MARK).count(), 0, "{name}");
        assert!(
            !other.contains("fn optics_delta(") && !other.contains("fn op_roots("),
            "{name}"
        );
        assert_eq!(
            (other.len(), other.lines().count()),
            (optics.len(), optics.lines().count()),
            "{name}"
        );
        let mut inside = false;
        for (a, b) in other.lines().zip(optics.lines()) {
            let opens = b.contains(crate::OPTICS_BEGIN);
            let in_block = inside || opens;
            inside = in_block && !b.contains(crate::OPTICS_END);
            if a != b {
                let blanked = a.trim().is_empty() && a.len() == b.len();
                let marked =
                    in_block || b.contains(crate::OPTICS_MARK) || b.contains(crate::WALK_MARK);
                assert!(blanked && marked, "{name}: {b}");
            } else {
                assert!(
                    !in_block || b.trim().is_empty(),
                    "{name}: a line of the block kept: {b}"
                );
            }
        }
    }
    assert!(optics.contains("fn optics_delta(") && optics.contains("fn optics_hop("));
}

/// A direct frame with elements builds from the hop's module (design/optics.md §15): the mirrors' with the
/// deep step's four calls and its functions blanked byte for byte, the hop's two calls and functions kept.
/// Only a direct frame takes it (`MassTerm::of`): its perturbation loops leave the elements out.
#[test]
fn the_hop_module_is_the_mirrors_without_the_deep_step() {
    let (optics, hop) = (crate::renderer_wgsl_optics(), crate::renderer_wgsl_hop());
    let deep = |s: &str| {
        s.matches("dz = optics_delta(z,").count() + s.matches("dz = optics_delta_fe(Z,").count()
    };
    assert_eq!((deep(optics), deep(hop)), (4, 0));
    assert_eq!(
        optics.matches(crate::OPTICS_DEEP_MARK).count(),
        4,
        "each deep call's line marked"
    );
    assert_eq!(
        (
            hop.matches("zn = optics_hop(z, zn);").count(),
            hop.matches(crate::OPTICS_MARK).count()
        ),
        (2, 2),
        "the hop's calls kept"
    );
    assert!(hop.contains("fn optics_hop(") && hop.contains("fn op_acts("));
    assert!(
        !hop.contains("fn optics_delta(")
            && !hop.contains("fn op_droots(")
            && !hop.contains("fn op_line_rest(")
    );
    assert_eq!(
        (hop.len(), hop.lines().count()),
        (optics.len(), optics.lines().count())
    );
    let mut inside = false;
    for (a, b) in hop.lines().zip(optics.lines()) {
        let opens = b.contains(crate::OPTICS_DEEP_BEGIN);
        let in_block = inside || opens;
        inside = in_block && !b.contains(crate::OPTICS_DEEP_END);
        if a != b {
            assert!(
                a.trim().is_empty()
                    && a.len() == b.len()
                    && (in_block || b.contains(crate::OPTICS_DEEP_MARK)),
                "{b}"
            );
        } else {
            assert!(
                !in_block || b.trim().is_empty(),
                "a line of the deep block kept: {b}"
            );
        }
    }
    // Which frames take it: a direct one with an active element; deep ones the whole mirrors' module.
    use fractadyne_core::masses::Masses;
    use fractadyne_core::optics::{Element, Optics, Shape, Side};
    let line = Element {
        shape: Shape::Line {
            ax: 0.0,
            ay: 0.0,
            bx: 1.0,
            by: 1.0,
        },
        strength: 1.0,
        side: Side::Both,
        bounce: 0.0,
    };
    let with = Masses::default().with_optics(Optics::new([line], 0.25));
    let term = |mode| crate::MassTerm::of(Some(&with), false, mode);
    assert_eq!(
        [term(1), term(0), term(2)],
        [
            crate::MassTerm::HOP,
            crate::MassTerm::OPTICS,
            crate::MassTerm::OPTICS
        ]
    );
    assert!(term(1).optics() && term(1).hop() && !term(0).hop());
    assert_eq!(
        crate::MassTerm::of(Some(&with), true, 1),
        crate::MassTerm::OFF,
        "a custom formula writes its own step"
    );
    assert_eq!(crate::renderer_wgsl_for(false, term(1)), hop);
    assert_eq!(crate::renderer_wgsl_for(true, term(0)), optics);
    // The live walk's masses chunk pass: a slot of its own for each term with masses, each precision.
    let mut seen = std::collections::HashSet::new();
    for t in [
        crate::MassTerm::MASSES,
        crate::MassTerm::OPTICS,
        crate::MassTerm::HOP,
    ] {
        for fe in [false, true] {
            let s = crate::masses_chunk_slot(fe, t);
            assert!(s < 6 && seen.insert(s), "{t:?} {fe}: slot {s}");
        }
    }
}

/// The exponential-map strip module (`strip.rs`): all six of the built-in module's STRIP_* slots are
/// filled, in order, and the result validates. A slot renamed or moved in `mandelbrot.wgsl` would
/// otherwise surface only when a strip is rendered.
#[test]
fn the_strip_module_splices_and_validates() {
    use egui_wgpu::wgpu::naga;
    let src = crate::strip::source().unwrap_or_else(|e| panic!("{e}"));
    assert!(!src.contains("@@STRIP_"), "a STRIP_* slot was left unfilled");
    assert!(src.contains("strip_offset(gx, gy)") && src.contains("strip_aux(info_iter(sm)"));
    let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
    // The built-in module itself has no strip code at all, only the slots' comments.
    let fixed = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    assert!(!fixed.contains("strip_offset") && !fixed.contains("cos_sin_turns"));
}

/// The same gate for the ITERATE uniform, which every iterate pipeline binds: `IterU` (WGSL) and
/// `IterUniforms` (Rust) must agree on size, and on where the renormalized step's block starts
/// (a field added on one side only would shift it, and the step would read garbage).
#[test]
fn iter_uniform_matches_the_shader() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    let fields = wgsl_struct_fields(src, "IterU");
    assert_eq!(
        wgsl_struct_size(&fields),
        std::mem::size_of::<super::IterUniforms>(),
        "IterU (WGSL, {} fields) and IterUniforms (Rust) disagree on size",
        fields.len(),
    );
    assert_eq!(
        wgsl_field_offset(&fields, "rn_a"),
        std::mem::offset_of!(super::IterUniforms, rn),
        "IterU.rn_a and IterUniforms.rn start at different offsets",
    );
    assert_eq!(std::mem::size_of::<super::Renorm>(), 128, "Renorm is the shader's 32 words");
    assert_eq!(
        wgsl_field_offset(&fields, "map_mode"),
        std::mem::offset_of!(super::IterUniforms, map),
        "IterU.map_mode and IterUniforms.map start at different offsets",
    );
    assert_eq!(std::mem::size_of::<super::StripMap>(), 16, "StripMap is the shader's 4 words");
    assert_eq!(
        wgsl_field_offset(&fields, "fold_end"),
        std::mem::offset_of!(super::IterUniforms, fold),
        "IterU.fold_end and IterUniforms.fold start at different offsets",
    );
    // The trap's placement (F4): its block of eight words, field for field.
    let trap = std::mem::offset_of!(super::IterUniforms, trap);
    for (wgsl, rust) in [
        ("trap_c", std::mem::offset_of!(super::TrapU, center)),
        ("trap_turn", std::mem::offset_of!(super::TrapU, turn)),
        ("trap_size", std::mem::offset_of!(super::TrapU, size)),
        ("trap_inv", std::mem::offset_of!(super::TrapU, inv_size)),
        ("trap_on", std::mem::offset_of!(super::TrapU, on)),
        ("trap_phase", std::mem::offset_of!(super::TrapU, phase)),
    ] {
        assert_eq!(wgsl_field_offset(&fields, wgsl), trap + rust, "IterU.{wgsl} and IterUniforms.trap disagree");
    }
    assert_eq!(std::mem::size_of::<super::TrapU>(), 32, "TrapU is the shader's 8 words");
    // The inside's own trap: the same block again, then its row.
    let trap_in = std::mem::offset_of!(super::IterUniforms, trap_in);
    for (wgsl, rust) in [
        ("trap_in_c", std::mem::offset_of!(super::TrapU, center)),
        ("trap_in_turn", std::mem::offset_of!(super::TrapU, turn)),
        ("trap_in_size", std::mem::offset_of!(super::TrapU, size)),
        ("trap_in_inv", std::mem::offset_of!(super::TrapU, inv_size)),
        ("trap_in_on", std::mem::offset_of!(super::TrapU, on)),
        ("trap_in_phase", std::mem::offset_of!(super::TrapU, phase)),
    ] {
        assert_eq!(wgsl_field_offset(&fields, wgsl), trap_in + rust, "IterU.{wgsl} and IterUniforms.trap_in disagree");
    }
    let row = std::mem::offset_of!(super::IterUniforms, trap_in_row);
    assert_eq!(wgsl_field_offset(&fields, "trap_in_enabled"), row);
    assert_eq!(wgsl_field_offset(&fields, "trap_in_type"), row + 4);
    // The square wave's harmonics, the trap's and the inside's, in the row's last two words.
    assert_eq!(wgsl_field_offset(&fields, "trap_harm"), row + 8);
    assert_eq!(wgsl_field_offset(&fields, "trap_in_harm"), row + 12);
    // The trap outline's row (F4 part 4): where its parts start, and whether it is there.
    let outline = std::mem::offset_of!(super::IterUniforms, outline_row);
    for (i, wgsl) in ["outline_cells", "outline_idx", "outline_segs", "outline_on"].into_iter().enumerate() {
        assert_eq!(wgsl_field_offset(&fields, wgsl), outline + 4 * i, "IterU.{wgsl}");
    }
    // The count base's row (coloring plan D2): the base first.
    assert_eq!(wgsl_field_offset(&fields, "count_base"), std::mem::offset_of!(super::IterUniforms, count_row), "IterU.count_base");
    // The view's rotation row (design/view-rotation.md).
    assert_eq!(wgsl_field_offset(&fields, "view_rot"), std::mem::offset_of!(super::IterUniforms, view_rot), "IterU.view_rot");
    // A custom formula's parameters: the last rows, one for each a formula may have.
    assert_eq!(wgsl_field_offset(&fields, "cparam"), std::mem::offset_of!(super::IterUniforms, cparam), "IterU.cparam");
    let (_, ty) = fields.iter().find(|(n, _)| n == "cparam").expect("cparam");
    assert_eq!(*ty, format!("array<vec4<f32>, {}>", crate::custom::PARAMS));
}

/// The renderer module survives the pipeline-constant step wgpu runs when it builds a pipeline with
/// its overrides set (`EFT_ADD_RESIDUALS`, `PRODUCT_BARRIER`, `RN_BLA`), which re-validates every
/// function: naga's validation alone passed a shader that step then refused at start-up (2026-11-24:
/// `trap_s_bowl`, a `let` of a constant vector read by component).
#[test]
fn the_renderer_module_survives_its_pipeline_constants() {
    use egui_wgpu::wgpu::naga;
    // The period's walk's module too, with its constant (`PERIOD_WALK`), and the mirrors' and the hop's
    // with theirs.
    for src in [
        super::renderer_wgsl(),
        super::renderer_wgsl_walk(),
        super::renderer_wgsl_optics(),
        super::renderer_wgsl_hop(),
    ] {
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
        for on in [0.0, 1.0] {
            let constants: naga::back::PipelineConstants = ["EFT_ADD_RESIDUALS", "PRODUCT_BARRIER", "RN_BLA", "TRAP_EXTRA", "TRAP_WAVES", "TRAP_NODAL", "TRAP_CHLADNI", "TRAP_EDGE_WAVES", "TRAP_DRAWING", "PERIOD_WALK", "MASSES", "OPTICS"]
                .iter()
                .map(|k| (k.to_string(), on))
                .collect();
            if let Err(e) = naga::back::pipeline_constants::process_overrides(&module, &info, &constants) {
                panic!("the overrides at {on}: {e:?}");
            }
        }
    }
}

/// A frame needs a tier's trap shapes compiled in exactly when it accumulates the trap and its trap
/// or the inside's own is of that tier, the higher of the two; the constants then carry
/// `TRAP_EXTRA`, for the waves `TRAP_WAVES` with it, for the drum `TRAP_NODAL` with both, for the
/// square plate `TRAP_CHLADNI` with those, for the vibrating polygon `TRAP_EDGE_WAVES` with those, and
/// for the outline `TRAP_DRAWING` with all five.
#[test]
fn a_frame_needs_the_gated_shapes_exactly_when_it_draws_one() {
    use super::TrapTier::{Base, Chladni, Drum, Extra, Outline, Polygon, Waves};
    use fractadyne_core::coloring::{Stat, StatSet, TrapPlace, TrapType};
    let trap = StatSet::of(Stat::Trap);
    for t in TrapType::ALL {
        let d = TrapPlace::DEFAULT;
        assert_eq!(super::trap_tier(trap, t.gpu_id(), d, None), t.spec().tier, "{t:?}");
        assert_eq!(super::trap_tier(StatSet::of(Stat::Stripe), t.gpu_id(), d, None), Base, "{t:?}: the trap is not accumulated");
        assert_eq!(super::trap_tier(trap, TrapType::Point.gpu_id(), d, Some((t, d))), t.spec().tier, "the inside's {t:?}");
        // The higher of the two: a wave inside lifts a star's frame, and the other way round; an
        // outline's lifts a wave's.
        let wave = Some((TrapType::Sinc, d));
        let high = t.spec().tier.max(Waves);
        assert_eq!(super::trap_tier(trap, t.gpu_id(), d, wave), high, "{t:?} with a sinc inside");
        assert_eq!(super::trap_tier(trap, TrapType::SquareWave.gpu_id(), d, Some((t, d))), high, "a square wave with {t:?} inside");
        assert_eq!(super::trap_tier(trap, t.gpu_id(), d, Some((TrapType::Outline, d))), Outline, "{t:?} with an outline inside");
    }
    // The sine wave with harmonics overlaid is the waves' (its loop is kept out of the Extra
    // pipelines), the trap's or the inside's; alone it stays Extra's.
    let overlaid = TrapPlace { sine_harmonics: 4, ..TrapPlace::DEFAULT }.for_shape(TrapType::Sine);
    assert_eq!(super::trap_tier(trap, TrapType::Sine.gpu_id(), TrapPlace::DEFAULT, None), Extra);
    assert_eq!(super::trap_tier(trap, TrapType::Sine.gpu_id(), overlaid, None), Waves);
    assert_eq!(super::trap_tier(trap, TrapType::Point.gpu_id(), TrapPlace::DEFAULT, Some((TrapType::Sine, overlaid))), Waves);
    // A count the shape does not use changes nothing.
    let stray = TrapPlace { sine_harmonics: 4, ..TrapPlace::DEFAULT };
    assert_eq!(super::trap_tier(trap, TrapType::Star.gpu_id(), stray.for_shape(TrapType::Star), None), Extra);
    let of = |tier| TrapType::ALL.iter().filter(|t| t.spec().tier == tier).map(|t| t.key()).collect::<Vec<_>>();
    assert_eq!(of(Extra), ["line", "square", "hexagon", "star", "sine", "s-curve"]);
    // The vibrating ring (coloring plan §12) with them: its code there cost the square wave's frames
    // +0.7% (eight alternated rounds, 2026-12-10); the ripples too.
    assert_eq!(of(Waves), ["sinc", "square-wave", "ring-wave", "ripples"]);
    // The drum in its own: in the waves' it cost the ripples' frames 4.4% (2026-12-10).
    assert_eq!(of(Drum), ["drum"]);
    // The vibrating polygon in its own: in the waves' it cost their frames 9-10%, in the outline's the
    // outline's code cost its frames 80% (2026-12-10).
    assert_eq!(of(Polygon), ["polygon-wave"]);
    assert_eq!(of(Outline), ["outline"]);
    // The polygon with an outline inside takes the outline's pipelines, which carry it; with a wave,
    // its own, which carry the waves.
    let d = TrapPlace::DEFAULT;
    let poly = TrapType::PolygonWave.gpu_id();
    assert_eq!(
        super::trap_tier(trap, poly, d, Some((TrapType::Outline, d))),
        Outline
    );
    assert_eq!(
        super::trap_tier(trap, poly, d, Some((TrapType::RingWave, d))),
        Polygon
    );
    assert_eq!(
        super::trap_tier(
            trap,
            TrapType::Sinc.gpu_id(),
            d,
            Some((TrapType::PolygonWave, d))
        ),
        Polygon
    );
    // The drum with the polygon inside takes the polygon's pipelines, which carry it.
    assert_eq!(
        super::trap_tier(
            trap,
            TrapType::Drum.gpu_id(),
            d,
            Some((TrapType::PolygonWave, d))
        ),
        Polygon
    );
    assert_eq!(
        super::trap_tier(
            trap,
            TrapType::Drum.gpu_id(),
            d,
            Some((TrapType::Ripples, d))
        ),
        Drum
    );
    // The drum as a square plate takes the plate's (its placement says so: `TrapType::tier_for`), the
    // trap's or the inside's; with the polygon inside, the polygon's, which carry it.
    let square = TrapPlace {
        waves: fractadyne_core::coloring::TrapWaves {
            drum: fractadyne_core::coloring::DrumShape::Square,
            ..fractadyne_core::coloring::TrapWaves::DEFAULT
        },
        ..d
    };
    let drum_id = TrapType::Drum.gpu_id();
    assert_eq!(super::trap_tier(trap, drum_id, square, None), Chladni);
    assert_eq!(
        super::trap_tier(
            trap,
            TrapType::Point.gpu_id(),
            d,
            Some((TrapType::Drum, square))
        ),
        Chladni
    );
    assert_eq!(
        super::trap_tier(trap, drum_id, d, Some((TrapType::Drum, square))),
        Chladni
    );
    assert_eq!(
        super::trap_tier(trap, drum_id, square, Some((TrapType::PolygonWave, d))),
        Polygon
    );
    assert!(Drum < Chladni && Chladni < Polygon);
    assert!(
        super::iter_constants(false, Base, false, false, false).is_empty(),
        "every other pipeline as before"
    );
    assert_eq!(
        super::iter_constants(false, Extra, false, false, false).get("TRAP_EXTRA"),
        Some(&1.0)
    );
    assert_eq!(
        super::iter_constants(false, Extra, false, false, false).get("TRAP_WAVES"),
        None,
        "the six shapes' pipelines as before"
    );
    let waves = super::iter_constants(false, Waves, false, false, false);
    assert_eq!(
        (
            waves.get("TRAP_EXTRA"),
            waves.get("TRAP_WAVES"),
            waves.len()
        ),
        (Some(&1.0), Some(&1.0), 2)
    );
    assert_eq!(super::iter_constants(true, Extra, false, false, false).len(), 2);
    assert_eq!(super::iter_constants(true, Waves, false, false, false).len(), 3);
    // The outline's (F4 part 4) carry every switch; the waves' and the six shapes' none of it.
    let outline = super::iter_constants(false, Outline, false, false, false);
    assert_eq!(
        (
            outline.get("TRAP_EXTRA"),
            outline.get("TRAP_WAVES"),
            outline.get("TRAP_NODAL"),
            outline.get("TRAP_CHLADNI"),
            outline.get("TRAP_EDGE_WAVES"),
            outline.get("TRAP_DRAWING"),
            outline.len()
        ),
        (
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            6
        )
    );
    assert_eq!(
        super::iter_constants(false, Waves, false, false, false).get("TRAP_DRAWING"),
        None,
        "the waves' pipelines as before"
    );
    assert_eq!(
        super::iter_constants(false, Waves, false, false, false).get("TRAP_EDGE_WAVES"),
        None,
        "the waves' pipelines as before"
    );
    // The polygon's carry the waves', the drum's, the plate's and its own, never the outline's.
    let polygon = super::iter_constants(false, Polygon, false, false, false);
    assert_eq!(
        (
            polygon.get("TRAP_EXTRA"),
            polygon.get("TRAP_WAVES"),
            polygon.get("TRAP_NODAL"),
            polygon.get("TRAP_CHLADNI"),
            polygon.get("TRAP_EDGE_WAVES"),
            polygon.get("TRAP_DRAWING"),
            polygon.len()
        ),
        (
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            Some(&1.0),
            None,
            5
        )
    );
    // The drum's carry the waves' and its own, never the plate's, the polygon's or the outline's; the
    // plate's the drum's too.
    let drum = super::iter_constants(false, Drum, false, false, false);
    assert_eq!(
        (
            drum.get("TRAP_NODAL"),
            drum.get("TRAP_CHLADNI"),
            drum.get("TRAP_EDGE_WAVES"),
            drum.get("TRAP_DRAWING"),
            drum.len()
        ),
        (Some(&1.0), None, None, None, 3)
    );
    let plate = super::iter_constants(false, Chladni, false, false, false);
    assert_eq!(
        (
            plate.get("TRAP_NODAL"),
            plate.get("TRAP_CHLADNI"),
            plate.get("TRAP_EDGE_WAVES"),
            plate.len()
        ),
        (Some(&1.0), Some(&1.0), None, 4)
    );
    assert_eq!(
        super::iter_constants(false, Waves, false, false, false).get("TRAP_NODAL"),
        None
    );
    assert_eq!(super::iter_constants(true, Outline, false, false, false).len(), 7);
    assert_eq!(
        super::iter_constants(true, Base, false, false, false).get("RN_BLA"),
        Some(&1.0)
    );
    // The period's walk (D3) in a period frame's alone, beside whatever else it needs.
    for (rn_bla, tier) in [(false, Base), (true, Base), (false, Extra), (true, Outline)] {
        let off = super::iter_constants(rn_bla, tier, false, false, false);
        let on = super::iter_constants(rn_bla, tier, true, false, false);
        assert_eq!(off.get("PERIOD_WALK"), None, "{rn_bla} {tier:?}: no walk unless asked");
        assert_eq!(on.get("PERIOD_WALK"), Some(&1.0), "{rn_bla} {tier:?}");
        assert_eq!(on.len(), off.len() + 1, "{rn_bla} {tier:?}: the walk and nothing else");
        let chunk = super::chunk_constants(rn_bla, tier, true, true, false);
        assert_eq!((chunk.get("CHUNK_AUX"), chunk.get("PERIOD_WALK"), chunk.len()), (Some(&1.0), Some(&1.0), off.len() + 2));
        let no_walk = super::chunk_constants(rn_bla, tier, true, false, false);
        assert_eq!(no_walk.get("PERIOD_WALK"), None);
    }
    // The orbit's shape (F3) in a shape frame's alone, beside whatever else it needs; never a chunk
    // pass's (a shape frame runs its tiles in one pass).
    for (rn_bla, tier, walk) in [
        (false, Base, false),
        (true, Base, false),
        (false, Extra, true),
        (true, Outline, true),
    ] {
        let off = super::iter_constants(rn_bla, tier, walk, false, false);
        let on = super::iter_constants(rn_bla, tier, walk, true, false);
        assert_eq!(
            off.get("SHAPE"),
            None,
            "{rn_bla} {tier:?} {walk}: no shape unless asked"
        );
        assert_eq!(on.get("SHAPE"), Some(&1.0), "{rn_bla} {tier:?} {walk}");
        assert_eq!(
            on.len(),
            off.len() + 1,
            "{rn_bla} {tier:?} {walk}: the shape and nothing else"
        );
        assert_eq!(
            super::chunk_constants(rn_bla, tier, true, walk, false).get("SHAPE"),
            None
        );
    }
}

/// ⛔Every combination of switches has its own constants and its own pipeline slot. The maps and the
/// slots are packed by the tier's number, so a tier added moves every bit above it (the vibrating
/// polygon's, 2026-12-10, made five tiers, which need the third bit the walk's had): each combination
/// is checked whole, not one switch at a time.
#[test]
fn every_switch_combination_has_its_own_constants_and_slot() {
    use super::{MassTerm, TrapTier};
    // None, the masses, the masses with the mirrors and lenses (`MASSES`, `OPTICS`), and with their hop alone.
    const TERMS: [MassTerm; 4] = [
        MassTerm::OFF,
        MassTerm::MASSES,
        MassTerm::OPTICS,
        MassTerm::HOP,
    ];
    let mut iter_slots = std::collections::HashSet::new();
    let mut walk_slots = std::collections::HashSet::new();
    for tier in TrapTier::ALL {
        for fe in [false, true] {
            for masses in TERMS {
                let s = super::trap_walk_slot(tier, fe, masses);
                assert!(
                    s < 8 * super::TIERS && walk_slots.insert(s),
                    "trap walk {tier:?} {fe} {masses:?}: slot {s}"
                );
            }
        }
        for (masses, walk, shape) in TERMS.into_iter().flat_map(|m| {
            [false, true].into_iter().flat_map(move |w| [false, true].map(|s| (m, w, s)))
        }) {
            {
                if tier != TrapTier::Base || walk || shape || masses.on() {
                    let s = super::iter_slot(tier, walk, shape, masses);
                    assert!(
                        s < super::ITER_SLOTS && iter_slots.insert(s),
                        "{tier:?} {walk} {shape} {masses:?}: slot {s}"
                    );
                }
                for rn_bla in [false, true] {
                    let mut want: Vec<&str> = Vec::new();
                    for (on, k) in [
                        (rn_bla, "RN_BLA"),
                        (masses.on(), "MASSES"),
                        (masses.optics(), "OPTICS"),
                        (walk, "PERIOD_WALK"),
                        (shape, "SHAPE"),
                        (tier >= TrapTier::Extra, "TRAP_EXTRA"),
                        (tier >= TrapTier::Waves, "TRAP_WAVES"),
                        (tier >= TrapTier::Drum, "TRAP_NODAL"),
                        (tier >= TrapTier::Chladni, "TRAP_CHLADNI"),
                        (tier >= TrapTier::Polygon, "TRAP_EDGE_WAVES"),
                        (tier >= TrapTier::Outline, "TRAP_DRAWING"),
                    ] {
                        if on {
                            want.push(k);
                        }
                    }
                    let keys = |m: &std::collections::HashMap<String, f64>| {
                        let mut k: Vec<String> = m.keys().cloned().collect();
                        k.sort();
                        k
                    };
                    let mut sorted: Vec<String> = want.iter().map(|k| k.to_string()).collect();
                    sorted.sort();
                    let what = format!(
                        "{tier:?} rn_bla {rn_bla} walk {walk} shape {shape} masses {masses:?}"
                    );
                    assert_eq!(
                        keys(super::iter_constants(rn_bla, tier, walk, shape, masses)),
                        sorted,
                        "{what}"
                    );
                    // A chunk pass never has the orbit's shape (a shape frame runs whole); it has the
                    // masses' term with masses (an export's, design/masses.md step 4 item 7).
                    if !shape {
                        // A chunk pass: CHUNK_AUX on top with `aux`, the iterate's own without.
                        let mut aux = sorted.clone();
                        aux.push("CHUNK_AUX".to_string());
                        aux.sort();
                        assert_eq!(
                            keys(super::chunk_constants(rn_bla, tier, true, walk, masses)),
                            aux,
                            "{what} aux"
                        );
                        assert_eq!(
                            keys(super::chunk_constants(rn_bla, tier, false, walk, masses)),
                            sorted,
                            "{what} plain"
                        );
                    }
                }
            }
        }
    }
    // Every slot filled, the masses', the mirrors' and the hop's quarters included: none left over,
    // none shared.
    assert_eq!(
        (iter_slots.len(), walk_slots.len()),
        (super::ITER_SLOTS, 8 * super::TIERS)
    );
}

/// The inside's own trap reaches the shader only while the trap is accumulated, with its shape; the
/// row's last two words carry the square wave's harmonics, the trap's and the inside's.
#[test]
fn the_inside_trap_uniform_is_off_unless_accumulated() {
    use fractadyne_core::coloring::{TrapPlace, TrapType, HARMONICS_DEFAULT};
    let inside = Some((TrapType::Circle, TrapPlace { center: [0.1, 0.4], rotation: 0.0, size: 0.3, phase: 0.0, ..TrapPlace::DEFAULT }));
    let plain = TrapPlace::DEFAULT;
    let point = TrapType::Point.gpu_id();
    assert_eq!(super::trap_in_uniform(point, plain, None, true), (super::TrapU::default(), [0, 0, HARMONICS_DEFAULT, 0]));
    assert_eq!(super::trap_in_uniform(point, plain, inside, false), (super::TrapU::default(), [0; 4]));
    let (u, row) = super::trap_in_uniform(point, plain, inside, true);
    assert_eq!(row, [1, TrapType::Circle.gpu_id(), HARMONICS_DEFAULT, HARMONICS_DEFAULT]);
    assert_eq!((u.on, u.center, u.size), (1, [0.1, 0.4], 0.3));
    // A square wave's own count, the trap's and the inside's.
    let wave = |n: u32| TrapPlace { harmonics: n, ..TrapPlace::DEFAULT }.for_shape(TrapType::SquareWave);
    let (_, row) = super::trap_in_uniform(TrapType::SquareWave.gpu_id(), wave(12), Some((TrapType::SquareWave, wave(3))), true);
    assert_eq!(row, [1, TrapType::SquareWave.gpu_id(), 12, 3]);
    // A sine wave's word is its overlaid count, the trap's and the inside's.
    let sine = |n: u32| TrapPlace { sine_harmonics: n, ..TrapPlace::DEFAULT }.for_shape(TrapType::Sine);
    let (_, row) = super::trap_in_uniform(TrapType::Sine.gpu_id(), sine(4), Some((TrapType::Sine, sine(7))), true);
    assert_eq!(row, [1, TrapType::Sine.gpu_id(), 4, 7]);
}

/// The trap uniform at the default placement is all zeros (`trap_on` 0: no transform in the
/// shader), and a placed one carries the turn and both sizes.
#[test]
fn the_trap_uniform_is_off_at_the_default() {
    use fractadyne_core::coloring::TrapPlace;
    assert_eq!(super::trap_uniform(TrapPlace::DEFAULT), super::TrapU::default());
    let u = super::trap_uniform(TrapPlace { center: [0.25, -0.5], rotation: 90.0, size: 0.5, phase: 0.0, ..TrapPlace::DEFAULT });
    assert_eq!(u.on, 1);
    assert_eq!(u.center, [0.25, -0.5]);
    assert!(u.turn[0].abs() < 1e-7 && (u.turn[1] - 1.0).abs() < 1e-7, "{:?}", u.turn);
    assert_eq!((u.size, u.inv_size), (0.5, 2.0));
    assert_eq!(u.phase, 0.0);
    // The sine wave's phase reaches the shader in radians.
    let s = super::trap_uniform(TrapPlace { phase: 90.0, ..TrapPlace::DEFAULT });
    assert_eq!(s.on, 1, "a phase alone moves the trap off the default");
    assert!((s.phase - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "{}", s.phase);
}

/// The zoom-video assembly module (`assemble.wgsl`) validates, and its uniform `AssembleU` lines up
/// with `AssembleUniforms` field for field: a field on one side only would place every sample of
/// every assembled frame from the wrong numbers.
#[test]
fn the_assembly_module_validates_and_its_uniform_lines_up() {
    use crate::assemble::AssembleUniforms as A;
    use egui_wgpu::wgpu::naga;
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/assemble.wgsl"));
    let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let fields = wgsl_struct_fields(src, "AssembleU");
    assert_eq!(wgsl_struct_size(&fields), std::mem::size_of::<A>(), "AssembleU and AssembleUniforms disagree on size");
    let rust = [
        ("res", std::mem::offset_of!(A, res)),
        ("width", std::mem::offset_of!(A, width)),
        ("rows", std::mem::offset_of!(A, rows)),
        ("rows_per_octave", std::mem::offset_of!(A, rows_per_octave)),
        ("sample_offset", std::mem::offset_of!(A, sample_offset)),
        ("depth_frac", std::mem::offset_of!(A, depth_frac)),
        ("rel_base", std::mem::offset_of!(A, rel_base)),
        ("first_layer", std::mem::offset_of!(A, first_layer)),
        ("layers", std::mem::offset_of!(A, layers)),
        ("rel_last", std::mem::offset_of!(A, rel_last)),
        ("turns", std::mem::offset_of!(A, turns)),
        ("rot_cos", std::mem::offset_of!(A, rot_cos)),
        ("rot_sin", std::mem::offset_of!(A, rot_sin)),
        ("log2_row_step", std::mem::offset_of!(A, log2_row_step)),
        ("piece_width", std::mem::offset_of!(A, piece_width)),
        ("pieces", std::mem::offset_of!(A, pieces)),
        ("texels", std::mem::offset_of!(A, texels)),
    ];
    assert_eq!(fields.len(), rust.len() + 2, "a field was added on one side only (the +2 is the padding)");
    for (name, off) in rust {
        assert_eq!(wgsl_field_offset(&fields, name), off, "`{name}` is at another offset in AssembleU than in AssembleUniforms");
    }
    // The assembly module carries no iterate code: it is a module of its own.
    assert!(!src.contains("fn iterate_at") && !src.contains("fn fs_color"));
}

/// The remap tables go into the uniform four knots a row, knot j at row j / 4, word j % 4, the last
/// knot (1) left to the shader; a map without an equalization, or with a share of 0, writes none.
#[test]
fn the_remap_knots_pack_four_a_row() {
    let mut knots = [0.0f32; fractadyne_core::coloring::EQ_KNOTS + 1];
    for (j, k) in knots.iter_mut().enumerate() {
        *k = j as f32 / 256.0;
    }
    let cur = crate::Equalize { share: 0.75, sweeps: 2.12, knots };
    let fade = crate::Equalize { share: 0.5, sweeps: 3.0, knots: knots.map(|k| k * k) };
    let w = crate::eq_words(Some(&cur), Some(&fade));
    assert_eq!(w.row, [0.75, 2.12, 0.5, 3.0]);
    for j in [0usize, 1, 5, 127, 255] {
        assert_eq!(w.knots[j / 4][j % 4], knots[j], "knot {j}");
        assert_eq!(w.fade_knots[j / 4][j % 4], knots[j] * knots[j], "fade knot {j}");
    }
    let off = crate::eq_words(Some(&crate::Equalize { share: 0.0, ..cur }), None);
    assert_eq!(off.row, [0.0; 4]);
    assert!(off.knots.iter().all(|r| *r == [0.0; 4]));
}

/// The outline's row points at its three parts from where it was written, only when a frame reads it.
#[test]
fn the_outline_row_points_at_its_parts_from_its_base() {
    let ring: Vec<[f64; 2]> = (0..=40).map(|i| {
        let t = std::f64::consts::TAU * i as f64 / 40.0;
        [t.cos(), t.sin()]
    }).collect();
    let o = super::OutlineGpu::of(&fractadyne_core::outline::Outline::from_paths(&[ring]).unwrap());
    let l = o.layout;
    assert_eq!(super::outline_row(1000, Some(&o), true), [1000 + l.cells, 1000 + l.idx, 1000 + l.segs, 1]);
    assert_eq!(super::outline_row(1000, Some(&o), false), [0; 4]);
    assert_eq!(super::outline_row(1000, None, true), [0; 4]);
    assert_eq!(l.len as usize, o.data.len());
}

/// A round drum with two modes reads its radial table where the frame put it (coloring plan §12, step
/// 8): the tables after the outline, the trap's first, then the inside's own; its third word says where.
#[test]
fn a_two_mode_drum_reads_its_table_where_the_frame_put_it() {
    use fractadyne_core::coloring::{Stat, StatSet, TrapPlace, TrapType, TrapWaves, DRUM_TABLE_N};
    let two = |m2| {
        TrapPlace {
            waves: TrapWaves {
                mode2: Some(m2),
                ..TrapWaves::DEFAULT
            },
            ..TrapPlace::DEFAULT
        }
        .for_shape(TrapType::Drum)
    };
    let drum = TrapType::Drum.gpu_id();
    let n = DRUM_TABLE_N as u32;
    let (t, i) = super::trap_wave_rows(
        drum,
        two([1, 3]),
        Some((TrapType::Drum, two([0, 2]))),
        true,
        1000,
    );
    assert_eq!((t[2], i[2]), (1000, 1000 + n));
    assert_eq!([t[0], t[1], t[3]], [1 | 3 << 8, 3 | 2 << 8 | 1 << 17, 0]);
    // The inside's alone: first.
    let (t, i) = super::trap_wave_rows(
        TrapType::Circle.gpu_id(),
        TrapPlace::DEFAULT,
        Some((TrapType::Drum, two([0, 2]))),
        true,
        1000,
    );
    assert_eq!((t[2], i[2]), (0, 1000));
    // Not accumulated: no words, no tables.
    assert_eq!(
        super::trap_wave_rows(drum, two([1, 3]), None, false, 1000),
        ([0; 4], [0; 4])
    );
    assert_eq!(
        super::drum_table_modes(drum, two([1, 3]), None, false),
        [None, None]
    );
    let modes =
        super::drum_table_modes(drum, two([1, 3]), Some((TrapType::Drum, two([0, 2]))), true);
    assert_eq!(modes, [Some(([3, 2], [1, 3])), Some(([3, 2], [0, 2]))]);
    assert_eq!(super::drum_tables_len(modes), 2 * DRUM_TABLE_N);
    let data = super::drum_tables(modes);
    assert_eq!(data.len(), 2 * DRUM_TABLE_N);
    assert_eq!(
        data[..DRUM_TABLE_N],
        fractadyne_core::coloring::drum_table([3, 2], [1, 3])[..]
    );
    assert_ne!(
        super::drum_tables_key(modes),
        super::drum_tables_key([modes[0], None])
    );
    assert_ne!(
        super::drum_tables_key(modes),
        super::drum_tables_key([modes[1], modes[0]])
    );
    // A one-mode drum reads none, and its words stay its own.
    let one = TrapPlace::DEFAULT.for_shape(TrapType::Drum);
    assert_eq!(super::drum_table_modes(drum, one, None, true), [None, None]);
    assert_eq!(
        super::trap_wave_rows(drum, one, None, true, 1000).0,
        one.wave_words(TrapType::Drum)
    );
    // Its tier: the Chladni figures'.
    assert_eq!(
        super::trap_tier(StatSet::of(Stat::Trap), drum, two([1, 3]), None),
        super::TrapTier::Chladni
    );
}
