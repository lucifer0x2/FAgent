//! The paints of a scene as Vello draws them, and what the encoder's shortcuts ask about one:
//! whether it shows, what it hides, its mean color. Everything that depends on the kind of a
//! paint is here and below.
pub(crate) mod gradient;

use crate::color;
use fagent_layout::Paint;
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::Color;

/// A paint with its colors, parsed once by [`crate::prepared::Prepared`].
#[derive(Clone, Copy)]
pub(crate) struct Parsed<'a> {
    pub paint: &'a Paint,
    /// That of a solid.
    pub solid: Option<Color>,
    /// Parallel to [`Paint::stops`]; empty for a solid.
    pub stops: &'a [Option<Color>],
}

/// The colors of `paint`: its own or its stops'. `None` is one that does not parse.
pub(crate) fn colors(paint: &Paint) -> impl Iterator<Item = Option<Color>> + '_ {
    let solid = match paint {
        Paint::Solid(s) => Some(color::parse(s)),
        Paint::Gradient(_) => None,
    };
    let stops = paint.stops().iter().map(|(_, c)| color::parse(c));
    solid.into_iter().chain(stops)
}

impl<'a> Parsed<'a> {
    /// `paint` with its [`colors`], the first of `run`, and the rest of that.
    pub fn split(paint: &'a Paint, run: &'a [Option<Color>]) -> (Self, &'a [Option<Color>]) {
        let (own, rest) = run.split_at(match paint {
            Paint::Solid(_) => 1,
            Paint::Gradient(g) => g.stops().len(),
        });
        let (solid, stops) = match paint {
            Paint::Solid(_) => (own[0], &own[1..]),
            Paint::Gradient(_) => (None, own),
        };
        (
            Self {
                paint,
                solid,
                stops,
            },
            rest,
        )
    }

    pub fn is_visible(&self) -> bool {
        match self.paint {
            Paint::Solid(_) => self.solid.is_some_and(|c| color::alpha(c) > 0.0),
            Paint::Gradient(_) => true,
        }
    }

    /// Whether it fully hides what is under its shape.
    pub fn is_opaque(&self) -> bool {
        matches!(self.paint, Paint::Solid(_)) && self.solid.is_some_and(|c| color::alpha(c) == 1.0)
    }

    /// What Vello paints with over the box `b`, and the paint transform that needs.
    pub fn brush(&self, b: Rect, alpha: f32) -> Option<(PaintType, Affine)> {
        match self.paint {
            Paint::Solid(_) => {
                color::solid_color(self.solid, alpha).map(|c| (c.into(), Affine::IDENTITY))
            }
            Paint::Gradient(g) => gradient::brush(g, self.stops, b, alpha),
        }
    }

    /// One color for all of it; `None` when it is not drawn.
    pub fn mean(&self) -> Option<Color> {
        match self.paint {
            Paint::Solid(_) => self.solid,
            Paint::Gradient(_) => gradient::mean(self.stops),
        }
    }

    /// Its least alpha, and whether that is the same everywhere.
    pub fn strength(&self) -> (f64, bool) {
        match self.paint {
            Paint::Solid(_) => (self.solid.map_or(0.0, color::alpha).into(), true),
            Paint::Gradient(_) => {
                let alphas = self.stops.iter().flatten().map(|c| color::alpha(*c));
                let least = f64::from(alphas.fold(1.0, f32::min));
                (least, least >= 1.0)
            }
        }
    }
}
