use super::*;

/// A heart, as the trap-shape study drew it (160 points on the classic parametric heart).
fn heart() -> Vec<[f64; 2]> {
    let n = 160;
    (0..=n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            [x, y]
        })
        .collect()
}

/// A deterministic spread of points over and past the grid's domain.
fn probes() -> Vec<[f64; 2]> {
    let mut s = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..4000).map(|_| [next() * 5.0 - 2.5, next() * 5.0 - 2.5]).collect()
}

#[test]
fn the_grid_finds_the_exact_distance_inside_its_domain() {
    let o = Outline::from_paths(&[heart()]).unwrap();
    let mut checked = 0;
    for p in probes() {
        if p[0].abs() <= DOMAIN && p[1].abs() <= DOMAIN {
            let (g, b) = (o.dist(p[0], p[1]), o.dist_brute(p[0], p[1]));
            assert!((g - b).abs() <= 1e-12, "at {p:?}: grid {g}, every segment {b}");
            checked += 1;
        }
    }
    assert!(checked > 2000, "{checked} probes inside the domain");
}

#[test]
fn outside_the_domain_the_distance_is_an_upper_bound_close_to_the_exact_one() {
    let o = Outline::from_paths(&[heart()]).unwrap();
    for p in probes() {
        if p[0].abs() > DOMAIN || p[1].abs() > DOMAIN {
            let (g, b) = (o.dist(p[0], p[1]), o.dist_brute(p[0], p[1]));
            assert!(g >= b - 1e-12, "at {p:?}: {g} below the exact {b}");
            assert!(g <= b * 1.5, "at {p:?}: {g} far above the exact {b}");
        }
    }
}

#[test]
fn the_outline_fits_the_unit_circle_centered_on_its_box() {
    let o = Outline::from_paths(&[heart()]).unwrap();
    let (mut x0, mut y0, mut x1, mut y1, mut r) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN, 0.0f64);
    for s in &o.segs {
        for p in [[s[0], s[1]], [s[2], s[3]]] {
            (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
            r = r.max(p[0].hypot(p[1]));
        }
    }
    assert!(((x0 + x1) / 2.0).abs() < 1e-4 && ((y0 + y1) / 2.0).abs() < 1e-4, "box center ({}, {})", (x0 + x1) / 2.0, (y0 + y1) / 2.0);
    assert!((r - 1.0).abs() < 1e-4, "farthest point {r}");
}

#[test]
fn the_text_round_trips_to_the_same_outline() {
    let o = Outline::from_paths(&[heart(), vec![[0.0, 0.0], [3.0, 1.0]]]).unwrap();
    let back = Outline::from_text(o.text()).unwrap();
    assert_eq!(back.text(), o.text());
    assert_eq!(back.segs, o.segs);
    assert_eq!(back.key(), o.key());
    assert!(o.text().starts_with("M ") && o.text().matches(" M ").count() == 1, "{}", &o.text()[..60]);
}

#[test]
fn untrusted_text_is_refused_in_words() {
    let bad = [
        ("", OutlineError::Empty),
        ("M 0 0", OutlineError::Empty),
        ("M 0 0 L 0 0", OutlineError::Empty),
        ("L 0 0", OutlineError::Malformed("a line before the first M".into())),
        ("M 0 0 L 2 0", OutlineError::Malformed("2 is outside the unit frame".into())),
        ("M 0 0 L NaN 0", OutlineError::Malformed("NaN is outside the unit frame".into())),
        ("M 0 0 L x 0", OutlineError::Malformed("\"x\" is not a number".into())),
        ("M 0 0 C 1 1", OutlineError::Malformed("\"C\" is neither M nor L".into())),
        ("M 0 0 L 0.5", OutlineError::Malformed("a coordinate is missing after segment 0".into())),
    ];
    for (text, want) in bad {
        assert_eq!(Outline::from_text(text).unwrap_err(), want, "{text:?}");
    }
    let long = "M 0 0".repeat(MAX_TEXT / 5 + 1);
    assert!(matches!(Outline::from_text(&long), Err(OutlineError::TooLong(_))));
    let mut many = String::from("M -1 0");
    for i in 0..=MAX_SEGMENTS {
        many.push_str(&format!(" L {} {}", i as f64 / MAX_SEGMENTS as f64 - 0.5, (i % 2) as f64 * 0.1));
    }
    assert!(matches!(Outline::from_text(&many), Err(OutlineError::TooManySegments(_))));
    for s in ["M 1 0 L 1e400 0", "M 0 0 L inf 0"] {
        assert!(Outline::from_text(s).is_err(), "{s}");
    }
}

#[test]
fn a_ring_s_center_cell_keeps_every_segment_within_the_cap() {
    // A circle flattened as the importer would (sagitta 0.002 of the unit radius): about 50 segments,
    // all at one distance from the center cell, which must then list them all.
    let n = 50;
    let ring: Vec<[f64; 2]> = (0..=n).map(|i| {
        let t = std::f64::consts::TAU * i as f64 / n as f64;
        [t.cos(), t.sin()]
    }).collect();
    let o = Outline::from_paths(&[ring]).unwrap();
    let (cx, cy) = cell_of(0.01, 0.01);
    assert_eq!(o.cells[cy * GRID + cx].1 as usize, n, "the center cell's list");
    assert!(o.longest_cell() <= MAX_CELL);
    for p in [[0.01, 0.01], [-0.02, 0.015], [0.0, 0.0]] {
        assert!((o.dist(p[0], p[1]) - o.dist_brute(p[0], p[1])).abs() < 1e-12);
    }
}

#[test]
fn the_gpu_data_holds_the_same_cells_indices_and_segments() {
    let o = Outline::from_paths(&[heart()]).unwrap();
    let (v, l) = o.gpu_data();
    assert_eq!(l.len as usize, v.len());
    assert_eq!(l.idx as usize, GRID * GRID / 2);
    assert_eq!((l.segs - l.idx) as usize, o.idx.len().div_ceil(2));
    assert_eq!((l.len - l.segs) as usize, o.segs.len());
    // Every cell, back from the packed form, and its first index and segment.
    for (c, &(start, count)) in o.cells.iter().enumerate() {
        let q = v[c / 2];
        let (s, n) = if c % 2 == 0 { (q[0], q[1]) } else { (q[2], q[3]) };
        assert_eq!((s as u32, n as u32), (start, count), "cell {c}");
        if count > 0 {
            let e = v[l.idx as usize + start as usize / 2];
            let off = 2 * (start as usize % 2);
            let k = e[off] as usize;
            assert_eq!(k, o.idx[start as usize] as usize);
            assert_eq!(e[off + 1], o.near[start as usize] as f32);
            assert_eq!(v[l.segs as usize + k][0], o.segs[k][0] as f32);
        }
        // Each list is nearest-first by the distance beside it.
        let near = &o.near[start as usize..(start + count) as usize];
        assert!(near.windows(2).all(|w| w[0] <= w[1]), "cell {c}'s list is out of order");
    }
}

/// The iterate shader's `trap_outline_dist` in f32, read from the packed data as the shader reads it.
/// `stop`: with its early stops and its proof against `limit` (`None` = proven: the trap keeps
/// `limit`); without them, the full scan.
fn shader_scan(v: &[[f32; 4]], l: GpuLayout, w: [f32; 2], limit: f32, size: Option<f32>, stop: bool) -> Option<f32> {
    let dom = DOMAIN as f32;
    let q = [w[0].clamp(-dom, dom), w[1].clamp(-dom, dom)];
    let cell_w = 2.0 * dom / GRID as f32;
    let c = |x: f32| (((x + dom) / cell_w).floor().max(0.0) as usize).min(GRID - 1);
    let (cx, cy) = (c(q[0]), c(q[1]));
    let ci = cy * GRID + cx;
    let cv = v[l.cells as usize + ci / 2];
    let (start, count) = if ci.is_multiple_of(2) { (cv[0], cv[1]) } else { (cv[2], cv[3]) };
    let ws = (w[0] - q[0]).hypot(w[1] - q[1]);
    let center = [(cx as f32 + 0.5) * cell_w - dom, (cy as f32 + 0.5) * cell_w - dom];
    let rq = (q[0] - center[0]).hypot(q[1] - center[1]) + SKIP_MARGIN as f32;
    let seg = |s: [f32; 4]| {
        let (abx, aby) = (s[2] - s[0], s[3] - s[1]);
        let (apx, apy) = (q[0] - s[0], q[1] - s[1]);
        let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        (apx - abx * t).hypot(apy - aby * t)
    };
    let mut d = 3.0e38f32;
    for k in 0..count as usize {
        let j = start as usize + k;
        let e = v[l.idx as usize + j / 2];
        let (si, near) = if j.is_multiple_of(2) { (e[0], e[1]) } else { (e[2], e[3]) };
        if stop {
            let lo = near - rq;
            if lo >= d {
                break;
            }
            if size.is_none_or(|s| s > 0.0) {
                let t = size.map_or(ws + lo, |s| (ws + lo) * s);
                if t >= limit {
                    return None;
                }
            }
        }
        d = d.min(seg(v[l.segs as usize + si as usize]));
    }
    Some(ws + d)
}

#[test]
fn the_shaders_early_stopping_scan_gives_the_full_scans_distance() {
    // The heart, and a ring of many short segments (long lists at one distance), over and past the domain,
    // against limits from far below to far above the distance, scaled and not.
    let ring: Vec<[f64; 2]> = (0..=600)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / 600.0;
            [t.cos(), t.sin()]
        })
        .collect();
    let (mut stopped, mut proven) = (0usize, 0usize);
    for paths in [vec![heart()], vec![ring]] {
        let o = Outline::from_paths(&paths).unwrap();
        let (v, l) = o.gpu_data();
        for p in probes() {
            let w = [p[0] as f32, p[1] as f32];
            for size in [None, Some(0.37f32), Some(2.5)] {
                let full = shader_scan(&v, l, w, 0.0, size, false).unwrap();
                let scaled = size.map_or(full, |s| full * s);
                for f in [0.0f32, 0.25, 0.9, 0.999, 1.0, 1.001, 1.1, 4.0, 1e30] {
                    let limit = scaled * f;
                    match shader_scan(&v, l, w, limit, size, true) {
                        // The same bits: the caller's minimum is then the full scan's.
                        Some(d) => {
                            assert_eq!(d.to_bits(), full.to_bits(), "at {w:?}, size {size:?}, limit {limit}");
                            stopped += 1;
                        }
                        // Proven: the full scan's scaled distance is at least the limit, so the minimum keeps it.
                        None => {
                            assert!(scaled >= limit, "at {w:?}, size {size:?}: proven {limit} over {scaled}");
                            proven += 1;
                        }
                    }
                }
            }
        }
    }
    // Both ways of stopping were exercised.
    assert!(stopped > 1000 && proven > 1000, "stopped {stopped}, proven {proven}");
}

/// `scan_len` reads what the shader's scan reads, stopped only by its own bound, wherever a point is
/// (the shader's twin above, counting its reads), and never more than the cell's list.
#[test]
fn the_scan_length_is_the_shaders() {
    let ring: Vec<[f64; 2]> = (0..=600)
        .map(|k| (std::f64::consts::TAU * f64::from(k % 600) / 600.0).sin_cos())
        .map(|(s, c)| [c, s])
        .collect();
    for paths in [vec![heart()], vec![ring]] {
        let o = Outline::from_paths(&paths).unwrap();
        for p in probes() {
            let read = o.scan_len(p[0], p[1]);
            assert!(read >= 1 && read <= o.longest_cell(), "at {p:?}: {read}");
            // The f64 scan reads past the f32 one by at most the entries the two round to one side of the stop.
            let (v, l) = o.gpu_data();
            let mut count = 0;
            let _ = shader_scan_counting(&v, l, [p[0] as f32, p[1] as f32], &mut count);
            assert!(
                read.abs_diff(count) <= 2,
                "at {p:?}: {read} against the shader's {count}"
            );
        }
    }
}

/// The shader's scan with its own stop only, counting the entries it reads.
fn shader_scan_counting(v: &[[f32; 4]], l: GpuLayout, w: [f32; 2], count: &mut usize) -> f32 {
    let dom = DOMAIN as f32;
    let q = [w[0].clamp(-dom, dom), w[1].clamp(-dom, dom)];
    let cell_w = 2.0 * dom / GRID as f32;
    let c = |x: f32| (((x + dom) / cell_w).floor().max(0.0) as usize).min(GRID - 1);
    let (cx, cy) = (c(q[0]), c(q[1]));
    let ci = cy * GRID + cx;
    let cv = v[l.cells as usize + ci / 2];
    let (start, n) = if ci.is_multiple_of(2) {
        (cv[0], cv[1])
    } else {
        (cv[2], cv[3])
    };
    let center = [
        (cx as f32 + 0.5) * cell_w - dom,
        (cy as f32 + 0.5) * cell_w - dom,
    ];
    let rq = (q[0] - center[0]).hypot(q[1] - center[1]) + SKIP_MARGIN as f32;
    let mut d = 3.0e38f32;
    for k in 0..n as usize {
        let j = start as usize + k;
        let e = v[l.idx as usize + j / 2];
        let (si, near) = if j.is_multiple_of(2) {
            (e[0], e[1])
        } else {
            (e[2], e[3])
        };
        if near - rq >= d {
            break;
        }
        *count += 1;
        let s = v[l.segs as usize + si as usize];
        let (abx, aby) = (s[2] - s[0], s[3] - s[1]);
        let (apx, apy) = (q[0] - s[0], q[1] - s[1]);
        let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        d = d.min((apx - abx * t).hypot(apy - aby * t));
    }
    d
}

/// Along orbits, the running minimum stops most scans: an orbit that comes near the outline reads far
/// less than its cells' lists afterwards, and its average is under `mean_scan`'s; an orbit that stays at
/// a ring's center under a large trap never comes near and reads every list whole.
#[test]
fn the_orbit_scan_stops_on_the_running_minimum() {
    let ring: Vec<[f64; 2]> = (0..=1000)
        .map(|k| (std::f64::consts::TAU * f64::from(k % 1000) / 1000.0).sin_cos())
        .map(|(s, c)| [c, s])
        .collect();
    let o = Outline::from_paths(&[ring]).unwrap();
    let longest = o.longest_cell() as f64;
    // An orbit circling at half the ring's radius, with and without a first step on the ring: once it has
    // touched the ring, no later step can come nearer, and each stops before it reads an entry.
    let circling: Vec<[f64; 2]> = (0..500)
        .map(|k| (f64::from(k) * 0.37).sin_cos())
        .map(|(s, c)| [0.5 * c, 0.5 * s])
        .collect();
    let touching: Vec<[f64; 2]> = std::iter::once([1.0, 0.0])
        .chain(circling.iter().copied())
        .collect();
    let apart = o.orbit_scan([0.0, 0.0], 0.0, 1.0, std::slice::from_ref(&circling));
    let after = o.orbit_scan([0.0, 0.0], 0.0, 1.0, std::slice::from_ref(&touching));
    assert!(
        after < 1.0 && after * 5.0 < apart,
        "{after} after touching, {apart} apart"
    );
    // An orbit that stays at the center never comes near and reads every list whole.
    let still: Vec<[f64; 2]> = (0..500)
        .map(|k| {
            [
                1e-3 * (f64::from(k) * 0.1).cos(),
                1e-3 * (f64::from(k) * 0.1).sin(),
            ]
        })
        .collect();
    let centered = o.orbit_scan([0.0, 0.0], 0.0, 1.0, std::slice::from_ref(&still));
    assert!(centered >= 0.9 * longest, "{centered} of {longest}");
    assert_eq!(
        o.orbit_scan([0.0, 0.0], 0.0, 0.0, std::slice::from_ref(&circling)),
        longest
    );
    assert_eq!(o.orbit_scan([0.0, 0.0], 0.0, 1.0, &[]), 0.0);
}

/// The average scan where orbits can be: at a ring's center under a trap a hundred times its size
/// every point reads its whole list, and the average is the longest list; under the unit trap the
/// scan stops early almost everywhere, and the average is far under it. An unusable size prices the
/// longest list.
#[test]
fn the_mean_scan_follows_where_orbits_are() {
    let ring: Vec<[f64; 2]> = (0..=1000)
        .map(|k| (std::f64::consts::TAU * f64::from(k % 1000) / 1000.0).sin_cos())
        .map(|(s, c)| [c, s])
        .collect();
    let o = Outline::from_paths(&[ring]).unwrap();
    let longest = o.longest_cell() as f64;
    let centered = o.mean_scan([0.0, 0.0], 0.0, 100.0);
    assert!(centered >= 0.9 * longest, "{centered} of {longest}");
    let unit = o.mean_scan([0.0, 0.0], 0.0, 1.0);
    assert!(unit < 0.5 * longest && unit >= 1.0, "{unit} of {longest}");
    // Turned about its own center, a ring reads the same.
    assert!((o.mean_scan([0.0, 0.0], 37.0, 1.0) - unit).abs() < 0.05 * unit);
    assert_eq!(o.mean_scan([0.0, 0.0], 0.0, 0.0), longest);
    assert_eq!(o.mean_scan([0.0, 0.0], 0.0, f64::NAN), longest);
}
