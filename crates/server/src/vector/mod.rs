//! SVG markup into the props of a `vector` (Task 61, phase 4): `markup` reads the elements and what
//! they inherit, `shapes` turns each into path data, `paint` decides the colors and writes the
//! props. The markup itself is never stored, served or repeated.
//!
//! Markup comes from outside. Nothing here panics on it, recurses into it or does work that the
//! limits of `markup` do not bound.
pub(crate) mod input;
mod markup;
mod merge;
mod paint;
mod reach;
mod shapes;

use serde_json::{Map, Value};

/// What a file paints, bottom first, in units of its view box. Shapes that paint nothing are left out.
#[derive(Debug, Clone, PartialEq)]
struct Drawing {
    /// `[x, y, width, height]`; without a `viewBox` it is `[0, 0, width, height]`.
    view_box: [f64; 4],
    /// Of everything together, as one picture.
    opacity: f64,
    /// `width` and `height` of the `<svg>` when both are plain numbers or `px`.
    size: Option<[f64; 2]>,
    /// Never empty: a file that paints nothing is an error.
    shapes: Vec<Shape>,
}

/// One shape with every inherited attribute and transform applied.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    /// Path data that begins with an absolute `M`, so that it can follow other data.
    d: String,
    fill: Option<Ink>,
    stroke: Option<Stroke>,
    even_odd: bool,
    /// What `opacity` in the file leaves to this shape: a factor of its paint, not that of
    /// [`Drawing::opacity`].
    opacity: f64,
}

/// A paint and its own opacity (`fill-opacity`, `stroke-opacity`).
#[derive(Debug, Clone, PartialEq)]
struct Ink {
    color: Color,
    opacity: f64,
}

#[derive(Debug, Clone, PartialEq)]
enum Color {
    /// `currentColor`, and a fill that is not given at all.
    Current,
    /// `#RRGGBB` or `#RRGGBBAA`.
    Literal(String),
}

#[derive(Debug, Clone, PartialEq)]
struct Stroke {
    ink: Ink,
    /// In units of the view box, transforms applied.
    width: f64,
    /// `butt`, `round` or `square`.
    cap: &'static str,
    /// `miter`, `round` or `bevel`.
    join: &'static str,
    dash: Option<[f64; 2]>,
}

/// The paint keys that recolor an icon whose visible paint is one color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recolor {
    Fill,
    Stroke,
    /// The icon fills and strokes, and each key recolors its part.
    Both,
}

pub(crate) struct Converted {
    /// All props of the node: those written beside `svg`, and what the file gives.
    pub props: Map<String, Value>,
    /// `None` only for a file with several colors, which keeps them.
    pub recolor: Option<Recolor>,
}

/// Turns `markup` into the props of a vector. `own` holds the props written beside `svg`. The
/// error is a message for the field `props.svg`; it names element and line where there is one.
pub(crate) fn convert(markup: &str, own: &Map<String, Value>) -> Result<Converted, String> {
    paint::props(markup::read(markup)?, own)
}
