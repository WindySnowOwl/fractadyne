//! The command palette's order cache (code hygiene round, stage 2: UI-08). While the palette is
//! open, its entries are ranked again only when the query, a ranked text (the language) or the
//! recent list changes; before, every frame folded seven strings per entry and sorted them all.

use super::{cached_order, order_key, Action, Entry, Kind, OrderCache};
use std::cell::Cell;

fn entry(id: &str, name: &str) -> Entry {
    Entry {
        id: id.into(),
        kind: Kind::Command,
        name: name.into(),
        english: String::new(),
        alias: String::new(),
        hint: String::new(),
        place: String::new(),
        keys: "",
        state: None,
        unavailable: None,
        action: Action::Help(0),
    }
}

#[test]
fn the_order_is_reused_until_the_query_or_the_key_changes() {
    let mut cache: Option<OrderCache> = None;
    let computed = Cell::new(0);
    let rank = || {
        computed.set(computed.get() + 1);
        vec![2, 0, 1]
    };
    assert_eq!(cached_order(&mut cache, 7, "ex", rank), vec![2, 0, 1]);
    assert_eq!(cached_order(&mut cache, 7, "ex", rank), vec![2, 0, 1]);
    assert_eq!(computed.get(), 1, "the same query over the same entries: the frame before's order");
    cached_order(&mut cache, 7, "exp", rank);
    assert_eq!(computed.get(), 2, "a keystroke ranks again");
    cached_order(&mut cache, 8, "exp", rank);
    assert_eq!(computed.get(), 3, "a change to the entries or the recent list ranks again");
    cached_order(&mut cache, 8, "exp", rank);
    assert_eq!(computed.get(), 3);
}

#[test]
fn the_key_follows_the_ranked_texts_and_the_recent_list_only() {
    let a = vec![entry("file.export", "Export"), entry("view.minimap", "Minimap")];
    let recent = vec!["view.minimap".to_string()];
    let k = order_key(&a, &recent);
    assert_eq!(k, order_key(&a, &recent), "the same entries and recent list: the same key");
    let b = vec![entry("file.export", "Exportieren"), entry("view.minimap", "Minimap")];
    assert_ne!(k, order_key(&b, &recent), "a text changed (the language)");
    assert_ne!(k, order_key(&a, &[]), "the recent list changed");
    let mut c = a.clone();
    c[1].state = Some(true);
    c[0].unavailable = Some("why".into());
    assert_eq!(k, order_key(&c, &recent), "a switch's state and availability do not rank");
}
