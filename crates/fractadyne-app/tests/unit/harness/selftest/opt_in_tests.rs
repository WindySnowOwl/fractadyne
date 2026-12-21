use super::*;

/// The self-test's sources: selftest.rs and every file under selftest/, where the groups live
/// (a group that asked `want` or `opt_in` itself would not go through RUN_ORDER's loop).
fn sources() -> Vec<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/harness");
    let mut out = vec![std::fs::read_to_string(root.join("selftest.rs")).expect("selftest.rs")];
    for e in std::fs::read_dir(root.join("selftest")).expect("selftest/") {
        let p = e.expect("a directory entry").path();
        if p.extension().is_some_and(|x| x == "rs") {
            out.push(std::fs::read_to_string(&p).expect("a group file"));
        }
    }
    out
}

/// The names the sources pass to `call("…")` (`call(`, not the end of a longer name).
fn calls_of(call: &str) -> Vec<String> {
    let needle = [call, "(\""].concat(); // built, so this file's own text is not a match
    let mut out = Vec::new();
    for src in sources() {
        for (i, _) in src.match_indices(needle.as_str()) {
            if src[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &src[i + needle.len()..];
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
            if !name.is_empty() && rest[name.len()..].starts_with('"') {
                out.push(name);
            }
        }
    }
    out
}

/// RUN_ORDER's tags under `gate`.
fn gated(gate: Gate) -> Vec<&'static str> {
    RUN_ORDER.iter().filter(|g| g.1 == gate).map(|g| g.0).collect()
}

#[test]
fn every_opt_in_group_is_registered() {
    let runs: Vec<String> = gated(Gate::OptIn).into_iter().map(String::from).chain(calls_of("opt_in")).collect();
    let registered: Vec<&str> = OPT_IN_GROUPS.iter().map(|(g, _)| *g).collect();
    assert!(runs.len() >= 2, "found {runs:?}: the opt-in groups are not being read");
    for c in &runs {
        assert!(registered.contains(&c.as_str()), "the opt-in group {c} is not in OPT_IN_GROUPS: a full run would not say it skipped it");
    }
    for g in &registered {
        assert!(runs.iter().any(|c| c == g), "OPT_IN_GROUPS names {g}, which no opt-in group runs");
    }
}

/// ⭐`--selftest-list` is how a group is found to run on its own, so every group a bare run runs must
/// be in `groups()` and every entry must run something. Eight tags (colour-box, cycle-check, …) were
/// missing from the list until 2026-11-08, when it was kept by hand; it is derived from RUN_ORDER
/// since hygiene stage 7e, and the only `want("…")` calls left are AFTER_GROUPS'.
#[test]
fn every_want_group_is_listed() {
    let listed = groups();
    let calls = calls_of("want");
    let runs: Vec<String> = gated(Gate::Always).into_iter().map(String::from).chain(calls.iter().cloned()).collect();
    assert!(runs.len() >= 40, "found {} groups: RUN_ORDER is not being read", runs.len());
    for c in &runs {
        assert!(listed.contains(&c.as_str()), "the group {c} is not in groups(): --selftest-list does not show it");
    }
    for g in &listed {
        assert!(runs.iter().any(|c| c == g), "groups() names {g}, which no group runs");
    }
    let mut after = calls.clone();
    after.sort();
    let mut want_after: Vec<String> = AFTER_GROUPS.iter().map(|s| s.to_string()).collect();
    want_after.sort();
    assert_eq!(after, want_after, "a want(\"…\") call outside RUN_ORDER that AFTER_GROUPS does not name");
}

/// One file a group (hygiene stage 7e): every RUN_ORDER tag has `selftest/<tag>.rs`, `-` read as `_`.
#[test]
fn every_group_has_its_file() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/harness/selftest");
    for (tag, _, _) in RUN_ORDER {
        let f = dir.join(format!("{}.rs", tag.replace('-', "_")));
        assert!(f.exists(), "the group {tag} has no file {}", f.display());
    }
}

#[test]
fn each_card_is_judged_by_its_own_golden_set_and_blesses_its_own() {
    let g = std::env::temp_dir().join(format!("fd-golden-sets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&g);
    std::fs::create_dir_all(&g).unwrap();
    let (a, b) = ("NVIDIA GeForce RTX 3080", "AMD Radeon RX 6800 XT");
    let own_b = g.join("amd-radeon-rx-6800-xt");
    // No marker anywhere: the reference set, STRICT (a missing file never loosens the gate),
    // and the first bless writes the reference set.
    assert_eq!(golden_set_in(&g, b), GoldenSet { dir: g.clone(), strict: true, own: false });
    assert_eq!(bless_dir_in(&g, b, false), g);
    // The reference blessed on A: strict for A, cross-GPU for B — until B has a set of its own.
    std::fs::write(g.join("BLESSED-GPU.txt"), format!("{a}\n")).unwrap();
    assert_eq!(golden_set_in(&g, a), GoldenSet { dir: g.clone(), strict: true, own: false });
    assert_eq!(golden_set_in(&g, b), GoldenSet { dir: g.clone(), strict: false, own: false });
    // A bless on B writes B's own set; on A, the reference; only the flag moves the reference.
    assert_eq!(bless_dir_in(&g, b, false), own_b);
    assert_eq!(bless_dir_in(&g, a, false), g);
    assert_eq!(bless_dir_in(&g, b, true), g);
    // B's set counts only when its marker names B (a folder alone, or one naming another card,
    // is not B's set).
    std::fs::create_dir_all(&own_b).unwrap();
    assert!(!golden_set_in(&g, b).own);
    std::fs::write(own_b.join("BLESSED-GPU.txt"), a).unwrap();
    assert!(!golden_set_in(&g, b).own);
    std::fs::write(own_b.join("BLESSED-GPU.txt"), b).unwrap();
    assert_eq!(golden_set_in(&g, b), GoldenSet { dir: own_b.clone(), strict: true, own: true });
    assert_eq!(golden_set_in(&g, a), GoldenSet { dir: g.clone(), strict: true, own: false });
    let _ = std::fs::remove_dir_all(&g);
}

#[test]
fn a_run_names_the_opt_in_groups_it_did_not_run() {
    assert_eq!(opt_in_not_run(None), vec!["deep-location", "fe-df32-probe"]);
    assert_eq!(opt_in_not_run(Some("deep-location")), vec!["fe-df32-probe"]);
    assert_eq!(opt_in_not_run(Some("probe")), vec!["deep-location"]);
    // A filter naming an ordinary group runs no opt-in group either.
    assert_eq!(opt_in_not_run(Some("goldens")), vec!["deep-location", "fe-df32-probe"]);
}
