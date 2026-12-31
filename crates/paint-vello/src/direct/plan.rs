//! What a scene can do without layers at one band of scales, found by walking it as the encoder
//! does.
use super::edge::{self, Edge};
use super::exact::{exact, Exact};
use super::part::{is_empty, Part};
use super::sweep::{GaveUp, Work};
use super::{blur, glyphs, ink, room, Band, Computed};
use crate::blend::Own;
use crate::cull::Shape;
use crate::encode::is_one;
use crate::missing::{is_missing, Labels};
use crate::paint::Parsed;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::shadow::cast;
use crate::vector::Vector;
use crate::{color, decoration, geometry, image, lod, shadow, stroke, text};
use fagent_layout::SceneNode;
use std::collections::BTreeSet;
use std::sync::Arc;
use vello_common::kurbo::Rect;

/// The side of a device pixel, with a quarter for the renderer's own tolerance.
const PIXEL: f64 = 1.25;

/// Deeper nodes are not painted.
const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    /// Clipping nodes that keep their layer.
    layers: Vec<bool>,
    /// By node, which of its shadows are computed.
    computed: Vec<Computed>,
    /// Texts and vectors that a clip cuts in a layer of their own.
    apart: Vec<bool>,
    exact: Exact,
}

impl Plan {
    pub fn new(
        nodes: &[SceneNode],
        prepared: &Prepared,
        resources: &mut Resources,
        band: Band,
    ) -> Self {
        let mut work = Work::new();
        let pixel = PIXEL / band.scale;
        let exact = exact(nodes, prepared, band.detail(), pixel, &mut work);
        let mut computed = blur::choose(
            nodes,
            |i| lod::paints(&nodes[i]) && !exact.is_steep(i),
            |i| prepared.cached(i, &nodes[i]).get().shadows.to_vec(),
            band,
            &mut work,
        );
        let mut layers = vec![false; nodes.len()];
        for i in 0..nodes.len() {
            layers[i] = exact.is_exact(i);
            if exact.is_steep(i) {
                computed[i] = Computed::None;
            }
        }
        let whole = (!prepared.turns.is_empty())
            .then(|| prepared.missing.labels(nodes, prepared, resources))
            .flatten();
        let mut walk = Walk {
            nodes,
            prepared,
            resources,
            band,
            pixel,
            around: Vec::new(),
            open: Vec::new(),
            computed: &computed,
            layers,
            apart: vec![false; nodes.len()],
            overlap: BTreeSet::new(),
            whole,
            work,
        };
        walk.roots();
        Self {
            layers: walk.layers,
            apart: walk.apart,
            computed,
            exact,
        }
    }

    pub fn keeps_layer(&self, i: usize) -> bool {
        self.layers[i]
    }

    pub fn computed(&self, i: usize) -> Computed {
        self.computed[i]
    }

    pub fn cuts_apart(&self, i: usize) -> bool {
        self.apart[i]
    }

    /// Whether node `i` is drawn as without a plan, but for its shadows.
    pub fn is_exact(&self, i: usize) -> bool {
        self.exact.is_exact(i)
    }

    /// Whether they are too.
    pub fn is_steep(&self, i: usize) -> bool {
        self.exact.is_steep(i)
    }

    pub fn heap_bytes(&self) -> usize {
        self.layers.capacity()
            + self.computed.capacity() * std::mem::size_of::<Computed>()
            + self.apart.capacity()
            + self.exact.nodes.capacity()
            + self.exact.steep.capacity()
    }
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    resources: &'a mut Resources,
    band: Band,
    /// [`blur::choose`].
    computed: &'a [Computed],
    /// In scene px.
    pixel: f64,
    /// The clips that the walk is in.
    around: Vec<Shape>,
    /// The open ones ([`crate::blend`]) that cut what the walk is in part by part, also in the layered
    /// drawing.
    open: Vec<Shape>,
    /// What keeps its layer. Also asked for, so that a walk can be repeated.
    layers: Vec<bool>,
    /// [`Plan::apart`].
    apart: Vec<bool>,
    /// Clips that need a layer because of others they overlap.
    overlap: BTreeSet<usize>,
    /// With the labels of what is missing, where that matters.
    whole: Option<Arc<Labels>>,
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
        if let Some(run) = prepared.masks.run(i) {
            self.masked(i, run, alpha, depth, parts);
            return;
        }
        self.itself(i, alpha, depth, parts);
    }

    /// The siblings `run`, seen through node `i`: one part in a layer, which is off by what is off in them
    /// and in the mask.
    fn masked(&mut self, i: usize, run: &[usize], alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let open = self.enter(true);
        let mut own = Vec::new();
        for &k in run {
            self.node(k, 1.0, depth + 1, &mut own);
        }
        let mut error = self.settle(&own);
        own.clear();
        if !self
            .prepared
            .masks
            .is_clip(i, &self.nodes[i], self.prepared)
        {
            self.itself(i, 1.0, depth, &mut own);
            error += self.settle(&own);
        }
        self.open = open;
        let area = self.prepared.extents[i];
        if !is_empty(area) {
            let layer = Part::solid(area, 0.999 * alpha).uneven();
            parts.push(Part { error, ..layer });
        }
    }

    /// What node `i` with all that is in it draws. One that is turned or repeated is one part, which clips
    /// cut in a layer. Everything in it is drawn as without a plan, but it rounds on what is below it.
    fn itself(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let turns = &self.prepared.turns;
        if !turns.is_one(i) {
            self.upright(i, alpha, depth, parts);
            return;
        }
        let around = (std::mem::take(&mut self.around), self.enter(true));
        let mut own = Vec::new();
        self.upright(i, alpha, depth, &mut own);
        (self.around, self.open) = around;
        let error = self.settle(&own);
        if let Some(places) = turns.places(i) {
            let once = std::mem::take(&mut own);
            own.extend(places.iter().flat_map(|at| {
                once.iter().map(|part| Part {
                    area: at.transform_rect_bbox(part.area),
                    ..*part
                })
            }));
        }
        self.work.ask();
        let steps = edge::deepest(&own, self.pixel, &mut self.work);
        let area = self
            .whole
            .as_ref()
            .map_or(self.prepared.extents[i], |own| own.extents[i]);
        if !is_empty(area) {
            let all = alpha * f64::from(self.nodes[i].opacity);
            let one = Part::solid(area, 0.999 * all).uneven();
            let steps = steps.max(one.steps);
            parts.push(Part {
                steps,
                error,
                ..one
            });
        }
    }

    /// [`Walk::itself`] in its own space.
    fn upright(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        let start = parts.len();
        let all = alpha * f64::from(n.opacity);
        let (lookup, detail) = (prepared.cached(i, n), self.band.detail());
        // Its effect is on one picture, or on one layer until that is made.
        let effect = n.layer_effect().is_some();
        let layer = effect || is_one(nodes, prepared, i, lookup.get(), all < 1.0, detail);
        let alpha = if layer { 1.0 } else { all };
        let open = self.enter(layer);
        self.shadows(i, false, alpha, parts);
        if prepared.blends.seals(i, detail) {
            self.sealed(i, depth, parts);
        } else {
            self.own(i, alpha, parts);
            self.shadows(i, true, alpha, parts);
            self.children(i, alpha, depth, parts);
        }
        self.strokes(i, alpha, parts);
        if layer {
            self.open = open;
            self.layer(parts, start, all);
        }
        // How strong something is that blends or is masked cannot be told from its alpha.
        if effect || n.mask.is_some() || prepared.blends.mode(i).is_some() {
            for layer in &mut parts[start..] {
                *layer = Part {
                    area: prepared.extents[i],
                    core: prepared.extents[i],
                    ..layer.uneven()
                };
            }
        }
    }

    /// The open clips around a `layer` cut it as one, and nothing in it: they are left out in there.
    fn enter(&mut self, layer: bool) -> Vec<Shape> {
        match layer {
            true => std::mem::take(&mut self.open),
            false => Vec::new(),
        }
    }

    /// The layer of node `i` that has its fills and its children.
    fn sealed(&mut self, i: usize, depth: usize, parts: &mut Vec<Part>) {
        let (start, shape) = (parts.len(), Shape::of(&self.nodes[i]));
        let open = self.enter(true);
        self.around.push(shape);
        self.own(i, 1.0, parts);
        self.shadows(i, true, 1.0, parts);
        self.kids(i, 1.0, depth, parts);
        self.around.pop();
        self.open = open;
        self.layer(parts, start, 1.0);
        for layer in &mut parts[start..] {
            layer.area = layer.area.intersect(shape.bounds());
        }
    }

    /// What text node `i` draws. Outlines are only measured where it matters: the walk also comes by
    /// texts that are not drawn.
    fn text(&mut self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        let fill = strength(c.fill(), alpha);
        let line = c.text().0.and_then(|line| strength(line, alpha));
        let under = match decoration::own_color(n) {
            Some(own) => {
                Some((alpha * f64::from(color::alpha(own)), true)).filter(|own| own.0 > 0.0)
            }
            None => fill.filter(|_| n.decoration.is_some()),
        };
        // Glyphs, underlines and an outline. The walk comes by thousands of texts: no list.
        let mut looks = [fill, under, line];
        let Some(first) = fill.or(line).or(under) else {
            return;
        };
        let mut area = ink(n);
        if self.work.is_over() {
            // Every clip keeps its layer.
            parts.push(Part::solid(area, first.0));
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
                    let looked = || looks.iter().flatten();
                    let most = looked().fold(0.0, |most, (own, _)| own.max(most));
                    let even = looked().all(|(_, even)| *even);
                    looks = [Some((most, even)), None, None];
                }
            }
        }
        parts.extend((looks.into_iter().flatten()).map(|look| looking(area, look)));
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
            let part = Part::solid(area, alpha * if even { own } else { 0.999 });
            if even {
                part
            } else {
                part.uneven()
            }
        }));
    }

    /// The shadows that `ink` of node `i`, a text or a vector, casts. They are cut as one, in a layer.
    fn cast_shadows(&self, i: usize, ink: Rect, alpha: f64, parts: &mut Vec<Part>) {
        let shadows = self.nodes[i].cast_shadows();
        let count = shadows.len();
        if count == 0 {
            return;
        }
        // Each may be faint in places, and so may the layer.
        parts.push(Part {
            steps: count as f64 + 0.5,
            ..Part::solid(cast::area(shadows, ink), 0.999 * alpha)
        });
    }

    fn own(&mut self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        if let Some(vector) = self.prepared.vectors.get(i) {
            self.cast_shadows(i, vector.ink, alpha, parts);
        }
        if self.prepared.blends.own(i) == Own::Within {
            let area = self.prepared.vectors.ink(i).unwrap_or(bounds);
            parts.push(Part::solid(area, 0.999 * alpha).uneven());
            return;
        }
        let missing = is_missing(n, self.resources);
        let label = image::placeholder_box(n).filter(|_| missing);
        let label = label.map(|area| Part::solid(area, alpha));
        if n.kind == "text" {
            if missing {
                parts.extend(label);
                return;
            }
            self.cast_shadows(i, room(n), alpha, parts);
            self.text(i, alpha, parts);
            return;
        }
        if let Some(vector) = self.prepared.vectors.get(i) {
            self.vector(i, vector, alpha, parts);
            return;
        }
        if n.backdrop().is_some() {
            // Like an image that may let something through.
            parts.push(Part::solid(bounds, 0.999).uneven());
        }
        // Until that picture is made they are drawn in place of it, and are no stronger.
        let filled = self.prepared.effects.has_fills(i);
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        for fill in c.fills().filter(|fill| fill.is_visible() && !filled) {
            // A gradient is as strong as its strongest stop where it matters, and lets something
            // through when one does.
            let (strength, even) = fill.strength();
            let alpha = alpha * if even { strength } else { 0.999 };
            let radius = geometry::corners(n).largest();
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
        let colors = lookup.get().shadows;
        let (computed, scale) = (self.computed[i], self.band.scale);
        let own: Vec<Part> = (n.shadow.iter().zip(colors))
            .filter(|(s, _)| s.inset == inset)
            .filter_map(|(s, color)| {
                let color = (*color)?;
                let strength = alpha * f64::from(color::alpha(color));
                // The filter is what it is compared with.
                let most = match computed.has(n, s, color, scale) {
                    true => blur::most(n, s, color, self.band),
                    false => 0.0,
                };
                (strength > 0.0).then(|| Part {
                    blur: alpha * most,
                    ..shadow::part(n, s, strength)
                })
            })
            .collect();
        if !computed.needs_filter(n, colors, inset, (self.band.widest, scale)) {
            parts.extend(own);
            return;
        }
        // When one has a filter they are cut as one, in a layer.
        parts.extend(whole(&own, 1.0).map(|all| Part {
            blur: own.iter().map(|part| part.blur).sum(),
            steps: own.iter().map(|part| part.steps).sum::<f64>() + 0.5,
            ..all
        }));
    }

    fn strokes(&self, i: usize, alpha: f64, parts: &mut Vec<Part>) {
        let n = &self.nodes[i];
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        let colors = c.strokes.as_chunks::<4>().0;
        for ((s, colors), paint) in n.strokes().zip(colors).zip(c.stroke_paints()) {
            let sides = colors.iter().flatten().map(|c| color::alpha(*c));
            let sides = alpha * f64::from(sides.fold(0.0, f32::max));
            let look = match paint {
                Some(paint) => strength(paint, alpha),
                None => (sides > 0.0).then_some((sides, true)),
            };
            if let Some((edges, look)) = stroke::edges(n, s).zip(look) {
                parts.push(looking(edges.outer, look));
            }
        }
    }

    fn children(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let prepared = self.prepared;
        if prepared.children[i].is_empty() {
            return;
        }
        let n = &self.nodes[i];
        let shape = Shape::of(n);
        let clips = n.clip && !(self.band.elides && prepared.lod.clip_free(i));
        if !clips {
            self.kids(i, alpha, depth, parts);
            return;
        }
        let start = parts.len();
        if prepared.blends.opens(i, self.band.detail()) {
            self.open.push(shape);
            self.kids(i, alpha, depth, parts);
            self.open.pop();
            // Layered or not, it cuts them one by one: they are off by nothing more for it.
            for part in &mut parts[start..] {
                part.area = part.area.intersect(shape.bounds());
            }
            return;
        }
        self.around.push(shape);
        self.kids(i, alpha, depth, parts);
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

    fn kids(&mut self, i: usize, alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let prepared = self.prepared;
        let kids = &prepared.children[i];
        match prepared.groups.top(i, kids.len()) {
            Some(top) => self.groups(kids, top, alpha, depth, parts),
            None => self.in_order(kids, alpha, depth, parts),
        }
    }

    /// As the encoder does it (`Encoder::in_open`).
    fn in_order(&mut self, kids: &[usize], alpha: f64, depth: usize, parts: &mut Vec<Part>) {
        let prepared = self.prepared;
        if self.open.is_empty() {
            for &k in kids {
                self.node(k, alpha, depth + 1, parts);
            }
            return;
        }
        for (reaches, run) in prepared.blends.runs(kids, self.band.detail()) {
            let area = |&k: &usize| prepared.extents[k].inflate(self.pixel, self.pixel);
            let is_held = |k| self.open.iter().all(|open| open.holds(area(k)));
            let held = run.iter().all(is_held);
            let alone = matches!(run, [k] if prepared.children[*k].is_empty());
            let layer = !reaches && !held && !alone;
            let open = self.enter(!reaches && (held || layer));
            let start = parts.len();
            for &k in run {
                self.node(k, alpha, depth + 1, parts);
            }
            if !open.is_empty() {
                self.open = open;
            }
            if layer {
                self.layer(parts, start, 1.0);
            }
        }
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
                self.in_order(&kids[span.range()], alpha, depth, parts);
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

/// The alpha of what `paint` paints and whether that is the same everywhere, when it is seen.
///
/// A gradient is as strong as its strongest stop where it matters, and lets something through when
/// one does.
fn strength(paint: Parsed<'_>, alpha: f64) -> Option<(f64, bool)> {
    let (own, even) = paint.strength();
    let own = alpha * if even { own } else { 0.999 };
    (own > 0.0 && paint.is_visible()).then_some((own, even))
}

/// Something of [`strength`] `look` over `area`.
fn looking(area: Rect, (alpha, even): (f64, bool)) -> Part {
    let part = Part::solid(area, alpha);
    if even {
        part
    } else {
        part.uneven()
    }
}

/// `parts` as one, drawn with `alpha`.
fn whole(parts: &[Part], alpha: f64) -> Option<Part> {
    let areas = parts.iter().map(|part| part.area);
    let area = areas.reduce(|a, b| a.union(b))?;
    // Its edges, at least, let something through.
    (!is_empty(area)).then_some(Part::solid(area, alpha.min(0.999)))
}
