//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins). Underline and
//! strike-through are rects, like the other painters. Shadows and an outline follow the glyphs.
mod wide;

use crate::contour::REACH;
use crate::outlines::Outlines;
use crate::paint::{Images, Parsed};
use crate::painter::{GlyphRun, Painter};
use crate::prepared::Cached;
use crate::resources::Font;
use crate::shadow::{self, How};
use crate::{color, geometry};
use fagent_layout::{Paint, SceneNode, Shadow, TextLine};
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect, Vec2};
use vello_common::peniko::{Color, Compose};

/// What was drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drawn {
    pub glyphs: usize,
    pub layers: usize,
}

pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    font: &mut Font,
    images: &Images,
    alpha: f32,
    camera: Affine,
) -> Drawn {
    if n.text_stroke.is_none() && matches!(n.fill, Paint::Solid(_)) {
        let glyphs = plain(p, n, c.fill, font, alpha, camera);
        return Drawn { glyphs, layers: 0 };
    }
    let Some(glyphs) = Glyphs::new(n, font, camera) else {
        return Drawn::default();
    };
    let ink = |paint| Ink {
        paint,
        over: geometry::rect(&n.bounds),
        alpha,
        images,
    };
    let fill = ink(c.fill());
    let line = c.text().0.filter(Parsed::is_visible).map(ink);
    let align = n.text_stroke.as_ref().map(|s| s.align.as_str());
    let mut layers = 0;
    match line.zip(align) {
        None => layers += glyphs.fill(p, &fill),
        Some((line, "outside")) if fill.hides() => {
            layers += glyphs.line(p, &line);
            layers += glyphs.fill(p, &fill);
        }
        Some((line, "outside")) => {
            // What is seen through the glyphs is not the line under them. The two parts of a
            // pixel at the edge add up.
            p.push_opacity_layer(1.0);
            layers += glyphs.line(p, &line);
            p.push_blend_layer(Compose::DestOut.into(), 1.0);
            glyphs.solid(p, &glyphs.fills, Color::BLACK);
            p.pop_layer();
            p.push_blend_layer(Compose::Plus.into(), 1.0);
            layers += glyphs.fill(p, &fill);
            p.pop_layer();
            p.pop_layer();
            layers += 3;
        }
        Some((line, align)) => {
            layers += glyphs.fill(p, &fill);
            layers += match align {
                "center" => glyphs.line(p, &line),
                _ => glyphs.line_inside(p, &line),
            };
        }
    }
    if n.decoration.is_some() {
        layers += fill.paint(p, |p, _| rules(n).for_each(|rule| p.fill_rect(&rule)));
    }
    let glyphs = glyphs.fills.iter().map(|line| line.0.len()).sum();
    Drawn { glyphs, layers }
}

/// A paint, placed in the box of its text.
struct Ink<'a> {
    paint: Parsed<'a>,
    over: Rect,
    alpha: f32,
    images: &'a Images,
}

impl Ink<'_> {
    /// Calls `fill` as [`crate::paint::Brushes::paint`] does.
    fn paint<P: Painter>(&self, p: &mut P, fill: impl FnMut(&mut P, Affine)) -> usize {
        let brushes = self.paint.brushes(self.over, self.alpha, self.images);
        brushes.paint(p, fill)
    }

    /// Whether nothing shows through it.
    fn hides(&self) -> bool {
        self.paint.strength().0 >= 1.0 && self.alpha >= 1.0
    }
}

/// Text in one color without an outline: most of it. `fill` is that color.
fn plain<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    alpha: f32,
    camera: Affine,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha) else {
        return 0;
    };
    let Some(size) = font.size(n.font_size) else {
        return 0;
    };
    p.set_paint(c.into());
    let mut drawn = 0;
    for l in &n.lines {
        let (lx, ly) = origin(n, l);
        if let Some(run) = font.run(&l.text, n.font_size, n.letter_spacing) {
            let line = GlyphRun {
                font: &font.data,
                size: n.font_size,
                coords: &size.coords,
                transform: camera * Affine::translate((lx, ly)),
                glyphs: &run.glyphs,
            };
            if p.fill_glyphs(&line) {
                drawn += run.glyphs.len();
            } else {
                let outlines = font.outlines(&run, n.font_size);
                p.fill_outlines(outlines, camera, (lx, ly), size.scale);
                drawn += outlines.len();
            }
        }
        if let Some(rule) = rule(n, l) {
            p.set_transform(camera);
            p.fill_rect(&rule);
        }
    }
    p.set_transform(camera);
    drawn
}

/// Where the baseline of a line begins, scene px.
fn origin(n: &SceneNode, l: &TextLine) -> (f64, f64) {
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    (bx + f64::from(l.x), by + f64::from(l.y))
}

/// The underline or strike-through of a line.
fn rule(n: &SceneNode, l: &TextLine) -> Option<Rect> {
    let d = n.decoration.as_ref()?;
    let (lx, ly) = origin(n, l);
    // JS Math.round ties toward +infinity, as in the Canvas2D painter.
    let y = (ly + f64::from(d.offset) + 0.5).floor();
    let (width, thickness) = (f64::from(l.width), f64::from(d.thickness));
    Some(Rect::new(lx, y, lx + width, y + thickness))
}

fn rules(n: &SceneNode) -> impl Iterator<Item = Rect> + '_ {
    n.lines.iter().filter_map(|l| rule(n, l))
}

/// Outlines and the origin of their line.
type Line = (Arc<Outlines>, (f64, f64));

/// The glyphs of a text, and what the line around them covers.
struct Glyphs {
    camera: Affine,
    /// CSS px per font unit.
    scale: f64,
    fills: Vec<Line>,
    lines: Vec<Line>,
}

/// How wide the line along the outlines is: one inside or outside loses its other half.
fn line_width(n: &SceneNode) -> f32 {
    let stroke = n.text_stroke.as_ref();
    stroke.map_or(0.0, |s| match s.align.as_str() {
        "center" => s.width,
        _ => 2.0 * s.width,
    })
}

impl Glyphs {
    fn new(n: &SceneNode, font: &mut Font, camera: Affine) -> Option<Self> {
        let scale = font.size(n.font_size)?.scale;
        let width = line_width(n);
        let (mut fills, mut lines) = (Vec::new(), Vec::new());
        for l in &n.lines {
            let Some(run) = font.run(&l.text, n.font_size, n.letter_spacing) else {
                continue;
            };
            let at = origin(n, l);
            fills.push((font.outlines(&run, n.font_size).clone(), at));
            if width > 0.0 {
                lines.push((font.stroked(&run, n.font_size, width)?, at));
            }
        }
        Some(Self {
            camera,
            scale,
            fills,
            lines,
        })
    }

    /// The glyphs. Returns the number of layers pushed, as everything here.
    fn fill<P: Painter>(&self, p: &mut P, ink: &Ink<'_>) -> usize {
        ink.paint(p, |p, _| self.outlines(p, &self.fills, ink))
    }

    /// Fills `lines` with the paint that is set, that of `ink`.
    fn outlines<P: Painter>(&self, p: &mut P, lines: &[Line], ink: &Ink<'_>) {
        for (outlines, origin) in lines {
            match ink.paint.paint {
                Paint::Solid(_) => p.fill_outlines(outlines, self.camera, *origin, self.scale),
                _ => p.fill_outlines_as_one(outlines, self.camera, *origin, self.scale),
            }
        }
        p.set_transform(self.camera);
    }

    /// The line around the glyphs. Where those of two glyphs meet it is one: only of a color that
    /// lets nothing through they can lie on one another.
    fn line<P: Painter>(&self, p: &mut P, ink: &Ink<'_>) -> usize {
        if ink.hides() && matches!(ink.paint.paint, Paint::Solid(_)) {
            return ink.paint(p, |p, _| self.outlines(p, &self.lines, ink));
        }
        let mut all = BezPath::new();
        for (outlines, origin) in &self.lines {
            all.extend(outlines.joined(*origin, self.scale));
        }
        ink.paint(p, |p, _| p.fill_path(&all))
    }

    /// The part of the line within each glyph, not within its neighbors.
    fn line_inside<P: Painter>(&self, p: &mut P, ink: &Ink<'_>) -> usize {
        ink.paint(p, |p, at| {
            for ((fills, origin), (lines, _)) in self.fills.iter().zip(&self.lines) {
                for (glyph, line) in fills.iter().zip(lines.iter()) {
                    let place = Affine::translate(*origin)
                        * Affine::translate((f64::from(glyph.x), f64::from(glyph.y)))
                        * Affine::scale_non_uniform(self.scale, -self.scale);
                    p.set_transform(self.camera * place);
                    p.set_paint_transform(place.inverse() * at);
                    p.push_clip_path(&glyph.path);
                    p.fill_path(&line.path);
                    p.pop_clip();
                }
            }
            p.set_transform(self.camera);
        })
    }

    /// `lines` in one color. The transform is the camera's afterwards.
    fn solid<P: Painter>(&self, p: &mut P, lines: &[Line], color: Color) {
        p.set_paint(color.into());
        for (outlines, origin) in lines {
            p.fill_outlines(outlines, self.camera, *origin, self.scale);
        }
        p.set_transform(self.camera);
    }

    /// Everything that casts a shadow, in one color: the glyphs, the line around them and `rules`.
    fn shape<P: Painter>(&self, p: &mut P, rules: &[Rect], color: Color) {
        self.solid(p, &self.fills, color);
        self.solid(p, &self.lines, color);
        rules.iter().for_each(|rule| p.fill_rect(rule));
    }
}

/// Paints `n`'s shadows, the first on top. Returns the number of layers pushed.
///
/// Like CSS `text-shadow` they are as strong as their color, whatever the fill lets through, and are
/// there under the glyphs too. `view` is all that is seen, in scene px.
pub(crate) fn shadows<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    font: &mut Font,
    alpha: f32,
    how: How,
    view: Option<Rect>,
) -> usize {
    let mut glyphs = None;
    let mut layers = 0;
    for (s, color) in n.text_shadow.iter().zip(c.text().1).rev() {
        let Some(color) = color::solid_color(*color, alpha) else {
            continue;
        };
        if glyphs.is_none() {
            glyphs = Glyphs::new(n, font, how.camera);
            // A line inside covers nothing that the glyphs do not.
            if let Some(glyphs) = glyphs.as_mut().filter(|_| reach(n) == 0.0) {
                glyphs.lines.clear();
            }
        }
        let Some(glyphs) = &mut glyphs else {
            return layers;
        };
        let rules: Vec<Rect> = rules(n).collect();
        let moved = Vec2::new(f64::from(s.x), f64::from(s.y));
        let (opaque, strength) = (color.with_alpha(1.0), color::alpha(color));
        glyphs.camera = how.camera * Affine::translate(moved);
        let (widest, scale) = how.widest;
        if shadow::is_too_wide(s, scale, widest) {
            glyphs.camera = how.camera;
            wide::paint(p, glyphs, &rules, moved, shadow::std_dev(s), color, view);
            continue;
        }
        // Its parts are one, however they overlap.
        let parts = usize::from(!glyphs.lines.is_empty()) + usize::from(!rules.is_empty());
        match shadow::std_dev(s) {
            sigma if sigma > 0.0 => {
                p.set_transform(how.camera);
                p.push_faint_filter_layer(shadow::blur(sigma), strength);
                glyphs.shape(p, &rules, opaque);
                p.pop_layer();
                layers += 1;
            }
            _ if parts > 0 && strength < 1.0 => {
                p.push_opacity_layer(strength);
                glyphs.shape(p, &rules, opaque);
                p.pop_layer();
                layers += 1;
            }
            _ => glyphs.shape(p, &rules, color),
        }
    }
    p.set_transform(how.camera);
    layers
}

/// How far the line around the glyphs of `n` may reach out of them.
pub(crate) fn reach(n: &SceneNode) -> f64 {
    let stroke = n.text_stroke.as_ref().filter(|s| s.align != "inside");
    stroke.map_or(0.0, |_| f64::from(line_width(n)) / 2.0 * REACH)
}

/// Everything the shadows of `n` cover, when `ink` is what casts them.
pub(crate) fn shadowed(n: &SceneNode, ink: Rect) -> Rect {
    let areas = n.text_shadow.iter().map(|s| shadow_area(s, ink));
    areas.reduce(|a, b| a.union(b)).unwrap_or(ink)
}

fn shadow_area(s: &Shadow, ink: Rect) -> Rect {
    let reach = 3.0 * shadow::std_dev(s) + 1.0;
    (ink + Vec2::new(f64::from(s.x), f64::from(s.y))).inflate(reach, reach)
}

/// Everything [`paint`] covers, scene px.
pub(crate) fn extent(n: &SceneNode, font: &mut Font) -> Rect {
    let lines = n.lines.iter().filter_map(|l| {
        let at = origin(n, l);
        let ink = font.ink(&l.text, n.font_size, n.letter_spacing);
        let rule = n.decoration.as_ref().map(|d| {
            // `paint` rounds the offset by half a px at most.
            let y = f64::from(d.offset) - 1.0;
            Rect::new(0.0, y, f64::from(l.width), y + f64::from(d.thickness) + 2.0)
        });
        let both = ink.into_iter().chain(rule).reduce(|a, b| a.union(b))?;
        Some(both + Vec2::from(at))
    });
    let bounds = geometry::rect(&n.bounds);
    let none = Rect::from_origin_size(bounds.origin(), (0.0, 0.0));
    let reach = reach(n);
    let all = lines.reduce(|a, b| a.union(b));
    all.map_or(none, |all| all.inflate(reach, reach))
}

/// One color for the glyphs: that of the fill, or of the line around them when they are hollow.
pub(crate) fn mean(c: Cached<'_>) -> Option<Color> {
    let own = c.fill().mean();
    let shows = |c: &Color| color::alpha(*c) > 0.0;
    let line = || c.text().0.as_ref().and_then(Parsed::mean);
    own.filter(shows).or_else(line).or(own)
}

/// Level-of-detail stand-in for text too small to read: one bar per line over the
/// x-height band, at 40% of the text alpha. Returns the number of lines drawn.
pub(crate) fn greek<P: Painter>(p: &mut P, n: &SceneNode, c: Cached<'_>, alpha: f32) -> usize {
    let Some(c) = color::solid_color(mean(c), alpha * 0.4) else {
        return 0;
    };
    p.set_paint(c.into());
    let (bx, by, size) = (
        f64::from(n.bounds.x),
        f64::from(n.bounds.y),
        f64::from(n.font_size),
    );
    for l in &n.lines {
        let (x, baseline) = (bx + f64::from(l.x), by + f64::from(l.y));
        p.fill_rect(&Rect::new(
            x,
            baseline - 0.55 * size,
            x + f64::from(l.width),
            baseline,
        ));
    }
    n.lines.len()
}
