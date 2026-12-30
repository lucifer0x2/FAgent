//! Vectors whose entries are one shape (`op`). Vello has no outline of such a shape: the entries are
//! drawn into a layer one after the other, each by a rule of its own, and that is the alpha of what
//! paints them. A shape that a fill rule draws as well is an outline like any other
//! ([`fagent_vector::join`]).
use super::{Body, Outlines};
use crate::color;
use crate::lines::Drawn;
use crate::paint::Brushes;
use crate::painter::Painter;
use crate::shadow::Filled;
use fagent_layout::{FillRule, PathOp, SceneVector};
use fagent_vector::join::{self, around, covered, Joined as Shape};
use fagent_vector::{Op, Outline, ViewBox};
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect, Shape as _};
use vello_common::peniko::{BlendMode, Color, Compose, Fill};

/// Several outlines that cover one shape.
#[derive(Debug)]
pub(super) struct Joined {
    /// The first one adds.
    steps: Vec<Step>,
    /// Around it, in view box units.
    pub ink: Rect,
    /// About how much of it there is.
    pub area: f64,
}

#[derive(Debug)]
struct Step {
    op: Op,
    even_odd: bool,
    drawn: Arc<Drawn>,
}

/// The entries of a vector, as far as they decide about its shape, and the longest side of its view box.
pub(super) type Key<'a> = (Vec<(&'a str, PathOp, bool)>, u64);

pub(super) fn key<'a>(vector: &'a SceneVector, view: &ViewBox) -> Key<'a> {
    let parts = vector.parts.iter().map(|part| {
        let even_odd = part.fill_rule == Some(FillRule::Evenodd);
        (&part.d[..], part.op.unwrap_or_default(), even_odd)
    });
    (parts.collect(), view.longest().to_bits())
}

/// What the entries `parts` cover; `None` when nothing is left.
pub(super) fn body<'a>(
    parts: &[(&'a str, PathOp, bool)],
    view: &ViewBox,
    outlines: &mut Outlines<'a>,
) -> Option<Body> {
    let paths = parts.iter().map(|(d, ..)| outlines.path(d).cloned());
    let paths = paths.collect::<Option<Vec<BezPath>>>()?;
    let shapes = paths.iter().zip(parts);
    let shapes = shapes.map(|(path, &(_, op, even_odd))| Shape {
        path,
        even_odd,
        op: op.into(),
    });
    let steps = join::steps(&shapes.collect::<Vec<_>>());
    let whole = |step: &join::Step| -> BezPath {
        let parts = step.parts.iter().flat_map(|part| paths[*part].iter());
        parts.collect()
    };
    let kept = outlines.kept.clone();
    let drawn = |outline| Arc::new(Drawn::new(outline, view.longest(), kept.clone()));
    if let [one] = &steps[..] {
        let (path, even_odd) = (whole(one), one.even_odd);
        let mut outline = Outline::fill(&path, even_odd);
        outline.ink?;
        if one.parts.len() > 1 {
            // Where entries lie over each other it has counted both.
            let op = one.op;
            let shape = Shape {
                path: &path,
                even_odd,
                op,
            };
            let covered = covered(&[shape], &mut outlines.budget.area);
            outline.area = outline.area.min(covered);
        }
        let drawn = drawn(outline);
        return Some(Body::One { drawn, even_odd });
    }
    let whole: Vec<BezPath> = steps.iter().map(whole).collect();
    let shapes = steps.iter().zip(&whole).map(|(step, path)| Shape {
        path,
        even_odd: step.even_odd,
        op: step.op,
    });
    let shapes: Vec<Shape> = shapes.collect();
    let ink = around(&shapes)?;
    let area = covered(&shapes, &mut outlines.budget.area);
    let steps = steps.iter().zip(&whole).map(|(step, path)| Step {
        op: step.op,
        even_odd: step.even_odd,
        drawn: drawn(Outline::fill(path, step.even_odd)),
    });
    Some(Body::Joined(Arc::new(Joined {
        steps: steps.collect(),
        ink,
        area,
    })))
}

impl Joined {
    pub fn drawn(&self) -> impl Iterator<Item = &Arc<Drawn>> {
        self.steps.iter().map(|step| &step.drawn)
    }

    /// Each outline by itself, when they only add up: an opaque color needs no layer for them. With the area
    /// of each that is left to it where they lie over each other, the same share of all.
    pub fn sums(&self) -> Option<impl Iterator<Item = (Body, f64)> + '_> {
        let adds = self.steps.iter().all(|step| step.op == Op::Union);
        let all: f64 = self.drawn().map(|drawn| drawn.outline.area).sum();
        let share = (self.area / all.max(f64::MIN_POSITIVE)).min(1.0);
        let bodies = self.steps.iter().map(move |step| {
            let body = Body::One {
                drawn: step.drawn.clone(),
                even_odd: step.even_odd,
            };
            (body, step.drawn.outline.area * share)
        });
        adds.then_some(bodies)
    }

    /// Around it with the pixels along its edge, in view box units.
    fn area(&self, scale: f64) -> Rect {
        let more = 2.0 / scale;
        self.ink.inflate(more, more)
    }

    /// Fills it with `color`, in a layer. `at` maps view box units to device px, `scale` of them for one
    /// unit. The transform is `camera` afterwards. Returns the number of layers.
    pub fn fill<P: Painter>(
        &self,
        p: &mut P,
        at: Affine,
        scale: f64,
        camera: Affine,
        color: Color,
    ) -> usize {
        p.set_transform(at);
        p.push_faint_clip_layer(&self.area(scale).to_path(0.1), color::alpha(color));
        let layers = self.cover(p, at, scale, color.with_alpha(1.0));
        p.set_transform(camera);
        p.pop_layer();
        layers + 1
    }

    /// [`Joined::fill`] with `brushes`, which paint in the space of `camera`; `placed` maps view box units
    /// to that.
    pub fn paint<P: Painter>(
        &self,
        p: &mut P,
        scale: f64,
        (camera, placed): (Affine, Affine),
        brushes: Brushes,
    ) -> usize {
        let at = camera * placed;
        let area = self.area(scale);
        p.set_transform(at);
        p.push_faint_clip_layer(&area.to_path(0.1), 1.0);
        let layers = self.cover(p, at, scale, Color::BLACK);
        p.set_transform(camera);
        p.push_blend_layer(Compose::SrcIn.into(), 1.0);
        let area = placed.transform_rect_bbox(area);
        let painted = brushes.paint(p, |p, _| p.fill_rect(&area));
        p.pop_layer();
        p.pop_layer();
        layers + painted + 2
    }

    /// Draws it into a layer that has nothing yet, in the opaque `color`.
    fn cover<P: Painter>(&self, p: &mut P, at: Affine, scale: f64, color: Color) -> usize {
        let mut layers = 0;
        // What is taken away one after the other is taken away together.
        let together =
            |a: &Step, b: &Step| a.op == b.op && matches!(a.op, Op::Union | Op::Subtract);
        p.set_paint(color.into());
        for run in self.steps.chunk_by(together) {
            let rule: Option<BlendMode> = match run[0].op {
                Op::Union => None,
                Op::Subtract => Some(Compose::DestOut.into()),
                Op::Intersect => Some(Compose::DestIn.into()),
                Op::Exclude => Some(Compose::Xor.into()),
            };
            if let Some(rule) = rule {
                p.push_blend_layer(rule, 1.0);
                layers += 1;
            }
            for step in run {
                fill(p, &step.drawn, step.even_odd, at, scale);
            }
            if rule.is_some() {
                p.pop_layer();
            }
        }
        layers
    }

    /// The same as lines, placed by `at`.
    pub fn lines(&self, at: Affine) -> impl Iterator<Item = Filled> + '_ {
        self.steps.iter().filter_map(move |step| {
            let path = step.drawn.outline.path.iter();
            Some(Filled::new(path.map(|el| at * el), step.even_odd)?.joined(step.op))
        })
    }
}

/// Fills an outline with the paint that is set. Which transform is set afterwards is up to the painter.
pub(super) fn fill<P: Painter>(p: &mut P, drawn: &Drawn, even_odd: bool, at: Affine, scale: f64) {
    if even_odd {
        p.set_fill_rule(Fill::EvenOdd);
    }
    p.fill_lines(&drawn.lines(scale), at);
    // Everything else is drawn with it as it was.
    if even_odd {
        p.set_fill_rule(Fill::NonZero);
    }
}

#[cfg(all(test, feature = "cpu"))]
#[path = "boolean_tests.rs"]
mod tests;
