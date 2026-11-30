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
/// was built from. A node whose stroke, shadow or gradient-stop counts no longer match
/// is parsed afresh (correct, slower); other edits (a new solid fill color, new bounds)
/// are not detected and paint the cached colors and path.
#[derive(Clone, Debug, Default)]
pub struct Prepared {
    pub(crate) children: Vec<Vec<usize>>,
    pub(crate) roots: Vec<usize>,
    pub(crate) extents: Vec<Rect>,
    paints: Vec<NodePaint>,
    /// Per node, from `paints[i].at`: 4 stroke colors (only with a stroke), then one
    /// color per shadow, then one per gradient stop (only with a gradient fill).
    /// `None` is a color that does not parse.
    colors: Vec<Option<Color>>,
    /// [`geometry::node_path`] of each node, built on first use and shrunk to fit.
    paths: Vec<OnceLock<BezPath>>,
}

#[derive(Clone, Copy, Debug)]
struct NodePaint {
    /// `fill.as_solid()` parsed: a gradient fill reads as `transparent`, as before.
    pub fill: Option<Color>,
    /// Start of this node's run in `Prepared::colors`; the next node's `at` ends it.
    at: u32,
    /// Run counts (saturating: a count that does not fit never matches its run, so
    /// the node is parsed afresh on every draw).
    shadows: u8,
    stops: u16,
    stroke: bool,
}

impl NodePaint {
    fn counts(&self) -> (bool, usize, usize) {
        (self.stroke, self.shadows.into(), self.stops.into())
    }
}

fn counts(n: &SceneNode) -> (bool, usize, usize) {
    (n.stroke.is_some(), n.shadow.len(), stops(&n.fill).len())
}

/// Appends `n`'s run: 4 stroke colors (only with a stroke), the shadow colors, then the
/// gradient stop colors.
fn parse_run(n: &SceneNode, colors: &mut Vec<Option<Color>>) {
    if let Some(s) = &n.stroke {
        colors.extend(s.color.iter().map(|c| color::parse(c)));
    }
    colors.extend(n.shadow.iter().map(|s| color::parse(&s.color)));
    colors.extend(stops(&n.fill).iter().map(|(_, c)| color::parse(c)));
}

/// [`geometry::node_path`] shrunk to fit (it grows its buffer by doubling).
fn fitted_path(n: &SceneNode) -> BezPath {
    let mut elements = geometry::node_path(n).into_elements();
    elements.shrink_to_fit();
    BezPath::from_vec(elements)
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

impl<'a> Cached<'a> {
    /// `run` is exactly `n`'s run (see [`parse_run`]).
    fn split(
        n: &'a SceneNode,
        fill: Option<Color>,
        run: &'a [Option<Color>],
        path: &'a OnceLock<BezPath>,
    ) -> Self {
        let (stroke, shadows, _) = counts(n);
        let (strokes, rest) = run.split_at(if stroke { 4 } else { 0 });
        let (shadows, stops) = rest.split_at(shadows);
        Cached {
            node: n,
            fill,
            strokes,
            shadows,
            stops,
            path,
        }
    }

    /// The node's rounded box in scene px.
    pub fn path(&self) -> &BezPath {
        self.path.get_or_init(|| fitted_path(self.node))
    }
}

/// A [`Prepared::cached`] lookup: borrowed from the cache, or parsed afresh for a node
/// that no longer matches it. [`Lookup::get`] gives the paint data either way.
pub(crate) enum Lookup<'a> {
    Hit(Cached<'a>),
    Miss {
        node: &'a SceneNode,
        fill: Option<Color>,
        colors: Vec<Option<Color>>,
        path: OnceLock<BezPath>,
    },
}

impl Lookup<'_> {
    pub fn get(&self) -> Cached<'_> {
        match self {
            Lookup::Hit(c) => *c,
            Lookup::Miss {
                node,
                fill,
                colors,
                path,
            } => Cached::split(node, *fill, colors, path),
        }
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
                parse_run(n, &mut colors);
                let (stroke, shadows, stops) = counts(n);
                NodePaint {
                    fill: color::parse(n.fill.as_solid()),
                    at,
                    shadows: u8::try_from(shadows).unwrap_or(u8::MAX),
                    stops: u16::try_from(stops).unwrap_or(u16::MAX),
                    stroke,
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

    /// Number of nodes this was built from.
    pub(crate) fn len(&self) -> usize {
        self.paints.len()
    }

    /// Node `i`'s cached run, when its stored counts match `n` and cover the whole run.
    fn run(&self, i: usize, n: &SceneNode) -> Option<&[Option<Color>]> {
        let p = &self.paints[i];
        let (stroke, shadows, stops) = counts(n);
        if p.counts() != (stroke, shadows, stops) {
            return None;
        }
        let at = p.at as usize;
        let end = self
            .paints
            .get(i + 1)
            .map_or(self.colors.len(), |q| q.at as usize);
        let run = &self.colors[at..end];
        (run.len() == 4 * usize::from(stroke) + shadows + stops).then_some(run)
    }

    /// Parsed solid fill of node `n` (index `i`); see [`Prepared::cached`].
    pub(crate) fn fill(&self, i: usize, n: &SceneNode) -> Option<Color> {
        match self.run(i, n) {
            Some(_) => self.paints[i].fill,
            None => color::parse(n.fill.as_solid()),
        }
    }

    /// `n` should be node `i` of the list this was built from. A node whose run counts
    /// differ is parsed afresh, so a mismatched node never reads a neighbour's colors.
    pub(crate) fn cached<'a>(&'a self, i: usize, n: &'a SceneNode) -> Lookup<'a> {
        match self.run(i, n) {
            Some(run) => Lookup::Hit(Cached::split(n, self.paints[i].fill, run, &self.paths[i])),
            None => {
                let mut colors = Vec::new();
                parse_run(n, &mut colors);
                Lookup::Miss {
                    node: n,
                    fill: color::parse(n.fill.as_solid()),
                    colors,
                    path: OnceLock::new(),
                }
            }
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
