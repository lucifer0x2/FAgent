//! The pictures that effects need when a thread of its own makes them, as the desktop app has it: in every draw
//! it puts those that are done on its shelf ([`take_pictures`]) and asks for what the view still needs
//! ([`order_pictures`]). The web viewer has no thread for them: [`crate::make_pictures`].
use crate::draw::{at, is_shown, View};
use crate::frame::Frame;
use crate::model::Model;
use fagent_paint_vello::vello_common::kurbo::{Point, Vec2};
use fagent_paint_vello::{EncodeOptions, Making, PaintScene, Prepared, Resources, Shelf, Wanted};
use std::sync::{atomic::Ordering, Arc};

/// Bytes of the pictures of one board. Beyond that frames out of view lose theirs, those first that were not seen for
/// the longest.
pub const PICTURES_KEPT: usize = 256 << 20;

/// Pixels that those of all frames in view may have together: with their smaller sizes, five sixths of
/// [`PICTURES_KEPT`].
const IN_VIEW: f64 = 40e6;

/// Pixels per px at most of what shows through a glass that is out of view. Those are only made while all pictures have
/// less than half of [`PICTURES_KEPT`].
const AHEAD: f64 = 0.5;

/// Pixels per px for what shows through a glass, for a view of `scale` device px per px. Steps of 2, so that a picture
/// is made anew a few times from the whole page to one button, and never on the way back. A device
/// px has 0.85 to 1.7 of them: at the lower end it is still drawn as it is, and the next step is there before it
/// has to be stretched.
fn per_px(scale: f64) -> f64 {
    (1.7 * scale).log2().floor().exp2().clamp(1.0 / 64.0, 2.0)
}

/// A picture to be made, and what it is made of.
pub struct Order {
    scene: Arc<PaintScene>,
    prepared: Arc<Prepared>,
    wanted: Wanted,
    /// Its frame is in view.
    pub is_seen: bool,
}

impl Order {
    /// Has nobody order it again. False when there is nothing left to do.
    pub fn begin(&self) -> bool {
        self.prepared.begin(&self.wanted)
    }

    /// Makes it after that, on whichever thread. The next [`take_pictures`] finds it.
    pub fn make(&self, resources: &mut Resources) {
        let nodes = &self.scene.nodes;
        self.prepared.make_wanted(nodes, resources, &self.wanted);
    }
}

/// The frames of `model` that have effects, those in `view` first.
fn frames<'a>(
    model: &'a mut Model,
    view: &View,
) -> (Vec<&'a Frame>, Vec<&'a Frame>, &'a mut Resources) {
    let (frames, paint) = model.frames_and_paint();
    let frames = frames.into_iter().filter(|f| f.prepared.has_effects());
    let (shown, hidden) = frames.partition(|frame| is_shown(frame, view, paint));
    (shown, hidden, paint)
}

/// Puts pictures of the frames in `view` on `shelf`, `bytes` of them at most but one at least. Where they show is
/// in scene px of the board. Drops others when there are more than `kept` bytes.
pub fn take_pictures(
    model: &mut Model,
    view: &View,
    shelf: &mut dyn Shelf,
    (bytes, kept): (usize, usize),
) -> Making {
    model.turn += 1;
    let (turn, room) = (model.turn, model.room);
    let (shown, mut hidden, _) = frames(model, view);
    let mut all = Making::default();
    let mut left = bytes;
    let mut first = true;
    for frame in &shown {
        frame.seen.store(turn, Ordering::Relaxed);
        let mut more = |bytes: usize| {
            let fits = std::mem::take(&mut first) || bytes <= left;
            left = left.saturating_sub(bytes);
            fits
        };
        let making = frame.prepared.take(shelf, &mut more);
        let place = Vec2::new(frame.placement.x, frame.placement.y);
        all.shown.extend(making.shown.iter().map(|&r| r + place));
        all.failed = all.failed.or(making.failed);
        if making.left {
            all.left = true;
            break;
        }
    }
    if all.shown.is_empty() {
        return all;
    }
    let of = |frame: &&Frame| frame.prepared.picture_bytes();
    let mut there: usize = shown.iter().chain(&hidden).map(of).sum();
    hidden.sort_by_key(|frame| frame.seen.load(Ordering::Relaxed));
    for frame in hidden {
        if there <= kept {
            return all;
        }
        there -= of(&frame);
        frame.prepared.drop_pictures();
    }
    if there > kept {
        for frame in &shown {
            let nodes = &frame.scene.nodes;
            (frame.prepared).coarsen(nodes, (room, per_px(view.scale)));
        }
    }
    all
}

/// The pictures that `view` needs and nobody makes yet. If there are none and some may be made `ahead`, those of
/// the frames around it, the nearest first: they are then there when they come into view.
pub fn order_pictures(model: &mut Model, view: &View, ahead: bool) -> Vec<Order> {
    let options = view.options();
    let mut room = model.room;
    let (shown, mut hidden, paint) = frames(model, view);
    let per_px = per_px(view.scale);
    let pixels = |frame: &&Frame| {
        let seen = (at(frame, view), &options);
        (frame.prepared).pixels_shown(&frame.scene.nodes, seen, per_px)
    };
    room.fit_in(shown.iter().flat_map(pixels).collect(), IN_VIEW);
    let mut of = |frame: &Frame, options: &EncodeOptions, per_px: f64, is_seen: bool| {
        let (nodes, seen) = (&frame.scene.nodes, (at(frame, view), options));
        let wanted = (frame.prepared).wanted(nodes, paint, seen, (room, per_px));
        let order = |wanted| Order {
            scene: frame.scene.clone(),
            prepared: frame.prepared.clone(),
            wanted,
            is_seen,
        };
        wanted.into_iter().map(order).collect::<Vec<_>>()
    };
    let mut orders: Vec<Order> = (shown.iter())
        .flat_map(|frame| of(frame, &options, per_px, true))
        .collect();
    let bytes = |frame: &&Frame| frame.prepared.picture_bytes();
    let there = || shown.iter().chain(&hidden).map(bytes).sum::<usize>();
    if ahead && orders.is_empty() && !hidden.is_empty() && there() < PICTURES_KEPT / 2 {
        let middle = view.camera().inverse() * Point::new(view.width / 2.0, view.height / 2.0);
        let far = |frame: &&Frame| {
            let at = &frame.placement;
            let own = Point::new(at.x + at.width / 2.0, at.y + at.height / 2.0);
            own.distance_squared(middle)
        };
        hidden.sort_by(|a, b| far(a).total_cmp(&far(b)));
        // All of each frame.
        let whole = EncodeOptions {
            viewport: None,
            ..options
        };
        let coarse = per_px.min(AHEAD);
        orders = (hidden.iter())
            .flat_map(|frame| of(frame, &whole, coarse, false))
            .collect();
    }
    model.room = room;
    orders
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;
    use fagent_paint_vello::CpuShelf;
    use serde_json::json;

    /// `count` frames of 600 × 400 in a row, 1,000 px apart, each with a glass over a box.
    fn row(count: usize) -> Model {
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
            glass["effects"] = json!([{"type": "glass", "radius": 6}]);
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
            let orders = order_pictures(model, view, false);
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
        assert_eq!(bytes(&model), [one, one, one, one, 0], "nothing new came");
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
        assert!(order_pictures(&mut model, &near, true)
            .iter()
            .all(|order| order.is_seen));
        look(&mut model, &near, usize::MAX);
        assert!(order_pictures(&mut model, &near, false).is_empty());
        let orders = order_pictures(&mut model, &near, true);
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
        assert!(order_pictures(&mut model, &near, true).is_empty());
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
        for order in order_pictures(&mut model, &all, false) {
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
}
