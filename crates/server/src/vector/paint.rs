//! Colors, and the props that paint a drawing.
//!
//! A file whose visible paint is one color is an icon without a color of its own: the line that
//! creates the node gives it one, for whichever paint the file uses. A file with several colors
//! keeps them.
use super::merge::{is_opaque, merged, Part, MAX_LOOKS};
use super::{Color, Converted, Drawing, Ink, Recolor, Shape, Stroke};
use fagent_paint_vello::vello_common::color::{parse_color, ColorSpaceTag, Srgb};
use fagent_vector::{
    limits::{MAX_PARTS, MAX_PATH_BYTES},
    scan_node, PathError, ViewBox,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

type Props = Map<String, Value>;

/// What a vector without any paint is filled with, and so the color of an icon that nobody gave one.
const INK: &str = "#182230";
/// What SVG paints with when a file does not say: the black part of a picture in several colors.
const BLACK: &str = "#000000";
const GIVEN_BY_FILE: [&str; 3] = ["path", "viewBox", "fillRule"];

/// The color of a `fill` or `stroke` attribute: `Ok(None)` for one that paints nothing (`none`,
/// `transparent`), `Err` for a value that is no solid color.
pub(super) fn color(value: &str) -> Result<Option<Color>, ()> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if value.eq_ignore_ascii_case("currentColor") {
        return Ok(Some(Color::Current));
    }
    let color = parse_color(value).map_err(drop)?;
    // Others hold colors that hex cannot write.
    if !matches!(
        color.cs,
        ColorSpaceTag::Srgb | ColorSpaceTag::Hsl | ColorSpaceTag::Hwb
    ) {
        return Err(());
    }
    let color = color.to_alpha_color::<Srgb>().to_rgba8();
    let rgb = format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b);
    Ok((color.a > 0).then(|| Color::Literal(with_alpha(&rgb, color.a))))
}

/// The props of a vector that draws `drawing`, with `own` on top.
pub(super) fn props(drawing: Drawing, own: &Props) -> Result<Converted, String> {
    if let Some(key) = GIVEN_BY_FILE.iter().find(|key| own.contains_key(**key)) {
        return Err(format!(
            "The SVG gives path, viewBox and fillRule: leave out {key}, or write path instead of svg"
        ));
    }
    let view = ViewBox::new(&drawing.view_box).ok_or(ViewBox::RULE)?;
    let mut line = own.clone();
    let parts = visible(drawing.shapes, &view, &mut line)?;
    let recolor = match only_color(&parts) {
        Some(color) => one_color(parts, color, &mut line)?,
        None => several_colors(parts, &mut line)?,
    };
    if view != ViewBox::DEFAULT {
        let values = [view.x, view.y, view.width, view.height].map(number);
        let at_origin = (view.x, view.y) == (0.0, 0.0);
        let values = if at_origin { &values[2..] } else { &values };
        line.insert("viewBox".into(), values.into());
    }
    if drawing.opacity < 1.0 {
        let opacity = number(short(drawing.opacity));
        line.entry("opacity").or_insert(opacity);
    }
    let sized = ["width", "height"].iter().any(|key| own.contains_key(*key));
    if let Some([width, height]) = drawing.size.filter(|_| !sized) {
        let differs = (width, height) != (view.width, view.height);
        if differs && width > 0.0 && height > 0.0 {
            line.insert("width".into(), number(width));
            line.insert("height".into(), number(height));
        }
    }
    Ok(Converted {
        props: line,
        recolor,
    })
}

/// The shapes with only the paint that can be seen.
fn visible(shapes: Vec<Shape>, view: &ViewBox, line: &mut Props) -> Result<Vec<Part>, String> {
    // The stroke of a vector cannot be "none": the strokes of the file are left out instead.
    let unstroked = line
        .get("stroke")
        .is_some_and(|stroke| is_none(stroke) || stroke.get("color").is_some_and(is_none));
    if unstroked {
        line.remove("stroke");
    }
    // As wide as it will be drawn, at rest and in each state. A token can be anything, also 0.
    let strokes = line
        .get("stroke")
        .into_iter()
        .chain(in_states(line, "stroke"));
    let widths = strokes.filter_map(|stroke| stroke.get("width"));
    let widths: Vec<f64> = widths.map(|w| w.as_f64().unwrap_or(0.0)).collect();
    let seen = |ink: &Ink| ink.opacity > 0.0 && split(&ink.color).1 > 0;
    let mut strokes_only = false;
    let shapes: Vec<Shape> = shapes
        .into_iter()
        .filter_map(|mut shape| {
            shape.fill = shape.fill.filter(seen);
            shape.stroke = shape.stroke.filter(|s| s.width > 0.0 && seen(&s.ink));
            strokes_only |= unstroked && shape.stroke.is_some();
            shape.stroke = shape.stroke.filter(|_| !unstroked);
            shape.even_odd &= shape.fill.is_some();
            let painted = shape.fill.is_some() || shape.stroke.is_some();
            (painted && shape.opacity > 0.0).then_some(shape)
        })
        .collect();
    if shapes.is_empty() {
        return Err(match strokes_only {
            true => {
                "The SVG only strokes its lines, so a stroke of none leaves nothing of it: \
                     leave it out. A fill or a stroke color alone recolors the icon"
            }
            false => "The SVG paints nothing: every shape is hidden or has neither fill nor stroke",
        }
        .into());
    }
    let bytes = shapes.iter().map(|shape| shape.d.len()).sum();
    if bytes > MAX_PATH_BYTES {
        return Err(PathError::Bytes(bytes).to_string());
    }
    let mut looks = MAX_LOOKS;
    let parts = shapes.into_iter().map(|shape| {
        let mut part = Part::new(shape)?;
        if part.shape.fill.is_some() && part.stroke_hides_fill(&widths, view, &mut looks) {
            part.shape.fill = None;
            part.shape.even_odd = false;
        }
        Ok(part)
    });
    parts.collect()
}

/// What the states of `line` say of `key`.
fn in_states<'a>(line: &'a Props, key: &'static str) -> impl Iterator<Item = &'a Value> {
    let states = line.get("states").and_then(Value::as_object);
    let states = states.into_iter().flat_map(Map::values);
    states.filter_map(move |state| state.get(key))
}

/// Whether an animation of `line` changes the fill.
fn animates_fill(line: &Props) -> bool {
    let animations = line.get("animations").and_then(Value::as_array);
    let frames = animations.into_iter().flatten().map(|a| &a["keyframes"]);
    let mut frames = frames.filter_map(Value::as_array).flatten();
    frames.any(|frame| frame.get("fill").is_some())
}

/// The color of all paint when it is one: `Current`, or the literal. Shapes without a color are
/// black next to literals, as they are in a browser.
fn only_color(parts: &[Part]) -> Option<Color> {
    let colors = || parts.iter().flat_map(|part| inks(&part.shape));
    let literal = |ink: &Ink| ink.color != Color::Current;
    if !colors().any(literal) {
        return Some(Color::Current);
    }
    let colors: BTreeSet<(&str, u8)> = colors().map(|ink| split(&ink.color)).collect();
    let (rgb, alpha) = *colors.first()?;
    if colors.iter().any(|(other, _)| *other != rgb) {
        return None;
    }
    // One color in several strengths, which are opacities, is the color at its full strength.
    let alpha = if colors.len() == 1 { alpha } else { 255 };
    Some(Color::Literal(with_alpha(rgb, alpha)))
}

fn inks(shape: &Shape) -> impl Iterator<Item = &Ink> {
    shape.fill.iter().chain(shape.stroke.iter().map(|s| &s.ink))
}

fn inks_mut(shape: &mut Shape) -> impl Iterator<Item = &mut Ink> {
    let stroke = shape.stroke.iter_mut().map(|s| &mut s.ink);
    shape.fill.iter_mut().chain(stroke)
}

fn literal_of(color: &Color) -> String {
    match color {
        Color::Current => BLACK.into(),
        Color::Literal(hex) => hex.clone(),
    }
}

/// A literal without its alpha, and that.
fn split(color: &Color) -> (&str, u8) {
    match color {
        Color::Current => (BLACK, 255),
        Color::Literal(hex) => {
            let alpha = hex.get(BLACK.len()..).filter(|alpha| !alpha.is_empty());
            let alpha = alpha.map_or(Some(255), |alpha| u8::from_str_radix(alpha, 16).ok());
            (
                hex.get(..BLACK.len()).unwrap_or(BLACK),
                alpha.unwrap_or(255),
            )
        }
    }
}

fn with_alpha(rgb: &str, alpha: u8) -> String {
    match alpha {
        255 => rgb.to_owned(),
        alpha => format!("{rgb}{alpha:02X}"),
    }
}

/// Which paints the shapes of a file have.
#[derive(Clone, Copy)]
struct Paints {
    fills: bool,
    strokes: bool,
}

impl Paints {
    fn of(parts: &[Part]) -> Self {
        Self {
            fills: parts.iter().any(|part| part.shape.fill.is_some()),
            strokes: parts.iter().any(|part| part.shape.stroke.is_some()),
        }
    }
}

/// The paint of the node is that of the file in the color of `line`; entries say what differs.
fn one_color(parts: Vec<Part>, color: Color, line: &mut Props) -> Result<Option<Recolor>, String> {
    let file = Paints::of(&parts);
    let parts = merged(in_one_color(parts, &color));
    let color = match &color {
        Color::Current => None,
        Color::Literal(hex) => Some(hex.as_str()),
    };
    // Not an object: the checks of the node say what is wrong with it.
    let foreign = line.get("stroke").is_some_and(|stroke| !stroke.is_object());
    // A fill style is a fill, and like one it cannot stay when its color goes to the stroke.
    if file.strokes && !has_stroke_color(line) {
        if let Some(id) = line.remove("styleId") {
            line.entry("fill").or_insert(json!({ "styleId": id }));
        }
    }
    if !foreign && !says_both(line) {
        // A component takes no animation at all, as the checks of the node say.
        let is_component = line.contains_key("component");
        if !file.fills && !is_component && animates_fill(line) {
            return Err(
                "The SVG only strokes its lines, and the color of a stroke cannot be animated: a \
                 fill in animations would paint what the lines enclose. Give a state a stroke \
                 color, or animate opacity"
                    .into(),
            );
        }
        spread(line, file)?;
        let unfilled = line.get("fill").is_some_and(is_none);
        let states = line.get_mut("states").and_then(Value::as_object_mut);
        for state in states.into_iter().flat_map(Map::values_mut) {
            if let Some(state) = state.as_object_mut().filter(|state| !says_both(state)) {
                let is_silent = !state.contains_key("fill");
                spread(state, file)?;
                // The line has turned the fill off, and this state does not turn it on.
                if unfilled && is_silent {
                    state.remove("fill");
                }
            }
        }
    }
    let written = match line.get("stroke") {
        Some(Value::Object(stroke)) => stroke.clone(),
        _ => Props::new(),
    };
    let strokes = parts.iter().find_map(|part| part.shape.stroke.as_ref());
    if let Some(stroke) = strokes.filter(|_| !foreign) {
        let mut whole = differing(stroke, None);
        whole.insert("color".into(), color.unwrap_or(INK).into());
        whole.extend(written.clone());
        line.insert("stroke".into(), whole.into());
    }
    let filled = line.contains_key("fill") || line.contains_key("styleId");
    let stroked = line.contains_key("stroke");
    // Also the default color. If it were not stored, an instance that is given a stroke by mistake
    // would lose the fill, and be a thin outline or nothing to see.
    if file.fills && !filled {
        line.insert("fill".into(), color.unwrap_or(INK).into());
    }
    let node_stroke = line.get("stroke").and_then(Value::as_object).cloned();
    let entry = |shape: &Shape| {
        let mut entry = Props::new();
        if file.fills && shape.fill.is_none() {
            entry.insert("fill".into(), "none".into());
        }
        match &shape.stroke {
            None if file.strokes => {
                entry.insert("stroke".into(), "none".into());
            }
            None => {}
            Some(stroke) => {
                let mut stroke = differing(stroke, node_stroke.as_ref());
                stroke.retain(|key, _| !written.contains_key(key));
                if !stroke.is_empty() {
                    entry.insert("stroke".into(), stroke.into());
                }
            }
        }
        entry
    };
    write_path(&parts, entry, line)?;
    let fills = match line.get("fill") {
        Some(fill) => !is_none(fill),
        None => file.fills || line.contains_key("styleId"),
    };
    match (fills, stroked) {
        (true, false) => Ok(Some(Recolor::Fill)),
        (false, true) => Ok(Some(Recolor::Stroke)),
        (true, true) => Ok(Some(Recolor::Both)),
        (false, false) => Err(
            "The SVG only fills its shapes, so a fill of none leaves nothing of it: leave it out. \
             A fill or a stroke color alone recolors the icon"
                .into(),
        ),
    }
}

/// `parts` with one color in all paint and one opacity for each shape: a shape whose fill and
/// stroke differ becomes two, because a color with an alpha could not be replaced by a token.
fn in_one_color(parts: Vec<Part>, color: &Color) -> Vec<Part> {
    let strength = |own: &Color| match is_opaque(color) {
        true => f64::from(split(own).1) / 255.0,
        false => 1.0,
    };
    let mut out = Vec::with_capacity(parts.len());
    for mut part in parts {
        for ink in inks_mut(&mut part.shape) {
            ink.opacity *= strength(&ink.color);
            ink.color = color.clone();
        }
        if !lift_opacity(&mut part.shape) {
            let mut fill = part.clone();
            fill.shape.stroke = None;
            lift_opacity(&mut fill.shape);
            out.push(fill);
            part.shape.fill = None;
            part.shape.even_odd = false;
            lift_opacity(&mut part.shape);
        }
        out.push(part);
    }
    out
}

/// Moves the opacity of the paints to their shape, where an entry of `path` has one. It cannot
/// (`false`) when fill and stroke have different ones.
fn lift_opacity(shape: &mut Shape) -> bool {
    let of_paint = inks(shape).next().map_or(1.0, |ink| ink.opacity);
    let same = inks(shape).all(|ink| short(ink.opacity) == short(of_paint));
    if same {
        shape.opacity *= of_paint;
        inks_mut(shape).for_each(|ink| ink.opacity = 1.0);
    }
    shape.opacity = short(shape.opacity.min(1.0));
    if let Some(stroke) = &mut shape.stroke {
        stroke.width = short(stroke.width);
    }
    same
}

/// Each entry has the paint of its shapes, whatever the line says.
fn several_colors(mut parts: Vec<Part>, line: &mut Props) -> Result<Option<Recolor>, String> {
    for part in &mut parts {
        let lifted = lift_opacity(&mut part.shape);
        for ink in inks_mut(&mut part.shape) {
            ink.color = Color::Literal(literal_of(&ink.color));
            if !lifted {
                let (rgb, alpha) = split(&ink.color);
                let alpha = (f64::from(alpha) * ink.opacity.min(1.0)).round() as u8;
                ink.color = Color::Literal(with_alpha(rgb, alpha));
                ink.opacity = 1.0;
            }
        }
    }
    let parts = merged(parts);
    let filled = line.contains_key("fill") || line.contains_key("styleId");
    let under = line.get("stroke").and_then(Value::as_object).cloned();
    let stroked = line.contains_key("stroke");
    // What the node has only at times would also reach the shapes without that paint.
    let fills = filled || in_states(line, "fill").next().is_some() || animates_fill(line);
    let strokes = stroked || in_states(line, "stroke").next().is_some();
    let paint = |shape: &Shape| {
        let mut paint = Props::new();
        match &shape.fill {
            Some(ink) => paint.insert("fill".into(), literal_of(&ink.color).into()),
            None if fills => paint.insert("fill".into(), "none".into()),
            None => None,
        };
        match &shape.stroke {
            Some(stroke) => {
                let mut keys = differing(stroke, under.as_ref());
                keys.insert("color".into(), literal_of(&stroke.ink.color).into());
                paint.insert("stroke".into(), keys.into())
            }
            None if strokes => paint.insert("stroke".into(), "none".into()),
            None => None,
        };
        paint
    };
    match &parts[..] {
        // One shape with a fill and a stroke: they fit on the node.
        [part] if !filled && !stroked => {
            let paint = paint(&part.shape);
            write_path(&parts, |_| Props::new(), line)?;
            line.extend(paint);
        }
        _ => write_path(&parts, paint, line)?,
    }
    Ok(None)
}

/// Whether `line` gives each paint a color, or none.
fn says_both(line: &Props) -> bool {
    let filled = ["fill", "styleId"]
        .iter()
        .any(|key| line.contains_key(*key));
    filled && has_stroke_color(line)
}

fn has_stroke_color(line: &Props) -> bool {
    line.get("stroke")
        .is_some_and(|stroke| stroke.get("color").is_some())
}

/// Gives the color that `line`, the node or one of its states, has for one paint to the paints that
/// the file has. An author does not know whether an icon fills or strokes, so a stroke for a file
/// that only fills is no wish for an outline: that takes a fill and a stroke color.
fn spread(line: &mut Props, file: Paints) -> Result<(), String> {
    let given = |color: Option<&Value>| color.filter(|color| !is_none(color)).cloned();
    let stroke = line.get("stroke").and_then(|stroke| stroke.get("color"));
    if let Some(color) = given(stroke) {
        if file.fills {
            line.insert("fill".into(), color);
        }
    } else if let Some(color) = given(line.get("fill")) {
        if file.strokes {
            if color.get("type").is_some() {
                return Err(
                    "The SVG strokes its lines, and a stroke takes one solid color, not a \
                     gradient: give a solid fill, or a stroke color beside the gradient"
                        .into(),
                );
            }
            let stroke = line.entry("stroke").or_insert_with(|| json!({}));
            if let Some(stroke) = stroke.as_object_mut() {
                stroke.insert("color".into(), color);
            }
            if !file.fills {
                line.remove("fill");
            }
        }
    }
    if !file.strokes {
        line.remove("stroke");
    }
    Ok(())
}

fn is_none(paint: &Value) -> bool {
    paint == "none"
}

/// Writes `path` and `fillRule`: path data alone where `paint` has nothing to say of the one part
/// there is, else a list of entries.
fn write_path(
    parts: &[Part],
    paint: impl Fn(&Shape) -> Props,
    line: &mut Props,
) -> Result<(), String> {
    let data: Vec<&str> = parts.iter().map(|part| part.shape.d.as_str()).collect();
    scan_node(&data).map_err(|e| match e.error {
        PathError::Parts(parts) => format!(
            "The SVG has {parts} shapes that overlap or differ in paint; a vector takes {MAX_PARTS}. \
             Simplify it, or import the picture as a PNG"
        ),
        error => error.to_string(),
    })?;
    let mut filled = parts
        .iter()
        .map(|part| &part.shape)
        .filter(|s| s.fill.is_some());
    let all_even_odd = filled.clone().next().is_some() && filled.all(|s| s.even_odd);
    if all_even_odd {
        line.insert("fillRule".into(), "evenodd".into());
    }
    let entries = parts.iter().map(|part| {
        let mut entry = paint(&part.shape);
        if part.shape.even_odd && !all_even_odd {
            entry.insert("fillRule".into(), "evenodd".into());
        }
        if part.shape.opacity < 1.0 {
            entry.insert("opacity".into(), number(part.shape.opacity));
        }
        entry.insert("d".into(), part.shape.d.as_str().into());
        entry
    });
    let mut entries: Vec<Props> = entries.collect();
    let path = match &mut entries[..] {
        [only] if only.len() == 1 => only.remove("d").unwrap_or_default(),
        _ => entries.into(),
    };
    line.insert("path".into(), path);
    Ok(())
}

/// The keys of `stroke` but its color that `under`, or the default, does not say already.
fn differing(stroke: &Stroke, under: Option<&Props>) -> Props {
    let dash = stroke.dash.map_or(json!([]), |dash| {
        dash.map(|v| number(short(v))).to_vec().into()
    });
    let keys = [
        ("width", number(stroke.width), json!(1)),
        ("cap", stroke.cap.into(), "round".into()),
        ("join", stroke.join.into(), "round".into()),
        ("dash", dash, json!([])),
    ];
    let differing = keys.into_iter().filter(|(key, value, default)| {
        value != under.and_then(|under| under.get(*key)).unwrap_or(default)
    });
    differing
        .map(|(key, value, _)| (key.to_owned(), value))
        .collect()
}

/// `value` with as many digits as layout keeps, which is an `f32`: products such as 0.7 × 0.1 have
/// more.
fn short(value: f64) -> f64 {
    (value as f32).to_string().parse().unwrap_or(value)
}

/// `value` as JSON, `24` and not `24.0`.
fn number(value: f64) -> Value {
    match value.fract() == 0.0 && value.abs() < 1e9 {
        true => json!(value as i64),
        false => json!(value),
    }
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod tests;
