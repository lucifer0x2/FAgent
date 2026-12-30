//! A node that is one picture, with everything in it, before it is put on what is there. Every
//! property of a node that needs this belongs in [`Group`], so that a node gets one layer for all
//! of them. Which nodes others take for a group is in [`crate::blend`].
use super::{backdrop::Layer, Encoder};
use crate::blend::Detail;
use crate::painter::Painter;
use crate::prepared::{Cached, Prepared};
use crate::stroke;
use crate::vector::Vector;
use fagent_layout::SceneNode;
use vello_common::peniko::BlendMode;

/// How that picture is put there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Group {
    opacity: f32,
    /// `None` is over what is there.
    blend: Option<BlendMode>,
}

impl Group {
    /// `None` when node `i` looks the same drawn part by part, each at `alpha`.
    pub fn of(e: &Encoder<'_>, i: usize, c: Cached<'_>, alpha: f32) -> Option<Self> {
        let blend = e.prepared.blends.mode(i);
        let needed = match e.layer_effect(i) {
            Layer::No => is_one(e.nodes, e.prepared, i, c, alpha < 1.0, e.detail()),
            // What is around it is cut as if it were its picture already.
            Layer::Unmade => true,
            // The picture is drawn as one thing.
            Layer::Made(..) => blend.is_some() || e.nodes[i].mask.is_some(),
        };
        needed.then_some(Self {
            opacity: alpha,
            blend,
        })
    }
}

/// Whether node `i` (cached paint data `c`) is drawn as one layer for anything but its effect: it is put
/// there by a blend mode, or seen through its `mask`, or something in it blends with it and only with
/// it, or it is `faded` and its parts can overlap.
pub(crate) fn is_one(
    nodes: &[SceneNode],
    prepared: &Prepared,
    i: usize,
    c: Cached<'_>,
    faded: bool,
    detail: Detail,
) -> bool {
    let blends = &prepared.blends;
    blends.mode(i).is_some()
        || nodes[i].mask.is_some()
        || blends.needs_group(i, detail)
        || faded && overlaps(nodes, prepared, i, c)
}

impl Encoder<'_> {
    pub(super) fn grouped<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        group: Group,
        depth: usize,
    ) {
        self.stats.layers += 1;
        self.stats.opacity_layers += 1;
        let Some(blend) = group.blend else {
            // The clips around it cut it as one.
            self.cut_whole(p, i, |e, p| {
                match e.nodes[i].mask {
                    Some(_) => e.bounded(p, i, group.opacity),
                    None => p.push_opacity_layer(group.opacity),
                }
                e.seen_through(p, i, c, depth);
                p.pop_layer();
            });
            return;
        };
        // A layer around this one would leave it nothing to blend with: they are in it.
        p.push_blend_layer_in(&self.around(self.extent(i)), blend, group.opacity);
        let kids = &self.prepared.children[i];
        let is_one = self.nodes[i].mask.is_some() || self.prepared.turns.is_one(i);
        if kids.is_empty() && !is_one && !overlaps(self.nodes, self.prepared, i, c) {
            self.contents(p, i, c, 1.0, depth);
        } else {
            self.cut_whole(p, i, |e, p| e.seen_through(p, i, c, depth));
        }
        p.pop_layer();
    }

    /// Paints node `i` with all that is in it, where that is seen, into a layer of its own: through its
    /// `mask`, if it has one.
    fn seen_through<P: Painter>(&mut self, p: &mut P, i: usize, c: Cached<'_>, depth: usize) {
        let all = |e: &mut Self, p: &mut P| {
            e.contents(p, i, c, 1.0, depth);
            e.through_paint(p, i);
        };
        match self.prepared.turns.is_one(i) {
            true => self.in_place(p, i, all),
            false => all(self, p),
        }
    }

    /// Has `draw` paint node `i` with all that is in it as one part for the clips around it.
    pub(super) fn cut_whole<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        draw: impl FnOnce(&mut Self, &mut P),
    ) {
        let held = self.cut(p, i, true, |e| e.extent(i));
        let around = std::mem::take(&mut self.cut);
        draw(self, p);
        self.cut = around;
        held.end(p);
    }
}

/// Whether node `i` (cached paint data `c`) paints two or more units that can overlap. Stops
/// at the second visible child, so a wide parent is not scanned whole.
fn overlaps(nodes: &[SceneNode], prepared: &Prepared, i: usize, c: Cached<'_>) -> bool {
    let n = &nodes[i];
    let own = n.kind == "text" || n.kind == "image" || c.fill().is_visible();
    let units = usize::from(own)
        + c.fills().skip(1).filter(|fill| fill.is_visible()).count()
        + prepared.vectors.get(i).map_or(0, Vector::count)
        + usize::from(n.kind == "text" && n.lines.len() > 1)
        + usize::from(n.decoration.is_some())
        + stroke::painted(n)
        + n.shadow.len()
        + usize::from(n.backdrop().is_some())
        + usize::from(n.text_stroke.is_some())
        // Letters meet where a path turns under them.
        + usize::from(n.text_path.is_some())
        + n.cast_shadows().len()
        + prepared.turns.places(i).map_or(0, <[_]>::len);
    units >= 2
        || units
            + prepared.children[i]
                .iter()
                .filter(|&&c| !nodes[c].hidden)
                .take(2 - units)
                .count()
            >= 2
}
