//! What a tab shows while its board loads, and what it asks for.
use super::fixture::{self, load, node, step, FONT, FONT_BYTES};
use super::*;
use crate::board::ResourceKind;
use fagent_paint_vello::{
    pixmap_source,
    vello_common::{
        paint::{ImageSource, TextureRegion},
        TextureId as ImageId,
    },
};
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
    assert_eq!(tab.model.resolved_frames(), 0, "only their scenes are kept");
    // Once for the new snapshot, once at the end.
    let most = started.elapsed().as_millis() / 100 + 2;
    assert!(changes <= most, "{changes} of {most}");
}

/// A frame with a text on one page, and an empty frame on another.
fn letter(fill: &str) -> Value {
    let text = json!({"text":"Hi","x":0,"y":0,"width":80,"height":20,"fontId":FONT,
        "fontSize":14,"lineHeight":20});
    let look = json!({"width":100,"height":80,"fill":fill});
    let frame = |id, page| node(id, Some(page), "frame", look.clone());
    json!([
        node("home", None, "page", json!({})),
        node("other", None, "page", json!({})),
        frame("f", "home"),
        node("text", Some("f"), "text", text),
        frame("g", "other")
    ])
}

#[test]
fn frames_of_a_page_that_was_left_before_they_were_computed_keep_no_nodes() {
    for font_came in [false, true] {
        let mut tab = fixture::tab(letter("#ffffff"));
        step(&mut tab);
        let waiting = (tab.computes, tab.model.resolved_frames());
        assert_eq!(waiting, (0, 1), "it waits");
        if font_came {
            let font = tab.take_requests().remove(0);
            tab.font(font, Some(FONT_BYTES));
        }
        tab.show_page("other");
        load(&mut tab);
        let left = (tab.computes, tab.model.resolved_frames());
        assert_eq!(left, (1, 0), "font came: {font_came}");
    }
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

/// Another file with the same face.
fn another_font() -> Vec<u8> {
    [FONT_BYTES, &[0; 4]].concat()
}

/// The tab receives `nodes` while `bytes` are what [`FONT`] stands for.
fn receive_with(tab: &mut Tab, bytes: &[u8], revision: u64, nodes: Value) {
    let json = fixture::snapshot(&tab.project, tab.name(), revision, nodes);
    let mut snapshot: Value = serde_json::from_str(&json).unwrap();
    snapshot["fonts"][0]["contentHash"] = json!(fixture::hash(bytes));
    let document = Document::parse(&snapshot.to_string()).unwrap();
    tab.receive(Arc::new(document));
}

#[test]
fn a_font_that_goes_back_to_an_earlier_file_is_fetched_again() {
    let another = another_font();
    let mut tab = Tab::new("p".into(), "P".into());
    let files = [FONT_BYTES, &another, FONT_BYTES];
    for (revision, bytes) in (1..).zip(files) {
        // Changed as well, else it is what is on the board already.
        let nodes = letter(&format!("#00000{revision}"));
        receive_with(&mut tab, bytes, revision, nodes);
        let mut requests = asked(&mut tab);
        assert_eq!(ids(&requests), [FONT], "revision {revision}");
        tab.font(requests.remove(0), Some(bytes));
        load(&mut tab);
        assert_eq!(tab.frame_error("f"), None);
        assert_eq!(shown(&tab), 1);
    }
}

#[test]
fn a_font_that_comes_after_a_newer_one_does_not_take_its_place() {
    let another = another_font();
    let mut tab = Tab::new("p".into(), "P".into());
    receive_with(&mut tab, FONT_BYTES, 1, letter("#ffffff"));
    let old = asked(&mut tab).remove(0);
    receive_with(&mut tab, &another, 2, letter("#ffffff"));
    let new = asked(&mut tab).remove(0);
    tab.font(new, Some(&another));
    tab.font(old, Some(FONT_BYTES));
    // The model has one file for each ID.
    let mut requests = asked(&mut tab);
    assert_eq!(ids(&requests), [FONT]);
    tab.font(requests.remove(0), Some(&another));
    load(&mut tab);
    assert_eq!((tab.frame_error("f"), shown(&tab)), (None, 1));

    // Bytes that are never right are not asked for for ever.
    receive_with(&mut tab, FONT_BYTES, 3, letter("#000000"));
    let mut requests = asked(&mut tab);
    tab.font(requests.remove(0), Some(b"not the font"));
    load(&mut tab);
    assert!(tab.frame_error("f").is_some());
    assert!(asked(&mut tab).is_empty());
}

#[test]
fn what_comes_after_its_failure_is_shown() {
    // The failure was the answer to a closed tab of the same project.
    let mut tab = fixture::tab(letter("#ffffff"));
    let font = asked(&mut tab).remove(0);
    tab.font(font.clone(), None);
    load(&mut tab);
    assert!(tab.frame_error("f").is_some());
    tab.font(font, Some(FONT_BYTES));
    load(&mut tab);
    assert_eq!((tab.frame_error("f"), shown(&tab)), (None, 1));

    let mut tab = without_photo();
    let content = tab.content;
    let photo = Resource {
        kind: ResourceKind::Image,
        id: "photo".into(),
        hash: "hash of photo".into(),
    };
    tab.image(photo, picture());
    load(&mut tab);
    assert!(tab.model.has_image("photo"));
    assert!(tab.content > content, "the board is drawn again");
    assert_eq!(tab.computes, 3);
}

#[test]
fn an_image_that_comes_along_with_a_revision_reaches_the_board() {
    // It comes before the revision, or after so many of its frames were gone through.
    for steps in [None, Some(0), Some(1), Some(2), Some(3)] {
        let mut tab = without_photo();
        tab.retry();
        let photo = asked(&mut tab).remove(0);
        assert_eq!(photo.id, "photo");
        if steps.is_none() {
            tab.image(photo.clone(), picture());
        }
        fixture::receive(&mut tab, 2, album());
        for _ in 0..steps.unwrap_or_default() {
            step(&mut tab);
        }
        let content = tab.content;
        if steps.is_some() {
            tab.image(photo, picture());
        }
        load(&mut tab);
        assert!(tab.model.has_image("photo"), "after {steps:?}");
        assert!(tab.content > content, "the board is drawn again");
        assert_eq!(tab.computes, 3);
    }
}

#[test]
fn an_edit_that_was_undone_does_not_come_back() {
    let frame = |fill: &str, asset: &str| {
        let look = json!({"width":100,"height":80,"fill":fill});
        let image = json!({"assetId":asset,"width":30,"height":20});
        json!([
            node("home", None, "page", json!({})),
            node("one", Some("home"), "frame", look),
            node("image", Some("one"), "image", image)
        ])
    };
    let answer = |tab: &mut Tab, wanted: &str| {
        let mut requests = asked(tab);
        assert_eq!(ids(&requests), [wanted]);
        tab.image(requests.remove(0), picture());
    };
    let digest = |tab: &Tab| tab.model.frame("one").unwrap().digest.clone();
    let mut tab = fixture::tab(frame("#ffffff", "logo"));
    answer(&mut tab, "logo");
    load(&mut tab);
    let before = digest(&tab);
    // Computed, and its image came while the tab was not in front.
    fixture::receive(&mut tab, 2, frame("#000000", "photo"));
    answer(&mut tab, "photo");
    fixture::receive(&mut tab, 3, frame("#ffffff", "logo"));
    load(&mut tab);
    assert_eq!(digest(&tab), before);
    tab.forget_images();
    answer(&mut tab, "logo");
    load(&mut tab);
    assert_eq!(digest(&tab), before, "only its image was missing");
    assert!(tab.model.has_image("logo"));
}

/// A picture on the GPU.
fn texture(id: u64) -> Option<Image> {
    Some(Image {
        source: ImageSource::external_texture(ImageId(id), TextureRegion::Full, true),
        width: 1,
        height: 1,
    })
}

#[test]
fn images_the_project_does_not_use_any_more_are_let_go() {
    // On each page one image, or none.
    let pages = |home: Option<&str>, other: Option<&str>| {
        let mut nodes = vec![];
        for (page, frame, asset) in [("home", "f", home), ("other", "g", other)] {
            nodes.push(node(page, None, "page", json!({})));
            let look = json!({"width":100,"height":80});
            nodes.push(node(frame, Some(page), "frame", look));
            let look = json!({"assetId":asset,"width":30,"height":20});
            let image = format!("{frame}-image");
            nodes.extend(asset.map(|_| node(&image, Some(frame), "image", look)));
        }
        json!(nodes)
    };
    let answer = |tab: &mut Tab, wanted: &str, id: u64| {
        let mut requests = asked(tab);
        assert_eq!(ids(&requests), [wanted]);
        tab.image(requests.remove(0), texture(id));
        load(tab);
    };
    let has = |tab: &Tab| ["logo", "photo"].map(|id| tab.model.has_image(id));
    let mut tab = fixture::tab(pages(Some("photo"), Some("logo")));
    answer(&mut tab, "photo", 1);
    tab.show_page("other");
    answer(&mut tab, "logo", 2);
    assert_eq!(
        has(&tab),
        [true, true],
        "a page that was left keeps its images"
    );
    assert_eq!(tab.take_released(), []);

    fixture::receive(&mut tab, 2, pages(None, Some("logo")));
    load(&mut tab);
    assert_eq!(has(&tab), [true, false]);
    assert_eq!(tab.take_released(), [ImageId(1)]);
    assert_eq!(tab.take_released(), [], "once");

    // It comes back: it is fetched again.
    fixture::receive(&mut tab, 3, pages(None, Some("photo")));
    answer(&mut tab, "photo", 3);
    assert_eq!(has(&tab), [false, true]);
    assert_eq!(tab.take_released(), [ImageId(2)]);

    // A frame that cannot be computed shows what it was before.
    let mut broken = pages(None, None);
    let mut nodes = broken.as_array_mut().unwrap().iter_mut();
    let frame = nodes.find(|node| node["id"] == "g").unwrap();
    frame["props"] = json!({"width":9000,"height":9000});
    fixture::receive(&mut tab, 4, broken);
    load(&mut tab);
    assert!(tab.frame_error("g").is_some());
    assert_eq!((has(&tab), tab.take_released()), ([false, true], vec![]));
    fixture::receive(&mut tab, 5, pages(None, None));
    load(&mut tab);
    assert_eq!(
        (has(&tab), tab.take_released()),
        ([false, false], vec![ImageId(3)])
    );

    // Another GPU has none of them, and counts from the start.
    fixture::receive(&mut tab, 6, pages(None, Some("logo")));
    answer(&mut tab, "logo", 4);
    fixture::receive(&mut tab, 7, pages(None, None));
    load(&mut tab);
    tab.forget_images();
    assert_eq!(tab.take_released(), []);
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

#[test]
fn a_frame_past_the_limits_says_so_beside_the_others() {
    let mut nodes = page(2, "#ff0000").as_array().unwrap().clone();
    let look = || json!({"width":10,"height":10});
    nodes.push(node("deep", Some("home"), "frame", look()));
    nodes.push(node("wide", Some("home"), "frame", look()));
    let mut above = "deep".to_owned();
    for level in 0..20_000 {
        let id = format!("deep-{level}");
        nodes.push(node(&id, Some(&above), "frame", look()));
        above = id;
    }
    for part in 0..2048 {
        let id = format!("wide-{part}");
        nodes.push(node(&id, Some("wide"), "rectangle", look()));
    }
    let mut tab = fixture::tab(json!(nodes));
    load(&mut tab);
    assert_eq!(shown(&tab), 2);
    assert_eq!(tab.frame_error("f0"), None);
    let error = |frame| tab.frame_error(frame);
    assert_eq!(error("deep"), Some("Tree exceeds maximum depth 128"));
    assert_eq!(error("wide"), Some("Frame exceeds 2048 render nodes"));
}

/// Frames with nothing in them (`plain`), with the photo, or with the photo under a bar that blurs it (`bar`).
fn barred(kinds: &[&str]) -> Value {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for (index, kind) in kinds.iter().enumerate() {
        let frame = format!("f{index}");
        let mut add = |id: &str, parent: &str, kind: &str, more: Value| {
            let mut look = json!({"width":100,"height":80});
            look.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            nodes.push(node(id, Some(parent), kind, look));
        };
        add(&frame, "home", "frame", json!({}));
        if *kind != "plain" {
            add(
                &format!("{frame}-a"),
                &frame,
                "image",
                json!({"assetId":"photo"}),
            );
        }
        if *kind == "bar" {
            let blur = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":4}]});
            add(&format!("{frame}-b"), &frame, "frame", blur);
        }
    }
    json!(nodes)
}

/// Answers as the host does, which reads the pixels only when an effect needs them and brings the
/// GPU no image twice. Returns whether it brought it one.
fn fetched(tab: &mut Tab, photo: Resource, there: bool) -> bool {
    if there && tab.wants_copy(&photo) {
        tab.copy(&photo, picture().unwrap());
    }
    let new = there && !tab.has_image(&photo);
    tab.image(photo, if new { texture(1) } else { None });
    new
}

fn has_pixels(tab: &Tab) -> bool {
    tab.model.has_image("photo") && tab.model.paint.has_copy("photo")
}

#[test]
fn a_bar_that_is_put_back_has_the_pixels_behind_it() {
    let mut tab = fixture::tab(barred(&["photo"]));
    let photo = asked(&mut tab).remove(0);
    assert!(fetched(&mut tab, photo, true));
    load(&mut tab);
    assert!(!has_pixels(&tab), "nothing needs them");
    fixture::receive(&mut tab, 2, barred(&["bar"]));
    let again = asked(&mut tab).remove(0);
    // The bar goes before the pixels come.
    fixture::receive(&mut tab, 3, barred(&["photo"]));
    assert!(asked(&mut tab).is_empty());
    assert!(!fetched(&mut tab, again, true), "the GPU has it");
    load(&mut tab);
    fixture::receive(&mut tab, 4, barred(&["bar"]));
    let mut requests = asked(&mut tab);
    assert_eq!(ids(&requests), ["photo"]);
    assert!(!fetched(&mut tab, requests.remove(0), true));
    load(&mut tab);
    assert!(has_pixels(&tab));
}

#[test]
fn pixels_that_came_before_they_are_shown_are_not_asked_for_again() {
    let mut tab = fixture::tab(barred(&["plain", "bar", "bar"]));
    // The first is shown at once, and the next not for a while.
    step(&mut tab);
    step(&mut tab);
    let photo = tab.take_requests().remove(0);
    assert!(fetched(&mut tab, photo, true));
    assert!(asked(&mut tab).is_empty());
    load(&mut tab);
    assert!(has_pixels(&tab));
    let content = tab.content;
    tab.set_live(Live::Reconnecting);
    tab.set_live(Live::On);
    assert!(asked(&mut tab).is_empty(), "nothing failed");
    assert_eq!(tab.content, content);
    assert!(has_pixels(&tab));
}

#[test]
fn pixels_that_failed_to_come_are_asked_for_once_the_connection_is_back() {
    let mut tab = fixture::tab(barred(&["photo"]));
    let photo = asked(&mut tab).remove(0);
    fetched(&mut tab, photo, true);
    load(&mut tab);
    fixture::receive(&mut tab, 2, barred(&["bar"]));
    let photo = asked(&mut tab).remove(0);
    tab.set_live(Live::Reconnecting);
    fetched(&mut tab, photo, false);
    load(&mut tab);
    assert!(!has_pixels(&tab));
    tab.set_live(Live::On);
    let mut requests = asked(&mut tab);
    assert_eq!(ids(&requests), ["photo"]);
    let photo = requests.remove(0);
    assert!(!fetched(&mut tab, photo, true), "the GPU still has it");
    load(&mut tab);
    assert!(has_pixels(&tab));

    // They fail once more, and then another GPU has neither.
    fixture::receive(&mut tab, 3, barred(&["photo"]));
    load(&mut tab);
    tab.forget_images();
    let photo = asked(&mut tab).remove(0);
    fetched(&mut tab, photo, true);
    load(&mut tab);
    fixture::receive(&mut tab, 4, barred(&["bar"]));
    let photo = asked(&mut tab).remove(0);
    fetched(&mut tab, photo, false);
    load(&mut tab);
    tab.forget_images();
    let photo = asked(&mut tab).remove(0);
    assert!(fetched(&mut tab, photo, true));
    load(&mut tab);
    assert!(has_pixels(&tab));
}

#[test]
fn an_image_that_was_let_go_while_its_pixels_were_fetched_is_brought_whole() {
    let mut tab = fixture::tab(barred(&["photo"]));
    let photo = asked(&mut tab).remove(0);
    fetched(&mut tab, photo, true);
    load(&mut tab);
    fixture::receive(&mut tab, 2, barred(&["bar"]));
    let late = asked(&mut tab).remove(0);
    fixture::receive(&mut tab, 3, page(1, "#ffffff"));
    load(&mut tab);
    assert_eq!(tab.take_released(), [ImageId(1)]);
    assert!(fetched(&mut tab, late, true), "the GPU has it no more");
    load(&mut tab);
    fixture::receive(&mut tab, 4, barred(&["bar"]));
    for photo in asked(&mut tab) {
        fetched(&mut tab, photo, true);
    }
    load(&mut tab);
    assert!(has_pixels(&tab));
}

/// One more frame with each revision, each with the photo in another look. The first ones make room.
#[test]
fn looks_of_a_photo_that_come_one_by_one_have_room_together() {
    let album = |count: usize| {
        let mut nodes = vec![node("home", None, "page", json!({}))];
        for k in 0..count {
            let (frame, image) = (format!("f{k}"), format!("i{k}"));
            let look = json!({"width":100,"height":80});
            nodes.push(node(&frame, Some("home"), "frame", look));
            let look = json!({"assetId":"photo","width":100,"height":80,
                "adjust":{"tint":k as f64 / 16.0}});
            nodes.push(node(&image, Some(&frame), "image", look));
        }
        json!(nodes)
    };
    const COUNT: usize = 12;
    let mut tab = fixture::tab(album(1));
    // The textures there are, with their pixels.
    let mut textures = std::collections::HashMap::new();
    let mut brought = 0;
    for count in 1..=COUNT {
        fixture::receive(&mut tab, count as u64 + 1, album(count));
        loop {
            let requests = asked(&mut tab);
            if requests.is_empty() {
                break;
            }
            for photo in requests {
                let side = tab.longest_side(&photo, 4000, 3000);
                brought += 1;
                textures.insert(ImageId(brought), f64::from(side).powi(2) * 0.75);
                tab.image(photo, texture(brought));
            }
        }
        load(&mut tab);
        for texture in tab.take_released() {
            assert!(textures.remove(&texture).is_some());
        }
        assert_eq!((shown(&tab), textures.len()), (count, count));
        let pixels: f64 = textures.values().sum();
        assert!(pixels <= 64e6 + 12e6, "{count}: {pixels}");
    }
    assert!(brought < 3 * COUNT as u64, "{brought}");
}
