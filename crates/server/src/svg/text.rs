//! SVG text adapter: use cached line origins, tracking and decoration geometry.
use super::markup::{apart, attr, color, num, opaque, paint};
use super::{decoration, Bounds, Node, Writer};
use crate::error::{ApiError, Result};
use fagent_layout::{Paint, Tags, TextStroke};
use serde::Deserialize;
use std::fmt::Write;

// Scene text uses a 1/64px grid: six decimals preserve every cached origin.
pub(super) fn coordinate(value: f64) -> String {
    let fixed = format!("{value:.6}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".into()
    } else {
        trimmed.into()
    }
}

/// Whether a text node's own elements can cover a pixel twice, so node opacity must wrap them
/// in one `<g opacity>` (see `renderer/text-overlap.ts`). One `<text>` with `opacity` already
/// composites its glyphs once, so tracking needs no group here; a decoration `<rect>` across
/// glyphs, an outline, or separate line `<text>` elements whose ink rectangles (plus one unit of
/// antialiasing) meet, do. A line without ink bounds counts as overlapping.
pub(super) fn self_overlaps(node: &Node) -> bool {
    if node.kind != "text" || node.lines.is_empty() {
        return false;
    }
    if node.decoration.is_some() || node.text_stroke.is_some() {
        return true;
    }
    if node.lines.len() == 1 {
        return false;
    }
    let mut bottom = f64::NEG_INFINITY;
    for line in &node.lines {
        let Some(ink) = line.ink_bounds else {
            return true;
        };
        let top = line.y + ink.y;
        if top < bottom + 1.0 {
            return true;
        }
        bottom = bottom.max(top + ink.height);
    }
    false
}

/// Everything glyphs and the line around them may cover: a paint shows nothing beyond it.
fn area(node: &Node) -> Bounds {
    let size = node.font_size;
    let width = node.text_stroke.as_ref().map_or(0.0, |s| s.width.into());
    // Corners are mitered to four times the width.
    let more = size + 4.0 * width;
    let (mut x0, mut y0) = (node.bounds.x, node.bounds.y);
    let (mut x1, mut y1) = (x0 + node.bounds.width, y0 + node.bounds.height);
    if let Some(area) = decoration::area(node) {
        (x0, y0) = (x0.min(area.x0), y0.min(area.y0));
        (x1, y1) = (x1.max(area.x1), y1.max(area.y1));
    }
    for line in &node.lines {
        let (x, y) = (node.bounds.x + line.x, node.bounds.y + line.y);
        (x0, y0) = (x0.min(x - more), y0.min(y - more - size));
        (x1, y1) = (x1.max(x + line.width + more), y1.max(y + more));
    }
    Bounds {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

/// Whether nothing shows through `fill`.
fn hides(fill: &Paint) -> bool {
    match fill {
        Paint::Solid(color) => opaque(color),
        Paint::Gradient(gradient) => gradient.stops().iter().all(|(_, color)| opaque(color)),
        Paint::Image(_) => false,
    }
}

impl Writer<'_> {
    pub(super) fn text(&mut self, out: &mut String, node: &Node, opacity: f64) -> Result<()> {
        if node.lines.is_empty() {
            return Ok(());
        }
        self.has_text = true;
        let invalid = |_| ApiError::new("SCENE_INVALID", "Scene cannot be converted to SVG");
        let fill = Paint::deserialize(&node.fill).map_err(invalid)?;
        let (bounds, area) = (node.bounds, area(node));
        let paint = self.fill(out, &fill, bounds, area, None)?;
        let paint = paint.as_deref().unwrap_or("transparent");
        let own = color(paint, opacity);
        let font = self.font(node);
        let stroke = match &node.text_stroke {
            Some(stroke) => self
                .fill(out, &stroke.paint, bounds, area, None)?
                .zip(Some(stroke)),
            None => None,
        };
        // As in CSS, an underline is behind the glyphs where that shows.
        let decoration = node.decoration.as_ref();
        let under = decoration.is_some_and(|d| d.color.is_some() && d.line == "underline");
        if under {
            decoration::write(out, node, paint, opacity);
        }
        match stroke {
            Some((line, stroke)) => {
                self.outlined(out, node, &font, &own, (&line, stroke), hides(&fill));
            }
            None => glyphs(out, node, &font, &own),
        }
        if !under {
            decoration::write(out, node, paint, opacity);
        }
        Ok(())
    }

    fn font(&self, node: &Node) -> String {
        let font = node.font_id.as_deref().and_then(|id| self.fonts.get(id));
        let mut style = String::new();
        if let Some(font) = font {
            let family: String = font
                .family
                .chars()
                .filter(|c| !"'\"\\<>&".contains(*c))
                .collect();
            let family = attr(&family);
            let _ = write!(
                style,
                " font-family=\"'{family}'\" font-weight=\"{}\"",
                attr(&font.weight.to_string())
            );
            if font.style != "normal" {
                let _ = write!(style, " font-style=\"{}\"", attr(&font.style));
            }
        } else {
            style.push_str(" font-family=\"sans-serif\"");
        }
        let _ = write!(
            style,
            " font-size=\"{}\" letter-spacing=\"{}\" style=\"white-space:pre;font-kerning:normal{}{}\"",
            num(node.font_size),
            num(node.letter_spacing),
            settings("font-feature-settings", &node.font_features),
            settings("font-variation-settings", &node.font_variations),
        );
        style
    }

    /// Glyphs filled with `own`, and `line`, a color or a paint of this file, along them. SVG centers
    /// a stroke and has mitered corners as the renderer does.
    fn outlined(
        &mut self,
        out: &mut String,
        node: &Node,
        font: &str,
        own: &str,
        (line, stroke): (&str, &TextStroke),
        hides: bool,
    ) {
        // Its alpha counts once where the lines of glyphs overlap.
        let (line, alpha) = apart(line);
        let Some(line) = paint("stroke", &line, 1.0).filter(|_| alpha > 0.0) else {
            return glyphs(out, node, font, own);
        };
        let width = match stroke.align.as_str() {
            "center" => 1.0,
            _ => 2.0,
        } * f64::from(stroke.width);
        let line = format!("{line} stroke-width=\"{}\"", num(width));
        let lines = |out: &mut String| {
            if alpha < 1.0 {
                let _ = write!(out, "<g opacity=\"{}\">", num(alpha));
            }
            glyphs(out, node, font, &format!(" fill=\"none\"{line}"));
            if alpha < 1.0 {
                out.push_str("</g>");
            }
        };
        let one = node.lines.len() == 1 && alpha >= 1.0;
        match stroke.align.as_str() {
            "center" if one => glyphs(out, node, font, &format!("{own}{line}")),
            "center" => {
                glyphs(out, node, font, own);
                lines(out);
            }
            "inside" => {
                glyphs(out, node, font, own);
                let id = self.id("clip");
                let _ = write!(out, "<clipPath id=\"{id}\">");
                glyphs(out, node, font, "");
                let _ = write!(out, "</clipPath><g clip-path=\"url(#{id})\">");
                lines(out);
                out.push_str("</g>");
            }
            _ if hides && one => {
                let under = " paint-order=\"stroke\"";
                glyphs(out, node, font, &format!("{own}{line}{under}"));
            }
            _ if hides => {
                lines(out);
                glyphs(out, node, font, own);
            }
            _ => {
                // What is seen through the glyphs is not the line under them, and the two parts of
                // a pixel at the edge add up.
                let id = self.id("mask");
                let [x, y, w, h] = {
                    let area = area(node);
                    [area.x, area.y, area.width, area.height].map(num)
                };
                let _ = write!(
                    out,
                    "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>"
                );
                glyphs(out, node, font, " fill=\"#000\"");
                let _ = write!(
                    out,
                    "</mask><g style=\"isolation:isolate\"><g mask=\"url(#{id})\">"
                );
                lines(out);
                out.push_str("</g><g style=\"mix-blend-mode:plus-lighter\">");
                glyphs(out, node, font, own);
                out.push_str("</g></g>");
            }
        }
    }
}

/// A CSS property of a list of tags with a number each; nothing without any.
fn settings<T: std::fmt::Display>(property: &str, tags: &Tags<T>) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let one = |(tag, value): (&String, &T)| {
        let tag = tag.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{tag}' {value}")
    };
    let all: Vec<String> = tags.iter().map(one).collect();
    attr(&format!(";{property}:{}", all.join(",")))
}

/// One `<text>` per line, with the attributes of its `font` and of its `look`.
fn glyphs(out: &mut String, node: &Node, font: &str, look: &str) {
    for line in &node.lines {
        let _ = write!(
            out,
            "<text x=\"{}\" y=\"{}\"{font}{look} xml:space=\"preserve\">{}</text>",
            coordinate(node.bounds.x + line.x),
            coordinate(node.bounds.y + line.y),
            attr(&line.text)
        );
    }
}
