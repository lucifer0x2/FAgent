//! Per-scene data the encoder reuses across frames: the node tree, culling extents,
//! colors parsed once (before any group alpha) and scene-space node paths built on
//! first use. Nothing here depends on the camera, device scale, group opacity,
//! shadow technique, greeking or fonts, so one [`Prepared`] serves every frame.
use crate::{color, cull, geometry};
use fagent_layout::{Paint, SceneNode};
use std::collections::HashMap;
use std::sync::OnceLock;
use vello_common::kurbo::{BezPath, Rect};
use vello_common::peniko::Color;

/// Scene structure and paint caches the encoder walks. Build it once per scene and
/// reuse it across frames ([`crate::encode_prepared`]). It belongs to the node list it
/// was built from: used with other nodes it may panic or paint wrong colors.
#[derive(Clone, Debug, Default)]
pub struct Prepared {
    pub(crate) children: Vec<Vec<usize>>,
    pub(crate) roots: Vec<usize>,
    pub(crate) extents: Vec<Rect>,
    pub(crate) paints: Vec<NodePaint>,
    /// Per node, from `paints[i].at`: 4 stroke colors (only with a stroke), then one
    /// color per shadow, then one per gradient stop (only with a gradient fill).
    /// `None` is a color that does not parse.
    colors: Vec<Option<Color>>,
    /// [`geometry::node_path`] of each node, built on first use and shrunk to fit.
    paths: Vec<OnceLock<BezPath>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NodePaint {
    /// `fill.as_solid()` parsed: a gradient fill reads as `transparent`, as before.
    pub fill: Option<Color>,
    /// Start of this node's run in `Prepared::colors`.
    at: u32,
}

/// One node's cached paint data for a draw.
#[derive(Clone, Copy)]
pub(crate) struct Cached<'a> {
    node: &'a SceneNode,
    pub fill: Option<Color>,
    /// Per side (top, right, bottom, left); empty without a stroke.
    pub strokes: &'a [Option<Color>],
    /// Parallel to `node.shadow`.
    pub shadows: &'a [Option<Color>],
    /// Parallel to the gradient fill's stops; empty for a solid fill.
    pub stops: &'a [Option<Color>],
    path: &'a OnceLock<BezPath>,
}

impl Cached<'_> {
    /// The node's rounded box in scene px.
    pub fn path(&self) -> &BezPath {
        self.path.get_or_init(|| {
            // `node_path` grows its buffer by doubling; keep only what it holds.
            BezPath::from_vec(geometry::node_path(self.node).elements().to_vec())
        })
    }
}

fn stops(fill: &Paint) -> &[(f32, String)] {
    match fill {
        Paint::Gradient(
            fagent_layout::Gradient::Linear { stops, .. }
            | fagent_layout::Gradient::Radial { stops, .. },
        ) => stops,
        Paint::Solid(_) => &[],
    }
}

impl Prepared {
    pub fn new(scene: &crate::PaintScene) -> Self {
        Self::from_nodes(&scene.nodes)
    }

    /// [`Prepared::new`] for a scene's node list.
    pub fn from_nodes(nodes: &[SceneNode]) -> Self {
        let index: HashMap<&str, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut children = vec![Vec::new(); nodes.len()];
        let mut roots = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            match n.parent_id.as_deref().and_then(|id| index.get(id)) {
                Some(&parent) if parent != i => children[parent].push(i),
                _ => roots.push(i),
            }
        }
        let extents = cull::extents(nodes, &children, &roots);
        let mut colors = Vec::new();
        let paints = nodes
            .iter()
            .map(|n| {
                let at = u32::try_from(colors.len()).expect("under 2^32 cached colors");
                if let Some(s) = &n.stroke {
                    colors.extend(s.color.iter().map(|c| color::parse(c)));
                }
                colors.extend(n.shadow.iter().map(|s| color::parse(&s.color)));
                colors.extend(stops(&n.fill).iter().map(|(_, c)| color::parse(c)));
                NodePaint {
                    fill: color::parse(n.fill.as_solid()),
                    at,
                }
            })
            .collect();
        colors.shrink_to_fit();
        Self {
            children,
            roots,
            extents,
            paints,
            colors,
            paths: std::iter::repeat_with(OnceLock::new)
                .take(nodes.len())
                .collect(),
        }
    }

    /// Scene-px extent of everything the scene can paint (culling bounds of its roots).
    pub fn extent(&self) -> Option<Rect> {
        self.roots
            .iter()
            .map(|&i| self.extents[i])
            .reduce(|a, b| a.union(b))
    }

    /// `n` must be node `i` of the list this was built from.
    pub(crate) fn cached<'a>(&'a self, i: usize, n: &'a SceneNode) -> Cached<'a> {
        let NodePaint { fill, at } = self.paints[i];
        let rest = &self.colors[at as usize..];
        let (strokes, rest) = rest.split_at(if n.stroke.is_some() { 4 } else { 0 });
        let (shadows, rest) = rest.split_at(n.shadow.len());
        Cached {
            node: n,
            fill,
            strokes,
            shadows,
            stops: &rest[..stops(&n.fill).len()],
            path: &self.paths[i],
        }
    }

    /// Heap bytes held: every buffer's capacity plus the node paths built so far
    /// (shrunk to fit, so their length is their capacity).
    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let children: usize = self
            .children
            .iter()
            .map(|c| c.capacity() * size_of::<usize>())
            .sum();
        let paths: usize = self
            .paths
            .iter()
            .filter_map(OnceLock::get)
            .map(|p| std::mem::size_of_val(p.elements()))
            .sum();
        self.children.capacity() * size_of::<Vec<usize>>()
            + children
            + self.roots.capacity() * size_of::<usize>()
            + self.extents.capacity() * size_of::<Rect>()
            + self.paints.capacity() * size_of::<NodePaint>()
            + self.colors.capacity() * size_of::<Option<Color>>()
            + self.paths.capacity() * size_of::<OnceLock<BezPath>>()
            + paths
    }
}
