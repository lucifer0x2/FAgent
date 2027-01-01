//! The outline of a node's box. How its corners are cut, and the outlines at a distance that strokes
//! and shadows need, are [`Corners`], which the SVG export and the desktop app's outlines share.
use fagent_layout::{Bounds, SceneNode};
pub(crate) use fagent_vector::Corners;
use vello_common::blurred_rounded_rect::{BlurredCorners, Sliver};
use vello_common::kurbo::{BezPath, Rect, RoundedRectRadii, Size};

pub(crate) fn rect(b: &Bounds) -> Rect {
    let (x, y) = (f64::from(b.x), f64::from(b.y));
    Rect::new(x, y, x + f64::from(b.width), y + f64::from(b.height))
}

/// CSS: all radii shrink by one factor so adjacent corners never overlap.
pub(crate) fn corners(n: &SceneNode) -> Corners {
    let size = Size::new(n.bounds.width.into(), n.bounds.height.into());
    let radii = n.radius.each().map(f64::from);
    Corners::new(size, radii, n.corner_smoothing.into())
}

/// Canvas roundRect overlap reduction for arbitrary elliptical radii.
pub(crate) fn reduced(b: Rect, r: Corners) -> Corners {
    r.reduced(b.size())
}

/// Appends a closed rounded rect; nothing for an empty rect. Radii are used as given.
pub(crate) fn append(p: &mut BezPath, b: Rect, r: Corners) {
    r.append(p, b);
}

pub(crate) fn rounded(b: Rect, r: Corners) -> BezPath {
    r.path(b)
}

pub(crate) fn node_path(n: &SceneNode) -> BezPath {
    rounded(rect(&n.bounds), corners(n))
}

pub(crate) fn polygon(points: &[[f64; 2]]) -> BezPath {
    let mut p = BezPath::new();
    for (i, [x, y]) in points.iter().enumerate() {
        if i == 0 {
            p.move_to((*x, *y));
        } else {
            p.line_to((*x, *y));
        }
    }
    p.close_path();
    p
}

/// `r` as Vello's computed blur takes them. A corner that is not as wide as it is high gets the mean
/// radius.
pub(crate) fn blurred(r: Corners) -> BlurredCorners {
    let [a, b, c, d] = r.radii().map(|c| (c[0] + c[1]) / 2.0);
    let sliver = r.sliver().map(|sliver| Sliver {
        area: sliver.area as f32,
        along: sliver.along as f32,
        inside: sliver.inside as f32,
        variance: sliver.variance as f32,
    });
    BlurredCorners {
        radii: RoundedRectRadii::new(a, b, c, d),
        sliver: sliver.unwrap_or_default(),
    }
}
