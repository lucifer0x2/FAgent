//! What a scene can do without layers at one band of scales, found by walking it as the encoder
//! does.
use super::edge::{self, is_empty, Part};
use super::{blur, ink, Band};
use crate::cull::Shape;
use crate::encode::overlaps;
use crate::prepared::Prepared;
use crate::{color, geometry, lod, shadow, stroke};
use fagent_layout::{Paint, SceneNode};
use vello_common::kurbo::Rect;

/// How far a pixel may be from the layered drawing in all, in 255ths: the project's pixel
/// comparisons count those that are further.
const MOST: f64 = 8.0;

/// Deeper nodes are not painted.
const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    /// Clipping nodes that keep their layer.
    layers: Vec<bool>,
    /// Nodes whose shadows are computed.
    computed: Vec<bool>,
}

impl Plan {
    pub fn new(nodes: &[SceneNode], prepared: &Prepared, band: Band) -> Self {
        let errors = blur::choose(
            nodes,
            |i| lod::paints(&nodes[i]),
            |i| prepared.cached(i, &nodes[i]).get().shadows.to_vec(),
            band,
        );
        let mut walk = Walk {
            nodes,
            prepared,
            band,
            errors: &errors,
            layers: vec![false; nodes.len()],
        };
        for &root in &prepared.roots {
            walk.node(root, 0);
        }
        Self {
            layers: walk.layers,
            computed: errors.iter().map(Option::is_some).collect(),
        }
    }

    pub fn keeps_layer(&self, i: usize) -> bool {
        self.layers[i]
    }

    pub fn computes_shadows(&self, i: usize) -> bool {
        self.computed[i]
    }

    pub fn heap_bytes(&self) -> usize {
        self.layers.capacity() + self.computed.capacity()
    }
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    band: Band,
    /// [`blur::choose`].
    errors: &'a [Option<f64>],
    layers: Vec<bool>,
}

impl Walk<'_> {
    /// What node `i` draws into the layer around it, in order.
    fn node(&mut self, i: usize, depth: usize) -> Vec<Part> {
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        if depth > MAX_DEPTH || !lod::paints(n) {
            return Vec::new();
        }
        let lod = &prepared.lod;
        if f64::from(lod.longest(i)) * self.band.lod_scale < self.band.collapse {
            let [x0, y0, x1, y1] = lod.rect(i).map(f64::from);
            let alpha = f64::from(lod.premul(i)[3]);
            return vec![Part::solid(Rect::new(x0, y0, x1, y1), alpha)];
        }
        let mut parts = Vec::new();
        self.shadows(i, false, &mut parts);
        self.own(i, &mut parts);
        self.shadows(i, true, &mut parts);
        self.children(i, depth, &mut parts);
        self.strokes(i, &mut parts);
        let fill = prepared.cached(i, n).get().fill;
        if n.opacity < 1.0 && overlaps(nodes, prepared, i, fill) {
            return whole(&parts, f64::from(n.opacity)).into_iter().collect();
        }
        parts
    }

    fn own(&self, i: usize, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        if n.kind == "text" {
            parts.push(Part::solid(ink(n), 1.0));
            if n.decoration.is_some() {
                parts.push(Part::solid(ink(n), 1.0));
            }
            return;
        }
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        if color::visible(&n.fill, c.fill) {
            let alpha = match &n.fill {
                Paint::Solid(_) => c.fill.map_or(0.0, color::alpha),
                Paint::Gradient(_) => {
                    let alphas = c.stops.iter().flatten().map(|c| color::alpha(*c));
                    alphas.fold(1.0, f32::min)
                }
            };
            // A gradient is as strong as its strongest stop where it matters, and lets something
            // through when one does.
            let alpha = f64::from(alpha);
            let solid = matches!(n.fill, Paint::Solid(_));
            let alpha = if solid || alpha >= 1.0 { alpha } else { 0.999 };
            parts.push(Part::solid(bounds, alpha));
        }
        if n.kind == "image" {
            // It may let its fill through, or the placeholder may.
            parts.push(Part::solid(bounds, 0.999));
        }
    }

    fn shadows(&self, i: usize, inset: bool, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let shadows = n.shadow.iter().zip(lookup.get().shadows);
        let mut own: Vec<Part> = shadows
            .filter(|(s, _)| s.inset == inset)
            .filter_map(|(s, color)| {
                let alpha = f64::from(color::alpha((*color)?));
                (alpha > 0.0).then(|| shadow::part(n, s, alpha))
            })
            .collect();
        match self.errors[i] {
            // The filter's layers are cut as one.
            None => parts.extend(whole(&own, 1.0)),
            Some(error) => {
                if let Some(first) = own.first_mut() {
                    first.error = error;
                }
                parts.extend(own);
            }
        }
    }

    fn strokes(&self, i: usize, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let colors = lookup.get().strokes.as_chunks::<4>().0;
        for (s, colors) in n.strokes().zip(colors) {
            let strongest = colors.iter().flatten().map(|c| color::alpha(*c));
            let strongest = f64::from(strongest.fold(0.0, f32::max));
            if let Some(edges) = stroke::edges(n, s).filter(|_| strongest > 0.0) {
                parts.push(Part::solid(edges.outer, strongest));
            }
        }
    }

    fn children(&mut self, i: usize, depth: usize, parts: &mut Vec<Part>) {
        let prepared = self.prepared;
        let kids = &prepared.children[i];
        if kids.is_empty() {
            return;
        }
        let mut inner = Vec::new();
        match prepared.groups.top(i, kids.len()) {
            Some(top) => self.groups(kids, top, depth, &mut inner),
            None => {
                for &k in kids {
                    inner.extend(self.node(k, depth + 1));
                }
            }
        }
        let n = &self.nodes[i];
        if !n.clip {
            parts.extend(inner);
            return;
        }
        let bounds = geometry::rect(&n.bounds);
        let free = self.band.elides && prepared.lod.clip_free(i);
        if !free && self.shows(&Shape::of(n), &inner) {
            self.layers[i] = true;
            inner = whole(&inner, 1.0).into_iter().collect();
        }
        parts.extend(inner.into_iter().filter_map(|part| part.within(bounds)));
    }

    fn groups(
        &mut self,
        kids: &[usize],
        range: std::ops::Range<usize>,
        depth: usize,
        parts: &mut Vec<Part>,
    ) {
        let groups = &self.prepared.groups;
        for g in range {
            if f64::from(groups.longest(g)) * self.band.lod_scale < self.band.collapse {
                parts.push(Part::solid(groups.rect(g), groups.alpha(g)));
                continue;
            }
            let span = groups.span(g);
            if span.leaf {
                for &k in &kids[span.range()] {
                    parts.extend(self.node(k, depth + 1));
                }
            } else {
                self.groups(kids, span.range(), depth, parts);
            }
        }
    }

    /// Whether it may show that `parts` are drawn without the layer that `shape` cuts.
    fn shows(&self, shape: &Shape, parts: &[Part]) -> bool {
        // A quarter for the renderer's own tolerance.
        let pixel = 1.25 / self.band.scale;
        let rounding = edge::ROUNDING * edge::translucent(parts) as f64;
        rounding > MOST || edge::error(shape, parts, pixel) > MOST
    }
}

/// `parts` in a layer of their own, drawn with `alpha`.
fn whole(parts: &[Part], alpha: f64) -> Option<Part> {
    let area = parts
        .iter()
        .map(|part| part.area)
        .reduce(|a, b| a.union(b))?;
    let error = parts.iter().map(|part| part.error).sum::<f64>();
    // Its edges, at least, let something through.
    let alpha = alpha.min(0.999);
    (!is_empty(area)).then_some(Part {
        error: error.min(blur::MOST),
        ..Part::solid(area, alpha)
    })
}
