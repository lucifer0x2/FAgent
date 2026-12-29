//! Underlines and strike-throughs: what they cover, for all that paints it, casts it as a shadow or
//! writes it to a file. Styles look as in Chromium: the numbers of a wave are in `fagent_layout`,
//! those of dots and dashes here.
use crate::color;
use crate::painter::Painter;
use crate::text::{baseline, Drawing, Placement};
use fagent_layout::{DecorationStyle, SceneDecoration, SceneNode, TextLine};
use std::borrow::Cow;
use vello_common::kurbo::{
    self, Affine, Arc, BezPath, Cap, CubicBez, ParamCurve, Point, Rect, Shape, Stroke, StrokeOpts,
    Vec2,
};
use vello_common::peniko::Color;

/// Beyond this many dots, dashes or waves a line is solid: nobody counts them, and each costs time.
const MOST: f64 = 4096.0;

/// A piece of a line, in px.
#[derive(Clone, Debug)]
pub enum Mark {
    Rect(Rect),
    /// What is left of a round dot between two x.
    Dot {
        center: Point,
        radius: f64,
        from: f64,
        to: f64,
    },
    /// A line `width` px wide along a path, with butt ends.
    Wave {
        path: BezPath,
        width: f64,
    },
}

impl Mark {
    /// What it covers.
    pub fn outline(&self) -> Cow<'_, BezPath> {
        Cow::Owned(match self {
            Self::Rect(rect) => rect.to_path(0.0),
            Self::Dot {
                center,
                radius,
                from,
                to,
            } => dot(*center, *radius, *from, *to),
            Self::Wave { path, width } => {
                let style = Stroke::new(*width).with_caps(Cap::Butt);
                kurbo::stroke(path, &style, &StrokeOpts::default(), fine(*width))
            }
        })
    }

    fn fill<P: Painter>(&self, p: &mut P) {
        match self {
            Self::Rect(rect) => p.fill_rect(rect),
            _ => p.fill_path(&self.outline()),
        }
    }
}

/// How far a curve may be off in something `size` px large, for any zoom.
fn fine(size: f64) -> f64 {
    size / 500.0
}

fn dot(center: Point, radius: f64, from: f64, to: f64) -> BezPath {
    // Where the two cuts meet the circle, as angles from the right.
    let angle = |x: f64| ((x - center.x) / radius).clamp(-1.0, 1.0).acos();
    let (left, right) = (angle(from), angle(to));
    let arc = |start: f64, sweep: f64| Arc::new(center, (radius, radius), start, sweep, 0.0);
    // y points down: over the top from left to right, and back below.
    let mut path = BezPath::new();
    for half in [arc(-left, left - right), arc(right, left - right)] {
        let curves = half.to_path(fine(radius)).into_iter();
        for el in curves {
            match el {
                kurbo::PathEl::MoveTo(p) if !path.is_empty() => path.line_to(p),
                el => path.push(el),
            }
        }
    }
    path.close_path();
    path
}

/// Where the scene has the top of a line whose baseline is at `y`: at a whole px.
pub fn scene_top(d: &SceneDecoration, y: f64) -> f64 {
    Placement::SCENE.rule(y, d.offset.into())
}

/// What the decoration of `line` covers, which begins at `x0` and has its `top` there.
pub fn marks(d: &SceneDecoration, line: &TextLine, x0: f64, top: f64) -> Vec<Mark> {
    let (width, thickness) = (f64::from(line.width), f64::from(d.thickness));
    let spans = spans(line, width);
    let rect = |top: f64, (from, to): (f64, f64)| {
        Mark::Rect(Rect::new(x0 + from, top, x0 + to, top + thickness))
    };
    let solid = |top: f64| spans.iter().map(move |span| rect(top, *span));
    let pieces = |starts: Vec<f64>, on: f64| {
        let shown = starts.into_iter().flat_map(|x| cut(&spans, x, x + on));
        shown.map(|span| rect(top, span)).collect()
    };
    let dashes = |on: f64, off: f64| match width <= 2.0 * on {
        // No room for a gap.
        true => solid(top).collect(),
        false => pieces(spread(width, on, off), on),
    };
    let Some(style) = d.style else {
        return solid(top).collect();
    };
    if width > MOST * 2.0 * thickness && style != DecorationStyle::Double {
        return solid(top).collect();
    }
    match style {
        DecorationStyle::Solid => solid(top).collect(),
        DecorationStyle::Double => {
            let second = top + f64::from(d.second());
            solid(top).chain(solid(second)).collect()
        }
        DecorationStyle::Dashed if thickness < 3.0 => dashes(3.0 * thickness, 2.0 * thickness),
        DecorationStyle::Dashed => dashes(2.0 * thickness, thickness),
        // Small dots are square, and the last one is cut where the line ends.
        DecorationStyle::Dotted if thickness <= 3.0 => {
            let count = (width / (2.0 * thickness)).ceil() as usize;
            let starts = (0..count).map(|i| 2.0 * thickness * i as f64);
            pieces(starts.collect(), thickness)
        }
        DecorationStyle::Dotted => {
            let dots = spread(width, thickness, thickness).into_iter();
            let shown = dots.flat_map(|x| {
                let center = Point::new(x0 + x + thickness / 2.0, top + thickness / 2.0);
                cut(&spans, x, x + thickness).map(move |(from, to)| Mark::Dot {
                    center,
                    radius: thickness / 2.0,
                    from: x0 + from,
                    to: x0 + to,
                })
            });
            shown.collect()
        }
        DecorationStyle::Wavy => {
            let wave = d.wave();
            let place = Affine::translate((x0, top + f64::from(wave.middle)));
            let (step, rise) = (f64::from(wave.step), f64::from(wave.rise));
            let waves = spans.iter().map(|(from, to)| Mark::Wave {
                path: place * waves(step, rise, *from, *to),
                width: thickness,
            });
            waves.collect()
        }
    }
}

/// What is left of a line `width` px long between the gaps for ink.
fn spans(line: &TextLine, width: f64) -> Vec<(f64, f64)> {
    let mut from = 0.0;
    let mut spans = Vec::with_capacity(line.gaps.len() + 1);
    for [start, end] in &line.gaps {
        spans.push((from, f64::from(*start)));
        from = f64::from(*end);
    }
    spans.push((from, width));
    spans.retain(|(from, to)| from < to);
    spans
}

/// The parts of `from..to` in `spans`.
fn cut(spans: &[(f64, f64)], from: f64, to: f64) -> impl Iterator<Item = (f64, f64)> + '_ {
    let first = spans.partition_point(|span| span.1 <= from);
    let parts = spans[first..]
        .iter()
        .map(move |s| (s.0.max(from), s.1.min(to)));
    parts.take_while(|(from, to)| from < to)
}

/// Where dashes of `on` px begin in a line of `length`: at both of its ends, with gaps between them as
/// near to `off` as that allows. One that has no room for two has one.
fn spread(length: f64, on: f64, off: f64) -> Vec<f64> {
    if length < 2.0 * on {
        return vec![0.0];
    }
    let gap = |dashes: f64| (length - dashes * on) / (dashes - 1.0);
    let fewer = ((length + off) / (on + off)).floor().max(2.0);
    let more = fewer + 1.0;
    let wider = gap(more) <= 0.0 || (gap(fewer) - off).abs() < (gap(more) - off).abs();
    let dashes = if wider { fewer } else { more };
    let step = on + gap(dashes);
    (0..dashes as usize).map(|i| i as f64 * step).collect()
}

/// The middle line of the waves that begin at 0, between two x.
fn waves(step: f64, rise: f64, from: f64, to: f64) -> BezPath {
    let period = 2.0 * step;
    let mut path = BezPath::new();
    let first = (from / period).floor();
    let mut x = first * period;
    while x < to {
        let point = |dx: f64, y: f64| Point::new(x + dx, y);
        let whole = CubicBez::new(
            point(0.0, 0.0),
            point(step, rise),
            point(step, -rise),
            point(period, 0.0),
        );
        let at = |wanted: f64| reached(wanted, x, step);
        let piece = whole.subsegment(at(from)..at(to));
        if path.is_empty() {
            path.move_to(piece.p0);
        }
        path.curve_to(piece.p1, piece.p2, piece.p3);
        x += period;
    }
    path
}

/// How far along the wave that begins at `start` the x `wanted` is, 0..=1.
fn reached(wanted: f64, start: f64, step: f64) -> f64 {
    let wanted = (wanted - start) / step;
    if wanted <= 0.0 {
        return 0.0;
    }
    if wanted >= 2.0 {
        return 1.0;
    }
    // It never turns back: x(t) = 3t(1 − t) + 2t³ steps.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let t = (low + high) / 2.0;
        match 3.0 * t * (1.0 - t) + 2.0 * t * t * t < wanted {
            true => low = t,
            false => high = t,
        }
    }
    (low + high) / 2.0
}

/// Everything the decoration of a line may cover, from where its baseline begins.
pub fn extent(d: &SceneDecoration, line: &TextLine) -> Rect {
    let (top, bottom) = d.covers();
    let y = |y: f32| f64::from(d.offset) + f64::from(y);
    // The ends of a wave are cut across it, and `marks` rounds the offset by half a px at most.
    let side = match d.style {
        Some(DecorationStyle::Wavy) => f64::from(d.thickness) / 2.0,
        _ => 0.0,
    };
    let width = f64::from(line.width);
    Rect::new(-side, y(top) - 1.0, width + side, y(bottom) + 1.0)
}

/// Of one line of `n`, scene px. It moves with the glyphs.
pub(crate) fn of_line(n: &SceneNode, line: &TextLine, placement: Placement) -> Vec<Mark> {
    let (x, y) = baseline(n, line);
    let decoration = n.decoration.as_deref();
    decoration.map_or(Vec::new(), |d| {
        marks(d, line, x, placement.rule(y, d.offset.into()))
    })
}

/// Of all lines of `n`.
pub(crate) fn of_node(n: &SceneNode, placement: Placement) -> impl Iterator<Item = Mark> + '_ {
    n.lines
        .iter()
        .flat_map(move |line| of_line(n, line, placement))
}

/// Everything the decorations of `n` may cover, scene px.
pub(crate) fn area(n: &SceneNode) -> Option<Rect> {
    let d = n.decoration.as_deref()?;
    let lines = n
        .lines
        .iter()
        .map(|line| extent(d, line) + Vec2::from(baseline(n, line)));
    lines.reduce(|a, b| a.union(b))
}

/// The color that a decoration has of its own, when it is not painted like the text.
pub(crate) fn own_color(n: &SceneNode) -> Option<Color> {
    let own = n.decoration.as_deref()?.color.as_deref()?;
    Some(color::parse(own).unwrap_or(Color::TRANSPARENT))
}

/// Whether it is painted like the text, and with it.
pub(crate) fn is_like_text(n: &SceneNode) -> bool {
    n.decoration.as_deref().is_some_and(|d| d.color.is_none())
}

/// Fills `marks` with the paint that is set.
pub(crate) fn fill<P: Painter>(p: &mut P, marks: impl IntoIterator<Item = Mark>) {
    marks.into_iter().for_each(|mark| mark.fill(p));
}

/// Paints a decoration with a color of its own that is, as in CSS, `under` or over the glyphs.
pub(crate) fn paint_own<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    placement: Placement,
    under: bool,
    drawing: Drawing<'_>,
) {
    let is_under = |d: &SceneDecoration| d.line == "underline";
    if n.decoration.as_deref().map(is_under) != Some(under) {
        return;
    }
    if let Some(color) = color::solid_color(own_color(n), drawing.alpha) {
        p.set_transform(drawing.camera);
        p.set_paint(color.into());
        fill(p, of_node(n, placement));
    }
}

#[cfg(test)]
#[path = "decoration_tests.rs"]
mod tests;
