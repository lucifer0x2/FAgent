//! Viewport culling: a conservative scene-space extent per subtree (own paint
//! incl. shadows, outside strokes and text overflow, plus unclipped descendants),
//! so off-screen subtrees are skipped before any path reaches strip generation.
use crate::geometry;
use crate::mask::{self, Masks, Whole};
use crate::prepared::Prepared;
use crate::shadow;
use crate::turns::Turns;
use crate::vector::Vectors;
use fagent_layout::SceneNode;
use vello_common::kurbo::{Affine, Rect, Vec2};

/// Own paint extent: bounds grown by shadows, strokes, text lines and the `ink` of a vector.
fn own(n: &SceneNode, ink: Option<Rect>) -> Rect {
    let b = geometry::rect(&n.bounds);
    let mut r = ink.map_or(b, |ink| b.union(ink));
    for s in &n.shadow {
        if s.inset {
            continue;
        }
        // Gaussian sigma = blur / 2 → 3 sigma covers what is visible.
        let grow = f64::from(s.spread.max(0.0)) + 1.5 * f64::from(s.blur.max(0.0)) + 1.0;
        let moved = b + Vec2::new(f64::from(s.x), f64::from(s.y));
        r = r.union(moved.inflate(grow, grow));
    }
    if n.stroke.is_some() {
        let w = n.strokes().flat_map(|s| s.width).fold(0.0_f32, f32::max);
        let w = f64::from(w) + 1.0;
        r = r.union(b.inflate(w, w));
    }
    if n.kind == "text" {
        let size = f64::from(n.font_size.max(0.0));
        let pad = size.max(f64::from(n.line_height));
        // Letters with two marks on top are taller than the font size (Ẫ is in Noto Sans), and a
        // tight line height leaves no room for them. No font is known here to measure them with.
        let over = pad.max(1.5 * size);
        for l in &n.lines {
            let x = b.x0 + f64::from(l.x);
            let y = b.y0 + f64::from(l.y);
            r = r.union(Rect::new(
                x - pad,
                y - over,
                x + f64::from(l.width) + pad,
                y + 2.0 * pad,
            ));
        }
        if let Some(around) = crate::text_path::around(n) {
            r = r.union(around.inflate(pad, pad));
        }
        r = crate::decoration::area(n).map_or(r, |area| r.union(area));
        let reach = crate::text::reach(n);
        r = r.inflate(reach, reach);
    }
    let casts = match n.vector {
        // Its box, which may be larger, casts none.
        Some(_) => ink,
        None => Some(r),
    };
    let shadowed = casts.map(|casts| shadow::cast::area(n.cast_shadows(), casts));
    shadowed.map_or(r, |area| r.union(area))
}

/// Who is in whom, and where that is seen.
#[derive(Clone, Copy)]
pub(crate) struct Tree<'a> {
    pub children: &'a [Vec<usize>],
    pub roots: &'a [usize],
    pub turns: &'a Turns,
}

/// Subtree extents in scene px, indexed like `nodes`; children clipped by `clip` parents. That of a turned
/// node is the box around it in its parent, in the space of that ([`crate::turns`]). That of a mask
/// is of all the siblings that are seen through it ([`crate::mask`]), as far as they are; `masks`, which
/// has them, gets to know what the masks and the masked ones are without that.
pub(crate) fn extents(
    nodes: &[SceneNode],
    tree: Tree<'_>,
    vectors: &Vectors,
    masks: &mut Masks,
) -> Vec<Rect> {
    let mut found = Vec::new();
    let own = |i: usize| own(&nodes[i], vectors.ink(i));
    let extents = subtree_extents(nodes, tree, masks, own, |i, whole| {
        found.push((i, whole));
    });
    found
        .into_iter()
        .for_each(|(i, whole)| masks.note(i, whole));
    extents
}

/// [`extents`] that also cover the "MISSING FONT/IMAGE" placeholder of every text and
/// image node (resources are unknown when [`crate::Prepared`] is built), for
/// [`inside_clip`] only: culling keeps [`extents`], so it is unchanged.
pub(crate) fn clip_extents(nodes: &[SceneNode], prepared: &Prepared) -> Vec<Rect> {
    extents_with_labels(nodes, prepared, |_| true)
}

/// [`extents`] with the placeholders of the nodes that are `missing` something.
pub(crate) fn extents_with_labels(
    nodes: &[SceneNode],
    prepared: &Prepared,
    missing: impl Fn(&SceneNode) -> bool,
) -> Vec<Rect> {
    let own = |i: usize| {
        let n = &nodes[i];
        let r = own(n, prepared.vectors.ink(i));
        let label = crate::image::placeholder_box(n).filter(|_| missing(n));
        label.map_or(r, |label| r.union(label))
    };
    let tree = Tree {
        children: &prepared.children,
        roots: &prepared.roots,
        turns: &prepared.turns,
    };
    subtree_extents(nodes, tree, &prepared.masks, own, |_, _| {})
}

fn subtree_extents(
    nodes: &[SceneNode],
    tree: Tree<'_>,
    masks: &Masks,
    own: impl Fn(usize) -> Rect,
    mut note: impl FnMut(usize, Whole),
) -> Vec<Rect> {
    let Tree {
        children,
        roots,
        turns,
    } = tree;
    let mut out = vec![Rect::ZERO; nodes.len()];
    // Iterative post-order: parents are finished after all of their children.
    let mut stack: Vec<(usize, bool)> = roots.iter().map(|&i| (i, false)).collect();
    let mut seen = vec![false; nodes.len()];
    while let Some((i, done)) = stack.pop() {
        if done {
            let n = &nodes[i];
            if n.hidden {
                // Hidden subtrees paint nothing, so they never widen an ancestor.
                continue;
            }
            let mut r = own(i);
            let b = geometry::rect(&n.bounds);
            for &c in &children[i] {
                let child = if n.clip { out[c].intersect(b) } else { out[c] };
                if child.width() > 0.0 && child.height() > 0.0 {
                    r = r.union(child);
                }
            }
            let painted = crate::effects::grown(n, turns.all(i, r));
            let own = turns.outward(i, mask::cut(n, painted));
            out[i] = own;
            if n.mask.is_some() || turns.of(i).is_some() {
                note(i, Whole { painted, own });
            }
            if let Some(run) = masks.run(i) {
                let seen = run.iter().map(|&k| out[k].intersect(own));
                let seen = seen.filter(|r| r.width() > 0.0 && r.height() > 0.0);
                out[i] = seen.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
                note(i, Whole { painted, own });
            }
        } else if !seen[i] {
            seen[i] = true;
            stack.push((i, true));
            stack.extend(children[i].iter().map(|&c| (c, false)));
            if let Some(run) = masks.run(i) {
                stack.extend(run.iter().map(|&k| (k, false)));
            }
        }
    }
    out
}

/// A node's box with every corner rounded by its largest radius (a larger radius only
/// shrinks a rounded rect). Of a smoothed corner that is all it takes of an edge: a box with round
/// corners of that radius lies within it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shape {
    bounds: Rect,
    radius: f64,
}

impl Shape {
    #[cfg(test)]
    pub fn sharp(bounds: Rect) -> Self {
        Self::round(bounds, 0.0)
    }

    #[cfg(test)]
    pub fn round(bounds: Rect, radius: f64) -> Self {
        Self { bounds, radius }
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// The box, when it has no round corner.
    pub fn as_rect(&self) -> Option<Rect> {
        (self.radius == 0.0).then_some(self.bounds)
    }

    pub fn of(n: &SceneNode) -> Self {
        Self {
            bounds: geometry::rect(&n.bounds),
            radius: geometry::corners(n).reach(),
        }
    }

    /// Whether `e` lies in the shape: in the box, with its 4 corners in the rounded one.
    pub fn holds(&self, e: Rect) -> bool {
        let (b, r) = (self.bounds, self.radius);
        if !(e.x0 >= b.x0 && e.y0 >= b.y0 && e.x1 <= b.x1 && e.y1 <= b.y1) {
            return false;
        }
        let inside = |x: f64, y: f64| {
            let dx = (b.x0 + r - x).max(x - (b.x1 - r)).max(0.0);
            let dy = (b.y0 + r - y).max(y - (b.y1 - r)).max(0.0);
            dx * dx + dy * dy <= r * r
        };
        r == 0.0
            || [(e.x0, e.y0), (e.x1, e.y0), (e.x1, e.y1), (e.x0, e.y1)]
                .iter()
                .all(|&(x, y)| inside(x, y))
    }
}

/// Whether every painting child of node `i` paints inside `i`'s rounded box, so a clip
/// to that box cannot cut anything. Each child's extent from [`clip_extents`] (its
/// subtree's paint, shadows to 3 sigma, placeholders) must lie in its [`Shape`].
/// Conservative for paint up to the shadow tails past 3 sigma.
pub(crate) fn inside_clip(
    nodes: &[SceneNode],
    prepared: &Prepared,
    extents: &[Rect],
    i: usize,
) -> bool {
    let b = geometry::rect(&nodes[i].bounds);
    if b.width() <= 0.0 || b.height() <= 0.0 {
        return false; // an empty clip hides its children
    }
    let shape = Shape::of(&nodes[i]);
    prepared.children[i]
        .iter()
        .filter(|&&c| crate::lod::paints(&nodes[c]))
        .all(|&c| shape.holds(extents[c]))
}

/// Whether `extent` (scene px) can touch `viewport` (device px) under `camera`.
pub(crate) fn visible(extent: Rect, camera: Affine, viewport: Rect) -> bool {
    let d = camera.transform_rect_bbox(extent);
    d.x1 > viewport.x0 && d.x0 < viewport.x1 && d.y1 > viewport.y0 && d.y0 < viewport.y1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: Option<&str>, x: f32, w: f32, clip: bool) -> SceneNode {
        let mut n: SceneNode = serde_json::from_value(serde_json::json!({
            "id": id, "parentId": parent, "kind": "frame",
            "bounds": {"x": x, "y": 0, "width": w, "height": 10},
            "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
            "fit": "contain", "opacity": 1, "clip": clip, "radius": 0, "crop": null, "fill": "#fff"
        }))
        .unwrap();
        n.parent_id = parent.map(Into::into);
        n
    }

    #[test]
    fn what_a_shape_holds_is_within_the_outline() {
        use vello_common::kurbo::{Point, Shape as _};
        let mut held = 0;
        for (radius, smoothing) in [(40.0, 0.0), (40.0, 0.6), (40.0, 1.0), (50.0, 1.0)] {
            let mut n = node("a", None, 0.0, 200.0, true);
            n.bounds.height = 200.0;
            n.radius = fagent_layout::Sides::All(radius);
            n.corner_smoothing = smoothing;
            let (shape, outline) = (Shape::of(&n), geometry::node_path(&n));
            // Boxes from anywhere near a corner to the middle.
            for i in 0..60 * 60 {
                let corner = Point::new(f64::from(i % 60) + 0.5, f64::from(i / 60) + 0.5);
                if shape.holds(Rect::from_points(corner, (100.0, 100.0))) {
                    let within = corner.lerp(Point::new(100.0, 100.0), 1e-3);
                    assert!(outline.contains(within), "{radius} {smoothing}: {corner:?}");
                    held += 1;
                }
            }
        }
        assert!(held > 9000, "{held}");
    }

    #[test]
    fn unclipped_children_grow_the_parent_extent_and_clipped_ones_do_not() {
        let nodes = [
            node("a", None, 0.0, 10.0, false),
            node("b", Some("a"), 100.0, 10.0, false),
            node("c", None, 0.0, 10.0, true),
            node("d", Some("c"), 100.0, 10.0, false),
        ];
        let children = vec![vec![1], vec![], vec![3], vec![]];
        let tree = Tree {
            children: &children,
            roots: &[0, 2],
            turns: &Turns::default(),
        };
        let (vectors, mut masks) = Default::default();
        let e = extents(&nodes, tree, &vectors, &mut masks);
        assert_eq!(e[0].x1, 110.0);
        assert_eq!(e[2].x1, 10.0);
        let view = Rect::new(0.0, 0.0, 50.0, 50.0);
        assert!(visible(e[0], Affine::IDENTITY, view));
        assert!(!visible(e[1], Affine::IDENTITY, view));
        assert!(visible(e[1], Affine::translate((-80.0, 0.0)), view));
    }
}
