//! A diamond gradient, which Vello does not have: in the space where its radii are 1 the color
//! depends on |x| + |y|. That is x + y or its negative in two opposite quarters, so one linear
//! gradient with its stops mirrored about the center paints both, and another the other two.
use super::{gradient::color_stops, Brush, Brushes};
use fagent_layout::{Gradient, Run};
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{self, Color, ColorStop};

/// How far past its box a paint may be used, px: outlines, and lines longer than their box.
const BEYOND: f64 = 10_000.0;

pub(super) fn brushes(g: &Gradient, colors: &[Option<Color>], b: Rect, alpha: f32) -> Brushes {
    let run = g.run([b.width(), b.height()]);
    let Some(Run::Rings {
        center: [x, y],
        radii: [rx, ry],
        angle,
        ..
    }) = run
    else {
        return Brushes::None;
    };
    let Some(stops) = color_stops(g.stops(), colors, alpha) else {
        return Brushes::None;
    };
    let from_center = |stop: &ColorStop, sign: f32| ColorStop {
        offset: 0.5 + sign * 0.5 * stop.offset,
        ..*stop
    };
    let before = stops.iter().rev().map(|stop| from_center(stop, -1.0));
    let after = stops.iter().map(|stop| from_center(stop, 1.0));
    let mirrored: Vec<_> = before.chain(after).collect();

    let turned = Affine::translate((b.x0 + x, b.y0 + y)) * Affine::rotate(angle);
    let unit = turned * Affine::scale_non_uniform(rx, ry);
    let far = x.abs() + y.abs() + b.width() + b.height() + BEYOND;
    let parts = [1.0, -1.0].map(|side| {
        let line = peniko::Gradient::new_linear((-0.5, -0.5 * side), (0.5, 0.5 * side));
        // The quarters on both sides of the center, one path so that a pixel there is no overlap.
        let mut quarters = BezPath::new();
        for (dx, dy) in [(far, far * side), (-far, -far * side)] {
            quarters.move_to((0.0, 0.0));
            quarters.line_to((dx, 0.0));
            quarters.line_to((dx, dy));
            quarters.line_to((0.0, dy));
            quarters.close_path();
        }
        quarters.apply_affine(turned);
        Brush {
            paint: PaintType::Gradient(line.with_stops(&mirrored[..])),
            at: unit,
            within: Some(quarters),
        }
    });
    Brushes::Added(Box::new(parts))
}
