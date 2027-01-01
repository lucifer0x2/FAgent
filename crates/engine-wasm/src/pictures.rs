//! The pictures that effects need when a thread of its own makes them, as the desktop app has it: in every draw
//! it puts those that are done on its shelf ([`take_pictures`]) and asks for what the view still needs
//! ([`order_pictures`]). The web viewer has no thread for them: [`crate::make_pictures`].
use crate::draw::{at, is_shown, View};
use crate::frame::Frame;
use crate::model::Model;
use fagent_paint_vello::vello_common::kurbo::{Point, Vec2};
use fagent_paint_vello::{EncodeOptions, Making, PaintScene, Prepared, Resources, Shelf, Wanted};
use std::sync::{atomic::Ordering, Arc};

/// Bytes of the pictures of all boards together, also of those that wait to be shown. Beyond that boards that are not in
/// front lose theirs, then frames out of view, those first that were not seen for the longest. Only what is in view may take
/// more.
pub const PICTURES_KEPT: usize = 256 << 20;

/// Pixels that those of all frames in view may have together: with their smaller sizes, five sixths of
/// [`PICTURES_KEPT`].
const IN_VIEW: f64 = 40e6;

/// Pixels per px at most of what shows through a glass that is out of view.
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

    /// Makes it after that, on whichever thread. The next [`take_pictures`] finds it. True when the view waits for it.
    pub fn make(&self, resources: &mut Resources) -> bool {
        let nodes = &self.scene.nodes;
        let is_awaited = self.prepared.make_wanted(nodes, resources, &self.wanted);
        self.is_seen || is_awaited
    }

    /// In place of that, when it cannot be made: the effect is left out.
    pub fn give_up(&self) -> bool {
        self.prepared.give_up(&self.wanted) || self.is_seen
    }

    /// The most that it takes.
    fn bytes(&self) -> usize {
        (self.prepared).bytes_wanted(&self.scene.nodes, &self.wanted)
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
/// in scene px of the board. Drops those of other frames when there are more than `kept` bytes, whoever made them.
pub fn take_pictures(
    model: &mut Model,
    view: &View,
    shelf: &mut dyn Shelf,
    (bytes, kept): (usize, usize),
) -> Making {
    model.turn += 1;
    let (turn, room) = (model.turn, model.room);
    let (shown, mut hidden, _) = frames(model, view);
    // Before any is taken: there may be no time for those of all frames.
    for frame in shown.iter().chain(&hidden) {
        frame.prepared.leave_shelf(shelf.id());
    }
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
    let of = |frame: &&Frame| frame.prepared.picture_bytes();
    let mut there: usize = shown.iter().chain(&hidden).map(of).sum();
    if there <= kept {
        return all;
    }
    hidden.sort_by_key(|frame| frame.seen.load(Ordering::Relaxed));
    for frame in hidden {
        // The thread may have made one meanwhile, which counts the next time.
        let own = of(&frame);
        if there <= kept || own == 0 {
            continue;
        }
        there = there.saturating_sub(own);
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

/// The pictures that `view` needs and nobody makes yet, and whether one is there already since the last
/// [`take_pictures`]. If there are none to make and some may be made `ahead`, those of the frames around it, the nearest
/// first: they are then there when they come into view. All of these together take no more than so many bytes, and
/// so none is dropped for them, only to be made again.
pub fn order_pictures(model: &mut Model, view: &View, ahead: Option<usize>) -> (Vec<Order>, bool) {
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
    // After those are known: what is done in between is found here.
    let awaits = |frame: &&Frame| frame.prepared.awaits((at(frame, view), &options));
    let is_there = shown.iter().filter(|frame| awaits(frame)).count() > 0;
    if let Some(mut left) = ahead.filter(|_| orders.is_empty() && !hidden.is_empty()) {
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
        for frame in hidden {
            let own = of(frame, &whole, coarse, false);
            let bytes: usize = own.iter().map(Order::bytes).sum();
            if bytes > left {
                break;
            }
            left -= bytes;
            orders.extend(own);
        }
    }
    model.room = room;
    (orders, is_there)
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
