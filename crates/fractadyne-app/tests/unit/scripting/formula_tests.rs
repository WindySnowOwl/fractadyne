use super::parse_tour_text;
use crate::FractalKind;

fn tour(body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = 2\nname = \"t\"\n{body}"))
}

#[test]
fn a_keyframe_carries_a_custom_formula_and_later_ones_inherit_it() {
    let p = tour(
        "[[keyframe]]\nt = 0.0\nzoom = 1.0\nformula = '''\nt = sqr(z)\nz = t + p1*conj(t) + c'''\n\
         formula_params = [[0.25, -0.1]]\nhold = 1.0\n\
         [[keyframe]]\nt = 2.0\nzoom = 4.0\n",
    )
    .expect("a tour with a formula parses");
    let (a, b) = (p.sample(0.5), p.sample(2.0));
    assert_eq!(a.fractal, FractalKind::Custom, "a formula implies fractal = Custom");
    let c = a.custom.as_ref().expect("the frame carries its formula");
    assert_eq!(c.source, "t = sqr(z)\nz = t + p1*conj(t) + c");
    assert_eq!(c.params[0], (0.25, -0.1));
    assert_eq!(b.fractal, FractalKind::Custom, "inherited");
    assert!(std::sync::Arc::ptr_eq(c, b.custom.as_ref().unwrap()), "one compile, shared by both keyframes");
}

#[test]
fn parameters_alone_re_parameterize_the_formula_in_force() {
    let p = tour(
        "[[keyframe]]\nt = 0.0\nformula = \"z = z^3 - p1*z + c\"\nformula_params = [[0.5, 0.0]]\nhold = 1.0\n\
         [[keyframe]]\nt = 2.0\nformula_params = [[0.75, 0.0]]\nhold = 1.0\n\
         [[keyframe]]\nt = 4.0\nformula_params = [[0.5, 0.0]]\n",
    )
    .unwrap();
    let (a, b, c) = (p.sample(0.0), p.sample(2.5), p.sample(4.0));
    assert_eq!(b.custom.as_ref().unwrap().source, "z = z^3 - p1*z + c");
    assert_eq!(b.custom.as_ref().unwrap().params[0], (0.75, 0.0));
    // Stepped, not interpolated: a frame mid-glide shows the keyframe it left.
    assert_eq!(p.sample(1.5).custom.as_ref().unwrap().params[0], (0.5, 0.0));
    // Back to the first parameters: the SAME compiled formula, not a second one.
    assert!(std::sync::Arc::ptr_eq(a.custom.as_ref().unwrap(), c.custom.as_ref().unwrap()));
}

#[test]
fn a_built_in_family_after_a_formula_switches_away_and_back() {
    let p = tour(
        "[[keyframe]]\nt = 0.0\nformula = \"z = sin(z) + c\"\nhold = 1.0\n\
         [[keyframe]]\nt = 2.0\nfractal = \"Mandelbrot\"\nhold = 1.0\n\
         [[keyframe]]\nt = 4.0\nfractal = \"Custom\"\n",
    )
    .unwrap();
    assert_eq!(p.sample(2.5).fractal, FractalKind::Mandelbrot);
    assert_eq!(p.sample(4.0).fractal, FractalKind::Custom);
    assert_eq!(p.sample(4.0).custom.unwrap().source, "z = sin(z) + c", "fractal = Custom resumes the formula in force");
}

#[test]
fn what_a_tour_cannot_show_is_refused_with_the_keyframe_named() {
    let refused = |body: &str, says: &str| {
        let e = tour(body).err().unwrap_or_else(|| panic!("should be refused: {body}"));
        assert!(e.contains(says), "{e}");
    };
    refused("[[keyframe]]\nid = \"k\"\nt = 0.0\nfractal = \"Custom\"\n", "keyframe k: fractal = \"Custom\" needs a `formula`");
    refused(
        "[[keyframe]]\nid = \"k\"\nt = 0.0\nfractal = \"Mandelbrot\"\nformula = \"z = z^2 + c\"\n",
        "keyframe k: `formula` is a custom formula, but fractal = \"Mandelbrot\"",
    );
    refused("[[keyframe]]\nid = \"k\"\nt = 0.0\nformula_params = [[1.0, 0.0]]\n", "keyframe k: `formula_params` with no `formula`");
    refused("[[keyframe]]\nid = \"k\"\nt = 0.0\nformula = \"z = z^^2 + c\"\n", "keyframe k: the formula does not compile");
    refused(
        "[[keyframe]]\nid = \"k\"\nt = 0.0\nformula = \"z = z^2 + c\"\n\
         formula_params = [[1.0, 0.0], [1.0, 0.0], [1.0, 0.0], [1.0, 0.0], [1.0, 0.0], [1.0, 0.0]]\n",
        "keyframe k: 6 formula parameters",
    );
    refused("[[keyframe]]\nid = \"k\"\nt = 0.0\nformula = \"z = z^2 + p1\"\nformula_params = [[inf, 0.0]]\n", "not a finite number");
}

/// A format 4 tour, whose formula values glide.
fn tour4(body: &str) -> super::Playback {
    parse_tour_text(&format!("format_version = 4\nname = \"t\"\n{body}")).expect("the tour parses")
}

/// The first two parameters of the formula a tour shows at `e`.
fn values(p: &super::Playback, e: f64) -> [(f64, f64); 2] {
    let c = p.sample(e).custom.expect("the frame carries its formula");
    [c.params[0], c.params[1]]
}

const TWO_VALUES: &str = "[[keyframe]]\nt = 0.0\nformula = \"z = z^3 - p1*z + p2 + c\"\n\
     formula_params = [[0.5, 0.0], [0.0, 1.0]]\nhold = 1.0\n\
     [[keyframe]]\nt = 3.0\nease = \"linear\"\nformula_params = [[0.75, -0.5], [0.0, 1.0]]\nhold = 1.0\n";

#[test]
fn from_format_4_the_values_glide_and_both_parts_of_them() {
    let p = tour4(TWO_VALUES);
    // Held at the first keyframe, gliding from 1 to 3 s, held at the second.
    assert_eq!(values(&p, 0.0), [(0.5, 0.0), (0.0, 1.0)]);
    assert_eq!(values(&p, 1.0), [(0.5, 0.0), (0.0, 1.0)]);
    let mid = values(&p, 2.0);
    assert!((mid[0].0 - 0.625).abs() < 1e-12 && (mid[0].1 + 0.25).abs() < 1e-12, "{mid:?}");
    assert_eq!(mid[1], (0.0, 1.0), "a value that both keyframes have stays");
    let late = values(&p, 2.5);
    assert!((late[0].0 - 0.6875).abs() < 1e-12 && (late[0].1 + 0.375).abs() < 1e-12, "{late:?}");
    // ⭐Exactly the second keyframe's on its arrival, and on into its hold.
    for e in [3.0, 3.5, 4.0] {
        assert_eq!(values(&p, e), [(0.75, -0.5), (0.0, 1.0)], "at {e}");
    }
    // Its shader is the first keyframe's: a glide compiles nothing.
    let key = |e: f64| p.sample(e).custom.unwrap().shader.key;
    assert_eq!(key(2.0), key(0.0));
    // But its picture is not: whatever keeps a picture must see the new values.
    let picture = |e: f64| p.sample(e).custom.unwrap().shader.picture;
    assert_ne!(picture(2.0), picture(0.0));
    assert_ne!(picture(2.0), picture(2.5));
}

#[test]
fn the_values_take_the_arriving_keyframes_ease() {
    let linear = tour4(TWO_VALUES);
    let smooth = tour4(&TWO_VALUES.replace("ease = \"linear\"\n", ""));
    let at = |p: &super::Playback| values(p, 1.5)[0].0;
    assert!((at(&linear) - 0.5625).abs() < 1e-12, "a quarter of the way: {}", at(&linear));
    assert!(at(&smooth) < at(&linear), "the default ease starts slower: {}", at(&smooth));
}

#[test]
fn an_older_tour_still_steps_its_values() {
    for format in [2, 3] {
        let p = parse_tour_text(&format!("format_version = {format}\nname = \"t\"\n{TWO_VALUES}")).unwrap();
        assert_eq!(values(&p, 2.0)[0], (0.5, 0.0), "format {format}: the keyframe it left");
        assert_eq!(values(&p, 3.0)[0], (0.75, -0.5), "format {format}: the keyframe it reached");
        assert!(!p.sample(2.0).values_glide, "format {format}");
    }
    assert!(tour4(TWO_VALUES).sample(2.0).values_glide);
}

#[test]
fn a_new_formula_steps_where_it_starts() {
    let p = tour4(
        "[[keyframe]]\nt = 0.0\nformula = \"z = z^3 - p1*z + c\"\nformula_params = [[0.5, 0.0]]\nhold = 1.0\n\
         [[keyframe]]\nt = 3.0\nease = \"linear\"\nformula = \"z = z^4 - p1*z + c\"\nformula_params = [[0.75, 0.0]]\n",
    );
    let mid = p.sample(2.0).custom.unwrap();
    assert_eq!((mid.source.as_str(), mid.params[0]), ("z = z^3 - p1*z + c", (0.5, 0.0)));
    assert_eq!(p.sample(3.0).custom.unwrap().source, "z = z^4 - p1*z + c");
}

#[test]
fn a_tour_without_new_values_shares_its_formula() {
    // Nothing to glide: every frame shows the one compiled formula, not a copy of it.
    let p = tour4(
        "[[keyframe]]\nt = 0.0\nformula = \"z = z^3 - p1*z + c\"\nformula_params = [[0.5, 0.0]]\n\
         [[keyframe]]\nt = 2.0\nzoom = 4.0\n",
    );
    let (a, b) = (p.sample(0.0).custom.unwrap(), p.sample(1.0).custom.unwrap());
    assert!(std::sync::Arc::ptr_eq(&a, &b));
}

/// A sliced tour: format 5, the first that may have one.
fn tour5(body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = 5\nname = \"t\"\n{body}"))
}

const SLICED: &str = "[[keyframe]]\nid = \"k\"\nt = 0.0\nformula = \"z = z^2 + p1*z + p2 + c\"\n\
     formula_params = [[0.25, 0.0], [0.0, 0.0]]\nformula_slice = \"p1;0.5,0;-0.75,0.1\"\nhold = 1.0\n";

/// The slice of the formula a tour shows at `e`, as its line.
fn slice_at(p: &super::Playback, e: f64) -> String {
    p.sample(e).custom.expect("the frame carries its formula").slice_line()
}

#[test]
fn a_slice_needs_format_5_and_a_formula() {
    for format in [2, 3, 4] {
        let e = parse_tour_text(&format!("format_version = {format}\nname = \"t\"\n{SLICED}")).err().unwrap();
        assert!(e.contains("keyframe k: `formula_slice` needs format_version = 5"), "format {format}: {e}");
    }
    assert_eq!(slice_at(&tour5(SLICED).unwrap(), 0.5), "p1;0.5,0.0;-0.75,0.1");
    let refused = |body: &str, says: &str| {
        let e = tour5(body).err().unwrap_or_else(|| panic!("should be refused: {body}"));
        assert!(e.contains(says), "{e}");
    };
    refused("[[keyframe]]\nid = \"k\"\nt = 0.0\nformula_slice = \"p1;1,0;0,0\"\n", "keyframe k: `formula_slice` with no `formula` to slice");
    refused(&SLICED.replace("p1;0.5,0;-0.75,0.1", "p1;0.5;0"), "keyframe k: the slice \"p1;0.5;0\"");
    refused(&SLICED.replace("p1;0.5,0;", "p3;0.5,0;"), &tr!(formula_slice_unused));
}

#[test]
fn a_slice_is_inherited_until_it_or_its_text_changes() {
    let p = tour5(&format!(
        "{SLICED}[[keyframe]]\nt = 2.0\nformula_params = [[0.5, 0.0], [0.0, 0.0]]\nhold = 1.0\n\
         [[keyframe]]\nt = 4.0\nformula_slice = \"\"\nhold = 1.0\n\
         [[keyframe]]\nt = 6.0\nformula_slice = \"start;0.25,0;0,0;0.5,0\"\nhold = 1.0\n\
         [[keyframe]]\nt = 8.0\nformula = \"z = z^3 + p1*z + c\"\n"
    ))
    .unwrap();
    assert_eq!(slice_at(&p, 2.5), "p1;0.5,0.0;-0.75,0.1", "new values keep it");
    assert_eq!(slice_at(&p, 4.5), "", "\"\" is none");
    assert_eq!(slice_at(&p, 6.5), "start;0.25,0.0;0,0;0.5,0.0");
    assert_eq!(slice_at(&p, 8.0), "", "new text starts without one");
}

#[test]
fn a_slices_slope_glides_and_another_plane_steps() {
    let to = |line: &str| format!("{SLICED}[[keyframe]]\nt = 3.0\nease = \"linear\"\nformula_slice = \"{line}\"\n");
    let p = tour5(&to("p1;1.5,-1;-0.75,0.1")).unwrap();
    assert_eq!(slice_at(&p, 2.0), "p1;1.0,-0.5;-0.75,0.1", "half of the way");
    assert_eq!(slice_at(&p, 3.0), "p1;1.5,-1.0;-0.75,0.1");
    let at = |e: f64| p.sample(e).custom.unwrap().shader.clone();
    assert_eq!(at(2.0).key, at(0.0).key, "a glide compiles nothing");
    assert_ne!(at(2.0).picture, at(0.0).picture);
    for line in ["p1;1.5,0;-0.75,0.2", "p2;1.5,0;-0.75,0.1", "start;1.5,0;-0.75,0.1;0,0", ""] {
        let p = tour5(&to(line)).unwrap();
        assert_eq!(slice_at(&p, 2.0), "p1;0.5,0.0;-0.75,0.1", "to {line:?}: the keyframe it left");
        assert_ne!(slice_at(&p, 3.0), "p1;0.5,0.0;-0.75,0.1", "to {line:?}: the keyframe it reached");
    }
}
