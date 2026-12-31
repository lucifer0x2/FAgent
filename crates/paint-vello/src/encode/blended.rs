//! What a node paints with blend modes. Who blends with what is in [`crate::blend`]; here every part
//! that blends is a layer outside, and the clips that cut it are in that layer.
use super::Encoder;
use crate::blend::{self, Own};
use crate::missing::is_missing;
use crate::paint::Images;
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::{geometry, shadow};
use fagent_layout::BlendMode;
use vello_common::kurbo::{Rect, Shape as _};

impl Encoder<'_> {
    /// Paints one part of node `i`, over `area`, with `draw`, and puts it there by `mode`. `layered`:
    /// `draw` brings layers of its own.
    pub(super) fn part<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        mode: BlendMode,
        (layered, area): (bool, Rect),
        draw: impl FnOnce(&mut Self, &mut P),
    ) {
        let mode = blend::layer_mode(mode);
        if let Some(mode) = mode {
            self.stats.layers += 1;
            p.push_blend_layer_in(&self.around(area), mode, 1.0);
        }
        let held = self.cut(p, i, layered, |_| area);
        draw(self, p);
        held.end(p);
        if mode.is_some() {
            p.pop_layer();
        }
    }

    /// What node `i` paints under its children, without its outer shadows, when something in it
    /// blends.
    pub(super) fn own_blended<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
    ) {
        let within = self.prepared.blends.own(i) == Own::Within;
        if let Some(vector) = self.prepared.vectors.get(i) {
            match within {
                true => self.cut_whole(p, i, |e, p| {
                    e.stats.layers += 1;
                    p.push_opacity_layer(1.0);
                    e.pieces(p, i, vector, alpha);
                    p.pop_layer();
                }),
                false => self.pieces(p, i, vector, alpha),
            }
        } else if within {
            self.sealed(p, i, c, alpha, |_, _| {});
        } else {
            self.through(p, i, c, alpha);
        }
    }

    /// The fills and strokes of a vector, one by one.
    fn pieces<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        vector: &crate::vector::Vector,
        alpha: f32,
    ) {
        let bounds = geometry::rect(&self.nodes[i].bounds);
        let target = self.target();
        let images = &Images::new(&self.resources.images, self.prepared, target);
        let missing = vector.is_missing(images);
        self.stats.placeholders += usize::from(missing);
        for k in 0..vector.count() {
            let part = (vector.has_layers(), vector.ink);
            self.part(p, i, vector.mode(k), part, |e, p| {
                let images = &Images::new(&e.resources.images, e.prepared, target);
                e.stats.layers += vector.paint_piece(p, k, bounds, alpha, e.camera, images);
            });
        }
    }

    /// Each part of a box by itself: some of them blend with what is behind it.
    fn through<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, alpha: f32) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        let mut filled = false;
        self.part(p, i, BlendMode::Normal, (false, bounds), |e, p| {
            filled = e.backdrop(p, i, c, alpha);
        });
        for fill in c.fills().filter(|fill| !filled && fill.is_visible()) {
            let images = &Images::new(&self.resources.images, self.prepared, self.target());
            self.stats.placeholders += usize::from(fill.is_missing(images));
            let brushes = fill.brushes(bounds, alpha, images);
            self.part(p, i, fill.blend, (fill.has_layers(), bounds), |e, p| {
                e.stats.layers += brushes.paint(p, |p, _| p.fill_path(c.path()));
            });
        }
        if n.kind == "image" {
            let layered = is_missing(n, self.resources) || !self.is_direct(i);
            let area = self.own_extent(i, n);
            self.part(p, i, BlendMode::Normal, (layered, area), |e, p| {
                e.content(p, i, c, alpha);
            });
        }
        self.shadows_apart(p, i, c, alpha, true);
    }

    /// A layer that node `i` cuts, over a fill of it that hides what is behind it: with what it paints
    /// under its children and with whatever `inside` paints on top.
    pub(super) fn sealed<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
        inside: impl FnOnce(&mut Self, &mut P),
    ) {
        let n = &self.nodes[i];
        let bounds = geometry::rect(&n.bounds);
        let held = self.cut(p, i, true, |_| bounds);
        let around = std::mem::take(&mut self.cut);
        self.stats.layers += 1;
        p.push_clip_layer(c.path());
        // The layer takes its part of every pixel along the edge. What is in it has to have the
        // whole color there, and so goes on past the edge.
        let more = 2.0 / self.device_scale;
        let whole = bounds.inflate(more, more).to_path(0.1);
        for fill in c.fills().skip(self.prepared.blends.hidden_fills(i)) {
            let images = &Images::new(&self.resources.images, self.prepared, self.target());
            self.stats.placeholders += usize::from(fill.is_missing(images));
            let brushes = fill.brushes(bounds, alpha, images);
            self.part(p, i, fill.blend, (false, bounds), |e, p| {
                e.stats.layers += brushes.paint(p, |p, _| p.fill_path(&whole));
            });
        }
        self.content(p, i, c, alpha);
        self.shadows_apart(p, i, c, alpha, true);
        inside(self, p);
        p.pop_layer();
        self.cut = around;
        held.end(p);
    }

    /// The outer or `inset` shadows of node `i`, one by one.
    pub(super) fn shadows_apart<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
        inset: bool,
    ) {
        let n = &self.nodes[i];
        let layered = self.has_filter(i, c, inset);
        for (k, s) in n.shadow.iter().enumerate().rev() {
            if s.inset != inset {
                continue;
            }
            let how = shadow::How {
                only: Some(k),
                ..self.shadows(i)
            };
            let area = shadow::area(n, s);
            self.part(p, i, s.blend_mode, (layered, area), |e, p| {
                e.stats.layers += shadow::paint(p, n, c, alpha, inset, how);
            });
        }
    }
}
