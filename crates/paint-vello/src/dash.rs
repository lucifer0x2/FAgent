//! Dashed box strokes: the dashed centreline of the ring, stroked to a fill and drawn through a clip
//! to the solid ring, so the ring's edges and radii stay exact and dash ends run across the ring
//! (radially on rounded corners).
//! The pattern starts where the top-left corner ends and runs clockwise (SVG `<rect>`).
//!
//! Equal rings share their dashes, which are kept as lines for the size they are drawn at, like the
//! outlines of vectors ([`crate::lines`]).
use crate::geometry;
use crate::lines::{BySize, Kept, Size};
use crate::painter::Painter;
use crate::stroke::{self, Edges, Ink};
use fagent_layout::{SceneNode, SceneStroke};
use fagent_vector::{directions, flatten, Dashes};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use vello_common::kurbo::{
    self, Affine, Arc as CircleArc, BezPath, Cap, Circle, Join, ParamCurve, PathEl, Point, Rect,
    Shape, Stroke, StrokeOpts, Vec2,
};

/// Patterns finer than this many device px per period, or with more dashes than
/// [`MAX_DASHES`], draw as a solid ring at their mean coverage.
const MIN_PERIOD_PX: f64 = 2.0;
const MAX_DASHES: f64 = 4096.0;

/// The dashes of a ring with one width and one ink on every side.
#[derive(Debug)]
pub(crate) struct Dashed {
    /// The centreline, from the top left of the ring's outer edge. `None` when no gap would be seen.
    line: Option<BezPath>,
    /// About how long that is.
    length: f64,
    /// Half the width.
    half: f64,
    dashes: Dashes,
    cap: Cap,
    lines: BySize,
}

impl Dashed {
    fn new(e: &Edges, w: f64, dashes: Dashes, cap: Cap, kept: Kept) -> Self {
        let h = w / 2.0;
        let mid = Rect::new(h, h, e.outer.width() - h, e.outer.height() - h);
        // Without a hole in the ring there is nothing to run a dash along (and a dash would notch the
        // filled square at its corners).
        let has_hole = mid.width() > 0.0
            && mid.height() > 0.0
            && e.inner.width() > 0.0
            && e.inner.height() > 0.0;
        // One dash over the whole loop kurbo would stroke as a closed path, which leaves a hole at a
        // rounded start corner.
        let line = has_hole.then(|| centreline(mid, e, h));
        let line = line.filter(|line| dashes.first() < line.perimeter(1e-3));
        Self {
            line,
            length: 2.0 * (mid.width() + mid.height()),
            half: h,
            dashes,
            cap,
            // [`Dashed::outline`] knows what is too thin for coarser ones.
            lines: BySize::new(0.0, kept),
        }
    }

    /// Draws the ring `e` with `ink`, `scale` device px for one px. The transform is `camera` before and
    /// after. Returns the number of layers pushed.
    pub fn paint<P: Painter>(
        &self,
        p: &mut P,
        e: &Edges,
        ink: Ink<'_>,
        alpha: f32,
        (camera, scale): (Affine, f64),
    ) -> usize {
        let Some(line) = &self.line else {
            return stroke::ring(p, e, ink, alpha);
        };
        let dashes = self.dashes;
        if dashes.period() * scale < MIN_PERIOD_PX || dashes.along(self.length) > MAX_DASHES {
            let share = dashes.share(self.cap, 2.0 * self.half);
            return stroke::ring(p, e, ink, alpha * share as f32);
        }
        if !ink.shows(alpha) {
            return 0;
        }
        let lines = self.lines.get(scale, |size| self.outline(line, size));
        let at = Affine::translate(e.outer.origin().to_vec2());
        p.push_clip_layer(&stroke::ring_path(e));
        let layers = ink.brushes(alpha).paint(p, |p, placed| {
            // The paint is placed in the box of the node, the lines begin at the ring.
            p.set_paint_transform(at.inverse() * placed);
            p.fill_lines(&lines, camera * at);
            p.set_transform(camera);
        });
        p.pop_layer();
        1 + layers
    }

    fn outline(&self, line: &BezPath, size: Size) -> BezPath {
        let h = self.half;
        // Overshoot the ring by 2 device px per side, 1.7 at the small end of a step; the clip draws the
        // antialiased edges. Only the dash width depends on the device scale, never where the dashes
        // fall.
        let over = 2.0 / size.scale;
        // The caps of a thin ring stay round.
        let fine = size.tolerance.min(h / 8.0);
        let mut caps = Caps {
            cap: self.cap,
            half: h,
            side: h + over,
            tolerance: fine / 4.0,
            out: BezPath::new(),
        };
        let mut bodies = BezPath::new();
        // With its ends, a dash as short as this is one shape.
        let is_dot = |length: f64| self.cap != Cap::Butt && length < size.tolerance;
        // Where a dash ended, and in which direction.
        let mut open: Option<(Point, Vec2)> = None;
        let dashed = kurbo::dash(line.iter(), self.dashes.offset(), self.dashes.lengths());
        let dashed: BezPath = dashed.collect();
        let each = dashed.elements();
        for elements in each.chunk_by(|_, next| !matches!(next, PathEl::MoveTo(_))) {
            let Some(dash) = Dash::of(elements) else {
                continue;
            };
            // One that goes on where the line begins comes in two parts.
            if open.is_none_or(|(end, _)| end != dash.start) {
                open.into_iter().for_each(|(at, along)| caps.end(at, along));
                if is_dot(dash.length) {
                    caps.dot(&dash);
                    open = None;
                    continue;
                }
                caps.end(dash.start, -dash.ways[0]);
            }
            open = Some((dash.end, dash.ways[1]));
            bodies.extend(elements.iter().copied());
        }
        open.into_iter().for_each(|(at, along)| caps.end(at, along));
        // Lines go past what is thinner than they are exact. A hundredth of a device px is not seen.
        let on = self.dashes.lengths().iter().step_by(2);
        let on = on.filter(|on| !is_dot(**on)).copied();
        let shortest = on.fold(f64::INFINITY, f64::min);
        let tolerance = (shortest / 4.0).clamp(size.tolerance / 32.0, size.tolerance);
        let style = Stroke::new(2.0 * (h + over))
            .with_caps(Cap::Butt)
            .with_join(Join::Miter);
        let bodies = kurbo::stroke(&bodies, &style, &StrokeOpts::default(), tolerance / 4.0);
        let mut lines = flatten(&bodies, tolerance);
        lines.extend(flatten(&caps.out, fine));
        lines
    }
}

/// One dash of a line.
struct Dash {
    start: Point,
    /// The direction in which it begins, and the one in which it ends.
    ways: [Vec2; 2],
    end: Point,
    /// About how long it is.
    length: f64,
}

impl Dash {
    /// `None` for one that goes nowhere.
    fn of(elements: &[PathEl]) -> Option<Self> {
        let segments = kurbo::segments(elements.iter().copied());
        let parts = segments.filter_map(|s| {
            let (start, end) = (s.start(), s.end());
            Some(Self {
                start,
                ways: directions(&s)?,
                end,
                length: (end - start).hypot(),
            })
        });
        parts.reduce(|all, next| Self {
            start: all.start,
            ways: [all.ways[0], next.ways[1]],
            end: next.end,
            length: all.length + next.length,
        })
    }
}

/// The ends of dashes. Their outlines turn as that of a stroke does: they are filled as one.
struct Caps {
    cap: Cap,
    /// Half the width of the ring. A round end has to be as wide as that and no more, unlike the dash.
    half: f64,
    /// That of the dash.
    side: f64,
    tolerance: f64,
    out: BezPath,
}

impl Caps {
    /// The end at `at` of a dash that comes from the direction opposite to `along`.
    fn end(&mut self, at: Point, along: Vec2) {
        match self.cap {
            Cap::Butt => {}
            Cap::Square => self.block([at, at + along * self.half], along),
            Cap::Round => {
                let from = along.atan2() - std::f64::consts::FRAC_PI_2;
                let radii = (self.half, self.half);
                let arc = CircleArc::new(at, radii, from, std::f64::consts::PI, 0.0);
                self.out.move_to(at - along.turn_90() * self.half);
                self.out.extend(arc.append_iter(self.tolerance));
                self.out.close_path();
            }
        }
    }

    /// Both ends of a `dash` that is hardly there.
    fn dot(&mut self, dash: &Dash) {
        let at = dash.start.midpoint(dash.end);
        match self.cap {
            Cap::Round => {
                let circle = Circle::new(at, self.half);
                self.out.extend(circle.path_elements(self.tolerance));
            }
            _ => {
                let long = dash.ways[0] * (self.half + dash.length / 2.0);
                self.block([at - long, at + long], dash.ways[0]);
            }
        }
    }

    fn block(&mut self, [from, to]: [Point; 2], along: Vec2) {
        let side = along.turn_90() * self.side;
        self.out.move_to(from - side);
        self.out.line_to(to - side);
        self.out.line_to(to + side);
        self.out.line_to(from + side);
        self.out.close_path();
    }
}

/// By the strokes of a node, the dashes of those that have some.
pub(crate) type NodeRings = Box<[Option<Arc<Dashed>>]>;

/// The dashed rings of one [`crate::Prepared`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Rings {
    /// Indexed like its nodes; empty when none has a dash.
    by_node: Vec<Option<NodeRings>>,
}

/// What of a node and its stroke decides about the dashes, as bits.
type Key = Vec<u32>;

/// The rings of a scene while it is prepared.
#[derive(Default)]
struct Known {
    rings: HashMap<Key, Arc<Dashed>>,
    kept: Kept,
}

impl Rings {
    /// `kept` counts the lines of the scene.
    pub fn new(nodes: &[SceneNode], kept: Kept) -> Self {
        let mut known = Known {
            kept,
            ..Known::default()
        };
        let mut by_node = Vec::new();
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| !n.hidden) {
            if let Some(rings) = known.of(n) {
                by_node.resize_with(nodes.len(), || None);
                by_node[i] = Some(rings);
            }
        }
        Self { by_node }
    }

    /// Those of `n` alone.
    pub fn of(n: &SceneNode) -> Option<NodeRings> {
        Known::default().of(n)
    }

    pub fn get(&self, i: usize) -> &[Option<Arc<Dashed>>] {
        self.by_node
            .get(i)
            .and_then(Option::as_deref)
            .unwrap_or(&[])
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let mut seen = HashSet::new();
        let nodes = self.by_node.iter().flatten();
        let own = nodes.clone().map(|rings| size_of_val(&rings[..]));
        let shared = nodes.flat_map(|rings| rings.iter().flatten());
        let shared = shared.filter(|ring| seen.insert(Arc::as_ptr(ring)));
        let shared = shared.map(|ring| {
            let line = ring.line.iter().map(|line| size_of_val(line.elements()));
            size_of::<Dashed>() + line.sum::<usize>() + ring.lines.heap_bytes()
        });
        self.by_node.capacity() * size_of::<Option<NodeRings>>()
            + own.sum::<usize>()
            + shared.sum::<usize>()
    }
}

impl Known {
    fn of(&mut self, n: &SceneNode) -> Option<NodeRings> {
        if n.strokes().all(|s| s.dash.is_none()) {
            return None;
        }
        let rings = n.strokes().map(|s| self.ring(n, s));
        let rings: NodeRings = rings.collect();
        rings.iter().any(Option::is_some).then_some(rings)
    }

    fn ring(&mut self, n: &SceneNode, s: &SceneStroke) -> Option<Arc<Dashed>> {
        let dashes = s.uniform_dash()?;
        let e = stroke::edges(n, s)?;
        let cap = s.cap.map_or(Cap::Butt, Cap::from);
        let [a, b, c, d] = n.radius.each();
        let box_of = [
            n.bounds.width,
            n.bounds.height,
            a,
            b,
            c,
            d,
            n.corner_smoothing,
        ];
        let mut key: Key = box_of.map(f32::to_bits).to_vec();
        key.extend([s.width[0].to_bits(), s.dash_offset.to_bits(), cap as u32]);
        key.extend(s.align.bytes().take(1).map(u32::from));
        let lengths = dashes.lengths().iter();
        key.extend(lengths.map(|length| (*length as f32).to_bits()));
        let kept = &self.kept;
        let ring = self.rings.entry(key).or_insert_with(|| {
            let ring = Dashed::new(&e, s.width[0].into(), dashes, cap, kept.clone());
            Arc::new(ring)
        });
        Some(ring.clone())
    }
}

/// The ring's centreline `mid` with the outer radii less half the width `h`. A centreline
/// radius below `h` would invert the inner offset inside the ring: that corner stays sharp
/// (mitred) and the clip restores the outer curve. A radius of at least `h` can only invert
/// the overshoot beyond the ring's inner edge, which the clip removes.
/// A smoothed corner bends tighter than its radius says, up to 1.6 times: one that would do that stays
/// an arc, which the clip gives the outer curve as well.
pub(crate) fn centreline(mid: Rect, e: &Edges, h: f64) -> BezPath {
    let mid_r = e.outer_r.radii().map(|r| {
        let r = [r[0] - h, r[1] - h];
        if r[0] < h || r[1] < h {
            [0.0; 2]
        } else {
            r
        }
    });
    let mid_r = geometry::reduced(mid, e.outer_r.with_radii(mid_r));
    let mid_r = mid_r.round_where(|[x, y]| x.min(y) < 2.0 * h);
    without_empty(&geometry::rounded(mid, mid_r))
}

/// Drops zero-length segments (square corners, pill sides), which have no tangent.
fn without_empty(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    let mut at = Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::LineTo(q) if q == at => continue,
            PathEl::CurveTo(a, b, q) if a == at && b == at && q == at => continue,
            PathEl::MoveTo(q)
            | PathEl::LineTo(q)
            | PathEl::QuadTo(_, q)
            | PathEl::CurveTo(_, _, q) => {
                at = q;
            }
            PathEl::ClosePath => {}
        }
        out.push(*el);
    }
    out
}
