//! Which nodes of a scene need a picture made for them (Task 65), what of it shows, and which
//! pictures are in which: found once per [`Prepared`], in the order in which the encoder comes to
//! draw them, so that a picture only ever needs earlier ones. [`crate::made`] makes them.
//!
//! An effect is a [`Recipe`]: its variant says how far around a node it reaches and how it is made.
//! A layer effect is a picture of the node with everything in it, drawn in place of that. A
//! backdrop effect is one of what is behind the node: of everything that its group painted before
//! it, up to the root frame's edge and mirrored beyond it. A mask whose luminance no color can stand
//! for ([`crate::mask`]) is a picture as well.
use crate::blend::isolates;
use crate::cull;
use crate::geometry;
use crate::lod;
use crate::made::Pictures;
use crate::prepared::Prepared;
use fagent_layout::{backdrops_beyond_limit, Effect, Paint, SceneNode};
use std::collections::HashMap;
use vello_common::kurbo::Rect;

/// Deeper nodes are not painted.
const MAX_DEPTH: usize = 128;

/// How far past the edge of a mask what is behind it goes on, px: both would thin the pixels there.
const BEYOND_MASK: f64 = 2.0;

/// How a picture is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Recipe {
    /// Of the node, with this standard deviation in px.
    Blur(f64),
    /// Of what is behind it.
    BackdropBlur(f64),
    /// Of a mask: its luminance as alpha.
    Luminance,
}

impl Recipe {
    fn of(effect: &Effect) -> Self {
        match *effect {
            Effect::Blur { radius } => Self::Blur(radius.into()),
            Effect::BackdropBlur { radius } => Self::BackdropBlur(radius.into()),
        }
    }

    pub fn is_backdrop(self) -> bool {
        matches!(self, Self::BackdropBlur(_))
    }

    /// How far what a point shows may come from, px.
    pub fn reach(self) -> f64 {
        match self {
            // Less than 3 ‰ is further away.
            Self::Blur(sigma) | Self::BackdropBlur(sigma) => 3.0 * sigma + 1.0,
            // The pixels around it, which its edge is drawn with.
            Self::Luminance => 1.0,
        }
    }
}

/// What node `n` paints within `r` without its layer effect, with it.
pub(crate) fn grown(n: &SceneNode, r: Rect) -> Rect {
    match n.layer_effect().map(Recipe::of) {
        Some(recipe) if r.width() > 0.0 && r.height() > 0.0 => {
            r.inflate(recipe.reach(), recipe.reach())
        }
        _ => r,
    }
}

/// One picture that a scene needs.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub node: usize,
    pub recipe: Recipe,
    /// Everything of it that can be seen, scene px.
    pub display: Rect,
    /// The root frame's box: a backdrop ends there.
    pub root: Rect,
    /// The nodes from the root down to `node`.
    pub path: Vec<usize>,
    /// Where in `path` the group begins that a backdrop belongs to.
    pub group: usize,
    /// Other pictures it may show, in `Effects::items`.
    pub within: Vec<usize>,
    /// Another picture shows it.
    pub shown_in_another: bool,
    /// The fills of the node are in it, over what is behind them. Two parts that end together at
    /// the edge of a clip would need a layer for that, and a bar mostly ends where its frame does.
    pub filled: bool,
}

impl Item {
    /// Where what shows of it comes from.
    pub fn source(&self) -> Rect {
        let reach = self.recipe.reach();
        self.display.inflate(reach, reach)
    }
}

/// The pictures of one [`Prepared`].
#[derive(Debug, Default)]
pub(crate) struct Effects {
    pub items: Vec<Item>,
    /// By node, and whether it is that of its backdrop.
    at: HashMap<(usize, bool), usize>,
    /// Those of [`Recipe::Luminance`], by node.
    masks: HashMap<usize, usize>,
    pub made: Pictures,
}

impl Clone for Effects {
    /// Without the pictures: they are made again when needed.
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            at: self.at.clone(),
            masks: self.masks.clone(),
            made: Pictures::default(),
        }
    }
}

impl Effects {
    /// For `nodes`, the list `prepared` (whose tree and extents are complete) was built from.
    pub fn new(nodes: &[SceneNode], prepared: &Prepared) -> Self {
        if nodes.iter().all(|n| n.effects.is_empty()) && !prepared.masks.have_pictures() {
            return Self::default();
        }
        let beyond = backdrops_beyond_limit(nodes).map(|n| n.id.as_str());
        let mut walk = Walk {
            nodes,
            prepared,
            beyond: beyond.collect(),
            items: Vec::new(),
            path: Vec::new(),
        };
        for &root in &prepared.roots {
            let bounds = geometry::rect(&nodes[root].bounds);
            let around = Around {
                root: bounds,
                clip: EVERYWHERE,
                group: 0,
                since: 0,
            };
            walk.node(root, around);
        }
        let items = walk.items;
        let keys = items.iter().enumerate();
        let (masks, others): (Vec<_>, Vec<_>) =
            keys.partition(|(_, item)| item.recipe == Recipe::Luminance);
        let at = others.iter();
        let at = at.map(|(k, item)| ((item.node, item.recipe.is_backdrop()), *k));
        Self {
            at: at.collect(),
            masks: masks.iter().map(|(k, item)| (item.node, *k)).collect(),
            items,
            made: Pictures::default(),
        }
    }

    /// The picture for the backdrop of node `i`, or for the node itself.
    pub fn item(&self, i: usize, backdrop: bool) -> Option<usize> {
        self.at.get(&(i, backdrop)).copied()
    }

    /// The picture for the luminance of mask `i`.
    pub fn mask(&self, i: usize) -> Option<usize> {
        self.masks.get(&i).copied()
    }

    /// Whether the picture for the backdrop of node `i` has its fills.
    pub fn has_fills(&self, i: usize) -> bool {
        self.item(i, true).is_some_and(|k| self.items[k].filled)
    }

    /// The images that are in pictures, so that their pixels are needed on the CPU as well.
    pub fn images<'a>(&self, nodes: &'a [SceneNode], prepared: &Prepared) -> Vec<&'a str> {
        let mut found: Vec<&str> = Vec::new();
        let mut add = |n: &'a SceneNode| {
            for id in assets(n) {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        };
        for item in &self.items {
            let source = item.source();
            let mut left = Vec::new();
            if item.recipe.is_backdrop() {
                // Everything before the path that leads to the node.
                for pair in item.path[item.group..].windows(2) {
                    left.extend(prepared.before(pair[0], pair[1]));
                    if !prepared.masks(pair[0], pair[1]) {
                        add(&nodes[pair[0]]);
                    }
                }
            } else {
                // Not what is seen through it, when it is a mask.
                add(&nodes[item.node]);
                left.extend(&prepared.children[item.node]);
            }
            while let Some(i) = left.pop() {
                let shown = lod::paints(&nodes[i])
                    && cull::visible(prepared.extents[i], Default::default(), source);
                if shown {
                    add(&nodes[i]);
                    left.extend(prepared.below(i));
                }
            }
        }
        found
    }

    pub fn heap_bytes(&self) -> usize {
        let of = |item: &Item| (item.path.capacity() + item.within.capacity()) * size_of::<usize>();
        self.items.capacity() * size_of::<Item>()
            + self.items.iter().map(of).sum::<usize>()
            + self.at.capacity() * size_of::<((usize, bool), usize)>()
            + self.masks.capacity() * size_of::<(usize, usize)>()
            + self.made.heap_bytes()
    }
}

/// The images that `n` itself paints.
fn assets(n: &SceneNode) -> impl Iterator<Item = &str> {
    let own = n.asset_id.as_deref().filter(|_| n.kind == "image");
    own.into_iter().chain(n.paint_assets())
}

const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 1e9, 1e9);

/// What is around a node.
#[derive(Clone, Copy)]
struct Around {
    root: Rect,
    /// What can be seen of it.
    clip: Rect,
    /// Where in `Walk::path` the group begins that it belongs to, and how many pictures there were
    /// before that group.
    group: usize,
    since: usize,
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    /// Nodes that do not get their backdrop effect.
    beyond: Vec<&'a str>,
    items: Vec<Item>,
    path: Vec<usize>,
}

impl Walk<'_> {
    fn node(&mut self, i: usize, around: Around) {
        let n = &self.nodes[i];
        if self.path.len() > MAX_DEPTH || !lod::paints(n) {
            return;
        }
        self.path.push(i);
        match self.prepared.masks.run(i) {
            Some(run) => self.masked(i, run, around),
            None => self.itself(i, self.prepared.extents[i], around),
        }
        self.path.pop();
    }

    /// What is seen through mask `i`, and then the mask, on nothing.
    fn masked(&mut self, i: usize, run: &[usize], around: Around) {
        let whole = self.prepared.masks.whole(i);
        let own = whole.map_or(Rect::ZERO, |whole| whole.own);
        let group = Around {
            group: self.path.len() - 1,
            since: self.items.len(),
            clip: around.clip.intersect(own.inflate(BEYOND_MASK, BEYOND_MASK)),
            ..around
        };
        for &k in run {
            self.node(k, group);
        }
        let since = self.items.len();
        self.itself(i, own, Around { since, ..group });
        if self.prepared.masks.needs_picture(i) {
            // Its edge is in the picture, and that of the clip is cut from all that is masked.
            let shown = own.inflate(1.0, 1.0);
            let shown = shown.intersect(around.clip.inflate(1.0, 1.0));
            self.push(i, Recipe::Luminance, shown, group.group, since, around.root);
        }
    }

    /// Node `i` and what is in it, of which its masks leave `extent`.
    fn itself(&mut self, i: usize, extent: Rect, around: Around) {
        let n = &self.nodes[i];
        let before = self.items.len();
        let mut inside = around;
        let layer = n.layer_effect().map(Recipe::of);
        let near = extent.inflate(BEYOND_MASK, BEYOND_MASK);
        let shown = near
            .intersect(self.prepared.painted(i))
            .intersect(around.clip);
        if let Some(recipe) = layer {
            // Around it is cut what it leaves, not what goes into it.
            inside.clip = shown.inflate(recipe.reach(), recipe.reach());
        }
        self.backdrop(i, around.root, inside.clip, around);
        if isolates(n) {
            (inside.group, inside.since) = (self.path.len() - 1, before);
        }
        if n.clip {
            inside.clip = inside.clip.intersect(geometry::rect(&n.bounds));
        }
        for &k in &self.prepared.children[i] {
            self.node(k, inside);
        }
        if let Some(recipe) = layer {
            self.push(i, recipe, shown, around.group, before, around.root);
        }
    }

    fn backdrop(&mut self, i: usize, root: Rect, clip: Rect, around: Around) {
        let n = &self.nodes[i];
        let recipe = n.backdrop().map(Recipe::of);
        // Behind the first node of a group there is nothing.
        let first = self.path.len() - 1 == around.group;
        let Some(recipe) = recipe.filter(|_| !first && !self.beyond.contains(&n.id.as_str()))
        else {
            return;
        };
        // Nor does it show through an opaque fill.
        let lookup = self.prepared.cached(i, n);
        let is_text = n.kind == "text";
        if !is_text && lookup.get().fills().any(|fill| fill.is_opaque()) {
            return;
        }
        let bounds = geometry::rect(&n.bounds);
        let shown = bounds.intersect(root).intersect(clip);
        let all_solid = n
            .fills()
            .all(|(fill, mode)| matches!(fill, Paint::Solid(_)) && mode.is_normal());
        let filled = !is_text && all_solid && ends_within(&self.nodes[self.path[0]], n);
        if self.push(i, recipe, shown, around.group, around.since, root) {
            self.items.last_mut().expect("just pushed").filled = filled;
        }
    }

    fn push(
        &mut self,
        node: usize,
        recipe: Recipe,
        display: Rect,
        group: usize,
        since: usize,
        root: Rect,
    ) -> bool {
        if !(display.width() > 0.0 && display.height() > 0.0) {
            return false;
        }
        let mut item = Item {
            node,
            recipe,
            display,
            root,
            path: self.path.clone(),
            group,
            within: Vec::new(),
            shown_in_another: false,
            filled: false,
        };
        let source = item.source();
        for (k, other) in self.items.iter_mut().enumerate().skip(since) {
            if cull::visible(other.display, Default::default(), source) {
                other.shown_in_another = true;
                item.within.push(k);
            }
        }
        self.items.push(item);
        true
    }
}

/// Whether nothing of `n` is seen beyond its root `frame`, where there is nothing behind it.
pub(crate) fn ends_within(frame: &SceneNode, n: &SceneNode) -> bool {
    frame.clip || cull::Shape::of(frame).holds(geometry::rect(&n.bounds))
}
