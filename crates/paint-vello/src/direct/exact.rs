//! What has to be drawn as the layered drawing does it, because something blends with it or because it is
//! turned.
//!
//! The bounds in [`super::edge`] hold for parts that are put over one another: what is off below a part
//! shows less through it, never more. A blend mode has no such limit. Under `color-dodge` one step
//! of 255 can become all of them. So nothing below what blends, and nothing in it, may be off at all: it
//! keeps its layers and filters. What is painted after it is free again.
//!
//! Most modes are not like that: those that are gentle ([`is_gentle`]) make a difference below them at most
//! twice as large. A shadow there may be computed like any other ([`super::blur`]), and only what is under or in
//! one of the others is [`Exact::steep`] and has the filter for its shadows.
//!
//! What a plan knows of edges is about level and upright ones, and about boxes that lie in one space. So
//! everything in a node that is turned or repeated ([`crate::turns`]) keeps its layers too.
use super::sweep::{GaveUp, Work};
use crate::blend::{isolates, Blends, Detail, Own};
use crate::lod;
use crate::prepared::Prepared;
use fagent_layout::{BlendMode, SceneNode};
use vello_common::kurbo::Rect;

/// Deeper nodes are not painted.
const MAX_DEPTH: usize = 128;

/// What asking about one node costs, in the steps of [`Work`].
const STEP: usize = 10;

/// What keeps its layers, by node. Both lists are empty when nothing blends or is turned.
#[derive(Clone, Debug, Default)]
pub(super) struct Exact {
    /// All of them when there is no time to find out.
    pub nodes: Vec<bool>,
    /// Those of them whose shadows keep their filter too.
    pub steep: Vec<bool>,
}

impl Exact {
    pub fn is_exact(&self, i: usize) -> bool {
        self.nodes.get(i).copied().unwrap_or(false)
    }

    pub fn is_steep(&self, i: usize) -> bool {
        self.steep.get(i).copied().unwrap_or(false)
    }
}

/// Whether what `mode` makes of two colors changes by no more than twice as much as one of them does: the slope
/// of its formula is 2 at the most. That of a fill by `luminosity` is up to 4, but only over strong colors that it
/// makes nearly black or white.
fn is_gentle(mode: BlendMode) -> bool {
    matches!(
        mode,
        BlendMode::Normal
            | BlendMode::Multiply
            | BlendMode::Screen
            | BlendMode::Overlay
            | BlendMode::Darken
            | BlendMode::Lighten
            | BlendMode::HardLight
            | BlendMode::Luminosity
    )
}

/// Whether `n` itself or something it paints blends in another way.
fn is_steep(n: &SceneNode) -> bool {
    let vector = n.vector.iter().flat_map(|vector| &vector.extra_fills);
    let fills = n.extra_fills.iter().chain(vector).map(|f| f.blend_mode);
    let shadows = n.shadow.iter().chain(n.cast_shadows());
    let shadows = shadows.map(|s| s.blend_mode);
    // Of a whole node by `luminosity` it is more: there the shadows are in what gives the light.
    fills
        .chain(shadows)
        .chain([n.blend_mode])
        .any(|mode| !is_gentle(mode))
        || n.blend_mode == BlendMode::Luminosity
}

pub(super) fn exact(
    nodes: &[SceneNode],
    prepared: &Prepared,
    detail: Detail,
    pixel: f64,
    work: &mut Work,
) -> Exact {
    if prepared.blends.is_empty() && prepared.turns.is_empty() {
        return Exact::default();
    }
    let mut found = |only: fn(&SceneNode) -> bool| {
        let around = (nodes, prepared, detail, pixel);
        under(around, only, work)
    };
    let all = found(|_| true);
    let steep = match nodes.iter().any(is_steep) || !prepared.turns.is_empty() {
        true => found(is_steep),
        false => vec![false; nodes.len()],
    };
    Exact { nodes: all, steep }
}

/// What is under or in the nodes that blend and that `only` names, and whatever is turned.
fn under(
    (nodes, prepared, detail, pixel): (&[SceneNode], &Prepared, Detail, f64),
    only: fn(&SceneNode) -> bool,
    work: &mut Work,
) -> Vec<bool> {
    let (blends, turns) = (&prepared.blends, &prepared.turns);
    let mut walk = Walk {
        nodes,
        prepared,
        blends,
        only,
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
    /// Whether a node that blends counts.
    only: fn(&SceneNode) -> bool,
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
        let counts = (self.only)(n);
        if counts && self.blends.mode(i).is_some() {
            self.whole(i, work)?;
            self.below(group, area, work)?;
        }
        let group = if isolates(n) { here } else { group };
        if counts && self.blends.blends(i, n) {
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
