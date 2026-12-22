use super::*;
use fractadyne_gpu::subgroups::{SubgroupReport, SubgroupRun};

fn offered(forms: Vec<(&'static str, Result<(), String>)>, run: Option<Result<SubgroupRun, String>>) -> SubgroupReport {
    SubgroupReport { feature: true, vertex: false, barrier: true, min_size: 32, max_size: 32, forms, run }
}

#[test]
fn an_adapter_without_subgroups_says_so_in_one_line() {
    let r = SubgroupReport {
        feature: false,
        vertex: false,
        barrier: false,
        min_size: 0,
        max_size: 0,
        forms: vec![],
        run: None,
    };
    let l = subgroup_lines(&r);
    assert_eq!(l.len(), 1);
    assert!(l[0].contains("NOT offered"), "{l:?}");
}

#[test]
fn every_form_and_the_pass_get_a_line() {
    let run = SubgroupRun {
        pixels: 4096,
        sizes: vec![32],
        active_min: 32,
        active_mean: 32.0,
        active_max: 32,
        full_share: 1.0,
        ballot_agrees: true,
    };
    let r = offered(
        vec![
            ("ops + built-ins", Ok(())),
            ("ops only", Ok(())),
            ("with `enable subgroups;`", Err("unknown enable-extension `subgroups`".into())),
        ],
        Some(Ok(run)),
    );
    let l = subgroup_lines(&r);
    assert_eq!(l.len(), 5, "{l:?}");
    assert!(l[0].contains("offered") && l[0].contains("32..32") && l[0].contains("barrier yes"), "{}", l[0]);
    assert!(l[1].ends_with("ops + built-ins: compiles"), "{}", l[1]);
    assert!(l[3].contains("refused") && l[3].contains("enable-extension"), "{}", l[3]);
    assert!(l[4].contains("4096 px") && l[4].contains("[32]") && l[4].contains("100.0%") && l[4].contains("agrees"), "{}", l[4]);
}

#[test]
fn a_disagreeing_ballot_and_a_failed_pass_are_loud() {
    let bad = SubgroupRun {
        pixels: 2,
        sizes: vec![64],
        active_min: 63,
        active_mean: 63.5,
        active_max: 64,
        full_share: 0.5,
        ballot_agrees: false,
    };
    let l = subgroup_lines(&offered(vec![("ops + built-ins", Ok(()))], Some(Ok(bad))));
    assert!(l.last().unwrap().contains("DISAGREES"), "{l:?}");
    let l = subgroup_lines(&offered(vec![("ops + built-ins", Ok(()))], Some(Err("device lost".into()))));
    assert!(l.last().unwrap().contains("failed — device lost"), "{l:?}");
    let l = subgroup_lines(&offered(vec![("ops + built-ins", Err("x".into()))], None));
    assert!(l.last().unwrap().contains("no form compiled"), "{l:?}");
}

#[test]
fn the_storage_line_says_what_the_app_takes_and_what_the_whole_binding_allows() {
    // A Vulkan adapter offering the u32 maximum: the app takes 1 GiB.
    let l = storage_limit_line(u32::MAX, u64::MAX);
    assert!(l.contains("binding limit 4.00 GiB (buffer limit none)"), "{l}");
    assert!(l.contains("the app takes 1.00 GiB"), "{l}");
    // The cap the app logs at startup for 1 GiB, and what the whole binding would make of it.
    assert!(l.contains("orbit cap 6.10M"), "{l}");
    assert!(l.contains("would allow 24.40M"), "{l}");
    // A lesser adapter: the app takes all of it, and the two caps agree.
    let small = storage_limit_line(128 << 20, 256 << 20);
    assert!(small.contains("the app takes 0.12 GiB"), "{small}");
    let caps: Vec<&str> = small.split(" samples").collect();
    assert!(small.ends_with(caps[0].rsplit(' ').next().unwrap()), "{small}");
}

#[test]
fn the_orbit_cap_formula_is_the_one_the_app_starts_with() {
    use crate::render::orbit_len_cap_for;
    // Literal on purpose: the length the app runs with, not the formula again.
    assert_eq!(orbit_len_cap_for(1 << 30), 6_096_709);
    assert_eq!(orbit_len_cap_for(u32::MAX as u64), 24_399_127);
    // The floor holds on a tiny limit.
    assert_eq!(orbit_len_cap_for(1024), 4096);
}
