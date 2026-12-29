//! Gradients interpolate in premultiplied sRGB (peniko's default), which is what CSS specifies.
use crate::lod;
use fagent_layout::{Gradient, Run, Stop};
use std::f64::consts::FRAC_PI_2;
use vello_common::color::DynamicColor;
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{self, Color, ColorStop};

/// All stops or none: one unparsable stop color drops the whole gradient.
pub(super) fn color_stops(
    source: &[Stop],
    colors: &[Option<Color>],
    alpha: f32,
) -> Option<Vec<ColorStop>> {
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

/// Those that are one gradient for Vello too. [`super::diamond`] is not.
pub(super) fn brush(
    g: &Gradient,
    colors: &[Option<Color>],
    b: Rect,
    alpha: f32,
) -> Option<(PaintType, Affine)> {
    let place = |[x, y]: [f64; 2]| (b.x0 + x, b.y0 + y);
    let (gradient, at) = match g.run([b.width(), b.height()])? {
        Run::Line { from, to } => {
            let line = peniko::Gradient::new_linear(place(from), place(to));
            (line, Affine::IDENTITY)
        }
        Run::Rings {
            center,
            radii: [rx, ry],
            angle,
            ..
        } => (
            peniko::Gradient::new_radial((0.0, 0.0), 1.0),
            Affine::translate(place(center))
                * Affine::rotate(angle)
                * Affine::scale_non_uniform(rx, ry),
        ),
        Run::Turn { center, angle } => (
            peniko::Gradient::new_sweep((0.0, 0.0), 0.0, std::f32::consts::TAU),
            // Vello starts at the right, and goes clockwise too where y is down.
            Affine::translate(place(center)) * Affine::rotate(angle - FRAC_PI_2),
        ),
    };
    let stops = color_stops(g.stops(), colors, alpha)?;
    Some((PaintType::Gradient(gradient.with_stops(&stops[..])), at))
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
