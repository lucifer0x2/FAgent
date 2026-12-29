//! Vectors: their path data as it is, in view box units. In a frame a `<g>` places them; exported
//! alone, the file is an icon with the view box it was drawn for.
use super::{
    markup::{attr, exact, paint},
    Bounds, Node, Writer,
};
use crate::error::Result;
use fagent_layout::{
    FillRule, PaintedPart, SceneVector, StrokeCap, StrokeJoin, VectorFill, VectorStroke,
};
use fagent_vector::kurbo::{Affine, Point, Rect};
use std::fmt::Write;

/// The `viewBox` attribute of a file that is only this vector.
pub(super) fn view_box(vector: &SceneVector) -> String {
    vector.view_box.map(|v| exact(short(v))).join(" ")
}

/// `bounds`, those of its node, in the units of its view box, and how many of these are one px.
pub(super) fn in_its_units(vector: &SceneVector, bounds: Bounds) -> Option<(Bounds, f64)> {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    let at = vector
        .view()?
        .place(Rect::new(x, y, x + width, y + height))?;
    let unit = 1.0 / at.as_coeffs()[0];
    let origin = at.inverse() * Point::new(x, y);
    let bounds = Bounds {
        x: origin.x,
        y: origin.y,
        width: width * unit,
        height: height * unit,
    };
    Some((bounds, unit))
}

/// The digits that make it this `f32`, not those of the `f64` next to it.
fn short(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value.into())
}

fn matrix(at: Affine) -> String {
    format!("matrix({})", at.as_coeffs().map(exact).join(" "))
}

impl Writer<'_> {
    /// `alone`: the file has the view box of the vector already.
    pub(super) fn vector(
        &mut self,
        out: &mut String,
        node: &Node,
        opacity: f64,
        alone: bool,
    ) -> Result<()> {
        let Some(vector) = &node.vector else {
            return Ok(());
        };
        let Bounds {
            x,
            y,
            width,
            height,
        } = node.bounds;
        let bounds = Rect::new(x, y, x + width, y + height);
        let Some(at) = vector.view().and_then(|view| view.place(bounds)) else {
            return Ok(());
        };
        let shared = vector.paints().find_map(|part| match part.fill {
            Some(VectorFill::Paint(all)) => Some(all),
            _ => None,
        });
        // It is placed in the box of the node, in the units of the paths, which may reach out of
        // that box.
        let around = Bounds {
            x: x - width,
            y: y - height,
            width: 3.0 * width,
            height: 3.0 * height,
        };
        let units = matrix(at.inverse());
        let shared = match shared {
            Some(all) => self.fill(out, all, node.bounds, around, Some(&units))?,
            None => None,
        };
        // All parts fade as one.
        let group = !alone || opacity < 1.0;
        if group {
            out.push_str("<g");
            if !alone {
                let _ = write!(out, " transform=\"{}\"", matrix(at));
            }
            if opacity < 1.0 {
                let _ = write!(out, " opacity=\"{}\"", exact(opacity));
            }
            out.push('>');
        }
        for part in vector.paints() {
            path(out, &part, shared.as_deref());
        }
        if group {
            out.push_str("</g>");
        }
        Ok(())
    }
}

/// `shared` is the `fill` for the parts that take the vector's.
fn path(out: &mut String, part: &PaintedPart<'_>, shared: Option<&str>) {
    let opacity = short(part.opacity);
    let fill = match part.fill {
        Some(VectorFill::Solid(color)) => paint("fill", color, opacity),
        Some(VectorFill::Paint(_)) => shared.and_then(|shared| paint("fill", shared, opacity)),
        None => None,
    };
    let stroke = part.stroke.as_ref();
    let stroke = stroke.and_then(|stroke| lines(stroke, opacity));
    if fill.is_none() && stroke.is_none() {
        return;
    }
    let _ = write!(out, "<path d=\"{}\"", attr(part.d));
    if fill.is_some() && part.fill_rule == FillRule::Evenodd {
        out.push_str(" fill-rule=\"evenodd\"");
    }
    out.push_str(fill.as_deref().unwrap_or(" fill=\"none\""));
    out.push_str(&stroke.unwrap_or_default());
    out.push_str("/>");
}

/// The attributes of a stroke that differ from what SVG has without them. Its miter limit is the
/// same.
fn lines(stroke: &VectorStroke, opacity: f64) -> Option<String> {
    let mut out = paint("stroke", &stroke.color, opacity)?;
    let _ = write!(out, " stroke-width=\"{}\"", exact(short(stroke.width)));
    match stroke.cap {
        StrokeCap::Butt => {}
        StrokeCap::Round => out.push_str(" stroke-linecap=\"round\""),
        StrokeCap::Square => out.push_str(" stroke-linecap=\"square\""),
    }
    match stroke.join {
        StrokeJoin::Miter => {}
        StrokeJoin::Round => out.push_str(" stroke-linejoin=\"round\""),
        StrokeJoin::Bevel => out.push_str(" stroke-linejoin=\"bevel\""),
    }
    if let Some(dash) = stroke.dash {
        let dash = dash.map(|length| exact(short(length))).join(" ");
        let _ = write!(out, " stroke-dasharray=\"{dash}\"");
    }
    Some(out)
}
