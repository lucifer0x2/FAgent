//! Node level of detail (Task 52): per subtree a camera-independent stand-in, one rect
//! and one color, that the encoder draws instead of the subtree when its on-screen size
//! is below [`crate::EncodeOptions::collapse_below_px`]. Built once in
//! [`crate::Prepared`]; the policy (zoom bands, ramp, gate) lives in the engine.
//!
//! The rect is the union of the node's own bounds and its visible descendants' rects
//! (no shadow, stroke or text growth), each clipped by clipping ancestors. Rects and
//! their longest sides are kept as contiguous `f32` arrays: the collapse test reads one
//! `f32` per visited node before any other cache.
use crate::color;
use crate::geometry;
use crate::painter::Painter;
use crate::prepared::Prepared;
use fagent_layout::SceneNode;
use vello_common::kurbo::Rect;
use vello_common::peniko::Color;

/// Stand-ins of every node of one [`Prepared`], indexed like its node list.
#[derive(Clone, Debug, Default)]
pub(crate) struct StandIns {
    /// Scene-px `[x0, y0, x1, y1]`; all zero for a subtree that paints nothing.
    rects: Vec<[f32; 4]>,
    /// Longest side of `rects[i]` in scene px.
    longest: Vec<f32>,
    /// The stand-in color (straight alpha, node opacity applied).
    colors: Vec<Color>,
}

impl StandIns {
    /// Longest side of node `i`'s stand-in in scene px.
    #[inline]
    pub fn longest(&self, i: usize) -> f32 {
        self.longest[i]
    }

    #[cfg(test)]
    pub fn rect(&self, i: usize) -> [f32; 4] {
        self.rects[i]
    }

    /// Draws node `i`'s stand-in at the inherited `alpha`: one `fill_rect`, no layer.
    /// The current transform must be the camera.
    pub fn draw<P: Painter>(&self, p: &mut P, i: usize, alpha: f32) {
        let [x0, y0, x1, y1] = self.rects[i].map(f64::from);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        if let Some(c) = color::solid_color(Some(self.colors[i]), alpha) {
            p.set_paint(c.into());
            p.fill_rect(&Rect::new(x0, y0, x1, y1));
        }
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.rects.capacity() * size_of::<[f32; 4]>()
            + self.longest.capacity() * size_of::<f32>()
            + self.colors.capacity() * size_of::<Color>()
    }
}

/// Stand-ins for `nodes`, the list `prepared` (whose tree and colors are complete) was
/// built from.
pub(crate) fn build(nodes: &[SceneNode], prepared: &Prepared) -> StandIns {
    let mut rects: Vec<Option<Rect>> = vec![None; nodes.len()];
    let mut colors = vec![Color::TRANSPARENT; nodes.len()];
    // Iterative post-order: parents are finished after all of their children.
    let mut stack: Vec<(usize, bool)> = prepared.roots.iter().map(|&i| (i, false)).collect();
    let mut seen = vec![false; nodes.len()];
    while let Some((i, done)) = stack.pop() {
        if done {
            let n = &nodes[i];
            if n.hidden {
                continue;
            }
            let b = geometry::rect(&n.bounds);
            let mut r = (b.width() > 0.0 && b.height() > 0.0).then_some(b);
            for &c in &prepared.children[i] {
                let Some(child) = rects[c] else { continue };
                let child = if n.clip { child.intersect(b) } else { child };
                if child.width() > 0.0 && child.height() > 0.0 {
                    r = Some(r.map_or(child, |r| r.union(child)));
                }
            }
            rects[i] = r;
            colors[i] = own_fill(prepared, i, n);
        } else if !seen[i] {
            seen[i] = true;
            stack.push((i, true));
            stack.extend(prepared.children[i].iter().map(|&c| (c, false)));
        }
    }
    let rects: Vec<[f32; 4]> = rects
        .iter()
        .map(|r| r.map_or([0.0; 4], |r| [r.x0, r.y0, r.x1, r.y1].map(|v| v as f32)))
        .collect();
    let longest = rects
        .iter()
        .map(|[x0, y0, x1, y1]| (x1 - x0).max(y1 - y0))
        .collect();
    StandIns {
        rects,
        longest,
        colors,
    }
}

/// A gray for images until a per-asset average exists.
pub(crate) const IMAGE_STAND_IN: Color = Color::from_rgba8(0xc8, 0xcc, 0xd2, 0xff);

/// The node's own box paint as one color with its opacity applied: the solid fill, the
/// premultiplied mean of a gradient's stops, the image gray; transparent otherwise.
pub(crate) fn own_fill(prepared: &Prepared, i: usize, n: &SceneNode) -> Color {
    let lookup = prepared.cached(i, n);
    let c = lookup.get();
    let fill = match n.kind.as_str() {
        "text" => None,
        "image" => Some(IMAGE_STAND_IN),
        _ if c.stops.is_empty() => c.fill,
        _ => mean(c.stops),
    };
    fill.unwrap_or(Color::TRANSPARENT)
        .multiply_alpha(n.opacity.clamp(0.0, 1.0))
}

/// Premultiplied mean of `colors`; `None` when one does not parse (the painter then
/// drops the whole gradient too).
fn mean(colors: &[Option<Color>]) -> Option<Color> {
    let mut sum = [0.0f32; 4];
    for c in colors {
        let p = (*c)?.premultiply().components;
        for k in 0..4 {
            sum[k] += p[k];
        }
    }
    let n = colors.len().max(1) as f32;
    Some(unpremultiply(sum.map(|v| v / n)))
}

/// Straight-alpha color from premultiplied components.
pub(crate) fn unpremultiply([r, g, b, a]: [f32; 4]) -> Color {
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let a = a.min(1.0);
    Color::new([(r / a).min(1.0), (g / a).min(1.0), (b / a).min(1.0), a])
}
