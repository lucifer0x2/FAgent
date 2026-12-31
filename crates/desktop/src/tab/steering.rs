//! Where a tab's camera goes: what it was asked to show, and the move that takes it there.
//! A goal stays until everything it depends on is computed, so a move that starts while the
//! board still loads ends at the right place.
use super::Tab;
use crate::board::{Area, Camera, Motion};

/// Height of a frame's name above it, in logical points, with the gap to the frame.
pub const LABEL_ROOM: f64 = 32.0;

#[derive(Debug, Clone, PartialEq)]
enum Goal {
    /// Every frame of the page.
    Page,
    /// A root frame fitted, or a node inside one centered.
    Node(String),
}

#[derive(Debug)]
struct Pending {
    goal: Goal,
    /// Move there; without it the camera jumps (the first look at a page).
    smooth: bool,
    /// What the camera was last sent to for this goal.
    aimed: Option<(Aim, Area)>,
}

/// A place to show, scene px.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Aim {
    Fit([f64; 4]),
    Reveal([f64; 4]),
}

/// The device pixels of the window. A camera that moves without zooming stays on them, so what is
/// drawn already can be shown again.
#[derive(Debug, Default)]
pub(super) struct Grid {
    /// `None` outside a window.
    pub(super) pixels_per_point: Option<f64>,
}

impl Grid {
    /// The place nearest to `to` that is whole pixels away from `from`.
    fn near(&self, from: f64, to: f64) -> f64 {
        match self.pixels_per_point {
            Some(pixels) => from + ((to - from) * pixels).round() / pixels,
            None => to,
        }
    }

    /// `to`, whole pixels away from `from` when the zoom is the same.
    fn on(&self, from: Camera, to: Camera) -> Camera {
        if from.zoom != to.zoom {
            return to;
        }
        Camera {
            x: self.near(from.x, to.x),
            y: self.near(from.y, to.y),
            ..to
        }
    }
}

/// The camera of the last pass, and since when it is there.
#[derive(Debug, Default)]
pub(super) struct Rest(Option<(Camera, f64)>);

#[derive(Debug, Default)]
pub(super) struct Steering {
    pending: Option<Pending>,
    motion: Option<Motion>,
}

impl Steering {
    fn request(&mut self, goal: Goal, smooth: bool) {
        self.pending = Some(Pending {
            goal,
            smooth,
            aimed: None,
        });
    }

    /// The camera stays where it is.
    pub(super) fn stop(&mut self) {
        *self = Self::default();
    }
}

impl Tab {
    /// Moves the camera to `node`: a root frame of the page is fitted, a node inside one is
    /// centered. A node of another page, or none at all, is ignored.
    pub fn focus(&mut self, node: String) {
        self.steering.request(Goal::Node(node), true);
    }

    /// The node the camera was asked to go to, before the board took it up.
    #[cfg(test)]
    pub(crate) fn focused(&self) -> Option<&str> {
        match &self.steering.pending.as_ref()?.goal {
            Goal::Node(node) => Some(node),
            Goal::Page => None,
        }
    }

    /// Moves the camera so the whole page shows.
    pub fn fit(&mut self) {
        self.steering.request(Goal::Page, true);
    }

    /// Moves to `zoom` around the center of `area`.
    pub fn zoom_to(&mut self, zoom: f64, area: Area, now: f64) {
        let target = self.heading().zoomed(zoom, area);
        self.steering.pending = None;
        self.go(target, now);
    }

    /// One zoom step in or out; quick repeated steps add up.
    pub fn zoom_step(&mut self, closer: bool, area: Area, now: f64) {
        self.zoom_to(self.heading().step(closer), area, now);
    }

    /// The user's own pan, which ends any move.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.steering.stop();
        let step = |from: f64, owed: f64, by: f64| {
            // An axis without input stands still, whatever it owes.
            if by == 0.0 {
                return (from, owed);
            }
            // What a step has beyond whole pixels goes with the next one.
            let to = from + owed + by;
            let at = self.grid.near(from, to);
            (at, to - at)
        };
        let (x, owed_x) = step(self.camera.x, self.owed.0, dx);
        let (y, owed_y) = step(self.camera.y, self.owed.1, dy);
        (self.camera.x, self.camera.y, self.owed) = (x, y, (owed_x, owed_y));
    }

    /// The user's own zoom around a canvas point, which ends any move.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64) {
        self.steering.stop();
        self.camera.zoom_at(factor, px, py);
    }

    /// The camera is on its way, or has a goal it did not look at yet: it needs another pass.
    pub fn is_moving(&self) -> bool {
        let new = |pending: &Pending| pending.aimed.is_none();
        let waits = self.steering.pending.as_ref().is_some_and(new);
        self.steering.motion.is_some() || (waits && self.document.is_some())
    }

    /// Brings the camera to where it belongs at `now` (seconds of one clock). `area` is the
    /// part of the canvas nothing covers.
    pub fn steer(&mut self, now: f64, area: Area) {
        // A page without frames waits for them: there is nothing to look at.
        let has_frames = self.page().is_some_and(|page| !page.frames.is_empty());
        if !self.placed && has_frames {
            self.camera = self.camera_for(Aim::Fit(self.board.extent()), area);
            self.placed = true;
            if self.steering.pending.is_none() {
                self.steering.request(Goal::Page, false);
            }
        }
        self.pursue(now, area);
        if let Some(motion) = self.steering.motion {
            self.camera = self.grid.on(self.camera, motion.at(now));
            if motion.is_over(now) {
                self.steering.motion = None;
            }
        }
        if self.rest.0.is_none_or(|(camera, _)| camera != self.camera) {
            self.rest.0 = Some((self.camera, now));
        }
    }

    /// For how many seconds the camera has stood still at `now`, whoever moved it.
    pub fn rested(&self, now: f64) -> f64 {
        self.rest.0.map_or(0.0, |(_, since)| now - since)
    }

    fn pursue(&mut self, now: f64, area: Area) {
        let Some(mut pending) = self.steering.pending.take() else {
            return;
        };
        if self.document.is_none() {
            self.steering.pending = Some(pending);
            return;
        }
        let Some((aim, settled)) = self.aim(&pending.goal) else {
            return;
        };
        if pending.aimed != Some((aim, area)) {
            pending.aimed = Some((aim, area));
            let target = self.camera_for(aim, area);
            if pending.smooth {
                self.go(target, now);
            } else {
                self.camera = target;
            }
        }
        if !settled {
            self.steering.pending = Some(pending);
        }
    }

    /// What to show for `goal` with what is known now, and whether that is final. `None`: the
    /// page does not have it.
    fn aim(&self, goal: &Goal) -> Option<(Aim, bool)> {
        // The heights of hug frames, found as they are computed, move the frames after them.
        let hugs = |page: &crate::board::Page| page.frames.iter().any(|frame| frame.hug);
        let still = self.remaining() == 0 || !self.page().is_some_and(hugs);
        let Goal::Node(node) = goal else {
            return Some((Aim::Fit(self.board.extent()), still));
        };
        let (page, frame) = self.document()?.locate(node)?;
        if page.id != self.page {
            return None;
        }
        let at = self.board.frames.iter().find(|at| at.id == frame.id)?;
        let whole = Aim::Fit([at.x, at.y, at.width, at.height]);
        if frame.id == *node {
            return Some((whole, still));
        }
        // The latest revision may have it at another place.
        let revision = self.model.snapshot_revision();
        let computed = self
            .model
            .frame(&frame.id)
            .is_some_and(|shown| Some(shown.revision) == revision);
        let known = still && (computed || self.frame_error(&frame.id).is_some());
        // Not drawn: its frame is not computed yet, or draws nothing for it.
        let aim = self
            .shape(node)
            .map_or(whole, |shape| Aim::Reveal(shape.rect));
        Some((aim, known))
    }

    fn camera_for(&self, aim: Aim, area: Area) -> Camera {
        match aim {
            Aim::Fit(content) => Camera::fit(content, area.below(LABEL_ROOM)),
            Aim::Reveal(node) => self.heading().reveal(node, area),
        }
    }

    /// The camera once the current move is over.
    fn heading(&self) -> Camera {
        self.steering
            .motion
            .map_or(self.camera, |motion| motion.target())
    }

    fn go(&mut self, target: Camera, now: f64) {
        let target = self.grid.on(self.camera, target);
        let motion = Motion::new(self.camera, target, now);
        self.steering.motion = (target != self.camera).then_some(motion);
    }
}

#[cfg(test)]
#[path = "steering_tests.rs"]
mod tests;
