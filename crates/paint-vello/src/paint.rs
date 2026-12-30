//! The paints of a scene as Vello draws them, and what the encoder's shortcuts ask about one:
//! whether it shows, what it hides, its mean color. Everything that depends on the kind of a
//! paint is here and below.
//!
//! # Painting with one
//!
//! A solid and most gradients are one brush. An image needs the [`Images`] at hand and may end
//! before the shape does, and a diamond is two brushes that are added up in layers. So a paint is
//! [`Parsed::brushes`], and [`Brushes::paint`] calls `fill` once for each, with the paint and its
//! transform set, to fill whatever it is for:
//!
//! ```ignore
//! let brushes = paint.brushes(bounds, alpha, &resources.images);
//! layers += brushes.paint(p, |p, _| p.fill_path(path));
//! ```
//!
//! - `bounds` is the box the paint is placed in, which need not be what is filled: glyphs and
//!   rings pass the box of their node.
//! - The transform has to be the camera's, before and after `fill`. One that changes it in
//!   between, such as `Painter::fill_outlines`, gets the paint transform as its second argument,
//!   from scene px, to set it anew for the transform it uses.
//! - Clips around a paint that [`Parsed::has_layers`] have to be layers as well
//!   (`Encoder::cut`, `layered`).
mod diamond;
mod gradient;
mod image;
mod made;

use crate::color;
use crate::effects::Effects;
use crate::image::PLACEHOLDER_BACKGROUND;
use crate::lod::IMAGE_STAND_IN;
use crate::made::{Picture, Screen};
use crate::painter::Painter;
use crate::prepared::Prepared;
use crate::resources::Stored;
use fagent_layout::{BlendMode, Gradient, MadePaint, Paint};
pub(crate) use made::{key, FAINTEST};
use std::collections::BTreeMap;
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{Color, Compose};

/// What there is to paint with, for one draw.
pub(crate) struct Images<'a> {
    /// The images that are there, by [`fagent_layout::image_key`].
    stored: &'a BTreeMap<String, Stored>,
    /// Has the pictures of those paints that are one.
    effects: &'a Effects,
    screen: Screen,
}

impl<'a> Images<'a> {
    pub fn new(
        stored: &'a BTreeMap<String, Stored>,
        prepared: &'a Prepared,
        screen: Screen,
    ) -> Self {
        Self {
            stored,
            effects: &prepared.effects,
            screen,
        }
    }

    fn has(&self, key: &str) -> bool {
        self.stored.contains_key(key)
    }

    fn picture(&self, paint: &MadePaint) -> Option<Arc<Picture>> {
        let item = self.effects.paint(paint)?;
        self.effects.made.get(item, self.screen)
    }
}

/// A paint with its colors, parsed once by [`crate::prepared::Prepared`].
#[derive(Clone, Copy)]
pub(crate) struct Parsed<'a> {
    pub paint: &'a Paint,
    /// That of a solid.
    pub solid: Option<Color>,
    /// Parallel to [`Paint::stops`], or those of a made paint; empty for others.
    pub stops: &'a [Option<Color>],
    /// How it is put on what is there, which is up to whoever paints with it.
    pub blend: BlendMode,
}

/// The colors of `paint`: its own or its stops'. `None` is one that does not parse, or the mean color of
/// a pattern, which `Prepared` puts there.
pub(crate) fn colors(paint: &Paint) -> impl Iterator<Item = Option<Color>> + '_ {
    let (solid, made) = match paint {
        Paint::Solid(s) => (Some(color::parse(s)), None),
        Paint::Made(MadePaint::Pattern { .. }) => (Some(None), None),
        Paint::Made(made) => (None, Some(made)),
        Paint::Gradient(_) | Paint::Image(_) => (None, None),
    };
    let stops = paint.stops().iter().map(|(_, c)| c.as_str());
    let made = made.into_iter().flat_map(MadePaint::colors);
    solid.into_iter().chain(stops.chain(made).map(color::parse))
}

impl<'a> Parsed<'a> {
    /// `paint` with its [`colors`], the first of `run`, and the rest of that.
    pub fn split(paint: &'a Paint, run: &'a [Option<Color>]) -> (Self, &'a [Option<Color>]) {
        let (own, rest) = run.split_at(match paint {
            Paint::Solid(_) => 1,
            Paint::Gradient(_) | Paint::Image(_) => paint.stops().len(),
            Paint::Made(made) => made::colors(made),
        });
        let (solid, stops) = match paint {
            Paint::Solid(_) => (own[0], &own[1..]),
            _ => (None, own),
        };
        (
            Self {
                paint,
                solid,
                stops,
                blend: BlendMode::Normal,
            },
            rest,
        )
    }

    pub fn is_visible(&self) -> bool {
        match self.paint {
            Paint::Solid(_) => self.solid.is_some_and(|c| color::alpha(c) > 0.0),
            _ => true,
        }
    }

    /// Whether it is not just put over what is there.
    pub fn blends(&self) -> bool {
        !self.blend.is_normal()
    }

    /// Whether it is one color that fully hides what is under its shape.
    pub fn is_opaque(&self) -> bool {
        !self.blends()
            && matches!(self.paint, Paint::Solid(_))
            && self.solid.is_some_and(|c| color::alpha(c) == 1.0)
    }

    /// Whether it fully hides what is under its shape.
    pub fn hides(&self) -> bool {
        !self.blends() && self.strength() == (1.0, true)
    }

    /// Whether [`Brushes::paint`] pushes layers for it.
    pub fn has_layers(&self) -> bool {
        matches!(self.paint, Paint::Gradient(Gradient::Diamond { .. }))
    }

    /// Whether it is an image that is not there.
    pub fn is_missing(&self, images: &Images) -> bool {
        match self.paint {
            Paint::Image(image) => !images.has(&image.key()),
            Paint::Solid(_) | Paint::Gradient(_) | Paint::Made(_) => false,
        }
    }

    /// What Vello paints with, placed in the box `b` (scene px). In place of a missing image there
    /// is the color behind the label of a missing image node.
    pub fn brushes(&self, b: Rect, alpha: f32, images: &Images) -> Brushes {
        match self.paint {
            Paint::Solid(_) => Brushes::solid(self.solid, alpha),
            Paint::Gradient(g) if !g.has_length([b.width(), b.height()]) => {
                let known = self.stops.iter().all(Option::is_some);
                let last = self.stops.last().filter(|_| known);
                Brushes::solid(last.copied().flatten(), alpha)
            }
            Paint::Gradient(g @ Gradient::Diamond { .. }) => {
                diamond::brushes(g, self.stops, b, alpha)
            }
            Paint::Gradient(g) => Brushes::one(gradient::brush(g, self.stops, b, alpha)),
            Paint::Image(paint) => match images.stored.get(&*paint.key()) {
                Some(image) => Brushes::one(image::brush(paint, image, b, alpha)),
                None => Brushes::solid(Some(PLACEHOLDER_BACKGROUND), alpha * paint.opacity),
            },
            Paint::Made(paint) => {
                let picture = images.picture(paint);
                made::brushes(
                    paint,
                    self.stops,
                    b,
                    alpha,
                    picture.as_deref(),
                    images.screen,
                )
            }
        }
    }

    /// One color for all of it; `None` when it is not drawn.
    pub fn mean(&self) -> Option<Color> {
        match self.paint {
            Paint::Solid(_) => self.solid,
            Paint::Gradient(_) => gradient::mean(self.stops),
            Paint::Image(image) => Some(IMAGE_STAND_IN.multiply_alpha(image.opacity)),
            Paint::Made(paint) => made::mean(paint, self.stops),
        }
    }

    /// Its least alpha, and whether that is the same everywhere. It does not say how much one that
    /// blends changes.
    pub fn strength(&self) -> (f64, bool) {
        match self.paint {
            Paint::Solid(_) => (self.solid.map_or(0.0, color::alpha).into(), true),
            Paint::Gradient(_) => {
                let alphas = self.stops.iter().flatten().map(|c| color::alpha(*c));
                let least = f64::from(alphas.fold(1.0, f32::min));
                // Where the parts of one with layers meet, their sum may be a step short.
                (least, least >= 1.0 && !self.has_layers())
            }
            // Its pixels may have any, and it need not cover the box.
            Paint::Image(_) | Paint::Made(_) => (0.0, false),
        }
    }
}

/// What Vello paints with.
#[derive(Clone, Debug)]
pub(crate) struct Brush {
    pub paint: PaintType,
    /// The paint transform, from scene px.
    pub at: Affine,
    /// It ends there, in scene px, even if the shape does not.
    pub within: Option<BezPath>,
}

impl From<(PaintType, Affine)> for Brush {
    fn from((paint, at): (PaintType, Affine)) -> Self {
        Self {
            paint,
            at,
            within: None,
        }
    }
}

impl Brush {
    fn paint<P: Painter>(self, p: &mut P, fill: &mut impl FnMut(&mut P, Affine)) {
        if let Some(end) = &self.within {
            p.push_clip_path(end);
        }
        p.set_paint(self.paint);
        p.set_paint_transform(self.at);
        fill(p, self.at);
        p.reset_paint_transform();
        if self.within.is_some() {
            p.pop_clip();
        }
    }
}

/// All that one paint takes.
#[derive(Clone, Debug)]
#[must_use = "nothing is painted yet"]
#[expect(
    clippy::large_enum_variant,
    reason = "one per painted box, used at once: most have one brush, which needs no allocation"
)]
pub(crate) enum Brushes {
    None,
    One(Brush),
    /// Each paints a part, and a pixel that both share gets the sum: put over one another they
    /// would leave a seam.
    Added(Box<[Brush; 2]>),
}

impl Brushes {
    pub fn solid(color: Option<Color>, alpha: f32) -> Self {
        let color = color::solid_color(color, alpha);
        Self::one(color.map(|c| (c.into(), Affine::IDENTITY)))
    }

    fn one(brush: Option<impl Into<Brush>>) -> Self {
        brush.map_or(Self::None, |brush| Self::One(brush.into()))
    }

    /// Calls `fill` with each brush set (see the [module](self)); returns the layers that took.
    pub fn paint<P: Painter>(self, p: &mut P, mut fill: impl FnMut(&mut P, Affine)) -> usize {
        match self {
            Self::None => 0,
            Self::One(brush) => {
                brush.paint(p, &mut fill);
                0
            }
            Self::Added(parts) => {
                let [first, second] = *parts;
                p.push_opacity_layer(1.0);
                first.paint(p, &mut fill);
                p.push_blend_layer(Compose::Plus.into(), 1.0);
                second.paint(p, &mut fill);
                p.pop_layer();
                p.pop_layer();
                2
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// The shortcuts of the encoder and the plan count on these: whether a paint hides what is under
    /// it, what its least alpha is and whether that is the same everywhere, and its layers.
    #[test]
    fn only_a_solid_is_taken_for_opaque_and_only_one_color_for_even() {
        let stops = json!([[0, "#ffffff"], [1, "#000000"]]);
        let faint = json!([[0, "#ffffff"], [1, "#00000080"]]);
        let gradient = |kind: &str, stops: &Value| json!({"type":kind,"stops":stops});
        for (paint, opaque, strength, layers) in [
            (json!("#fff"), true, (1.0, true), false),
            (json!("#ffffff33"), false, (0.2, true), false),
            (gradient("conic", &stops), false, (1.0, true), false),
            (gradient("conic", &faint), false, (0.5, false), false),
            // Its parts are added up where they meet.
            (gradient("diamond", &stops), false, (1.0, false), true),
            (
                json!({"type":"image","assetId":"a"}),
                false,
                (0.0, false),
                false,
            ),
        ] {
            let read: Paint = serde_json::from_value(paint.clone()).unwrap();
            let colors: Vec<_> = colors(&read).collect();
            let (parsed, rest) = Parsed::split(&read, &colors);
            assert!(rest.is_empty() && parsed.is_visible(), "{paint}");
            assert_eq!(parsed.is_opaque(), opaque, "{paint}");
            assert_eq!(parsed.has_layers(), layers, "{paint}");
            let (least, even) = parsed.strength();
            assert!((least - strength.0).abs() < 0.01, "{paint}: {least}");
            assert_eq!(even, strength.1, "{paint}");
        }
    }
}
