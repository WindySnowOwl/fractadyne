use crate::{atlas_tap_stride, atlas_taps};

/// The samples a row of one pixel's block the color pass reads (`fs_color`'s tap loop): texels
/// `first, first + stride, …` below `n`, `first` = stride / 2.
fn taps_a_row(n: u32, stride: u32) -> u32 {
    let stride = stride.clamp(1, n.max(1));
    (stride / 2..n).step_by(stride as usize).count() as u32
}

/// A palette-browser thumbnail reads at most 2×2 samples a pixel, whatever the view's supersampling
/// (2026-11-15: all 64 at 8x were ~2e9 colorings for one pane's atlas, a second of GPU time), and
/// every sample at ss ≤ 2, so those thumbnails are the bytes they were.
#[test]
fn a_thumbnail_reads_at_most_two_by_two_samples_and_all_of_them_up_to_ss_2() {
    for ss in 1..=16 {
        let stride = atlas_tap_stride(ss);
        let n = taps_a_row(ss, stride);
        assert!((1..=2).contains(&n), "ss {ss}: stride {stride} reads {n} a row");
        if ss <= 2 {
            assert_eq!((stride, n), (1, ss), "ss {ss}: every sample, as before");
        }
    }
    // ss 8: texels 2 and 6 of each row of eight, centered on the block.
    assert_eq!(atlas_tap_stride(8), 4);
    assert_eq!((4 / 2..8).step_by(4).collect::<Vec<u32>>(), vec![2, 6]);
    // The view's own passes leave it at 0: every texel, from the first.
    assert_eq!(taps_a_row(8, 0), 8);
}

/// `atlas_taps`, which sizes the app's batches of thumbnails, against `fs_color`'s loop written out:
/// its box (`taps`), the one more a half overhang takes (`n`), and the stride.
#[test]
fn a_thumbnails_texel_count_is_what_the_color_pass_reads() {
    for ss in 1..=16u32 {
        for aa_filter in 0..=16u32 {
            let taps = ss.max(aa_filter.max(1));
            let n = taps + ((taps - ss) & 1);
            let row = taps_a_row(n, atlas_tap_stride(ss));
            assert_eq!(atlas_taps(ss, aa_filter), row * row, "ss {ss}, box {aa_filter}");
        }
    }
    // Supersampled 1 to 8 times, with no wider box.
    assert_eq!((1..=8).map(|ss| atlas_taps(ss, 1)).collect::<Vec<u32>>(), [1, 4, 1, 4, 4, 4, 4, 4]);
    // A frame below the display's resolution, its box wider than a pixel: 6 and half a texel each side.
    assert_eq!(atlas_taps(1, 6), 49);
    assert_eq!(atlas_taps(0, 0), 1);
}
