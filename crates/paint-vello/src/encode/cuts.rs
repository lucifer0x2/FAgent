//! Clips while encoding: a layer around the children, or cuts of single parts where
//! [`crate::direct`] allows it.
use super::Encoder;
use crate::cull::Shape;
use crate::direct::{self, Cut};
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::{geometry, image, shadow, stroke, text};
use fagent_layout::SceneNode;
use vello_common::kurbo::Rect;

/// What cuts a part until it is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "it has to end"]
pub(super) enum Held {
    Nothing,
    Clip,
    Layer,
}

impl Held {
    pub fn end<P: Painter>(self, p: &mut P) {
        match self {
            Self::Nothing => {}
            Self::Clip => p.pop_clip(),
            Self::Layer => p.pop_layer(),
        }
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
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        // A clip that cannot cut anything is skipped when the caller allows it.
        let elided = self.options.elide_clips && prepared.lod.clip_free(i);
        if !elided && (n.bounds.width <= 0.0 || n.bounds.height <= 0.0) {
            return;
        }
        let (mut around, mut cut) = (Held::Nothing, Cut::Layer);
        if self.options.direct {
            let clips = prepared.clips(nodes);
            // What this clip leaves of them may still cross the one around it, all in one piece.
            let kept = |_: &mut Self| clips.kept(i, n);
            around = self.cut(p, i, true, kept);
            cut = clips.of(i, n, &self.seen);
        }
        if elided {
            cut = Cut::Nothing;
        }
        let outer = std::mem::replace(&mut self.cut, (cut == Cut::Parts).then_some(i));
        if cut == Cut::Layer {
            self.stats.layers += 1;
            p.push_clip_layer(c.path());
        }
        self.children(p, i, alpha, depth);
        if cut == Cut::Layer {
            p.pop_layer();
        }
        self.cut = outer;
        around.end(p);
    }

    pub(super) fn outer_shadows<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let n = &self.nodes[i];
        let mut how = self.shadows();
        let mut held = Held::Nothing;
        let cut = self.cut.filter(|&clip| self.reaches(i, clip));
        if let Some(clip) = cut {
            let layered = !shadow::are_direct(n, c, alpha, false, how);
            // A clip without round corners cuts them by ending the area they are drawn in.
            how.within = Shape::of(&self.nodes[clip]).as_rect().filter(|_| !layered);
            if how.within.is_none() {
                held = self.cut(p, i, layered, |_| shadow::extent(n));
            }
        }
        self.stats.layers += shadow::paint(p, n, c, alpha, false, how);
        held.end(p);
    }

    /// Cuts what `n`, node `i`, paints under its children, without its outer shadows.
    pub(super) fn cut_own<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) -> Held {
        let n = &self.nodes[i];
        let layered = !shadow::are_direct(n, c, alpha, true, self.shadows());
        self.cut(p, i, layered, |e| e.own_extent(n))
    }

    pub(super) fn cut_strokes<P: Painter>(&mut self, p: &mut P, i: usize) -> Held {
        let n = &self.nodes[i];
        let layered = !n.strokes().all(stroke::is_ring);
        self.cut(p, i, layered, |_| stroke::extent(n))
    }

    /// Cuts what node `i` paints next, over `area`, if the clip around it cuts any of that:
    /// with a layer when it brings its own, which a clip would cut twice.
    pub(super) fn cut<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        layered: bool,
        area: impl FnOnce(&mut Self) -> Rect,
    ) -> Held {
        let Some(clip) = self.cut.filter(|&clip| self.reaches(i, clip)) else {
            return Held::Nothing;
        };
        let area = area(self);
        self.cut_area(p, clip, layered, area)
    }

    /// [`Encoder::cut`] of something over `area` by node `clip`.
    pub(super) fn cut_area<P: Painter>(
        &mut self,
        p: &mut P,
        clip: usize,
        layered: bool,
        area: Rect,
    ) -> Held {
        let n = &self.nodes[clip];
        if !self.seen.cuts(area, Shape::of(n)) {
            return Held::Nothing;
        }
        let shape = self.prepared.cached(clip, n);
        if layered {
            self.stats.layers += 1;
            p.push_clip_layer(shape.get().path());
            Held::Layer
        } else {
            self.stats.cuts += 1;
            p.push_clip_path(shape.get().path());
            Held::Clip
        }
    }

    /// Whether node `i` paints anything in the pixels of the edge of `clip`, or outside.
    fn reaches(&self, i: usize, clip: usize) -> bool {
        let extent = self.prepared.extents[i];
        let extent = image::placeholder_box(&self.nodes[i]).map_or(extent, |p| extent.union(p));
        self.seen.cuts(extent, Shape::of(&self.nodes[clip]))
    }

    fn own_extent(&mut self, n: &SceneNode) -> Rect {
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
            _ => bounds,
        }
    }

    pub(super) fn shadows(&self) -> shadow::How {
        shadow::How {
            shadows: self.options.shadows,
            direct: self.options.direct,
            faint: false,
            within: None,
        }
    }
}
