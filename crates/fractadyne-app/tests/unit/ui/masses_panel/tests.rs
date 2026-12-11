use super::*;

fn at(x: f64, y: f64) -> Mass {
    Mass { x, y, ..Mass::NEW }
}

/// A new mass goes to the first free place, the set's top first, so that two never share a place; with
/// every place taken (four moved back onto them), the first.
#[test]
fn a_new_mass_takes_the_first_free_place() {
    assert_eq!((new_mass(&[]).x, new_mass(&[]).y), NEW_PLACES[0]);
    let top = at(NEW_PLACES[0].0, NEW_PLACES[0].1);
    let second = new_mass(&[top]);
    assert_eq!((second.x, second.y), NEW_PLACES[1]);
    // A mass moved off its place frees it.
    let moved = at(0.3, 0.3);
    let again = new_mass(&[moved]);
    assert_eq!((again.x, again.y), NEW_PLACES[0]);
    let all: Vec<Mass> = NEW_PLACES.iter().map(|&(x, y)| at(x, y)).collect();
    let full = new_mass(&all);
    assert_eq!((full.x, full.y), NEW_PLACES[0]);
    // Its strength and softness are a new mass's (design §10 item 6).
    assert_eq!(
        (second.pull, second.swirl, second.soft),
        (Mass::NEW.pull, Mass::NEW.swirl, Mass::NEW.soft)
    );
}
