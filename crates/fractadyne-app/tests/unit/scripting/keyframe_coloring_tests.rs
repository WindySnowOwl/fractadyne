//! A keyframe's coloring (format 6; the coloring showcase tour): `[render.coloring]`'s keys, each
//! replacing the setting when the camera arrives and held until a later keyframe changes it, checked
//! as `[render.coloring]` is, and put on over the tour's own start without touching the palette.

use super::parse_tour_text;

fn tour(version: u32, body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = {version}\nname = \"t\"\n{body}"))
}

fn keys(p: &super::Playback, t: f64) -> Vec<(String, String)> {
    p.sample(t)
        .coloring
        .map(|c| c.as_ref().clone())
        .unwrap_or_default()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Stepped at the keyframe's arrival (the glide toward it keeps the one before), each key held until
/// a later keyframe names it again; a keyframe naming none inherits all.
#[test]
fn a_keyframe_coloring_steps_and_is_inherited() {
    let p = tour(
        6,
        "[[keyframe]]\nt = 0.0\nzoom = 2\nhold = 1.0\n\
         [[keyframe]]\nt = 3.0\nhold = 1.0\ncoloring = { method = \"stripe\", stripe_freq = 9 }\n\
         [[keyframe]]\nt = 5.0\nhold = 1.0\n[keyframe.coloring]\nmethod = \"orbit-shape\"\norbit_shape = \"swirl\"\n\
         [[keyframe]]\nt = 7.0\nzoom = 4\n",
    )
    .expect("a coloring tour parses");
    assert!(
        p.sample(0.5).coloring.is_none(),
        "none before a keyframe names one"
    );
    assert!(
        p.sample(2.0).coloring.is_none(),
        "the glide toward a keyframe keeps the one before"
    );
    assert_eq!(
        keys(&p, 3.5),
        pairs(&[("method", "stripe"), ("stripe_freq", "9")])
    );
    assert_eq!(
        keys(&p, 5.5),
        pairs(&[
            ("stripe_freq", "9"),
            ("method", "orbit-shape"),
            ("orbit_shape", "swirl")
        ])
    );
    assert_eq!(
        keys(&p, 7.0),
        keys(&p, 5.5),
        "inherited by a keyframe that names none"
    );
}

/// Format 6's: an older script is refused rather than played in one coloring, and a key the table
/// does not have, or a value it cannot read, names the keyframe.
#[test]
fn a_keyframe_coloring_is_checked() {
    let body = "[[keyframe]]\nid = \"k\"\nt = 0.0\ncoloring = { method = \"stripe\" }\n";
    let e = tour(5, body).err().expect("format 5 refuses it");
    assert!(
        e.contains("keyframe k") && e.contains("format_version = 6"),
        "{e}"
    );
    let e = tour(
        6,
        "[[keyframe]]\nid = \"k\"\nt = 0.0\ncoloring = { methd = \"stripe\" }\n",
    )
    .err()
    .expect("an unknown key");
    assert!(e.contains("keyframe k: coloring has no key `methd`"), "{e}");
    let e = tour(
        6,
        "[[keyframe]]\nid = \"k\"\nt = 0.0\ncoloring = { method = \"plaid\" }\n",
    )
    .err()
    .expect("an unreadable value");
    assert!(e.contains("keyframe k: coloring method"), "{e}");
}

/// What a keyframe's coloring starts from: the table's settings of the tour's start, copied onto the
/// session's spec, which keeps its palette (`palette` sets that); every table field travels.
#[test]
fn the_table_fields_copy_and_the_palette_stays() {
    let mut from = fractadyne_state::ColoringSpec::default();
    let mut to = from.clone();
    for (k, v) in [
        ("method", "stripe"),
        ("stripe_freq", "11"),
        ("light", "1"),
        ("orbit_shape", "area"),
    ] {
        crate::coloring_fields::read_key(&mut from, k, v, &mut Vec::new());
    }
    from.palette_id = "ice".into();
    to.palette_id = "ember".into();
    crate::coloring_fields::copy_table_fields(&from, &mut to);
    assert_eq!(
        (
            to.color_method.as_str(),
            to.stripe_freq,
            to.light,
            to.orbit_shape.as_str()
        ),
        ("stripe", 11.0, true, "area")
    );
    assert_eq!(to.palette_id, "ember", "the palette is not the table's");
}
