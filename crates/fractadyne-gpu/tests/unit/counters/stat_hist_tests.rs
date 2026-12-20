use super::*;
use fractadyne_core::coloring::{BandTexture, StatFit, LAYER_CONTRAST_DEFAULT};

/// A histogram of `values` binned over `(lo, per)` exactly as the shader's `stat_bucket` bins them.
fn hist_of(values: &[f32], (lo, per): (f32, f32)) -> Vec<u32> {
    let mut h = vec![0u32; STAT_HIST_BUCKETS];
    for &v in values {
        let k = ((v - lo) * per)
            .floor()
            .clamp(0.0, (STAT_HIST_BUCKETS - 1) as f32) as usize;
        h[k] += 1;
    }
    h
}

/// The e4000 spiral's stripe average at 2^1661, as the prototype measured it (2026-12-09): most
/// values just above 0.0236, a tail up to 0.0261. 4,000 values, skewed as it is.
fn deep_spiral() -> Vec<f32> {
    (0..4000)
        .map(|i| 0.02362 + 0.00252 * (i as f32 / 3999.0).powi(4))
        .collect()
}

/// The values' exact median and 1st and 99th percentiles.
fn exact(v: &[f32]) -> (f32, f32, f32) {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    let q = |p: f64| s[(p * (s.len() - 1) as f64).round() as usize];
    (q(0.5), q(0.01), q(0.99))
}

/// ⭐The case it exists for: a spread of a few thousandths, which the whole range holds in two
/// buckets. The first reading is coarse and says so; the range it sets resolves the next.
#[test]
fn a_narrow_spread_is_resolved_by_the_second_reading() {
    let v = deep_spiral();
    let full = StatHistRange::full();
    let first = stat_reading(&hist_of(&v, full), full).expect("a reading");
    assert!(!first.resolved && !first.ran_off, "{first:?}");
    let next = next_stat_range(Some(&first), full);
    assert!(next.1 > 20.0 * full.1, "the range narrows: {next:?}");
    let second = stat_reading(&hist_of(&v, next), next).expect("a reading");
    assert!(second.resolved, "{second:?}");
    // The range it sets holds it again, about three times its spread: the steady state, within 2%
    // of the spread of the exact quantiles.
    let third = next_stat_range(Some(&second), next);
    let again = stat_reading(&hist_of(&v, third), third).expect("a reading");
    assert!(again.resolved, "{again:?}");
    let (median, p1, p99) = exact(&v);
    let width = p99 - p1;
    for (got, want) in [(again.median, median), (again.p1, p1), (again.p99, p99)] {
        assert!(
            (got - want).abs() < 0.02 * width,
            "{got} for {want} (spread {width})"
        );
    }
}

/// A reading that ran off its range (the view moved: 1% or more past an end) sends the next frames
/// back to the whole range, as does no reading at all.
#[test]
fn a_reading_that_ran_off_goes_back_to_the_whole_range() {
    let narrow = (0.02, STAT_HIST_BUCKETS as f32 / 0.01);
    let v: Vec<f32> = (0..1000).map(|i| 0.4 + 0.2 * i as f32 / 999.0).collect();
    let r = stat_reading(&hist_of(&v, narrow), narrow).expect("a reading");
    assert!(r.ran_off && !r.resolved, "{r:?}");
    assert_eq!(next_stat_range(Some(&r), narrow), StatHistRange::full());
    assert_eq!(next_stat_range(None, narrow), StatHistRange::full());
}

/// The seahorse valley's spread (0.37 to 0.62) is resolved over the whole range at once.
#[test]
fn a_wide_spread_is_resolved_at_once() {
    let v: Vec<f32> = (0..2000).map(|i| 0.37 + 0.25 * i as f32 / 1999.0).collect();
    let full = StatHistRange::full();
    let r = stat_reading(&hist_of(&v, full), full).expect("a reading");
    assert!(r.resolved, "{r:?}");
    assert!(
        (r.median - 0.495).abs() < 0.01 && (r.p99 - r.p1 - 0.245).abs() < 0.01,
        "{r:?}"
    );
    // Its window is centered on the median, its 1st to 99th percentiles wide.
    let (lo, hi) = r.window();
    assert!(((lo + hi) / 2.0 - r.median).abs() < 1e-6 && ((hi - lo) - (r.p99 - r.p1)).abs() < 1e-6);
}

/// Too few escaped pixels, or a lane binned over nothing: no reading.
#[test]
fn too_few_samples_read_nothing() {
    let full = StatHistRange::full();
    assert_eq!(stat_reading(&hist_of(&[0.5; 63], full), full), None);
    assert_eq!(stat_reading(&hist_of(&[0.5; 500], full), (0.0, 0.0)), None);
    assert!(stat_reading(&hist_of(&[0.5; 64], full), full).is_some());
}

/// A lane not counted is a zero `per` in the shader's row.
#[test]
fn the_row_says_which_lanes_are_counted() {
    let r = StatHistRange {
        lanes: [None, Some((0.25, 1000.0))],
    };
    assert_eq!(r.row(), [0.0, 0.0, 0.25, 1000.0]);
}

/// The layer, the bump and the gloss draw a statistic about its fit when there is one: the
/// median the gray's middle, and the default contrast stretching the 1st to 99th percentiles onto
/// 0 to 1 (a user's contrast relative to that); with none, about the fixed center at the contrast
/// as it is.
#[test]
fn the_color_words_take_the_fit() {
    let smooth = fractadyne_core::coloring::ColorMethod::Smooth.gpu_id();
    let layer = StatLayering {
        statistic: BandTexture::Stripe,
        contrast: 8.0,
        opacity: 1.0,
        ..Default::default()
    };
    let none = StatFits::default();
    let (_, _, contrast, _, center) = stat_layer_words(smooth, layer, &none);
    assert_eq!((contrast, center), (8.0, 0.5));
    let fit = StatFit {
        center: 0.0245,
        width: 0.0025,
    };
    let fits: StatFits = [Some(fit), None];
    let (_, _, contrast, _, center) = stat_layer_words(smooth, layer, &fits);
    assert_eq!(center, 0.0245);
    assert!(
        (contrast - 8.0 / (LAYER_CONTRAST_DEFAULT * 0.0025)).abs() < 1e-3,
        "{contrast}"
    );
    // The triangle's lane is the second; the stripe's fit does not reach it.
    let tri = StatBump {
        statistic: BandTexture::Triangle,
        height: 6.0,
    };
    assert_eq!(
        stat_bump_words(smooth, tri, &fits),
        (2, 6.0, 0.34, LAYER_CONTRAST_DEFAULT)
    );
    let gloss = StatGloss {
        statistic: BandTexture::Stripe,
        amount: 1.0,
    };
    let (_, _, c, k) = stat_gloss_words(smooth, gloss, &fits);
    assert_eq!(c, 0.0245);
    assert!((k - 1.0 / 0.0025).abs() < 1e-2, "{k}");
    // Which lanes a frame draws, and so counts.
    assert_eq!(
        stat_fit_lanes(smooth, layer, tri, StatGloss::default()),
        [true, true]
    );
    assert_eq!(
        stat_fit_lanes(smooth, StatLayering::default(), StatBump::default(), gloss),
        [true, false]
    );
    let trap = fractadyne_core::coloring::ColorMethod::OrbitTrap.gpu_id();
    assert_eq!(stat_fit_lanes(trap, layer, tri, gloss), [false, false]);
}

/// The slots follow the count base's, and the shader's constants, its row and its four escape
/// sites say the same.
#[test]
fn the_slots_agree_with_the_shader() {
    assert_eq!(CTR_STAT_HIST, CTR_BELOW_BASE + 1);
    assert_eq!(COUNTER_SLOTS, CTR_STAT_HIST + 2 * STAT_HIST_BUCKETS);
    let wgsl = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mandelbrot.wgsl"));
    assert!(wgsl.contains(&format!("const CTR_STAT_HIST: u32 = {CTR_STAT_HIST}u;")));
    assert!(wgsl.contains(&format!(
        "const STAT_HIST_BUCKETS: u32 = {STAT_HIST_BUCKETS}u;"
    )));
    assert_eq!(
        wgsl.matches("stat_hist_commit(aux_out, gx, gy);").count(),
        3
    );
    assert_eq!(wgsl.matches("stat_hist_commit(o.aux, gx, gy);").count(), 1);
    assert!(
        wgsl.contains("    stat_hist: vec4<f32>,\n")
            || wgsl.contains("    stat_hist: vec4<f32>,\r\n")
    );
}
