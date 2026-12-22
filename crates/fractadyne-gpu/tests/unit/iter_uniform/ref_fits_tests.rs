//! What a reference buffer holds of an upload longer than itself (`slots_that_fit`, `ref_fits`), and
//! that a live frame turns off each part the buffer had no room for.
use super::{ref_fits, slots_that_fit, RefFits};
use crate::MandelbrotParams;
use std::sync::Arc;

#[test]
fn a_part_is_cut_at_the_buffers_end() {
    assert_eq!(slots_that_fit(0, 100, 100), 100);
    assert_eq!(slots_that_fit(60, 40, 100), 40, "ending exactly at the end");
    assert_eq!(slots_that_fit(60, 41, 100), 40, "one slot too many");
    assert_eq!(slots_that_fit(100, 5, 100), 0, "starting at the end");
    assert_eq!(slots_that_fit(250, 5, 100), 0, "starting past it");
    assert_eq!(slots_that_fit(60, 0, 100), 0, "nothing to place");
}

#[test]
fn a_part_that_is_not_whole_is_not_read() {
    // An orbit of 10, a tree of 100, a u-space tree of 20, an outline of 30: 160 slots.
    let at = |cap| ref_fits(10, 100, 20, (130, 30), cap);
    assert_eq!(at(160), RefFits { tree: true, rn_tree: true, outline: true });
    assert_eq!(at(159), RefFits { tree: true, rn_tree: true, outline: false });
    assert_eq!(at(130), RefFits { tree: true, rn_tree: true, outline: false });
    assert_eq!(at(129), RefFits { tree: true, rn_tree: false, outline: false });
    assert_eq!(at(110), RefFits { tree: true, rn_tree: false, outline: false });
    assert_eq!(at(109), RefFits { tree: false, rn_tree: false, outline: false });
}

#[test]
fn a_part_that_is_absent_always_fits() {
    // A frame without trees or outline must keep its uniform as it was, however full the buffer.
    assert_eq!(ref_fits(10, 0, 0, (10, 0), 10), RefFits { tree: true, rn_tree: true, outline: true });
    assert_eq!(ref_fits(0, 0, 0, (0, 0), 1), RefFits { tree: true, rn_tree: true, outline: true });
}

/// A live frame of a real orbit and its real trees: the parts in the order it uploads them, and the
/// step's uniform without its tree when that had no room.
#[test]
fn a_live_frame_leaves_out_the_trees_that_do_not_fit() {
    let (len, step) = (101u32, 10u32);
    let k = (len - 1) / step;
    let rn_nodes = fractadyne_core::renorm_bla_nodes(k) * fractadyne_core::BLA_NODE_VEC4S;
    let p = MandelbrotParams {
        orbit: Arc::new(vec![[0.0; 4]; len as usize]),
        orbit_len: len,
        bla: Arc::new(vec![[0.0; 4]; 1000]),
        bla_on: 1,
        rn: crate::Renorm { len: step, ..Default::default() },
        rn_bla: Arc::new(vec![[0.0; 4]; rn_nodes]),
        ..Default::default()
    };
    assert_eq!(p.rn_bla_k(), k, "the u-space tree is this orbit's");
    let all = u64::from(len) + 1000 + rn_nodes as u64;
    let fits = p.ref_fits(all);
    assert_eq!((fits.tree, fits.rn_tree), (true, true));
    let rn = p.rn_uniform(fits.rn_tree);
    assert_eq!((rn.bla_k, rn.bla_off), (k, 1 + 1000), "the tree starts after the BLA tree");
    let fits = p.ref_fits(all - 1);
    assert_eq!((fits.tree, fits.rn_tree), (true, false));
    let rn = p.rn_uniform(fits.rn_tree);
    assert_eq!((rn.bla_k, rn.bla_off, rn.len), (0, 0, step), "the step stays, without its tree");
    let fits = p.ref_fits(u64::from(len) + 999);
    assert_eq!((fits.tree, fits.rn_tree), (false, false));
}
