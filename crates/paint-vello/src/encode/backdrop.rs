//! Effects while encoding: where their pictures are drawn, and what goes into the pictures
//! ([`crate::made`]), which is what the encoder draws up to a node, or of it.
use super::Encoder;
use crate::effects::{ends_within, Item, Recipe};
use crate::geometry;
use crate::made::Picture;
use crate::painter::Painter;
use crate::prepared::Cached;
use std::sync::{Arc, OnceLock};
use vello_common::kurbo::{Rect, Shape as _};

/// How the layer effect of a node is drawn.
pub(super) enum Layer {
    /// It has none.
    No,
    /// Its picture is still to be made: the node is drawn without the effect.
    Unmade,
    Made(Rect, Arc<Picture>),
}

impl Encoder<'_> {
    fn made(&self, i: usize, backdrop: bool) -> Option<(&Item, Option<Arc<Picture>>)> {
        let effects = &self.prepared.effects;
        let item = effects.item(i, backdrop)?;
        Some((&effects.items[item], effects.made.get(item)))
    }

    pub(super) fn layer_effect(&self, i: usize) -> Layer {
        // Most nodes have none, and what goes into its picture is the node without it.
        if self.nodes[i].effects.is_empty() || self.pictured == Some(i) {
            return Layer::No;
        }
        match self.made(i, false) {
            None => Layer::No,
            Some((_, None)) => Layer::Unmade,
            Some((item, Some(picture))) => Layer::Made(item.display, picture),
        }
    }

    /// Draws node `i` with its layer effect; false when it has to be drawn without.
    pub(super) fn with_layer_effect<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        alpha: f32,
    ) -> bool {
        let Layer::Made(shown, picture) = self.layer_effect(i) else {
            return false;
        };
        let held = self.cut(p, i, false, |_| shown);
        let (paint, at) = picture.paint(alpha, self.on_cpu);
        p.set_paint(paint);
        p.set_paint_transform(at);
        p.fill_rect(&shown);
        p.reset_paint_transform();
        held.end(p);
        true
    }

    /// Draws the luminance of mask `i` as alpha; false when its own alpha has to do, because it needs no
    /// picture or that is still to be made.
    pub(super) fn with_luminance<P: Painter>(&self, p: &mut P, i: usize) -> bool {
        let effects = &self.prepared.effects;
        let Some(item) = effects.mask(i) else {
            return false;
        };
        let Some(picture) = effects.made.get(item) else {
            return false;
        };
        let (paint, at) = picture.paint(1.0, self.on_cpu);
        p.set_paint(paint);
        p.set_paint_transform(at);
        p.fill_rect(&effects.items[item].display);
        p.reset_paint_transform();
        true
    }

    /// Draws what is behind node `i` into its shape, if it has an effect on that. True when its
    /// fills are drawn with it.
    pub(super) fn backdrop<P: Painter>(
        &self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) -> bool {
        let n = &self.nodes[i];
        if n.effects.is_empty() {
            return false;
        }
        let Some((item, Some(picture))) = self.made(i, true) else {
            return false;
        };
        // There is nothing behind it beyond the root frame. One that clips has cut it already.
        let root = item.path[0];
        let frame = &self.nodes[root];
        let cut = !ends_within(frame, n);
        if cut {
            let lookup = self.prepared.cached(root, frame);
            p.push_clip_path(lookup.get().path());
        }
        let (paint, at) = picture.paint(alpha, self.on_cpu);
        p.set_paint(paint);
        p.set_paint_transform(at);
        p.fill_path(c.path());
        p.reset_paint_transform();
        if cut {
            p.pop_clip();
        }
        item.filled
    }

    /// Draws what the picture of `item` is made from, with the encoder's camera.
    pub(crate) fn picture_of<P: Painter>(&mut self, p: &mut P, item: &Item) {
        p.set_transform(self.camera);
        if item.recipe.is_backdrop() {
            self.behind(p, &item.path[item.group..], item.group);
            return;
        }
        if item.recipe == Recipe::Luminance {
            let opacity = self.nodes[item.node].opacity;
            self.itself(p, item.node, opacity, item.path.len() - 1);
            return;
        }
        self.pictured = Some(item.node);
        let prepared = self.prepared;
        let lookup = prepared.cached(item.node, &self.nodes[item.node]);
        self.contents(p, item.node, lookup.get(), 1.0, item.path.len() - 1);
        self.pictured = None;
    }

    /// Everything that the first node of `path`, the next ones and what is in them paint before
    /// they come to the last one.
    fn behind<P: Painter>(&mut self, p: &mut P, path: &[usize], depth: usize) {
        let [i, next, ..] = *path else {
            return;
        };
        let (nodes, prepared) = (self.nodes, self.prepared);
        if prepared.masks(i, next) {
            // The group begins with what is seen through the mask.
            for k in prepared.before(i, next) {
                self.draw(p, k, 1.0, depth + 1);
            }
            self.behind(p, &path[1..], depth + 1);
            return;
        }
        let n = &nodes[i];
        let lookup = prepared.cached(i, n);
        let (mut c, corners) = (lookup.get(), OnceLock::new());
        // The picture ends at the root frame's box and is cut to its shape when it is drawn: with
        // round corners there would be something to see through beside them.
        let clips = n.clip && depth > 0;
        if depth == 0 {
            let _ = corners.set(geometry::rect(&n.bounds).to_path(0.1));
            c = c.shaped(&corners);
        }
        let before = |e: &mut Self, p: &mut P| {
            for k in prepared.before(i, next) {
                e.draw(p, k, 1.0, depth + 1);
            }
            e.behind(p, &path[1..], depth + 1);
        };
        if clips && prepared.blends.seals(i, self.detail()) {
            self.outer_shadows(p, i, c, 1.0);
            self.sealed(p, i, c, 1.0, before);
            return;
        }
        self.under(p, i, c, 1.0);
        if !clips {
            before(self, p);
        } else if prepared.blends.opens(i, self.detail()) {
            self.clipping(i, true, |e| before(e, p));
        } else {
            let held = self.cut(p, i, true, |e| e.kept(i));
            let around = std::mem::take(&mut self.cut);
            p.push_clip_layer(c.path());
            before(self, p);
            p.pop_layer();
            self.cut = around;
            held.end(p);
        }
    }
}
