//! Where the size of the selected node and its distances from the edges of its root frame are
//! written on the board: boxes in, lines and labels out. All in points of the window, on whole
//! pixels, and as large at every zoom.
use super::{
    room::{Room, MARGIN},
    segment::{Axis, Segment},
};
use crate::ui::inspector::decimal;
use egui::{pos2, Rect, Vec2};

/// Scene px. A shorter distance has no line.
const SHORTEST: f64 = 0.5;

/// Between a short line, or the edge it starts at, and the label beside it.
const BESIDE: f32 = 3.0;
/// Between the node's edge and the badge.
const BADGE_GAP: f32 = 6.0;

/// The badge's text.
pub fn size(width: f64, height: f64) -> String {
    format!("{} × {}", decimal(width), decimal(height))
}

/// The text of a line; `None` when there is none to draw.
pub fn distance(from_frame: f64) -> Option<String> {
    (from_frame.abs() >= SHORTEST).then(|| decimal(from_frame))
}

/// A dashed line from the middle of an edge of the node to the same edge of its root frame. Where
/// the node sticks out it runs back over the node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    node: Rect,
    /// From the node to the frame.
    run: Segment,
}

impl Line {
    pub fn up(node: Rect, frame: Rect) -> Self {
        let run = Segment {
            axis: Axis::Y,
            across: node.center().x,
            from: node.top(),
            to: frame.top(),
        };
        Self { node, run }
    }

    pub fn left(node: Rect, frame: Rect) -> Self {
        let run = Segment {
            axis: Axis::X,
            across: node.center().y,
            from: node.left(),
            to: frame.left(),
        };
        Self { node, run }
    }

    pub fn segment(&self) -> &Segment {
        &self.run
    }

    /// A label as large as `size`: in the middle of what is seen of the line, or beside a line
    /// that is too short for that. It keeps off the frame names, the labels before it and the
    /// node's edges; `None` when it cannot.
    pub fn label(&self, size: Vec2, room: &Room) -> Option<Rect> {
        let (part, area) = self.run.longest(size, room)?;
        let Segment { across, from, .. } = self.run;
        let beside = || {
            let corner = match self.run.axis {
                // Right of a line up.
                Axis::Y => pos2(across + BESIDE, from - BESIDE - size.y),
                // Above a line to the left.
                Axis::X => pos2(from - BESIDE - size.x, across - BESIDE - size.y),
            };
            Rect::from_min_size(corner, size)
        };
        let rect = self.run.over(part, size).unwrap_or_else(beside);
        let rect = room.within(area, rect);
        let name = room.names.iter().find(|name| name.intersects(rect));
        let rect = name.map_or(rect, |name| self.below(*name, rect));
        let rect = room.within(area, rect);
        let spares_node = |place| self.spares_node(place);
        room.nearest(area, rect, self.node, spares_node, |moved| self.way(moved))
    }

    /// Beside a short line at the top of the frame a label can reach the frame's name. It then
    /// goes down as far as it must; where it would cover the node's edge, into the node or, when
    /// there is no room, next to it.
    fn below(&self, name: Rect, label: Rect) -> Rect {
        let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), label.size());
        let top = name.bottom() + 1.0;
        let lower = at(label.left(), top);
        let inside = at(label.left(), self.node.top() + BESIDE);
        let mut places = [lower, inside].into_iter();
        let place = places.find(|place| self.spares_node(*place));
        place.unwrap_or_else(|| at(self.node.right() + BESIDE, top))
    }

    /// Whether `label` is beside the node or well in it. A line over the node has its label there.
    fn spares_node(&self, label: Rect) -> bool {
        let runs_over_node = self.run.to > self.run.from;
        // On whole pixels it can be a little nearer to the edge than it was put.
        let inner = self.node.shrink(BESIDE - 1.0);
        runs_over_node || !label.intersects(self.node.expand(1.0)) || inner.contains_rect(label)
    }

    /// How far a label is that has `moved`. Away from the node along the line it counts half, for
    /// there it still looks like the line's own; toward the node it counts twice.
    fn way(&self, moved: Vec2) -> f32 {
        let (along, across) = match self.run.axis {
            Axis::X => (moved.x, moved.y),
            Axis::Y => (moved.y, moved.x),
        };
        let is_away = along * (self.run.to - self.run.from) > 0.0;
        along.abs() * if is_away { 0.5 } else { 2.0 } + across.abs()
    }
}

/// The badge under `node`, else above it, inside or beside it. It keeps off the frame names, the
/// labels, and the lines between two nodes. `None` when nothing of the node is in the room, or all of that is
/// taken.
pub fn badge(node: Rect, size: Vec2, room: &Room) -> Option<Rect> {
    let mut areas = room.areas(size).filter(|area| area.intersects(node));
    areas.find_map(|area| {
        let inner = area.shrink(MARGIN);
        // As far to a side as it must.
        let at = |x: f32, y: f32| room.within(area, Rect::from_min_size(pos2(x, y), size));
        let below = node.bottom() + BADGE_GAP;
        let above = node.top() - BADGE_GAP - size.y;
        let inside = node.bottom().min(inner.bottom()) - BADGE_GAP - size.y;
        let fits = |top: &f32| *top >= inner.top() && *top + size.y <= inner.bottom();
        let tops = [below, above].into_iter().filter(fits).chain([inside]);
        let mut centered = tops.map(|top| at(node.center().x - size.x / 2.0, top));
        let beside = || {
            let sides = [node.right() + BADGE_GAP, node.left() - BADGE_GAP - size.x];
            let fits = |left: &f32| *left >= inner.left() && *left + size.x <= inner.right();
            let clear = |place: Rect| !place.intersects(node) && room.spares_lines(place);
            sides.into_iter().filter(fits).find_map(|x| {
                let side = at(x, node.center().y - size.y / 2.0);
                room.nearest(area, side, node, clear, Vec2::length)
            })
        };
        centered
            .find_map(|place| room.aside(area, place))
            .or_else(beside)
    })
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
