//! A node that is one picture, with everything in it, before it is put on what is there. Every
//! property of a node that needs this belongs in [`Group`], so that a node gets one layer for all
//! of them.
use super::{backdrop::Layer, Encoder};
use crate::painter::Painter;
use crate::prepared::{Cached, Prepared};
use crate::stroke;
use crate::vector::Vector;
use fagent_layout::SceneNode;

/// How that picture is put there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Group {
    opacity: f32,
}

impl Group {
    /// `None` when node `i` looks the same drawn part by part, each at `alpha`: opacity needs a
    /// layer only when parts can overlap.
    pub fn of(e: &Encoder<'_>, i: usize, c: Cached<'_>, alpha: f32) -> Option<Self> {
        let needed = match e.layer_effect(i) {
            Layer::No => alpha < 1.0 && overlaps(e.nodes, e.prepared, i, c),
            // What is around it is cut as if it were its picture already.
            Layer::Unmade => true,
            Layer::Made(..) => false,
        };
        needed.then_some(Self { opacity: alpha })
    }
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
        // The clips around it cut it as one.
        let held = self.cut(p, i, true, |e| e.extent(i));
        let around = std::mem::take(&mut self.cut);
        self.stats.layers += 1;
        self.stats.opacity_layers += 1;
        p.push_opacity_layer(group.opacity);
        self.contents(p, i, c, 1.0, depth);
        p.pop_layer();
        self.cut = around;
        held.end(p);
    }
}

/// Whether node `i` (cached paint data `c`) paints two or more units that can overlap. Stops
/// at the second visible child, so a wide parent is not scanned whole.
pub(crate) fn overlaps(nodes: &[SceneNode], prepared: &Prepared, i: usize, c: Cached<'_>) -> bool {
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
        + n.text_shadow.len();
    units >= 2
        || units
            + prepared.children[i]
                .iter()
                .filter(|&&c| !nodes[c].hidden)
                .take(2 - units)
                .count()
            >= 2
}
