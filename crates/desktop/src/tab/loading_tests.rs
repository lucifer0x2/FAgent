//! What a tab shows while its board loads, and what it asks for.
use super::fixture::{self, load, node, step};
use super::*;
use serde_json::{json, Value};

/// A page of `count` frames with this fill.
fn page(count: usize, fill: &str) -> Value {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    nodes.extend((0..count).map(|index| {
        let look = json!({"width":100,"height":80,"fill":fill});
        node(&format!("f{index}"), Some("home"), "frame", look)
    }));
    json!(nodes)
}

/// How many frames of the page the model has at the latest revision.
fn shown(tab: &Tab) -> usize {
    let latest = tab.model.snapshot_revision();
    let frames = tab.model.placed();
    frames
        .filter(|frame| Some(frame.revision) == latest)
        .count()
}

#[test]
fn new_frames_are_shown_together_and_not_more_than_ten_times_a_second() {
    let mut tab = fixture::tab(page(40, "#ff0000"));
    let started = Instant::now();
    step(&mut tab);
    assert_eq!((shown(&tab), tab.remaining()), (1, 39), "the first at once");
    load(&mut tab);
    fixture::edit(&mut tab, 2, page(40, "#0000ff"));
    let mut content = tab.content;
    let mut changes = 0;
    while tab.has_work() {
        let before = shown(&tab);
        step(&mut tab);
        if tab.content == content {
            assert_eq!(shown(&tab), before, "the board is not drawn anew for these");
        }
        changes += u128::from(tab.content != content);
        content = tab.content;
    }
    assert_eq!((shown(&tab), tab.computes), (40, 80));
    // Once for the new snapshot, once at the end.
    let most = started.elapsed().as_millis() / 100 + 2;
    assert!(changes <= most, "{changes} of {most}");
}

#[test]
fn a_newer_snapshot_does_not_lose_what_is_computed_but_not_shown_yet() {
    let mut tab = fixture::tab(page(6, "#ff0000"));
    for _ in 0..4 {
        step(&mut tab);
    }
    assert_eq!(tab.computes, 4);
    fixture::edit(&mut tab, 2, page(6, "#ff0000"));
    load(&mut tab);
    assert_eq!((shown(&tab), tab.computes), (6, 6));
}
