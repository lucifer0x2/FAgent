//! Vectors: their path data as it is, in view box units. In a frame a `<g>` places them; exported
//! alone, the file is an icon with the view box it was drawn for.
use super::{
    markup::{attr, exact, paint},
    Bounds, Node, Writer,
};
use crate::error::Result;
use fagent_layout::{
    BlendMode, FillRule, Paint, PaintedPart, SceneVector, StrokeCap, StrokeJoin, VectorFill,
    VectorStroke,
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

/// The transform from scene px to the units of the paths in the box `bounds`.
pub(super) fn units(vector: &SceneVector, bounds: Bounds) -> Option<String> {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    let at = vector
        .view()?
        .place(Rect::new(x, y, x + width, y + height))?;
    Some(matrix(at.inverse()))
}

/// The digits that make it this `f32`, not those of the `f64` next to it.
fn short(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value.into())
}

fn matrix(at: Affine) -> String {
    format!("matrix({})", at.as_coeffs().map(exact).join(" "))
}

impl Writer<'_> {
    /// What it paints, each with its mode. `alone`: the file has the view box of the vector already.
    pub(super) fn vector(
        &mut self,
        node: &Node,
        opacity: f64,
        alone: bool,
    ) -> Result<Vec<(BlendMode, String)>> {
        let Some(vector) = &node.vector else {
            return Ok(Vec::new());
        };
        let Bounds {
            x,
            y,
            width,
            height,
        } = node.bounds;
        let bounds = Rect::new(x, y, x + width, y + height);
        let Some(at) = vector.view().and_then(|view| view.place(bounds)) else {
            return Ok(Vec::new());
        };
        // A paint of the vector is placed in the box of the node, in the units of the paths, which
        // may reach out of that box.
        let around = Bounds {
            x: x - width,
            y: y - height,
            width: 3.0 * width,
            height: 3.0 * height,
        };
        let units = matrix(at.inverse());
        let mut servers = String::new();
        let mut server =
            |all: &Paint| self.fill(&mut servers, all, node.bounds, around, Some(&units));
        let shared = vector.paints().find_map(|part| match part.fill {
            Some(VectorFill::Paint(all)) => Some(all),
            _ => None,
        });
        let shared = match shared {
            Some(all) => server(all)?,
            None => None,
        };
        let mut extra = Vec::new();
        for fill in &vector.extra_fills {
            extra.push((fill.blend_mode, server(&fill.paint)?));
        }
        let mut paths = Vec::new();
        for part in vector.paints() {
            path(&mut paths, &part, shared.as_deref(), &extra);
        }
        // All parts fade as one.
        let group = !alone || opacity < 1.0;
        let mut out = vec![(BlendMode::Normal, servers)];
        // Those that only lie on one another are in one group.
        for run in paths.chunk_by(|a, b| a.0.is_normal() && b.0.is_normal()) {
            let mut content = String::new();
            if group {
                content.push_str("<g");
                if !alone {
                    let _ = write!(content, " transform=\"{}\"", matrix(at));
                }
                if opacity < 1.0 {
                    let _ = write!(content, " opacity=\"{}\"", exact(opacity));
                }
                content.push('>');
            }
            content.extend(run.iter().map(|(_, path)| path.as_str()));
            if group {
                content.push_str("</g>");
            }
            out.push((run[0].0, content));
        }
        Ok(out)
    }
}

/// `shared` is the `fill` for the parts that take the vector's, and `extra` are those over it.
fn path(
    out: &mut Vec<(BlendMode, String)>,
    part: &PaintedPart<'_>,
    shared: Option<&str>,
    extra: &[(BlendMode, Option<String>)],
) {
    let opacity = short(part.opacity);
    let fill = match part.fill {
        Some(VectorFill::Solid(color)) => paint("fill", color, opacity),
        Some(VectorFill::Paint(_)) => shared.and_then(|shared| paint("fill", shared, opacity)),
        None => None,
    };
    let stroke = part.stroke.as_ref();
    let mut stroke = stroke.and_then(|stroke| lines(stroke, opacity));
    let mut add = |mode: BlendMode, fill: Option<String>, stroke: Option<String>| {
        if fill.is_none() && stroke.is_none() {
            return;
        }
        let mut path = format!("<path d=\"{}\"", attr(part.d));
        if fill.is_some() && part.fill_rule == FillRule::Evenodd {
            path.push_str(" fill-rule=\"evenodd\"");
        }
        path.push_str(fill.as_deref().unwrap_or(" fill=\"none\""));
        path.push_str(&stroke.unwrap_or_default());
        path.push_str("/>");
        out.push((mode, path));
    };
    // The stroke goes over all fills.
    let extra = if part.extra_fills.is_empty() {
        &[]
    } else {
        extra
    };
    let lowest = if extra.is_empty() {
        stroke.take()
    } else {
        None
    };
    add(BlendMode::Normal, fill, lowest);
    for (mode, fill) in extra {
        let fill = fill
            .as_deref()
            .and_then(|fill| paint("fill", fill, opacity));
        add(*mode, fill, None);
    }
    add(BlendMode::Normal, None, stroke);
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
