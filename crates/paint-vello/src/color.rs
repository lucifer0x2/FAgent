//! Scene colors and gradients as Vello paints. Gradients interpolate in
//! premultiplied sRGB (peniko's default), which is what CSS specifies.
//! Callers pass colors parsed once by [`crate::prepared::Prepared`], before any alpha.
use crate::geometry::Corners;
use fagent_layout::{Gradient, Paint, Radius};
use vello_common::color::DynamicColor;
use vello_common::kurbo::{Affine, Point, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{self, Color, ColorStop};

/// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` or `transparent`; anything else is `None`.
/// Decodes the bytes in place (no allocation); a short digit `n` is `n * 17` (`f` → `ff`).
pub(crate) fn parse(s: &str) -> Option<Color> {
    if s == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    let h = s.strip_prefix('#')?.as_bytes();
    let [r, g, b, a] = match h.len() {
        3 | 4 => {
            let d = |i: usize| nibble(h[i]).map(|v| v * 17);
            let a = if h.len() == 4 { d(3)? } else { 255 };
            [d(0)?, d(1)?, d(2)?, a]
        }
        6 | 8 => {
            let d = |i: usize| Some(nibble(h[i])? << 4 | nibble(h[i + 1])?);
            let a = if h.len() == 8 { d(6)? } else { 255 };
            [d(0)?, d(2)?, d(4)?, a]
        }
        _ => return None,
    };
    Some(Color::from_rgba8(r, g, b, a))
}

fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn alpha(c: Color) -> f32 {
    c.components[3]
}

/// A parsed color with `alpha` applied; `None` when invalid or fully transparent.
pub(crate) fn solid_color(c: Option<Color>, alpha: f32) -> Option<Color> {
    let c = c?.multiply_alpha(alpha);
    (self::alpha(c) > 0.0).then_some(c)
}

/// Whether a fill fully hides what is under its shape (outer shadows may skip the cut).
/// `c` is the parsed solid color of `fill`.
pub(crate) fn opaque(fill: &Paint, c: Option<Color>) -> bool {
    matches!(fill, Paint::Solid(_)) && c.is_some_and(|c| alpha(c) == 1.0)
}

pub(crate) fn visible(fill: &Paint, c: Option<Color>) -> bool {
    match fill {
        Paint::Solid(_) => c.is_some_and(|c| alpha(c) > 0.0),
        Paint::Gradient(_) => true,
    }
}

/// The paint for a box fill and the paint transform it needs (radial ellipses).
/// `c` is the parsed solid color, `stops` the parsed gradient stop colors.
pub(crate) fn fill(
    fill: &Paint,
    c: Option<Color>,
    stops: &[Option<Color>],
    b: Rect,
    alpha: f32,
) -> Option<(PaintType, Affine)> {
    match fill {
        Paint::Solid(_) => solid_color(c, alpha).map(|c| (c.into(), Affine::IDENTITY)),
        Paint::Gradient(g) => gradient(g, stops, b, alpha),
    }
}

/// All stops or none: one unparsable stop color drops the whole gradient.
fn color_stops(
    source: &[(f32, String)],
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

pub(crate) fn gradient(
    g: &Gradient,
    colors: &[Option<Color>],
    b: Rect,
    alpha: f32,
) -> Option<(PaintType, Affine)> {
    match g {
        Gradient::Linear { angle, stops: s } => {
            // CSS: the gradient line passes through the center at `angle` (0 = up) and
            // is long enough that the corners get the end colors.
            let a = f64::from(*angle).to_radians();
            let (dx, dy) = (a.sin(), -a.cos());
            let len = (b.width() * dx).abs() + (b.height() * dy).abs();
            let c = b.center();
            let half = (dx * len / 2.0, dy * len / 2.0);
            let start = Point::new(c.x - half.0, c.y - half.1);
            let end = Point::new(c.x + half.0, c.y + half.1);
            let g = peniko::Gradient::new_linear(start, end)
                .with_stops(&color_stops(s, colors, alpha)?[..]);
            Some((PaintType::Gradient(g), Affine::IDENTITY))
        }
        Gradient::Radial {
            center: [cx, cy],
            radius,
            stops: s,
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
            let g = peniko::Gradient::new_radial((0.0, 0.0), 1.0)
                .with_stops(&color_stops(s, colors, alpha)?[..]);
            let at = Affine::translate((b.x0 + cx * b.width(), b.y0 + cy * b.height()))
                * Affine::scale_non_uniform(rx, ry);
            Some((PaintType::Gradient(g), at))
        }
    }
}

/// Spread changes corner radii like Chrome's box-shadow (the cubic falloff for
/// radii smaller than the spread).
pub(crate) fn spread_radii(r: Corners, s: f64) -> Corners {
    r.with_radii(r.radii().map(|c| c.map(|r| spread_radius(r, s))))
}

fn spread_radius(r: f64, s: f64) -> f64 {
    if r == 0.0 {
        0.0
    } else if s <= 0.0 {
        (r + s).max(0.0)
    } else if r >= s {
        r + s
    } else {
        r + s * (1.0 + (r / s - 1.0).powi(3))
    }
}
