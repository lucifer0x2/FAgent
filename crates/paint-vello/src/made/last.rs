//! What is shown of a frame that has just changed. Its new version has no pictures yet, and making them takes
//! some frames: without those of the version before, every commit would have the effects vanish for as long.
use super::Picture;
use crate::effects::{Item, Recipe};
use crate::lod;
use crate::prepared::Prepared;
use fagent_layout::SceneNode;
use std::collections::HashMap;
use std::sync::Arc;

impl Prepared {
    /// Has the pictures of `last` stand in for those that this has yet to make. `last` is of the version of the
    /// frame before, whose nodes were `last_nodes`; `nodes` is the list this was built from. Only an effect that
    /// is as it was, in the same place and with the same nodes in it, has one: what those look like may have
    /// changed, but nothing is shown that is gone.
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
        let mut stand_in = |item: &Item| -> Option<Arc<Picture>> {
            let old_ones = by_node.get(nodes[item.node].id.as_str())?.iter();
            let mut alike = old_ones.filter(|&&k| item.is_like(&old[k]));
            let names = self.names(nodes, item);
            let k = alike.find(|&&k| names == last.names(last_nodes, &old[k]))?;
            pictures[*k].take()
        };
        self.effects.made.with(|made| {
            made.shelf = shelf;
            made.slots.resize_with(items.len(), Default::default);
            for (slot, item) in made.slots.iter_mut().zip(items) {
                slot.last = stand_in(item);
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
