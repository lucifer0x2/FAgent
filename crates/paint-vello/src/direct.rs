//! Drawing without the layers that clips and shadows usually need
//! ([`crate::EncodeOptions::direct`]). A layer costs the GPU its clear, its own drawing, and a
//! copy into what is under it; here a clip cuts the drawing itself instead.
//!
//! That gives the same pixels as long as the parts it cuts do not overlap at its edge: there a
//! layer blends its parts first and is cut once. [`Clips`] finds the clipping nodes for which
//! this holds; the others keep their layer.
use crate::geometry;
use crate::prepared::Prepared;
use crate::{color, cull, lod, shadow, stroke};
use fagent_layout::{SceneNode, Shadow};
use std::collections::HashMap;
use vello_common::kurbo::{Affine, Rect, Vec2};
use vello_common::peniko::Color;

/// More parts than this at the edge of one clip keep the layer.
const MOST_PARTS: usize = 256;

/// How far a pixel may be from what a layer gives, of 1: the difference up to which the
/// project's pixel comparisons do not count one.
const FAINT: f64 = 8.0 / 255.0;

/// Scene px from the edge of a clip within which a part shares the edge's pixels at 100%.
const NEAR: f64 = 1.0;

/// How the clipping nodes of one [`Prepared`] can cut their children.
#[derive(Clone, Debug, Default)]
pub(crate) struct Clips {
    /// By node; only those with `clip` and painting children.
    nodes: HashMap<usize, Clip>,
}

#[derive(Clone, Copy, Debug)]
struct Clip {
    /// Everything its children may paint, scene px.
    reach: Rect,
    /// Its children need no layer.
    direct: bool,
}

/// What the children of a clipping node need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    /// Nothing in view can be cut.
    Nothing,
    /// Each part that reaches the edge is cut on its own.
    Parts,
    Layer,
}

impl Clips {
    /// `nodes` is the list `prepared` was built from.
    pub fn new(nodes: &[SceneNode], prepared: &Prepared) -> Self {
        let extents = cull::clip_extents(nodes, &prepared.children, &prepared.roots);
        let mut clips = Self::default();
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.clip) {
            let Some(reach) = reach(nodes, prepared, &extents, i) else {
                continue;
            };
            let mut parts = Parts {
                nodes,
                prepared,
                extents: &extents,
                shape: cull::Shape::of(n),
                found: Vec::new(),
            };
            parts.add_children(i);
            let direct = parts.are_separate();
            clips.nodes.insert(i, Clip { reach, direct });
        }
        clips
    }

    /// What `n`, node `i`, has to do to its children in `view`.
    pub fn of(&self, i: usize, n: &SceneNode, view: &Seen) -> Cut {
        match self.nodes.get(&i) {
            Some(clip) if !view.is_clear(clip.reach, cull::Shape::of(n)) => match clip.direct {
                true => Cut::Parts,
                false => Cut::Layer,
            },
            _ => Cut::Nothing,
        }
    }

    /// Everything node `i`, `n`, leaves of its children.
    pub fn kept(&self, i: usize, n: &SceneNode) -> Rect {
        let clip = self.nodes.get(&i);
        clip.map_or(Rect::ZERO, |clip| {
            clip.reach.intersect(geometry::rect(&n.bounds))
        })
    }

    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<(usize, Clip)>()
    }
}

/// What a draw shows, in scene px.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    /// `None` is everything.
    view: Option<Rect>,
    /// The side of a device pixel.
    pixel: f64,
}

impl Seen {
    pub fn new(viewport: Option<Rect>, camera: Affine, device_scale: f64) -> Self {
        let whole = |view: Rect| camera.inverse().transform_rect_bbox(view.inflate(1.0, 1.0));
        Self {
            view: viewport.map(whole),
            pixel: 1.0 / device_scale,
        }
    }

    /// Whether `clip` cuts something drawn over `area`. What only touches its edge is cut as
    /// well: a layer blends it there with the coverage of the edge too.
    pub fn cuts(&self, area: Rect, clip: cull::Shape) -> bool {
        !self.is_clear(area, clip)
    }

    /// Whether what is seen of `area` stays off the pixels of `clip`'s edge.
    fn is_clear(&self, area: Rect, clip: cull::Shape) -> bool {
        let seen = self.view.map_or(area, |view| area.intersect(view));
        is_empty(seen) || clip.holds(seen.inflate(self.pixel, self.pixel))
    }
}

/// Where a text node's glyphs are, but for what a few of them have outside their box.
pub(crate) fn ink(n: &SceneNode) -> Rect {
    let b = geometry::rect(&n.bounds);
    let size = f64::from(n.font_size);
    let lines = n.lines.iter().map(|l| {
        let (x, y) = (b.x0 + f64::from(l.x), b.y0 + f64::from(l.y));
        Rect::new(x, y - size, x + f64::from(l.width), y + 0.3 * size)
    });
    lines.reduce(|a, b| a.union(b)).unwrap_or(b)
}

/// Something drawn in one piece that may cross the shape of a clip.
struct Part {
    /// A box of full strength, and how far it is blurred from its edges.
    core: Rect,
    sigma: f64,
    alpha: f64,
    /// The largest alpha it has where the shape ends.
    at_edge: f64,
    /// It ends where the shape does, so its own edge covers those pixels in part.
    touches: bool,
    /// Everything it covers.
    area: Rect,
}

impl Part {
    fn solid(area: Rect, alpha: f64) -> Self {
        Self {
            core: area,
            sigma: 0.0,
            alpha,
            at_edge: alpha,
            touches: false,
            area,
        }
    }

    fn shadow(n: &SceneNode, s: &Shadow, alpha: f64, shape: cull::Shape) -> Self {
        let area = shadow::area(n, s);
        if s.inset {
            return Self::solid(area, alpha);
        }
        let sigma = shadow::std_dev(s);
        let spread = f64::from(s.spread);
        let moved = geometry::rect(&n.bounds) + Vec2::new(f64::from(s.x), f64::from(s.y));
        let core = moved.inflate(spread, spread);
        Self {
            core,
            sigma,
            alpha,
            at_edge: alpha * left_at(shape.gap(core), sigma),
            touches: false,
            area,
        }
    }

    /// Whether it shows that `self` and `other` are cut one by one.
    fn shows_over(&self, other: &Self) -> bool {
        if is_empty(self.area.intersect(other.area)) {
            return false;
        }
        let (a, b) = (self.core, other.core);
        let apart = (a.x0 - b.x1).max(b.x0 - a.x1);
        let apart = apart.max(a.y0 - b.y1).max(b.y0 - a.y1);
        let between = if apart <= 0.0 {
            1.0
        } else {
            // Wherever both are, their distances from there add up to `apart` at least.
            let half = |part: &Self| if part.sigma > 0.0 { 0.5 } else { 1.0 };
            let both = 2.0 * tail(apart, self.sigma.hypot(other.sigma));
            both * half(self) * half(other)
        };
        let product = self.alpha * other.alpha * between;
        // Where the edge covers `a` of a pixel, a layer blends both parts and takes `a` of that.
        // Cutting them one by one differs by the product of their alphas times at most:
        let most = match (self.touches, other.touches) {
            (false, false) => 0.25,       // a (1 - a)
            (true, true) => 27.0 / 256.0, // a^3 (1 - a)
            _ => 4.0 / 27.0,              // a^2 (1 - a)
        };
        most * product.min(self.at_edge * other.at_edge) > FAINT
    }
}

/// A bound of what a blur leaves `distance` outside the edge of a straight box.
fn tail(distance: f64, sigma: f64) -> f64 {
    if sigma > 0.0 {
        0.5 * (-0.5 * (distance / sigma).powi(2)).exp()
    } else {
        0.0
    }
}

/// What a blur leaves `distance` outside the edge of a straight box, or inside when negative.
fn left_at(distance: f64, sigma: f64) -> f64 {
    if sigma <= 0.0 {
        return if distance < 0.0 { 1.0 } else { 0.0 };
    }
    // The tail of the normal distribution, to a few percent.
    let x = distance.abs() / sigma;
    let outside = 0.5 * (-0.717 * x - 0.416 * x * x).exp();
    if distance < 0.0 {
        1.0 - outside
    } else {
        outside
    }
}

fn is_empty(r: Rect) -> bool {
    r.width() <= 0.0 || r.height() <= 0.0
}

fn alpha(color: Option<Color>) -> f64 {
    color.map_or(0.0, |c| f64::from(color::alpha(c)))
}

/// The parts of one clipping node's content that may cross its shape.
struct Parts<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    extents: &'a [Rect],
    shape: cull::Shape,
    found: Vec<Part>,
}

impl Parts<'_> {
    fn add_children(&mut self, i: usize) {
        for &c in &self.prepared.children[i] {
            self.add(c);
        }
    }

    fn add(&mut self, i: usize) {
        let n = &self.nodes[i];
        if !lod::paints(n) || self.is_inside(self.extents[i]) {
            return;
        }
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        for (s, color) in n.shadow.iter().zip(c.shadows) {
            self.push(Part::shadow(n, s, alpha(*color), self.shape));
        }
        let bounds = geometry::rect(&n.bounds);
        match n.kind.as_str() {
            "text" => {
                self.push(Part::solid(ink(n), 1.0));
                if n.decoration.is_some() {
                    self.push(Part::solid(ink(n), 1.0));
                }
            }
            "image" => self.push(Part::solid(bounds, 1.0)),
            _ if color::visible(&n.fill, c.fill) => self.push(Part::solid(bounds, 1.0)),
            _ => {}
        }
        for (s, colors) in n.strokes().zip(c.strokes.as_chunks::<4>().0) {
            if let Some(edges) = stroke::edges(n, s) {
                let strongest = colors.iter().map(|c| alpha(*c)).fold(0.0, f64::max);
                self.push(Part::solid(edges.outer, strongest));
            }
        }
        if n.clip {
            // In one piece: see `Clips::kept`.
            if let Some(reach) = reach(self.nodes, self.prepared, self.extents, i) {
                self.push(Part::solid(reach.intersect(bounds), 1.0));
            }
        } else {
            self.add_children(i);
        }
    }

    fn push(&mut self, part: Part) {
        if part.alpha > 0.0 && !is_empty(part.area) && !self.is_inside(part.area) {
            let touches = self.shape.holds(part.area);
            self.found.push(Part { touches, ..part });
        }
    }

    fn is_inside(&self, area: Rect) -> bool {
        self.shape.holds(area.inflate(NEAR, NEAR))
    }

    /// Whether cutting each part on its own looks like cutting all of them at once.
    fn are_separate(&self) -> bool {
        let parts = &self.found;
        parts.len() <= MOST_PARTS
            && parts
                .iter()
                .enumerate()
                .all(|(i, a)| !parts[..i].iter().any(|b| a.shows_over(b)))
    }
}

/// Everything the children of node `i` may paint.
fn reach(nodes: &[SceneNode], prepared: &Prepared, extents: &[Rect], i: usize) -> Option<Rect> {
    let kids = prepared.children[i].iter();
    let painting = kids.filter(|&&c| lod::paints(&nodes[c]));
    painting.map(|&c| extents[c]).reduce(|a, b| a.union(b))
}
