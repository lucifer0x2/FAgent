//! Where the size of the selected node and its distances from the edges of its root frame are
//! written on the board: boxes in, lines and labels out. All in points of the window, on whole
//! pixels, and as large at every zoom.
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

/// Where labels may go.
pub struct Room {
    /// The parts of the board that nothing covers, the one to prefer first.
    pub areas: Vec<Rect>,
    /// The names of the frames, which stay readable.
    pub names: Vec<Rect>,
    pub pixels_per_point: f32,
}

impl Room {
    /// `rect` where it is, or as near to it as `area` allows, on whole pixels.
    fn within(&self, area: Rect, rect: Rect) -> Rect {
        let near = |at: f32, from: f32, to: f32| at.min(to).max(from);
        let corner = pos2(
            near(rect.left(), area.left(), area.right() - rect.width()),
            near(rect.top(), area.top(), area.bottom() - rect.height()),
        );
        let corner = corner.round_to_pixels(self.pixels_per_point);
        Rect::from_min_size(corner, rect.size())
    }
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
    /// that is too short for that, clear of the node.
    pub fn label(&self, size: Vec2, room: &Room) -> Option<Rect> {
        let fits = |area: &&Rect| area.width() >= size.x && area.height() >= size.y;
        let areas = room.areas.iter().filter(fits);
        let (part, area) = areas
            .filter_map(|area| Some((self.seen(*area)?, *area)))
            .max_by(|(a, _), (b, _)| a.span().total_cmp(&b.span()))?;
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
        Some(room.within(area, rect))
    }

    /// Beside a short line at the top of the frame a label can reach the frame's name. It then
    /// goes down as far as it must; where it would cover the node's edge, into the node or, when
    /// there is no room, next to it.
    fn below(&self, name: Rect, label: Rect) -> Rect {
        let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), label.size());
        let top = name.bottom() + 1.0;
        let lower = at(label.left(), top);
        let runs_over_node = self.to > self.from;
        if runs_over_node || !lower.intersects(self.node.expand(1.0)) {
            return lower;
        }
        let inside = at(label.left(), self.node.top() + BESIDE);
        match self.node.shrink(BESIDE).contains_rect(inside) {
            true => inside,
            false => at(self.node.right() + BESIDE, top),
        }
    }
}

/// The badge under `node`, else above it, else inside. It keeps off the frame names and the
/// `labels` of the lines, and moves sideways only as far as it must. `None` when nothing of the
/// node is in the room.
pub fn badge(node: Rect, size: Vec2, room: &Room, labels: &[Rect]) -> Option<Rect> {
    let fits = |area: &&Rect| area.width() >= size.x && area.height() >= size.y;
    let mut areas = room.areas.iter().filter(fits);
    let area = *areas.find(|area| area.intersects(node))?;
    let at = |top: f32| {
        let corner = pos2(node.center().x - size.x / 2.0, top);
        Rect::from_min_size(corner, size)
    };
    let below = node.bottom() + BADGE_GAP;
    let above = node.top() - BADGE_GAP - size.y;
    let is_free = |top: &f32| {
        let rect = room.within(area, at(*top));
        let mut taken = room.names.iter().chain(labels);
        *top >= area.top()
            && *top + size.y <= area.bottom()
            && !taken.any(|other| other.intersects(rect))
    };
    let inside = || node.bottom().min(area.bottom()) - BADGE_GAP - size.y;
    let top = [below, above].into_iter().find(is_free);
    Some(room.within(area, at(top.unwrap_or_else(inside))))
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
