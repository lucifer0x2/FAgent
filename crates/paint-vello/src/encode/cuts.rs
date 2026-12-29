//! Clips while encoding: a layer around the children, or cuts of single parts where the
//! [`crate::direct::Plan`] allows it.
use super::Encoder;
use crate::cull::Shape;
use crate::direct;
use crate::missing::is_missing;
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::vector::Vector;
use crate::{geometry, image, shadow, stroke, text};
use fagent_layout::SceneNode;
use vello_common::kurbo::Rect;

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
        if self.plan.as_ref().is_some_and(|plan| !plan.keeps_layer(i)) {
            self.cut.push((i, Shape::of(n)));
            self.children(p, i, alpha, depth);
            self.cut.pop();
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

    pub(super) fn outer_shadows<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let n = &self.nodes[i];
        let mut how = self.shadows(i);
        let layered = self.has_filter(i);
        // A single clip without round corners cuts them by ending the area they are drawn in.
        if let ([(_, shape)], false) = (self.cut.as_slice(), layered) {
            how.within = shape.as_rect();
        }
        let held = match how.within {
            Some(_) => Held::default(),
            None => self.cut(p, i, layered, |_| shadow::extent(n)),
        };
        self.stats.layers += shadow::paint(p, n, c, alpha, false, how);
        held.end(p);
    }

    /// The shadows of text node `i`; bars that stand for glyphs have none.
    pub(super) fn text_shadows<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let n = &self.nodes[i];
        let id = n.font_id.as_ref();
        let there = id.is_some_and(|id| self.resources.fonts.contains_key(id));
        if !there || self.options.is_greek(n, self.device_scale) {
            return;
        }
        let how = self.shadows(i);
        let area = |e: &mut Self| {
            let font = id.and_then(|id| e.resources.fonts.get_mut(id));
            let ink = font.map_or(Rect::ZERO, |font| text::extent(n, font));
            text::shadowed(n, ink)
        };
        // The plan counts them as one part in a layer.
        let held = self.cut(p, i, true, area);
        let view = (self.options.viewport).map(|v| self.camera.inverse().transform_rect_bbox(v));
        if let Some(font) = id.and_then(|id| self.resources.fonts.get_mut(id)) {
            let drawing = text::Drawing {
                images: &self.resources.images,
                alpha,
                camera: self.camera,
                screen: self.screen,
            };
            self.stats.layers += text::shadows(p, n, c, font, drawing, how, view);
        }
        held.end(p);
    }

    /// Cuts what node `i` paints under its children, without its outer shadows.
    pub(super) fn cut_own<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>) -> Held {
        let n = &self.nodes[i];
        let inset = n.shadow.iter().any(|s| s.inset);
        // The cells of a placeholder's label meet: they are one part only in a layer.
        let missing = is_missing(n, self.resources);
        let apart = self.plan.as_ref().is_some_and(|plan| plan.cuts_apart(i));
        // An outline and what it is around are two parts.
        let layered = missing
            || apart
            || n.text_stroke.is_some()
            || inset && self.has_filter(i)
            || c.fills().any(|fill| fill.has_layers())
            || (self.prepared.vectors.get(i)).is_some_and(Vector::has_layers);
        // The plan measures a text for every clip that is this close, and counts on its cut.
        let near = match n.kind.as_str() {
            "text" => self.extent(i).union(direct::room(n)),
            _ => self.extent(i),
        };
        self.cut_near(p, near, layered, |e| e.own_extent(i, n))
    }

    pub(super) fn cut_strokes<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>) -> Held {
        let n = &self.nodes[i];
        let layered = !n.strokes().all(stroke::is_ring)
            || c.stroke_paints().flatten().any(|paint| paint.has_layers());
        self.cut(p, i, layered, |_| stroke::extent(n))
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
        for &(clip, shape) in &self.cut {
            if !self.cuts(layered, area, shape) {
                continue;
            }
            let shape = self.prepared.cached(clip, &self.nodes[clip]);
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
        around.any(|&(_, shape)| self.cuts(layered, area, shape))
    }

    /// Whether a layer is needed does not depend on what is in view.
    fn cuts(&self, layered: bool, area: Rect, clip: Shape) -> bool {
        match layered {
            true => self.seen.reaches(area, clip),
            false => self.seen.cuts(area, clip),
        }
    }

    /// Everything node `i` and what is in it may paint.
    pub(super) fn extent(&self, i: usize) -> Rect {
        self.labels
            .as_ref()
            .map_or(self.prepared.extents[i], |labels| labels.extents[i])
    }

    /// What clipping node `i` leaves of its children.
    fn kept(&self, i: usize) -> Rect {
        let kids = self.prepared.children[i].iter();
        let kids = kids.filter(|&&k| !self.nodes[k].hidden);
        let reach = kids.map(|&k| self.extent(k)).reduce(|a, b| a.union(b));
        let bounds = geometry::rect(&self.nodes[i].bounds);
        reach.map_or(Rect::ZERO, |reach| reach.intersect(bounds))
    }

    fn own_extent(&mut self, i: usize, n: &SceneNode) -> Rect {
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

    /// Whether the plan leaves the shadows of node `i` to the filter.
    fn has_filter(&self, i: usize) -> bool {
        let plan = self.plan.as_ref();
        plan.is_some_and(|plan| !plan.computes_shadows(i))
    }

    pub(super) fn shadows(&self, i: usize) -> shadow::How {
        let plan = self.plan.as_ref();
        shadow::How {
            shadows: self.options.shadows,
            direct: plan.is_some(),
            computed: plan.is_some_and(|plan| plan.computes_shadows(i)),
            widest: (
                self.options.widest_blur,
                direct::band_scale(self.device_scale),
            ),
            within: None,
            camera: self.camera,
        }
    }
}
