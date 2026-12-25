//! Paths that are filled together. Not part of `vello_gpu`, see `vendor/README.md`.

use vello_common::kurbo::{Affine, BezPath, PathEl, Point, Vec2};

/// Paths that are filled together, like the glyphs of a line of text, see
/// [`Scene::fill_path_run`](crate::Scene::fill_path_run).
pub trait PathRun: core::fmt::Debug + Send + Sync {
    /// How many paths there are.
    fn count(&self) -> usize;

    /// The size of all of them together.
    fn size(&self) -> PathSize;

    /// The path at `index`, and its offset from the origin of the run.
    fn path(&self, index: usize) -> (&BezPath, Vec2);
}

/// What the work of filling a path depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathSize {
    /// How many elements it has.
    pub elements: usize,
    /// How far it is from control point to control point, along the axes.
    pub length: f64,
}

impl PathSize {
    /// The size of `path`.
    pub fn of(path: &BezPath) -> Self {
        let (mut last, mut length) = (Point::ZERO, 0.0);
        let mut go = |to: Point| {
            let step = to - last;
            last = to;
            step.x.abs() + step.y.abs()
        };
        for element in path.elements() {
            length += match *element {
                PathEl::MoveTo(to) => {
                    go(to);
                    0.0
                }
                PathEl::LineTo(to) => go(to),
                PathEl::QuadTo(a, to) => go(a) + go(to),
                PathEl::CurveTo(a, b, to) => go(a) + go(b) + go(to),
                PathEl::ClosePath => 0.0,
            };
        }
        Self {
            elements: path.elements().len(),
            length,
        }
    }
}

impl core::iter::Sum for PathSize {
    fn sum<I: Iterator<Item = Self>>(sizes: I) -> Self {
        sizes.fold(Self::default(), |sum, size| Self {
            elements: sum.elements + size.elements,
            length: sum.length + size.length,
        })
    }
}

/// The transform of one path of a run.
pub(crate) fn place_path(transform: Affine, at: Vec2, scale: Vec2) -> Affine {
    transform * Affine::translate(at) * Affine::scale_non_uniform(scale.x, scale.y)
}
