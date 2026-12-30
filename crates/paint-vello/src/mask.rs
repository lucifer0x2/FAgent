//! What is seen through something else (Task 65, P7): a node through a paint of its own (`mask`), and
//! siblings through a node below them (`isMask`). Either way what is seen is one picture first, a group
//! like those of [`crate::blend`], and the mask is a layer in it that keeps what it covers (`DestIn`).
//!
//! # Siblings
//!
//! A mask and the siblings after it, up to the next mask, are one thing for their parent: that is what
//! [`Masks::new`] makes of the tree. In the children of the parent the mask stands for all of them, and
//! they are its *run*. So whoever walks over children has one entry for the whole, in its place, with its
//! extent and its stand-in. One that comes to a node asks [`Masks::run`] first; [`crate::prepared::Prepared::below`]
//! and [`crate::prepared::Prepared::before`] are for those who only need to know what is there.
//!
//! What the mask itself paints is drawn into the layer that masks, on nothing. A mask that is hidden
//! is none, and the siblings after it are seen as if it were not there.
//!
//! # Luminance
//!
//! Vello has nothing that makes alpha of a color. A white mask needs none, and neither does a single
//! fill: the luminance of something that is painted once is painted by the same thing in other colors
//! ([`is_alone`]). Any other mask is a made picture ([`crate::made`]).
use crate::blend::Own;
use crate::color;
use crate::geometry;
use crate::paint::{self, Parsed};
use crate::prepared::Prepared;
use fagent_layout::{luminance, Effect, MaskKind, Paint, SceneNode, VectorFill};
use std::collections::HashMap;
use vello_common::kurbo::Rect;
use vello_common::peniko::Color;

/// The masks of one [`crate::Prepared`]; empty for a scene without any.
#[derive(Clone, Debug, Default)]
pub(crate) struct Masks {
    /// By the node that masks them.
    runs: HashMap<usize, Vec<usize>>,
    /// The colors of `mask`, by node.
    colors: HashMap<usize, Vec<Option<Color>>>,
    /// What of a node is there before a mask cuts it, where that is not its extent.
    whole: HashMap<usize, Whole>,
    /// The masks whose luminance needs a picture.
    pictures: Vec<usize>,
}

/// Extents of a node that masks or is masked by its `mask`, scene px.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Whole {
    /// All it paints with what is in it, before its `mask`.
    pub painted: Rect,
    /// And after that: for a mask what it lets something through.
    pub own: Rect,
}

impl Masks {
    /// Takes the runs out of `children`, the tree of `nodes`.
    pub fn new(nodes: &[SceneNode], children: &mut [Vec<usize>]) -> Self {
        let mut masks = Self::default();
        for (i, n) in nodes.iter().enumerate() {
            if let Some(mask) = n.mask.as_deref() {
                masks.colors.insert(i, paint::colors(mask).collect());
            }
        }
        if !nodes.iter().any(SceneNode::masks_siblings) {
            return masks;
        }
        for kids in children.iter_mut() {
            let Some(first) = kids.iter().position(|&k| nodes[k].masks_siblings()) else {
                continue;
            };
            for k in kids.split_off(first) {
                if nodes[k].masks_siblings() {
                    kids.push(k);
                    masks.runs.insert(k, Vec::new());
                } else if let Some(run) = kids.last().and_then(|mask| masks.runs.get_mut(mask)) {
                    run.push(k);
                }
            }
        }
        for &i in masks.runs.keys() {
            let n = &nodes[i];
            let by_colors = children[i].is_empty() && (is_alone(n) || is_white(n));
            if n.is_mask == Some(MaskKind::Luminance) && !by_colors {
                masks.pictures.push(i);
            }
        }
        masks
    }

    /// The siblings that are seen through node `i`, when that is a mask.
    pub fn run(&self, i: usize) -> Option<&[usize]> {
        self.runs.get(&i).map(Vec::as_slice)
    }

    /// The `mask` of node `i`, which is `n`.
    pub fn paint<'a>(&'a self, i: usize, n: &'a SceneNode) -> Option<Parsed<'a>> {
        let (paint, colors) = (n.mask.as_deref()?, self.colors.get(&i)?);
        Some(Parsed::split(paint, colors).0)
    }

    /// Whether node `i` masks by a luminance that only a picture has.
    pub fn needs_picture(&self, i: usize) -> bool {
        self.pictures.contains(&i)
    }

    /// Whether the colors of node `i`, which is `n`, are to be read as [`bright`] ones, because it
    /// masks by its luminance.
    pub fn is_bright(&self, i: usize, n: &SceneNode) -> bool {
        n.is_mask == Some(MaskKind::Luminance)
            && self.runs.contains_key(&i)
            && is_alone(n)
            // Its picture is made of it as it is: what is in it may blend with that.
            && !self.needs_picture(i)
    }

    /// Whether mask `i`, which is `n`, does what a clip along its outline does: it is one box that hides
    /// all that is behind it.
    pub fn is_clip(&self, i: usize, n: &SceneNode, prepared: &Prepared) -> bool {
        !matches!(n.kind.as_str(), "text" | "image" | "vector")
            && n.opacity >= 1.0
            && n.stroke.is_none()
            && n.mask.is_none()
            && n.layer_effect().is_none()
            && n.shadow.iter().all(|shadow| shadow.inset)
            && prepared.children[i].is_empty()
            && !prepared.turns.is_one(i)
            && prepared.blends.own(i) != Own::Through
            && !self.needs_picture(i)
            && prepared.cached(i, n).get().fills().any(|fill| fill.hides())
    }

    pub fn have_pictures(&self) -> bool {
        !self.pictures.is_empty()
    }

    /// Notes the extents of node `i` as they are before something masks them.
    pub fn note(&mut self, i: usize, whole: Whole) {
        self.whole.insert(i, whole);
    }

    pub fn whole(&self, i: usize) -> Option<Whole> {
        self.whole.get(&i).copied()
    }

    pub fn heap_bytes(&self) -> usize {
        let runs = self.runs.values().map(|run| run.capacity());
        let colors = self.colors.values().map(|colors| colors.capacity());
        self.runs.capacity() * size_of::<(usize, Vec<usize>)>()
            + runs.sum::<usize>() * size_of::<usize>()
            + self.colors.capacity() * size_of::<(usize, Vec<Option<Color>>)>()
            + colors.sum::<usize>() * size_of::<Option<Color>>()
            + self.whole.capacity() * size_of::<(usize, Whole)>()
            + self.pictures.capacity() * size_of::<usize>()
    }
}

/// `r`, what `n` paints with all that is in it, as its `mask` cuts it: along the outline of its box, as
/// CSS has it.
pub(crate) fn cut(n: &SceneNode, r: Rect) -> Rect {
    match n.mask {
        Some(_) => r.intersect(geometry::rect(&n.bounds)),
        None => r,
    }
}

/// Whether `n`, in which there is nothing, is one box with one fill. Its luminance, times its alpha, is
/// then the alpha of that fill in [`bright`] colors: gradients go from one premultiplied color to the
/// next in a straight line, and so does the luminance of what is between them. A blur is a sum of such.
fn is_alone(n: &SceneNode) -> bool {
    !matches!(n.kind.as_str(), "text" | "image" | "vector")
        && n.extra_fills.is_empty()
        && matches!(n.fill, Paint::Solid(_) | Paint::Gradient(_))
        && n.stroke.is_none()
        && n.shadow.is_empty()
        && n.repeat.is_none()
        && n.effects.iter().all(|e| matches!(e, Effect::Blur { .. }))
}

/// Whether text or vector `n` is white all over: its luminance is its alpha.
fn is_white(n: &SceneNode) -> bool {
    let is = |own: &str| {
        let nothing_or_white = |c: Color| c.components[..3] == [1.0; 3] || color::alpha(c) == 0.0;
        own == "none" || color::parse(own).is_some_and(nothing_or_white)
    };
    let paint = |paint: &Paint| matches!(paint, Paint::Solid(own) if is(own));
    if let Some(vector) = n.vector.as_deref() {
        return n.effects.is_empty()
            && n.cast_shadows().is_empty()
            && vector.paints().all(|part| {
                let fill = part.fill.is_none_or(|fill| match fill {
                    VectorFill::Solid(own) => is(own),
                    VectorFill::Paint(own) => paint(own),
                });
                let stroke = part
                    .stroke
                    .as_ref()
                    .is_none_or(|stroke| paint(&stroke.color));
                fill && stroke && part.extra_fills.is_empty()
            });
    }
    let mut lines = n.decoration.iter().filter_map(|line| line.color.as_deref());
    n.kind == "text"
        && n.effects.is_empty()
        && n.text_shadow.is_empty()
        && paint(&n.fill)
        && n.text_stroke.iter().all(|stroke| paint(&stroke.paint))
        && lines.all(is)
}

/// White that is as opaque as `color` is bright.
pub(crate) fn bright(color: Color) -> Color {
    let [r, g, b, _] = color.components;
    Color::WHITE.with_alpha(color::alpha(color) * luminance([r, g, b]))
}
