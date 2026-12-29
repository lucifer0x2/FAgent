//! What a viewer may put under a frame so it reads as a card: soft shadows in the frame's own
//! rounded shape, and white where the frame does not hide what is under it. Not part of a
//! scene: export and parity never draw it.
use crate::geometry;
use crate::paint::{self, Parsed};
use crate::painter::Painter;
use fagent_layout::{Paint, SceneNode};
use vello_common::kurbo::{Shape, Vec2};
use vello_common::peniko::Color;

/// A blurred copy of the card, `y` px lower.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardShadow {
    pub color: Color,
    pub y: f64,
    pub sigma: f64,
}

impl CardShadow {
    /// How far past the card's box this shadow may paint.
    pub fn reach(&self) -> f64 {
        self.y.abs() + 3.0 * self.sigma + 1.0
    }
}

/// Paints the card of `n` with the current transform; `n` itself is drawn over it later.
pub fn card<P: Painter>(p: &mut P, n: &SceneNode, shadows: impl IntoIterator<Item = CardShadow>) {
    let bounds = geometry::rect(&n.bounds);
    let radius = geometry::corners(n);
    for shadow in shadows {
        let source = bounds + Vec2::new(0.0, shadow.y);
        let reach = 3.0 * shadow.sigma + 1.0;
        p.set_paint(shadow.color.into());
        p.fill_blurred_rounded_rect_in(
            &source.inflate(reach, reach).to_path(0.1),
            &source,
            geometry::single_radius(radius),
            shadow.sigma as f32,
            false,
        );
    }
    // White under an opaque fill would only show as a light fringe on its round corners.
    if !hides(n) {
        p.set_paint(Color::WHITE.into());
        p.fill_path(&geometry::rounded(bounds, radius));
    }
}

/// Whether nothing under `n`'s box shows through it.
fn hides(n: &SceneNode) -> bool {
    let opaque = |fill: &Paint| {
        let colors: Vec<_> = paint::colors(fill).collect();
        Parsed::split(fill, &colors).0.is_opaque()
    };
    n.opacity >= 1.0
        // Either may leave less of it, along its edges at least.
        && n.mask.is_none()
        && n.layer_effect().is_none()
        && n.fills()
            .any(|(fill, mode)| mode.is_normal() && opaque(fill))
}
