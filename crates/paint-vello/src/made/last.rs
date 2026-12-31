//! What is shown of a frame that has just changed. Its new version has no pictures yet, and making them takes
//! some frames: without those of the version before, every commit would have the effects vanish for as long.
use super::Picture;
use crate::effects::{Item, Recipe};
use crate::prepared::Prepared;
use crate::{geometry, lod};
use fagent_layout::SceneNode;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};

impl Prepared {
    /// Has the pictures of `last` stand in for those that this has yet to make. `last` is of the version of the
    /// frame before, whose nodes were `last_nodes`; `nodes` is the list this was built from. Only an effect that
    /// is as it was, in the same place and with the same nodes in it, has one: what those look like may have
    /// changed, but nothing is shown that is gone. One on what is behind a box may be another one now, or in another
    /// place: the picture goes with the box, whatever size that has. A glass that is moved again and again shows what
    /// was behind it a moment ago, and not in turns that and nothing.
    pub fn follow(&self, nodes: &[SceneNode], last: &Self, last_nodes: &[SceneNode]) {
        let (items, old) = (&self.effects.items, &last.effects.items);
        let (shelf, mut pictures) = last.effects.made.with(|made| {
            let slots = made.slots.iter();
            let shown = slots.map(|slot| slot.picture.clone().or(slot.last.clone()));
            (made.shelf, shown.collect::<Vec<_>>())
        });
        let mut by_node: HashMap<&str, Vec<usize>> = HashMap::new();
        for k in (0..pictures.len()).filter(|&k| pictures[k].is_some()) {
            let id = last_nodes[old[k].node].id.as_str();
            by_node.entry(id).or_default().push(k);
        }
        if by_node.is_empty() {
            return;
        }
        let old_ones = |item: &Item| by_node.get(nodes[item.node].id.as_str());
        let mut as_it_was = |item: &Item| -> Option<Arc<Picture>> {
            let mut alike = old_ones(item)?.iter().filter(|&&k| item.is_like(&old[k]));
            let names = self.names(nodes, item);
            let k = alike.find(|&&k| names == last.names(last_nodes, &old[k]))?;
            pictures[*k].take()
        };
        let mut stand_ins: Vec<_> = items.iter().map(&mut as_it_was).collect();
        let mut moved = |item: &Item| -> Option<Arc<Picture>> {
            let mut alike = old_ones(item)?.iter().filter(|&&k| {
                item.recipe.is_backdrop()
                    && old[k].recipe.is_backdrop()
                    && (item.filled, item.tile.is_some()) == (old[k].filled, old[k].tile.is_some())
            });
            let names: HashSet<&str> = self.names(nodes, item).into_iter().collect();
            let k = alike.find(|&&k| {
                let before = last.names(last_nodes, &old[k]);
                pictures[k].is_some() && before.iter().all(|name| names.contains(name))
            })?;
            let from = geometry::rect(&last_nodes[old[*k].node].bounds);
            let to = geometry::rect(&nodes[item.node].bounds);
            pictures[*k].take()?.moved(from, to).map(Arc::new)
        };
        for (item, stand_in) in items.iter().zip(&mut stand_ins) {
            if stand_in.is_none() {
                *stand_in = moved(item);
            }
        }
        self.effects.made.with(|made| {
            made.shelf = shelf;
            made.slots.resize_with(items.len(), Default::default);
            for (slot, stand_in) in made.slots.iter_mut().zip(stand_ins) {
                slot.last = stand_in;
            }
        });
    }

    /// The IDs of the nodes that are painted into the picture of `item`, and of those around them.
    fn names<'a>(&self, nodes: &'a [SceneNode], item: &Item) -> Vec<&'a str> {
        let mut found: Vec<&str> = Vec::new();
        let mut left: Vec<usize> = Vec::new();
        if item.recipe.is_backdrop() {
            found.extend(item.path.iter().map(|&i| nodes[i].id.as_str()));
            for pair in item.path[item.group..].windows(2) {
                left.extend(self.before(pair[0], pair[1]));
            }
        } else if !matches!(item.recipe, Recipe::Drawn(_)) {
            left.push(item.node);
        }
        // What a pattern repeats is somewhere else.
        let within = item.within.iter().map(|&k| &self.effects.items[k]);
        let tiles = within.filter(|other| matches!(other.recipe, Recipe::Tile(_)));
        left.extend(tiles.map(|tile| tile.node).chain(item.tile));
        while let Some(i) = left.pop() {
            if lod::paints(&nodes[i]) {
                found.push(&nodes[i].id);
                left.extend(self.below(i));
            }
        }
        found
    }
}

impl Picture {
    /// The same for a box that was `from` and is `to` now.
    fn moved(&self, from: Rect, to: Rect) -> Option<Self> {
        if from.width() <= 0.0 || from.height() <= 0.0 {
            return None;
        }
        let (x, y) = (to.width() / from.width(), to.height() / from.height());
        let way = Affine::translate(to.origin().to_vec2())
            * Affine::scale_non_uniform(x, y)
            * Affine::translate(-from.origin().to_vec2());
        Some(Self {
            levels: self.levels.clone(),
            area: way.transform_rect_bbox(self.area),
            extend: self.extend,
        })
    }
}
