//! Scene colors as Vello's. Callers pass colors parsed once by [`crate::prepared::Prepared`],
//! before any alpha.
use crate::geometry::Corners;
use vello_common::peniko::Color;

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
