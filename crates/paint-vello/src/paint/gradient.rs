//! Gradients interpolate in premultiplied sRGB (peniko's default), which is what CSS specifies.
use crate::lod;
use fagent_layout::{Gradient, Radius, Stop};
use vello_common::color::DynamicColor;
use vello_common::kurbo::{Affine, Point, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{self, Color, ColorStop};

/// All stops or none: one unparsable stop color drops the whole gradient.
fn color_stops(source: &[Stop], colors: &[Option<Color>], alpha: f32) -> Option<Vec<ColorStop>> {
    source
        .iter()
        .zip(colors)
        .map(|((offset, _), c)| {
            let c = (*c)?.multiply_alpha(alpha);
            Some(ColorStop {
                offset: *offset,
                color: DynamicColor::from_alpha_color(c),
            })
        })
        .collect()
}

pub(crate) fn brush(
    g: &Gradient,
    colors: &[Option<Color>],
    b: Rect,
    alpha: f32,
) -> Option<(PaintType, Affine)> {
    match g {
        Gradient::Linear { angle, .. } => {
            // CSS: the gradient line passes through the center at `angle` (0 = up) and
            // is long enough that the corners get the end colors.
            let a = f64::from(*angle).to_radians();
            let (dx, dy) = (a.sin(), -a.cos());
            let len = (b.width() * dx).abs() + (b.height() * dy).abs();
            let c = b.center();
            let half = (dx * len / 2.0, dy * len / 2.0);
            let start = Point::new(c.x - half.0, c.y - half.1);
            let end = Point::new(c.x + half.0, c.y + half.1);
            let line = peniko::Gradient::new_linear(start, end)
                .with_stops(&color_stops(g.stops(), colors, alpha)?[..]);
            Some((PaintType::Gradient(line), Affine::IDENTITY))
        }
        Gradient::Radial {
            center: [cx, cy],
            radius,
            ..
        } => {
            let (cx, cy) = (f64::from(*cx), f64::from(*cy));
            let [rx, ry] = match radius {
                Some(Radius::Circle(r)) => [f64::from(*r); 2],
                Some(Radius::Ellipse([x, y])) => [f64::from(*x), f64::from(*y)],
                // CSS `farthest-corner` for an ellipse with the box's aspect ratio.
                None => [
                    2f64.sqrt()
                        * (cx * b.width())
                            .abs()
                            .max((b.width() - cx * b.width()).abs()),
                    2f64.sqrt()
                        * (cy * b.height())
                            .abs()
                            .max((b.height() - cy * b.height()).abs()),
                ],
            };
            if rx <= 0.0 || ry <= 0.0 {
                return None;
            }
            let circle = peniko::Gradient::new_radial((0.0, 0.0), 1.0)
                .with_stops(&color_stops(g.stops(), colors, alpha)?[..]);
            let at = Affine::translate((b.x0 + cx * b.width(), b.y0 + cy * b.height()))
                * Affine::scale_non_uniform(rx, ry);
            Some((PaintType::Gradient(circle), at))
        }
    }
}

/// Premultiplied mean of `colors`; `None` when one does not parse (the painter then
/// drops the whole gradient too).
pub(crate) fn mean(colors: &[Option<Color>]) -> Option<Color> {
    let mut sum = [0.0f32; 4];
    for c in colors {
        let p = lod::premul((*c)?);
        for k in 0..4 {
            sum[k] += p[k];
        }
    }
    let n = colors.len().max(1) as f32;
    Some(lod::unpremultiply(sum.map(|v| v / n)))
}
