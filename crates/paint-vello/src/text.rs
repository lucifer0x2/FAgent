//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins). Underline and
//! strike-through are rects, like the other painters. Shadows and an outline follow the glyphs.
//!
//! The scene has the baselines of a 1x screen. A picture of a larger scale can have them where a
//! browser puts them on such a screen ([`Placement::on_screen`]).
mod wide;

use crate::contour::REACH;
use crate::decoration::{self, Mark};
use crate::outlines::Outlines;
use crate::paint::{Images, Parsed};
use crate::painter::{GlyphRun, Painter};
use crate::prepared::Cached;
use crate::resources::Font;
use crate::shadow::{self, How};
use crate::{color, geometry};
use fagent_layout::{Paint, SceneNode, Shadow, TextLine};
use fagent_text::LineExtents;
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect, Vec2};
use vello_common::peniko::{Color, Compose};

/// [`Placement::on_screen`] moves a line by less than this many CSS px, at any scale above 1. The
/// rounding of a baseline puts it up to 1.5 px above the exact one or 0.5 px under it, in CSS px
/// for the scene and in device px for the screen, and whole device px add half a one.
pub(crate) const FARTHEST: f64 = 2.5;

/// Where the lines of a text go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    /// Device px per CSS px.
    scale: f64,
    /// Added to a baseline of the scene, device px.
    shift: f64,
    /// Whether baselines are whole device px.
    whole: bool,
}

impl Placement {
    /// As the scene has them.
    pub const SCENE: Self = Self {
        scale: 1.0,
        shift: 0.0,
        whole: false,
    };

    /// With `screen`, lines are where a browser has them on a screen of that scale, which has to be
    /// the camera's.
    fn of(n: &SceneNode, line: &LineExtents, screen: Option<f64>) -> Self {
        screen.map_or(Self::SCENE, |scale| Self::on_screen(n, line, scale))
    }

    /// As a browser has them on a screen of `scale`: laid out in device px, see
    /// [`LineExtents::baseline`], and then every baseline on a whole one, the upper half up to the
    /// next. It is the same in every band of a picture, for bands begin at whole device px.
    fn on_screen(n: &SceneNode, line: &LineExtents, scale: f64) -> Self {
        let baseline = |scale| line.baseline(n.line_height, scale);
        Self {
            scale,
            shift: baseline(scale) - baseline(1.0) * scale,
            whole: true,
        }
    }

    /// For the glyphs of a line whose baseline the scene has at `y`.
    fn glyphs(&self, y: f64) -> f64 {
        match self.whole {
            true => self.round(y * self.scale + self.shift),
            false => y,
        }
    }

    /// The top of its underline or strike-through, `offset` under the baseline.
    pub fn rule(&self, y: f64, offset: f64) -> f64 {
        self.round(y * self.scale + self.shift + offset * self.scale)
    }

    /// JS Math.round ties toward +infinity, as in the Canvas2D painter. The middle between two
    /// device px may be missed by a little at a scale such as 2.3, but not in the scene's own px.
    fn round(&self, y: f64) -> f64 {
        let slack = if self.whole { LineExtents::SLACK } else { 0.0 };
        (y + 0.5 + slack).floor() / self.scale
    }
}

/// That of text node `n`; the scene's where `font` has no such size.
fn placement(n: &SceneNode, font: &mut Font, screen: Option<f64>) -> Placement {
    let set = font.setting(n);
    let size = screen.and_then(|_| font.size(set));
    size.map_or(Placement::SCENE, |size| {
        Placement::of(n, &size.line, screen)
    })
}

/// What was drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drawn {
    pub glyphs: usize,
    pub layers: usize,
}

/// How and where a text is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Drawing<'a> {
    pub images: &'a Images<'a>,
    pub alpha: f32,
    pub camera: Affine,
    /// The scale of the screen whose baselines it gets, if not those of the scene.
    pub screen: Option<f64>,
}

pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    font: &mut Font,
    drawing: Drawing<'_>,
) -> Drawn {
    let placement = placement(n, font, drawing.screen);
    decoration::paint_own(p, n, placement, true, drawing);
    let drawn = match n.text_stroke.is_none() && matches!(n.fill, Paint::Solid(_)) {
        true => Drawn {
            glyphs: plain(p, n, c.fill, font, drawing),
            layers: 0,
        },
        false => dressed(p, n, c, font, drawing),
    };
    decoration::paint_own(p, n, placement, false, drawing);
    drawn
}

/// Text with another paint than one color, or with an outline.
fn dressed<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    font: &mut Font,
    drawing: Drawing<'_>,
) -> Drawn {
    let Drawing { images, alpha, .. } = drawing;
    let Some(glyphs) = Glyphs::new(n, font, drawing.camera, drawing.screen) else {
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
    if decoration::is_like_text(n) {
        layers += fill.paint(p, |p, _| {
            decoration::fill(p, decoration::of_node(n, glyphs.placement));
        });
    }
    let glyphs = glyphs.fills.iter().map(|line| line.0.len()).sum();
    Drawn { glyphs, layers }
}

/// A paint, placed in the box of its text.
struct Ink<'a> {
    paint: Parsed<'a>,
    over: Rect,
    alpha: f32,
    images: &'a Images<'a>,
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
    drawing: Drawing<'_>,
) -> usize {
    let camera = drawing.camera;
    let Some(c) = color::solid_color(fill, drawing.alpha) else {
        return 0;
    };
    let set = font.setting(n);
    let Some(size) = font.size(set) else {
        return 0;
    };
    p.set_paint(c.into());
    let placement = Placement::of(n, &size.line, drawing.screen);
    let decorated = decoration::is_like_text(n);
    let mut drawn = 0;
    for l in &n.lines {
        let origin = origin(n, l, placement);
        if let Some(run) = font.run(&l.text, set) {
            let line = GlyphRun {
                font: &font.data,
                size: n.font_size,
                coords: &size.coords,
                transform: camera * Affine::translate(origin),
                glyphs: &run.glyphs,
            };
            if p.fill_glyphs(&line) {
                drawn += run.glyphs.len();
            } else {
                let outlines = font.outlines(&run, set);
                p.fill_outlines(outlines, camera, origin, size.scale);
                drawn += outlines.len();
            }
        }
        if decorated {
            p.set_transform(camera);
            decoration::fill(p, decoration::of_line(n, l, placement));
        }
    }
    p.set_transform(camera);
    drawn
}

/// Where the scene has the beginning of a line's baseline.
pub(crate) fn baseline(n: &SceneNode, l: &TextLine) -> (f64, f64) {
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    (bx + f64::from(l.x), by + f64::from(l.y))
}

/// Where the glyphs of a line begin, scene px.
fn origin(n: &SceneNode, l: &TextLine, placement: Placement) -> (f64, f64) {
    let (x, y) = baseline(n, l);
    (x, placement.glyphs(y))
}

/// Outlines and the origin of their line.
type Line = (Arc<Outlines>, (f64, f64));

/// The glyphs of a text, and what the line around them covers.
struct Glyphs {
    camera: Affine,
    placement: Placement,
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
    fn new(n: &SceneNode, font: &mut Font, camera: Affine, screen: Option<f64>) -> Option<Self> {
        let set = font.setting(n);
        let size = font.size(set)?;
        let (scale, placement) = (size.scale, Placement::of(n, &size.line, screen));
        let width = line_width(n);
        let (mut fills, mut lines) = (Vec::new(), Vec::new());
        for l in &n.lines {
            let Some(run) = font.run(&l.text, set) else {
                continue;
            };
            let at = origin(n, l, placement);
            fills.push((font.outlines(&run, set).clone(), at));
            if width > 0.0 {
                lines.push((font.stroked(&run, set, width)?, at));
            }
        }
        Some(Self {
            camera,
            placement,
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

    /// Everything that casts a shadow, in one color: the glyphs, the line around them and `marks`.
    fn shape<P: Painter>(&self, p: &mut P, marks: &[Mark], color: Color) {
        self.solid(p, &self.fills, color);
        self.solid(p, &self.lines, color);
        decoration::fill(p, marks.iter().cloned());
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
    drawing: Drawing<'_>,
    how: How,
    view: Option<Rect>,
) -> usize {
    let mut glyphs = None;
    let mut layers = 0;
    let shadows = n.text_shadow.iter().zip(c.text().1).enumerate().rev();
    for (k, (s, color)) in shadows {
        if how.only.is_some_and(|only| only != k) {
            continue;
        }
        let Some(color) = color::solid_color(*color, drawing.alpha) else {
            continue;
        };
        if glyphs.is_none() {
            glyphs = Glyphs::new(n, font, how.camera, drawing.screen);
            // A line inside covers nothing that the glyphs do not.
            if let Some(glyphs) = glyphs.as_mut().filter(|_| reach(n) == 0.0) {
                glyphs.lines.clear();
            }
        }
        let Some(glyphs) = &mut glyphs else {
            return layers;
        };
        let marks: Vec<Mark> = decoration::of_node(n, glyphs.placement).collect();
        let moved = Vec2::new(f64::from(s.x), f64::from(s.y));
        let (opaque, strength) = (color.with_alpha(1.0), color::alpha(color));
        glyphs.camera = how.camera * Affine::translate(moved);
        let (widest, scale) = how.widest;
        if shadow::is_too_wide(s, scale, widest) {
            glyphs.camera = how.camera;
            wide::paint(p, glyphs, &marks, moved, shadow::std_dev(s), color, view);
            continue;
        }
        // Its parts are one, however they overlap.
        let parts = usize::from(!glyphs.lines.is_empty()) + usize::from(!marks.is_empty());
        match shadow::std_dev(s) {
            sigma if sigma > 0.0 => {
                p.set_transform(how.camera);
                p.push_faint_filter_layer(shadow::blur(sigma), strength);
                glyphs.shape(p, &marks, opaque);
                p.pop_layer();
                layers += 1;
            }
            _ if parts > 0 && strength < 1.0 => {
                p.push_opacity_layer(strength);
                glyphs.shape(p, &marks, opaque);
                p.pop_layer();
                layers += 1;
            }
            _ => glyphs.shape(p, &marks, color),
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

/// Everything [`paint`] covers without a `screen`, scene px.
pub(crate) fn extent(n: &SceneNode, font: &mut Font) -> Rect {
    let set = font.setting(n);
    let lines = n.lines.iter().filter_map(|l| {
        let at = baseline(n, l);
        let ink = font.ink(&l.text, set);
        let rule = n.decoration.as_ref().map(|d| decoration::extent(d, l));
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
