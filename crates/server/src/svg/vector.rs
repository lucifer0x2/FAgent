//! Vectors: their path data as it is, in view box units. In a frame a `<g>` places them; exported
//! alone, the file is an icon with the view box it was drawn for.
use super::{
    markup::{attr, exact, paint},
    paint::over_stroke,
    Bounds, Node, Writer,
};
use crate::error::Result;
use fagent_layout::{
    BlendMode, FillRule, Paint, PaintedPart, SceneVector, StrokeCap, StrokeJoin, VectorFill,
    VectorStroke,
};
use fagent_vector::{
    kurbo::{Affine, Point, Rect},
    MITER_LIMIT,
};
use std::{fmt::Write, sync::Arc};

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
        let mut servers = String::new();
        let joined = match vector.is_joined() {
            true => self.joined(&mut servers, vector),
            false => None,
        };
        let vector = joined.as_ref().map_or(vector, |shape| &shape.vector);
        // A paint of the vector is placed in the box of the node, in the units of the paths, which
        // may reach out of that box. One that is stretched over the stroke is placed in all of that.
        let line = vector.stroke.as_ref().map_or(0.0, |own| own.width);
        let reach = f64::from(line) / 2.0 * at.as_coeffs()[0];
        let (aside, above) = (width + reach, height + reach);
        let around = Bounds {
            x: x - aside,
            y: y - above,
            width: width + 2.0 * aside,
            height: height + 2.0 * above,
        };
        let units = matrix(at.inverse());
        let outlines = self.tapers.of(vector).unwrap_or_default();
        let mut server =
            |all: &Paint, over: Bounds| self.fill(&mut servers, all, over, around, Some(&units));
        let parts: Vec<_> = vector.paints().collect();
        let filled = parts.iter().find_map(|part| match part.fill {
            Some(VectorFill::Paint(all)) => Some(all),
            _ => None,
        });
        let strokes = parts.iter().filter_map(|part| part.stroke.as_ref());
        let mut strokes = strokes.map(|stroke| &stroke.color);
        let stroked = strokes.find(|color| !matches!(color, Paint::Solid(_)));
        let mut shared = Shared {
            outlines,
            mask: joined.as_ref().and_then(|shape| shape.mask.clone()),
            ..Shared::default()
        };
        if let Some(all) = filled {
            shared.fill = server(all, node.bounds)?;
        }
        for fill in &vector.extra_fills {
            shared
                .extra
                .push((fill.blend_mode, server(&fill.paint, node.bounds)?));
        }
        if let Some(all) = stroked {
            shared.stroke = server(all, over_stroke(all, node.bounds, reach))?;
        }
        let mut paths = Vec::new();
        let each = parts.iter().enumerate();
        each.for_each(|(k, part)| path(&mut paths, part, shared.outline(k), &shared));
        // All parts fade as one.
        let group = !alone || opacity < 1.0;
        let mut out = vec![(BlendMode::Normal, servers)];
        let place = match alone {
            true => String::new(),
            false => format!(" transform=\"{}\"", matrix(at)),
        };
        self.cast(&mut out, vector, &parts, &shared, &place);
        // Those that only lie on one another are in one group.
        for run in paths.chunk_by(|a, b| a.0.is_normal() && b.0.is_normal()) {
            let mut content = String::new();
            if group {
                content.push_str("<g");
                content.push_str(&place);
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

    /// Writes the shadows of `vector`: one filter for all, or one for each where some of them blend.
    /// `place` is the attribute that puts the paths where they are.
    fn cast(
        &mut self,
        out: &mut Vec<(BlendMode, String)>,
        vector: &SceneVector,
        parts: &[PaintedPart<'_>],
        shared: &Shared,
        place: &str,
    ) {
        let all = &vector.shadow;
        let plain = all.iter().all(|s| s.blend_mode.is_normal());
        let each = match plain {
            true => all.len().max(1),
            false => 1,
        };
        for shadows in all.chunks(each).rev() {
            let mut content = String::new();
            let filter = self.shadow_filter(&mut content, shadows);
            let _ = write!(content, "<g filter=\"url(#{filter})\">");
            if !place.is_empty() {
                let _ = write!(content, "<g{place}>");
            }
            let parts = parts.iter().enumerate();
            content.extend(parts.filter_map(|(k, part)| black(part, shared.outline(k), shared)));
            if !place.is_empty() {
                content.push_str("</g>");
            }
            content.push_str("</g>");
            out.push((shadows[0].blend_mode, content));
        }
    }
}

/// What the parts have that take the vector's paints: the values of `fill` and `stroke`, and `extra` for
/// the fills over that.
#[derive(Default)]
struct Shared {
    fill: Option<String>,
    extra: Vec<(BlendMode, Option<String>)>,
    stroke: Option<String>,
    /// Of the strokes that taper, by part.
    outlines: Vec<Option<Arc<str>>>,
    /// What every part is seen through.
    mask: Option<String>,
}

impl Shared {
    fn fill_of<'a>(&'a self, part: &PaintedPart<'a>) -> Option<&'a str> {
        match part.fill? {
            VectorFill::Solid(color) => Some(color),
            VectorFill::Paint(_) => self.fill.as_deref(),
        }
    }

    /// Those over the fill of `part`.
    fn extra_of(&self, part: &PaintedPart<'_>) -> &[(BlendMode, Option<String>)] {
        match part.extra_fills.is_empty() {
            true => &[],
            false => &self.extra,
        }
    }

    fn stroke_of<'a>(&'a self, stroke: &'a VectorStroke) -> Option<&'a str> {
        match &stroke.color {
            Paint::Solid(color) => Some(color),
            _ => self.stroke.as_deref(),
        }
    }

    /// That of the stroke of part `k`, when it is one to fill.
    fn outline(&self, k: usize) -> Option<&str> {
        self.outlines.get(k)?.as_deref()
    }

    /// `d` with the attributes of its `paint`.
    fn path(&self, d: &str, paint: &str) -> String {
        let mask = self.mask.as_ref();
        let mask = mask.map_or(String::new(), |id| format!(" mask=\"url(#{id})\""));
        format!("<path d=\"{}\"{paint}{mask}/>", attr(d))
    }
}

/// What casts the shadow of `part`: all that is painted of it in black, however much it lets through.
fn black(part: &PaintedPart<'_>, outline: Option<&str>, shared: &Shared) -> Option<String> {
    let opacity = short(part.opacity);
    let seen = |value: Option<&str>| value.is_some_and(|v| paint("fill", v, opacity).is_some());
    let mut extra = shared.extra_of(part).iter();
    let filled = seen(shared.fill_of(part)) || extra.any(|(_, fill)| seen(fill.as_deref()));
    let stroke = part.stroke.as_ref();
    let stroke = stroke.filter(|stroke| seen(shared.stroke_of(stroke)));
    let fill = paint("fill", "#000", 1.0).filter(|_| filled);
    if let Some((d, _)) = outline.zip(stroke) {
        let fill = element(part, shared, fill, None);
        return Some(fill.unwrap_or_default() + &shared.path(d, " fill=\"#000\""));
    }
    let stroke = stroke.filter(|stroke| stroke.taper.is_none());
    let stroke = stroke.and_then(|stroke| Some(paint("stroke", "#000", 1.0)? + &line(stroke)));
    element(part, shared, fill, stroke)
}

/// `None` when it paints nothing.
fn element(
    part: &PaintedPart<'_>,
    shared: &Shared,
    fill: Option<String>,
    stroke: Option<String>,
) -> Option<String> {
    if fill.is_none() && stroke.is_none() {
        return None;
    }
    let mut look = String::new();
    if fill.is_some() && part.fill_rule == FillRule::Evenodd {
        look.push_str(" fill-rule=\"evenodd\"");
    }
    look.push_str(fill.as_deref().unwrap_or(" fill=\"none\""));
    look.push_str(&stroke.unwrap_or_default());
    Some(shared.path(part.d, &look))
}

fn path(
    out: &mut Vec<(BlendMode, String)>,
    part: &PaintedPart<'_>,
    outline: Option<&str>,
    shared: &Shared,
) {
    let opacity = short(part.opacity);
    let fill = shared.fill_of(part);
    let fill = fill.and_then(|fill| paint("fill", fill, opacity));
    let stroke = part.stroke.as_ref();
    let outline = outline.zip(stroke).and_then(|(d, stroke)| {
        let color = paint("fill", shared.stroke_of(stroke)?, opacity)?;
        Some(shared.path(d, &color))
    });
    // One of which nothing is seen has no outline, and is no stroke either.
    let stroke = stroke.filter(|stroke| stroke.taper.is_none());
    let mut stroke = stroke.and_then(|stroke| {
        let color = paint("stroke", shared.stroke_of(stroke)?, opacity)?;
        Some(color + &line(stroke))
    });
    let mut add = |mode: BlendMode, fill: Option<String>, stroke: Option<String>| {
        out.extend(element(part, shared, fill, stroke).map(|path| (mode, path)));
    };
    // The stroke goes over all fills.
    let extra = shared.extra_of(part);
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
    out.extend(outline.map(|path| (BlendMode::Normal, path)));
}

/// The attributes of a stroke, without its paint, that differ from what SVG has without them.
fn line(stroke: &VectorStroke) -> String {
    let mut out = String::new();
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
    out
}
