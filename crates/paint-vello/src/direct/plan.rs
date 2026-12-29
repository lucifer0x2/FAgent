//! What a scene can do without layers at one band of scales, found by walking it as the encoder
//! does.
use super::edge::{self, Edge};
use super::part::{is_empty, Part};
use super::sweep::{GaveUp, Work};
use super::{blur, glyphs, ink, room, Band};
use crate::cull::Shape;
use crate::encode::overlaps;
use crate::missing::is_missing;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::vector::Vector;
use crate::{color, decoration, geometry, image, lod, shadow, stroke, text};
use fagent_layout::{Paint, SceneNode};
use std::collections::BTreeSet;
use vello_common::kurbo::Rect;
use vello_common::peniko::Color;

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
    /// Texts and vectors that a clip cuts in a layer of their own.
    apart: Vec<bool>,
}

impl Plan {
    pub fn new(
        nodes: &[SceneNode],
        prepared: &Prepared,
        resources: &mut Resources,
        band: Band,
    ) -> Self {
        let mut work = Work::new();
        let computed = blur::choose(
            nodes,
            |i| lod::paints(&nodes[i]),
            |i| prepared.cached(i, &nodes[i]).get().shadows.to_vec(),
            band,
            &mut work,
        );
        let mut walk = Walk {
            nodes,
            prepared,
            resources,
            band,
            pixel: PIXEL / band.scale,
            around: Vec::new(),
            computed: &computed,
            layers: vec![false; nodes.len()],
            apart: vec![false; nodes.len()],
            overlap: BTreeSet::new(),
            work,
        };
        walk.roots();
        Self {
            layers: walk.layers,
            apart: walk.apart,
            computed,
        }
    }

    pub fn keeps_layer(&self, i: usize) -> bool {
        self.layers[i]
    }

    pub fn computes_shadows(&self, i: usize) -> bool {
        self.computed[i]
    }

    pub fn cuts_apart(&self, i: usize) -> bool {
        self.apart[i]
    }

    pub fn heap_bytes(&self) -> usize {
        self.layers.capacity() + self.computed.capacity() + self.apart.capacity()
    }
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    resources: &'a mut Resources,
    band: Band,
    /// [`blur::choose`].
    computed: &'a [bool],
    /// In scene px.
    pixel: f64,
    /// The clips that the walk is in.
    around: Vec<Shape>,
    /// What keeps its layer. Also asked for, so that a walk can be repeated.
    layers: Vec<bool>,
    /// [`Plan::apart`].
    apart: Vec<bool>,
    /// Clips that need a layer because of others they overlap.
    overlap: BTreeSet<usize>,
    work: Work,
}

impl Walk<'_> {
    fn roots(&mut self) {
        /// Each walk settles the clips it finds. More than two are rare.
        const WALKS: usize = 8;
        let prepared = self.prepared;
        for _ in 0..WALKS {
            let mut parts = Vec::new();
            for &root in &prepared.roots {
                self.node(root, 1.0, 0, &mut parts);
            }
            self.settle(&parts);
            // Without an answer to everything none is safe.
            if self.work.is_over() {
                break;
            }
            if self.overlap.is_empty() {
                return;
            }
            for clip in std::mem::take(&mut self.overlap) {
                self.layers[clip] = true;
            }
        }
        self.layers.fill(true);
    }

    /// How far `parts`, which nothing around them cuts one by one, are off. Clips that overlap
    /// are each fine on their own; if they are not together, they get their layers.
    fn settle(&mut self, parts: &[Part]) -> f64 {
        self.work.ask();
        let (error, clips) = edge::overlapping(parts, self.pixel, &mut self.work);
        self.overlap.extend(clips);
        error
    }

    /// Makes the parts from `start` on one, in a layer of its own that is drawn with `alpha`.
    fn layer(&mut self, parts: &mut Vec<Part>, start: usize, alpha: f64) {
        let error = self.settle(&parts[start..]);
        let layer = whole(&parts[start..], alpha);
        parts.truncate(start);
        parts.extend(layer.map(|layer| Part { error, ..layer }));
    }

    /// Appends what node `i` draws into the layer around it, in order. `alpha` is the opacity of the
    /// nodes around it that have no layer for it.
    fn node(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        if depth > MAX_DEPTH || !lod::paints(n) {
            return;
        }
        let lod = &prepared.lod;
        if f64::from(lod.longest(i)) * self.band.lod_scale < self.band.collapse {
            let [x0, y0, x1, y1] = lod.rect(i).map(f64::from);
            let alpha = alpha * f64::from(lod.premul(i)[3]);
            parts.push(Part::filled(Rect::new(x0, y0, x1, y1), 0.0, alpha));
            return;
        }
        let start = parts.len();
        let all = alpha * f64::from(n.opacity);
        let fill = prepared.cached(i, n).get().fill;
        let layer = all < 1.0 && overlaps(nodes, prepared, i, fill);
        let alpha = if layer { 1.0 } else { all };
        self.shadows(i, false, alpha, parts);
        self.own(i, alpha, parts);
        self.shadows(i, true, alpha, parts);
        self.children(i, alpha, depth, parts);
        self.strokes(i, alpha, parts);
        if layer {
            self.layer(parts, start, all);
        }
    }

    /// What text node `i` draws. Outlines are only measured where it matters: the walk also comes by
    /// texts that are not drawn.
    fn text(&mut self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let shown = |color: Option<Color>| {
            let alpha = alpha * f64::from(color.map_or(0.0, color::alpha));
            Some(alpha).filter(|alpha| *alpha > 0.0)
        };
        let fill = shown(self.prepared.cached(i, n).get().fill);
        let under = match decoration::own_color(n) {
            Some(own) => shown(Some(own)),
            None => fill.filter(|_| n.decoration.is_some()),
        };
        // Glyphs and underlines. The walk comes by thousands of texts: no list.
        let mut looks = [fill, under];
        let Some(first) = fill.or(under) else {
            return;
        };
        let mut area = ink(n);
        if self.work.is_over() {
            // Every clip keeps its layer.
            parts.push(Part::solid(area, first));
            return;
        }
        let room = room(n);
        let font = n.font_id.as_ref();
        let font = font.and_then(|id| self.resources.fonts.get_mut(id));
        if let Some(font) = font.filter(|_| !self.around.iter().all(|clip| clip.holds(room))) {
            let glyphs = n.lines.iter().map(|line| line.text.len()).sum::<usize>();
            // Shaping, if it was not drawn yet.
            let _ = self.work.spend(100 * glyphs);
            let measured = text::extent(n, font);
            area = area.union(measured);
            let near = measured.inflate(self.pixel, self.pixel);
            let cut: Vec<Shape> = self
                .around
                .iter()
                .filter(|c| !c.holds(near))
                .copied()
                .collect();
            if !cut.is_empty() {
                self.work.ask();
                let (pixel, work) = (self.pixel, &mut self.work);
                // One part in its layer.
                self.apart[i] = looks.iter().flatten().count() > 1
                    || glyphs::meet_at_an_edge(n, font, &cut, pixel, work).unwrap_or(true);
                if self.apart[i] {
                    let most = looks.iter().flatten().fold(0.0, |most, own| own.max(most));
                    looks = [Some(most), None];
                }
            }
        }
        let looks = looks.into_iter().flatten();
        parts.extend(looks.map(|alpha| Part::solid(area, alpha)));
    }

    /// What vector `i` draws: each fill and stroke for itself, or all of them as one part in a layer
    /// of their own where a clip's edge crosses them, as with the lines of a text.
    fn vector(&mut self, i: usize, vector: &Vector, alpha: f64, parts: &mut Vec<Part>) {
        let near = vector.ink.inflate(self.pixel, self.pixel);
        let cut = !self.around.iter().all(|clip| clip.holds(near));
        self.apart[i] = cut && vector.count() > 1;
        if self.apart[i] {
            parts.push(Part::solid(vector.ink, 0.999 * alpha));
            return;
        }
        parts.extend(vector.parts().map(|(area, own, even)| {
            let own = f64::from(own);
            let even = even || own >= 1.0;
            let part = Part::solid(area, alpha * if even { own } else { 0.999 });
            if even {
                part
            } else {
                part.uneven()
            }
        }));
    }

    fn own(&mut self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        let missing = is_missing(n, self.resources);
        let label = image::placeholder_box(n).filter(|_| missing);
        let label = label.map(|area| Part::solid(area, alpha));
        if n.kind == "text" {
            if missing {
                parts.extend(label);
                return;
            }
            self.text(i, alpha, parts);
            return;
        }
        if let Some(vector) = self.prepared.vectors.get(i) {
            self.vector(i, vector, alpha, parts);
            return;
        }
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        if color::visible(&n.fill, c.fill) {
            let fill = match &n.fill {
                Paint::Solid(_) => c.fill.map_or(0.0, color::alpha),
                Paint::Gradient(_) => {
                    let alphas = c.stops.iter().flatten().map(|c| color::alpha(*c));
                    alphas.fold(1.0, f32::min)
                }
            };
            // A gradient is as strong as its strongest stop where it matters, and lets something
            // through when one does.
            let fill = f64::from(fill);
            let even = matches!(n.fill, Paint::Solid(_)) || fill >= 1.0;
            let alpha = alpha * if even { fill } else { 0.999 };
            let corners = geometry::corners(n);
            let radius = corners.iter().flatten().fold(0.0, |m, &v| v.max(m));
            let radius = radius.min(bounds.width() / 2.0).min(bounds.height() / 2.0);
            let part = Part::filled(bounds, radius, alpha);
            parts.push(if even { part } else { part.uneven() });
        }
        if n.kind == "image" {
            // It may let its fill through, or the placeholder may.
            parts.push(Part::solid(bounds, 0.999 * alpha).uneven());
            parts.extend(label);
        }
    }

    fn shadows(&self, i: usize, inset: bool, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let shadows = n.shadow.iter().zip(lookup.get().shadows);
        let own: Vec<Part> = shadows
            .filter(|(s, _)| s.inset == inset)
            .filter_map(|(s, color)| {
                let color = (*color)?;
                let strength = alpha * f64::from(color::alpha(color));
                (strength > 0.0).then(|| Part {
                    blur: alpha * blur::most(n, s, color, self.band),
                    ..shadow::part(n, s, strength)
                })
            })
            .collect();
        if self.computed[i] {
            parts.extend(own);
            return;
        }
        // Those of a filter are cut as one, in a layer.
        parts.extend(whole(&own, 1.0).map(|all| Part {
            steps: own.iter().map(|part| part.steps).sum::<f64>() + 0.5,
            ..all
        }));
    }

    fn strokes(&self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let colors = lookup.get().strokes.as_chunks::<4>().0;
        for (s, colors) in n.strokes().zip(colors) {
            let strongest = colors.iter().flatten().map(|c| color::alpha(*c));
            let strongest = alpha * f64::from(strongest.fold(0.0, f32::max));
            if let Some(edges) = stroke::edges(n, s).filter(|_| strongest > 0.0) {
                parts.push(Part::solid(edges.outer, strongest));
            }
        }
    }

    fn children(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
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
        let start = parts.len();
        match prepared.groups.top(i, kids.len()) {
            Some(top) => self.groups(kids, top, alpha, depth, parts),
            None => {
                for &k in kids {
                    self.node(k, alpha, depth + 1, parts);
                }
            }
        }
        if !clips {
            return;
        }
        self.around.pop();
        let edge = match self.layers[i] {
            true => None,
            false => self.without_layer(&shape, &parts[start..]),
        };
        let Some(edge) = edge else {
            self.layers[i] = true;
            self.layer(parts, start, 1.0);
            for layer in &mut parts[start..] {
                layer.area = layer.area.intersect(shape.bounds());
            }
            return;
        };
        let mut kept = start;
        for at in start..parts.len() {
            if let Some(part) = parts[at].cut(&shape, i) {
                parts[kept] = part;
                kept += 1;
            }
        }
        parts.truncate(kept);
        parts.extend(edge::marks(&shape, i, &edge));
    }

    fn groups(
        &mut self,
        kids: &[usize],
        range: std::ops::Range<usize>,
        alpha: f64,
        depth: usize,
        parts: &mut Vec<Part>,
    ) {
        let groups = &self.prepared.groups;
        for g in range {
            if f64::from(groups.longest(g)) * self.band.lod_scale < self.band.collapse {
                parts.push(Part::filled(groups.rect(g), 0.0, alpha * groups.alpha(g)));
                continue;
            }
            let span = groups.span(g);
            if span.leaf {
                for &k in &kids[span.range()] {
                    self.node(k, alpha, depth + 1, parts);
                }
            } else {
                self.groups(kids, span.range(), alpha, depth, parts);
            }
        }
    }

    /// The edge of `shape` when it cuts `parts` one by one; `None` when that may show, or when
    /// finding out takes too long.
    fn without_layer(&mut self, shape: &Shape, parts: &[Part]) -> Option<Edge> {
        self.work.ask();
        let (pixel, work) = (self.pixel, &mut self.work);
        let mut edge = || -> Result<Option<Edge>, GaveUp> {
            let edge = edge::error(shape, parts, pixel, work)?;
            Ok(match edge {
                Some(edge) if edge::fits(parts, pixel, work)? => Some(edge),
                _ => None,
            })
        };
        edge().unwrap_or(None)
    }
}

/// `parts` as one, drawn with `alpha`.
fn whole(parts: &[Part], alpha: f64) -> Option<Part> {
    let areas = parts.iter().map(|part| part.area);
    let area = areas.reduce(|a, b| a.union(b))?;
    // Its edges, at least, let something through.
    (!is_empty(area)).then_some(Part::solid(area, alpha.min(0.999)))
}
