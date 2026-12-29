//! Where the nodes of a frame are seen: `bounds` are those of layout, in which nothing is turned.
use fagent_layout::SceneNode;
use fagent_paint_vello::vello_common::kurbo::{Affine, Point};
use std::collections::HashMap;

/// The corners of a box, clockwise from its top left one as long as it is upright.
pub type Quad = [[f64; 2]; 4];

/// By node, the way from where layout put it, and all that is in it, to where that is seen in the frame.
/// Empty for a frame in which nothing is turned.
#[derive(Debug, Default)]
pub(crate) struct Spaces(Vec<Affine>);

impl Spaces {
    /// `index` finds a node by its ID. Parents come before what is in them.
    pub fn new(nodes: &[SceneNode], index: &HashMap<String, usize>) -> Self {
        if !nodes.iter().any(SceneNode::is_turned) {
            return Self::default();
        }
        let mut ways: Vec<Affine> = Vec::with_capacity(nodes.len());
        for n in nodes {
            let parent = n.parent_id.as_deref().and_then(|id| index.get(id));
            let around = parent.and_then(|&parent| ways.get(parent)).copied();
            ways.push(around.unwrap_or_default() * n.turn().unwrap_or_default());
        }
        Self(ways)
    }

    /// The corners of node `i`, which is `n`, when they are not those of its `bounds`.
    pub fn quad(&self, i: usize, n: &SceneNode) -> Option<Quad> {
        let way = self.0.get(i).filter(|way| **way != Affine::IDENTITY)?;
        let b = &n.bounds;
        let (x0, y0) = (f64::from(b.x), f64::from(b.y));
        let (x1, y1) = (x0 + f64::from(b.width), y0 + f64::from(b.height));
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        Some(corners.map(|(x, y)| {
            let at = *way * Point::new(x, y);
            [at.x, at.y]
        }))
    }

    /// Where layout has what is seen at `at` in node `i`.
    pub fn back(&self, i: usize, (x, y): (f64, f64)) -> (f64, f64) {
        self.0.get(i).map_or((x, y), |way| {
            let at = way.inverse() * Point::new(x, y);
            (at.x, at.y)
        })
    }
}
