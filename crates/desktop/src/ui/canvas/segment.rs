//! A level or upright line on the board, as thick at every zoom. All in points of the window, on
//! whole pixels.
use super::room::{Room, MARGIN};
use egui::{emath::GuiRounding, pos2, Pos2, Rangef, Rect, Vec2};

const THICKNESS: f32 = 1.0;
const DASH: f32 = 4.0;
/// From the start of a dash to the next one.
const PERIOD: f32 = 7.0;
/// What has to be seen of a line on both sides of a label on it.
const TAIL: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn point(self, along: f32, across: f32) -> Pos2 {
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub axis: Axis,
    /// Its place on the other axis.
    pub across: f32,
    pub from: f32,
    pub to: f32,
}

impl Segment {
    /// The part of it in `area`; of no length for a short distance at a low zoom.
    pub fn seen(&self, area: Rect) -> Option<Rangef> {
        let (along, across) = self.axis.ranges(area);
        let part = Rangef::new(self.from, self.to)
            .as_positive()
            .intersection(along);
        (across.contains(self.across) && part.min <= part.max).then_some(part)
    }

    pub fn rect(&self, pixels_per_point: f32) -> Rect {
        let along = Rangef::new(self.from, self.to).as_positive();
        let across = Rangef::point(self.across).expand(THICKNESS / 2.0);
        let rect = self.axis.rect(along, across);
        rect.round_to_pixels(pixels_per_point)
    }

    /// The dashes in `area`. They begin at `from`, so they move with it.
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
        starts
            .take_while(|start| *start < far)
            .map(|start| Rangef::new(start.max(near), (start + DASH).min(far)))
            .filter(|dash| dash.min < dash.max)
            .map(|dash| {
                let at = |way: f32| self.from + if back { -way } else { way };
                let dash = Self {
                    from: at(dash.min),
                    to: at(dash.max),
                    ..*self
                };
                dash.rect(pixels_per_point)
            })
            .collect()
    }

    /// The longest part of it that is seen in one area with room for a label as large as `size`,
    /// and that area.
    pub fn longest(&self, size: Vec2, room: &Room) -> Option<(Rangef, Rect)> {
        // A line in the margin of an area has a label too, but not there.
        let seen = |area: Rect| {
            let (inner, _) = self.axis.ranges(area.shrink(MARGIN));
            Some((self.seen(area)?.intersection(inner), area))
        };
        let parts = room.areas(size).filter_map(seen);
        parts.max_by(|(a, _), (b, _)| a.span().total_cmp(&b.span()))
    }

    /// A label in the middle of a `part`, unless that is too short to be seen beside it.
    pub fn over(&self, part: Rangef, size: Vec2) -> Option<Rect> {
        let (along, _) = self.axis.ranges(Rect::from_min_size(Pos2::ZERO, size));
        let middle = self.axis.point(part.center(), self.across);
        (part.span() >= along.span() + 2.0 * TAIL).then(|| Rect::from_center_size(middle, size))
    }
}
