//! Texts that an edge cannot cut glyph by glyph.
//!
//! A line is drawn one glyph after the other. Where two of them share a pixel of a clip's edge, they
//! are two parts, not one: 64 of 255 apart when they lie over each other, and up to 16 where they
//! only touch. Letters stand apart, so that is seldom: with tight letter spacing, in connected
//! scripts, where lines are closer than their ink. Such a text is cut in a layer of its own.
use super::part::is_empty;
use super::sweep::{GaveUp, Work};
use crate::cull::Shape;
use crate::resources::Font;
use fagent_layout::SceneNode;
use vello_common::kurbo::{flatten, Affine, BezPath, PathEl, Point, Rect};

/// Closer than this many device px, two glyphs share a pixel by more than a few 255ths.
const APART: f64 = 0.75;

/// Whether glyphs of text node `n` share a pixel where the edge of one of `clips` cuts them. `pixel`
/// is the side of a device pixel in scene px.
pub(super) fn meet_at_an_edge(
    n: &SceneNode,
    font: &mut Font,
    clips: &[Shape],
    pixel: f64,
    work: &mut Work,
) -> Result<bool, GaveUp> {
    let Some(size) = font.size(n.font_size) else {
        return Ok(false);
    };
    let edges: Vec<Edge> = clips.iter().flat_map(|clip| edges(clip, pixel)).collect();
    let mut here: Vec<Vec<Rect>> = vec![Vec::new(); edges.len()];
    for line in &n.lines {
        let Some(run) = font.run(&line.text, n.font_size, n.letter_spacing) else {
            continue;
        };
        let origin = (
            f64::from(n.bounds.x) + f64::from(line.x),
            f64::from(n.bounds.y) + f64::from(line.y),
        );
        for glyph in font.outlines(&run, n.font_size).iter() {
            let at = Affine::translate(origin)
                * Affine::translate((f64::from(glyph.x), f64::from(glyph.y)))
                * Affine::scale_non_uniform(size.scale, -size.scale);
            work.spend(8 * glyph.path.elements().len() + 4 * edges.len())?;
            let bounds = at.transform_rect_bbox(glyph.path.control_box());
            for (edge, here) in edges.iter().zip(&mut here) {
                if is_empty(bounds.intersect(edge.zone)) {
                    continue;
                }
                work.spend(60 * glyph.path.elements().len())?;
                here.extend(edge.ink(&glyph.path, at, bounds));
            }
        }
    }
    for here in &mut here {
        work.spend(20 * here.len())?;
        if has_neighbors(here, APART * pixel) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A stretch of a clip's edge.
struct Edge {
    /// What may share a pixel with it.
    zone: Rect,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Upright,
    Level,
    Round,
}

fn edges(clip: &Shape, pixel: f64) -> Vec<Edge> {
    let (all, round) = (clip.bounds(), clip.radius());
    let Rect { x0, y0, x1, y1 } = all;
    let mut edges = Vec::new();
    let mut edge = |zone: Rect, kind| {
        let zone = zone.abs().inflate(pixel, pixel);
        edges.push(Edge { zone, kind });
    };
    // Also where round corners take their ends: that is only more to look at.
    edge(Rect::new(x0, y0, x0, y1), Kind::Upright);
    edge(Rect::new(x1, y0, x1, y1), Kind::Upright);
    edge(Rect::new(x0, y0, x1, y0), Kind::Level);
    edge(Rect::new(x0, y1, x1, y1), Kind::Level);
    if round > 0.0 {
        for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
            let inner = |edge: f64, low: f64| if edge == low { round } else { -round };
            let corner = Rect::new(x, y, x + inner(x, x0), y + inner(y, y0));
            edge(corner, Kind::Round);
        }
    }
    edges
}

impl Edge {
    /// A box around the ink that the glyph `path`, whose box is `bounds`, has in the zone; `None`
    /// when it has none.
    fn ink(&self, path: &BezPath, at: Affine, bounds: Rect) -> Option<Rect> {
        // For an upright edge as if it were level, so that x runs along the edge.
        let turned = |p: Point| Point::new(p.y, p.x);
        let turn = |p: Point| {
            if self.kind == Kind::Upright {
                turned(p)
            } else {
                p
            }
        };
        let (low, high) = match self.kind {
            // Boxes are more than the ink in them, but there are few in a corner.
            Kind::Round => return Some(bounds.intersect(self.zone)),
            Kind::Upright => (self.zone.x0, self.zone.x1),
            Kind::Level => (self.zone.y0, self.zone.y1),
        };
        // The zone is taken as endless along the edge. Then the outline goes around all of the ink
        // in it, but for where the zone cuts it off.
        let mut ink: Option<Rect> = None;
        let mut line = |from: Point, to: Point| {
            let (from, to) = (turn(from), turn(to));
            if from.y.max(to.y) < low || from.y.min(to.y) > high {
                return;
            }
            let ends = if from.y == to.y {
                [from, to]
            } else {
                [low, high].map(|y| from.lerp(to, ((y - from.y) / (to.y - from.y)).clamp(0.0, 1.0)))
            };
            for end in ends {
                let point = Rect::from_points(end, end);
                ink = Some(ink.map_or(point, |ink| ink.union(point)));
            }
        };
        let (mut start, mut last) = (Point::ZERO, Point::ZERO);
        let mut follow = |el| match el {
            PathEl::MoveTo(p) => (start, last) = (p, p),
            PathEl::LineTo(p) => {
                line(last, p);
                last = p;
            }
            PathEl::ClosePath => {
                line(last, start);
                last = start;
            }
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        };
        // Finer than what counts as apart by far.
        flatten(
            (at * path).elements().iter().copied(),
            (high - low) * 0.03,
            &mut follow,
        );
        ink.map(|ink| Rect::from_points(turn(ink.origin()), turn(Point::new(ink.x1, ink.y1))))
    }
}

/// Whether two of `ink` are closer than `apart`.
fn has_neighbors(ink: &mut [Rect], apart: f64) -> bool {
    ink.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    (0..ink.len()).any(|i| {
        let near = |next: &&Rect| next.x0 - ink[i].x1 < apart;
        let mut nexts = ink[i + 1..].iter().take_while(near);
        nexts.any(|next| next.y0 - ink[i].y1 < apart && ink[i].y0 - next.y1 < apart)
    })
}
