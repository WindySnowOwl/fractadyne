//! `--assemble DIR` (`design/zoom-video.md` §6, phase E2): a zoom video, or single frames of one,
//! assembled from the exponential-map strips `--render-expmap DIR` rendered, on the GPU
//! ([`fractadyne_gpu::Assembler`]) and colored with the app's own coloring.
//!
//! A frame at magnification `2^L` takes, for each of its samples, the nearest texel of the strip
//! its radius falls in, and the app's color pass colors the result as it colors a render. The
//! strips are read from DIR a few ahead of the frames that need them, and a window of them stays on
//! the GPU; the frames go straight to ffmpeg ([`crate::video_pipe`]) or, with `--assemble-at`, to
//! PNGs.
//!
//! Fractadyne's own strips only (the zoomasm format is for zoomasm), and the colorings that read
//! no per-orbit statistics: smooth, distance, relief and glow, not stripe, TIA or trap.

use crate::expmap_render::{manifest_convention, strip_file, StripFormat, MANIFEST};
use fractadyne_core::{expmap_rows, ExpMap, StripRows, Viewport};
use fractadyne_gpu::{Assembler, FramePlacement, StripShape};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

/// The `--assemble-*` options as given.
#[derive(Clone, Debug, Default)]
pub(crate) struct AssembleCli {
    /// `--assemble-at L[,L...]`: single frames at these log2 magnifications, as PNGs.
    pub(crate) at: Vec<f64>,
    /// `--assemble-fps N` (default 30).
    pub(crate) fps: Option<f64>,
    /// `--assemble-speed X`: octaves of zoom a second (default 1).
    pub(crate) speed: Option<f64>,
    /// `--assemble-ss N`: samples a pixel along each axis (default: the strips' oversampling).
    pub(crate) ss: Option<u32>,
    /// `--keep-strips DIR` (with `--render-zoom-video`): write the strips there too.
    pub(crate) keep: Option<PathBuf>,
    /// `--assemble-crf N`: H.264 quality, 0 (lossless) to 51 (default 18, the tour export's).
    pub(crate) crf: Option<u32>,
    /// `--assemble-tour T`: the video follows tour T's timeline (its keyframes' zooms, times, holds
    /// and easing; every frame on the dive's center).
    pub(crate) tour: Option<PathBuf>,
    /// `--assemble-rotate R`: the frame turns R turns an octave of zoom (the plane turns clockwise on
    /// screen when R is positive).
    pub(crate) rotate: Option<f64>,
    /// `--rotate DEG`: the view the video dives into is turned DEG degrees, positive
    /// counterclockwise (design/view-rotation.md): every frame is turned by it as well
    /// ([`AssembleCli::view_turns`]). A tour's timeline (`--assemble-tour`) turns by its own
    /// keyframes' `rotate` instead.
    pub(crate) view_deg: f64,
}

impl AssembleCli {
    /// The frames' turn for a view turned `deg` degrees counterclockwise, in the assembly's turns
    /// (clockwise, [`fractadyne_gpu::assemble::FramePlacement::turns`]): `-deg / 360`, the sign
    /// flipped. 0 for an unturned view.
    pub(crate) fn view_turns(deg: f64) -> f64 {
        if deg == 0.0 {
            0.0
        } else {
            -deg / 360.0
        }
    }

    /// Read the options from the command line; an unreadable one is fatal, never a default.
    pub(crate) fn from_args(args: &[String]) -> Self {
        let val = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        let mut o = AssembleCli::default();
        if let Some(s) = val("--assemble-at") {
            o.at = s
                .split(',')
                .map(|p| crate::arg_parse::<f64>("--assemble-at", p.trim(), "log2 magnifications, comma-separated"))
                .collect();
        }
        if let Some(s) = val("--assemble-fps") {
            let f: f64 = crate::arg_parse("--assemble-fps", s, "frames a second");
            if !(f > 0.0 && f <= 1000.0) {
                eprintln!("fractadyne: --assemble-fps: {f} is outside 0 to 1000.");
                crate::exit(2)
            }
            o.fps = Some(f);
        }
        if let Some(s) = val("--assemble-speed") {
            let v: f64 = crate::arg_parse("--assemble-speed", s, "octaves a second");
            if !(v > 0.0 && v <= 1000.0) {
                eprintln!("fractadyne: --assemble-speed: {v} is outside 0 to 1000.");
                crate::exit(2)
            }
            o.speed = Some(v);
        }
        o.keep = val("--keep-strips").map(PathBuf::from);
        o.tour = val("--assemble-tour").map(PathBuf::from);
        if let Some(s) = val("--assemble-rotate") {
            let r: f64 = crate::arg_parse("--assemble-rotate", s, "turns an octave");
            if !r.is_finite() || r.abs() > 100.0 {
                eprintln!("fractadyne: --assemble-rotate: {r} is outside -100 to 100 turns an octave.");
                crate::exit(2)
            }
            o.rotate = Some(r);
        }
        if let Some(s) = val("--rotate") {
            let d: f64 = crate::arg_parse("--rotate", s, "a number of degrees");
            o.view_deg = fractadyne_core::wrap_rotation(d);
        }
        if let Some(s) = val("--assemble-crf") {
            let q: u32 = crate::arg_parse("--assemble-crf", s, "an H.264 quality, 0 (lossless) to 51");
            if q > 51 {
                eprintln!("fractadyne: --assemble-crf: {q} is outside 0 to 51.");
                crate::exit(2)
            }
            o.crf = Some(q);
        }
        if let Some(s) = val("--assemble-ss") {
            let q: u32 = crate::arg_parse("--assemble-ss", s, "samples a pixel along each axis");
            if !(1..=8).contains(&q) {
                eprintln!("fractadyne: --assemble-ss: {q} is outside 1 to 8.");
                crate::exit(2)
            }
            o.ss = Some(q);
        }
        o
    }
}

/// A dive's strips, as its manifest describes them.
#[derive(Clone, Debug)]
pub(crate) struct Dive {
    pub(crate) dir: PathBuf,
    pub(crate) map: ExpMap,
    pub(crate) strips: u64,
    /// The frames the strips were rendered for, in pixels.
    pub(crate) frame: (f64, f64),
    pub(crate) oversample: f64,
    pub(crate) start_log2mag: f64,
    pub(crate) end_log2mag: f64,
    pub(crate) fractal: String,
    /// The dive's center, as the manifest writes it (decimal).
    pub(crate) centre: (String, String),
}

/// Read `dir`'s manifest: a dive of Fractadyne's own strips, in the layout this app reads.
pub(crate) fn read_dive(dir: &Path) -> Result<Dive, String> {
    let path = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let m: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{} is not a manifest: {e}", path.display()))?;
    let d = m.get("dive").ok_or_else(|| format!("{} has no dive", path.display()))?;
    let format = d.get("format").and_then(|v| v.as_str()).unwrap_or("fractadyne");
    if format != StripFormat::Fractadyne.name() {
        return Err(format!(
            "{} holds {format} strips, which zoomasm assembles; --assemble reads Fractadyne's own (--render-expmap without --expmap-format)",
            dir.display()
        ));
    }
    if m.get("convention").and_then(|c| c.as_str()) != Some(manifest_convention(StripFormat::Fractadyne).0) {
        return Err(format!("{}'s strips are laid out another way than this version of the app reads", dir.display()));
    }
    let num = |k: &str| d.get(k).and_then(|v| v.as_f64()).ok_or_else(|| format!("{} has no {k}", path.display()));
    let width = num("width")? as u32;
    let rows = num("rows")? as u32;
    if rows != expmap_rows(width) {
        return Err(format!("{}: {rows} rows is not a {width}-texel strip's", path.display()));
    }
    let frame = d.get("frame").and_then(|f| f.as_array()).filter(|f| f.len() == 2);
    let frame = frame.and_then(|f| Some((f[0].as_f64()?, f[1].as_f64()?))).ok_or_else(|| format!("{} has no frame", path.display()))?;
    Ok(Dive {
        dir: dir.to_path_buf(),
        map: ExpMap { width, rows, r0_log2: num("r0_log2")?, layout: StripRows::Conformal },
        strips: num("strips")? as u64,
        frame,
        oversample: num("oversample")?,
        start_log2mag: num("start_log2mag")?,
        end_log2mag: num("end_log2mag")?,
        fractal: d.get("fractal").and_then(|v| v.as_str()).unwrap_or("Mandelbrot").to_string(),
        centre: (
            d.get("center_re").and_then(|v| v.as_str()).ok_or_else(|| format!("{} has no center_re", path.display()))?.to_string(),
            d.get("center_im").and_then(|v| v.as_str()).ok_or_else(|| format!("{} has no center_im", path.display()))?.to_string(),
        ),
    })
}

/// A strip as the window takes it: the renderer's main target and, when the frames are colored by
/// it, each texel's final angle (coloring plan D1, §11 item 4b).
pub(crate) struct StripTexels {
    pub(crate) main: Vec<f32>,
    /// In turns, `[0, 1)`, 0 where the orbit did not escape: the file's `T`.
    pub(crate) angle: Option<Vec<f32>>,
}

/// The final angles of a strip as the renderer returned it (`main` its main target, `aux` its strip
/// aux target, `ExportResult::aux`), as its file's `T` keeps them (`expmap_render::strip_channels`):
/// the angle where the texel escaped, 0 elsewhere.
pub(crate) fn strip_angles(main: &[f32], aux: &[f32]) -> Vec<f32> {
    main.chunks_exact(4)
        .zip(aux.chunks_exact(4))
        .map(|(m, a)| if m[0] >= 0.0 { a[3] } else { 0.0 })
        .collect()
}

/// A strip from its file: the renderer's main target, `(smooth count, normal x, y, log2 DE in
/// texels)` a texel, the count `N + NF` (exact in f64, then rounded once to f32), `-1` where it
/// never escaped and `-2` where it was not computed, as an iterate pass marks them; and with
/// `angle` its final angles too (its `T` channel).
pub(crate) fn strip_texels(path: &Path, map: &ExpMap, angle: bool) -> Result<StripTexels, String> {
    use fractadyne_export::ExrChannelData as D;
    let (w, h, channels) = fractadyne_export::read_exr_all_channels(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if (w, h) != (map.width, map.rows) {
        return Err(format!("{} is {w}x{h}, not the dive's {}x{}", path.display(), map.width, map.rows));
    }
    let mut n: Option<Vec<u32>> = None;
    let (mut nf, mut t, mut de, mut nx, mut ny) = (None, None, None, None, None);
    for (name, data) in channels {
        match (name.as_str(), data) {
            ("N", D::U32(v)) => n = Some(v),
            ("NF", D::F32(v)) => nf = Some(v),
            ("T", D::F32(v)) => t = Some(v),
            ("DE", D::F32(v)) => de = Some(v),
            ("NX", D::F32(v)) => nx = Some(v),
            ("NY", D::F32(v)) => ny = Some(v),
            _ => {}
        }
    }
    let missing = |c: &str| format!("{} has no {c} channel of the right type", path.display());
    let (n, nf, de, nx, ny) = (
        n.ok_or_else(|| missing("N"))?,
        nf.ok_or_else(|| missing("NF"))?,
        de.ok_or_else(|| missing("DE"))?,
        nx.ok_or_else(|| missing("NX"))?,
        ny.ok_or_else(|| missing("NY"))?,
    );
    let angle = if angle {
        Some(t.ok_or_else(|| missing("T"))?)
    } else {
        None
    };
    let mut out = vec![0f32; n.len() * 4];
    for i in 0..n.len() {
        out[i * 4] = match n[i] {
            u32::MAX => -1.0,
            0 => -2.0,
            c => (c as f64 + nf[i] as f64) as f32,
        };
        out[i * 4 + 1] = nx[i];
        out[i * 4 + 2] = ny[i];
        out[i * 4 + 3] = de[i];
    }
    Ok(StripTexels { main: out, angle })
}

/// Where the frame at magnification `2^l` sits among the strips, for frames `height_px` pixels
/// high at `ss×ss` samples a pixel: the samples are `REFERENCE_HEIGHT / (h·ss·2^l)` apart, so one
/// sample from the center lies `r0_log2 − log2(spacing)` octaves inside strip 0's outer radius.
pub(crate) fn placement(map: &ExpMap, l: f64, height_px: f64, ss: u32, turns: f64) -> FramePlacement {
    let spacing_log2 = (Viewport::REFERENCE_HEIGHT / (height_px * ss as f64)).log2() - l;
    FramePlacement::new(map.r0_log2 - spacing_log2, turns)
}

/// The strip shape the GPU needs, for `dive`.
pub(crate) fn shape_of(dive: &Dive) -> StripShape {
    shape_of_map(&dive.map, dive.strips)
}

/// The shape of `strips` strips of `map`.
pub(crate) fn shape_of_map(map: &ExpMap, strips: u64) -> StripShape {
    StripShape {
        width: map.width,
        rows: map.rows,
        rows_per_octave: map.rows_per_octave(),
        sample_offset: map.sample_offset(),
        row_step: map.row_step(),
        strips,
    }
}

/// The frames of a straight dive from `start` to `end` (log2 magnifications) at `speed` octaves a
/// second and `fps` frames a second: the first at `start`, the last at `end`, evenly spaced in
/// `log2` magnification between (a constant zoom speed).
pub(crate) fn dive_frames(start: f64, end: f64, speed: f64, fps: f64) -> Vec<f64> {
    let n = (((end - start) / speed * fps).round() as u64).max(1) + 1;
    (0..n).map(|f| start + (end - start) * f as f64 / (n - 1) as f64).collect()
}

/// Texels a side of the blocks a strip's escape values are summarized in ([`StripRange`]).
pub(crate) const RANGE_BLOCK: usize = 8;

/// Values a block keeps of its escaped texels for Equalize colors (coloring plan C6b): those at
/// mid-ranks (i + ½) / 8 of the block's AREA in a frame ([`strip_range_ranked`]). Prototyped first (2026-11-23, the seahorse dive to 2^20 at 640x360, 41
/// depths): a frame's distribution read from 8 a block put its equalized colors within 0.017 of a
/// palette sweep of the frame's own exact distribution (mean 0.005); from the block's mean alone,
/// up to 0.30; from 4, 0.040; from every texel, 0.004 (the frame's geometry, as the blocks take it).
pub(crate) const BLOCK_RANKS: usize = 8;

/// A strip's escape values in blocks of [`RANGE_BLOCK`]² texels: each block's least, greatest and
/// mean smooth count among its escaped texels, and how many escaped (`+∞`, `−∞`, 0, 0 when none
/// did). A frame's escape range, and where most of its picture escapes, follow to within a block,
/// from a sixteenth of the strip — what normalizing a video's palette reads ([`frame_range`]).
#[derive(Debug)]
pub(crate) struct StripRange {
    pub(crate) bw: usize,
    pub(crate) bh: usize,
    pub(crate) lo: Vec<f32>,
    pub(crate) hi: Vec<f32>,
    pub(crate) mean: Vec<f32>,
    pub(crate) n: Vec<u32>,
    /// Each block's escaped values at its [`BLOCK_RANKS`] mid-ranks by area, for Equalize colors
    /// ([`frame_quantiles`]); empty unless asked for.
    pub(crate) ranks: Vec<[f32; BLOCK_RANKS]>,
    /// With the ranks: the whole strip's distribution, for a frame that holds all of it.
    pub(crate) whole: Option<WholeStrip>,
}

/// A strip's whole distribution (coloring plan C6b): its blocks' ranks, each block weighted by its
/// escaped texels' area relative to the strip's first rows (`2^(−2·row/rows per octave)` at its
/// center row). A frame that holds the whole strip weights every block of it by the same factor
/// more (the square of the strip's radius in the frame), so it reads the strip from this alone, not
/// block by block: the same blocks, and one sort a strip instead of one a frame.
#[derive(Debug)]
pub(crate) struct WholeStrip {
    pub(crate) q: fractadyne_core::coloring::Quantiles,
    /// The blocks' relative areas summed.
    pub(crate) weight: f64,
    pub(crate) lo: f32,
    pub(crate) hi: f32,
}

/// A `w × h` strip's main target summarized ([`StripRange`]); with each block's ranks too when
/// given the map's rows per octave (a video that equalizes): by area, each texel weighted by the square of its row's radius relative to the
/// block's center row, which a frame weights the whole block by (`frame_blocks`). Counted alike,
/// the outer rows' larger texels were under-weighted: 2.2% of the area at 2^3.3 on a 96x54
/// frame's map (38 rows an octave, a block's rows ±15% in area), against a frame's own texels.
pub(crate) fn strip_range_ranked(main: &[f32], w: usize, h: usize, rows_per_octave: Option<f64>) -> StripRange {
    let (bw, bh) = (w.div_ceil(RANGE_BLOCK), h.div_ceil(RANGE_BLOCK));
    let (mut lo, mut hi) = (vec![f32::INFINITY; bw * bh], vec![f32::NEG_INFINITY; bw * bh]);
    let (mut sum, mut n) = (vec![0f64; bw * bh], vec![0u32; bw * bh]);
    for j in 0..h {
        let row = (j / RANGE_BLOCK) * bw;
        for i in 0..w {
            let v = main[(j * w + i) * 4];
            if v >= 0.0 {
                let b = row + i / RANGE_BLOCK;
                lo[b] = lo[b].min(v);
                hi[b] = hi[b].max(v);
                sum[b] += v as f64;
                n[b] += 1;
            }
        }
    }
    let mean = sum.iter().zip(&n).map(|(&s, &c)| if c > 0 { (s / c as f64) as f32 } else { 0.0 }).collect();
    let (ranks, whole) = match rows_per_octave {
        Some(rpo) => {
            let ranks = block_ranks(main, w, h, bw, bh, rpo);
            let whole = whole_strip(&ranks, &lo, &hi, &n, bw, bh, h, rpo);
            (ranks, whole)
        }
        None => (Vec::new(), None),
    };
    StripRange { bw, bh, lo, hi, mean, n, ranks, whole }
}

/// The strip's [`WholeStrip`] from its blocks' ranks; `None` when nothing in it escaped.
#[allow(clippy::too_many_arguments)]
fn whole_strip(ranks: &[[f32; BLOCK_RANKS]], lo: &[f32], hi: &[f32], n: &[u32], bw: usize, bh: usize, h: usize, rows_per_octave: f64) -> Option<WholeStrip> {
    let (mut least, mut most, mut weight) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64);
    let mut atoms: Vec<(f32, f64)> = Vec::with_capacity(ranks.len() * BLOCK_RANKS);
    for by in 0..bh {
        // A block row's area relative to the strip's first rows: its center row's (`frame_blocks`).
        let rel = (-2.0 * (by * RANGE_BLOCK + RANGE_BLOCK / 2).min(h - 1) as f64 / rows_per_octave).exp2();
        for b in by * bw..(by + 1) * bw {
            if n[b] == 0 {
                continue;
            }
            least = least.min(lo[b]);
            most = most.max(hi[b]);
            let a = n[b] as f64 * rel;
            weight += a;
            atoms.extend(ranks[b].iter().map(|&x| (x, a / BLOCK_RANKS as f64)));
        }
    }
    let q = fractadyne_core::coloring::quantiles_of_weighted(&mut atoms, least, most)?;
    Some(WholeStrip { q, weight, lo: least, hi: most })
}

/// Each block's escaped values at its [`BLOCK_RANKS`] mid-ranks by area (see
/// [`strip_range_ranked`]): rank r the value at share (r + ½) / [`BLOCK_RANKS`] of the block's
/// area, each texel's area centered on its value and linear between (with equal areas, the plain
/// mid-rank of the values); all 0 for a block where none escaped. A row of blocks at a time.
fn block_ranks(main: &[f32], w: usize, h: usize, bw: usize, bh: usize, rows_per_octave: f64) -> Vec<[f32; BLOCK_RANKS]> {
    let mut out = vec![[0.0f32; BLOCK_RANKS]; bw * bh];
    let mut vals: Vec<Vec<(f32, f64)>> = vec![Vec::with_capacity(RANGE_BLOCK * RANGE_BLOCK); bw];
    for by in 0..bh {
        vals.iter_mut().for_each(Vec::clear);
        // The row a frame takes the block's radius from (`frame_blocks`' `centre`).
        let center = (by * RANGE_BLOCK + RANGE_BLOCK / 2).min(h - 1) as f64;
        for j in by * RANGE_BLOCK..((by + 1) * RANGE_BLOCK).min(h) {
            // A row's radius goes as 2^(−row / rows per octave), its texels' area as the square.
            let area = (-2.0 * (j as f64 - center) / rows_per_octave).exp2();
            for i in 0..w {
                let v = main[(j * w + i) * 4];
                if v >= 0.0 {
                    vals[i / RANGE_BLOCK].push((v, area));
                }
            }
        }
        for (bx, v) in vals.iter_mut().enumerate() {
            if v.is_empty() {
                continue;
            }
            v.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let total: f64 = v.iter().map(|p| p.1).sum();
            // Each texel's share centered on it: the shares below their middles, rising.
            let mut mid = Vec::with_capacity(v.len());
            let mut acc = 0.0;
            for p in v.iter() {
                mid.push((acc + p.1 / 2.0) / total);
                acc += p.1;
            }
            let last = v.len() - 1;
            for (r, x) in out[by * bw + bx].iter_mut().enumerate() {
                let s = (r as f64 + 0.5) / BLOCK_RANKS as f64;
                let j = mid.partition_point(|&m| m < s);
                *x = if j == 0 {
                    v[0].0
                } else if j > last {
                    v[last].0
                } else {
                    let f = ((s - mid[j - 1]) / (mid[j] - mid[j - 1]).max(1.0e-300)).clamp(0.0, 1.0);
                    (v[j - 1].0 as f64 + (v[j].0 as f64 - v[j - 1].0 as f64) * f) as f32
                };
            }
        }
    }
    out
}

/// The palette window of the frame at magnification `2^l` (`fw × fh` pixels), as the live view takes
/// it: from the least smooth count in the frame to the value by which fraction `q` of its AREA had
/// escaped (`norm_palette_top`'s quantile: the slowest pixels, just under the cap wherever interior
/// is in view, would otherwise squash the picture into the bottom of the palette). Read from the
/// blocks of every strip the frame shows whose center texel lies inside it, each weighted by its
/// escaped texels' area in the frame (a deep strip's texels are tiny there). `None` when nothing in
/// the frame escaped. `ranges` must hold its strips.
pub(crate) fn frame_range(
    map: &ExpMap,
    ranges: &HashMap<u64, Arc<StripRange>>,
    strips: u64,
    l: f64,
    fw: f64,
    fh: f64,
    q: f64,
) -> Result<Option<(f32, f32)>, String> {
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut blocks: Vec<(f32, f64)> = Vec::new();
    let shown = frame_blocks(map, ranges, strips, l, fw, fh, false, |seen| {
        if let Seen::Block(r, b, rad) = seen {
            lo = lo.min(r.lo[b]);
            hi = hi.max(r.hi[b]);
            // A texel's area in the frame goes as the square of its radius (pixels).
            blocks.push((r.mean[b], r.n[b] as f64 * rad * rad));
        }
    })?;
    if !shown || hi < lo {
        return Ok(None);
    }
    let top = weighted_quantile(&mut blocks, q).map_or(hi, |v| v.clamp(lo, hi));
    Ok(Some((lo, top)))
}

/// What [`frame_blocks`] hands on: a block, or (when asked for) a strip the frame holds whole.
pub(crate) enum Seen<'a> {
    /// A block with escaped texels: its strip's summary, the block, its center texel's radius in
    /// the frame's pixels.
    Block(&'a StripRange, usize, f64),
    /// A strip every block of which the frame holds, as its [`WholeStrip`]: the factor its blocks'
    /// relative areas take in the frame (the square of its first rows' radius there, in pixels).
    Whole(&'a WholeStrip, f64),
}

/// Every block with escaped texels that the frame at magnification `2^l` (`fw × fh` pixels) shows,
/// as `f(Seen::Block(..))`: those of every strip the frame reads whose center texel lies inside it.
/// With `wholes`, a strip whose every block's center lies inside the frame (its outermost block row
/// within the frame's half height) and that has a [`WholeStrip`] is handed on once, as
/// `Seen::Whole`, instead. `false` when the frame reads no strip; an error when one it reads has no
/// summary in `ranges`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn frame_blocks(
    map: &ExpMap,
    ranges: &HashMap<u64, Arc<StripRange>>,
    strips: u64,
    l: f64,
    fw: f64,
    fh: f64,
    wholes: bool,
    mut f: impl FnMut(Seen),
) -> Result<bool, String> {
    let place = placement(map, l, fh, 1, 0.0);
    let Some((first, last)) = fractadyne_gpu::strips_for_frame(&place, fw as u32, fh as u32, strips) else {
        return Ok(false);
    };
    let (o, rpo, step) = (map.sample_offset(), map.rows_per_octave(), map.step());
    let (hw, hh) = (fw / 2.0, fh / 2.0);
    for k in first..=last {
        let r = ranges.get(&k).ok_or_else(|| format!("strip {k}'s escape range has not been read"))?;
        // A texel of row j lies 2^(D − k − (j + o)/rpo) pixels from the center, D the placement's
        // depth (r0_log2 − log2 pixel), kept exact as the placement keeps it.
        let dk = (place.depth_whole - k as i64) as f64 + place.depth_frac;
        let centre = |b: usize, n: u32| ((b * RANGE_BLOCK + RANGE_BLOCK / 2).min(n as usize - 1)) as f64 + o;
        if let Some(w) = r.whole.as_ref().filter(|_| wholes) {
            // Radii fall with the row: the first block row's is the strip's largest. Within the
            // frame's half height (its smaller half), every block's center lies inside it.
            if (dk - centre(0, map.rows) / rpo).exp2() <= hw.min(hh) {
                f(Seen::Whole(w, (2.0 * (dk - o / rpo)).exp2()));
                continue;
            }
        }
        let cols: Vec<(f64, f64)> = (0..r.bw).map(|bx| (step * centre(bx, map.width)).sin_cos()).collect();
        for by in 0..r.bh {
            let rad = (dk - centre(by, map.rows) / rpo).exp2();
            for (bx, &(s, c)) in cols.iter().enumerate() {
                let b = by * r.bw + bx;
                if r.n[b] > 0 && (rad * c).abs() <= hw && (rad * s).abs() <= hh {
                    f(Seen::Block(r, b, rad));
                }
            }
        }
    }
    Ok(true)
}

/// The distribution of the frame's escape values at magnification `2^l` (coloring plan C6b), as
/// Equalize colors maps by: read from the blocks [`frame_range`] reads, each block's
/// [`BLOCK_RANKS`] values weighted alike by its escaped texels' area in the frame, from the least
/// value to the greatest; a strip the frame holds whole from its [`WholeStrip`] (its knots, each
/// its share of the strip's area). `None` when nothing in the frame escaped. `ranges` must hold its
/// strips, summarized with their ranks ([`strip_range_ranked`]).
pub(crate) fn frame_quantiles(
    map: &ExpMap,
    ranges: &HashMap<u64, Arc<StripRange>>,
    strips: u64,
    l: f64,
    fw: f64,
    fh: f64,
) -> Result<Option<fractadyne_core::coloring::Quantiles>, String> {
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut atoms: Vec<(f32, f64)> = Vec::new();
    let mut unranked = false;
    let shown = frame_blocks(map, ranges, strips, l, fw, fh, true, |seen| match seen {
        Seen::Block(r, b, rad) => {
            lo = lo.min(r.lo[b]);
            hi = hi.max(r.hi[b]);
            match r.ranks.get(b) {
                Some(v) => {
                    let w = r.n[b] as f64 * rad * rad / BLOCK_RANKS as f64;
                    atoms.extend(v.iter().map(|&x| (x, w)));
                }
                None => unranked = true,
            }
        }
        Seen::Whole(w, scale) => {
            use fractadyne_core::coloring::EQ_QUANTILES;
            lo = lo.min(w.lo);
            hi = hi.max(w.hi);
            // Knot i stands for 1/256 of the strip's area, the two ends for half of that.
            let a = w.weight * scale / EQ_QUANTILES as f64;
            atoms.extend(w.q.iter().enumerate().map(|(i, &x)| (x, if i == 0 || i == EQ_QUANTILES { a / 2.0 } else { a })));
        }
    })?;
    if unranked {
        return Err("a strip the frame reads was summarized without the ranks Equalize colors reads".into());
    }
    if !shown || hi < lo {
        return Ok(None);
    }
    Ok(fractadyne_core::coloring::quantiles_of_weighted(&mut atoms, lo, hi))
}

/// The value below which fraction `q` of the total weight lies (`(value, weight)` pairs, reordered).
pub(crate) fn weighted_quantile(v: &mut [(f32, f64)], q: f64) -> Option<f32> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|p| p.1).sum();
    if !(total > 0.0) {
        return None;
    }
    let want = q.clamp(0.0, 1.0) * total;
    let mut acc = 0.0;
    for &(x, w) in v.iter() {
        acc += w;
        if acc >= want {
            return Some(x);
        }
    }
    v.last().map(|p| p.0)
}

/// How much of a video frame's palette map is the LOG form, for the window `[lo, top]`: all of it
/// when the user asked for log; otherwise a smooth step from none to all across a factor of two
/// either side of the window ratio where the live view switches (`NORM_LOG_AUTO_RATIO`), so a dive
/// whose window crosses that ratio dissolves from one form to the other instead of jumping.
pub(crate) fn log_weight(lo: f32, top: f32, log_palette: bool) -> f32 {
    if log_palette {
        return 1.0;
    }
    let x = (top / lo.max(1.0)).max(1.0e-30).log2() - crate::render::NORM_LOG_AUTO_RATIO.log2();
    let t = ((x + 1.0) / 2.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A video's palette ranges for `--normalize`: measured at every whole octave of the dive (and its
/// end) by [`frame_range`], and interpolated between in depth, so each frame's mapping is a
/// function of its depth alone — as a tour's time-keyed anchors are — never of the frames before it.
/// GEOMETRICALLY: a window grows by factors (11 to 54 over the first octave of a dive from 1×), and
/// interpolated linearly it moved 13% in the first frame of the octave and 3% in the last.
/// An anchor with nothing escaped takes its neighbor's range; with none on either side the last
/// range given carries on.
///
/// Equalize colors' distributions (coloring plan C6b) are anchored the same way, every
/// [`EQ_ANCHOR_STEP`] of an octave, and blended knot by knot, so each share of the picture moves
/// smoothly from one anchor's value to the next's.
pub(crate) struct NormAnchors<T = (f32, f32)> {
    start: f64,
    end: f64,
    /// Octaves between anchors.
    step: f64,
    at: HashMap<i64, Option<T>>,
    last: Option<T>,
}

/// How far apart a video's Equalize colors distributions are anchored, in octaves (coloring plan
/// C6b). An octave apart, as the ranges are, the colors between drifted from even: halfway, the
/// fullest of 16 colors held 11.6% of the frame (the seahorse dive at 2^15.5, 640x360), at the
/// anchors 6.3%, as the frame's own exact distribution gives. A distribution is read from the strips'
/// summaries on the CPU, so four an octave cost little.
pub(crate) const EQ_ANCHOR_STEP: f64 = 0.25;

/// What a video's anchors hold, blended between two anchors number by number (`lerp`).
pub(crate) trait Blend: Copy {
    fn blend(a: &Self, b: &Self, lerp: impl Fn(f32, f32) -> f32) -> Self;
}

/// A palette window `(lo, top)`.
impl Blend for (f32, f32) {
    fn blend(a: &Self, b: &Self, lerp: impl Fn(f32, f32) -> f32) -> Self {
        (lerp(a.0, b.0), lerp(a.1, b.1))
    }
}

/// A distribution, knot by knot.
impl Blend for fractadyne_core::coloring::Quantiles {
    fn blend(a: &Self, b: &Self, lerp: impl Fn(f32, f32) -> f32) -> Self {
        fractadyne_core::coloring::quantiles_zip(a, b, lerp)
    }
}

/// What a single frame of a video reads for itself (`--assemble-at`): its window, and its
/// distribution when the video equalizes (coloring plan C6b).
pub(crate) type FrameReading = ((f32, f32), Option<fractadyne_core::coloring::Quantiles>);

impl NormAnchors {
    /// Ranges anchored every octave.
    pub(crate) fn new(start: f64, end: f64) -> Self {
        Self::every(start, end, 1.0)
    }
}

impl<T: Blend> NormAnchors<T> {
    /// Anchored every `step` octaves.
    pub(crate) fn every(start: f64, end: f64, step: f64) -> Self {
        NormAnchors { start, end, step, at: HashMap::new(), last: None }
    }

    /// The depth of anchor `n`: `n` steps into the dive, the last one at its end.
    pub(crate) fn depth(&self, n: i64) -> f64 {
        (self.start + n as f64 * self.step).min(self.end)
    }

    /// The anchors frame depth `l` lies between.
    pub(crate) fn around(&self, l: f64) -> (i64, i64) {
        let n = (((l - self.start) / self.step).floor() as i64).max(0);
        (n, if self.depth(n + 1) > self.depth(n) { n + 1 } else { n })
    }

    /// How many anchors have been measured.
    pub(crate) fn measured(&self) -> usize {
        self.at.len()
    }

    /// The value at depth `l`, measuring the anchors around it with `measure` (a depth's value)
    /// the first time they are needed.
    pub(crate) fn range(
        &mut self,
        l: f64,
        mut measure: impl FnMut(f64) -> Result<Option<T>, String>,
    ) -> Result<Option<T>, String> {
        let (a, b) = self.around(l);
        for n in [a, b] {
            if !self.at.contains_key(&n) {
                let r = measure(self.depth(n))?;
                self.at.insert(n, r);
            }
        }
        let (la, lb) = (self.depth(a), self.depth(b));
        let t = if lb > la { ((l - la) / (lb - la)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        // Exactly the anchor's window at an anchor; geometric between (linear if either end is not
        // positive, which only a window starting at 0 can be).
        let lerp = |p: f32, q: f32| match t {
            t if t <= 0.0 => p,
            t if t >= 1.0 => q,
            t if p > 0.0 && q > 0.0 => (p.ln() + t * (q.ln() - p.ln())).exp(),
            t => p + t * (q - p),
        };
        let r = match (self.at[&a], self.at[&b]) {
            (Some(x), Some(y)) => Some(T::blend(&x, &y, lerp)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => self.last,
        };
        if r.is_some() {
            self.last = r;
        }
        Ok(r)
    }
}

/// A strip read on a thread of its own: its texels and its escape range, or why it could not be read.
type StripRead = Result<(StripTexels, StripRange), String>;

/// Strips read from a dive's folder on threads of their own, a few ahead of the frames that need
/// them: an 85 MB strip takes a good part of a second to decode, and a frame needs a new one only
/// every octave. Each strip's escape range ([`StripRange`]) is kept after its texels have gone to the
/// GPU, for `--normalize`.
pub(crate) struct StripReader {
    dive: Arc<Dive>,
    /// Summarize each strip with its ranks too (a video that equalizes, coloring plan C6b).
    ranks: bool,
    /// Read each strip's final angles too (a window that holds them).
    angle: bool,
    pending: HashMap<u64, JoinHandle<StripRead>>,
    /// Read, not yet taken (a strip read early for an anchor's range).
    ready: HashMap<u64, StripTexels>,
    pub(crate) ranges: HashMap<u64, Arc<StripRange>>,
}

impl StripReader {
    pub(crate) fn new(dive: Arc<Dive>, ranks: bool, angle: bool) -> Self {
        StripReader {
            dive,
            ranks,
            angle,
            pending: HashMap::new(),
            ready: HashMap::new(),
            ranges: HashMap::new(),
        }
    }

    /// Start reading strip `k` if it is in the dive and not already read or on its way.
    pub(crate) fn ask(&mut self, k: u64) {
        if k >= self.dive.strips || self.pending.contains_key(&k) || self.ready.contains_key(&k) {
            return;
        }
        let (dive, ranks, angle) = (self.dive.clone(), self.ranks, self.angle);
        let h = std::thread::Builder::new()
            .name(format!("strip-read-{k}"))
            .spawn(move || {
                let path = dive.dir.join(strip_file(k));
                if !path.exists() {
                    return Err(format!(
                        "strip {k} is not in {} (render it: --render-expmap with --expmap-strips {k})",
                        dive.dir.display()
                    ));
                }
                let texels = strip_texels(&path, &dive.map, angle)?;
                let range = strip_range_ranked(
                    &texels.main,
                    dive.map.width as usize,
                    dive.map.rows as usize,
                    ranks.then(|| dive.map.rows_per_octave()),
                );
                Ok((texels, range))
            });
        match h {
            Ok(h) => {
                self.pending.insert(k, h);
            }
            Err(e) => crate::diag::log_line("assemble", &format!("could not start reading strip {k}: {e}")),
        }
    }

    /// Finish reading strip `k` (starting now if nobody asked), into `ready` and `ranges`.
    fn read(&mut self, k: u64) -> Result<(), String> {
        if self.ready.contains_key(&k) {
            return Ok(());
        }
        self.ask(k);
        let h = self
            .pending
            .remove(&k)
            .ok_or_else(|| format!("strip {k} could not be read"))?;
        let (texels, range) = h
            .join()
            .map_err(|_| format!("reading strip {k} panicked"))??;
        self.ready.insert(k, texels);
        self.ranges.insert(k, Arc::new(range));
        Ok(())
    }

    /// Strip `k`'s texels, for the GPU.
    pub(crate) fn take(&mut self, k: u64) -> Result<StripTexels, String> {
        self.read(k)?;
        self.ready.remove(&k).ok_or_else(|| format!("strip {k} could not be read"))
    }

    /// Make sure strips `first..=last` have their ranges (reading any that have none yet).
    pub(crate) fn ensure_ranges(&mut self, first: u64, last: u64) -> Result<(), String> {
        for k in first..=last.min(self.dive.strips.saturating_sub(1)) {
            if !self.ranges.contains_key(&k) {
                self.read(k)?;
            }
        }
        Ok(())
    }

    /// Forget the ranges of strips shallower than `k` (a dive only goes deeper).
    pub(crate) fn forget_before(&mut self, k: u64) {
        self.ranges.retain(|&s, _| s >= k);
    }
}

/// Strips rendered as a video's frames need them (`--render-zoom-video`), in dive order, on the
/// dive's one reference, and written to a folder as well when one is given (`--keep-strips`, in
/// Fractadyne's own format, for `--assemble` to recolor later). A strip's texels wait in `ready`
/// until the window takes them; its escape range stays for `--normalize`.
pub(crate) struct StripRenderer {
    pub(crate) plan: crate::expmap_render::DivePlan,
    dive_ref: Option<crate::render::ReuseRef>,
    next: u64,
    ready: HashMap<u64, StripTexels>,
    pub(crate) ranges: HashMap<u64, Arc<StripRange>>,
    /// Summarize each strip with its ranks too (a video that equalizes, coloring plan C6b).
    ranks: bool,
    /// Keep each strip's final angles too (a window that holds them).
    angle: bool,
    keep: Option<PathBuf>,
    /// Seconds spent rendering strips.
    pub(crate) render_s: f64,
    /// The last few strips' seconds: the pace the time left is estimated at.
    recent: std::collections::VecDeque<f64>,
}

/// How many recent strips the time-left estimate averages.
const RECENT_STRIPS: usize = 3;

impl StripRenderer {
    /// `(strips rendered, strips in the dive, seconds a strip at the recent pace)`.
    fn pace(&self) -> (u64, u64, f64) {
        let recent = if self.recent.is_empty() { 0.0 } else { self.recent.iter().sum::<f64>() / self.recent.len() as f64 };
        (self.next, self.plan.strips, recent)
    }
}

/// The time left of a video whose strips are rendered as it goes (`--render-zoom-video`): every
/// frame waits on the strips it reads, so what remains is the strips not yet rendered, at the
/// recent strips' pace, and the frames' own time at theirs. The frames' average rate, which the
/// estimate was before, read the cheap shallow strips as the pace of the deep ones: a 1080p dive at
/// 2x said 1h14m left with 78 strips to go at 3.5 min and rising (2026-10-28). Deeper strips
/// usually cost more still, so this is a floor, not a promise.
pub(crate) fn time_left(strips_left: u64, strip_s: f64, frames_left: u64, frame_s: f64) -> f64 {
    strips_left as f64 * strip_s + frames_left as f64 * frame_s
}

/// Where a video's strips come from.
pub(crate) enum StripSource {
    /// A dive's folder (`--assemble DIR`).
    Folder(StripReader),
    /// Rendered on demand (`--render-zoom-video`).
    Render(Box<StripRenderer>),
}

impl StripSource {
    fn ranges(&self) -> &HashMap<u64, Arc<StripRange>> {
        match self {
            StripSource::Folder(r) => &r.ranges,
            StripSource::Render(r) => &r.ranges,
        }
    }

    fn forget_before(&mut self, k: u64) {
        match self {
            StripSource::Folder(r) => r.forget_before(k),
            StripSource::Render(r) => r.ranges.retain(|&s, _| s >= k),
        }
    }
}

impl crate::FractadyneApp {
    /// Render strips `src.next..=k` (those not rendered yet) into `src.ready`.
    fn render_strips_through(
        &mut self,
        src: &mut StripRenderer,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        k: u64,
    ) -> Result<(), String> {
        let last = k.min(src.plan.strips.saturating_sub(1));
        while src.next <= last {
            let j = src.next;
            let t = std::time::Instant::now();
            let p = &src.plan;
            let s = self.render_strip(device, queue, &p.map, j, &p.cx, &p.cy, p.caps[j as usize], src.dive_ref.as_ref())?;
            if let Some(dir) = &src.keep {
                crate::expmap_render::write_strip_file(
                    &dir.join(strip_file(j)),
                    &p.map,
                    j,
                    StripFormat::Fractadyne,
                    p.power,
                    (&p.cx, &p.cy),
                    &s,
                )?;
            }
            let secs = t.elapsed().as_secs_f64();
            src.render_s += secs;
            src.recent.push_back(secs);
            if src.recent.len() > RECENT_STRIPS {
                src.recent.pop_front();
            }
            // On stdout too, so the Render zoom video dialog moves while a deep strip takes minutes.
            crate::scripting::say(&format!(
                "  strip {}/{} in {}  (2^{:.2})",
                j + 1,
                p.strips,
                crate::scripting::fmt_hms(secs),
                p.map.frame_log2mag(j, p.frame.0, p.frame.1)
            ));
            crate::diag::log_line(
                "assemble",
                &format!(
                    "strip {j}/{}: 2^{:.2}, cap {}, mode {}, {}, {:.0} ms",
                    p.strips,
                    p.map.frame_log2mag(j, p.frame.0, p.frame.1),
                    s.req.max_iter,
                    s.req.mode,
                    if s.req.mode == 1 { "direct" } else if s.reused { "the dive's reference" } else { "its own reference" },
                    secs * 1000.0
                ),
            );
            let angle = src
                .angle
                .then(|| strip_angles(&s.result.pixels, &s.result.aux));
            let main = s.result.pixels;
            src.ranges.insert(j, Arc::new(strip_range_ranked(&main, p.map.width as usize, p.map.rows as usize, src.ranks.then(|| p.map.rows_per_octave()))));
            src.ready.insert(j, StripTexels { main, angle });
            src.next += 1;
        }
        Ok(())
    }

    /// Strip `k`'s texels, for the GPU: read, or rendered (with any strips before it not yet rendered).
    fn take_strip(
        &mut self,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        k: u64,
    ) -> Result<StripTexels, String> {
        match src {
            StripSource::Folder(r) => r.take(k),
            StripSource::Render(r) => {
                self.render_strips_through(r, device, queue, k)?;
                r.ready.remove(&k).ok_or_else(|| format!("strip {k} was rendered and has left the window; a dive only goes deeper"))
            }
        }
    }

    /// Put the strips a frame at `place` reads into the assembler's window (asking a folder for the
    /// next `ahead` beyond them).
    fn fill_window(
        &mut self,
        asm: &mut Assembler,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        place: &FramePlacement,
        ahead: u64,
    ) -> Result<(), String> {
        let (first, last) = asm.strips_for(place).ok_or("the frame is shallower than the dive's first strip")?;
        if let StripSource::Folder(r) = src {
            for k in first..=last + ahead {
                if !asm.has_strip(k) {
                    r.ask(k);
                }
            }
        }
        for k in first..=last {
            if !asm.has_strip(k) {
                let t = self.take_strip(src, device, queue, k)?;
                asm.put_strip_with(queue, k, &t.main, t.angle.as_deref())
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// Read or render the strips the frame at depth `l` shows, so their summaries are there.
    fn summarize_frame(
        &mut self,
        dive: &Dive,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        l: f64,
    ) -> Result<(), String> {
        let (fw, fh) = dive.frame;
        let place = placement(&dive.map, l, fh, 1, 0.0);
        if let Some((first, last)) = fractadyne_gpu::strips_for_frame(&place, fw as u32, fh as u32, dive.strips) {
            match src {
                StripSource::Folder(r) => r.ensure_ranges(first, last)?,
                StripSource::Render(r) => {
                    // Strips are rendered in order, so a range not rendered yet is one ahead.
                    self.render_strips_through(r, device, queue, last)?;
                }
            }
        }
        Ok(())
    }

    /// The palette window of the frame at depth `l`, reading or rendering the strips it shows first.
    fn measured_range(
        &mut self,
        dive: &Dive,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        l: f64,
    ) -> Result<Option<(f32, f32)>, String> {
        self.summarize_frame(dive, src, device, queue, l)?;
        let (fw, fh) = dive.frame;
        frame_range(&dive.map, src.ranges(), dive.strips, l, fw, fh, crate::tunables::cost().norm_top_quantile)
    }

    /// The distribution of the frame at depth `l` ([`frame_quantiles`], coloring plan C6b), reading
    /// or rendering the strips it shows first.
    fn measured_quantiles(
        &mut self,
        dive: &Dive,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        l: f64,
    ) -> Result<Option<fractadyne_core::coloring::Quantiles>, String> {
        self.summarize_frame(dive, src, device, queue, l)?;
        frame_quantiles(&dive.map, src.ranges(), dive.strips, l, dive.frame.0, dive.frame.1)
    }

    /// A single frame's own window, and its own distribution when the video equalizes.
    fn measured_reading(
        &mut self,
        dive: &Dive,
        src: &mut StripSource,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        l: f64,
    ) -> Result<Option<FrameReading>, String> {
        let Some(range) = self.measured_range(dive, src, device, queue, l)? else {
            return Ok(None);
        };
        let eq = if self.assembly_equalizes() { self.measured_quantiles(dive, src, device, queue, l)? } else { None };
        Ok(Some((range, eq)))
    }
}

impl crate::FractadyneApp {
    /// Map the palette onto a video frame's window `[lo, top]` in `req`: the live view's map
    /// (`norm_map_for`), with its linear-to-log switch made a dissolve ([`log_weight`]) through the
    /// color pass's palette fade.
    pub(crate) fn apply_video_norm(&self, req: &mut fractadyne_gpu::ExportRequest, lo: f32, top: f32) {
        let w = log_weight(lo, top, self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear);
        // The curve the video dissolves to: the user's, or log for a linear map past the ratio.
        let curve = if self.coloring.transfer == fractadyne_core::coloring::Transfer::Linear { fractadyne_core::coloring::Transfer::Log } else { self.coloring.transfer };
        let (lin, log) = (self.norm_map_linear(lo, top), self.norm_map_curve(lo, top, curve));
        let main = if w >= 1.0 { &log } else { &lin };
        req.cycle = main.cycle;
        req.offset = main.offset;
        req.norm_mode = main.mode;
        req.norm_lo = main.lo;
        req.palette_fade = if w > 0.0 && w < 1.0 {
            fractadyne_gpu::PaletteFade { weight: w, cycle: log.cycle, offset: log.offset, mode: log.mode, lo: log.lo, equalize: None }
        } else {
            fractadyne_gpu::PaletteFade::default()
        };
    }

    /// Equalize colors on a video frame's map ([`Self::apply_video_norm`]'s, coloring plan C6b): the
    /// share asked for, of the remap of `q`, the frame's distribution, over the window `[lo, top]`,
    /// for the map and, while the linear-to-log dissolve is under way, for the form it dissolves to
    /// (the color pass's palette fade carries its own table). A linear map is rewritten about its
    /// floor, the same colors, as an equalized map needs. Smooth only, as a flat export's.
    pub(crate) fn apply_video_eq(&self, req: &mut fractadyne_gpu::ExportRequest, lo: f32, top: f32, q: &fractadyne_core::coloring::Quantiles) {
        use fractadyne_core::coloring::{eq_knots, Transfer};
        let share = self.coloring.equalize;
        if !(share > 0.0) || self.coloring.color_method != crate::ColorMethod::Smooth || !(top > lo) {
            return;
        }
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let curve = if self.coloring.transfer == Transfer::Linear { Transfer::Log } else { self.coloring.transfer };
        let table = |t: Transfer| fractadyne_gpu::Equalize { share, sweeps, knots: eq_knots(q, lo as f64, top as f64, t) };
        if req.norm_mode == 0 {
            // (v − lo)·cycle + offset: the linear map's colors, measured from its floor.
            req.norm_lo = lo;
            req.offset = self.coloring.offset;
            req.equalize = Some(table(Transfer::Linear));
        } else {
            req.equalize = Some(table(curve));
        }
        if req.palette_fade.weight > 0.0 {
            req.palette_fade.equalize = Some(table(curve));
        }
    }

    /// The coloring an assembled frame gets: the session's (palette, method, cycle, effects), as an
    /// export of the dive's first frame would carry it. Built at 1×, where Mandelbrot renders
    /// directly, so no reference orbit is computed for what is only a coloring.
    pub(crate) fn assembly_colour_request(&self, dive: &Dive) -> fractadyne_gpu::ExportRequest {
        let vp = Viewport::new(dive.frame.0, dive.frame.1);
        self.current_export_request_for(&vp, false)
    }

    /// What every assembly sets up: the "Fd" mark, the samples a pixel, the coloring (refusing one a
    /// strip cannot give), and the GPU window for the dive's frames. `source` names where the strips
    /// come from, for the log.
    fn begin_assembly(
        &mut self,
        ctx: &egui::Context,
        device: &eframe::wgpu::Device,
        dive: &Dive,
        source: &str,
    ) -> Result<(Assembler, u32, fractadyne_gpu::ExportRequest), String> {
        // The "Fd" mark goes on every frame, as on a tour's (rasterized once, from the font atlas).
        if self.watermark && self.watermark_overlay.is_none() {
            self.watermark_overlay = self.show_watermark.then(|| crate::export::build_watermark_overlay(ctx)).flatten();
        }
        let ss = self.render_cli.assemble_opts.ss.unwrap_or_else(|| (dive.oversample.round() as u32).clamp(1, 8));
        let (fw, fh) = (dive.frame.0 as u32, dive.frame.1 as u32);
        let colour = self.assembly_colour_request(dive);
        if crate::ColorMethod::from_gpu_id(colour.color_method).is_some_and(|m| !m.can(crate::Capability::Strips)) {
            return Err("this coloring reads per-orbit statistics (stripe, TIA or trap) that strips do not keep; \
                        assemble with smooth, distance, decomposition, relief or glow"
                .into());
        }
        // The same for the inside by its period (coloring plan D3): found as each orbit repeats and
        // kept in lanes a strip does not keep. Before the statistics below, which the period's
        // shading by the trap reads too.
        if colour.interior.shading.walks() {
            return Err("an inside colored by the period reads each orbit's cycle, which strips do not keep; \
                        choose another inside to assemble"
                .into());
        }
        // ...and so is what reads one beside the method: the Smooth method's textures, an inside
        // colored by the trap or the basins, a coloring hook. Refused, not dropped: each read zeros
        // from the strips, so the video came out without it, and nothing said so. (The final angle a
        // strip keeps: the angle colorings, the rays and Decomposition are assembled from it.)
        if colour.iter_stats().accumulates() {
            let names: Vec<String> = self
                .coloring
                .unkept_by_strips(self.coloring.color_method)
                .iter()
                .map(|u| u.english())
                .collect();
            return Err(unkept_message(&names));
        }
        let layers = fractadyne_gpu::layers_for_frame(fw * ss, fh * ss);
        let layout = self.assembly_window(&colour);
        let asm = Assembler::with_layout(device, shape_of(dive), [fw, fh], ss, layers, layout).map_err(|e| e.to_string())?;
        let (held, pieces) = asm.held();
        let max_dim = device.limits().max_texture_dimension_2d;
        crate::diag::log_line(
            "assemble",
            &format!(
                "{source}: a {} dive in {} strips of {}x{}, frames {fw}x{fh} at {ss}x{ss} samples, a window of {layers} strips \
                 holding {}{} ({} piece{} a strip, {:.0} MB) and the frame ({:.0} MB)",
                dive.fractal,
                dive.strips,
                dive.map.width,
                dive.map.rows,
                held.describe(),
                if asm.holds_angle() { " and the final angle" } else { "" },
                pieces,
                if pieces == 1 { "" } else { "s" },
                fractadyne_gpu::window_bytes(shape_of(dive), layers, layout, max_dim) as f64 / 1.0e6,
                fractadyne_gpu::frame_bytes([fw, fh], ss, asm.holds_angle()) as f64 / 1.0e6,
            ),
        );
        if ss as f64 > dive.oversample + 1e-9 {
            crate::diag::log_line(
                "assemble",
                &format!(
                    "⚠ {ss} samples a pixel from strips oversampled {}x: near the frame's corners several samples share a texel \
                     (render the strips with --expmap-oversample {ss} for full supersampling)",
                    dive.oversample
                ),
            );
        }
        Ok((asm, ss, colour))
    }

    /// How the strip window is held for frames colored as `colour` (`design/zoom-video.md` §8.6):
    /// only what that coloring reads of each texel — everything of the main target when the frames
    /// are written raw, before coloring (`--assemble-at` with `--render-iter`), and the final angle
    /// only for a coloring that reads it — in pieces no wider than the card's textures (`--set
    /// ASSEMBLE_PIECE_MAX` narrower, to test).
    pub(crate) fn assembly_window(&self, colour: &fractadyne_gpu::ExportRequest) -> fractadyne_gpu::WindowLayout {
        let raw = self.render_cli.iter_mode && !self.render_cli.assemble_opts.at.is_empty();
        fractadyne_gpu::WindowLayout {
            texels: if raw { fractadyne_gpu::WindowTexels::All } else { fractadyne_gpu::WindowTexels::for_request(colour) },
            piece_max: crate::tunables::cost().assemble_piece_max.min(u32::MAX as u64) as u32,
            angle: !raw && fractadyne_gpu::WindowLayout::reads_angle(colour),
        }
    }

    /// The palette follows the escape range when asked (`--normalize`, or the session's "Normalize
    /// deep colors"): past ~1e50× a fixed cycle aliases the escape field into confetti. Only for a
    /// method colored by the escape count, as the live view and the normalized export do it.
    pub(crate) fn assembly_normalizes(&self) -> bool {
        (self.coloring.normalize || self.coloring.normalize_live)
            && self.coloring.color_method.can(crate::Capability::NormalizedExport)
    }

    /// The normalized palette is equalized too (coloring plan C6b): the share asked for, under the
    /// smooth coloring, which is the one Equalize colors applies to.
    pub(crate) fn assembly_equalizes(&self) -> bool {
        self.assembly_normalizes() && self.coloring.equalize > 0.0 && self.coloring.color_method == crate::ColorMethod::Smooth
    }

    /// `--assemble DIR`. Returns the summary line, or why it could not assemble.
    pub(crate) fn assemble_from_dir(
        &mut self,
        ctx: &egui::Context,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        dir: &Path,
    ) -> Result<String, String> {
        let dive = Arc::new(read_dive(dir)?);
        let opts = self.render_cli.assemble_opts.clone();
        let (mut asm, ss, colour) =
            self.begin_assembly(ctx, device, &dive, &dir.display().to_string())?;
        let mut src = StripSource::Folder(StripReader::new(
            dive.clone(),
            self.assembly_equalizes(),
            asm.holds_angle(),
        ));
        let (fw, fh) = (dive.frame.0 as u32, dive.frame.1 as u32);

        if !opts.at.is_empty() {
            // Single frames, as PNGs: into --out (a folder when there are several, or a file).
            let several = opts.at.len() > 1;
            let out = self.render_cli.out.clone().unwrap_or_else(|| PathBuf::from(if several { "assembled" } else { "assembled.png" }));
            if several {
                std::fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
            }
            // With --render-iter, the frame's raw main target (its sample grid, before coloring) as an
            // EXR, as `--render-iter` writes a flat render's: the two compare sample for sample.
            let raw = self.render_cli.iter_mode;
            for &l in &opts.at {
                let place = placement(&dive.map, l, dive.frame.1, ss, opts.rotate.unwrap_or(0.0) * (l - dive.start_log2mag) + AssembleCli::view_turns(opts.view_deg));
                self.fill_window(&mut asm, &mut src, device, queue, &place, 0)?;
                let ext = if raw { "exr" } else { "png" };
                let path = if several { out.join(format!("frame_{l:.3}.{ext}")) } else { out.clone() };
                let meta = format!("app=Fractadyne\nassembled_from={}\nlog2mag={l}\nss={ss}\n", dir.display());
                if raw {
                    let main = asm.reprojected(device, queue, &place).map_err(|e| e.to_string())?;
                    fractadyne_export::write_exr_raw(&path, fw * ss, fh * ss, &main, Some(&meta))
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                } else {
                    // A single frame normalizes to its own window (and equalizes by its own
                    // distribution): what a video's frame at an anchor's depth gets of each.
                    let mut c = colour.clone();
                    if self.assembly_normalizes() {
                        if let Some(((lo, top), q)) = self.measured_reading(&dive, &mut src, device, queue, l)? {
                            self.apply_video_norm(&mut c, lo, top);
                            if let Some(q) = &q {
                                self.apply_video_eq(&mut c, lo, top, q);
                            }
                        }
                    }
                    let mut rgba = asm.frame(device, queue, &place, &c).map_err(|e| e.to_string())?;
                    self.apply_watermark(&mut rgba, fw, fh);
                    fractadyne_export::write_png(&path, fw, fh, &rgba, Some(&meta)).map_err(|e| format!("{}: {e}", path.display()))?;
                }
            }
            return Ok(format!("{} frame(s) assembled from {} into {}", opts.at.len(), dir.display(), out.display()));
        }

        let out = self.render_cli.out.clone().ok_or("--assemble makes a video: give its file with --out (e.g. dive.mp4)")?;
        let summary = self.assemble_video(device, queue, &dive, &mut src, &mut asm, ss, &colour, &out)?;
        Ok(format!("{summary}, from the strips in {}", dir.display()))
    }

    /// `--render-zoom-video F`: the dive into the view, rendered as strips and assembled into a video
    /// in one run — a strip is rendered just before the first frame that shows it and leaves the GPU
    /// with the last, so the dive never needs its strips on disk (`--keep-strips DIR` writes them
    /// too, for `--assemble` to recolor later).
    pub(crate) fn render_zoom_video(
        &mut self,
        ctx: &egui::Context,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        out: &Path,
    ) -> Result<String, String> {
        // Options a one-step video cannot honor are refused, never silently ignored.
        let eo = &self.render_cli.expmap_opts;
        if eo.format != StripFormat::Fractadyne {
            return Err("--render-zoom-video assembles Fractadyne's own strips; --expmap-format zoomasm is for --render-expmap".into());
        }
        if eo.strips.is_some() {
            return Err("--render-zoom-video renders the whole dive; --expmap-strips is for --render-expmap".into());
        }
        if !self.render_cli.assemble_opts.at.is_empty() {
            return Err("--render-zoom-video makes a video; for single frames render the strips (--render-expmap DIR), then --assemble DIR --assemble-at".into());
        }
        let plan = self.plan_dive(StripFormat::Fractadyne, "--render-zoom-video")?;
        let keep = self.render_cli.assemble_opts.keep.clone();
        if let Some(dir) = &keep {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            crate::expmap_render::write_or_check_manifest(dir, &plan.map, StripFormat::Fractadyne, &plan.dive)?;
        }
        let dive = Dive {
            dir: keep.clone().unwrap_or_default(),
            map: plan.map,
            strips: plan.strips,
            frame: plan.frame,
            oversample: plan.oversample,
            start_log2mag: plan.start_log2mag,
            end_log2mag: plan.end_log2mag,
            fractal: self.fractal.name().to_string(),
            centre: (fractadyne_core::to_decimal_string(&plan.cx), fractadyne_core::to_decimal_string(&plan.cy)),
        };
        let (mut asm, ss, colour) = self.begin_assembly(ctx, device, &dive, "rendering")?;
        crate::diag::log_line(
            "assemble",
            &format!(
                "the dive {} → 2^{:.2} into the view, caps {}..{}{}",
                plan.start_log2mag,
                plan.end_log2mag,
                plan.caps.first().copied().unwrap_or(0),
                plan.caps.last().copied().unwrap_or(0),
                keep.as_ref().map(|d| format!(", strips kept in {}", d.display())).unwrap_or_default(),
            ),
        );
        let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.width);
        let result = (|| -> Result<String, String> {
            // ⭐ONE reference for the whole dive, built for its deepest strip, as `--render-expmap`.
            let deepest = plan.strips - 1;
            let t = std::time::Instant::now();
            let dive_ref = self.dive_reference(&plan.map, deepest, &plan.cx, &plan.cy, plan.caps[deepest as usize]);
            crate::diag::log_line(
                "assemble",
                &match &dive_ref {
                    Some(d) => format!(
                        "one reference for the dive, from strip {deepest}: {} samples at {} bits in {:.0} ms",
                        d.prefix.len(),
                        d.prec,
                        t.elapsed().as_secs_f64() * 1000.0
                    ),
                    None => "no dive reference: the deepest strip renders directly".into(),
                },
            );
            let mut src = StripSource::Render(Box::new(StripRenderer {
                plan,
                dive_ref,
                next: 0,
                ready: HashMap::new(),
                ranges: HashMap::new(),
                ranks: self.assembly_equalizes(),
                angle: asm.holds_angle(),
                keep,
                render_s: 0.0,
                recent: Default::default(),
            }));
            let summary = self.assemble_video(device, queue, &dive, &mut src, &mut asm, ss, &colour, out)?;
            let strips_s = match &src {
                StripSource::Render(r) => r.render_s,
                StripSource::Folder(_) => 0.0,
            };
            Ok(format!("{summary}; {} strips rendered in {:.1} s", dive.strips, strips_s))
        })();
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.width) = saved;
        result
    }

    /// The video's frames, as `(log2 magnification, turns)`, its frame rate, and a description for
    /// the log: the whole dive at a constant zoom speed (`--assemble-speed`), or tour T's timeline
    /// (`--assemble-tour`: its keyframes' zooms, times, holds and easing, at its own frame rate unless
    /// `--assemble-fps` says otherwise), turning `--assemble-rotate` turns an octave either way.
    /// A tour must stay on the dive's center and inside its depths: a strip video cannot pan.
    pub(crate) fn video_frames(opts: &AssembleCli, dive: &Dive) -> Result<(Vec<(f64, f64)>, f64, String), String> {
        let spin = opts.rotate.unwrap_or(0.0);
        // The view's own turn: `--rotate`'s, or each frame's of a tour (its keyframes' `rotate`).
        let turns = |l: f64, view_deg: f64| spin * (l - dive.start_log2mag) + AssembleCli::view_turns(view_deg);
        let Some(path) = &opts.tour else {
            let fps = opts.fps.unwrap_or(30.0);
            let speed = opts.speed.unwrap_or(1.0);
            let frames = dive_frames(dive.start_log2mag, dive.end_log2mag, speed, fps).into_iter().map(|l| (l, turns(l, opts.view_deg))).collect();
            return Ok((
                frames,
                fps,
                format!("{speed} octaves a second (2^{:.2} to 2^{:.2})", dive.start_log2mag, dive.end_log2mag),
            ));
        };
        let pb = crate::scripting::parse_tour_file(path)?;
        let fps = opts.fps.or(pb.render.fps).unwrap_or(30.0);
        let n = crate::scripting::tour_frame_count(pb.total, fps);
        let p = fractadyne_core::precision_for_octaves(dive.end_log2mag.max(0.0) as u64 + 64);
        let parse = |s: &str| fractadyne_core::parse_bf_prec(s, p).ok_or_else(|| format!("the dive's center {s} is unreadable"));
        let (cx, cy) = (parse(&dive.centre.0)?, parse(&dive.centre.1)?);
        let mut frames = Vec::with_capacity(n as usize);
        for f in 0..n {
            let t = (f as f64 / fps).min(pb.total);
            let s = pb.sample(t);
            let l = s.logmag / std::f64::consts::LN_2;
            if l < dive.start_log2mag - 1e-6 || l > dive.end_log2mag + 1e-6 {
                return Err(format!(
                    "{} reaches 2^{l:.2} at {t:.2} s, outside the dive's 2^{:.2} to 2^{:.2}",
                    path.display(),
                    dive.start_log2mag,
                    dive.end_log2mag
                ));
            }
            // On the center to within a thousandth of a pixel of the frame it is at.
            let pixel_log2 = (Viewport::REFERENCE_HEIGHT / dive.frame.1).log2() - l;
            let off = fractadyne_core::log2_abs(&fractadyne_core::bf_sub(&s.cx, &cx, p))
                .max(fractadyne_core::log2_abs(&fractadyne_core::bf_sub(&s.cy, &cy, p)));
            if off > pixel_log2 - 10.0 {
                return Err(format!(
                    "{} is off the dive's center at {t:.2} s (by 2^{off:.1}; a pixel there is 2^{pixel_log2:.1}): a zoom video \
                     from strips dives into one point, so start the tour where its last pan ends",
                    path.display()
                ));
            }
            frames.push((l, turns(l, s.rotate)));
        }
        Ok((frames, fps, format!("the timeline of {} ({:.1} s)", path.display(), pb.total)))
    }

    /// The whole dive as a video at a constant zoom speed (`--assemble-speed`, `--assemble-fps`),
    /// piped to ffmpeg as each frame is made; the palette normalized over it when asked.
    #[allow(clippy::too_many_arguments)]
    fn assemble_video(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        dive: &Dive,
        src: &mut StripSource,
        asm: &mut Assembler,
        ss: u32,
        colour: &fractadyne_gpu::ExportRequest,
        out: &Path,
    ) -> Result<String, String> {
        let opts = self.render_cli.assemble_opts.clone();
        let (fw, fh) = (dive.frame.0 as u32, dive.frame.1 as u32);
        let normalize = self.assembly_normalizes();
        let mut anchors = NormAnchors::new(dive.start_log2mag, dive.end_log2mag);
        // Equalize colors' distributions, anchored more often (coloring plan C6b).
        let equalizes = self.assembly_equalizes();
        let mut eq_anchors: NormAnchors<fractadyne_core::coloring::Quantiles> = NormAnchors::every(dive.start_log2mag, dive.end_log2mag, EQ_ANCHOR_STEP);
        let (frames, fps, how) = Self::video_frames(&opts, dive)?;
        let pipe = crate::video_pipe::VideoPipe::start(out, fw, fh, fps, opts.crf.unwrap_or(18))?;
        crate::diag::log_line(
            "assemble",
            &format!("{} frames at {fps} fps, {how} → {} (ffmpeg: {})", frames.len(), out.display(), pipe.ffmpeg.display()),
        );
        let progress = Arc::new(AtomicU32::new(0));
        let _pump = crate::diag::progress_pump("assemble", progress.clone());
        let t0 = std::time::Instant::now();
        let mut gpu_s = 0.0f64;
        let mut range_seen: Option<(f32, f32)> = None;
        for (f, &(l, turns)) in frames.iter().enumerate() {
            let place = placement(&dive.map, l, dive.frame.1, ss, turns);
            self.fill_window(asm, src, device, queue, &place, 2)?;
            let mut c = colour.clone();
            if normalize {
                let log_palette = self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear;
                let r = anchors.range(l, |la| {
                    let r = self.measured_range(dive, src, device, queue, la)?;
                    crate::diag::log_line(
                        "assemble",
                        &match r {
                            Some((lo, top)) => format!(
                                "palette anchor at 2^{la:.2}: window {lo:.1} to {top:.1} ({:.0}% log)",
                                100.0 * log_weight(lo, top, log_palette)
                            ),
                            None => format!("palette anchor at 2^{la:.2}: nothing escaped"),
                        },
                    );
                    Ok(r)
                })?;
                if let Some((lo, top)) = r {
                    self.apply_video_norm(&mut c, lo, top);
                    if equalizes {
                        if let Some(q) = eq_anchors.range(l, |la| self.measured_quantiles(dive, src, device, queue, la))? {
                            self.apply_video_eq(&mut c, lo, top, &q);
                        }
                    }
                    range_seen = Some(range_seen.map_or((lo, top), |(a, b)| (a.min(lo), b.max(top))));
                }
                if let Some((first, _)) = asm.strips_for(&place) {
                    src.forget_before(first.saturating_sub(2));
                }
            }
            let tf = std::time::Instant::now();
            let mut rgba = asm.frame(device, queue, &place, &c).map_err(|e| e.to_string())?;
            gpu_s += tf.elapsed().as_secs_f64();
            self.apply_watermark(&mut rgba, fw, fh);
            pipe.push(rgba)?;
            progress.store(((f + 1) * 1000 / frames.len()) as u32, Ordering::Relaxed);
            // On stdout in the tour render's form, which the Render zoom video dialog reads for its
            // progress bar (`parse_frame_progress`), and in the log.
            if (f + 1) % 30 == 0 || f + 1 == frames.len() {
                let el = t0.elapsed().as_secs_f64();
                let rate = (f + 1) as f64 / el.max(1e-9);
                let frames_left = (frames.len() - f - 1) as u64;
                let left = match src {
                    StripSource::Render(r) => {
                        let (done, total, strip_s) = r.pace();
                        let frame_s = (el - r.render_s).max(0.0) / (f + 1) as f64;
                        time_left(total.saturating_sub(done), strip_s, frames_left, frame_s)
                    }
                    StripSource::Folder(_) => frames_left as f64 / rate.max(1e-9),
                };
                crate::scripting::say(&format!(
                    "  frame {}/{}  ({} elapsed, {} left, {rate:.1} fps, 2^{l:.2})",
                    f + 1,
                    frames.len(),
                    crate::scripting::fmt_hms(el),
                    crate::scripting::fmt_hms(left),
                ));
            }
        }
        let written = pipe.finish()?;
        let secs = t0.elapsed().as_secs_f64();
        if let Some((lo, top)) = range_seen {
            crate::diag::log_line(
                "assemble",
                &format!(
                    "normalized: the palette followed windows from {lo:.1} to {top:.1} over the dive, {} anchors{}",
                    anchors.measured(),
                    if equalizes { format!(", equalized by {} distributions every {EQ_ANCHOR_STEP} octave", eq_anchors.measured()) } else { String::new() }
                ),
            );
        }
        Ok(format!(
            "{written} frames into {} ({:.1} s of video in {:.1} s; the GPU {:.1} ms a frame){}",
            out.display(),
            written as f64 / fps,
            secs,
            1000.0 * gpu_s / written.max(1) as f64,
            if normalize { ", palette normalized" } else { "" },
        ))
    }
}

/// What reads a statistic of each orbit beside the method, which a zoom video's strips do not keep
/// ([`crate::ColoringConfig::unkept_by_strips`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unkept {
    BandTexture,
    Layer,
    Bump,
    Gloss,
    /// The inside, colored by the trap or the basins.
    Inside(crate::InteriorMode),
    /// A coloring hook that reads one.
    Hook,
}

impl Unkept {
    /// As the panel names it, in English: the command line's refusal ([`unkept_message`]).
    pub(crate) fn english(self) -> String {
        match self {
            Unkept::BandTexture => "Band texture".into(),
            Unkept::Layer => "Layer".into(),
            Unkept::Bump => "Bump".into(),
            Unkept::Gloss => "Gloss".into(),
            Unkept::Inside(m) => match m {
                crate::InteriorMode::Trap => "Inside: Orbit trap".into(),
                crate::InteriorMode::Basin => "Inside: Basins".into(),
                _ => "the Inside".into(),
            },
            Unkept::Hook => "Custom coloring".into(),
        }
    }

    /// As the panel names it, in the interface's language: the zoom video window's refusal.
    pub(crate) fn label(self) -> String {
        match self {
            Unkept::BandTexture => tr!(panel_band_texture),
            Unkept::Layer => tr!(panel_stat_layer),
            Unkept::Bump => tr!(panel_stat_bump),
            Unkept::Gloss => tr!(panel_stat_gloss),
            Unkept::Inside(m) => format!(
                "{}: {}",
                tr!(panel_inside),
                crate::ui::method_list::inside_label(m)
            ),
            Unkept::Hook => tr!(color_hook_title),
        }
    }
}

/// `names` as one list: "A", "A and B", "A, B and C".
pub(crate) fn name_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Why assembly refuses a coloring whose `names` read a statistic of each orbit beside the method
/// ([`crate::ColoringConfig::unkept_by_strips`]): the strips keep none. With no name (a frame that
/// accumulates one for no option named there), the coloring as a whole.
pub(crate) fn unkept_message(names: &[String]) -> String {
    if names.is_empty() {
        return "this coloring reads per-orbit statistics (stripe, TIA or trap) that strips do not keep".into();
    }
    format!(
        "turn off {} to assemble: each reads a per-orbit statistic (stripe, TIA or trap) that strips do not keep",
        name_list(names)
    )
}

#[cfg(test)]
#[path = "../tests/unit/assemble/tests.rs"]
mod tests;
