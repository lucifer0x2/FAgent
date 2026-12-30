//! SVG text adapter: use cached line origins, tracking and decoration geometry.
use super::markup::{apart, attr, color, num, opaque, paint};
use super::{invalid, paint::over_stroke, Bounds, Node, Writer};
use crate::error::Result;
use fagent_layout::{Paint, TextStroke};
use serde::Deserialize;
use std::fmt::Write;

// Scene text uses a 1/64px grid: six decimals preserve every cached origin.
fn coordinate(value: f64) -> String {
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
        Paint::Image(_) | Paint::Made(_) => false,
    }
}

impl Writer<'_> {
    pub(super) fn text(&mut self, out: &mut String, node: &Node, opacity: f64) -> Result<()> {
        if node.lines.is_empty() {
            return Ok(());
        }
        self.has_text = true;
        let fill = Paint::deserialize(&node.fill).map_err(invalid)?;
        let (bounds, area) = (node.bounds, area(node));
        let own = self.fill(out, &fill, bounds, area, None)?;
        let own = color(own.as_deref().unwrap_or("transparent"), opacity);
        let font = self.font(node);
        let stroke = match &node.text_stroke {
            Some(stroke) => {
                let over = over_stroke(&stroke.paint, bounds, stroke.reach());
                let line = self.fill(out, &stroke.paint, over, area, None)?;
                line.zip(Some(stroke))
            }
            None => None,
        };
        match stroke {
            Some((line, stroke)) => {
                self.outlined(out, node, &font, &own, (&line, stroke), hides(&fill));
            }
            None => glyphs(out, node, &font, &own),
        }
        if let Some(d) = &node.decoration {
            for line in &node.lines {
                let _ = write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{own}/>",
                    coordinate(bounds.x + line.x),
                    coordinate((bounds.y + line.y + d.offset).round()),
                    coordinate(line.width),
                    coordinate(d.thickness),
                );
            }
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
            " font-size=\"{}\" letter-spacing=\"{}\" style=\"white-space:pre;font-kerning:normal\"",
            num(node.font_size),
            num(node.letter_spacing),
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
                let mut shape = String::from(">");
                glyphs(&mut shape, node, font, "");
                let id = self.define(out, "clip", "clipPath", &shape);
                let _ = write!(out, "<g clip-path=\"url(#{id})\">");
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
                let [x, y, w, h] = {
                    let area = area(node);
                    [area.x, area.y, area.width, area.height].map(num)
                };
                let mut around = format!(
                    " maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>"
                );
                glyphs(&mut around, node, font, " fill=\"#000\"");
                let id = self.define(out, "mask", "mask", &around);
                let _ = write!(
                    out,
                    "<g style=\"isolation:isolate\"><g mask=\"url(#{id})\">"
                );
                lines(out);
                out.push_str("</g><g style=\"mix-blend-mode:plus-lighter\">");
                glyphs(out, node, font, own);
                out.push_str("</g></g>");
            }
        }
    }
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
