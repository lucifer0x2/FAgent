//! What is under a point of the board, and the selection that a press or a key makes from it.
use super::Tab;
use crate::board::Camera;

/// All that decides what is under a point.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    at: (f64, f64),
    camera: Camera,
    content: u64,
}

/// The last answer, for a pointer that rests.
#[derive(Default)]
pub(super) struct Picked {
    last: Option<(Look, Option<String>)>,
    /// Hit tests since the tab opened.
    tests: usize,
}

impl Tab {
    /// Selects what is at a canvas point, or nothing.
    pub fn select_at(&mut self, px: f64, py: f64) {
        let hit = self.hit_at(px, py);
        self.select(hit);
    }

    /// What is drawn at a canvas point: the topmost node, else the frame there. Looked up again
    /// only when the point, the camera or the board has changed.
    pub fn hit_at(&mut self, px: f64, py: f64) -> Option<String> {
        let look = Look {
            at: (px, py),
            camera: self.camera,
            content: self.content,
        };
        if let Some((_, hit)) = self.picked.last.as_ref().filter(|(last, _)| *last == look) {
            return hit.clone();
        }
        self.picked.tests += 1;
        let hit = self.guard(|tab| {
            let node = tab.drawn_at(px, py).next();
            node.or_else(|| tab.frame_at(px, py)).map(str::to_owned)
        });
        let hit = hit.flatten();
        self.picked.last = Some((look, hit.clone()));
        hit
    }

    /// The nodes at a canvas point from the topmost down, `most` at most.
    pub fn layers_at(&mut self, px: f64, py: f64, most: usize) -> Vec<String> {
        let layers = self.guard(|tab| {
            let mut layers: Vec<String> = Vec::new();
            for node in tab.drawn_at(px, py).chain(tab.frame_at(px, py)) {
                // In two frames for a moment, or a frame that is drawn.
                if !layers.iter().any(|layer| layer == node) {
                    layers.push(node.to_owned());
                }
                if layers.len() == most {
                    break;
                }
            }
            layers
        });
        layers.unwrap_or_default()
    }

    /// The hit tests that [`Tab::hit_at`] has made.
    #[cfg(test)]
    pub(crate) fn hit_tests(&self) -> usize {
        self.picked.tests
    }

    /// The nodes drawn at a canvas point, from the topmost down.
    fn drawn_at(&self, px: f64, py: f64) -> impl Iterator<Item = &str> {
        let (x, y) = self.camera.scene(px, py);
        // Not `Model::hit_test`: it passes over frames that still show an earlier revision.
        let frames = self.board.frames.iter().rev();
        let frames = frames.filter_map(|at| Some((at, self.model.frame(&at.id)?)));
        let drawn = frames.flat_map(move |(at, frame)| frame.hits(x - at.x, y - at.y));
        // What an earlier revision had there may be gone.
        drawn.filter(|node| self.has(node))
    }

    /// The root frame at a canvas point.
    pub fn frame_at(&self, px: f64, py: f64) -> Option<&str> {
        let (x, y) = self.camera.scene(px, py);
        let inside = |from: f64, side: f64, at: f64| at >= from && at <= from + side;
        let mut frames = self.board.frames.iter().rev();
        let hit = frames.find(|at| inside(at.x, at.width, x) && inside(at.y, at.height, y))?;
        Some(&hit.id)
    }

    /// Selects the first child on show of the selected node, when it has one.
    pub fn select_child(&mut self) {
        let child = self.guard(|tab| {
            let selected = tab.selection()?;
            let frame = tab.model.frame(tab.holder(selected)?)?;
            let mut nodes = frame.scene.nodes.iter().filter(|node| !node.hidden);
            let child = nodes
                .find(|node| node.parent_id.as_deref() == Some(selected) && tab.has(&node.id))?;
            Some(child.id.clone())
        });
        self.step_to(child.flatten());
    }

    /// Selects the node around the selected one; a root frame has none.
    pub fn select_parent(&mut self) {
        let parent = self.guard(|tab| {
            let selected = tab.selection()?;
            let frame = tab.model.frame(tab.holder(selected)?)?;
            let parent = frame.node(selected)?.parent_id.clone();
            parent.filter(|parent| tab.has(parent))
        });
        self.step_to(parent.flatten());
    }

    fn step_to(&mut self, node: Option<String>) {
        if node.is_some() {
            self.select(node);
        }
    }
}

#[cfg(test)]
#[path = "pick_tests.rs"]
mod tests;
