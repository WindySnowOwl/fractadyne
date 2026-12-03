//! The grid a value picture is judged on (`value_grid`, `value_grid_diff`): texel by texel up to 32
//! across, averaged down past that, the middle 60% of each axis.

use super::*;

fn flat(res: [u32; 2], v: f64) -> Vec<f64> {
    vec![v; res[0] as usize * res[1] as usize]
}

#[test]
fn a_picture_of_32_or_fewer_across_is_judged_texel_by_texel() {
    assert_eq!(value_grid([32, 23]), [32, 23]);
    assert_eq!(value_grid([32, 24]), [32, 24]);
    assert_eq!(value_grid([20, 15]), [20, 15]);
    // One texel 64 levels off inside the window: its full share, as before the grid.
    let res = [32, 24];
    let a = flat(res, 100.0);
    let mut b = a.clone();
    b[12 * 32 + 16] = 164.0;
    let window = (24 * 4 / 5 - 24 / 5) * (32 * 4 / 5 - 32 / 5);
    let got = value_grid_diff(&a, &b, res).unwrap();
    assert!((got - 64.0 / window as f64).abs() < 1e-9, "{got}");
}

#[test]
fn a_larger_picture_is_averaged_down_to_32_across_its_own_aspect() {
    assert_eq!(value_grid([64, 46]), [32, 23]);
    assert_eq!(value_grid([128, 93]), [32, 23]);
    assert_eq!(value_grid([128, 96]), [32, 24]);
    assert_eq!(value_grid([975, 714]), [32, 23]);
}

#[test]
fn a_lone_texel_counts_for_its_share_of_its_cell() {
    // At 128x96 a cell is 4x4 texels: one texel 64 levels off moves its cell by 4, the same picture's
    // judgment as a 32x24 picture with that cell 4 off.
    let res = [128, 96];
    let a = flat(res, 100.0);
    let mut b = a.clone();
    b[50 * 128 + 64] = 164.0;
    let window = (24 * 4 / 5 - 24 / 5) * (32 * 4 / 5 - 32 / 5);
    let got = value_grid_diff(&a, &b, res).unwrap();
    assert!((got - 4.0 / window as f64).abs() < 1e-9, "{got}");
}

#[test]
fn a_shift_of_the_whole_picture_reads_the_same_at_every_size() {
    for res in [[32, 24], [64, 48], [128, 93], [256, 187], [975, 714]] {
        let got = value_grid_diff(&flat(res, 90.0), &flat(res, 100.0), res).unwrap();
        assert!((got - 10.0).abs() < 1e-9, "{res:?}: {got}");
    }
}

#[test]
fn a_panel_at_the_right_edge_stays_out_of_the_window() {
    // The panel of 2026-12-02 started ~78.5% across: at 128x93 texel by texel its first columns
    // fell inside the window (to 80%); on the 32-across grid they do not (to 78.1%).
    let res = [128, 93];
    let a = flat(res, 100.0);
    let mut b = a.clone();
    for y in 0..93 {
        for x in 101..128 {
            b[y * 128 + x] = 230.0;
        }
    }
    assert_eq!(value_grid_diff(&a, &b, res), Some(0.0));
}

#[test]
fn too_small_or_too_short_is_no_reading() {
    assert_eq!(value_grid_diff(&flat([4, 4], 1.0), &flat([4, 4], 1.0), [4, 4]), None);
    let res = [32, 24];
    assert_eq!(value_grid_diff(&flat(res, 1.0)[..100], &flat(res, 1.0), res), None);
    assert_eq!(exports_apart(&[0u8; 32 * 24 * 4], &[0u8; 10], res), None);
}

#[test]
fn two_exports_apart_reads_luma_on_the_same_grid() {
    let res = [64u32, 48u32];
    let n = 64 * 48;
    let a: Vec<u8> = (0..n).flat_map(|_| [100u8, 100, 100, 255]).collect();
    let b: Vec<u8> = (0..n).flat_map(|_| [110u8, 110, 110, 255]).collect();
    let got = exports_apart(&a, &b, res).unwrap();
    assert!((got - 10.0).abs() < 1e-6, "{got}");
}
