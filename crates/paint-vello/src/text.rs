//! Text lines from the scene drawn as glyph outlines positioned by the shared
//! shaping run (the scene carries only line strings and origins). Underline and
//! strike-through are rects, like the other painters.
use crate::color;
use crate::painter::{GlyphRun, Painter};
use crate::resources::Font;
use fagent_layout::SceneNode;
use vello_common::kurbo::{Affine, Rect, Vec2};
use vello_common::peniko::Color;

/// Returns the number of glyphs drawn. `fill` is `n.fill.as_solid()` parsed.
pub(crate) fn paint<P: Painter>(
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
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    let mut drawn = 0;
    for l in &n.lines {
        let (lx, ly) = (bx + f64::from(l.x), by + f64::from(l.y));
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
        if let Some(d) = &n.decoration {
            p.set_transform(camera);
            // JS Math.round ties toward +infinity, as in the Canvas2D painter.
            let y = (ly + f64::from(d.offset) + 0.5).floor();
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

/// Everything [`paint`] covers, scene px.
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
