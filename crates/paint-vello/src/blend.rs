//! What is put on what is there by a blend mode, and how far that reaches (Task 65, P4).
//!
//! Something that blends meets everything its *group* has painted before it. A group is a node that
//! is one picture before it is put anywhere ([`isolates`]), and always a root frame: nothing of the
//! board's sheet shows in one, and an export looks like the board. A layer starts empty, so between
//! what blends and its group there can be none:
//!
//! - A frame between them that clips stays *open*: it has no layer, and its shape cuts what is in it
//!   part by part (`encode/cuts.rs`). Neither CSS nor Figma take a frame that only clips for a group.
//!   What does not blend is still cut as one, from one thing that does to the next ([`Blends::runs`]).
//! - What blends is a layer of its own outside, with the clips around it inside of that.
//!
//! Where a box hides everything behind it, what blends over that box cannot tell whether there is
//! anything else. So a box that clips and has such a fill is [`Mark::seals`]: it has its one layer, with
//! its fills in it, and nothing around it has to know. Most frames have a white fill: their cards then
//! need no layer as large as the frame. The fills of a list that blend over a fill like that are
//! [`Own::Within`] the node in the same way.
//!
//! [`Blends`] finds all of this once per [`Prepared`]. For a scene where nothing blends it is empty,
//! and every question to it is answered with no.
use crate::lod;
use crate::prepared::{Cached, Prepared};
use crate::vector::Vector;
use fagent_layout::{BlendMode, SceneNode};
use vello_common::peniko::{self, Compose, Mix};

/// `mode` for a layer; `None` when that is just put over what is there.
pub(crate) fn layer_mode(mode: BlendMode) -> Option<peniko::BlendMode> {
    let mix = match mode {
        BlendMode::Normal => return None,
        BlendMode::PlusLighter => return Some(Compose::PlusLighter.into()),
        BlendMode::Multiply => Mix::Multiply,
        BlendMode::Screen => Mix::Screen,
        BlendMode::Overlay => Mix::Overlay,
        BlendMode::Darken => Mix::Darken,
        BlendMode::Lighten => Mix::Lighten,
        BlendMode::ColorDodge => Mix::ColorDodge,
        BlendMode::ColorBurn => Mix::ColorBurn,
        BlendMode::HardLight => Mix::HardLight,
        BlendMode::SoftLight => Mix::SoftLight,
        BlendMode::Difference => Mix::Difference,
        BlendMode::Exclusion => Mix::Exclusion,
        BlendMode::Hue => Mix::Hue,
        BlendMode::Saturation => Mix::Saturation,
        BlendMode::Color => Mix::Color,
        BlendMode::Luminosity => Mix::Luminosity,
    };
    Some(mix.into())
}

/// Whether `n` is a group: what blends in it only meets what is in it, as in CSS. That is so for whatever
/// makes a node [`one_picture`], and for a node that is turned or repeated ([`crate::turns`]). A root frame
/// is a group as well, and so are siblings behind a mask ([`crate::mask`]).
pub(crate) fn isolates(n: &SceneNode) -> bool {
    one_picture(n) || n.is_turned() || n.repeat.is_some()
}

/// Whether `n` is one picture that is not just put over what is there. Effects on what is behind a node
/// show no more than such a picture either; they do see through a turn, again as in CSS.
pub(crate) fn one_picture(n: &SceneNode) -> bool {
    n.opacity < 1.0 || n.layer_effect().is_some() || !n.blend_mode.is_normal() || n.mask.is_some()
}

/// How small a subtree has to be to be drawn as its stand-in, which blends with nothing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Detail {
    /// [`crate::EncodeOptions::collapse_below_px`].
    pub collapse: f64,
    /// [`crate::EncodeOptions::lod_scale`].
    pub scale: f64,
}

impl Detail {
    pub fn hides(self, longest: f32) -> bool {
        f64::from(longest) * self.scale < self.collapse
    }
}

/// What a node paints itself, without its outer shadows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Own {
    #[default]
    Plain,
    /// Something in it blends, all of it over a fill that hides what is behind the node.
    Within,
    /// Something in it blends with what is behind the node.
    Through,
}

#[derive(Clone, Copy, Debug, Default)]
struct Mark {
    mode: BlendMode,
    own: Own,
    /// The topmost fill that hides everything below it.
    base: Option<u8>,
    /// What in its children meets what the node or something behind it painted: the longest side of
    /// the largest, scene px, 0 for nothing.
    inner: f32,
    /// The same of all that the node paints, as far as that meets what is behind the node.
    through: f32,
    /// The same with the node itself, for the frame around it: nothing in a group gets out of it.
    reach: f32,
    /// Its layer keeps [`Mark::inner`] from reaching any further.
    seals: bool,
    group: bool,
    /// Something in its children blends, whatever with.
    deep: bool,
}

/// What blends in the scene of one [`Prepared`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Blends {
    /// By node; empty when nothing blends.
    marks: Vec<Mark>,
}

impl Blends {
    /// For `nodes`, the list `prepared` (whose tree, colors and stand-ins are complete) was built
    /// from.
    pub fn new(nodes: &[SceneNode], prepared: &Prepared) -> Self {
        let modes = |n: &SceneNode| {
            let vector = n.vector.iter().flat_map(|vector| &vector.extra_fills);
            let fills = n.extra_fills.iter().chain(vector).map(|f| f.blend_mode);
            let shadows = n.shadow.iter().chain(n.cast_shadows());
            let shadows = shadows.map(|s| s.blend_mode);
            fills
                .chain(shadows)
                .chain([n.blend_mode])
                .any(|m| !m.is_normal())
        };
        if !nodes.iter().any(modes) {
            return Self::default();
        }
        let mut marks = vec![Mark::default(); nodes.len()];
        // Iterative post-order: parents are finished after all of their children.
        let mut stack: Vec<(usize, bool)> = prepared.roots.iter().map(|&i| (i, false)).collect();
        let mut seen = vec![false; nodes.len()];
        while let Some((i, done)) = stack.pop() {
            let n = &nodes[i];
            // One with `opacity` 0 is still there for the patterns that repeat it.
            if n.hidden {
                continue;
            }
            if !done && !seen[i] {
                seen[i] = true;
                stack.push((i, true));
                stack.extend(prepared.below(i).map(|c| (c, false)));
            }
            if !done {
                continue;
            }
            let lookup = prepared.cached(i, n);
            let vector = prepared.vectors.get(i);
            // Those in the picture of what is behind it have blended with that.
            let filled = prepared.effects.has_fills(i);
            let (own, base) = own(n, lookup.get(), vector, filled);
            let size = prepared.lod.longest(i);
            let is_there = |&&k: &&usize| lod::paints(&nodes[k]);
            let kids = prepared.children[i].iter().filter(is_there);
            let run = prepared.masks.run(i);
            let masked = run.unwrap_or_default().iter().filter(is_there);
            let deep = (kids.clone().chain(masked))
                .any(|&k| marks[k].deep || blends(&nodes[k], &marks[k]));
            let inner = kids.map(|&k| marks[k].reach).fold(0.0, f32::max);
            let shadows = n.shadow.iter().filter(|s| !s.inset).chain(n.cast_shadows());
            let through = own == Own::Through || shadows.clone().any(|s| !s.blend_mode.is_normal());
            let seals = n.clip && base.is_some() && inner > 0.0;
            let through = f32::max(
                if through { size } else { 0.0 },
                if seals { 0.0 } else { inner },
            );
            // What masks others is painted on nothing, and they are a group.
            let group = isolates(n) || run.is_some();
            marks[i] = Mark {
                mode: match run {
                    Some(_) => BlendMode::Normal,
                    None => n.blend_mode,
                },
                own,
                base,
                inner,
                through,
                reach: match (n.blend_mode.is_normal() || run.is_some(), group) {
                    (false, _) => size,
                    (true, true) => 0.0,
                    (true, false) => through,
                },
                seals,
                group,
                deep,
            };
        }
        // There is nothing behind a root to blend it with.
        for &root in &prepared.roots {
            marks[root].mode = BlendMode::Normal;
            marks[root].group = true;
        }
        Self { marks }
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    fn mark(&self, i: usize) -> Option<&Mark> {
        self.marks.get(i)
    }

    /// How node `i` is put on what is there, unless it is just put over it.
    pub fn mode(&self, i: usize) -> Option<peniko::BlendMode> {
        layer_mode(self.mark(i)?.mode)
    }

    /// Whether node `i` is a group whose parts only look right in a layer of their own.
    pub fn needs_group(&self, i: usize, detail: Detail) -> bool {
        self.mark(i)
            .is_some_and(|m| m.group && m.through > 0.0 && !detail.hides(m.through))
    }

    /// Whether node `i`, which clips, does so part by part: a layer would keep something in it from
    /// what is behind that.
    pub fn opens(&self, i: usize, detail: Detail) -> bool {
        self.mark(i)
            .is_some_and(|m| !m.seals && m.inner > 0.0 && !detail.hides(m.inner))
    }

    /// `kids`, in order, as an open clip around them cuts them: each that has something to do with what is
    /// behind it by itself (`true`), and what is between two of those together. A layer around these leaves
    /// their edges as they are in a frame where nothing blends.
    pub fn runs<'a>(
        &'a self,
        kids: &'a [usize],
        detail: Detail,
    ) -> impl Iterator<Item = (bool, &'a [usize])> {
        let reaches = move |&k: &usize| {
            let reach = self.mark(k).map_or(0.0, |mark| mark.reach);
            reach > 0.0 && !detail.hides(reach)
        };
        let runs = kids.chunk_by(move |a, b| !reaches(a) && !reaches(b));
        runs.map(move |run| (reaches(&run[0]), run))
    }

    /// Whether the layer that node `i` clips its children with has its fills in it.
    pub fn seals(&self, i: usize, detail: Detail) -> bool {
        self.mark(i)
            .is_some_and(|m| m.seals && !detail.hides(m.inner))
    }

    pub fn own(&self, i: usize) -> Own {
        self.mark(i).map_or(Own::Plain, |mark| mark.own)
    }

    /// How many fills of node `i` cannot be seen for one above them.
    pub fn hidden_fills(&self, i: usize) -> usize {
        self.mark(i)
            .and_then(|mark| mark.base)
            .map_or(0, usize::from)
    }

    /// Whether node `i`, which is `n`, or something it paints is what blends.
    pub fn blends(&self, i: usize, n: &SceneNode) -> bool {
        self.mark(i).is_some_and(|mark| blends(n, mark))
    }

    /// Whether something in the children of node `i` blends, with whatever it may be.
    pub fn has_deeper(&self, i: usize) -> bool {
        self.mark(i).is_some_and(|mark| mark.deep)
    }

    pub fn heap_bytes(&self) -> usize {
        self.marks.capacity() * size_of::<Mark>()
    }
}

fn blends(n: &SceneNode, mark: &Mark) -> bool {
    !mark.mode.is_normal()
        || mark.own != Own::Plain
        || (n.shadow.iter().chain(n.cast_shadows())).any(|s| !s.blend_mode.is_normal())
}

/// How `n` paints itself, without its fills if it is `filled` already, and its topmost fill that hides those below it
/// and what is behind.
fn own(n: &SceneNode, c: Cached<'_>, vector: Option<&Vector>, filled: bool) -> (Own, Option<u8>) {
    if let Some(vector) = vector {
        return (vector.own(), None);
    }
    if n.kind == "text" {
        return (Own::Plain, None);
    }
    let base = c
        .fills()
        .enumerate()
        .filter(|(_, fill)| fill.hides())
        .last();
    let base = base.and_then(|(at, _)| u8::try_from(at).ok());
    let fills = !filled && c.fills().any(|fill| fill.blends() && fill.is_visible());
    let insets = n.shadow.iter().filter(|s| s.inset);
    let blends = fills || insets.clone().any(|s| !s.blend_mode.is_normal());
    let own = match (blends, base) {
        (false, _) => Own::Plain,
        (true, Some(_)) => Own::Within,
        (true, None) => Own::Through,
    };
    (own, base)
}
