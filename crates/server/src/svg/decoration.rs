//! Underlines and strike-throughs in SVG: the marks that the painter fills, as rects and paths. SVG
//! has `text-decoration`, but Chromium gives it the color of the text and skips ink unasked.
use super::markup::{color, num, paint};
use super::text::coordinate;
use super::Node;
use fagent_layout::TextLine;
use fagent_paint_vello::decoration::{extent, marks, scene_top, Mark};
use fagent_paint_vello::vello_common::kurbo::{PathEl, Point, Rect};
use std::fmt::Write;

/// The lines of `node` as the painter knows them, each with the place where its baseline begins.
fn lines(node: &Node) -> impl Iterator<Item = (TextLine, Point)> + '_ {
    node.lines.iter().map(|line| {
        let at = Point::new(node.bounds.x + line.x, node.bounds.y + line.y);
        let line = TextLine {
            text: String::new(),
            x: line.x as f32,
            y: line.y as f32,
            width: line.width as f32,
            ink_bounds: None,
            gaps: line.gaps.as_slice().into(),
        };
        (line, at)
    })
}

/// Everything the decorations of `node` may cover.
pub(super) fn area(node: &Node) -> Option<Rect> {
    let d = node.decoration.as_ref()?;
    let areas = lines(node).map(|(line, at)| extent(d, &line) + at.to_vec2());
    areas.reduce(|a, b| a.union(b))
}

/// One element for each solid piece, and one for all dots, dashes or waves of a line. `own` is the
/// color or paint of the text, for a decoration without a color.
pub(super) fn write(out: &mut String, node: &Node, own: &str, opacity: f64) {
    let Some(d) = &node.decoration else {
        return;
    };
    let own = d.color.as_deref().unwrap_or(own);
    let fill = color(own, opacity);
    for (line, at) in lines(node) {
        let marks = marks(d, &line, node.lines.len(), at.x, scene_top(d, at.y));
        let (mut pieces, mut waves, mut width) = (String::new(), String::new(), 0.0);
        for mark in &marks {
            match mark {
                Mark::Rect(r) if marks.len() <= 2 * line.gaps.len() + 2 => {
                    let _ = write!(
                        out,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{fill}/>",
                        coordinate(r.x0),
                        coordinate(r.y0),
                        coordinate(r.width()),
                        coordinate(r.height()),
                    );
                }
                Mark::Rect(r) => {
                    let [x, y, w, h] = [r.x0, r.y0, r.width(), r.height()].map(num);
                    let _ = write!(pieces, "M{x} {y}h{w}v{h}h-{w}z");
                }
                Mark::Dot {
                    center,
                    radius,
                    from,
                    to,
                } => {
                    let half = |x: f64| (radius.powi(2) - (x - center.x).powi(2)).max(0.0).sqrt();
                    let (left, right) = (half(*from), half(*to));
                    let [r, x0, x1] = [*radius, *from, *to].map(num);
                    let [a, b] = [center.y - left, center.y - right].map(num);
                    let [c, d] = [center.y + right, center.y + left].map(num);
                    let _ = write!(
                        pieces,
                        "M{x0} {a}A{r} {r} 0 0 1 {x1} {b}V{c}A{r} {r} 0 0 1 {x0} {d}z"
                    );
                }
                Mark::Wave { path, width: own } => {
                    width = *own;
                    path.iter().for_each(|el| piece(&mut waves, el));
                }
            }
        }
        if !pieces.is_empty() {
            let _ = write!(out, "<path d=\"{pieces}\"{fill}/>");
        }
        if let Some(stroke) = paint("stroke", own, opacity).filter(|_| !waves.is_empty()) {
            let width = num(width);
            let _ = write!(
                out,
                "<path d=\"{waves}\" fill=\"none\"{stroke} stroke-width=\"{width}\"/>"
            );
        }
    }
}

fn piece(out: &mut String, el: PathEl) {
    let mut to = |command: char, points: &[Point]| {
        out.push(command);
        for (i, p) in points.iter().enumerate() {
            let space = if i == 0 { "" } else { " " };
            let _ = write!(out, "{space}{} {}", num(p.x), num(p.y));
        }
    };
    match el {
        PathEl::MoveTo(p) => to('M', &[p]),
        PathEl::LineTo(p) => to('L', &[p]),
        PathEl::QuadTo(a, p) => to('Q', &[a, p]),
        PathEl::CurveTo(a, b, p) => to('C', &[a, b, p]),
        PathEl::ClosePath => out.push('z'),
    }
}
