//! Where on the board there is room for a label. All in points of the window.
use egui::{emath::GuiRounding, pos2, Pos2, Rect, Vec2};

/// Between a label and the end of an area.
pub const MARGIN: f32 = 6.0;
/// Between a label that had to move and what it moved away from.
const GAP: f32 = 3.0;
/// The farthest a label moves: beyond that nobody sees what it belongs to.
const REACH: f32 = 64.0;

pub struct Room {
    /// The parts of the board that nothing covers, the one to prefer first.
    pub areas: Vec<Rect>,
    /// The names of the frames, which stay readable.
    pub names: Vec<Rect>,
    /// The labels that have their place.
    pub labels: Vec<Rect>,
    pub pixels_per_point: f32,
}

impl Room {
    /// The areas that take a label as large as `size`.
    pub fn areas(&self, size: Vec2) -> impl Iterator<Item = Rect> + '_ {
        let takes = move |area: &Rect| {
            let inner = area.shrink(MARGIN);
            inner.width() >= size.x && inner.height() >= size.y
        };
        self.areas.iter().copied().filter(takes)
    }

    /// `rect` where it is, or as near to it as `area` with its margin allows, on whole pixels.
    pub fn within(&self, area: Rect, rect: Rect) -> Rect {
        let area = area.shrink(MARGIN);
        let near = |at: f32, from: f32, to: f32| at.min(to).max(from);
        let corner = pos2(
            near(rect.left(), area.left(), area.right() - rect.width()),
            near(rect.top(), area.top(), area.bottom() - rect.height()),
        );
        let corner = corner.round_to_pixels(self.pixels_per_point);
        Rect::from_min_size(corner, rect.size())
    }

    /// Whether `rect` keeps off the frame names and the labels.
    pub fn is_free(&self, rect: Rect) -> bool {
        let mut taken = self.names.iter().chain(&self.labels);
        !taken.any(|other| other.intersects(rect))
    }

    /// `rect` if it is free and `spares` the node, else the place in `area` that is and has the
    /// shortest `way` from it. A label moves just past what is taken or an edge of the node, and
    /// not out of reach.
    pub fn nearest(
        &self,
        area: Rect,
        rect: Rect,
        node: Rect,
        spares: impl Fn(Rect) -> bool,
        way: impl Fn(Vec2) -> f32,
    ) -> Option<Rect> {
        let is_clear = |place: &Rect| self.is_free(*place) && spares(*place);
        if is_clear(&rect) {
            return Some(rect);
        }
        let reach = rect.expand(REACH);
        let taken = self.names.iter().chain(&self.labels).copied();
        let taken = taken.filter(|other| other.intersects(reach));
        // Past a corner is past two edges, out of the node or into it.
        let corners = [node.min, node.max].map(|at| Rect::from_min_max(at, at));
        let (mut lefts, mut tops) = (vec![rect.left()], vec![rect.top()]);
        for other in taken.chain(corners).map(|other| other.expand(GAP)) {
            lefts.extend([other.left() - rect.width(), other.right()]);
            tops.extend([other.top() - rect.height(), other.bottom()]);
        }
        let at = |corner: Pos2| self.within(area, Rect::from_min_size(corner, rect.size()));
        let places = lefts
            .iter()
            .flat_map(|left| tops.iter().map(|top| at(pos2(*left, *top))))
            .filter(|place| reach.contains_rect(*place) && is_clear(place));
        let far = |place: &Rect| way(place.min - rect.min);
        places.min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}
