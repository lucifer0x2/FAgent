//! Outlines that only have to be filled: the path itself, or its stroke turned into one, once and
//! in view box units. A zoom step then sets a transform and fills.
use crate::coarse::{has_curves, work, Coarse, COARSER, DASH, JOIN};
use crate::dots::hole;
use crate::joints::{end_at, strands};
use crate::limits::{MAX_DASHES, MAX_SCENE_AREA, MAX_SCENE_DASHES, MAX_SCENE_WORK, MAX_WORK};
use crate::taper::taper;
use crate::{Dashes, ViewBox};
use kurbo::{
    segments, BezPath, Cap, Circle, Join, ParamCurve, PathEl, PathSeg, Point, Rect, Shape, Stroke,
    StrokeCtx, StrokeOpts,
};

/// How a path is stroked. Lengths are in view box units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    /// Miters reach out by up to half of this many widths; what would be longer is cut off.
    pub miter_limit: f64,
    pub dash: Option<Dashes>,
}

/// SVG's default.
pub const MITER_LIMIT: f64 = 4.0;

/// Something to fill, in view box units.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub path: BezPath,
    /// 1, or what a dash that is too fine to be drawn leaves of its color on average.
    pub alpha: f64,
    /// What `path` covers, tight; `None` when that is nothing.
    pub ink: Option<Rect>,
    /// About how much of `ink` is painted, for stand-ins that are too small to have a shape.
    pub area: f64,
}

/// What the vectors of a scene may still take. The same scene in the same order gets the same.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Dash periods ([`MAX_SCENE_DASHES`]).
    pub dashes: usize,
    /// Of strokes ([`MAX_SCENE_WORK`]). Without any left one is as coarse as it gets.
    pub work: usize,
    /// See [`MAX_SCENE_AREA`].
    pub area: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            dashes: MAX_SCENE_DASHES,
            work: MAX_SCENE_WORK,
            area: MAX_SCENE_AREA,
        }
    }
}

/// The tight bounds of what a path draws, whatever paints it; `None` without anything drawn.
/// Straight lines have bounds without an area.
pub fn ink(path: &BezPath) -> Option<Rect> {
    let mut segments = path.segments().map(|segment| segment.bounding_box());
    let first = segments.next()?;
    Some(segments.fold(first, |all, next| all.union(next)))
}

impl Outline {
    /// The path as a fill draws it. `even_odd` is its fill rule, else non-zero.
    pub fn fill(path: &BezPath, even_odd: bool) -> Self {
        Self::new(path.clone(), filled_area(path, even_odd))
    }

    /// The stroke of a `path` by itself. `dashes` is how many dash periods there may still be; what
    /// this takes is subtracted.
    pub fn stroke(path: &BezPath, style: &StrokeStyle, view: &ViewBox, dashes: &mut usize) -> Self {
        let mut budget = Budget {
            dashes: *dashes,
            ..Budget::default()
        };
        let stroke = Self::stroke_within(path, style, view, &mut budget);
        *dashes = budget.dashes;
        stroke
    }

    /// The stroke of a `path` in a scene. What it takes of `budget` is subtracted, and what would
    /// take too much is drawn along lines.
    pub fn stroke_within(
        path: &BezPath,
        style: &StrokeStyle,
        view: &ViewBox,
        budget: &mut Budget,
    ) -> Self {
        let width = style.width;
        if !(width > 0.0 && width.is_finite()) {
            return Self::default();
        }
        let tolerance = tolerance(path, width, view);
        let (lines, dots) = cleaned(path, tolerance * 1e-3);
        let mut stroke = Stroke::new(width)
            .with_caps(style.cap)
            .with_join(style.join)
            .with_miter_limit(style.miter_limit);
        let length: f64 = subpaths(&lines).map(polygon_length).sum();
        let mut area = length * width;
        let mut alpha = 1.0;
        if let Some(dashes) = style.dash {
            let count = dashes.along(length);
            let share = dashes.share(style.cap, width);
            if count <= MAX_DASHES.min(budget.dashes) as f64 {
                budget.dashes -= count as usize;
                stroke = stroke.with_dashes(dashes.offset(), dashes.lengths().iter().copied());
                area *= share;
            } else {
                alpha = share;
            }
        }
        let most = MAX_WORK.min(budget.work);
        let mut pen = Pen {
            tolerance,
            left: most,
            coarse: Coarse::new(&lines, COARSER * tolerance, most / 2),
            context: StrokeCtx::default(),
            out: BezPath::new(),
        };
        if style.cap == Cap::Round && style.join == Join::Round && style.dash.is_none() {
            for strand in strands(&lines, width, tolerance, &mut pen.left) {
                let [start, end] = strand
                    .caps
                    .map(|cap| if cap { Cap::Round } else { Cap::Butt });
                let stroke = stroke.clone().with_start_cap(start).with_end_cap(end);
                pen.stroke(strand.path.elements(), &stroke);
            }
        } else {
            for subpath in subpaths(&lines) {
                pen.stroke(subpath, &stroke);
            }
        }
        budget.work -= most - pen.left;
        let mut out = pen.out;
        // Browsers draw none of them on a dashed stroke.
        for dot in dots.into_iter().filter(|_| style.dash.is_none()) {
            area += self::dot(dot, style, tolerance, &mut out);
        }
        Self {
            alpha,
            ..Self::new(out, area)
        }
    }

    /// [`Outline::stroke_within`] with a width that goes from the first to the second of `shares` of
    /// that of `style`, 0 to 1, along each subpath; a closed one has its caps where it begins. The dash
    /// of `style` is left out.
    pub fn tapered_within(
        path: &BezPath,
        style: &StrokeStyle,
        shares: [f64; 2],
        view: &ViewBox,
        budget: &mut Budget,
    ) -> Self {
        let width = style.width;
        let start = StrokeStyle {
            width: width * shares[0],
            dash: None,
            ..*style
        };
        if shares[0] == shares[1] {
            return Self::stroke_within(path, &start, view, budget);
        }
        if !(width > 0.0 && width.is_finite()) {
            return Self::default();
        }
        let tolerance = tolerance(path, width, view);
        let (lines, dots) = cleaned(path, tolerance * 1e-3);
        let most = MAX_WORK.min(budget.work);
        // A line has two sides, and joins of its own.
        let coarse = Coarse::new(&lines, tolerance, most / 4);
        let (mut out, mut area) = (BezPath::new(), 0.0);
        for subpath in subpaths(&lines) {
            area += taper(
                subpath,
                style,
                shares,
                &coarse,
                tolerance,
                (&mut out, most / 2),
            );
        }
        budget.work -= out.elements().len().min(most);
        for dot in dots {
            area += self::dot(dot, &start, tolerance, &mut out);
        }
        Self::new(out, area)
    }

    fn new(path: BezPath, area: f64) -> Self {
        let ink = ink(&path).filter(|ink| ink.width() > 0.0 && ink.height() > 0.0);
        // It is kept as long as its scene.
        let mut elements = path.into_elements();
        elements.shrink_to_fit();
        let path = BezPath::from_vec(elements);
        Self {
            area: ink.map_or(0.0, |ink| area.min(ink.area())),
            path,
            alpha: 1.0,
            ink,
        }
    }
}

/// How far a stroke of `path` may be from the exact one: fine enough for an icon as large as a screen.
/// A path that is huge for its view box gets what is fine enough for its own size: curves would be cut
/// into any number of pieces.
fn tolerance(path: &BezPath, width: f64, view: &ViewBox) -> f64 {
    let extent = ink(path).map_or(0.0, |ink| ink.width().max(ink.height()));
    (view.longest() / 4096.0).max(extent.max(width) * 1e-4)
}

/// Every subpath, from its move on.
pub(crate) fn subpaths(path: &BezPath) -> impl Iterator<Item = &[PathEl]> {
    let mut rest = path.elements();
    std::iter::from_fn(move || {
        let is_move = |el: &PathEl| matches!(el, PathEl::MoveTo(_));
        let end = rest.iter().skip(1).position(is_move);
        let end = end.map_or(rest.len(), |at| at + 1);
        let (subpath, after) = rest.split_at(end);
        rest = after;
        (!subpath.is_empty()).then_some(subpath)
    })
}

/// About what a fill covers: subpaths in one another cut holes as the fill rule says, others add
/// up. The area of the whole path does not do: shapes next to each other that run in opposite
/// directions cancel out in it. Subpaths that cross are taken for side by side.
fn filled_area(path: &BezPath, even_odd: bool) -> f64 {
    /// Beyond that, what they are to each other takes too long to find out.
    const MOST: usize = 64;
    struct Loop {
        area: f64,
        turns: i32,
        bounds: Rect,
    }
    let mut loops: Vec<Loop> = subpaths(path)
        .map(|subpath| {
            // A fill closes what is open.
            let open = !matches!(subpath.last(), Some(PathEl::ClosePath));
            let close = open.then_some(PathEl::ClosePath);
            let closed: BezPath = subpath.iter().copied().chain(close).collect();
            let area = closed.area();
            Loop {
                area: area.abs(),
                turns: if area < 0.0 { -1 } else { 1 },
                bounds: ink(&closed).unwrap_or_default(),
            }
        })
        .collect();
    if loops.len() > MOST {
        return path.area().abs();
    }
    loops.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    let filled = |turns: i32| if even_odd { turns % 2 != 0 } else { turns != 0 };
    let covered = loops.iter().enumerate().map(|(index, this)| {
        let holders = loops[..index].iter();
        let around = holders.filter(|other| other.bounds.contains_rect(this.bounds));
        let around: i32 = around.map(|other| other.turns).sum();
        match (filled(around), filled(around + this.turns)) {
            (false, true) => this.area,
            (true, false) => -this.area,
            _ => 0.0,
        }
    });
    covered.sum::<f64>().max(0.0)
}

/// The length along the control points, which no curve exceeds.
fn polygon_length(subpath: &[PathEl]) -> f64 {
    let (mut start, mut at, mut length) = (Point::ZERO, Point::ZERO, 0.0);
    for element in subpath {
        match element {
            PathEl::MoveTo(to) => (start, at) = (*to, *to),
            PathEl::ClosePath => {
                length += (start - at).hypot();
                at = start;
            }
            drawn => {
                for point in points(drawn) {
                    length += (point - at).hypot();
                    at = point;
                }
            }
        }
    }
    length
}

/// The control points of an element and its end.
pub(crate) fn points(element: &PathEl) -> impl Iterator<Item = Point> {
    let (points, count) = match *element {
        PathEl::MoveTo(a) | PathEl::LineTo(a) => ([a; 3], 1),
        PathEl::QuadTo(a, b) => ([a, b, b], 2),
        PathEl::CurveTo(a, b, c) => ([a, b, c], 3),
        PathEl::ClosePath => ([Point::ZERO; 3], 0),
    };
    points.into_iter().take(count)
}

/// `path` without what is shorter than `least`: it has no direction, so joins and caps would point
/// anywhere. That includes what rounding leaves between the end of a subpath and its start. Also
/// the places of subpaths that have no length at all, which round and square caps make dots.
fn cleaned(path: &BezPath, least: f64) -> (BezPath, Vec<Point>) {
    let (mut out, mut dots) = (BezPath::new(), Vec::new());
    for subpath in subpaths(path) {
        let Some(&PathEl::MoveTo(start)) = subpath.first() else {
            continue;
        };
        let near = |a: Point, b: Point| (a - b).hypot() <= least;
        let (mut at, first) = (start, out.elements().len());
        out.move_to(start);
        for element in &subpath[1..] {
            if matches!(element, PathEl::ClosePath) {
                let drawn = out.elements().len() > first + 1;
                if let Some(last) = out.elements_mut().last_mut().filter(|_| drawn) {
                    if near(at, start) {
                        end_at(last, start);
                    }
                }
                if drawn {
                    out.close_path();
                }
                at = start;
            } else if points(element).any(|point| !near(point, at)) {
                out.push(*element);
                at = element.end_point().unwrap_or(at);
            }
        }
        if out.elements().len() == first + 1 {
            out.truncate(first);
            if subpath.len() > 1 {
                dots.push(start);
            }
        }
    }
    (out, dots)
}

/// Strokes one subpath after the other.
struct Pen {
    tolerance: f64,
    /// Work.
    left: usize,
    coarse: Coarse,
    context: StrokeCtx,
    out: BezPath,
}

impl Pen {
    fn stroke(&mut self, subpath: &[PathEl], stroke: &Stroke) {
        let dash: f64 = stroke.dash_pattern.iter().sum();
        let dashes = match dash > 0.0 {
            true => {
                let pairs = stroke.dash_pattern.len() / 2;
                (polygon_length(subpath) / dash).ceil() as usize * pairs
            }
            false => 0,
        };
        let most = work(subpath, dashes);
        let before = self.out.elements().len();
        if most <= self.left || !has_curves(subpath) || self.is_enough(subpath, stroke, dashes) {
            self.expand(subpath, stroke, self.tolerance);
            let taken = self.out.elements().len() - before;
            self.left = self.left.saturating_sub(taken.min(most));
            return;
        }
        let (lines, corners) = self.coarse.lines(subpath);
        let round = stroke.clone().with_join(Join::Round);
        self.expand(lines.elements(), &round, COARSER * self.tolerance);
        self.left = self.left.saturating_sub(lines.elements().len());
        if stroke.join == Join::Miter && dashes == 0 {
            let half = stroke.width / 2.0;
            let miters = corners
                .iter()
                .filter_map(|c| c.miter(half, stroke.miter_limit));
            self.out.extend(miters.flatten());
        }
    }

    /// Whether half of what is left is enough for `subpath`, although it would not be if each of its
    /// curves were of the worst kind: finds out by stroking them one by one, with the other half.
    fn is_enough(&mut self, subpath: &[PathEl], stroke: &Stroke, dashes: usize) -> bool {
        let most = (self.left / 2).saturating_sub(DASH * dashes);
        let plain = Stroke::new(stroke.width).with_caps(Cap::Butt);
        let mut taken = 0;
        for segment in segments(subpath.iter().copied()) {
            if taken >= most {
                break;
            }
            taken += JOIN;
            if !matches!(segment, PathSeg::Line(_)) {
                let curve = [PathEl::MoveTo(segment.start()), segment.as_path_el()];
                let options = StrokeOpts::default();
                kurbo::stroke_with(curve, &plain, &options, self.tolerance, &mut self.context);
                taken += self.context.output().elements().len();
            }
        }
        self.left = self.left.saturating_sub(taken);
        taken < most
    }

    fn expand(&mut self, subpath: &[PathEl], stroke: &Stroke, tolerance: f64) {
        let (context, out) = (&mut self.context, &mut self.out);
        expand(subpath, stroke, tolerance, context, out, &mut self.left);
    }
}

/// Appends the stroke of one subpath to `out`.
fn expand(
    subpath: &[PathEl],
    stroke: &Stroke,
    tolerance: f64,
    context: &mut StrokeCtx,
    out: &mut BezPath,
    left: &mut usize,
) {
    let all = || subpath.iter().copied();
    let options = StrokeOpts::default();
    let controls = subpath.iter().flat_map(points);
    let around = controls.fold(None, |all: Option<Rect>, p| {
        Some(all.map_or(Rect::from_points(p, p), |all| all.union_pt(p)))
    });
    let Some(around) = around else { return };
    // Miters reach out by half as many widths as their limit. The rest is for control points of curves.
    let room = (2.0 + stroke.miter_limit.max(MITER_LIMIT) / 2.0) * stroke.width
        + around.width().max(around.height());
    let around = around.inflate(room, room);
    let fits = |path: &BezPath| {
        let mut points = path.elements().iter().flat_map(points);
        points.all(|p| p.is_finite() && around.contains(p))
    };
    kurbo::stroke_with(all(), stroke, &options, tolerance, context);
    if !fits(context.output()) {
        // The offset of a curve can fail where it has no direction. Lines always have one.
        let mut lines = BezPath::new();
        kurbo::flatten(all(), tolerance, |element| lines.push(element));
        let stroke = stroke.clone().with_join(Join::Round);
        kurbo::stroke_with(&lines, &stroke, &options, tolerance, context);
        if !fits(context.output()) {
            return;
        }
    }
    out.extend(context.output());
    if let Some(hole) = hole(subpath, stroke, context.output(), tolerance, left) {
        out.extend(hole);
    }
}

/// What the caps of a subpath without a length are, and their area.
fn dot(at: Point, style: &StrokeStyle, tolerance: f64, out: &mut BezPath) -> f64 {
    let half = style.width / 2.0;
    match style.cap {
        Cap::Butt => 0.0,
        Cap::Square => {
            let square = Rect::from_center_size(at, (style.width, style.width));
            out.extend(square.path_elements(tolerance));
            square.area()
        }
        Cap::Round => {
            let circle = Circle::new(at, half);
            out.extend(circle.path_elements(tolerance));
            circle.area()
        }
    }
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
