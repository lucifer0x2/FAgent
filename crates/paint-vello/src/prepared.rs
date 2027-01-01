//! Per-scene data the encoder reuses across frames: the node tree, culling extents,
//! colors parsed once (before any group alpha) and scene-space node paths built on
//! first use. Nothing here depends on the camera, device scale, group opacity,
//! shadow technique, greeking or fonts, so one [`Prepared`] serves every frame. The lines that
//! vectors and dashes keep for the sizes they were drawn at last are made as they are asked for.
use crate::blend::Blends;
use crate::dash::{Dashed, NodeRings, Rings};
use crate::direct::Plans;
use crate::effects::{made_paints, Effects, MAX_CHAIN};
use crate::groups::{self, Groups};
use crate::lines::Kept;
use crate::lod::{self, StandIns};
use crate::mask::{self, Masks};
use crate::missing::Missing;
use crate::paint::{self, Parsed};
use crate::resources::Resources;
use crate::text_path::Bands;
use crate::turns::Turns;
use crate::vector::Vectors;
use crate::{color, cull, geometry};
use fagent_layout::{BlendMode, MadePaint, Paint, SceneNode};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::peniko::Color;

/// Scene structure and paint caches the encoder walks. Build it once per scene and
/// reuse it across frames ([`crate::encode_prepared`]).
///
/// Contract: a `Prepared` must be used with the exact node list it was built from,
/// unchanged. The encoder walks its `roots`/`children` indices and reads its extents,
/// colors and paths by index; reusing it with a different, reordered or edited list is
/// unsupported. Rebuild it whenever the list changes.
///
/// The only check is a cheap safety net, not change detection: before slicing a node's
/// cached colors, the stored stroke/shadow/gradient-stop counts are compared with the
/// node being drawn, and a node that disagrees is parsed afresh, so a count change can
/// never slice out of bounds or misalign the stroke/shadow/stop runs. Everything else
/// goes unnoticed and paints stale data: another node with the same counts at that
/// index, a changed color with unchanged counts (solid fill included), new bounds or
/// radii (the cached path), and a changed tree (`children`/`roots`, culling extents).
/// A node list shorter than the build list panics on indexing; extra nodes past its
/// end are never drawn.
#[derive(Clone, Debug, Default)]
pub struct Prepared {
    /// Those that a mask is for are not here but in `masks`, and the mask stands for them all.
    pub(crate) children: Vec<Vec<usize>>,
    pub(crate) roots: Vec<usize>,
    pub(crate) extents: Vec<Rect>,
    paints: Vec<NodePaint>,
    /// Per node, from `paints[i].at`: 4 colors per stroke (`stroke`, then `extraStrokes`),
    /// then one color per shadow, then those of a `fill` that is no solid (one per gradient stop), then
    /// those of the `extraFills` ([`paint::colors`]), then those of the strokes' paints, of
    /// `textStroke` and of [`SceneNode::cast_shadows`].
    /// `None` is a color that does not parse.
    colors: Vec<Option<Color>>,
    /// [`geometry::node_path`] of each node, built on first use and shrunk to fit.
    paths: Vec<OnceLock<BezPath>>,
    /// Level-of-detail stand-ins ([`crate::lod`]).
    pub(crate) lod: StandIns,
    /// Child groups of parents with many children ([`crate::groups`]).
    pub(crate) groups: Groups,
    /// For [`crate::EncodeOptions::direct`].
    pub(crate) plans: Plans,
    pub(crate) missing: Missing,
    pub(crate) vectors: Vectors,
    pub(crate) rings: Rings,
    /// Pictures that effects need ([`crate::made`]).
    pub(crate) effects: Effects,
    pub(crate) blends: Blends,
    pub(crate) masks: Masks,
    pub(crate) turns: Turns,
    pub(crate) bands: Bands,
}

#[derive(Clone, Copy, Debug)]
struct NodePaint {
    /// `fill.as_solid()` parsed: a gradient fill reads as `transparent`, as before.
    pub fill: Option<Color>,
    /// Start of this node's run in `Prepared::colors`; the next node's `at` ends it.
    at: u32,
    /// Run counts (saturating: a count that does not fit never matches its run
    /// length, so such a node is parsed afresh on every draw).
    shadows: u8,
    /// Colors of a `fill` that is no solid, and all of what is only there sometimes ([`more`]).
    paints: u16,
    strokes: u8,
}

impl NodePaint {
    fn counts(&self) -> (usize, usize, usize) {
        (self.strokes.into(), self.shadows.into(), self.paints.into())
    }
}

/// The `fill` of a node when it is not one color.
fn unsolid(fill: &Paint) -> impl Iterator<Item = &Paint> {
    let fill = Some(fill).filter(|fill| !matches!(fill, Paint::Solid(_)));
    fill.into_iter()
}

fn own(fill: &Paint) -> impl Iterator<Item = Option<Color>> + '_ {
    unsolid(fill).flat_map(paint::colors)
}

fn counts(n: &SceneNode) -> (usize, usize, usize) {
    let paints = own(&n.fill).count() + more(n).count();
    (n.strokes().count(), n.shadow.len(), paints)
}

/// What few nodes have: extra fills, paints of strokes, and the stroke of a text.
fn more_paints(n: &SceneNode) -> impl Iterator<Item = &Paint> {
    let strokes = n.strokes().filter_map(|s| s.paint.as_deref());
    let fills = n.extra_fills.iter().map(|fill| &fill.paint);
    let outline = n.text_stroke.iter().map(|s| &s.paint);
    fills.chain(strokes).chain(outline)
}

/// The colors of those, and of the shadows of a text or a vector.
fn more(n: &SceneNode) -> impl Iterator<Item = Option<Color>> + '_ {
    let shadows = n.cast_shadows().iter().map(|s| color::parse(&s.color));
    more_paints(n).flat_map(paint::colors).chain(shadows)
}

/// Appends `n`'s run: 4 colors per stroke, the shadow colors, those of a `fill` that is no solid, then
/// [`more`].
fn parse_run(n: &SceneNode, colors: &mut Vec<Option<Color>>) {
    for s in n.strokes() {
        colors.extend(s.color.iter().map(|c| color::parse(c)));
    }
    colors.extend(n.shadow.iter().map(|s| color::parse(&s.color)));
    colors.extend(own(&n.fill));
    colors.extend(more(n));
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
    /// Per stroke, 4 sides (top, right, bottom, left); empty without a stroke.
    pub strokes: &'a [Option<Color>],
    /// Parallel to `node.shadow`.
    pub shadows: &'a [Option<Color>],
    /// Those of a `fill` that is no solid, parallel to the stops of a gradient.
    pub stops: &'a [Option<Color>],
    /// Those of [`more`].
    more: &'a [Option<Color>],
    path: &'a OnceLock<BezPath>,
    /// Parallel to its strokes; empty when none has a dash.
    pub rings: &'a [Option<Arc<Dashed>>],
}

impl<'a> Cached<'a> {
    /// `run` is exactly `n`'s run (see [`parse_run`]) and `strokes`/`shadows` its counts.
    fn split(
        n: &'a SceneNode,
        fill: Option<Color>,
        run: &'a [Option<Color>],
        (strokes, shadows): (usize, usize),
        path: &'a OnceLock<BezPath>,
        rings: &'a [Option<Arc<Dashed>>],
    ) -> Self {
        let (strokes, rest) = run.split_at(4 * strokes);
        let (shadows, rest) = rest.split_at(shadows);
        let (stops, more) = rest.split_at(own(&n.fill).count());
        Cached {
            node: n,
            fill,
            strokes,
            shadows,
            stops,
            more,
            path,
            rings,
        }
    }

    /// The bottom fill.
    pub fn fill(&self) -> Parsed<'a> {
        Parsed {
            paint: &self.node.fill,
            solid: self.fill,
            stops: self.stops,
            blend: BlendMode::Normal,
        }
    }

    /// Every fill, bottom first.
    pub fn fills(&self) -> impl Iterator<Item = Parsed<'a>> {
        let mut rest = self.more;
        let extra = self.node.extra_fills.iter();
        let extra = extra.map(move |fill| Parsed {
            blend: fill.blend_mode,
            ..split_off(&fill.paint, &mut rest)
        });
        std::iter::once(self.fill()).chain(extra)
    }

    /// The same paints in another shape.
    pub fn shaped(self, path: &'a OnceLock<BezPath>) -> Self {
        Cached { path, ..self }
    }

    /// The paint of every stroke that has one in place of its colors.
    pub fn stroke_paints(&self) -> impl Iterator<Item = Option<Parsed<'a>>> {
        let mut rest = self.more;
        for fill in &self.node.extra_fills {
            split_off(&fill.paint, &mut rest);
        }
        let strokes = self.node.strokes().map(|s| s.paint.as_deref());
        strokes.map(move |paint| Some(split_off(paint?, &mut rest)))
    }

    /// The paint of `textStroke`, and the colors of [`SceneNode::cast_shadows`].
    pub fn text(&self) -> (Option<Parsed<'a>>, &'a [Option<Color>]) {
        let n = self.node;
        let (before, shadows) = self.more.split_at(self.more.len() - n.cast_shadows().len());
        let stroke = n.text_stroke.as_ref().map(|s| {
            let own = before.len() - paint::colors(&s.paint).count();
            Parsed::split(&s.paint, &before[own..]).0
        });
        (stroke, shadows)
    }

    /// The node's rounded box in scene px.
    pub fn path(&self) -> &BezPath {
        self.path.get_or_init(|| fitted_path(self.node))
    }
}

/// The mean color of a pattern, from the `means` of what patterns repeat, by ID.
fn pattern_mean(
    paint: &MadePaint,
    nodes: &[SceneNode],
    means: &HashMap<&str, Color>,
) -> Option<Color> {
    let MadePaint::Pattern {
        node_id,
        scale,
        gap,
        opacity,
        ..
    } = paint
    else {
        return None;
    };
    let (id, mean) = means.get_key_value(node_id.as_str())?;
    let bounds = &nodes.iter().find(|n| n.id == **id)?.bounds;
    // Of one without an area nothing is repeated.
    let share = |side: f32| match side > 0.0 {
        true => side * scale / (side * scale + gap),
        false => 0.0,
    };
    let share = share(bounds.width) * share(bounds.height);
    Some(mean.multiply_alpha(share * opacity))
}

/// `paint` with its colors, which are taken off the beginning of `rest`.
fn split_off<'a>(paint: &'a Paint, rest: &mut &'a [Option<Color>]) -> Parsed<'a> {
    let (paint, after) = Parsed::split(paint, rest);
    *rest = after;
    paint
}

/// A [`Prepared::cached`] lookup: borrowed from the cache, or parsed afresh for a node
/// whose run counts disagree with it (the safety net described on [`Prepared`]).
/// [`Lookup::get`] gives the paint data either way; the encoder makes one lookup per
/// drawn node per frame and shares it across that node's draw.
pub(crate) enum Lookup<'a> {
    Hit(Cached<'a>),
    Miss {
        node: &'a SceneNode,
        fill: Option<Color>,
        colors: Vec<Option<Color>>,
        path: OnceLock<BezPath>,
        rings: Option<NodeRings>,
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
                rings,
            } => {
                let (strokes, shadows, _) = counts(node);
                let rings = rings.as_deref().unwrap_or_default();
                Cached::split(node, *fill, colors, (strokes, shadows), path, rings)
            }
        }
    }
}

impl Prepared {
    pub fn new(scene: &crate::PaintScene) -> Self {
        Self::from_nodes(&scene.nodes)
    }

    /// The same for a board that has more in the picture of a glass than what is behind it: its fills, however they
    /// blend ([`crate::effects`]). A page of glass then takes no layers for them. It is not what every layer
    /// gives to the bit, along the outline of the glass most of all, so exports and the web viewer do without.
    pub fn for_board(scene: &crate::PaintScene) -> Self {
        Self::with(&scene.nodes, true)
    }

    /// [`Prepared::new`] for a scene's node list.
    pub fn from_nodes(nodes: &[SceneNode]) -> Self {
        Self::with(nodes, false)
    }

    fn with(nodes: &[SceneNode], for_board: bool) -> Self {
        let mut prepared = Self::from_nodes_without_lod(nodes);
        prepared.find_means(nodes);
        let p = &prepared;
        let groups = groups::build(nodes, &p.children, &p.extents, &p.lod);
        prepared.groups = groups;
        prepared.effects = Effects::new(nodes, &prepared, for_board);
        prepared.blends = Blends::new(nodes, &prepared);
        prepared
    }

    /// The stand-ins, and the mean colors of patterns. Those come from the stand-ins of what they
    /// repeat, which may have patterns itself.
    fn find_means(&mut self, nodes: &[SceneNode]) {
        let patterns = nodes.iter().flat_map(made_paints);
        let repeated: HashSet<&str> = patterns.filter_map(MadePaint::node_id).collect();
        let mut before = HashMap::new();
        // Each round is right for patterns of one more pattern.
        for _ in 0..=MAX_CHAIN {
            let means;
            (self.lod, means) = lod::build(nodes, self, &repeated);
            if means == before {
                return;
            }
            self.set_means(nodes, &|paint| pattern_mean(paint, nodes, &means));
            before = means;
        }
    }

    /// Puts the color of every pattern, `mean`, where its colors are.
    fn set_means(&mut self, nodes: &[SceneNode], mean: &dyn Fn(&MadePaint) -> Option<Color>) {
        self.vectors.set_means(mean);
        for (n, own) in nodes.iter().zip(&self.paints) {
            let mut at = own.at as usize + 4 * n.strokes().count() + n.shadow.len();
            for paint in unsolid(&n.fill).chain(more_paints(n)) {
                if let Paint::Made(made @ MadePaint::Pattern { .. }) = paint {
                    self.colors[at] = mean(made);
                }
                at += paint::colors(paint).count();
            }
        }
    }

    /// Benchmarks only: [`Prepared::from_nodes`] without the level-of-detail data
    /// (stand-ins and child groups), to measure what that data costs. Encode it with
    /// `collapse_below_px` 0 and `elide_clips` off only (both read the missing data).
    #[doc(hidden)]
    pub fn from_nodes_without_lod(nodes: &[SceneNode]) -> Self {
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
        let kept = Kept::default();
        let vectors = Vectors::new(nodes, kept.clone());
        let mut masks = Masks::new(nodes, &mut children);
        let turns = Turns::new(nodes);
        let tree = cull::Tree {
            children: &children,
            roots: &roots,
            turns: &turns,
        };
        let extents = cull::extents(nodes, tree, &vectors, &mut masks);
        let mut colors = Vec::new();
        let paints = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let at = u32::try_from(colors.len()).expect("under 2^32 cached colors");
                parse_run(n, &mut colors);
                let mut fill = color::parse(n.fill.as_solid());
                if masks.is_bright(i, n) {
                    let own = colors[at as usize..].iter_mut().chain([&mut fill]);
                    own.flatten().for_each(|c| *c = mask::bright(*c));
                }
                let (strokes, shadows, paints) = counts(n);
                NodePaint {
                    fill,
                    at,
                    shadows: u8::try_from(shadows).unwrap_or(u8::MAX),
                    paints: u16::try_from(paints).unwrap_or(u16::MAX),
                    strokes: u8::try_from(strokes).unwrap_or(u8::MAX),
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
            lod: StandIns::default(),
            groups: Groups::default(),
            plans: Plans::default(),
            missing: Missing::default(),
            vectors,
            rings: Rings::new(nodes, kept),
            effects: Effects::default(),
            blends: Blends::default(),
            masks,
            turns,
            bands: Bands::new(nodes),
        }
    }

    /// The nodes in node `i`: its children, and for a mask what is seen through it.
    pub(crate) fn below(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let run = self.masks.run(i).unwrap_or_default();
        self.children[i].iter().chain(run).copied()
    }

    /// The nodes in node `i` that are painted before `next`, one of them, into the same picture.
    pub(crate) fn before(&self, i: usize, next: usize) -> impl Iterator<Item = usize> + '_ {
        let run = self.masks.run(i).filter(|run| run.contains(&next));
        let kids = run.unwrap_or(&self.children[i]).iter().copied();
        kids.take_while(move |&k| k != next)
    }

    /// From the space that the last node of `path` is put into to that of the first, a root frame or what a
    /// pattern repeats, from which `path` leads down.
    pub(crate) fn way(&self, path: &[usize]) -> Affine {
        let steps = path.windows(2).skip(1);
        // What is seen through a mask is beside it.
        let inside = steps.filter(|pair| !self.masks(pair[0], pair[1]));
        let turns = inside.filter_map(|pair| self.turns.of(pair[0]));
        turns.fold(Affine::IDENTITY, |way, turn| way * turn)
    }

    /// Whether what is seen through node `i` has `next`, not node `i` itself.
    pub(crate) fn masks(&self, i: usize, next: usize) -> bool {
        self.masks.run(i).is_some_and(|run| run.contains(&next))
    }

    /// What node `i` paints with all that is in it, before anything masks it, in its own space
    /// ([`crate::turns`]).
    pub(crate) fn painted(&self, i: usize) -> Rect {
        let whole = self.masks.whole(i);
        whole.map_or(self.extents[i], |whole| whole.painted)
    }

    /// Scene-px extent of everything the scene can paint (culling bounds of its roots).
    pub fn extent(&self) -> Option<Rect> {
        self.roots
            .iter()
            .map(|&i| self.extents[i])
            .reduce(|a, b| a.union(b))
    }

    /// [`Prepared::extent`] with the labels of what is missing
    /// ([`crate::EncodeOptions::whole_labels`]). `nodes` is the list this was built from.
    pub fn extent_with_labels(&self, nodes: &[SceneNode], resources: &Resources) -> Option<Rect> {
        let Some(labels) = self.missing.labels(nodes, self, resources) else {
            return self.extent();
        };
        let roots = self.roots.iter().map(|&i| labels.extents[i]);
        roots.reduce(|a, b| a.union(b))
    }

    /// Number of nodes this was built from.
    pub(crate) fn len(&self) -> usize {
        self.paints.len()
    }

    /// Node `i`'s cached paint data, when its stored counts equal `n`'s and its run
    /// has exactly that length. This bounds the slicing only; it does not tell whether
    /// `n` is the node the run was parsed from (see [`Prepared`]).
    fn hit<'a>(&'a self, i: usize, n: &'a SceneNode) -> Option<Cached<'a>> {
        let p = &self.paints[i];
        let (strokes, shadows, paints) = counts(n);
        if p.counts() != (strokes, shadows, paints) {
            return None;
        }
        let at = p.at as usize;
        let end = self
            .paints
            .get(i + 1)
            .map_or(self.colors.len(), |q| q.at as usize);
        let run = &self.colors[at..end];
        (run.len() == 4 * strokes + shadows + paints).then(|| {
            let rings = self.rings.get(i);
            Cached::split(n, p.fill, run, (strokes, shadows), &self.paths[i], rings)
        })
    }

    /// Paint data for `n`, which must be node `i` of the list this was built from
    /// (the contract on [`Prepared`]). On that list every lookup is a hit. A node whose
    /// run counts disagree is parsed afresh instead of slicing the cache; any other
    /// mismatch is not detected and returns node `i`'s cached colors and path.
    pub(crate) fn cached<'a>(&'a self, i: usize, n: &'a SceneNode) -> Lookup<'a> {
        match self.hit(i, n) {
            Some(c) => Lookup::Hit(c),
            None => {
                let mut colors = Vec::new();
                parse_run(n, &mut colors);
                Lookup::Miss {
                    node: n,
                    fill: color::parse(n.fill.as_solid()),
                    colors,
                    path: OnceLock::new(),
                    rings: Rings::of(n),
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
            + self.lod_heap_bytes()
            + self.plans.heap_bytes()
            + self.missing.heap_bytes()
            + self.vectors.heap_bytes()
            + self.rings.heap_bytes()
            + self.effects.heap_bytes()
            + self.blends.heap_bytes()
            + self.masks.heap_bytes()
            + self.turns.heap_bytes()
            + self.bands.heap_bytes()
    }

    /// Of [`Prepared::heap_bytes`], the level-of-detail data: stand-ins and child groups.
    pub fn lod_heap_bytes(&self) -> usize {
        self.lod.heap_bytes() + self.groups.heap_bytes()
    }
}
