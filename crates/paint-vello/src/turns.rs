//! Nodes that are not painted where layout put them: turned or mirrored ones (`rotate`, `flip`), and those
//! that are painted several times (`repeat`) (Task 65, P8).
//!
//! # Spaces
//!
//! A scene has every node where it is as long as nothing is turned, and so does everything here: the
//! boxes, paths, colors and pictures of a node and of all that is in it are in px of its *own* space.
//! [`Turns::of`] is the way from there to the space of its parent, which is the own one of that, and so on
//! up to the root frame. The encoder's camera takes that way (`encode/turn.rs`), so whatever is painted
//! needs to know nothing of it.
//!
//! What others ask of a node is in the space of its parent: its extent, its stand-in, and those of the child
//! groups. They are the boxes around what is turned. [`Turns::outward`] makes them, once.
//!
//! # One thing
//!
//! A turned node is one thing for the clips around it, whose shapes are in another space: they cut it as a
//! whole, in a layer where they reach it. It is also a group for blend modes, as in CSS
//! ([`crate::blend::isolates`]), but not for what is behind a box, which CSS sees through a turn too.
//! [`crate::direct`] keeps every layer in it.
//!
//! # Copies
//!
//! A repeated node is painted once per place in [`Turns::places`], in order, each time with everything in it.
//! They are one thing in the same way, below its effects, its mask and its opacity. Copies are not in the
//! tree. A layer effect in one has the picture of the node itself; a backdrop would need one of its own for
//! each, so there it is left out, and a commit refuses it.
use fagent_layout::SceneNode;
use std::collections::HashMap;
use vello_common::kurbo::{Affine, Rect};

/// Those of one [`crate::Prepared`]; empty for a scene without any.
#[derive(Clone, Debug, Default)]
pub(crate) struct Turns {
    turned: HashMap<usize, Affine>,
    repeated: HashMap<usize, Vec<Affine>>,
}

impl Turns {
    pub fn new(nodes: &[SceneNode]) -> Self {
        let mut turns = Self::default();
        for (i, n) in nodes.iter().enumerate() {
            if n.hidden {
                continue;
            }
            if let Some(turn) = n.turn() {
                turns.turned.insert(i, turn);
            }
            if let Some(repeat) = &n.repeat {
                turns.repeated.insert(i, repeat.places(&n.bounds));
            }
        }
        turns
    }

    pub fn is_empty(&self) -> bool {
        self.turned.is_empty() && self.repeated.is_empty()
    }

    /// From the space of node `i` to that of its parent, when they are not the same.
    pub fn of(&self, i: usize) -> Option<Affine> {
        // Most scenes have none.
        match self.turned.is_empty() {
            true => None,
            false => self.turned.get(&i).copied(),
        }
    }

    /// From where node `i` is to every place where it is painted, first there, when that is more than one.
    pub fn places(&self, i: usize) -> Option<&[Affine]> {
        match self.repeated.is_empty() {
            true => None,
            false => self.repeated.get(&i).map(Vec::as_slice),
        }
    }

    /// Whether node `i` is one thing for whatever is around it.
    pub fn is_one(&self, i: usize) -> bool {
        self.of(i).is_some() || self.places(i).is_some()
    }

    /// Those that are.
    pub fn nodes(&self) -> impl Iterator<Item = usize> + '_ {
        self.turned.keys().chain(self.repeated.keys()).copied()
    }

    /// The box around `r`, in the space of node `i`, in that of its parent.
    pub fn outward(&self, i: usize, r: Rect) -> Rect {
        match self.of(i) {
            Some(turn) if !is_empty(r) => turn.transform_rect_bbox(r),
            _ => r,
        }
    }

    /// What node `i` paints in all its places, when it paints `r` in one.
    pub fn all(&self, i: usize, r: Rect) -> Rect {
        let Some(places) = self.places(i).filter(|_| !is_empty(r)) else {
            return r;
        };
        let each = places.iter().map(|at| at.transform_rect_bbox(r));
        each.reduce(|a, b| a.union(b)).unwrap_or(r)
    }

    pub fn heap_bytes(&self) -> usize {
        let places = self.repeated.values().map(Vec::capacity).sum::<usize>();
        self.turned.capacity() * size_of::<(usize, Affine)>()
            + self.repeated.capacity() * size_of::<(usize, Vec<Affine>)>()
            + places * size_of::<Affine>()
    }
}

/// `r`, the box around something, before `turn` brought it there: the box around all that may be it.
pub(crate) fn inward(turn: Affine, r: Rect) -> Rect {
    turn.inverse().transform_rect_bbox(r)
}

fn is_empty(r: Rect) -> bool {
    !(r.width() > 0.0 && r.height() > 0.0)
}

/// By node, from its own space to every place in the root frame where it is painted. Parents come before what is in
/// them. Empty when nothing is turned or repeated.
#[cfg(feature = "export")]
pub(crate) fn ways(nodes: &[SceneNode]) -> Vec<Vec<Affine>> {
    let turns = Turns::new(nodes);
    if turns.is_empty() {
        return Vec::new();
    }
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut all: Vec<Vec<Affine>> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let parent = n.parent_id.as_deref().and_then(|id| index.get(id));
        let around = parent.map_or([Affine::IDENTITY].as_slice(), |&parent| &all[parent]);
        let turn = turns.of(i).unwrap_or_default();
        let places = turns.places(i).unwrap_or(&[Affine::IDENTITY]);
        let each = |way: &Affine| {
            let own = *way * turn;
            places.iter().map(move |place| own * *place)
        };
        all.push(around.iter().flat_map(each).collect());
        index.insert(&n.id, i);
    }
    all
}
