use super::*;

#[test]
fn full_subgroups_read_as_full_and_the_ballot_agrees() {
    // Two subgroups of 32, every lane active, as a fullscreen pass mostly gives.
    let px: Vec<[u32; 4]> = (0..64).map(|i| [32, 32, 32, if i < 32 { 0 } else { 32 }]).collect();
    let r = summarize(&px);
    assert_eq!(r.pixels, 64);
    assert_eq!(r.sizes, vec![32]);
    assert_eq!((r.active_min, r.active_max), (32, 32));
    assert!((r.active_mean - 32.0).abs() < 1e-12);
    assert!((r.full_share - 1.0).abs() < 1e-12);
    assert!(r.ballot_agrees);
}

#[test]
fn a_partial_subgroup_lowers_the_full_share_and_the_mean() {
    // 32 pixels in a full wave of 32, 8 in a wave of 32 with only 8 lanes active (a triangle edge).
    let mut px: Vec<[u32; 4]> = vec![[32, 32, 32, 0]; 32];
    px.extend(std::iter::repeat([8, 32, 8, 0]).take(8));
    let r = summarize(&px);
    assert_eq!((r.active_min, r.active_max), (8, 32));
    assert!((r.full_share - 32.0 / 40.0).abs() < 1e-12);
    assert!((r.active_mean - (32.0 * 32.0 + 8.0 * 8.0) / 40.0).abs() < 1e-9);
}

#[test]
fn a_ballot_that_disagrees_anywhere_is_reported() {
    let px = vec![[64, 64, 64, 0], [64, 64, 63, 0]];
    assert!(!summarize(&px).ballot_agrees);
}

#[test]
fn the_ops_only_form_has_no_size_so_nothing_reads_as_full() {
    // Without the built-ins the size column is 0: a wave cannot be called full.
    let px = vec![[32, 0, 32, 5]; 4];
    let r = summarize(&px);
    assert_eq!(r.sizes, vec![0]);
    assert_eq!(r.full_share, 0.0);
    assert!(r.ballot_agrees);
}

#[test]
fn several_subgroup_sizes_are_all_listed() {
    // AMD can run a fragment pass in waves of 32 or 64.
    let px = vec![[32, 32, 32, 0], [64, 64, 64, 0], [32, 32, 32, 0]];
    assert_eq!(summarize(&px).sizes, vec![32, 64]);
}

#[test]
fn a_validation_error_reads_as_its_reason() {
    // wgpu 24's text for the probe's first run on the RTX 3080 (2026-11-03), naga's excerpt included.
    let text = "Validation Error\n\nCaused by:\n  In Device::create_shader_module, label = 'gputest.subgroups'\n    \n    Shader 'gputest.subgroups' parsing error: name `active` is a reserved keyword\n    ┌─ wgsl:13:9\n    │\n 13 │     let active = subgroupAdd(1u);\n    │         ^^^^^^ definition of `active`\n";
    assert_eq!(error_reason(text), "Shader 'gputest.subgroups' parsing error: name `active` is a reserved keyword");
    // Text with no wrapper at all comes back as it is.
    assert_eq!(error_reason("device lost"), "device lost");
}
