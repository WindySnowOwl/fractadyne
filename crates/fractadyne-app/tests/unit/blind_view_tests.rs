use super::*;

/// The notes line names the frame and the live reference, which a view file read back keeps beside
/// its center (`meta_get`, as a location is read).
#[test]
fn a_blind_views_notes_name_the_frame_and_the_reference() {
    let at = |s: &str| fractadyne_core::parse_bf_prec(s, 160).expect("a coordinate");
    let pt = [
        at("0.36858999078176656132208829224685866063"),
        at("0.11923147137764256777507885906235695407"),
    ];
    let notes = blind_view_notes(22905, 357, Some(&pt));
    // The point as the app writes coordinates (`to_decimal_string`: 3.68…e-1), to its precision.
    let x = fractadyne_core::to_decimal_string(&pt[0]);
    assert!(
        x.starts_with("3.6858999078176656132208829224685866") && x.ends_with("e-1"),
        "{x}"
    );
    assert!(
        notes.starts_with(&format!(
            "notes=frame budget blind at frame 22905; live reference len 357 at {x}, "
        )),
        "{notes}"
    );
    assert!(
        notes.ends_with('\n') && notes.matches('\n').count() == 1,
        "one line: {notes:?}"
    );
    let fdn = format!(
        "app=Fractadyne\nfractal=Mandelbrot\ncenter_re=0.25\ncenter_im=0\nzoom=1e32\n{notes}"
    );
    assert_eq!(meta_get(&fdn, "center_re"), "0.25");
    assert!(
        meta_get(&fdn, "notes").contains(&format!("len 357 at {x}")),
        "{fdn}"
    );
    assert_eq!(
        blind_view_notes(7, 0, None),
        "notes=frame budget blind at frame 7; live reference len 0 at (none recorded)\n"
    );
}
