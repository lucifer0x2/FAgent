//! Where the size of the selected node and its distances from the edges of its root frame are
//! written on the board: boxes in, lines and labels out. All in points of the window, on whole
//! pixels, and as large at every zoom.
use super::room::{Room, MARGIN};
use crate::ui::inspector::decimal;
use egui::{emath::GuiRounding, pos2, vec2, Pos2, Rangef, Rect, Vec2};

/// Scene px. A shorter distance has no line.
const SHORTEST: f64 = 0.5;

const THICKNESS: f32 = 1.0;
const DASH: f32 = 4.0;
/// From the start of a dash to the next one.
const PERIOD: f32 = 7.0;
/// What has to be seen of a line on both sides of a label on it.
const TAIL: f32 = 5.0;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn point(self, along: f32, across: f32) -> Pos2 {
        match self {
            Self::X => pos2(along, across),
            Self::Y => pos2(across, along),
        }
    }

    fn rect(self, along: Rangef, across: Rangef) -> Rect {
        match self {
            Self::X => Rect::from_x_y_ranges(along, across),
            Self::Y => Rect::from_x_y_ranges(across, along),
        }
    }

    /// The sides of `rect` along this axis and across it.
    fn ranges(self, rect: Rect) -> (Rangef, Rangef) {
        match self {
            Self::X => (rect.x_range(), rect.y_range()),
            Self::Y => (rect.y_range(), rect.x_range()),
        }
    }
}

/// A dashed line from the middle of an edge of the node to the same edge of its root frame. Where
/// the node sticks out it runs back over the node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    axis: Axis,
    node: Rect,
    /// Its place on the other axis.
    across: f32,
    /// At the node.
    from: f32,
    /// At the frame.
    to: f32,
}

impl Line {
    pub fn up(node: Rect, frame: Rect) -> Self {
        Self {
            axis: Axis::Y,
            node,
            across: node.center().x,
            from: node.top(),
            to: frame.top(),
        }
    }

    pub fn left(node: Rect, frame: Rect) -> Self {
        Self {
            axis: Axis::X,
            node,
            across: node.center().y,
            from: node.left(),
            to: frame.left(),
        }
    }

    /// The part of it in `area`; of no length for a short distance at a low zoom.
    fn seen(&self, area: Rect) -> Option<Rangef> {
        let (along, across) = self.axis.ranges(area);
        let part = Rangef::new(self.from, self.to)
            .as_positive()
            .intersection(along);
        (across.contains(self.across) && part.min <= part.max).then_some(part)
    }

    /// The dashes in `area`. They begin at the node, so they move with it.
    pub fn dashes(&self, area: Rect, pixels_per_point: f32) -> Vec<Rect> {
        let Some(part) = self.seen(area) else {
            return Vec::new();
        };
        let back = self.to < self.from;
        // Only those that are seen: a frame can be a million points high.
        let near = match back {
            true => self.from - part.max,
            false => part.min - self.from,
        };
        let far = near + part.span();
        let first = (near / PERIOD).floor();
        let starts = (0..).map(|index| (first + index as f32) * PERIOD);
        let across = Rangef::point(self.across).expand(THICKNESS / 2.0);
        starts
            .take_while(|start| *start < far)
            .map(|start| Rangef::new(start.max(near), (start + DASH).min(far)))
            .filter(|dash| dash.min < dash.max)
            .map(|dash| {
                let at = |way: f32| self.from + if back { -way } else { way };
                let along = Rangef::new(at(dash.min), at(dash.max)).as_positive();
                let dash = self.axis.rect(along, across);
                dash.round_to_pixels(pixels_per_point)
            })
            .collect()
    }

    /// A label as large as `size`: in the middle of what is seen of the line, or beside a line
    /// that is too short for that. It keeps off the frame names, the labels before it and the
    /// node's edges; `None` when it cannot.
    pub fn label(&self, size: Vec2, room: &Room) -> Option<Rect> {
        // A line in the margin of an area has a label too, but not there.
        let seen = |area: Rect| {
            let (inner, _) = self.axis.ranges(area.shrink(MARGIN));
            Some((self.seen(area)?.intersection(inner), area))
        };
        let parts = room.areas(size).filter_map(seen);
        let (part, area) = parts.max_by(|(a, _), (b, _)| a.span().total_cmp(&b.span()))?;
        let (along, _) = self.axis.ranges(Rect::from_min_size(pos2(0.0, 0.0), size));
        let rect = if part.span() >= along.span() + 2.0 * TAIL {
            Rect::from_center_size(self.axis.point(part.center(), self.across), size)
        } else {
            let corner = match self.axis {
                // Right of a line up.
                Axis::Y => vec2(self.across + BESIDE, self.from - BESIDE - size.y),
                // Above a line to the left.
                Axis::X => vec2(self.from - BESIDE - size.x, self.across - BESIDE - size.y),
            };
            Rect::from_min_size(corner.to_pos2(), size)
        };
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
        let runs_over_node = self.to > self.from;
        // On whole pixels it can be a little nearer to the edge than it was put.
        let inner = self.node.shrink(BESIDE - 1.0);
        runs_over_node || !label.intersects(self.node.expand(1.0)) || inner.contains_rect(label)
    }

    /// How far a label is that has `moved`. Away from the node along the line it counts half, for
    /// there it still looks like the line's own; toward the node it counts twice.
    fn way(&self, moved: Vec2) -> f32 {
        let (along, across) = match self.axis {
            Axis::X => (moved.x, moved.y),
            Axis::Y => (moved.y, moved.x),
        };
        let is_away = along * (self.to - self.from) > 0.0;
        along.abs() * if is_away { 0.5 } else { 2.0 } + across.abs()
    }
}

/// The badge under `node`, else above it, inside or beside it. It keeps off the frame names and
/// the labels of the lines. `None` when nothing of the node is in the room, or all of that is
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
            let clear = |place: Rect| !place.intersects(node);
            sides.into_iter().filter(fits).find_map(|x| {
                let side = at(x, node.center().y - size.y / 2.0);
                room.nearest(area, side, node, clear, Vec2::length)
            })
        };
        centered.find(|place| room.is_free(*place)).or_else(beside)
    })
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
