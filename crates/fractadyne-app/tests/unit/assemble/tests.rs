//! `--assemble`'s CPU side: reading a dive's manifest and strips, placing a frame among the
//! strips, and the frames of a straight dive.

use super::*;
use fractadyne_export::{ExrChannel, ExrChannelData};

/// A throwaway folder per test.
fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fractadyne_assemble_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn manifest(map: &ExpMap, format: &str, convention: &str, rows: u32) -> String {
    serde_json::json!({
        "format": "fractadyne-expmap",
        "version": 1,
        "convention": convention,
        "dive": {
            "fractal": "Mandelbrot",
            "center_re": "-0.75",
            "center_im": "0.1",
            "format": format,
            "frame": [640.0, 360.0],
            "oversample": 1.0,
            "start_log2mag": 0.0,
            "end_log2mag": 20.0,
            "width": map.width,
            "rows": rows,
            "r0_log2": map.r0_log2,
            "strips": 30,
        },
    })
    .to_string()
}

#[test]
fn a_dive_is_read_only_in_the_layout_assembly_reads() {
    let map = ExpMap::for_frames(640.0, 360.0, 1.0, 0.0);
    let ours = manifest_convention(StripFormat::Fractadyne).0;
    let d = tmp("dive");
    std::fs::write(d.join(MANIFEST), manifest(&map, "fractadyne", ours, map.rows)).unwrap();
    let dive = read_dive(&d).expect("our own strips");
    assert_eq!(dive.map, map);
    assert_eq!(dive.centre, ("-0.75".to_string(), "0.1".to_string()));
    assert_eq!((dive.strips, dive.frame, dive.end_log2mag), (30, (640.0, 360.0), 20.0));

    std::fs::write(d.join(MANIFEST), manifest(&map, "zoomasm", ours, map.rows)).unwrap();
    assert!(read_dive(&d).unwrap_err().contains("zoomasm"), "zoomasm's strips are for zoomasm");
    std::fs::write(d.join(MANIFEST), manifest(&map, "fractadyne", "texels somewhere else", map.rows)).unwrap();
    assert!(read_dive(&d).is_err(), "another layout");
    std::fs::write(d.join(MANIFEST), manifest(&map, "fractadyne", ours, map.rows + 1)).unwrap();
    assert!(read_dive(&d).is_err(), "rows that are not this width's");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_strip_file_becomes_the_main_target_an_iterate_pass_writes() {
    let map = ExpMap { width: 4, rows: 2, r0_log2: 1.0, layout: StripRows::Conformal };
    let n = vec![7u32, u32::MAX, 0, 123_456_789, 1, 2, 3, 4];
    let nf: Vec<f32> = vec![0.25, 0.0, 0.0, 0.5, 0.0, 0.75, 0.125, 0.0625];
    let de: Vec<f32> = (0..8).map(|i| i as f32 - 3.0).collect();
    let nx: Vec<f32> = (0..8).map(|i| 0.1 * i as f32).collect();
    let ny: Vec<f32> = (0..8).map(|i| -0.1 * i as f32).collect();
    // The final angle where the texel escaped, 0 elsewhere (`strip_channels`).
    let t: Vec<f32> = vec![0.125, 0.0, 0.0, 0.875, 0.5, 0.25, 0.375, 0.0625];
    let d = tmp("strip");
    let p = d.join("strip_000000.exr");
    fractadyne_export::write_exr_channels(
        &p,
        4,
        2,
        vec![
            ExrChannel {
                name: "N",
                data: ExrChannelData::U32(n.clone()),
            },
            ExrChannel {
                name: "NF",
                data: ExrChannelData::F32(nf.clone()),
            },
            ExrChannel {
                name: "T",
                data: ExrChannelData::F32(t.clone()),
            },
            ExrChannel {
                name: "DE",
                data: ExrChannelData::F32(de.clone()),
            },
            ExrChannel {
                name: "NX",
                data: ExrChannelData::F32(nx.clone()),
            },
            ExrChannel {
                name: "NY",
                data: ExrChannelData::F32(ny.clone()),
            },
        ],
        None,
    )
    .unwrap();
    let main = strip_texels(&p, &map, false).expect("read").main;
    let smooth: Vec<f32> = main.chunks_exact(4).map(|t| t[0]).collect();
    assert_eq!(smooth, vec![7.25, -1.0, -2.0, (123_456_789.5f64) as f32, 1.0, 2.75, 3.125, 4.0625]);
    for i in 0..8 {
        assert_eq!((main[i * 4 + 1], main[i * 4 + 2], main[i * 4 + 3]), (nx[i], ny[i], de[i]));
    }
    // A strip of another size is not this dive's.
    let other = ExpMap { width: 5, ..map };
    assert!(strip_texels(&p, &other, false).is_err());
    // With the angle (a window that holds it): the main target as before, and `T` as it is.
    let both = strip_texels(&p, &map, true).expect("read with the angle");
    assert_eq!(both.main, main);
    assert_eq!(both.angle.as_deref(), Some(t.as_slice()));
    assert!(
        strip_texels(&p, &map, false).expect("read").angle.is_none(),
        "read only when asked"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// A strip rendered in this run keeps its angles as its file would (`strip_channels`): the strip
/// aux target's last lane where the texel escaped, 0 where it did not (inside, or not computed).
#[test]
fn a_rendered_strip_keeps_the_angles_its_file_would() {
    let main = [
        3.5f32, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
    ];
    let aux = [
        0.0f32, 3.0, 0.5, 0.25, 9.0, 9.0, 9.0, 0.75, 9.0, 9.0, 9.0, 0.5, 0.0, 0.0, 0.0, 0.875,
    ];
    assert_eq!(strip_angles(&main, &aux), vec![0.25, 0.0, 0.0, 0.875]);
}

/// A strip file without its `T` channel cannot give a window that holds the angle its angles.
#[test]
fn a_strip_without_its_angles_is_refused_for_a_window_that_holds_them() {
    let map = ExpMap {
        width: 2,
        rows: 1,
        r0_log2: 1.0,
        layout: StripRows::Conformal,
    };
    let d = tmp("strip-no-t");
    let p = d.join("strip_000000.exr");
    let f = |v: f32| ExrChannelData::F32(vec![v; 2]);
    fractadyne_export::write_exr_channels(
        &p,
        2,
        1,
        vec![
            ExrChannel {
                name: "N",
                data: ExrChannelData::U32(vec![5, 6]),
            },
            ExrChannel {
                name: "NF",
                data: f(0.5),
            },
            ExrChannel {
                name: "DE",
                data: f(0.0),
            },
            ExrChannel {
                name: "NX",
                data: f(1.0),
            },
            ExrChannel {
                name: "NY",
                data: f(0.0),
            },
        ],
        None,
    )
    .unwrap();
    assert!(strip_texels(&p, &map, false).is_ok());
    assert!(strip_texels(&p, &map, true)
        .err()
        .is_some_and(|e| e.contains("T channel")));
    let _ = std::fs::remove_dir_all(&d);
}

/// The frame where strip `k` first appears (its corners on the strip's outer radius,
/// `ExpMap::frame_log2mag`) places its corner sample `k` octaves in, at any depth and supersampling.
#[test]
fn a_frames_corner_lies_on_the_outer_radius_of_the_strip_it_first_shows() {
    let (fw, fh) = (1920.0, 1080.0);
    let map = ExpMap::for_frames(fw, fh, 1.0, 0.0);
    for k in [0u64, 1, 17, 3_000] {
        let l = map.frame_log2mag(k, fw, fh);
        for ss in [1u32, 2, 3] {
            let p = placement(&map, l, fh, ss, 0.0);
            // The frame's corner is half its diagonal from the center: diag·ss/2 samples.
            let corner = ((fw * ss as f64).hypot(fh * ss as f64) / 2.0).log2();
            let depth_at_corner = (p.depth_whole as f64 - k as f64) + p.depth_frac - corner;
            assert!(depth_at_corner.abs() < 1e-9, "k {k}, ss {ss}: the corner is {depth_at_corner} octaves off strip {k}'s edge");
        }
    }
}

#[test]
fn a_straight_dive_runs_from_its_first_frame_to_its_last_at_a_constant_speed() {
    let f = dive_frames(0.0, 20.0, 1.0, 30.0);
    assert_eq!(f.len(), 601);
    assert_eq!((f[0], f[600]), (0.0, 20.0));
    let step = f[1] - f[0];
    assert!(f.windows(2).all(|w| ((w[1] - w[0]) - step).abs() < 1e-12));
    // Too short for a frame of motion still has its two ends.
    assert_eq!(dive_frames(5.0, 5.001, 1.0, 30.0), vec![5.0, 5.001]);
}

/// The user's 1080p dive at 2x (2026-10-28), at frame 2460 of 7246 after 38m18s: 53 of 132 strips
/// rendered, the last three in 168, 176 and 186 s. The frames' average rate said 1h14m30s left;
/// the strips still to render alone take hours at the recent pace.
#[test]
fn a_videos_time_left_is_the_strips_still_to_render_at_their_recent_pace() {
    let (el, frames_done, frames_left) = (38.0 * 60.0 + 18.0, 2460u64, 7246u64 - 2460);
    let old = frames_left as f64 / (frames_done as f64 / el);
    assert!((old - (74.0 * 60.0 + 30.0)).abs() < 60.0, "the old estimate, reproduced: {old:.0} s");
    let strip_s = (168.0 + 176.0 + 186.0) / 3.0;
    let strips_s = 2100.0; // the strips' share of the 38 minutes
    let frame_s = (el - strips_s) / frames_done as f64;
    let left = time_left(132 - 53, strip_s, frames_left, frame_s);
    // 79 strips at ~177 s and the frames' own time: about four hours (3.98 h), not 1h14m.
    assert!((left - 14_342.0).abs() < 60.0, "the strips still to render set the time left: {left:.0} s");
    assert!(left > 3.0 * old);
}

#[test]
fn a_strips_blocks_keep_the_least_and_greatest_escape_value_of_their_texels() {
    let (w, h) = (20usize, 11usize);
    let mut main = vec![0f32; w * h * 4];
    for t in 0..w * h {
        // Interior in the first block row's left block, escaped elsewhere.
        main[t * 4] = if t % w < 8 && t / w < 8 { -1.0 } else { (t % w) as f32 + 100.0 * (t / w) as f32 };
    }
    let r = strip_range_ranked(&main, w, h, None);
    assert_eq!((r.bw, r.bh), (3, 2));
    assert!(r.hi[0] < r.lo[0], "an all-interior block has no range");
    assert_eq!((r.lo[1], r.hi[1]), (8.0, 15.0 + 700.0));
    assert_eq!((r.lo[2], r.hi[2]), (16.0, 19.0 + 700.0));
    assert_eq!((r.lo[5], r.hi[5]), (16.0 + 800.0, 19.0 + 1000.0), "a partial block at the corner");
    assert_eq!((r.n[0], r.n[1], r.n[5]), (0, 64, 12), "escaped texels a block");
    // Block 5: columns 16..20, rows 8..11: mean of i + 100 j.
    assert_eq!(r.mean[5], 17.5 + 900.0);
}

/// A frame's palette window from block summaries against every texel whose point lies inside the
/// frame, worked out from `texel_polar` directly: its least value, and the value by which 98% of
/// the frame's AREA (each texel weighted by the square of its radius) had escaped — the same to
/// within a block's spread of values.
#[test]
fn a_frames_window_is_the_least_value_and_the_area_quantile_of_the_texels_inside_it() {
    let (fw, fh) = (96.0, 54.0);
    let map = ExpMap::for_frames(fw, fh, 1.0, 0.0);
    let strips = 20u64;
    let (w, rows) = (map.width as usize, map.rows as usize);
    // A value that grows with depth and turns with angle: smallest at the outside, largest inside.
    let value = |k: u64, i: usize, j: usize| (k as usize * 1000 + j * 3 + i % 2) as f32;
    let mut ranges = HashMap::new();
    for k in 0..strips {
        let mut main = vec![0f32; w * rows * 4];
        for t in 0..w * rows {
            main[t * 4] = value(k, t % w, t / w);
        }
        ranges.insert(k, Arc::new(strip_range_ranked(&main, w, rows, None)));
    }
    for l in [0.0, 3.3, 9.75] {
        let got = frame_range(&map, &ranges, strips, l, fw, fh, 0.98).unwrap().expect("escaped");
        let upp_log2 = (Viewport::REFERENCE_HEIGHT / fh).log2() - l;
        // The strips the frame's samples read: deeper ones lie within half a pixel of its center.
        let (first, last) = fractadyne_gpu::strips_for_frame(&placement(&map, l, fh, 1, 0.0), fw as u32, fh as u32, strips).unwrap();
        let mut lo = f32::INFINITY;
        let mut inside: Vec<(f32, f64)> = Vec::new();
        for k in first..=last {
            for j in 0..rows {
                for i in 0..w {
                    let (r_log2, th) = map.texel_polar(k, i as f64, j as f64);
                    let r = (r_log2 - upp_log2).exp2();
                    if (r * th.cos()).abs() <= fw / 2.0 && (r * th.sin()).abs() <= fh / 2.0 {
                        lo = lo.min(value(k, i, j));
                        inside.push((value(k, i, j), r * r));
                    }
                }
            }
        }
        let top = weighted_quantile(&mut inside, 0.98).unwrap();
        // A block spans 8 rows (3 apart) and 8 columns: 25 of value either side at the most.
        assert!((got.0 - lo).abs() <= 25.0, "2^{l}: least {} against the texels' {lo}", got.0);
        assert!((got.1 - top).abs() <= 25.0, "2^{l}: top {} against the texels' area quantile {top}", got.1);
        // The top is the bulk's, far below the deepest texels' values.
        let deepest = inside.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        assert!(got.1 < deepest - 100.0, "2^{l}: the top {} is the slowest texel's {deepest}", got.1);
    }
    // A strip whose range was never read is an error, not a narrower range.
    let mut missing = ranges.clone();
    missing.remove(&3);
    assert!(frame_range(&map, &missing, strips, 3.3, fw, fh, 0.98).is_err());
}

#[test]
fn a_weighted_quantile_reads_the_weight_not_the_count() {
    let mut v = vec![(5.0f32, 1.0f64), (1.0, 1.0), (3.0, 8.0)];
    assert_eq!(weighted_quantile(&mut v, 0.05), Some(1.0));
    assert_eq!(weighted_quantile(&mut v, 0.5), Some(3.0), "the heavy middle value");
    assert_eq!(weighted_quantile(&mut v, 0.95), Some(5.0));
    assert_eq!(weighted_quantile(&mut [], 0.5), None);
    assert_eq!(weighted_quantile(&mut [(1.0, 0.0)], 0.5), None, "no weight");
}

/// The linear-to-log switch the live view makes at a window ratio of 1000 is a dissolve in a video:
/// none of the log form a factor of two below, all of it a factor of two above, half at the ratio,
/// rising smoothly between — and all of it when the user asked for log.
#[test]
fn a_videos_palette_dissolves_between_linear_and_log_around_the_live_views_switch() {
    let r = crate::render::NORM_LOG_AUTO_RATIO;
    assert_eq!(log_weight(10.0, 10.0 * r / 2.0, false), 0.0);
    assert_eq!(log_weight(10.0, 10.0 * r * 2.0, false), 1.0);
    assert!((log_weight(10.0, 10.0 * r, false) - 0.5).abs() < 1e-6);
    let mut prev = 0.0;
    for i in 0..=40 {
        let w = log_weight(1.0, r * (2f32).powf(i as f32 / 10.0 - 2.0), false);
        assert!(w >= prev && (0.0..=1.0).contains(&w));
        prev = w;
    }
    assert_eq!(log_weight(45_075.0, 63_736.0, false), 0.0, "a deep narrow window stays linear");
    assert_eq!(log_weight(45_075.0, 63_736.0, true), 1.0, "asked for log");
    // Below 1 the low end counts as 1, as the live view's test does.
    assert_eq!(log_weight(0.01, 3.0, false), 0.0);
}

#[test]
fn a_videos_palette_ranges_are_measured_once_an_octave_and_interpolated_between() {
    let mut a = NormAnchors::new(2.0, 5.5);
    let mut measured = Vec::new();
    let mut measure = |d: f64| -> Result<Option<(f32, f32)>, String> {
        measured.push(d);
        Ok(Some((d as f32 * 10.0, d as f32 * 100.0)))
    };
    let near = |got: Option<(f32, f32)>, want: (f64, f64)| {
        let g = got.unwrap();
        ((g.0 as f64 - want.0).abs() < 1e-3 * want.0 && (g.1 as f64 - want.1).abs() < 1e-3 * want.1, g)
    };
    // Halfway between the anchors at 3 and 4: the geometric mean (a window grows by factors).
    let (ok, g) = near(a.range(3.5, &mut measure).unwrap(), ((30.0f64 * 40.0).sqrt(), (300.0f64 * 400.0).sqrt()));
    assert!(ok, "{g:?}");
    let (ok, g) = near(a.range(3.75, &mut measure).unwrap(), (30.0f64.powf(0.25) * 40.0f64.powf(0.75), 300.0f64.powf(0.25) * 400.0f64.powf(0.75)));
    assert!(ok, "{g:?}");
    // The last octave is short: anchors at 5 and the end, 5.5.
    let (ok, g) = near(a.range(5.25, &mut measure).unwrap(), ((50.0f64 * 55.0).sqrt(), (500.0f64 * 550.0).sqrt()));
    assert!(ok, "{g:?}");
    assert_eq!(a.range(5.5, &mut measure).unwrap(), Some((55.0, 550.0)));
    assert_eq!(measured, vec![3.0, 4.0, 5.0, 5.5], "each anchor measured once, in order");
    // Nothing escaped at an anchor: its neighbor's range; at both: the last one given.
    let mut b = NormAnchors::new(0.0, 4.0);
    let mut empty_at_2 = |d: f64| -> Result<Option<(f32, f32)>, String> { Ok((d != 2.0 && d != 3.0).then_some((d as f32, d as f32 + 1.0))) };
    assert_eq!(b.range(1.5, &mut empty_at_2).unwrap(), Some((1.0, 2.0)));
    assert_eq!(b.range(2.5, &mut empty_at_2).unwrap(), Some((1.0, 2.0)), "carried over");
}

/// Equalize colors' distribution (coloring plan C6b) moves between two anchors' as the window does:
/// geometrically, knot by knot, each anchor's exactly at it; anchored every quarter octave.
#[test]
fn a_videos_distributions_are_blended_between_octaves_as_its_windows_are() {
    use fractadyne_core::coloring::{Quantiles, EQ_QUANTILES};
    let dist = |d: f64| -> Quantiles {
        let mut q = [0.0f32; EQ_QUANTILES + 1];
        for (i, k) in q.iter_mut().enumerate() {
            *k = (d * 10.0 * (1.0 + 9.0 * (i as f64 / EQ_QUANTILES as f64).powf(2.0))) as f32;
        }
        q
    };
    let mut a: NormAnchors<Quantiles> = NormAnchors::every(0.0, 6.0, EQ_ANCHOR_STEP);
    let mut measured = Vec::new();
    let mut measure = |d: f64| -> Result<Option<Quantiles>, String> {
        measured.push(d);
        Ok(Some(dist(d + 1.0)))
    };
    let q = a.range(2.0, &mut measure).unwrap().unwrap();
    assert_eq!(q, dist(3.0), "at an anchor, its own distribution");
    let q = a.range(2.125, &mut measure).unwrap().unwrap();
    assert_eq!(measured, vec![2.0, 2.25], "the anchors a quarter octave apart");
    let (p3, p4) = (dist(3.0), dist(3.25));
    for i in 0..=EQ_QUANTILES {
        let want = (p3[i] as f64 * p4[i] as f64).sqrt();
        assert!((q[i] as f64 - want).abs() <= 1.0e-4 * want, "knot {i}: {} against the geometric mean {want}", q[i]);
    }
    assert!(q.windows(2).all(|w| w[0] <= w[1]), "never decreasing");
}

/// A block's ranks are its escaped values at mid-ranks: of the 64 values 0..63 at equal areas, the
/// ones at (r + ½)·8 − ½; a partial block's from the values it has; none for a block nothing
/// escaped in. By AREA: with the rows' areas unequal, the outer (larger) rows' values hold more.
#[test]
fn a_blocks_ranks_are_its_values_at_mid_ranks() {
    let (w, h) = (20usize, 11usize);
    let mut main = vec![-1f32; w * h * 4];
    for j in 0..h {
        for i in 0..w {
            // Block 0 (columns 0..8, rows 0..8): the values 0..63 in a scrambled order.
            let v = if i < 8 && j < 8 { ((i * 8 + j) * 37 % 64) as f32 } else { (i + 100 * j) as f32 };
            if !((8..16).contains(&i) && j < 8) {
                main[(j * w + i) * 4] = v;
            }
        }
    }
    // Rows per octave so many that a block's rows are all but equal in area.
    let r = strip_range_ranked(&main, w, h, Some(1.0e12));
    assert_eq!(r.ranks.len(), r.bw * r.bh);
    let want: Vec<f32> = (0..BLOCK_RANKS).map(|k| (k as f32 + 0.5) * 8.0 - 0.5).collect();
    assert!(r.ranks[0].iter().zip(&want).all(|(a, b)| (a - b).abs() < 1.0e-4), "the 64 values 0..63: {:?}", r.ranks[0]);
    assert_eq!(r.n[1], 0, "block 1 is all interior");
    assert_eq!(r.ranks[1], [0.0; BLOCK_RANKS]);
    // Block 5 (columns 16..20, rows 8..11): 12 values; its lowest rank at or above its least.
    assert!(r.ranks[5][0] >= r.lo[5] && r.ranks[5][BLOCK_RANKS - 1] <= r.hi[5]);
    assert!(r.ranks[5].windows(2).all(|p| p[0] <= p[1]));
    // Without asking, no ranks, and the rest the same.
    let plain = strip_range_ranked(&main, w, h, None);
    assert!(plain.ranks.is_empty());
    assert_eq!((plain.lo, plain.hi, plain.n), (r.lo.clone(), r.hi.clone(), r.n.clone()));
    // By area: values that rise with the row (row j holds 10·j), rows an octave apart in radius
    // (4 times the area a row further out). The block's middle rank falls among its outer rows.
    let mut rows = vec![-1f32; 8 * 8 * 4];
    for j in 0..8 {
        for i in 0..8 {
            rows[(j * 8 + i) * 4] = 10.0 * j as f32 + i as f32 * 0.01;
        }
    }
    let equal = strip_range_ranked(&rows, 8, 8, Some(1.0e12));
    let by_area = strip_range_ranked(&rows, 8, 8, Some(1.0));
    assert!(by_area.ranks[0][BLOCK_RANKS / 2] < equal.ranks[0][BLOCK_RANKS / 2] - 15.0, "{:?} against {:?}", by_area.ranks[0], equal.ranks[0]);
}

/// A strip a frame holds whole, read once from its [`WholeStrip`], is the same blocks read one by
/// one: at every depth the area in the frame and the least and greatest values come out the same,
/// and deep frames do read whole strips (else this sees nothing).
#[test]
fn a_strip_held_whole_is_its_blocks() {
    let (fw, fh) = (96.0, 54.0);
    let map = ExpMap::for_frames(fw, fh, 1.0, 0.0);
    let strips = 20u64;
    let (w, rows) = (map.width as usize, map.rows as usize);
    let mut ranked = HashMap::new();
    for k in 0..strips {
        let mut main = vec![0f32; w * rows * 4];
        for t in 0..w * rows {
            main[t * 4] = if (t * 7) % 13 == 0 { -1.0 } else { (k as usize * 1000 + t % 977) as f32 };
        }
        ranked.insert(k, Arc::new(strip_range_ranked(&main, w, rows, Some(map.rows_per_octave()))));
    }
    let mut wholes_seen = 0usize;
    for l in [0.0, 2.5, 6.0, 9.75, 13.2] {
        let read = |wholes: bool, seen: &mut usize| {
            let (mut area, mut lo, mut hi) = (0.0f64, f32::INFINITY, f32::NEG_INFINITY);
            frame_blocks(&map, &ranked, strips, l, fw, fh, wholes, |s| match s {
                Seen::Block(r, b, rad) => {
                    area += r.n[b] as f64 * rad * rad;
                    lo = lo.min(r.lo[b]);
                    hi = hi.max(r.hi[b]);
                }
                Seen::Whole(ws, scale) => {
                    area += ws.weight * scale;
                    lo = lo.min(ws.lo);
                    hi = hi.max(ws.hi);
                    *seen += 1;
                }
            })
            .unwrap();
            (area, lo, hi)
        };
        let (blocks, whole) = (read(false, &mut 0), read(true, &mut wholes_seen));
        assert!((whole.0 - blocks.0).abs() <= 1.0e-9 * blocks.0, "2^{l}: area {} whole, {} by blocks", whole.0, blocks.0);
        assert_eq!((whole.1, whole.2), (blocks.1, blocks.2), "2^{l}: the least and greatest values");
    }
    assert!(wholes_seen > 0, "no frame read a strip whole");
}

/// A frame's distribution from its strips' ranks against the texels of the blocks it reads, each
/// weighted by its own area (`texel_polar` directly): what 8 values a block keep of it. (Which
/// blocks a frame reads is `frame_range`'s rule, a block whose center lies inside it; on this small
/// frame a third of the area lies in blocks across its edge, so against the frame's own texels it
/// is looser, and the self-test measures that on a real dive's assembled frames.) And a strip
/// summarized without ranks is an error, not a distribution of nothing.
#[test]
fn a_frames_distribution_is_its_texels_weighted_by_their_area() {
    use fractadyne_core::coloring::{cdf_at, EQ_QUANTILES};
    let (fw, fh) = (96.0, 54.0);
    let map = ExpMap::for_frames(fw, fh, 1.0, 0.0);
    let strips = 20u64;
    let (w, rows) = (map.width as usize, map.rows as usize);
    // Growing with depth, each texel its own value spread evenly across 3 a row (a CONTINUOUS
    // distribution: with whole numbers, a ring of texels at one value made the exact CDF jump by the
    // ring's area there, which measured the field's steps, not the estimate).
    let value = |k: u64, i: usize, j: usize| (k as f64 * 1000.0 + j as f64 * 3.0 + 3.0 * ((i * 2_654_435_761 + j * 40_503) % 1000) as f64 / 1000.0) as f32;
    let mut ranked = HashMap::new();
    let mut plain = HashMap::new();
    for k in 0..strips {
        let mut main = vec![0f32; w * rows * 4];
        for t in 0..w * rows {
            main[t * 4] = value(k, t % w, t / w);
        }
        ranked.insert(k, Arc::new(strip_range_ranked(&main, w, rows, Some(map.rows_per_octave()))));
        plain.insert(k, Arc::new(strip_range_ranked(&main, w, rows, None)));
    }
    for l in [0.0, 3.3, 9.75] {
        let q = frame_quantiles(&map, &ranked, strips, l, fw, fh).unwrap().expect("escaped");
        let upp_log2 = (Viewport::REFERENCE_HEIGHT / fh).log2() - l;
        let (first, last) = fractadyne_gpu::strips_for_frame(&placement(&map, l, fh, 1, 0.0), fw as u32, fh as u32, strips).unwrap();
        let inside_frame = |i: usize, j: usize, k: u64| {
            let (r_log2, th) = map.texel_polar(k, i as f64, j as f64);
            let r = (r_log2 - upp_log2).exp2();
            ((r * th.cos()).abs() <= fw / 2.0 && (r * th.sin()).abs() <= fh / 2.0, r * r)
        };
        // The texels of the blocks the frame reads, and (looser) the frame's own texels.
        let (mut read, mut own): (Vec<(f32, f64)>, Vec<(f32, f64)>) = (Vec::new(), Vec::new());
        for k in first..=last {
            for by in 0..rows.div_ceil(RANGE_BLOCK) {
                for bx in 0..w.div_ceil(RANGE_BLOCK) {
                    let center = ((bx * RANGE_BLOCK + RANGE_BLOCK / 2).min(w - 1), (by * RANGE_BLOCK + RANGE_BLOCK / 2).min(rows - 1));
                    let block_in = inside_frame(center.0, center.1, k).0;
                    for j in by * RANGE_BLOCK..((by + 1) * RANGE_BLOCK).min(rows) {
                        for i in bx * RANGE_BLOCK..((bx + 1) * RANGE_BLOCK).min(w) {
                            let (texel_in, area) = inside_frame(i, j, k);
                            if block_in {
                                read.push((value(k, i, j), area));
                            }
                            if texel_in {
                                own.push((value(k, i, j), area));
                            }
                        }
                    }
                }
            }
        }
        // At each of a few values, the share of the area at or below it: the blocks' distribution
        // against the texels'.
        let worst = |texels: &[(f32, f64)]| {
            let total: f64 = texels.iter().map(|p| p.1).sum();
            (8..EQ_QUANTILES)
                .step_by(16)
                .map(|i| {
                    let v = q[i] as f64;
                    let exact = texels.iter().filter(|p| p.0 as f64 <= v).map(|p| p.1).sum::<f64>() / total;
                    (cdf_at(&q, v) - exact).abs()
                })
                .fold(0.0f64, f64::max)
        };
        let (of_read, of_own) = (worst(&read), worst(&own));
        // Ranked by area 0.0052 to 0.0072 here; counted alike (equal areas), 0.0082 to 0.0096.
        assert!(of_read <= 0.008, "2^{l}: the distribution is {of_read} of the area from its blocks' texels'");
        assert!(of_own <= 0.04, "2^{l}: the distribution is {of_own} of the area from the frame's own texels'");
        assert!(q.windows(2).all(|p| p[0] <= p[1]));
    }
    assert!(frame_quantiles(&map, &plain, strips, 3.3, fw, fh).is_err(), "strips without ranks");
}

#[test]
fn the_assembly_options_read_as_given() {
    let args: Vec<String> = [
        "--assemble", "d", "--assemble-at", "0, 2.5,20", "--assemble-fps", "60", "--assemble-speed", "0.5",
        "--assemble-ss", "2", "--keep-strips", "k", "--assemble-crf", "0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let o = AssembleCli::from_args(&args);
    assert_eq!(o.at, vec![0.0, 2.5, 20.0]);
    assert_eq!((o.fps, o.speed, o.ss, o.crf), (Some(60.0), Some(0.5), Some(2), Some(0)));
    assert_eq!(o.keep, Some(PathBuf::from("k")));
    let none = AssembleCli::from_args(&["--assemble".to_string(), "d".to_string()]);
    assert!(none.at.is_empty() && none.fps.is_none() && none.keep.is_none() && none.crf.is_none());
}

/// A dive whose strips run from 1× to 2^12 at a center written as the manifest writes it.
fn dive_at(centre: (&str, &str)) -> Dive {
    let map = ExpMap::for_frames(64.0, 36.0, 1.0, 0.0);
    Dive {
        dir: PathBuf::new(),
        map,
        strips: map.strips_to(12.0, 36.0),
        frame: (64.0, 36.0),
        oversample: 1.0,
        start_log2mag: 0.0,
        end_log2mag: 12.0,
        fractal: "Mandelbrot".into(),
        centre: (centre.0.into(), centre.1.into()),
    }
}

/// A two-keyframe tour on `(re, im)`: 1× held 1 s, then to `zoom` arriving at `t` with `ease`.
fn tour_file(tag: &str, re: &str, im: &str, zoom: &str, t: f64, ease: &str) -> PathBuf {
    let d = tmp(tag);
    let p = d.join("tour.toml");
    let text = format!(
        "format_version = 2\nname = \"t\"\n[render]\nfps = 10\n[[keyframe]]\nt = 0.0\nfractal = \"Mandelbrot\"\nre = \"{re}\"\nim = \"{im}\"\nzoom = 1.0\nhold = 1.0\n[[keyframe]]\nt = {t}\nzoom = \"{zoom}\"\nease = \"{ease}\"\n"
    );
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn a_straight_dive_turns_as_asked_and_a_tour_sets_the_depth_of_every_frame() {
    let dive = dive_at(("-0.75", "0.1"));
    // A straight dive, half a turn an octave.
    let opts = AssembleCli { fps: Some(10.0), speed: Some(2.0), rotate: Some(0.5), ..Default::default() };
    let (frames, fps, _) = crate::FractadyneApp::video_frames(&opts, &dive).unwrap();
    assert_eq!((frames.len(), fps), (61, 10.0));
    assert_eq!(frames[0], (0.0, 0.0));
    assert_eq!(frames[60], (12.0, 6.0));
    assert!(frames.iter().all(|&(l, t)| (t - 0.5 * l).abs() < 1e-12));

    // A tour: held at 1× for a second, then a linear zoom to 2^10 arriving at 6 s, at its own 10 fps.
    let path = tour_file("tour", "-0.75", "0.1", "1024", 6.0, "linear");
    let opts = AssembleCli { tour: Some(path.clone()), ..Default::default() };
    let (frames, fps, how) = crate::FractadyneApp::video_frames(&opts, &dive).unwrap();
    assert_eq!((frames.len(), fps), (61, 10.0), "{how}");
    assert!(frames[..=10].iter().all(|&(l, _)| l.abs() < 1e-9), "the hold: 1x for the first second");
    assert!((frames[35].0 - 5.0).abs() < 1e-9, "halfway through the move: 2^5, {}", frames[35].0);
    assert!((frames[60].0 - 10.0).abs() < 1e-9);
    // --assemble-fps overrides the tour's rate.
    let opts = AssembleCli { tour: Some(path), fps: Some(20.0), ..Default::default() };
    assert_eq!(crate::FractadyneApp::video_frames(&opts, &dive).unwrap().0.len(), 121);
}

#[test]
fn a_tour_that_pans_or_dives_past_the_strips_is_refused() {
    let dive = dive_at(("-0.75", "0.1"));
    // Off the center by 1e-5: a ten-thousandth of a pixel at 1x, a tenth of one at 2^10.
    let off = tour_file("off", "-0.74999", "0.1", "1024", 6.0, "linear");
    let err = crate::FractadyneApp::video_frames(&AssembleCli { tour: Some(off), ..Default::default() }, &dive).unwrap_err();
    assert!(err.contains("off the dive's center"), "{err}");
    // Deeper than the dive's strips go.
    let deep = tour_file("deep", "-0.75", "0.1", "1e6", 6.0, "linear");
    let err = crate::FractadyneApp::video_frames(&AssembleCli { tour: Some(deep), ..Default::default() }, &dive).unwrap_err();
    assert!(err.contains("outside the dive"), "{err}");
    // The same center written to more digits is the same point.
    let same = tour_file("same", "-0.750000000000000000000", "0.10000000000000000000", "1024", 6.0, "linear");
    assert!(crate::FractadyneApp::video_frames(&AssembleCli { tour: Some(same), ..Default::default() }, &dive).is_ok());
}

/// A turned view's video (design/view-rotation.md): every frame turned by the view's angle, in the
/// assembly's clockwise turns, so -deg/360 on top of any spin; a tour's frames by its own `rotate`
/// (and a tour that states none plays unturned, whatever `--rotate` says).
#[test]
fn a_turned_views_video_is_turned_and_a_tours_frames_turn_as_its_keyframes() {
    let dive = dive_at(("-0.75", "0.1"));
    let opts = AssembleCli { fps: Some(10.0), speed: Some(2.0), rotate: Some(0.5), view_deg: 90.0, ..Default::default() };
    let (frames, _, _) = crate::FractadyneApp::video_frames(&opts, &dive).unwrap();
    assert!(frames.iter().all(|&(l, t)| (t - (0.5 * l - 0.25)).abs() < 1e-12), "{:?}", &frames[..3]);
    assert_eq!(AssembleCli::view_turns(0.0).to_bits(), 0f64.to_bits(), "unturned adds nothing");
    // `--rotate` as the assembly reads it: degrees, wrapped.
    let args: Vec<String> = ["--rotate", "450"].iter().map(|s| s.to_string()).collect();
    assert_eq!(AssembleCli::from_args(&args).view_deg, 90.0);
    // A tour turning the view from 0 to 180 over its move (linear), at 10 fps.
    let d = tmp("turning-tour");
    let p = d.join("tour.toml");
    std::fs::write(&p, "format_version = 2@name = \"t\"@[render]@fps = 10@[[keyframe]]@t = 0.0@fractal = \"Mandelbrot\"@re = \"-0.75\"@im = \"0.1\"@zoom = 1.0@hold = 1.0@[[keyframe]]@t = 6.0@zoom = \"1024\"@rotate = 180@ease = \"linear\"@".replace('@', "\n")).unwrap();
    let opts = AssembleCli { tour: Some(p), view_deg: 30.0, ..Default::default() };
    let (frames, _, how) = crate::FractadyneApp::video_frames(&opts, &dive).unwrap();
    assert_eq!(frames[0].1, 0.0, "{how}: the hold, unturned (the tour's angle, not --rotate's)");
    assert!((frames[35].1 + 0.25).abs() < 1e-9, "halfway: 90 degrees, a quarter turn clockwise in the assembly's turns: {}", frames[35].1);
    assert!((frames[60].1 + 0.5).abs() < 1e-9);
}

/// The refusal names what reads a statistic the strips do not keep, as the panel names it.
#[test]
fn the_refusal_names_what_reads_a_statistic() {
    let names = |u: &[Unkept]| u.iter().map(|u| u.english()).collect::<Vec<_>>();
    assert_eq!(
        unkept_message(&names(&[Unkept::BandTexture])),
        "turn off Band texture to assemble: each reads a per-orbit statistic (stripe, TIA or trap) that strips do not keep"
    );
    assert!(unkept_message(&names(&[
        Unkept::BandTexture,
        Unkept::Inside(crate::InteriorMode::Trap)
    ]))
    .starts_with("turn off Band texture and Inside: Orbit trap to assemble: "));
    assert_eq!(
        name_list(&names(&[Unkept::Layer, Unkept::Bump, Unkept::Gloss])),
        "Layer, Bump and Gloss"
    );
    assert_eq!(
        unkept_message(&[]),
        "this coloring reads per-orbit statistics (stripe, TIA or trap) that strips do not keep"
    );
    assert_eq!(
        Unkept::Inside(crate::InteriorMode::Basin).english(),
        "Inside: Basins"
    );
    assert_eq!(Unkept::Hook.english(), "Custom coloring");
}
