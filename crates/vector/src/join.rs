//! Shapes that are one: each is added to, taken from or cut with what those before it cover.
//!
//! There is no library here that makes one outline of several. Painters draw the shapes into a layer, one
//! after the other. Many need none: [`steps`] finds what a fill rule does as well. It only joins paths
//! as they are, so whoever writes path data can do the same with their text.
use crate::outline::{ink, points, subpaths};
use kurbo::{BezPath, PathEl, Point, Rect, Shape as _, Vec2};

/// What a shape does with what those before it cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Op {
    #[default]
    Union,
    Subtract,
    Intersect,
    /// What only one of the two covers.
    Exclude,
}

/// One of the shapes.
#[derive(Clone, Copy, Debug)]
pub struct Joined<'a> {
    pub path: &'a BezPath,
    pub even_odd: bool,
    /// The first one has nothing to do it with.
    pub op: Op,
}

/// Something to draw into the layer. It is in the place of all `parts`, their paths one after the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Indices of the shapes.
    pub parts: Vec<usize>,
    pub even_odd: bool,
    pub op: Op,
}

/// The most points that are looked at, each from all lines of a shape, to find out what is in it.
const MOST_LOOKS: usize = 1 << 14;

/// The fewest steps that are known to cover the same as `shapes`. None when nothing is left, and one,
/// which is no `op`, when it is one path to fill.
pub fn steps(shapes: &[Joined<'_>]) -> Vec<Step> {
    let mut all = Whole::default();
    for (index, shape) in shapes.iter().enumerate() {
        all.add(index, shape);
    }
    all.steps
}

/// What the shapes so far cover.
#[derive(Default)]
struct Whole {
    steps: Vec<Step>,
    /// Around all of it.
    ink: Rect,
    /// While it is one step: what is known about that.
    outline: Outline,
}

/// What is known about an outline, or about the way it runs around places.
#[derive(Clone, Default)]
struct Outline {
    /// It covers what it runs around an odd number of times.
    odd: bool,
    /// It covers what it runs around at all, and always this way: -1 or 1.
    way: Option<i8>,
    /// All of it is between these. None are known when it takes several steps.
    points: Vec<Point>,
    /// It is one loop that bends to one side all along, as lines, but for `holes` in that.
    convex: Option<BezPath>,
    holes: Vec<Rect>,
}

impl Whole {
    fn add(&mut self, index: usize, shape: &Joined<'_>) {
        let step = Step {
            parts: vec![index],
            even_odd: shape.even_odd,
            op: shape.op,
        };
        let Some(area) = ink(shape.path).filter(|ink| ink.area() > 0.0) else {
            if shape.op == Op::Intersect {
                self.steps.clear();
            }
            return;
        };
        let outline = Outline::of(shape);
        if self.steps.is_empty() {
            if matches!(shape.op, Op::Union | Op::Exclude) {
                self.begin(step, area, outline);
            }
            return;
        }
        let over = self.ink.intersect(area);
        let apart = over.width() <= 0.0 || over.height() <= 0.0;
        match shape.op {
            Op::Subtract if apart => {}
            Op::Intersect if apart => self.steps.clear(),
            Op::Union | Op::Exclude if apart => self.add_apart(step, area, &outline),
            Op::Union if self.holds(&outline) => {}
            Op::Union if self.is_in(&outline) => self.begin(step, area, outline),
            Op::Union => {
                let same_way = outline.way.is_some() && outline.way == self.outline.way;
                let known = Outline {
                    way: outline.way,
                    points: self.points_with(&outline),
                    ..Outline::default()
                };
                self.put(step, area, same_way.then_some((false, known)));
            }
            Op::Exclude => {
                let odd = self.outline.odd && outline.odd;
                let known = Outline {
                    odd: true,
                    points: self.points_with(&outline),
                    ..Outline::default()
                };
                self.put(step, area, odd.then_some((true, known)));
            }
            Op::Subtract if self.is_in(&outline) => self.steps.clear(),
            Op::Subtract => {
                let mut holes = self.outline.holes.iter();
                let within = self.outline.odd
                    && outline.odd
                    && self.surrounds(&outline)
                    && holes.all(|hole| hole.intersect(area).area() <= 0.0);
                let mut known = self.outline.clone();
                known.way = None;
                known.holes.push(area);
                self.put(step, Rect::ZERO, within.then_some((true, known)));
            }
            Op::Intersect if self.is_in(&outline) => {}
            Op::Intersect if self.holds(&outline) => self.begin(step, area, outline),
            Op::Intersect => {
                self.steps.push(step);
                self.ink = over;
                self.outline = Outline::default();
            }
        }
        if self.steps.len() > 1 {
            self.outline = Outline::default();
        }
    }

    /// Only `step` is left.
    fn begin(&mut self, step: Step, ink: Rect, outline: Outline) {
        self.steps = vec![Step {
            op: Op::Union,
            ..step
        }];
        (self.ink, self.outline) = (ink, outline);
    }

    /// `step`, which is `joined` to the one there is when that covers the same, by the fill rule given,
    /// and then it is known what is with it.
    fn put(&mut self, step: Step, ink: Rect, joined: Option<(bool, Outline)>) {
        if ink.area() > 0.0 {
            self.ink = self.ink.union(ink);
        }
        match (joined, &mut self.steps[..]) {
            (Some((even_odd, outline)), [one]) => {
                one.parts.extend(step.parts);
                one.even_odd = even_odd;
                self.outline = outline;
            }
            _ => self.steps.push(step),
        }
    }

    /// `step` has nothing over what there is: any rule that is right for both is right for the two.
    fn add_apart(&mut self, step: Step, ink: Rect, outline: &Outline) {
        let [one] = &self.steps[..] else {
            let step = Step {
                op: Op::Union,
                ..step
            };
            return self.put(step, ink, None);
        };
        let whole = &self.outline;
        let odd = whole.odd && outline.odd;
        let nonzero = [(one.even_odd, whole), (step.even_odd, outline)];
        let nonzero = nonzero
            .iter()
            .all(|(even_odd, o)| !even_odd || o.way.is_some());
        let known = Outline {
            odd,
            way: whole.way.filter(|way| outline.way == Some(*way)),
            points: self.points_with(outline),
            ..Outline::default()
        };
        let joined = (odd || nonzero).then_some((!nonzero, known));
        self.put(step, ink, joined);
    }

    /// Whether all of `outline` is in it already.
    fn holds(&self, outline: &Outline) -> bool {
        self.outline.holes.is_empty() && self.surrounds(outline)
    }

    /// Whether `outline` is in the loop that is around it, holes or not.
    fn surrounds(&self, outline: &Outline) -> bool {
        let convex = self.outline.convex.as_ref();
        convex.is_some_and(|convex| holds(convex, &outline.points))
    }

    /// Whether all of it is in `outline`.
    fn is_in(&self, outline: &Outline) -> bool {
        let convex = outline.convex.as_ref();
        convex.is_some_and(|convex| holds(convex, &self.outline.points))
    }

    fn points_with(&self, outline: &Outline) -> Vec<Point> {
        [&self.outline.points[..], &outline.points[..]].concat()
    }
}

/// Whether all of `points`, and so everything between them, is in a `convex` loop.
fn holds(convex: &BezPath, points: &[Point]) -> bool {
    !points.is_empty()
        && points.len() * convex.elements().len() <= MOST_LOOKS
        && points.iter().all(|point| convex.winding(*point) != 0)
}

impl Outline {
    fn of(shape: &Joined<'_>) -> Self {
        let mut drawn = subpaths(shape.path).filter(|subpath| subpath.len() > 1);
        let one = drawn.next().filter(|_| drawn.next().is_none());
        let lines = one.map(lines);
        let is_simple = lines.as_deref().is_some_and(is_simple);
        let lines = lines.filter(|_| is_simple);
        let way = |lines: &Vec<Point>| if turned_area(lines) < 0.0 { -1 } else { 1 };
        let mut points: Vec<Point> = shape.path.elements().iter().flat_map(points).collect();
        points.dedup_by(|a, b| (*a - *b).hypot2() < 1e-18);
        let is_convex = is_simple && is_convex(&points);
        Self {
            odd: shape.even_odd || is_simple,
            way: lines.as_ref().map(way),
            convex: lines.as_deref().filter(|_| is_convex).map(closed),
            points,
            holes: Vec::new(),
        }
    }
}

/// The corners of `subpath` as lines.
fn lines(subpath: &[PathEl]) -> Vec<Point> {
    let points = subpath.iter().flat_map(points);
    let around = points.map(|p| Rect::from_points(p, p));
    let around = around.reduce(|a, b| a.union(b)).unwrap_or_default();
    let tolerance = around.width().max(around.height()) * 1e-3;
    let mut corners: Vec<Point> = Vec::new();
    kurbo::flatten(subpath.iter().copied(), tolerance, |el| {
        corners.extend(el.end_point())
    });
    corners.dedup_by(|a, b| (*a - *b).hypot2() < 1e-18);
    if let [first, .., last] = corners[..] {
        if (first - last).hypot2() < 1e-18 {
            corners.pop();
        }
    }
    corners
}

fn closed(corners: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    path.move_to(corners[0]);
    corners[1..].iter().for_each(|corner| path.line_to(*corner));
    path.close_path();
    path
}

fn turned_area(corners: &[Point]) -> f64 {
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next);
    sides.map(|(a, b)| a.to_vec2().cross(b.to_vec2())).sum()
}

/// Whether no two sides of the loop with these `corners` meet but where one ends and the next begins.
fn is_simple(corners: &[Point]) -> bool {
    let count = corners.len();
    if count < 3 || count * count > 2 * MOST_LOOKS {
        return false;
    }
    let side = |i: usize| (corners[i], corners[(i + 1) % count]);
    // On which side of a line places are.
    let of = |(a, b): (Point, Point), p: Point| (b - a).cross(p - a);
    let meet = |i: usize, j: usize| {
        let (one, two) = (side(i), side(j));
        let around = |(a, b)| Rect::from_points(a, b);
        around(one).overlaps(around(two))
            && of(one, two.0) * of(one, two.1) <= 0.0
            && of(two, one.0) * of(two, one.1) <= 0.0
    };
    let goes_back = |i: usize| {
        let ((a, b), (_, c)) = (side(i), side((i + 1) % count));
        (b - a).dot(c - b) < 0.0 && (b - a).cross(c - b) == 0.0
    };
    (0..count).all(|i| {
        let last = if i == 0 { count - 1 } else { count };
        !goes_back(i) && (i + 2..last).all(|j| !meet(i, j))
    })
}

/// Whether a loop bends to one side all along: then so do the lines from each of its control `points` to
/// the next, and it lies within them.
fn is_convex(points: &[Point]) -> bool {
    let is_closed = points.len() > 1 && (points[0] - points[points.len() - 1]).hypot2() < 1e-18;
    let points = &points[..points.len() - usize::from(is_closed)];
    let count = points.len();
    if count < 3 {
        return false;
    }
    let side = |i: usize| -> Vec2 { points[(i + 1) % count] - points[i % count] };
    let turns = (0..count).map(|i| {
        let (one, two) = (side(i), side(i + 1));
        one.cross(two).atan2(one.dot(two))
    });
    // What rounding makes of a straight line is no bend, and one all the way back is.
    let (mut least, mut most, mut sum) = (0.0_f64, 0.0_f64, 0.0);
    for turn in turns {
        (least, most, sum) = (least.min(turn), most.max(turn), sum + turn);
    }
    let one_way = least > -1e-6 || most < 1e-6;
    let once = (sum.abs() - std::f64::consts::TAU).abs() < 0.01;
    one_way && once && most.max(-least) < 3.1
}

/// Stretches of a line, in order and apart.
pub type Spans = Vec<(f64, f64)>;

/// What `op` leaves of `one` with `other`.
pub fn combine(one: &[(f64, f64)], other: &[(f64, f64)], op: Op) -> Spans {
    let ends = |spans: &[(f64, f64)], first: bool| {
        let ends = spans.iter().flat_map(|&(from, to)| [from, to]);
        ends.map(|x| (x, first)).collect::<Vec<_>>()
    };
    let mut ends = [ends(one, true), ends(other, false)].concat();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut spans, mut within, mut since) = (Spans::new(), [false; 2], None);
    for (x, first) in ends {
        within[usize::from(!first)] ^= true;
        let [a, b] = within;
        let is_in = match op {
            Op::Union => a || b,
            Op::Subtract => a && !b,
            Op::Intersect => a && b,
            Op::Exclude => a != b,
        };
        match since {
            None if is_in => since = Some(x),
            Some(from) if !is_in => {
                if x > from {
                    spans.push((from, x));
                }
                since = None;
            }
            _ => {}
        }
    }
    spans
}

/// How many lines across the ink say how much of it is covered.
const ROWS: usize = 96;

/// A box around what `shapes` cover together; `None` when that is nothing.
pub fn around(shapes: &[Joined<'_>]) -> Option<Rect> {
    around_inks(shapes.iter().map(|shape| (ink(shape.path), shape.op)))
}

/// [`around`] shapes of which only the [`ink`] of each is known.
pub fn around_inks(shapes: impl IntoIterator<Item = (Option<Rect>, Op)>) -> Option<Rect> {
    let mut around: Option<Rect> = None;
    for (index, (ink, op)) in shapes.into_iter().enumerate() {
        let op = if index == 0 { Op::Union } else { op };
        around = match (around, ink, op) {
            (Some(around), Some(ink), Op::Intersect) => {
                Some(around.intersect(ink)).filter(|r| r.area() > 0.0)
            }
            (_, None, Op::Intersect) | (None, _, Op::Intersect | Op::Subtract) => None,
            (around, _, Op::Subtract) | (around, None, _) => around,
            (around, Some(ink), _) => Some(around.map_or(ink, |around| around.union(ink))),
        };
    }
    around
}

/// The area that `shapes` cover together, to within a few hundredths. What finding it out takes of `left`
/// ([`MAX_SCENE_AREA`](crate::limits::MAX_SCENE_AREA)) is subtracted; with nothing left it is that of the
/// box [`around`] them.
pub fn covered(shapes: &[Joined<'_>], left: &mut usize) -> f64 {
    if *left == 0 {
        return around(shapes).map_or(0.0, |around| around.area());
    }
    let inks = shapes.iter().filter_map(|shape| ink(shape.path));
    let all = inks.reduce(|a, b| a.union(b));
    let Some(all) = all.filter(|all| all.area() > 0.0) else {
        return 0.0;
    };
    let step = all.height() / ROWS as f64;
    let mut rows: Vec<Spans> = vec![Spans::new(); ROWS];
    for (index, shape) in shapes.iter().enumerate() {
        let (own, work) = across(shape, all.y0, step);
        let op = if index == 0 { Op::Union } else { shape.op };
        for (row, own) in rows.iter_mut().zip(own) {
            *row = combine(row, &own, op);
        }
        // What is there is gone through again with each shape.
        let there: usize = rows.iter().map(Vec::len).sum();
        *left = left.saturating_sub(work + there);
    }
    let long = rows.iter().flatten().map(|(from, to)| to - from);
    long.sum::<f64>() * step
}

/// What `shape` covers of [`ROWS`] lines, `step` apart below `top`, and the work that took: those, the
/// lines of its outline and the places where they cross.
fn across(shape: &Joined<'_>, top: f64, step: f64) -> (Vec<Spans>, usize) {
    let mut crossings: Vec<Vec<(f64, i32)>> = vec![Vec::new(); ROWS];
    // Curves that are far wider than all of it is high would become any number of lines.
    let widest = ink(shape.path).map_or(0.0, |ink| ink.width().max(ink.height()));
    let tolerance = (step / 32.0).max(widest * 1e-4);
    let row = |y: f64| ((y - top) / step - 0.5).ceil().clamp(0.0, ROWS as f64) as usize;
    let mut line = |a: Point, b: Point| {
        let (upper, lower, turn) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
        let (first, end) = (row(upper.y), row(lower.y));
        let rows = crossings.iter_mut().enumerate().take(end).skip(first);
        for (i, crossings) in rows {
            let y = top + (i as f64 + 0.5) * step;
            let x = upper.x + (y - upper.y) / (lower.y - upper.y) * (lower.x - upper.x);
            crossings.push((x, turn));
        }
    };
    let (mut start, mut last, mut lines) = (Point::ZERO, Point::ZERO, 0);
    // A fill closes what is open.
    let close = [PathEl::ClosePath];
    let all = subpaths(shape.path).flat_map(|subpath| subpath.iter().chain(&close));
    kurbo::flatten(all.copied(), tolerance, |el| {
        let to = match el {
            PathEl::MoveTo(p) => {
                (start, last) = (p, p);
                return;
            }
            PathEl::ClosePath => start,
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => p,
        };
        line(last, to);
        last = to;
        lines += 1;
    });
    let work = ROWS + lines + crossings.iter().map(Vec::len).sum::<usize>();
    let spans = crossings.into_iter().map(|mut row| {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        spans(&row, shape.even_odd)
    });
    (spans.collect(), work)
}

/// What a fill covers of a line that its outline crosses at `crossings`, in order, each up or down.
pub fn spans(crossings: &[(f64, i32)], even_odd: bool) -> Spans {
    let (mut spans, mut turns, mut since) = (Spans::new(), 0, None);
    for &(x, turn) in crossings {
        turns += turn;
        let is_in = if even_odd { turns % 2 != 0 } else { turns != 0 };
        match since {
            None if is_in => since = Some(x),
            Some(from) if !is_in => {
                spans.push((from, x));
                since = None;
            }
            _ => {}
        }
    }
    spans
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
