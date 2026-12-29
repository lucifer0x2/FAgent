//! Vectors: their path data as it is, in view box units. In a frame a `<g>` places them; exported
//! alone, the file is an icon with the view box it was drawn for.
use super::{
    markup::{attr, exact, paint},
    Bounds, Node, Writer,
};
use fagent_layout::{
    FillRule, PaintedPart, SceneVector, StrokeCap, StrokeJoin, VectorFill, VectorStroke,
};
use fagent_vector::{
    kurbo::{Affine, Rect},
    MITER_LIMIT,
};
use std::fmt::Write;

/// The `viewBox` attribute of a file that is only this vector.
pub(super) fn view_box(vector: &SceneVector) -> String {
    vector.view_box.map(|v| exact(short(v))).join(" ")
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
    pub(super) fn vector(&mut self, out: &mut String, node: &Node, opacity: f64, alone: bool) {
        let Some(vector) = &node.vector else { return };
        let Bounds {
            x,
            y,
            width,
            height,
        } = node.bounds;
        let bounds = Rect::new(x, y, x + width, y + height);
        let Some(at) = vector.view().and_then(|view| view.place(bounds)) else {
            return;
        };
        let gradient = vector.paints().find_map(|part| match part.fill {
            Some(VectorFill::Gradient(all)) => serde_json::to_value(all).ok(),
            _ => None,
        });
        // It spans the box of the node, in the units of the paths.
        let gradient =
            gradient.map(|all| self.gradient(out, &all, node.bounds, Some(&matrix(at.inverse()))));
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
            path(out, &part, gradient.as_deref());
        }
        if group {
            out.push_str("</g>");
        }
    }
}

fn path(out: &mut String, part: &PaintedPart<'_>, gradient: Option<&str>) {
    let opacity = short(part.opacity);
    let fill = match part.fill {
        Some(VectorFill::Solid(color)) => paint("fill", color, opacity),
        Some(VectorFill::Gradient(_)) => {
            gradient.and_then(|id| paint("fill", &format!("url(#{id})"), opacity))
        }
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

/// The attributes of a stroke that differ from what SVG has without them.
fn lines(stroke: &VectorStroke, opacity: f64) -> Option<String> {
    let mut out = paint("stroke", &stroke.color, opacity)?;
    let _ = write!(out, " stroke-width=\"{}\"", exact(short(stroke.width)));
    match stroke.cap {
        StrokeCap::Butt => {}
        StrokeCap::Round => out.push_str(" stroke-linecap=\"round\""),
        StrokeCap::Square => out.push_str(" stroke-linecap=\"square\""),
    }
    match stroke.join {
        StrokeJoin::Miter if stroke.miter_limit == MITER_LIMIT as f32 => {}
        StrokeJoin::Miter => {
            let limit = exact(short(stroke.miter_limit));
            let _ = write!(out, " stroke-miterlimit=\"{limit}\"");
        }
        StrokeJoin::Round => out.push_str(" stroke-linejoin=\"round\""),
        StrokeJoin::Bevel => out.push_str(" stroke-linejoin=\"bevel\""),
    }
    if let Some(dash) = stroke.dash {
        let lengths = dash.lengths().iter().map(|length| exact(short(*length)));
        let lengths = lengths.collect::<Vec<_>>().join(" ");
        let _ = write!(out, " stroke-dasharray=\"{lengths}\"");
        if stroke.dash_offset != 0.0 {
            let offset = exact(short(stroke.dash_offset));
            let _ = write!(out, " stroke-dashoffset=\"{offset}\"");
        }
    }
    Some(out)
}
