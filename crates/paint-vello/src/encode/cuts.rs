//! Clips while encoding: a layer around the children, or cuts of single parts where the
//! [`crate::direct::Plan`] allows it.
use super::Encoder;
use crate::cull::Shape;
use crate::direct::{self, Computed, Plan};
use crate::missing::is_missing;
use crate::paint::Images;
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::shadow::cast;
use crate::vector::Vector;
use crate::{geometry, image, mask, shadow, stroke, text};
use fagent_layout::SceneNode;
use vello_common::kurbo::Rect;

/// A clipping node around the one that is drawn, which has no layer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clip {
    node: usize,
    shape: Shape,
    /// Not even in the layered drawing: something in it blends with what is behind it.
    open: bool,
}

impl Clip {
    /// Then so are all around it: nothing in a clip that is not has to do with what is behind that.
    pub fn is_open(&self) -> bool {
        self.open
    }
}

/// What cuts a part until it is painted.
#[derive(Clone, Copy, Debug, Default)]
#[must_use = "it has to end"]
pub(super) struct Held {
    clips: usize,
    layers: usize,
}

impl Held {
    pub fn end<P: Painter>(self, p: &mut P) {
        (0..self.clips).for_each(|_| p.pop_clip());
        (0..self.layers).for_each(|_| p.pop_layer());
    }
}

impl Encoder<'_> {
    /// The children of node `i`, which clips them.
    pub(super) fn clipped_children<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
        depth: usize,
    ) {
        let n = &self.nodes[i];
        // A clip that cannot cut anything is skipped when the caller allows it.
        if self.options.elide_clips && self.prepared.lod.clip_free(i) {
            self.children(p, i, alpha, depth);
            return;
        }
        if n.bounds.width <= 0.0 || n.bounds.height <= 0.0 {
            return;
        }
        let open = self.prepared.blends.opens(i, self.detail());
        if open || self.plan(i).is_some_and(|plan| !plan.keeps_layer(i)) {
            self.clipping(i, open, |e| e.children(p, i, alpha, depth));
            return;
        }
        // What the layer leaves is one part for the clips around it.
        let held = self.cut(p, i, true, |e| e.kept(i));
        let around = std::mem::take(&mut self.cut);
        self.stats.layers += 1;
        p.push_clip_layer(c.path());
        self.children(p, i, alpha, depth);
        p.pop_layer();
        self.cut = around;
        held.end(p);
    }

    /// Has the shape of node `i` cut everything that `draw` paints, part by part.
    pub(super) fn clipping(&mut self, i: usize, open: bool, draw: impl FnOnce(&mut Self)) {
        let (node, shape) = (i, Shape::of(&self.nodes[i]));
        self.cut.push(Clip { node, shape, open });
        draw(self);
        self.cut.pop();
    }

    /// Has `draw` paint each of `kids`, which only open clips are around.
    pub(super) fn in_open<P: Painter>(
        &mut self,
        p: &mut P,
        kids: &[usize],
        draw: impl Fn(&mut Self, &mut P, usize),
    ) {
        let prepared = self.prepared;
        for (reaches, run) in prepared.blends.runs(kids, self.detail()) {
            let area = self.extent_of(run);
            let alone = matches!(run, [k] if prepared.children[*k].is_empty());
            if reaches || alone && self.is_open(|| area) {
                run.iter().for_each(|&k| draw(self, p, k));
                continue;
            }
            // What no clip cuts has nothing more to do with them.
            let held = self.cut_area(p, true, area);
            let around = std::mem::take(&mut self.cut);
            run.iter().for_each(|&k| draw(self, p, k));
            self.cut = around;
            held.end(p);
        }
    }

    pub(super) fn outer_shadows<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let n = &self.nodes[i];
        let mut outer = n.shadow.iter().filter(|s| !s.inset).peekable();
        if outer.peek().is_none() {
            return;
        }
        if outer.clone().any(|s| !s.blend_mode.is_normal()) {
            self.shadows_apart(p, i, c, alpha, false);
            return;
        }
        let mut how = self.shadows(i);
        let area = || shadow::extent(n);
        let layered = self.has_filter(i, c, false) || outer.nth(1).is_some() && self.is_open(area);
        // A single clip without round corners cuts them by ending the area they are drawn in.
        if let ([clip], false) = (self.cut.as_slice(), layered) {
            how.within = clip.shape.as_rect();
        }
        let held = match how.within {
            Some(_) => Held::default(),
            None => self.cut(p, i, layered, |_| area()),
        };
        self.stats.layers += shadow::paint(p, n, c, alpha, false, how);
        held.end(p);
    }

    /// The shadows of node `i`, a text or a vector; bars that stand for glyphs have none.
    pub(super) fn cast_shadows<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let n = &self.nodes[i];
        let id = n.font_id.as_ref();
        let there = id.is_some_and(|id| self.resources.fonts.contains_key(id));
        let glyphs = n.kind == "text" && there && !self.options.is_greek(n, self.device_scale);
        let vector = self.prepared.vectors.get(i);
        if !glyphs && vector.is_none() {
            return;
        }
        let how = self.shadows(i);
        let area = |e: &mut Self| {
            let font = id.and_then(|id| e.resources.fonts.get_mut(id));
            let ink = vector.map(|vector| vector.ink);
            let ink = ink.or(font.map(|font| text::extent(n, font)));
            cast::area(n.cast_shadows(), ink.unwrap_or(Rect::ZERO))
        };
        let (view, lines) = (self.view(), self.lines_in_view(n));
        let target = self.target();
        let draw = |e: &mut Self, p: &mut P, how| {
            if let Some(vector) = vector {
                e.stats.layers += vector.shadows(p, n, c.text().1, alpha, how, view);
            } else if let Some(font) = id.and_then(|id| e.resources.fonts.get_mut(id)) {
                let drawing = text::Drawing {
                    images: &Images::new(&e.resources.images, e.prepared, target),
                    alpha,
                    camera: e.camera,
                    screen: e.screen,
                    view: lines,
                };
                e.stats.layers += text::shadows(p, n, c, font, drawing, how, view);
            }
        };
        if n.cast_shadows().iter().any(|s| !s.blend_mode.is_normal()) {
            let area = area(self);
            for (k, s) in n.cast_shadows().iter().enumerate().rev() {
                let only = Some(k);
                self.part(p, i, s.blend_mode, (true, area), |e, p| {
                    draw(e, p, shadow::How { only, ..how });
                });
            }
            return;
        }
        // The plan counts them as one part in a layer.
        let held = self.cut(p, i, true, area);
        draw(self, p, how);
        held.end(p);
    }

    /// Cuts what node `i` paints under its children, without its outer shadows.
    pub(super) fn cut_own<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>) -> Held {
        let n = &self.nodes[i];
        let inset = n.shadow.iter().any(|s| s.inset);
        // The cells of a placeholder's label meet: they are one part only in a layer.
        let missing = is_missing(n, self.resources);
        let apart = self.plan(i).is_some_and(|plan| plan.cuts_apart(i));
        // The plan measures a text for every clip that is this close, and counts on its cut.
        let near = match n.kind.as_str() {
            "text" => self.extent(i).union(direct::room(n)),
            _ => self.extent(i),
        };
        let vector = self.prepared.vectors.get(i);
        let layered = missing
            || apart
            // An outline and what it is around are two parts.
            || n.text_stroke.is_some()
            || inset && self.has_filter(i, c, true)
            || n.kind == "image" && !self.is_direct(i)
            || c.fills().any(|fill| fill.has_layers())
            || vector.is_some_and(Vector::has_layers)
            || self.is_open(|| near) && has_many(n, c, vector);
        self.cut_near(p, near, layered, |e| e.own_extent(i, n))
    }

    pub(super) fn cut_strokes<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>) -> Held {
        let n = &self.nodes[i];
        let area = || stroke::extent(n);
        let many = n.strokes().nth(1).is_some() && self.is_open(area);
        let layered = many
            || !n.strokes().all(stroke::is_ring)
            || c.stroke_paints().flatten().any(|paint| paint.has_layers());
        self.cut(p, i, layered, |_| area())
    }

    /// Cuts what node `i` paints next, over `area`, by the clips around it that cut any of it:
    /// with layers when it brings its own, which a clip would cut twice.
    pub(super) fn cut<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        layered: bool,
        area: impl FnOnce(&mut Self) -> Rect,
    ) -> Held {
        let near = self.extent(i);
        self.cut_near(p, near, layered, area)
    }

    /// [`Encoder::cut`] of something in `near`: only a clip that cuts that asks for its `area`.
    fn cut_near<P: Painter>(
        &mut self,
        p: &mut P,
        near: Rect,
        layered: bool,
        area: impl FnOnce(&mut Self) -> Rect,
    ) -> Held {
        if self.cut.is_empty() || !self.is_cut(layered, near) {
            return Held::default();
        }
        let area = area(self);
        self.cut_area(p, layered, area)
    }

    /// [`Encoder::cut`] of something over `area`.
    pub(super) fn cut_area<P: Painter>(&mut self, p: &mut P, layered: bool, area: Rect) -> Held {
        let mut held = Held::default();
        for clip in &self.cut {
            if !self.cuts(layered, area, clip.shape) {
                continue;
            }
            let shape = self.prepared.cached(clip.node, &self.nodes[clip.node]);
            if layered {
                held.layers += 1;
                self.stats.layers += 1;
                p.push_clip_layer(shape.get().path());
            } else {
                held.clips += 1;
                self.stats.cuts += 1;
                p.push_clip_path(shape.get().path());
            }
        }
        held
    }

    fn is_cut(&self, layered: bool, area: Rect) -> bool {
        let mut around = self.cut.iter();
        around.any(|clip| self.cuts(layered, area, clip.shape))
    }

    /// Whether an open clip cuts something over `area`. No plan has found out how that looks when
    /// the things in it are cut one by one, so several of them are better cut as one.
    fn is_open(&self, area: impl Fn() -> Rect) -> bool {
        let mut around = self.cut.iter().filter(|clip| clip.open);
        around.any(|clip| self.seen.reaches(area(), clip.shape))
    }

    /// Whether a layer is needed does not depend on what is in view.
    fn cuts(&self, layered: bool, area: Rect, clip: Shape) -> bool {
        match layered {
            true => self.seen.reaches(area, clip),
            false => self.seen.cuts(area, clip),
        }
    }

    /// Everything node `i` and what is in it may paint. What a pattern repeats is upright.
    pub(super) fn extent(&self, i: usize) -> Rect {
        if self.tile == Some(i) {
            return mask::cut(&self.nodes[i], self.prepared.painted(i));
        }
        self.labels
            .as_ref()
            .map_or(self.prepared.extents[i], |labels| labels.extents[i])
    }

    /// What clipping node `i` leaves of its children.
    pub(super) fn kept(&self, i: usize) -> Rect {
        let bounds = geometry::rect(&self.nodes[i].bounds);
        self.extent_of(&self.prepared.children[i]).intersect(bounds)
    }

    fn extent_of(&self, kids: &[usize]) -> Rect {
        let kids = kids.iter().filter(|&&k| !self.nodes[k].hidden);
        let extents = kids.map(|&k| self.extent(k));
        extents.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
    }

    pub(super) fn own_extent(&mut self, i: usize, n: &SceneNode) -> Rect {
        let bounds = geometry::rect(&n.bounds);
        let placeholder = image::placeholder_box(n).map_or(bounds, |p| bounds.union(p));
        let font = n.font_id.as_ref();
        match n.kind.as_str() {
            "text" => match font.and_then(|f| self.resources.fonts.get_mut(f)) {
                Some(_) if self.options.is_greek(n, self.device_scale) => direct::ink(n),
                Some(font) => text::extent(n, font),
                None => placeholder,
            },
            "image" => placeholder,
            "vector" => self.prepared.vectors.ink(i).unwrap_or(Rect::ZERO),
            _ => bounds,
        }
    }

    /// The plan, where node `i` is to be drawn with it.
    pub(super) fn plan(&self, i: usize) -> Option<&Plan> {
        let plan = self.plan.as_deref().filter(|_| self.options.direct);
        plan.filter(|plan| !plan.is_exact(i))
    }

    /// Whether node `i` is painted without layers where that can be.
    pub(super) fn is_direct(&self, i: usize) -> bool {
        self.plan(i).is_some()
    }

    /// Whether the outer or the `inset` shadows of node `i` bring layers: without a plan they may, with one if
    /// it leaves any of them to the filter.
    pub(super) fn has_filter(&self, i: usize, c: Cached<'_>, inset: bool) -> bool {
        let shadow::How {
            computed, widest, ..
        } = self.shadows(i);
        computed.needs_filter(&self.nodes[i], c.shadows, inset, widest)
    }

    pub(super) fn shadows(&self, i: usize) -> shadow::How {
        let plan = self.plan.as_deref().filter(|plan| !plan.is_steep(i));
        shadow::How {
            shadows: self.options.shadows,
            direct: plan.is_some(),
            computed: plan.map_or(Computed::None, |plan| plan.computed(i)),
            widest: (
                self.options.widest_blur,
                direct::band_scale(self.device_scale),
            ),
            within: None,
            camera: self.camera,
            only: None,
        }
    }
}

/// Whether `n` paints more than one thing under its children, or one whose parts meet.
fn has_many(n: &SceneNode, c: Cached<'_>, vector: Option<&Vector>) -> bool {
    let fills = c.fills().filter(|fill| fill.is_visible()).count();
    let insets = n.shadow.iter().filter(|s| s.inset).count();
    let other = usize::from(n.kind == "image") + usize::from(n.backdrop().is_some());
    n.kind == "text" || fills + insets + other + vector.map_or(0, Vector::count) > 1
}
