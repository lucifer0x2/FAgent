//! Blurs too wide for the filter around boxes whose corners differ.
//!
//! Vello computes the blur of a box with one radius. Far zoomed in, a corner that is round where
//! the others are not is much larger than the blur, and an average radius is a different shape. So
//! the plane is divided into four parts, and each gets the blur of a box with the radius of its
//! corner. The seams are where the edges are straight, as far as there is such a place, and between
//! device pixels: there both sides have the same value but for what the corners add to it.
use crate::geometry::Corners;
use vello_common::kurbo::{Affine, Point, Rect};

/// A part of the plane, and the box whose blur it shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Quarter {
    pub area: Rect,
    pub source: Rect,
    pub radius: f64,
}

/// Whether level lines are neither level nor upright under `camera`.
pub(super) fn is_askew(camera: Affine) -> bool {
    let [a, b, c, d, ..] = camera.as_coeffs();
    !(b == 0.0 && c == 0.0 || a == 0.0 && d == 0.0)
}

/// For the blur over `area` of `source` with corners `r`. Under a `camera` that is askew the seams are not
/// between pixels.
pub(super) fn quarters(source: Rect, r: Corners, area: Rect, camera: Affine) -> [Quarter; 4] {
    let [top_left, top_right, bottom_right, bottom_left] = r.radii().map(|r| (r[0] + r[1]) / 2.0);
    let Rect { x0, y0, x1, y1 } = source;
    // The middle, moved out of the corners.
    let between = |low: f64, high: f64, middle: f64| match low <= high {
        true => middle.clamp(low, high),
        // Opposite corners that reach past each other.
        false => (low + high) / 2.0,
    };
    let center = source.center();
    let x = between(
        x0 + top_left.max(bottom_left),
        x1 - top_right.max(bottom_right),
        center.x,
    );
    let left = between(y0 + top_left, y1 - bottom_left, center.y);
    let right = between(y0 + top_right, y1 - bottom_right, center.y);
    let snapped = |p: Point| {
        let device = camera * p;
        camera.inverse() * Point::new(device.x.round(), device.y.round())
    };
    let (x, left) = snapped(Point::new(x, left)).into();
    let right = snapped(Point::new(x, right)).y;
    // Vello's radius ends at half of the shorter side. A larger one needs a larger box, which has
    // the same corner; its far sides are then further away than they should be.
    let grown = |radius: f64| {
        let wide = source.width().max(2.0 * radius);
        (wide, source.height().max(2.0 * radius))
    };
    let quarter = |part: Rect, radius: f64, at_left: bool, at_top: bool| {
        let (w, h) = grown(radius);
        let (sx0, sx1) = if at_left { (x0, x0 + w) } else { (x1 - w, x1) };
        let (sy0, sy1) = if at_top { (y0, y0 + h) } else { (y1 - h, y1) };
        Quarter {
            area: part,
            source: Rect::new(sx0, sy0, sx1, sy1),
            radius,
        }
    };
    let (x, all) = (x.clamp(area.x0, area.x1), area);
    let (left, right) = (left.clamp(all.y0, all.y1), right.clamp(all.y0, all.y1));
    [
        quarter(Rect::new(all.x0, all.y0, x, left), top_left, true, true),
        quarter(Rect::new(x, all.y0, all.x1, right), top_right, false, true),
        quarter(
            Rect::new(x, right, all.x1, all.y1),
            bottom_right,
            false,
            false,
        ),
        quarter(Rect::new(all.x0, left, x, all.y1), bottom_left, true, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarters_fill_the_area_and_have_their_corners() {
        let source = Rect::new(10.0, 20.0, 910.0, 920.0);
        let area = source.inflate(100.0, 100.0);
        let camera = Affine::translate((3.3, -7.7)) * Affine::scale(16.0);
        let shapes = [
            [800.0, 0.0, 0.0, 0.0],
            [24.0, 24.0, 0.0, 0.0],
            [0.0, 450.0, 200.0, 700.0],
            [800.0, 0.0, 800.0, 0.0],
        ];
        for radii in shapes {
            let parts = quarters(source, Corners::round(radii.map(|r| [r, r])), area, camera);
            let sum: f64 = parts.iter().map(|part| part.area.area()).sum();
            assert!((sum - area.area()).abs() < 1e-3, "{radii:?}: {sum}");
            for (i, part) in parts.iter().enumerate() {
                assert_eq!(part.radius, radii[i]);
                let side = part.source.width().min(part.source.height());
                assert!(part.radius <= side / 2.0, "{radii:?}: {part:?}");
                for other in &parts[..i] {
                    assert!(part.area.intersect(other.area).area() < 1e-6, "{radii:?}");
                }
                // The corner is the one of the box itself.
                let corner = |r: Rect| {
                    let x = if i == 0 || i == 3 { r.x0 } else { r.x1 };
                    (x, if i < 2 { r.y0 } else { r.y1 })
                };
                assert_eq!(corner(part.source), corner(source));
            }
            // A round corner is all in its own part, if there is room.
            let seam = camera * Point::new(parts[0].area.x1, parts[0].area.y1);
            assert!((seam.x - seam.x.round()).abs() < 1e-6, "{seam:?}");
            assert!((seam.y - seam.y.round()).abs() < 1e-6, "{seam:?}");
        }
        let parts = quarters(
            source,
            Corners::round([[800.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]]),
            area,
            camera,
        );
        assert!(parts[0].area.x1 > 809.9 && parts[0].area.y1 > 819.9);
    }
}
