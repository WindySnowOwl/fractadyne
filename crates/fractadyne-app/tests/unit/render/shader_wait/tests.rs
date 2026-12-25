use super::*;

fn waiting(frame: u64) -> Waiting {
    Waiting { shaders: FrameShaders::BASE, since: Instant::now(), frame }
}

#[test]
fn a_wait_ends_with_the_view_that_waited() {
    let w = waiting(100);
    // The frame that waited, and the next one, whose panes are drawn after its readers ask.
    assert!(w.on(100) && w.on(101));
    // A pane closed since, or a view that shows something else now, waits for nothing.
    assert!(!w.on(102) && !w.on(5_000));
}

#[test]
fn a_view_that_draws_another_kind_of_picture_holds_nothing() {
    let mut w = ShaderWait { shown: Some(Box::default()), waiting: Some(waiting(7)) };
    w.forget();
    assert!(w.shown.is_none() && w.waiting.is_none());
}
