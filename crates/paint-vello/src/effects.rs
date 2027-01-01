//! Which nodes of a scene need a picture made for them (Task 65), what of it shows, and which
//! pictures are in which: found once per [`Prepared`], in the order in which the encoder comes to
//! draw them, so that a picture only ever needs earlier ones. [`crate::made`] makes them.
//!
//! A picture is a [`Recipe`]: its variant says how far around a node it reaches and how it is made.
//! Layer effects are a picture of the node with everything in it, drawn in place of that. A
//! backdrop effect is one of what is behind the node: of everything that its group painted before
//! it, up to the root frame's edge and mirrored beyond it. A paint of the kind
//! [`fagent_layout::MadePaint`] is one of itself, which all nodes that are painted with it share. A
//! mask whose luminance no color can stand for ([`crate::mask`]) is a picture as well.
//!
//! What a pattern repeats is drawn like a root frame of its own: a node in it that needs a picture
//! may need another one there than where it is.
//!
//! The picture of a turned node, or of what is behind one, is upright, in the space of that ([`crate::turns`]), so
//! it is as sharp as any other. The copies of a repeated node share the pictures in it.
use crate::blend::one_picture;
use crate::color;
use crate::cull;
use crate::geometry;
use crate::lod;
use crate::made::Pictures;
use crate::mask;
use crate::paint::key;
use crate::prepared::Prepared;
use crate::turns::inward;
use fagent_layout::{
    backdrops_beyond_limit, BlendMode, Effect, Glass, MadePaint, Paint, PatternOffset, SceneNode,
    MAX_DITHER_COLORS,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
#[cfg(feature = "cpu")]
use std::sync::OnceLock;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::Color;

/// Deeper nodes are not painted, in what a pattern repeats neither.
const MAX_DEPTH: usize = 128;

/// Patterns in what a pattern repeats, and in that: as deep as a commit allows.
pub(crate) const MAX_CHAIN: usize = 8;

/// How far past the edge of a mask what is behind it goes on, px: both would thin the pixels there.
const BEYOND_MASK: f64 = 2.0;

/// How a picture is made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Recipe {
    /// Of the node, with this standard deviation in px.
    Blur(f64),
    /// Of the node, with other or several effects, one after the other.
    Steps(Vec<Step>),
    /// Of what is behind it.
    BackdropBlur(f64),
    GrowingBackdropBlur(Growing),
    Glass(Glass),
    /// Of the box of the node, to be repeated.
    Tile(Cell),
    /// Of nothing in the scene.
    Drawn(MadePaint),
    /// Of a mask: its luminance as alpha.
    Luminance,
}

/// One effect on a layer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Blur(f64),
    GrowingBlur(Growing),
    /// Moved by noise.
    Texture {
        size: f64,
        radius: f64,
    },
    /// The color of the dots, unless it is their own, and that between them.
    Halftone {
        size: f64,
        colors: [Option<Color>; 2],
    },
    /// Empty for one level per channel.
    Dither {
        size: f64,
        colors: Vec<Color>,
    },
}

/// A blur that is not the same everywhere in a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Growing {
    /// The standard deviations at the ends of the line, px. Beyond them it stays.
    pub ends: [f64; 2],
    /// Of the line, as that of a gradient.
    pub angle: f32,
}

impl Growing {
    fn new(radius: &[f32; 2], angle: f32) -> Self {
        Self {
            ends: radius.map(f64::from),
            angle,
        }
    }

    pub fn widest(&self) -> f64 {
        self.ends[0].max(self.ends[1])
    }

    pub fn finest(&self) -> f64 {
        self.ends[0].min(self.ends[1])
    }
}

/// How much less red and more blue is bent than green, at the full dispersion of a glass.
const DISPERSED: f64 = 0.2;

/// How far the edge of `glass` moves red, green and blue at the most, px: from inside the box to its
/// outline.
pub(crate) fn bent(glass: &Glass) -> [f64; 3] {
    let by = f64::from(glass.refraction) * f64::from(glass.depth);
    let apart = DISPERSED * f64::from(glass.dispersion);
    [by * (1.0 - apart), by, by * (1.0 + apart)]
}

/// How a node is repeated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cell {
    pub scale: f64,
    pub gap: f64,
    pub offset: Option<PatternOffset>,
}

impl Step {
    fn of(effect: &Effect) -> Option<Self> {
        let colors = |list: &[String]| -> Vec<Color> {
            let parsed = list.iter().take(MAX_DITHER_COLORS);
            parsed.filter_map(|c| color::parse(c)).collect()
        };
        Some(match effect {
            Effect::Blur { radius } => Self::Blur((*radius).into()),
            Effect::GrowingBlur { radius, angle } => {
                Self::GrowingBlur(Growing::new(radius, *angle))
            }
            Effect::Texture { size, radius } => Self::Texture {
                size: (*size).into(),
                radius: (*radius).into(),
            },
            Effect::Halftone { size, colors: list } => {
                let mut list = colors(list).into_iter();
                Self::Halftone {
                    size: (*size).into(),
                    colors: [list.next(), list.next()],
                }
            }
            Effect::Dither { size, colors: list } => Self::Dither {
                size: (*size).into(),
                colors: colors(list),
            },
            Effect::BackdropBlur { .. } | Effect::GrowingBackdropBlur { .. } | Effect::Glass(_) => {
                return None
            }
        })
    }

    /// How far what a point shows may come from, px.
    pub fn reach(&self) -> f64 {
        match self {
            // Less than 3 ‰ is further away.
            Self::Blur(sigma) => 3.0 * sigma + 1.0,
            Self::GrowingBlur(growing) => Self::Blur(growing.widest()).reach(),
            Self::Texture { radius, .. } => radius + 1.0,
            // Dots and squares have the mean color of what is there; a dot is on a turned grid.
            Self::Halftone { size, .. } => 1.5 * size + 1.0,
            Self::Dither { size, .. } => size + 1.0,
        }
    }

    /// How far it paints out of the layer.
    fn growth(&self) -> f64 {
        match self {
            Self::Blur(_) | Self::GrowingBlur(_) | Self::Texture { .. } => self.reach(),
            Self::Halftone { .. } | Self::Dither { .. } => 0.0,
        }
    }
}

impl Recipe {
    /// Of the effects of `n` on itself.
    fn of_layer(n: &SceneNode) -> Option<Self> {
        // Most nodes have none.
        n.layer_effect()?;
        let steps: Vec<Step> = n.layer_effects().filter_map(Step::of).collect();
        Some(match *steps {
            [Step::Blur(sigma)] => Self::Blur(sigma),
            _ => Self::Steps(steps),
        })
    }

    fn of_backdrop(n: &SceneNode) -> Option<Self> {
        match n.backdrop()? {
            Effect::BackdropBlur { radius } => Some(Self::BackdropBlur((*radius).into())),
            Effect::GrowingBackdropBlur { radius, angle } => {
                Some(Self::GrowingBackdropBlur(Growing::new(radius, *angle)))
            }
            Effect::Glass(glass) => Some(Self::Glass(*glass)),
            _ => None,
        }
    }

    pub fn is_backdrop(&self) -> bool {
        matches!(
            self,
            Self::BackdropBlur(_) | Self::GrowingBackdropBlur(_) | Self::Glass(_)
        )
    }

    /// Whether a fill may blend with what is behind the node in the picture of that, which hides all of it. A glass that
    /// is not frosted has nothing in it where it does not bend the light, nor has a blur that grows from nothing.
    /// The pictures of blurs have few pixels, and what lies between two of them blends in some modes unlike either.
    fn takes(&self, mode: BlendMode) -> bool {
        let is_even = !matches!(mode, BlendMode::ColorDodge | BlendMode::Saturation);
        match self {
            Self::BackdropBlur(_) => is_even,
            Self::GrowingBackdropBlur(growing) => growing.finest() > 0.0 && is_even,
            Self::Glass(glass) => glass.radius > 0.0,
            _ => false,
        }
    }

    /// Whether its picture may be as coarse as it is looked at. The others have their pixels at every zoom: they are
    /// few, or another number of them would look different.
    fn may_be_coarse(&self) -> bool {
        matches!(self, Self::GrowingBackdropBlur(_) | Self::Glass(_))
    }

    /// Whether it is for a paint, which any number of nodes may have.
    pub fn is_paint(&self) -> bool {
        matches!(self, Self::Tile(_) | Self::Drawn(_))
    }

    /// How far what a point shows may come from, px.
    pub fn reach(&self) -> f64 {
        match self {
            Self::Blur(sigma) | Self::BackdropBlur(sigma) => Step::Blur(*sigma).reach(),
            Self::GrowingBackdropBlur(growing) => Step::Blur(growing.widest()).reach(),
            Self::Glass(glass) => bent(glass)[2] + Step::Blur(glass.radius.into()).reach(),
            Self::Steps(steps) => steps.iter().map(Step::reach).sum(),
            // The pixels around it, which its edge is drawn with.
            Self::Luminance => 1.0,
            Self::Tile(_) | Self::Drawn(_) => 0.0,
        }
    }
}

/// What node `n` paints within `r` without its layer effects, with them.
pub(crate) fn grown(n: &SceneNode, r: Rect) -> Rect {
    if n.effects.is_empty() || r.width() <= 0.0 || r.height() <= 0.0 {
        return r;
    }
    let steps = n.layer_effects().filter_map(Step::of);
    let by = steps.map(|step| step.growth()).sum();
    r.inflate(by, by)
}

/// One picture that a scene needs.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    /// The one that is repeated, for a pattern.
    pub node: usize,
    pub recipe: Recipe,
    /// Everything of it that can be seen, in the space of its node.
    pub display: Rect,
    /// Where in the root frame that is. For a paint everything it is seen on.
    pub seen: Rect,
    /// The box around the root frame in that space: a backdrop ends there.
    pub root: Rect,
    /// From that space to the one of the root frame; `None` when they are the same.
    pub turn: Option<Affine>,
    /// It is in a node that is repeated, so in more places than that.
    pub copied: bool,
    /// The nodes from the root down to `node`.
    pub path: Vec<usize>,
    /// Where in `path` the group begins that a backdrop belongs to.
    pub group: usize,
    /// Other pictures it may show, in `Effects::items`.
    pub within: Vec<usize>,
    /// Another picture shows it.
    pub shown_in_another: bool,
    /// It is as fine as the view needs: [`Recipe::may_be_coarse`], and no picture shows it that is not made anew for
    /// another zoom.
    pub follows_zoom: bool,
    /// One like that shows in it, or in what does.
    pub shows_follower: bool,
    /// The fills of the node are in it, over what is behind them or blended with that. Two parts that end together at
    /// the edge of a clip would need a layer for that, and a bar mostly ends where its frame does.
    pub filled: bool,
    /// The node that a pattern repeats, when it is for something in the picture of that.
    pub tile: Option<usize>,
    /// The nodes that are painted with it.
    pub users: Vec<usize>,
}

impl Item {
    /// Where what shows of it comes from.
    pub fn source(&self) -> Rect {
        let reach = self.recipe.reach();
        self.display.inflate(reach, reach)
    }

    /// Whether `other`, of another version of the scene, is the same effect in the same place.
    pub fn is_like(&self, other: &Self) -> bool {
        // Layers and masks show nothing of what is around them.
        let is_alone = !self.recipe.is_backdrop() && !matches!(self.recipe, Recipe::Tile(_));
        self.recipe == other.recipe
            && (self.display, self.filled) == (other.display, other.filled)
            && (is_alone || (self.root, self.turn) == (other.root, other.turn))
    }

    /// The box around `r`, in the space of its node, in that of the root frame.
    pub fn outward(&self, r: Rect) -> Rect {
        self.turn.map_or(r, |turn| turn.transform_rect_bbox(r))
    }
}

/// The pictures of one [`Prepared`].
#[derive(Debug, Default)]
pub(crate) struct Effects {
    pub items: Vec<Item>,
    /// By node, whether it is that of its backdrop, and [`Item::tile`].
    at: HashMap<(usize, bool, Option<usize>), usize>,
    /// By [`key`].
    paints: HashMap<u64, usize>,
    /// Those of [`Recipe::Luminance`], by node and [`Item::tile`].
    masks: HashMap<(usize, Option<usize>), usize>,
    /// Pixels of each picture if it were the only one, and what each may have of them, once they are known
    /// ([`crate::made`]).
    #[cfg(feature = "cpu")]
    pub wanted: OnceLock<(Vec<f64>, f64)>,
    /// Pictures of patterns are wanted for other boxes than those of the scene.
    #[cfg(feature = "cpu")]
    pub whole_tiles: bool,
    pub made: Pictures,
}

impl Clone for Effects {
    /// Without the pictures: they are made again when needed.
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            at: self.at.clone(),
            paints: self.paints.clone(),
            masks: self.masks.clone(),
            #[cfg(feature = "cpu")]
            wanted: OnceLock::new(),
            #[cfg(feature = "cpu")]
            whole_tiles: self.whole_tiles,
            made: Pictures::default(),
        }
    }
}

impl Effects {
    /// For `nodes`, the list `prepared` (whose tree and extents are complete) was built from, perhaps
    /// `for_board` ([`Prepared::for_board`]).
    pub fn new(nodes: &[SceneNode], prepared: &Prepared, for_board: bool) -> Self {
        let has_paint = nodes.iter().any(|n| made_paints(n).next().is_some());
        let has_effect = nodes.iter().any(|n| !n.effects.is_empty());
        if !has_paint && !has_effect && !prepared.masks.have_pictures() {
            return Self::default();
        }
        let beyond = backdrops_beyond_limit(nodes).map(|n| n.id.as_str());
        let index = nodes.iter().enumerate().filter(|_| has_paint);
        let index: HashMap<&str, usize> = index.map(|(i, n)| (n.id.as_str(), i)).collect();
        let sources = nodes.iter().flat_map(made_paints).filter_map(|paint| {
            let MadePaint::Pattern { node_id, .. } = paint else {
                return None;
            };
            index.get(node_id.as_str()).copied()
        });
        let mut walk = Walk {
            nodes,
            prepared,
            for_board,
            beyond: beyond.collect(),
            sources: sources.collect(),
            index,
            items: Vec::new(),
            paints: HashMap::new(),
            repeated: HashMap::new(),
            path: Vec::new(),
            depth: 0,
            shown: Vec::new(),
            open: Vec::new(),
        };
        for &root in &prepared.roots {
            let bounds = geometry::rect(&nodes[root].bounds);
            walk.shown.clear();
            walk.node(root, Around::root(bounds, EVERYWHERE));
        }
        let Walk {
            mut items, paints, ..
        } = walk;
        find_followers(&mut items);
        let keys = items.iter().enumerate();
        let keys = keys.filter(|(_, item)| !item.recipe.is_paint());
        let (masks, others): (Vec<_>, Vec<_>) =
            keys.partition(|(_, item)| matches!(item.recipe, Recipe::Luminance));
        let masks = masks.iter().map(|(k, item)| ((item.node, item.tile), *k));
        let at = others.iter();
        let at = at.map(|(k, item)| ((item.node, item.recipe.is_backdrop(), item.tile), *k));
        Self {
            at: at.collect(),
            masks: masks.collect(),
            items,
            paints,
            ..Self::default()
        }
    }

    /// The picture for the backdrop of node `i`, or for the node itself, in that of what a pattern
    /// repeats when there is a `tile`.
    pub fn item(&self, i: usize, backdrop: bool, tile: Option<usize>) -> Option<usize> {
        self.at.get(&(i, backdrop, tile)).copied()
    }

    /// The picture of `paint`.
    pub fn paint(&self, paint: &MadePaint) -> Option<usize> {
        self.paints.get(&key(paint)).copied()
    }

    /// The picture for the luminance of mask `i`, as [`Effects::item`].
    pub fn mask(&self, i: usize, tile: Option<usize>) -> Option<usize> {
        self.masks.get(&(i, tile)).copied()
    }

    /// Whether the picture for the backdrop of node `i` has its fills.
    pub fn has_fills(&self, i: usize) -> bool {
        self.item(i, true, None)
            .is_some_and(|k| self.items[k].filled)
    }

    /// The images that are in pictures, so that their pixels are needed on the CPU as well.
    pub fn images<'a>(&self, nodes: &'a [SceneNode], prepared: &Prepared) -> Vec<Cow<'a, str>> {
        let mut found: Vec<Cow<'a, str>> = Vec::new();
        let mut add = |n: &'a SceneNode| {
            for id in n.images() {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        };
        for item in &self.items {
            let source = match item.recipe {
                Recipe::Drawn(_) => continue,
                Recipe::Tile(_) => item.root,
                _ => item.source(),
            };
            let source = item.outward(source);
            let turns = &prepared.turns;
            // With the way from there to the root frame; none for what is painted in many places.
            let mut left: Vec<(usize, Option<Affine>)> = Vec::new();
            if item.recipe.is_backdrop() {
                // Everything before the path that leads to the node.
                for at in item.group + 1..item.path.len() {
                    let pair = [item.path[at - 1], item.path[at]];
                    let way = Some(prepared.way(&item.path[..=at]));
                    left.extend(prepared.before(pair[0], pair[1]).map(|k| (k, way)));
                    if !prepared.masks(pair[0], pair[1]) {
                        add(&nodes[pair[0]]);
                    }
                }
            } else {
                // Not what is seen through it, when it is a mask. What a pattern repeats need not be
                // seen itself.
                add(&nodes[item.node]);
                let mut way = item.turn.unwrap_or_default();
                if matches!(item.recipe, Recipe::Luminance) {
                    way *= turns.of(item.node).unwrap_or_default();
                }
                let once = !item.copied && turns.places(item.node).is_none();
                let way = once.then_some(way);
                left.extend(prepared.children[item.node].iter().map(|&k| (k, way)));
            }
            while let Some((i, way)) = left.pop() {
                let in_sight = |way| cull::visible(prepared.extents[i], way, source);
                if lod::paints(&nodes[i]) && way.is_none_or(in_sight) {
                    add(&nodes[i]);
                    let inside = way.filter(|_| turns.places(i).is_none());
                    let inside = inside.map(|way| way * turns.of(i).unwrap_or_default());
                    left.extend(prepared.children[i].iter().map(|&k| (k, inside)));
                    let run = prepared.masks.run(i).unwrap_or_default();
                    left.extend(run.iter().map(|&k| (k, way)));
                }
            }
        }
        found
    }

    pub fn heap_bytes(&self) -> usize {
        let of = |item: &Item| {
            (item.path.capacity() + item.within.capacity() + item.users.capacity())
                * size_of::<usize>()
        };
        self.items.capacity() * size_of::<Item>()
            + self.items.iter().map(of).sum::<usize>()
            + self.at.capacity() * size_of::<((usize, bool, Option<usize>), usize)>()
            + self.paints.capacity() * size_of::<(u64, usize)>()
            + self.masks.capacity() * size_of::<((usize, Option<usize>), usize)>()
            + self.made.heap_bytes()
    }
}

/// The paints of `n` that need a picture.
pub(crate) fn made_paints(n: &SceneNode) -> impl Iterator<Item = &MadePaint> {
    n.paints().filter_map(|paint| match paint {
        Paint::Made(made) => Some(made),
        _ => None,
    })
}

const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 1e9, 1e9);

/// What is around a node.
#[derive(Clone, Copy)]
struct Around {
    /// The box around the root frame, and what can be seen of the node, in the space that the node is in.
    root: Rect,
    clip: Rect,
    /// From there to the root frame; `None` when that is the same.
    turn: Option<Affine>,
    /// Where in the root frame everything is that a repeated node paints which this is in.
    copies: Option<Rect>,
    /// Where in `Walk::path` the group begins that it belongs to, and how much of `Walk::shown` was
    /// before that group.
    group: usize,
    since: usize,
}

impl Around {
    fn root(root: Rect, clip: Rect) -> Self {
        Self {
            root,
            clip,
            turn: None,
            copies: None,
            group: 0,
            since: 0,
        }
    }

    /// In the space from which `turn` leads into this one.
    fn within(self, turn: Affine) -> Self {
        Self {
            root: inward(turn, self.root),
            clip: inward(turn, self.clip),
            turn: Some(self.turn.unwrap_or_default() * turn),
            ..self
        }
    }

    /// Where in the root frame `r` is seen.
    fn seen(&self, r: Rect) -> Rect {
        let turned = self.turn.map_or(r, |turn| turn.transform_rect_bbox(r));
        self.copies.unwrap_or(turned)
    }
}

struct Walk<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    for_board: bool,
    /// Nodes that do not get their backdrop effect.
    beyond: Vec<&'a str>,
    /// By ID, where there are patterns.
    index: HashMap<&'a str, usize>,
    /// The nodes that patterns repeat.
    sources: HashSet<usize>,
    items: Vec<Item>,
    paints: HashMap<u64, usize>,
    /// The nodes that patterns repeat, with the pictures that show in each.
    repeated: HashMap<usize, Vec<usize>>,
    path: Vec<usize>,
    /// Nodes that the walk is in, through patterns too: each takes some of the stack.
    depth: usize,
    /// The pictures drawn so far in the root frame that the walk is in, or in the node that a
    /// pattern repeats, and where.
    shown: Vec<(usize, Rect)>,
    /// The nodes that patterns repeat and the walk is in, the outermost first.
    open: Vec<usize>,
}

impl Walk<'_> {
    fn node(&mut self, i: usize, around: Around) {
        if self.depth <= MAX_DEPTH && lod::paints(&self.nodes[i]) {
            self.painted(i, around);
        }
    }

    fn painted(&mut self, i: usize, around: Around) {
        self.path.push(i);
        self.depth += 1;
        match self.prepared.masks.run(i) {
            Some(run) => self.masked(i, run, around),
            None => self.itself(i, around),
        }
        self.depth -= 1;
        self.path.pop();
    }

    /// What is seen through mask `i`, and then the mask, on nothing.
    fn masked(&mut self, i: usize, run: &[usize], around: Around) {
        let own = self.own(i);
        let group = Around {
            group: self.path.len() - 1,
            since: self.shown.len(),
            clip: around.clip.intersect(own.inflate(BEYOND_MASK, BEYOND_MASK)),
            ..around
        };
        for &k in run {
            self.node(k, group);
        }
        let since = self.shown.len();
        self.itself(i, Around { since, ..group });
        if self.prepared.masks.needs_picture(i) {
            // Its edge is in the picture, and that of the clip is cut from all that is masked.
            let shown = own.inflate(1.0, 1.0);
            let shown = shown.intersect(around.clip.inflate(1.0, 1.0));
            self.push(i, Recipe::Luminance, shown, Around { since, ..group });
        }
    }

    /// What is seen of all that node `i` paints itself, without what is seen through it, in its parent.
    fn own(&self, i: usize) -> Rect {
        let whole = self.prepared.masks.whole(i);
        whole.map_or(self.prepared.extents[i], |whole| whole.own)
    }

    /// Node `i`, the last of the path, and what is in it.
    fn itself(&mut self, i: usize, around: Around) {
        let n = &self.nodes[i];
        let before = self.shown.len();
        // What a pattern repeats is upright.
        let turn = self.prepared.turns.of(i);
        let turn = turn.filter(|_| self.open.last() != Some(&i));
        let around = turn.map_or(around, |turn| around.within(turn));
        let mut inside = around;
        let layer = Recipe::of_layer(n);
        let painted = self.prepared.painted(i);
        let near = mask::cut(n, painted).inflate(BEYOND_MASK, BEYOND_MASK);
        let shown = near.intersect(painted).intersect(around.clip);
        if let Some(recipe) = &layer {
            // Around it is cut what it leaves, not what goes into it.
            inside.clip = shown.inflate(recipe.reach(), recipe.reach());
        }
        if let Some(places) = self.prepared.turns.places(i) {
            inside.copies = Some(around.seen(painted.intersect(inside.clip)));
            let clips = places.iter().map(|at| inward(*at, inside.clip));
            inside.clip = clips.reduce(|a, b| a.union(b)).unwrap_or(inside.clip);
        }
        self.backdrop(i, inside);
        self.paints(i, inside.seen(painted.intersect(inside.clip)));
        if one_picture(n) {
            (inside.group, inside.since) = (self.path.len() - 1, before);
        }
        if n.clip {
            inside.clip = inside.clip.intersect(geometry::rect(&n.bounds));
        }
        for &k in &self.prepared.children[i] {
            self.node(k, inside);
        }
        if let Some(recipe) = layer {
            let since = before;
            self.push(i, recipe, shown, Around { since, ..around });
        }
    }

    fn backdrop(&mut self, i: usize, around: Around) {
        let n = &self.nodes[i];
        let recipe = Recipe::of_backdrop(n);
        // Behind the first node of a group there is nothing, and behind copies there are many things.
        let none = self.path.len() - 1 == around.group || around.copies.is_some();
        let Some(recipe) = recipe.filter(|_| !none && !self.beyond.contains(&n.id.as_str())) else {
            return;
        };
        // Nor does it show through an opaque fill.
        let lookup = self.prepared.cached(i, n);
        let is_text = n.kind == "text";
        if !is_text && lookup.get().fills().any(|fill| fill.is_opaque()) {
            return;
        }
        let bounds = geometry::rect(&n.bounds);
        let shown = bounds.intersect(around.root).intersect(around.clip);
        let is_over_opaque = self.is_over_opaque(around);
        let mut modes = n.fills().map(|(_, mode)| mode);
        let meets_all = modes.all(|mode| mode.is_normal() || is_over_opaque && recipe.takes(mode));
        let all_solid = n.fills().all(|(fill, _)| matches!(fill, Paint::Solid(_)));
        let ends = ends_within(&self.nodes[self.path[0]], around.seen(bounds));
        let filled = !is_text && all_solid && meets_all && ends;
        if self.push(i, recipe, shown, around) {
            self.items.last_mut().expect("just pushed").filled = filled;
        }
    }

    /// Whether the board shows nothing through what is behind the last node of the path: it is not in a group within
    /// its root frame, which has an opaque fill. What blends with a picture of that meets all it would meet on the
    /// board. What a pattern repeats meets less where that is painted, and a node paints its fills in the same way
    /// everywhere ([`crate::blend`]).
    fn is_over_opaque(&self, around: Around) -> bool {
        let is_repeated = |i| self.sources.contains(i);
        if !self.for_board || around.group > 0 || self.path.iter().any(is_repeated) {
            return false;
        }
        let root = self.path[0];
        let lookup = self.prepared.cached(root, &self.nodes[root]);
        let mut fills = lookup.get().fills();
        fills.any(|fill| fill.is_opaque())
    }

    /// `display` is in the space of `node`, which is what `around` is around.
    fn push(&mut self, node: usize, recipe: Recipe, display: Rect, around: Around) -> bool {
        if is_empty(display) {
            return false;
        }
        let mut item = Item {
            node,
            recipe,
            display,
            seen: around.seen(display),
            root: around.root,
            turn: around.turn,
            copied: around.copies.is_some(),
            path: self.path.clone(),
            group: around.group,
            within: Vec::new(),
            shown_in_another: false,
            follows_zoom: false,
            shows_follower: false,
            filled: false,
            tile: self.open.last().copied(),
            users: Vec::new(),
        };
        let source = around.seen(item.source());
        for &(k, shown) in &self.shown[around.since..] {
            if cull::visible(shown, Default::default(), source) && !item.within.contains(&k) {
                self.items[k].shown_in_another = true;
                item.within.push(k);
            }
        }
        self.shown.push((self.items.len(), item.seen));
        self.items.push(item);
        true
    }

    /// The pictures of what node `i`, of which `shown` of the root frame can be seen, is painted with.
    fn paints(&mut self, i: usize, shown: Rect) {
        if is_empty(shown) {
            return;
        }
        for paint in made_paints(&self.nodes[i]) {
            let known = self.paints.get(&key(paint)).copied();
            let Some(k) = known.or_else(|| self.paint(paint)) else {
                continue;
            };
            let item = &mut self.items[k];
            item.seen = match item.users.is_empty() {
                true => shown,
                false => item.seen.union(shown),
            };
            item.users.push(i);
            self.shown.push((k, shown));
        }
    }

    /// `None` when `paint` repeats a node that has no picture: it is hidden, or needs `paint` itself.
    fn paint(&mut self, paint: &MadePaint) -> Option<usize> {
        let mut item = Item {
            node: 0,
            recipe: Recipe::Drawn(paint.clone()),
            display: Rect::ZERO,
            seen: Rect::ZERO,
            root: Rect::ZERO,
            turn: None,
            copied: false,
            path: Vec::new(),
            group: 0,
            within: Vec::new(),
            shown_in_another: false,
            follows_zoom: false,
            shows_follower: false,
            filled: false,
            tile: None,
            users: Vec::new(),
        };
        if let MadePaint::Pattern {
            node_id,
            scale,
            gap,
            offset,
            ..
        } = paint
        {
            let node = *self.index.get(node_id.as_str())?;
            item.within = self.repeated(node)?;
            item.recipe = Recipe::Tile(Cell {
                scale: (*scale).into(),
                gap: (*gap).into(),
                offset: *offset,
            });
            (item.node, item.tile) = (node, Some(node));
            item.root = geometry::rect(&self.nodes[node].bounds);
        }
        for &k in &item.within {
            self.items[k].shown_in_another = true;
        }
        let k = self.items.len();
        self.items.push(item);
        self.paints.insert(key(paint), k);
        Some(k)
    }

    /// Finds the pictures in node `i`, which a pattern repeats, as if it were a root frame: of what is
    /// around it, and of its own opacity, there is nothing in its picture.
    fn repeated(&mut self, i: usize) -> Option<Vec<usize>> {
        if let Some(within) = self.repeated.get(&i) {
            return Some(within.clone());
        }
        let bounds = geometry::rect(&self.nodes[i].bounds);
        let deep = self.open.len() >= MAX_CHAIN || self.open.contains(&i);
        if self.nodes[i].hidden || is_empty(bounds) || deep {
            return None;
        }
        let path = std::mem::take(&mut self.path);
        let shown = std::mem::take(&mut self.shown);
        self.open.push(i);
        self.path.push(i);
        self.depth += 1;
        // If it is a mask, without what is seen through it.
        self.itself(i, Around::root(bounds, bounds));
        self.depth -= 1;
        self.open.pop();
        self.path = path;
        let mut within: Vec<usize> = Vec::new();
        for (k, _) in std::mem::replace(&mut self.shown, shown) {
            if !within.contains(&k) {
                within.push(k);
            }
        }
        self.repeated.insert(i, within.clone());
        Some(within)
    }
}

/// Sets [`Item::follows_zoom`] and [`Item::shows_follower`].
fn find_followers(items: &mut [Item]) {
    let mut follows: Vec<bool> = items.iter().map(|i| i.recipe.may_be_coarse()).collect();
    // Those that show others come after them.
    for (k, item) in items.iter().enumerate().rev() {
        if !follows[k] {
            debug_assert!(item.within.iter().all(|&other| other < k));
            item.within.iter().for_each(|&other| follows[other] = false);
        }
    }
    for k in 0..items.len() {
        let mut within = items[k].within.iter().map(|&other| &items[other]);
        let shows = within.any(|other| other.follows_zoom || other.shows_follower);
        (items[k].follows_zoom, items[k].shows_follower) = (follows[k], shows);
    }
}

fn is_empty(r: Rect) -> bool {
    !(r.width() > 0.0 && r.height() > 0.0)
}

/// Whether nothing of a box that is `seen` in its root `frame` is seen beyond that, where there is nothing
/// behind it.
pub(crate) fn ends_within(frame: &SceneNode, seen: Rect) -> bool {
    frame.clip || cull::Shape::of(frame).holds(seen)
}
