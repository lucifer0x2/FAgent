//! What a scene can do without layers at one band of scales, found by walking it as the encoder
//! does.
use super::edge::{self, is_empty, Edge, Part};
use super::{blur, ink, is_missing, Band};
use crate::cull::Shape;
use crate::encode::overlaps;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::{color, geometry, image, lod, shadow, stroke, text};
use fagent_layout::{Paint, SceneNode};
use vello_common::kurbo::Rect;

/// How far a pixel may be from the layered drawing in all, in 255ths: the project's pixel
/// comparisons count those that are further.
const MOST: f64 = 8.0;

/// The side of a device pixel, with a quarter for the renderer's own tolerance.
const PIXEL: f64 = 1.25;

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
    pub fn new(
        nodes: &[SceneNode],
        prepared: &Prepared,
        resources: &mut Resources,
        band: Band,
    ) -> Self {
        let errors = blur::choose(
            nodes,
            |i| lod::paints(&nodes[i]),
            |i| prepared.cached(i, &nodes[i]).get().shadows.to_vec(),
            band,
        );
        let mut walk = Walk {
            nodes,
            prepared,
            resources,
            band,
            pixel: PIXEL / band.scale,
            around: Vec::new(),
            errors: &errors,
            layers: vec![false; nodes.len()],
            overlap: Vec::new(),
        };
        walk.roots();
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
    resources: &'a mut Resources,
    band: Band,
    /// [`blur::choose`].
    errors: &'a [Option<f64>],
    /// In scene px.
    pixel: f64,
    /// The clips that the walk is in.
    around: Vec<Shape>,
    /// What keeps its layer. Also asked for, so that a walk can be repeated.
    layers: Vec<bool>,
    /// Clips that need a layer because of others they overlap.
    overlap: Vec<usize>,
}

impl Walk<'_> {
    fn roots(&mut self) {
        /// Each walk settles the clips it finds. More than two are rare.
        const WALKS: usize = 8;
        let prepared = self.prepared;
        for _ in 0..WALKS {
            let mut parts = Vec::new();
            for &root in &prepared.roots {
                parts.extend(self.node(root, 0));
            }
            self.settle(&parts);
            if self.overlap.is_empty() {
                return;
            }
            for clip in self.overlap.drain(..) {
                self.layers[clip] = true;
            }
        }
        self.layers.fill(true);
    }

    /// How far `parts`, which nothing around them cuts one by one, are off. Clips that overlap
    /// are each fine on their own; if they are not together, they get their layers.
    fn settle(&mut self, parts: &[Part]) -> f64 {
        let (error, clips) = edge::overlapping(parts, self.pixel, MOST);
        self.overlap.extend(clips);
        error
    }

    /// `parts` in a layer of their own, drawn with `alpha`.
    fn layer(&mut self, parts: &[Part], alpha: f64) -> Option<Part> {
        let error = self.settle(parts);
        let layer = whole(parts, alpha)?;
        Some(Part { error, ..layer })
    }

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
            return vec![Part::filled(Rect::new(x0, y0, x1, y1), 0.0, alpha)];
        }
        let mut parts = Vec::new();
        self.shadows(i, false, &mut parts);
        self.own(i, &mut parts);
        self.shadows(i, true, &mut parts);
        self.children(i, depth, &mut parts);
        self.strokes(i, &mut parts);
        let fill = prepared.cached(i, n).get().fill;
        if n.opacity < 1.0 && overlaps(nodes, prepared, i, fill) {
            return self
                .layer(&parts, f64::from(n.opacity))
                .into_iter()
                .collect();
        }
        parts
    }

    /// What text node `n` covers. Outlines are only measured where it matters: the walk also comes
    /// by texts that are not drawn.
    fn text(&mut self, n: &SceneNode) -> Rect {
        let ink = ink(n);
        let size = f64::from(n.font_size);
        let room = ink.inflate(size, size);
        let font = n.font_id.as_ref();
        match font.and_then(|id| self.resources.fonts.get_mut(id)) {
            Some(font) if !self.around.iter().all(|clip| clip.holds(room)) => {
                ink.union(text::extent(n, font))
            }
            _ => ink,
        }
    }

    fn own(&mut self, i: usize, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        let missing = is_missing(n, self.resources);
        let label = image::placeholder_box(n).filter(|_| missing);
        let label = label.map(|area| Part::solid(area, 1.0));
        if n.kind == "text" {
            if missing {
                parts.extend(label);
                return;
            }
            let all = Part::solid(self.text(n), 1.0);
            parts.push(all);
            if n.decoration.is_some() {
                parts.push(all);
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
            let corners = geometry::corners(n);
            let radius = corners.iter().flatten().fold(0.0, |m, &v| v.max(m));
            let radius = radius.min(bounds.width() / 2.0).min(bounds.height() / 2.0);
            let fill = Part::filled(bounds, radius, alpha);
            parts.push(if solid || alpha >= 1.0 {
                fill
            } else {
                fill.uneven()
            });
        }
        if n.kind == "image" {
            // It may let its fill through, or the placeholder may.
            parts.push(Part::solid(bounds, 0.999).uneven());
            parts.extend(label);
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
            // Those of a filter are cut as one, in a layer.
            None => parts.extend(whole(&own, 1.0).map(|all| Part {
                steps: own.iter().map(|part| part.steps).sum::<f64>() + 0.5,
                ..all
            })),
            Some(error) => {
                if let Some(first) = own.first_mut() {
                    first.blur = error;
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
        let n = &self.nodes[i];
        let shape = Shape::of(n);
        let clips = n.clip && !(self.band.elides && prepared.lod.clip_free(i));
        if clips {
            self.around.push(shape);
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
        if !clips {
            parts.extend(inner);
            return;
        }
        self.around.pop();
        let edge = if self.layers[i] {
            None
        } else {
            self.without_layer(&shape, &inner)
        };
        let Some(edge) = edge else {
            self.layers[i] = true;
            let layer = self.layer(&inner, 1.0);
            parts.extend(layer.map(|layer| Part {
                area: layer.area.intersect(shape.bounds()),
                ..layer
            }));
            return;
        };
        parts.extend(inner.into_iter().filter_map(|part| part.cut(&shape, i)));
        parts.extend(edge::marks(&shape, i, &edge));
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
                parts.push(Part::filled(groups.rect(g), 0.0, groups.alpha(g)));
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

    /// The edge of `shape` when it cuts `parts` one by one; `None` when that may show.
    fn without_layer(&self, shape: &Shape, parts: &[Part]) -> Option<Edge> {
        let edge = edge::error(shape, parts, self.pixel);
        let fits = edge.total <= MOST && edge::anywhere(parts, self.pixel) <= MOST;
        fits.then_some(edge)
    }
}

/// `parts` as one, drawn with `alpha`.
fn whole(parts: &[Part], alpha: f64) -> Option<Part> {
    let areas = parts.iter().map(|part| part.area);
    let area = areas.reduce(|a, b| a.union(b))?;
    // Its edges, at least, let something through.
    (!is_empty(area)).then_some(Part::solid(area, alpha.min(0.999)))
}
