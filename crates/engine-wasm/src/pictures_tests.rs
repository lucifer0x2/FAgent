//! Pictures as a thread of its own makes them, without one: in every order that the two may come to.
use super::*;
use crate::Placement;
use fagent_paint_vello::{CpuShelf, Image, Keep};
use serde_json::{json, Value};
use std::borrow::Cow;

/// As much as there may be of what is made ahead.
const ANY: Option<usize> = Some(usize::MAX);

/// `count` frames of 600 × 400 in a row, 1,000 px apart, each with a glass over a box.
fn row(count: usize) -> Model {
    row_with(count, json!({"effects": [{"type": "glass", "radius": 6}]}))
}

/// The same with another `look` of what is over the box.
fn row_with(count: usize, look: Value) -> Model {
    let mut model = Model::new();
    let mut layout = Vec::new();
    for i in 0..count {
        let id = format!("f{i}");
        let node = |id: &str, parent: Option<&str>, at: [f64; 4], fill: &str| {
            let [x, y, width, height] = at;
            json!({"id": id, "parentId": parent, "kind": "frame", "lines": [], "fontId": null,
                "bounds": {"x": x, "y": y, "width": width, "height": height}, "fontSize": 16,
                "lineHeight": 24, "assetId": null, "fit": "contain", "opacity": 1, "clip": true,
                "radius": 0, "crop": null, "fill": fill})
        };
        let mut glass = node("glass", Some(&id), [50.0, 50.0, 500.0, 300.0], "#ffffff40");
        for (key, value) in look.as_object().unwrap() {
            glass[key] = value.clone();
        }
        let nodes = [
            node(&id, None, [0.0, 0.0, 600.0, 400.0], "#3d6bd9"),
            node("box", Some(&id), [90.0, 90.0, 200.0, 100.0], "#ffcc00"),
            glass,
        ];
        let scene = json!({
            "schemaVersion": 1, "coordinateSpace": "frame-local",
            "provenance": {"projectId": "p", "revision": 1, "frameId": id, "theme": "default",
                "viewport": {"width": 600, "height": 400}, "state": "default",
                "sceneVersion": "s", "rendererVersion": "r", "sourceSceneKey": "k",
                "fontManifestHash": "", "assetManifestHash": ""},
            "nodes": nodes, "fonts": [], "assets": [], "diagnostics": []
        });
        model.insert_scene(&scene.to_string()).unwrap();
        model.commit(&id);
        layout.push(Placement {
            id,
            x: 1000.0 * i as f64,
            y: 0.0,
            width: 600.0,
            height: 400.0,
        });
    }
    model.set_layout(layout);
    model
}

/// `count` of the frames from `first` on.
fn view(scale: f64, first: usize, count: usize) -> View {
    View {
        scale,
        tx: -1000.0 * first as f64 * scale,
        width: (1000.0 * count as f64 - 300.0) * scale,
        height: 400.0 * scale,
        ..View::default()
    }
}

/// Draws `view` as an app with a thread does, until nothing is ordered; how many pictures came in.
fn look(model: &mut Model, view: &View, kept: usize) -> usize {
    let mut taken = 0;
    for _ in 0..50 {
        let making = take_pictures(model, view, &mut CpuShelf, (usize::MAX, kept));
        taken += making.shown.len();
        let orders = order_pictures(model, view, None).0;
        if orders.is_empty() {
            return taken;
        }
        let mut resources = Resources::default();
        resources.adopt(&model.paint.sources());
        for order in &orders {
            assert!(order.is_seen && order.begin() && !order.begin());
            order.make(&mut resources);
        }
    }
    panic!("it never rests");
}

fn bytes(model: &Model) -> Vec<usize> {
    let frames = model.placed();
    frames.map(|frame| frame.prepared.picture_bytes()).collect()
}

#[test]
fn a_glass_has_about_a_pixel_for_each_that_shows() {
    for (scale, per) in [
        (0.05, 0.0625),
        (0.25, 0.25),
        (0.5, 0.5),
        (1.0, 1.0),
        (2.0, 2.0),
    ] {
        assert_eq!(per_px(scale), per, "at {scale}");
    }
    assert_eq!((per_px(16.0), per_px(1e-6)), (2.0, 1.0 / 64.0));
    for step in 0..200 {
        let scale = 0.02 * 1.023_f64.powi(step);
        let per = per_px(scale) / scale;
        assert!(
            (0.84..1.71).contains(&per) || scale > 2.3,
            "{per} at {scale}"
        );
    }
    // One frame from far, from near and from far again.
    let mut model = row(1);
    assert_eq!(look(&mut model, &view(0.5, 0, 1), usize::MAX), 1);
    let coarse = bytes(&model)[0];
    assert_eq!(look(&mut model, &view(0.55, 0, 1), usize::MAX), 0);
    assert_eq!(look(&mut model, &view(2.0, 0, 1), usize::MAX), 1);
    let fine = bytes(&model)[0];
    assert!(
        (14 * coarse..18 * coarse).contains(&fine),
        "{coarse}, {fine}"
    );
    assert_eq!(look(&mut model, &view(0.1, 0, 1), usize::MAX), 0);
    assert_eq!(bytes(&model)[0], fine);
}

#[test]
fn what_was_not_seen_for_the_longest_goes_first() {
    let mut model = row(5);
    look(&mut model, &view(1.0, 0, 1), usize::MAX);
    let one = bytes(&model)[0];
    for i in 1..4 {
        assert_eq!(look(&mut model, &view(1.0, i, 1), usize::MAX), 1);
    }
    // The first one is seen once more, and there is room for three.
    assert_eq!(look(&mut model, &view(1.0, 0, 1), 3 * one), 0);
    assert_eq!(bytes(&model), [one, 0, one, one, 0], "nothing new came");
    assert_eq!(look(&mut model, &view(1.0, 4, 1), 3 * one), 1);
    assert_eq!(bytes(&model), [one, 0, 0, one, one]);
    assert_eq!(
        look(&mut model, &view(1.0, 0, 1), 3 * one),
        0,
        "it is still there"
    );
    assert_eq!(look(&mut model, &view(1.0, 1, 1), 3 * one), 1);
}

#[test]
fn frames_in_view_keep_what_shows_when_memory_is_short() {
    let mut model = row(4);
    for i in 0..4 {
        look(&mut model, &view(2.0, i, 1), usize::MAX);
    }
    let fine = bytes(&model);
    // All of them from afar, with one more that has none yet, and no room for the finest sizes.
    model.frame("f3").unwrap().prepared.drop_pictures();
    let all = view(0.25, 0, 4);
    assert_eq!(look(&mut model, &all, fine[0]), 1);
    let coarse = bytes(&model);
    assert!(coarse
        .iter()
        .all(|&bytes| bytes > 0 && bytes < fine[0] / 30));
    assert_eq!(
        look(&mut model, &all, fine[0]),
        0,
        "that is enough from there"
    );
    assert_eq!(look(&mut model, &view(2.0, 0, 1), usize::MAX), 1);
}

#[test]
fn many_in_view_share_what_there_is() {
    // Each would have 600,000 pixels.
    let mut model = row(90);
    let all = view(2.0, 0, 90);
    look(&mut model, &all, usize::MAX);
    let there: usize = bytes(&model).iter().sum();
    assert!((100 << 20..PICTURES_KEPT).contains(&there), "{there}");
    // Three of them leave the view: there is no more room for the others than before.
    assert_eq!(look(&mut model, &view(2.0, 3, 87), usize::MAX), 0);
    assert_eq!(look(&mut model, &all, usize::MAX), 0);
}

/// Panning finds them there: coarse ones, of the nearest frames first, once the view has all.
#[test]
fn frames_around_the_view_get_theirs_ahead() {
    let mut model = row(5);
    let near = view(2.0, 1, 1);
    assert!(order_pictures(&mut model, &near, ANY)
        .0
        .iter()
        .all(|order| order.is_seen));
    look(&mut model, &near, usize::MAX);
    assert!(order_pictures(&mut model, &near, None).0.is_empty());
    let orders = order_pictures(&mut model, &near, ANY).0;
    let of = |order: &Order| {
        let frames = model.placed();
        let mut ids = frames.filter(|frame| Arc::ptr_eq(&frame.prepared, &order.prepared));
        ids.next().unwrap().id().to_owned()
    };
    let ids: Vec<_> = orders.iter().map(of).collect();
    assert_eq!(
        ids[..2]
            .iter()
            .filter(|id| ["f0", "f2"].contains(&&***id))
            .count(),
        2
    );
    assert_eq!(ids[2..], ["f3", "f4"]);
    let mut resources = Resources::default();
    for order in &orders {
        assert!(!order.is_seen && order.begin());
        order.make(&mut resources);
    }
    assert!(order_pictures(&mut model, &near, ANY).0.is_empty());
    // It is there with the first draw, and a finer one follows.
    let next = view(2.0, 3, 1);
    let making = take_pictures(&mut model, &next, &mut CpuShelf, (usize::MAX, usize::MAX));
    assert_eq!(making.shown.len(), 1);
    assert_eq!(look(&mut model, &next, usize::MAX), 1);
    // From afar they are as fine as needed.
    assert_eq!(look(&mut model, &view(0.25, 0, 5), usize::MAX), 3);
}

#[test]
fn a_draw_takes_as_many_bytes_as_it_has_time_for() {
    let mut model = row(3);
    let all = view(1.0, 0, 3);
    let mut resources = Resources::default();
    for order in order_pictures(&mut model, &all, None).0 {
        assert!(order.begin());
        order.make(&mut resources);
    }
    let one = bytes(&model)[0];
    let mut take = |bytes: usize| {
        let making = take_pictures(&mut model, &all, &mut CpuShelf, (bytes, usize::MAX));
        (making.shown.len(), making.left)
    };
    assert_eq!(take(0), (1, true), "one at least");
    assert_eq!(take(2 * one), (2, false));
    assert_eq!(take(2 * one), (0, false));
}

/// Draws `view` as an app does that makes some ahead, until nothing is ordered: how many were made. There are never more
/// than `kept` bytes, unless those in view alone are more.
fn look_around(model: &mut Model, view: &View, kept: usize) -> usize {
    let mut made = 0;
    for _ in 0..100 {
        let making = take_pictures(model, view, &mut CpuShelf, (usize::MAX, kept));
        assert_eq!(making.failed, None);
        let there: usize = bytes(model).iter().sum();
        let left = kept.saturating_sub(there);
        let (orders, _) = order_pictures(model, view, Some(left));
        if orders.is_empty() {
            return made;
        }
        let mut resources = Resources::default();
        for order in &orders {
            assert!(order.begin());
            order.make(&mut resources);
        }
        made += orders.len();
        let there: usize = bytes(model).iter().sum();
        let is_ahead = orders.iter().all(|order| !order.is_seen);
        assert!(!is_ahead || there <= kept, "{there} of {kept}");
    }
    panic!("it never rests");
}

/// Coarse or not, whatever makes them.
#[test]
fn those_made_ahead_take_no_more_than_is_left() {
    let noise = json!({"type": "noise", "size": 3, "opacity": 0.4});
    for (name, over) in [
        (
            "glass",
            json!({"effects": [{"type": "glass", "radius": 6}]}),
        ),
        (
            "texture",
            json!({"effects": [{"type": "texture", "size": 4, "radius": 6}]}),
        ),
        (
            "blur",
            json!({"effects": [{"type": "backdrop-blur", "radius": 2}]}),
        ),
        ("noise", json!({"fill": noise})),
    ] {
        let mut over: Value = over;
        // With the pixels of a window this takes long.
        over["bounds"] = json!({"x": 100, "y": 100, "width": 150, "height": 110});
        let mut model = row_with(9, over);
        let near = view(1.0, 4, 1);
        look(&mut model, &near, usize::MAX);
        let one = bytes(&model)[4];
        assert!(one > 0, "{name}");
        // All paints of one kind are one picture in each frame.
        let kept = 4 * one + one / 2;
        let made = look_around(&mut model, &near, kept);
        let there = bytes(&model);
        let all: usize = there.iter().sum();
        println!("{name}: {made} more, {there:?} of {kept}");
        assert!(made >= 2 && all <= kept && all > kept / 2, "{name}");
        // The nearest ones.
        assert!(
            there[3] > 0 && there[5] > 0 && (there[0] == 0 || there[8] == 0 || name == "glass")
        );
        // At rest nothing is made, and nothing is dropped to be made again.
        for _ in 0..3 {
            assert_eq!(look_around(&mut model, &near, kept), 0, "{name} at rest");
        }
        assert_eq!(bytes(&model), there, "{name} at rest");
        // The same wherever the view goes, and when there is suddenly less.
        for (at, kept) in [
            (7, kept),
            (0, kept),
            (4, kept),
            (4, kept / 2),
            (2, one / 2),
            (6, kept),
        ] {
            let view = view(1.0, at, 1);
            look_around(&mut model, &view, kept);
            let there = bytes(&model);
            let others = there.iter().sum::<usize>() - there[at];
            assert!(
                there[at] > 0 && others <= kept.saturating_sub(there[at]),
                "{name}: {there:?}"
            );
            assert_eq!(look_around(&mut model, &view, kept), 0, "{name}, {at}");
            assert_eq!(bytes(&model), there, "{name}, {at}");
        }
    }
}

/// Those that wait count, and no new one has to come for the others to go.
#[test]
fn there_are_no_more_than_so_many_bytes_whoever_made_them() {
    let mut model = row(4);
    let near = view(1.0, 0, 1);
    look(&mut model, &near, usize::MAX);
    let orders = order_pictures(&mut model, &near, ANY).0;
    assert_eq!(orders.len(), 3);
    for order in &orders {
        assert!(order.begin());
        order.make(&mut Resources::default());
    }
    let there = bytes(&model);
    assert!(there.iter().all(|&bytes| bytes > 0));
    let making = take_pictures(&mut model, &near, &mut CpuShelf, (usize::MAX, there[0]));
    assert!(making.shown.is_empty());
    assert_eq!(bytes(&model), [there[0], 0, 0, 0]);
}

/// Nobody orders it again, so the frame that finds it on the way has to be told.
#[test]
fn a_picture_made_ahead_is_shown_once_its_frame_is_in_view() {
    let mut model = row(3);
    let near = view(0.5, 1, 1);
    look(&mut model, &near, usize::MAX);
    let orders = order_pictures(&mut model, &near, ANY).0;
    let [one, other] = &orders[..] else {
        panic!("{} orders", orders.len());
    };
    let of = |model: &Model, order: &Order| {
        let mut frames = model.placed();
        frames
            .position(|frame| Arc::ptr_eq(&frame.prepared, &order.prepared))
            .unwrap()
    };
    // It is being made when the view comes to its frame.
    let next = view(0.5, of(&model, one), 1);
    assert!(one.begin());
    let mut draw = |view: &View| {
        let making = take_pictures(&mut model, view, &mut CpuShelf, (usize::MAX, usize::MAX));
        let (orders, is_there) = order_pictures(&mut model, view, None);
        (making.shown.len(), orders.len(), is_there)
    };
    assert_eq!(draw(&next), (0, 0, false));
    assert!(one.make(&mut Resources::default()), "it is awaited");
    assert_eq!(draw(&next), (1, 0, false));
    // It gets done after a draw has taken what there was, and before that asks for more.
    let next = view(0.5, of(&model, other), 1);
    assert!(other.begin());
    take_pictures(&mut model, &next, &mut CpuShelf, (usize::MAX, usize::MAX));
    assert!(!other.make(&mut Resources::default()), "nobody knows yet");
    let (orders, is_there) = order_pictures(&mut model, &next, None);
    assert!(orders.is_empty() && is_there);
    // Of what is out of view nobody waits.
    let mut model = row(3);
    look(&mut model, &near, usize::MAX);
    let orders = order_pictures(&mut model, &near, ANY).0;
    assert!(orders[0].begin());
    assert!(!order_pictures(&mut model, &near, None).1);
    assert!(!orders[0].make(&mut Resources::default()));
    assert!(!order_pictures(&mut model, &near, None).1);
}

struct Another(u64);

impl Shelf for Another {
    fn id(&self) -> u64 {
        self.0
    }

    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        CpuShelf.put(rgba, width, height)
    }
}

/// The first draw on it has no time for all that waits. An ID of the old one may name another image there.
#[test]
fn nothing_of_a_lost_gpu_is_left_in_any_frame() {
    let mut model = row(4);
    let make = |model: &mut Model, view: &View| {
        for order in order_pictures(model, view, None).0 {
            assert!(order.begin());
            order.make(&mut Resources::default());
        }
    };
    let (far, near) = (view(0.5, 0, 4), view(1.0, 0, 3));
    let all = (usize::MAX, usize::MAX);
    make(&mut model, &far);
    let coarse = bytes(&model);
    take_pictures(&mut model, &far, &mut Another(1), all);
    make(&mut model, &near);
    let fine: Vec<usize> = bytes(&model)
        .iter()
        .zip(&coarse)
        .map(|(all, old)| all - old)
        .collect();
    assert!(fine[..3].iter().all(|&bytes| bytes > 0) && fine[3] == 0);
    let making = take_pictures(&mut model, &near, &mut Another(2), (0, usize::MAX));
    assert_eq!((making.shown.len(), making.left), (1, true));
    assert_eq!(bytes(&model), fine, "only what waited, also out of view");
}
