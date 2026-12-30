//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins), with their underline or
//! strike-through ([`crate::decoration`]), or along a path ([`crate::text_path`]). Shadows and an
//! outline follow the glyphs.
//!
//! The scene has the baselines of a 1x screen. A picture of a larger scale can have them where a
//! browser puts them on such a screen ([`Placement::on_screen`]).
use crate::contour::REACH;
use crate::decoration::{self, Mark};
use crate::lod::{premul, unpremultiply};
use crate::outlines::Outlines;
use crate::paint::{Images, Parsed};
use crate::painter::{GlyphRun, Painter};
use crate::prepared::Cached;
use crate::resources::Font;
use crate::shadow::{cast, Filled, How};
use crate::typeface::Setting;
use crate::{color, geometry, text_path};
use fagent_layout::{Paint, SceneNode, TextLine};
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
    /// Scene px beyond which lines need no decoration, but for the shadows it casts from there.
    pub view: Option<Rect>,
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
    let line = line.zip(n.text_stroke.as_ref()).map(|(line, stroke)| {
        let reach = match line.paint.paint.is_stretched() {
            true => stroke.reach(),
            false => 0.0,
        };
        let over = line.over.inflate(reach, reach);
        Ink { over, ..line }
    });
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
            decoration::fill(p, decoration::of_node(n, glyphs.placement, drawing.view));
        });
    }
    let glyphs = glyphs.fills.iter().map(|line| line.0.len()).sum();
    Drawn { glyphs, layers }
}

/// A paint, and the box it is placed in.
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
        if n.text_path.is_some() {
            if let Some((outlines, origin)) = line(n, l, font, set, placement, 0.0) {
                p.fill_outlines(&outlines, camera, origin, size.scale);
                drawn += outlines.len();
            }
        } else if let Some(run) = font.run(&l.text, set) {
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
            decoration::fill(p, decoration::of_line(n, l, placement, drawing.view));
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

/// The glyphs of line `l` of `n`, or lines `width` px wide along their outlines when that is not 0.
fn line(
    n: &SceneNode,
    l: &TextLine,
    font: &mut Font,
    set: Setting,
    placement: Placement,
    width: f32,
) -> Option<Line> {
    let run = font.run(&l.text, set)?;
    if let Some(bent) = text_path::bent(n, &l.text, &run, font, set, width) {
        let corner = (n.bounds.x.into(), n.bounds.y.into());
        return Some((bent.outlines, corner));
    }
    let outlines = match width > 0.0 {
        true => font.stroked(&run, set, width)?,
        false => font.outlines(&run, set).clone(),
    };
    Some((outlines, origin(n, l, placement)))
}

/// The glyphs of every line of `n` where the scene has them, and CSS px for one font unit.
pub(crate) fn outlines(n: &SceneNode, font: &mut Font) -> (Vec<Line>, f64) {
    let set = font.setting(n);
    let Some(size) = font.size(set) else {
        return (Vec::new(), 0.0);
    };
    let lines = n.lines.iter();
    let lines = lines.filter_map(|l| line(n, l, font, set, Placement::SCENE, 0.0));
    (lines.collect(), size.scale)
}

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
            let Some(fill) = line(n, l, font, set, placement, 0.0) else {
                continue;
            };
            fills.push(fill);
            if width > 0.0 {
                lines.push(line(n, l, font, set, placement, width)?);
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
}

/// Everything of a text that casts a shadow: the glyphs, the line around them and the underlines.
struct Shape {
    glyphs: Glyphs,
    marks: Vec<Mark>,
}

impl cast::Cast for Shape {
    fn fill<P: Painter>(&mut self, p: &mut P, camera: Affine, color: Color) -> usize {
        let glyphs = &mut self.glyphs;
        glyphs.camera = camera;
        glyphs.solid(p, &glyphs.fills, color);
        glyphs.solid(p, &glyphs.lines, color);
        decoration::fill(p, self.marks.iter().cloned());
        0
    }

    fn overlaps(&self) -> bool {
        !(self.glyphs.lines.is_empty() && self.marks.is_empty())
    }

    fn lines(&self, by: Vec2) -> Vec<Filled> {
        let scale = self.glyphs.scale;
        let all = self.glyphs.fills.iter().chain(&self.glyphs.lines);
        let outlines = all.flat_map(|(outlines, origin)| {
            outlines.iter().filter_map(|outline| {
                let at = Vec2::from(*origin) + Vec2::new(outline.x.into(), outline.y.into()) + by;
                let place = Affine::translate(at) * Affine::scale_non_uniform(scale, -scale);
                Filled::new(outline.path.iter().map(|el| place * el), false)
            })
        });
        let marks = self.marks.iter().filter_map(|mark| {
            let outline = mark.outline();
            Filled::new(outline.iter().map(|el| Affine::translate(by) * el), false)
        });
        outlines.chain(marks).collect()
    }
}

/// Paints `n`'s shadows ([`cast`]). Returns the number of layers pushed. `view` is all that is seen,
/// in scene px.
pub(crate) fn shadows<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    font: &mut Font,
    drawing: Drawing<'_>,
    how: How,
    view: Option<Rect>,
) -> usize {
    let shadows = (n.cast_shadows(), c.text().1);
    cast::paint(p, shadows, drawing.alpha, how, view, || {
        let mut glyphs = Glyphs::new(n, font, how.camera, drawing.screen)?;
        // A line inside covers nothing that the glyphs do not.
        if reach(n) == 0.0 {
            glyphs.lines.clear();
        }
        let view = drawing.view;
        let view = view.map(|view| cast::casters(n.cast_shadows(), view));
        let marks = decoration::of_node(n, glyphs.placement, view).collect();
        Some(Shape { glyphs, marks })
    })
}

/// How far the line around the glyphs of `n` may reach out of them.
pub(crate) fn reach(n: &SceneNode) -> f64 {
    let stroke = n.text_stroke.as_ref().filter(|s| s.align != "inside");
    stroke.map_or(0.0, |_| f64::from(line_width(n)) / 2.0 * REACH)
}

/// Everything [`paint`] covers without a `screen`, scene px.
pub(crate) fn extent(n: &SceneNode, font: &mut Font) -> Rect {
    let set = font.setting(n);
    let lines = n.lines.iter().filter_map(|l| {
        let run = font.run(&l.text, set)?;
        if let Some(bent) = text_path::bent(n, &l.text, &run, font, set, 0.0) {
            return Some(bent.ink? + Vec2::new(n.bounds.x.into(), n.bounds.y.into()));
        }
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

/// How much of a bar over the x-height band of a line its glyphs cover, and what a line as wide as the font size
/// would cover on one side of their outlines. Measured with Noto Sans.
const GLYPHS: f32 = 0.4;
const ALONG: f32 = 10.0;

/// One color for the glyphs with the line around them, and how much of the bar in their place has it.
pub(crate) fn mean(n: &SceneNode, c: Cached<'_>) -> Option<(Color, f32)> {
    let own = c.fill().mean();
    let stroke = n.text_stroke.as_ref();
    let line = c.text().0.as_ref().and_then(Parsed::mean);
    let line = line.filter(|line| color::alpha(*line) > 0.0);
    let Some((line, stroke)) = line.zip(stroke) else {
        return Some((own?, GLYPHS));
    };
    let along = ALONG * stroke.width / n.font_size;
    let (inside, outside) = match stroke.align.as_str() {
        "outside" => (0.0, along),
        "center" => (0.5 * along, 0.5 * along),
        _ => (along, 0.0),
    };
    let inside = inside.min(GLYPHS);
    let parts = [
        (own.map_or([0.0; 4], premul), GLYPHS - inside),
        (premul(line), inside + outside),
    ];
    // A wide line reaches out of the bar.
    let covered = parts[0].1 + parts[1].1;
    let room = covered.max(1.0).recip();
    let mixed = std::array::from_fn(|k| parts.iter().map(|(v, share)| v[k] * share * room).sum());
    Some((unpremultiply(mixed), 1.0))
}

/// One color for the decoration of `n`: its own or that of the fill, never that of the line around
/// the glyphs, which is not around it.
pub(crate) fn decoration_mean(n: &SceneNode, c: Cached<'_>) -> Option<Color> {
    decoration::own_color(n).or_else(|| c.fill().mean())
}

/// The height of the bar for a line of `n`, CSS px over its baseline: that of small letters.
pub(crate) fn bar_height(n: &SceneNode) -> f64 {
    0.55 * f64::from(n.font_size)
}

/// Level-of-detail stand-in for text too small to read: one bar per line over the
/// x-height band, at [`GLYPHS`] of the text alpha or more with a line around the glyphs, or `band` for a text along a path, and
/// [`decoration::bars`]. Returns the number of lines drawn.
pub(crate) fn greek<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    alpha: f32,
    band: Option<&BezPath>,
) -> usize {
    let own = decoration_mean(n, c);
    let decorate = |p: &mut P| {
        for (bar, share) in decoration::bars(n) {
            if let Some(c) = color::solid_color(own, alpha * share) {
                p.set_paint(c.into());
                p.fill_rect(&bar);
            }
        }
    };
    let is_under = decoration::is_under(n);
    if is_under {
        decorate(p);
    }
    let (mean, share) = mean(n, c).unzip();
    let letters = color::solid_color(mean, alpha * share.unwrap_or(GLYPHS));
    if let Some(c) = letters {
        p.set_paint(c.into());
        if n.text_path.is_some() {
            band.into_iter().for_each(|band| p.fill_path(band));
        } else {
            for l in &n.lines {
                let (x, y) = baseline(n, l);
                p.fill_rect(&Rect::new(x, y - bar_height(n), x + f64::from(l.width), y));
            }
        }
    }
    if !is_under {
        decorate(p);
    }
    letters.map_or(0, |_| n.lines.len())
}
