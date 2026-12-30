//! Shadows of what is no box: glyphs ([`crate::text`]) and paths ([`crate::vector`]).
//!
//! Like CSS `text-shadow` they are as strong as their color, whatever the paint lets through, and
//! are there under what casts them too. A node casts one shape, however its parts overlap.
use super::rows::{self, Filled};
use super::{blur, is_too_wide, std_dev, How};
use crate::color;
use crate::painter::Painter;
use fagent_layout::Shadow;
use vello_common::kurbo::{Affine, Rect, Vec2};
use vello_common::peniko::Color;

/// What casts them.
pub(crate) trait Cast {
    /// Fills all of it with `color`. `camera` places scene px. Returns the number of layers that took.
    fn fill<P: Painter>(&mut self, p: &mut P, camera: Affine, color: Color) -> usize;

    /// Whether parts of it may lie on one another where [`Cast::fill`] does it.
    fn overlaps(&self) -> bool;

    /// The same as lines, moved by `by`, scene px.
    fn lines(&self, by: Vec2) -> Vec<Filled>;
}

/// Paints `shadows`, the first on top, in their parsed `colors`. Returns the number of layers
/// pushed; the transform is `how.camera` afterwards. `cast` is only called when one shows. `view`
/// is all that is seen, in scene px.
pub(crate) fn paint<P: Painter, C: Cast>(
    p: &mut P,
    (shadows, colors): (&[Shadow], &[Option<Color>]),
    alpha: f32,
    how: How,
    view: Option<Rect>,
    cast: impl FnOnce() -> Option<C>,
) -> usize {
    let shown = shadows.iter().zip(colors).enumerate().rev();
    let shown = shown.filter(|(k, _)| how.only.is_none_or(|only| only == *k));
    let shown = shown.filter_map(|(_, (s, color))| Some((s, color::solid_color(*color, alpha)?)));
    let mut shown = shown.peekable();
    if shown.peek().is_none() {
        return 0;
    }
    let Some(mut cast) = cast() else {
        return 0;
    };
    let mut layers = 0;
    for (s, color) in shown {
        let moved = Vec2::new(f64::from(s.x), f64::from(s.y));
        let (opaque, strength) = (color.with_alpha(1.0), color::alpha(color));
        let camera = how.camera * Affine::translate(moved);
        let (widest, scale) = how.widest;
        if is_too_wide(s, scale, widest) {
            layers += rows::paint(p, &cast.lines(moved), std_dev(s), color, how.camera, view);
            continue;
        }
        match std_dev(s) {
            sigma if sigma > 0.0 => {
                p.set_transform(how.camera);
                p.push_faint_filter_layer(blur(sigma), strength);
                layers += 1 + cast.fill(p, camera, opaque);
                p.pop_layer();
            }
            _ if cast.overlaps() && strength < 1.0 => {
                p.push_opacity_layer(strength);
                layers += 1 + cast.fill(p, camera, opaque);
                p.pop_layer();
            }
            _ => layers += cast.fill(p, camera, color),
        }
    }
    p.set_transform(how.camera);
    layers
}

/// Where all is that casts something of `shadows` into `view`.
pub(crate) fn casters(shadows: &[Shadow], view: Rect) -> Rect {
    let areas = shadows.iter().map(|s| {
        let reach = 3.0 * std_dev(s) + 1.0;
        (view - Vec2::new(f64::from(s.x), f64::from(s.y))).inflate(reach, reach)
    });
    areas.reduce(|a, b| a.union(b)).unwrap_or(view)
}

/// Everything `shadows` cover, when `ink` is what casts them; `ink` itself without any.
pub(crate) fn area(shadows: &[Shadow], ink: Rect) -> Rect {
    let areas = shadows.iter().map(|s| {
        let reach = 3.0 * std_dev(s) + 1.0;
        (ink + Vec2::new(f64::from(s.x), f64::from(s.y))).inflate(reach, reach)
    });
    areas.reduce(|a, b| a.union(b)).unwrap_or(ink)
}
