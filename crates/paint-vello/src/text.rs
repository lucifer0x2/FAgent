//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins), with their underline or
//! strike-through ([`crate::decoration`]), or along a path ([`crate::text_path`]).
//!
//! The scene has the baselines of a 1x screen. A picture of a larger scale can have them where a
//! browser puts them on such a screen ([`Placement::on_screen`]).
use crate::decoration;
use crate::outlines::Outlines;
use crate::painter::{GlyphRun, Painter};
use crate::resources::Font;
use crate::typeface::Setting;
use crate::{color, geometry, text_path};
use fagent_layout::{SceneNode, TextLine};
use fagent_text::LineExtents;
use std::sync::Arc;
use vello_common::kurbo::{Affine, BezPath, Rect, Vec2};
use vello_common::peniko::Color;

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

/// How and where a text is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Drawing {
    pub alpha: f32,
    pub camera: Affine,
    /// The scale of the screen whose baselines it gets, if not those of the scene.
    pub screen: Option<f64>,
    /// Scene px beyond which lines need no decoration.
    pub view: Option<Rect>,
}

/// Returns the number of glyphs drawn. `fill` is `n.fill.as_solid()` parsed.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    drawing: Drawing,
) -> usize {
    let placement = placement(n, font, drawing.screen);
    decoration::paint_own(p, n, placement, true, drawing);
    let drawn = plain(p, n, fill, font, drawing);
    decoration::paint_own(p, n, placement, false, drawing);
    drawn
}

/// The glyphs, and what is painted like them. `fill` is their color.
fn plain<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    drawing: Drawing,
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
            if let Some((outlines, origin)) = line(n, l, font, set, placement) {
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

/// The glyphs of line `l` of `n`.
fn line(
    n: &SceneNode,
    l: &TextLine,
    font: &mut Font,
    set: Setting,
    placement: Placement,
) -> Option<Line> {
    let run = font.run(&l.text, set)?;
    if let Some(bent) = text_path::bent(n, &l.text, &run, font, set) {
        let corner = (n.bounds.x.into(), n.bounds.y.into());
        return Some((bent.outlines, corner));
    }
    let outlines = font.outlines(&run, set).clone();
    Some((outlines, origin(n, l, placement)))
}

/// The glyphs of every line of `n` where the scene has them, and CSS px for one font unit.
pub(crate) fn outlines(n: &SceneNode, font: &mut Font) -> (Vec<Line>, f64) {
    let set = font.setting(n);
    let Some(size) = font.size(set) else {
        return (Vec::new(), 0.0);
    };
    let lines = n.lines.iter();
    let lines = lines.filter_map(|l| line(n, l, font, set, Placement::SCENE));
    (lines.collect(), size.scale)
}

/// Everything [`paint`] covers without a `screen`, scene px.
pub(crate) fn extent(n: &SceneNode, font: &mut Font) -> Rect {
    let set = font.setting(n);
    let lines = n.lines.iter().filter_map(|l| {
        let run = font.run(&l.text, set)?;
        if let Some(bent) = text_path::bent(n, &l.text, &run, font, set) {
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
    lines.reduce(|a, b| a.union(b)).unwrap_or(none)
}

/// How much of the text's alpha the bars of its letters have.
pub(crate) const BAR: f32 = 0.4;

/// The height of the bar for a line of `n`, CSS px over its baseline: that of small letters.
pub(crate) fn bar_height(n: &SceneNode) -> f64 {
    0.55 * f64::from(n.font_size)
}

/// Level-of-detail stand-in for text too small to read: one bar per line over the
/// x-height band, at [`BAR`] of the text alpha, or `band` for a text along a path, and
/// [`decoration::bars`]. Returns the number of lines drawn.
pub(crate) fn greek<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    alpha: f32,
    band: Option<&BezPath>,
) -> usize {
    let own = decoration::own_color(n).or(fill);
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
    let letters = color::solid_color(fill, alpha * BAR);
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
