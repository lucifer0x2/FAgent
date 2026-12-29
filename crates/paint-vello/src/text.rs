//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins). Underline and
//! strike-through are rects, like the other painters.
//!
//! The scene has the baselines of a 1x screen. A picture of a larger scale can have them where a
//! browser puts them on such a screen ([`Placement::on_screen`]).
use crate::color;
use crate::painter::{GlyphRun, Painter};
use crate::resources::Font;
use fagent_layout::SceneNode;
use fagent_text::LineExtents;
use vello_common::kurbo::{Affine, Rect, Vec2};
use vello_common::peniko::Color;

/// [`Placement::on_screen`] moves a line by less than this many CSS px, at any scale above 1. The
/// rounding of a baseline puts it up to 1.5 px above the exact one or 0.5 px under it, in CSS px
/// for the scene and in device px for the screen, and whole device px add half a one.
pub(crate) const FARTHEST: f64 = 2.5;

/// Where the lines of a text go.
#[derive(Clone, Copy, Debug)]
struct Placement {
    /// Device px per CSS px.
    scale: f64,
    /// Added to a baseline of the scene, device px.
    shift: f64,
    /// Whether baselines are whole device px.
    whole: bool,
}

impl Placement {
    /// As the scene has them.
    const SCENE: Self = Self {
        scale: 1.0,
        shift: 0.0,
        whole: false,
    };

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
    fn rule(&self, y: f64, offset: f64) -> f64 {
        self.round(y * self.scale + self.shift + offset * self.scale)
    }

    /// JS Math.round ties toward +infinity, as in the Canvas2D painter. The middle between two
    /// device px may be missed by a little at a scale such as 2.3, but not in the scene's own px.
    fn round(&self, y: f64) -> f64 {
        let slack = if self.whole { LineExtents::SLACK } else { 0.0 };
        (y + 0.5 + slack).floor() / self.scale
    }
}

/// Returns the number of glyphs drawn. `fill` is `n.fill.as_solid()` parsed. With `screen`, lines
/// are where a browser has them on a screen of that scale, which has to be the camera's.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    alpha: f32,
    camera: Affine,
    screen: Option<f64>,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha) else {
        return 0;
    };
    let Some(size) = font.size(n.font_size) else {
        return 0;
    };
    p.set_paint(c.into());
    let placement = screen.map_or(Placement::SCENE, |scale| {
        Placement::on_screen(n, &size.line, scale)
    });
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    let mut drawn = 0;
    for l in &n.lines {
        let (lx, ly) = (bx + f64::from(l.x), by + f64::from(l.y));
        let origin = (lx, placement.glyphs(ly));
        if let Some(run) = font.run(&l.text, n.font_size, n.letter_spacing) {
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
                let outlines = font.outlines(&run, n.font_size);
                p.fill_outlines(outlines, camera, origin, size.scale);
                drawn += outlines.len();
            }
        }
        if let Some(d) = &n.decoration {
            p.set_transform(camera);
            let y = placement.rule(ly, f64::from(d.offset));
            p.fill_rect(&Rect::new(
                lx,
                y,
                lx + f64::from(l.width),
                y + f64::from(d.thickness),
            ));
        }
    }
    p.set_transform(camera);
    drawn
}

/// Everything [`paint`] covers without a `screen`, scene px.
pub(crate) fn extent(n: &SceneNode, font: &mut Font) -> Rect {
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    let lines = n.lines.iter().filter_map(|l| {
        let origin = Vec2::new(bx + f64::from(l.x), by + f64::from(l.y));
        let ink = font.ink(&l.text, n.font_size, n.letter_spacing);
        let rule = n.decoration.as_ref().map(|d| {
            // `paint` rounds the offset by half a px at most.
            let y = f64::from(d.offset) - 1.0;
            Rect::new(0.0, y, f64::from(l.width), y + f64::from(d.thickness) + 2.0)
        });
        let both = ink.into_iter().chain(rule).reduce(|a, b| a.union(b))?;
        Some(both + origin)
    });
    let none = Rect::from_origin_size((bx, by), (0.0, 0.0));
    lines.reduce(|a, b| a.union(b)).unwrap_or(none)
}

/// Level-of-detail stand-in for text too small to read: one bar per line over the
/// x-height band, at 40% of the text alpha. Returns the number of lines drawn.
pub(crate) fn greek<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    alpha: f32,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha * 0.4) else {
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
