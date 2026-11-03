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
