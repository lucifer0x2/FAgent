//! What has to be drawn as the layered drawing does it, because something blends with it or because it is
//! turned.
//!
//! The bounds in [`super::edge`] hold for parts that are put over one another: what is off below a part
//! shows less through it, never more. A blend mode has no such limit. Under `color-dodge` one step
//! of 255 can become all of them. So nothing below what blends, and nothing in it, may be off at all: it
//! keeps its layers and filters. What is painted after it is free again.
//!
//! What a plan knows of edges is about level and upright ones, and about boxes that lie in one space. So
//! everything in a node that is turned or repeated ([`crate::turns`]) keeps its layers too.
use super::sweep::{GaveUp, Work};
use crate::blend::{isolates, Blends, Detail, Own};
use crate::lod;
use crate::prepared::Prepared;
use fagent_layout::SceneNode;
use vello_common::kurbo::Rect;

/// Deeper nodes are not painted.
const MAX_DEPTH: usize = 128;

/// What asking about one node costs, in the steps of [`Work`].
const STEP: usize = 10;

/// By node; empty when nothing blends or is turned. All of them when there is no time to find out.
pub(super) fn exact(
    nodes: &[SceneNode],
    prepared: &Prepared,
    detail: Detail,
    pixel: f64,
    work: &mut Work,
) -> Vec<bool> {
    let (blends, turns) = (&prepared.blends, &prepared.turns);
    if blends.is_empty() && turns.is_empty() {
        return Vec::new();
    }
    let mut walk = Walk {
        nodes,
        prepared,
        blends,
        detail,
        pixel,
        path: Vec::new(),
        found: vec![Found::No; nodes.len()],
    };
    work.ask();
    let mut roots = prepared.roots.iter().filter(|_| !blends.is_empty());
    let found = roots.try_for_each(|&root| walk.node(root, 0, EVERYWHERE, work));
    let found = found.and_then(|()| turns.nodes().try_for_each(|i| walk.whole(i, work)));
    match found {
        Ok(()) => walk.found.iter().map(|found| *found != Found::No).collect(),
        Err(GaveUp) => vec![true; nodes.len()],
    }
}

const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 1e9, 1e9);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    No,
    /// The node, and maybe something in it.
    Node,
    /// With all that is in it.
    Whole,
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    blends: &'a Blends,
    detail: Detail,
    /// In scene px.
    pixel: f64,
    /// From the root to where the walk is.
    path: Vec<usize>,
    found: Vec<Found>,
}

impl Walk<'_> {
    /// `group` is where in the path the layer begins that node `i` is painted in, and `clip` what can be
    /// seen of it there.
    fn node(&mut self, i: usize, group: usize, clip: Rect, work: &mut Work) -> Result<(), GaveUp> {
        let n = &self.nodes[i];
        let hidden = self.detail.hides(self.prepared.lod.longest(i));
        if self.path.len() > MAX_DEPTH || !lod::paints(n) || hidden {
            return Ok(());
        }
        work.spend(STEP)?;
        self.path.push(i);
        let here = self.path.len() - 1;
        let area = self.prepared.extents[i].intersect(clip);
        // What is seen through a mask is painted into a layer of its own, and the mask into another.
        let run = self.prepared.masks.run(i);
        if self.blends.has_deeper(i) {
            for &k in run.unwrap_or_default() {
                self.node(k, here, clip, work)?;
            }
        }
        let group = if run.is_some() { here } else { group };
        if self.blends.mode(i).is_some() {
            self.whole(i, work)?;
            self.below(group, area, work)?;
        }
        let group = if isolates(n) { here } else { group };
        if self.blends.blends(i, n) {
            self.found[i] = self.found[i].max(Found::Node);
            let outer = n.shadow.iter().filter(|s| !s.inset);
            let mut outer = outer.chain(n.cast_shadows());
            let casts = outer.any(|s| !s.blend_mode.is_normal());
            if casts || self.blends.own(i) != Own::Within {
                self.below(group, area, work)?;
            }
        }
        // Most subtrees have nothing that blends.
        if self.blends.has_deeper(i) {
            let group = if self.blends.seals(i, self.detail) {
                here
            } else {
                group
            };
            let prepared = self.prepared;
            let clip = match prepared.turns.is_one(i) {
                // It is a group, all of which is drawn exactly.
                true => EVERYWHERE,
                false => clip,
            };
            let clip = match n.clip {
                true => clip.intersect(crate::geometry::rect(&n.bounds)),
                false => clip,
            };
            for &k in &prepared.children[i] {
                self.node(k, group, clip, work)?;
            }
        }
        self.path.pop();
        Ok(())
    }

    /// Everything over `area` that was painted from the start of `group` until the end of the path.
    fn below(&mut self, group: usize, area: Rect, work: &mut Work) -> Result<(), GaveUp> {
        let area = area.inflate(self.pixel, self.pixel);
        for at in group..self.path.len() {
            let i = self.path[at];
            self.found[i] = self.found[i].max(Found::Node);
            let Some(&next) = self.path.get(at + 1) else {
                break;
            };
            let prepared = self.prepared;
            for k in prepared.before(i, next) {
                self.over(k, area, work)?;
            }
        }
        Ok(())
    }

    /// What node `k` and those in it paint over `area`.
    fn over(&mut self, k: usize, area: Rect, work: &mut Work) -> Result<(), GaveUp> {
        work.spend(STEP)?;
        let extent = self.prepared.extents[k];
        let is_there = |r: Rect| r.width() > 0.0 && r.height() > 0.0;
        if self.found[k] == Found::Whole || !is_there(extent.intersect(area)) {
            return Ok(());
        }
        // In a turned one `area` is somewhere else.
        if area.contains_rect(extent) || self.prepared.turns.is_one(k) {
            return self.whole(k, work);
        }
        self.found[k] = Found::Node;
        let prepared = self.prepared;
        for kid in prepared.below(k) {
            self.over(kid, area, work)?;
        }
        Ok(())
    }

    fn whole(&mut self, k: usize, work: &mut Work) -> Result<(), GaveUp> {
        work.spend(STEP)?;
        if self.found[k] != Found::Whole {
            self.found[k] = Found::Whole;
            let prepared = self.prepared;
            for kid in prepared.below(k) {
                self.whole(kid, work)?;
            }
        }
        Ok(())
    }
}
