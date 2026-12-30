//! Joining shapes of equal paint into one path, only where that cannot change the picture. As one
//! path, shapes that overlap cut holes into each other or lose the darker place where they lie over
//! one another. What decides is the ink box of each subpath, not the exact outline.
use super::{Color, Shape, Stroke};
use fagent_vector::{
    ink,
    kurbo::{BezPath, Cap, Join, PathEl, PathSeg, Point, Rect, Shape as _},
    scan, Outline, Path, StrokeStyle, ViewBox, MITER_LIMIT,
};

/// What [`Part::stroke_hides_fill`] may do for one file: enough for a dozen round dots, or for half as
/// many when the line has a width too. The unit is one segment looked at from one place.
pub(super) const MAX_LOOKS: usize = 20_000;
/// What the outline of a stroke costs for each element of the path, in the same unit.
const OUTLINE_LOOKS: usize = 200;

/// A shape with what has to be known about its geometry.
#[derive(Clone)]
pub(super) struct Part {
    pub shape: Shape,
    pieces: Vec<Piece>,
}

/// A subpath that draws something.
#[derive(Clone)]
struct Piece {
    ink: Rect,
    /// Of its path, arcs as curves.
    elements: usize,
    /// Its last command is `Z`.
    closed: bool,
    /// From its end to its start.
    gap: f64,
}

impl Part {
    /// Fails for path data that a vector does not take.
    pub fn new(shape: Shape) -> Result<Self, String> {
        let path = scan(&shape.d).map_err(|e| e.to_string())?.outline;
        let stroke = shape.stroke.as_ref();
        let makes_dots = stroke.is_some_and(|stroke| stroke.cap != "butt" && stroke.dash.is_none());
        let subpaths = path
            .elements()
            .chunk_by(|_, next| !matches!(next, PathEl::MoveTo(_)));
        let pieces = subpaths.filter_map(|subpath| {
            let end = |element: Option<&PathEl>| element.and_then(PathEl::end_point);
            let start = end(subpath.first()).unwrap_or(Point::ZERO);
            let last = end(subpath.iter().rfind(|el| !matches!(el, PathEl::ClosePath)));
            // Without a segment there is nothing to see but the caps.
            let is_dot = makes_dots && subpath.len() > 1;
            let dot = || is_dot.then(|| Rect::from_points(start, start));
            Some(Piece {
                ink: ink(&BezPath::from_vec(subpath.to_vec())).or_else(dot)?,
                elements: subpath.len(),
                closed: matches!(subpath.last(), Some(PathEl::ClosePath)),
                gap: (last.unwrap_or(start) - start).hypot(),
            })
        });
        let pieces = pieces.collect();
        Ok(Self { shape, pieces })
    }

    /// Whether the stroke lies over everything that the fill paints, also when it is as wide as each of
    /// `widths`. Icon sets draw dots that way, and then the fill can be left out. `looks` are left of
    /// [`MAX_LOOKS`]; without them the fill stays, which is the same picture.
    pub fn stroke_hides_fill(&self, widths: &[f64], view: &ViewBox, looks: &mut usize) -> bool {
        let (Some(stroke), [piece]) = (&self.shape.stroke, &self.pieces[..]) else {
            return false;
        };
        is_opaque(&stroke.ink.color)
            && stroke.ink.opacity >= 1.0
            && stroke.dash.is_none()
            // Another join can leave out a corner that points inwards.
            && stroke.join == "round"
            // An open end is no outline, although the fill ends there.
            && (piece.closed || (stroke.cap == "round" && piece.gap <= 1e-3 * stroke.width))
            && self.is_under(piece, stroke.width, view, looks)
            && widths.iter().all(|width| self.is_under(piece, *width, view, looks))
    }

    /// Whether a round stroke of this width around a closed path with this ink covers its inside.
    /// It does where the path is no wider than the stroke: no place in it is further than half of
    /// that from the path. But the outline that painters fill can still have a thin gap in a few odd
    /// shapes, so some places are looked at as well.
    fn is_under(&self, piece: &Piece, width: f64, view: &ViewBox, looks: &mut usize) -> bool {
        const STEPS: usize = 9;
        let ink = piece.ink;
        // Arcs are a little off as curves. A stroke wider than the view box is no dot, and its
        // outline can have very many segments.
        if ink.width().min(ink.height()) > 1.001 * width || width > view.longest() {
            return false;
        }
        let mut spend = |cost: usize| {
            let left = looks.checked_sub(cost);
            *looks = left.unwrap_or(0);
            left.is_some()
        };
        if !spend(piece.elements * OUTLINE_LOOKS) {
            return false;
        }
        let style = StrokeStyle {
            width,
            cap: Cap::Round,
            join: Join::Round,
            miter_limit: MITER_LIMIT,
            dash: None,
        };
        let Ok(Path { outline: path, .. }) = scan(&self.shape.d) else {
            return false;
        };
        let stroke = Outline::stroke(&path, &style, view, &mut 0).path;
        // Beside the middle, as a circle just as wide as the stroke leaves a point there.
        let share = |step: usize| (step as f64 + 0.55) / STEPS as f64;
        (0..STEPS).all(|row| {
            let y = ink.y0 + ink.height() * share(row);
            let (path, stroke) = (beside(&path, y), beside(&stroke, y));
            spend(STEPS * (path.elements().len() + stroke.elements().len()))
                && (0..STEPS).all(|column| {
                    let place = Point::new(ink.x0 + ink.width() * share(column), y);
                    path.winding(place) == 0 || stroke.winding(place) != 0
                })
        })
    }

    /// Whether `next`, which is painted right over this, can be painted as one path with it.
    fn takes(&self, next: &Self) -> bool {
        let (this, that) = (&self.shape, &next.shape);
        let alike = this.fill == that.fill
            && this.stroke == that.stroke
            && this.even_odd == that.even_odd
            && this.opacity == that.opacity;
        if !alike {
            return false;
        }
        match (&this.fill, &this.stroke) {
            // There is a limit to the dashes of one path, and beyond it they are drawn solid.
            (_, Some(stroke)) if stroke.dash.is_some() => false,
            // Outlines of strokes all turn the same way, so they never cut holes.
            (None, Some(stroke)) if this.opacity >= 1.0 && is_opaque(&stroke.ink.color) => true,
            _ => self.is_apart(next),
        }
    }

    /// Whether nothing that `next` paints meets anything that this paints.
    pub fn is_apart(&self, next: &Self) -> bool {
        let [here, there] = [self, next].map(|part| part.shape.stroke.as_ref().map_or(0.0, reach));
        let apart = |a: Rect, b: Rect| {
            let (a, b) = (a.inflate(here, here), b.inflate(there, there));
            a.x0 >= b.x1 || b.x0 >= a.x1 || a.y0 >= b.y1 || b.y0 >= a.y1
        };
        let mut pieces = self.pieces.iter();
        pieces.all(|a| next.pieces.iter().all(|b| apart(a.ink, b.ink)))
    }
}

/// Only the segments of `path` that can wind around a place with this `y`.
fn beside(path: &BezPath, y: f64) -> BezPath {
    let beside = |segment: &PathSeg| {
        let cubic = segment.to_cubic();
        let ys = [cubic.p0.y, cubic.p1.y, cubic.p2.y, cubic.p3.y];
        ys.iter().any(|v| *v <= y) && ys.iter().any(|v| *v >= y)
    };
    BezPath::from_path_segments(path.segments().filter(beside))
}

/// How far a stroke goes from its path at most: miters two widths, as the miter limit is 4.
pub(super) fn reach(stroke: &Stroke) -> f64 {
    match stroke.join {
        "miter" => 2.0 * stroke.width,
        // Half of the diagonal of a square cap.
        _ => 0.75 * stroke.width,
    }
}

pub(super) fn is_opaque(color: &Color) -> bool {
    match color {
        Color::Current => true,
        Color::Literal(hex) => hex.len() == "#RRGGBB".len(),
    }
}

/// `parts`, bottom first, with neighbors of equal paint as one where the picture stays the same.
pub(super) fn merged(parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    for part in parts {
        match out.last_mut() {
            Some(last) if last.takes(&part) => {
                // It begins with an absolute `M`.
                last.shape.d.push_str(&part.shape.d);
                last.pieces.extend(part.pieces);
            }
            _ => out.push(part),
        }
    }
    out
}
