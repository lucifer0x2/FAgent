//! What is seen through a mask. Which nodes that are is in [`crate::mask`].
use super::Encoder;
use crate::geometry;
use crate::paint::Images;
use crate::painter::Painter;
use vello_common::kurbo::{BezPath, Rect, Shape as _};
use vello_common::peniko::Compose;

impl Encoder<'_> {
    /// The siblings `run`, which are seen through node `i`, with `alpha` for all of them.
    pub(super) fn masked<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        run: &[usize],
        alpha: f32,
        depth: usize,
    ) {
        let shown = self.extent(i);
        if shown.width() <= 0.0 || shown.height() <= 0.0 {
            return;
        }
        let clips = self
            .prepared
            .masks
            .is_clip(i, &self.nodes[i], self.prepared);
        // The clips around them cut them as one.
        self.cut_whole(p, i, |e, p| {
            let layer = !clips || alpha < 1.0;
            e.stats.layers += usize::from(layer) + usize::from(clips);
            match (clips, layer) {
                (false, _) => e.bounded(p, i, alpha),
                (_, true) => p.push_opacity_layer(alpha),
                _ => {}
            }
            if clips {
                let lookup = e.prepared.cached(i, &e.nodes[i]);
                p.push_clip_layer(lookup.get().path());
            }
            e.in_order(p, run, 1.0, depth);
            match clips {
                true => p.pop_layer(),
                false => e.keep(p, |e, p| e.mask(p, i, depth)),
            }
            if layer {
                p.pop_layer();
            }
        });
    }

    /// Begins a layer for what is seen of node `i`, or through it, with `alpha`. What a mask takes away costs
    /// as much as the layer around it is large, which is the whole picture for one without an end.
    pub(super) fn bounded<P: Painter>(&self, p: &mut P, i: usize, alpha: f32) {
        p.push_faint_clip_layer(&self.around(self.extent(i)), alpha);
    }

    /// The end of a layer with everything in it in `area`: beyond the pixels along the edge of that, which a
    /// fill that is cut may go on for.
    pub(super) fn around(&self, area: Rect) -> BezPath {
        let more = 4.0 / self.device_scale;
        area.inflate(more, more).to_path(0.1)
    }

    /// Leaves of the layer that is painted what `mask` covers.
    fn keep<P: Painter>(&mut self, p: &mut P, mask: impl FnOnce(&mut Self, &mut P)) {
        self.stats.layers += 1;
        p.push_blend_layer(Compose::DestIn.into(), 1.0);
        mask(self, p);
        p.pop_layer();
    }

    /// Node `i` as it masks others.
    fn mask<P: Painter>(&mut self, p: &mut P, i: usize, depth: usize) {
        if self.with_luminance(p, i) {
            return;
        }
        self.itself(p, i, self.nodes[i].opacity, depth);
    }

    /// Has all that node `i` has painted, into a layer of its own, seen through its `mask`.
    pub(super) fn through_paint<P: Painter>(&mut self, p: &mut P, i: usize) {
        let n = &self.nodes[i];
        let Some(paint) = self.prepared.masks.paint(i, n) else {
            return;
        };
        let bounds = geometry::rect(&n.bounds);
        let more = 2.0 / self.device_scale;
        let around = bounds.inflate(more, more);
        // Along the edge of its box a node covers a part of every pixel already, and so do its children
        // where they are cut by it or have no corners to be in.
        let square = || geometry::corners(n).iter().flatten().all(|r| *r == 0.0);
        let is_cut = n.clip || self.prepared.children[i].is_empty() || square();
        let ends_there = is_cut && bounds.contains_rect(self.prepared.painted(i));
        let lookup = self.prepared.cached(i, n);
        let images = &Images::new(&self.resources.images, self.prepared, self.target());
        self.stats.placeholders += usize::from(paint.is_missing(images));
        let brushes = paint.brushes(bounds, 1.0, images);
        self.keep(p, |e, p| {
            e.stats.layers += brushes.paint(p, |p, _| match ends_there {
                true => p.fill_rect(&around),
                false => p.fill_path(lookup.get().path()),
            });
        });
    }
}
