//! What a tab shows while its board loads, and what it asks for.
use super::fixture::{self, load, node, step, FONT, FONT_BYTES};
use super::*;
use crate::board::ResourceKind;
use fagent_paint_vello::pixmap_source;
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
    fixture::receive(&mut tab, 2, page(40, "#0000ff"));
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
    fixture::receive(&mut tab, 2, page(6, "#ff0000"));
    load(&mut tab);
    assert_eq!((shown(&tab), tab.computes), (6, 6));
}

/// Two frames with the photo, the second one with the logo too, and one without images.
fn album() -> Value {
    let frame = |id| {
        let look = json!({"width":100,"height":80});
        node(id, Some("home"), "frame", look)
    };
    let image = |id, frame, asset: &str| {
        let look = json!({"assetId":asset,"width":30,"height":20});
        node(id, Some(frame), "image", look)
    };
    json!([
        node("home", None, "page", json!({})),
        frame("one"),
        frame("two"),
        frame("plain"),
        image("one-photo", "one", "photo"),
        image("two-photo", "two", "photo"),
        image("two-logo", "two", "logo"),
    ])
}

fn picture() -> Option<Image> {
    pixmap_source(vec![255; 4], 1, 1).ok()
}

/// Works until only answers are missing; the IDs asked for.
fn asked(tab: &mut Tab) -> Vec<Resource> {
    while tab.has_work() {
        step(tab);
    }
    let mut requests = tab.take_requests();
    requests.sort_by(|a, b| a.id.cmp(&b.id));
    requests
}

fn ids(requests: &[Resource]) -> Vec<&str> {
    requests.iter().map(|request| request.id.as_str()).collect()
}

/// The album with its logo, and without the photo: that could not be fetched.
fn without_photo() -> Tab {
    let mut tab = fixture::tab(album());
    let requests = asked(&mut tab);
    assert_eq!(ids(&requests), ["logo", "photo"]);
    for request in requests {
        let answer = (request.id == "logo").then(picture).flatten();
        tab.image(request, answer);
    }
    load(&mut tab);
    assert_eq!((shown(&tab), tab.computes), (3, 3));
    assert!(tab.model.has_image("logo") && !tab.model.has_image("photo"));
    tab
}

/// The photo is asked for, and shown once it is there, without computing anything.
fn assert_asks_for_the_photo(tab: &mut Tab) {
    let mut requests = asked(tab);
    assert_eq!(ids(&requests), ["photo"]);
    assert_eq!(tab.remaining(), 2, "two frames wait for it");
    let content = tab.content;
    tab.image(requests.remove(0), picture());
    load(tab);
    assert!(tab.model.has_image("photo"));
    assert!(tab.content > content, "the board is drawn again");
    assert_eq!(tab.computes, 3);
    tab.retry();
    assert!(asked(tab).is_empty(), "nothing is missing now");
}

#[test]
fn a_reload_fetches_a_failed_image_again_and_computes_nothing() {
    let mut tab = without_photo();
    fixture::receive(&mut tab, 2, album());
    assert!(
        asked(&mut tab).is_empty(),
        "an edit elsewhere is no reason to try again"
    );
    tab.retry();
    assert_asks_for_the_photo(&mut tab);
}

#[test]
fn a_reload_fetches_a_failed_font_again() {
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "one",
            Some("home"),
            "frame",
            json!({"width":100,"height":80})
        ),
        node(
            "text",
            Some("one"),
            "text",
            json!({"width":90,"height":30,"fontId":FONT,"text":"Hi","fontSize":20,
                "lineHeight":24}),
        ),
    ]));
    for bytes in [None, Some(FONT_BYTES)] {
        let mut requests = asked(&mut tab);
        assert_eq!(ids(&requests), [FONT]);
        tab.font(requests.remove(0), bytes);
        load(&mut tab);
        assert_eq!(tab.frame_error("one").is_none(), bytes.is_some());
        tab.retry();
    }
    assert!(asked(&mut tab).is_empty());
    assert_eq!(shown(&tab), 1);
}

#[test]
fn what_failed_while_the_connection_was_lost_is_fetched_once_it_is_back() {
    let mut tab = without_photo();
    let content = tab.content;
    tab.set_live(Live::On);
    assert_eq!(tab.content, content, "it was never lost");
    tab.set_live(Live::Reconnecting);
    assert!(asked(&mut tab).is_empty());
    tab.set_live(Live::On);
    assert_asks_for_the_photo(&mut tab);
    let content = tab.content;
    tab.set_live(Live::Reconnecting);
    tab.set_live(Live::On);
    assert_eq!(tab.content, content, "nothing failed");
}

#[test]
fn a_failure_this_tab_did_not_ask_for_is_not_its_own() {
    // The answer to a closed tab of the same project.
    let mut tab = fixture::tab(album());
    let photo = Resource {
        kind: ResourceKind::Image,
        id: "photo".into(),
        hash: "hash of photo".into(),
    };
    tab.image(photo, None);
    assert_eq!(ids(&asked(&mut tab)), ["logo", "photo"]);
}

#[test]
fn a_new_gpu_gets_the_images_again_and_nothing_is_computed() {
    let mut tab = without_photo();
    tab.forget_images();
    assert!(!tab.model.has_image("logo"), "its texture is gone");
    let requests = asked(&mut tab);
    assert_eq!(ids(&requests), ["logo"], "the photo failed before");
    for request in requests {
        tab.image(request, picture());
    }
    load(&mut tab);
    assert!(tab.model.has_image("logo"));
    assert_eq!((shown(&tab), tab.computes), (3, 3));
}
