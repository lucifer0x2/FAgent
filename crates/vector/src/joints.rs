//! Open subpaths of a stroke that meet. Icons are drawn that way: the clapper of a bell begins where
//! its rim ends. Each would end in a round cap of its own there, and a renderer that adds up what
//! edges cover of a pixel would paint such a pixel too dark. Joined, or without the cap that lies in
//! another stroke, they cover the same.
use crate::outline::{ink, subpaths};
use kurbo::{BezPath, ParamCurveNearest, PathEl, PathSeg, Point, Vec2};

/// More of them are left as they are: each end is compared with everything else.
const MOST_ENDS: usize = 128;
const MOST_SEGMENTS: usize = 512;

/// A subpath to stroke, and whether its ends have caps.
pub(crate) struct Strand {
    pub path: BezPath,
    pub caps: [bool; 2],
}

impl Strand {
    fn is_closed(&self) -> bool {
        matches!(self.path.elements().last(), Some(PathEl::ClosePath))
    }

    /// Whether it may turn within half of its `width` and end soon after. The inner side of such a
    /// turn reaches over to the outside, where it turns the other way round: without a cap it would
    /// take away from what the strands cover that both ends lie in, and leave a hole there.
    fn is_tight(&self, width: f64) -> bool {
        let straight = matches!(self.path.elements(), [_, PathEl::LineTo(_)]);
        let around = ink(&self.path).unwrap_or_default();
        !straight && around.width().max(around.height()) < 2.0 * width
    }

    /// The start and the end, each with the direction that leads out of the strand.
    fn ends(&self) -> Option<[(Point, Vec2); 2]> {
        let first = self.path.segments().next()?.to_cubic();
        let last = self.path.segments().last()?.to_cubic();
        // Away from the nearest control point that is somewhere else.
        let out = |end: Point, controls: [Point; 3]| {
            let from = controls.into_iter().find(|p| (end - *p).hypot2() > 0.0)?;
            Some((end, (end - from).normalize()))
        };
        Some([
            out(first.p0, [first.p1, first.p2, first.p3])?,
            out(last.p3, [last.p2, last.p1, last.p0])?,
        ])
    }
}

/// Comparisons of two ends that make one piece of work ([`crate::limits::MAX_WORK`]).
const PAIRS: usize = 128;

/// The subpaths of `path`, for a stroke of `width` with round caps and joins and no dash. Ends that
/// are at most `near` apart meet. When no work is `left`, the rest stays as it is.
pub(crate) fn strands(path: &BezPath, width: f64, near: f64, left: &mut usize) -> Vec<Strand> {
    let own = |subpath: &[PathEl]| Strand {
        path: BezPath::from_vec(subpath.to_vec()),
        caps: [true; 2],
    };
    let mut strands: Vec<Strand> = subpaths(path).map(own).collect();
    let open = strands.iter().filter(|strand| !strand.is_closed()).count();
    if open == 0 || 2 * open > MOST_ENDS || path.elements().len() > MOST_SEGMENTS {
        return strands;
    }
    let pairs = 2 * open * open / PAIRS;
    while *left > pairs {
        *left -= pairs;
        let Some((a, b)) = straightest(&strands, near) else {
            break;
        };
        join(&mut strands, a, b);
    }
    for index in 0..strands.len() {
        if strands[index].is_closed() {
            continue;
        }
        let Some(ends) = strands[index].ends() else {
            continue;
        };
        for (end, (point, _)) in ends.into_iter().enumerate() {
            let mut others = strands.iter().enumerate();
            let covered = others.any(|(other, strand)| {
                other != index && *left > 0 && covers(strand, point, width, near, left)
            });
            strands[index].caps[end] = !covered;
        }
        if strands[index].caps == [false; 2] && strands[index].is_tight(width) {
            strands[index].caps[1] = true;
        }
    }
    strands
}

/// A strand and one of its ends.
type End = (usize, usize);

/// Of all ends that meet, the two that continue each other best.
fn straightest(strands: &[Strand], near: f64) -> Option<(End, End)> {
    let open = strands.iter().enumerate().filter(|(_, s)| !s.is_closed());
    let ends = open.filter_map(|(index, strand)| Some((index, strand.ends()?)));
    let ends: Vec<(End, Point, Vec2)> = ends
        .flat_map(|(index, ends)| [0, 1].map(|end| ((index, end), ends[end].0, ends[end].1)))
        .collect();
    let mut best = None;
    let mut least = f64::INFINITY;
    for (index, (a, at, out)) in ends.iter().enumerate() {
        for (b, other, back) in &ends[index + 1..] {
            let bend = out.dot(*back);
            if (*at - *other).hypot() <= near && bend < least {
                (best, least) = (Some((*a, *b)), bend);
            }
        }
    }
    best
}

/// Makes the strands of two ends one, or closes the one they both belong to.
fn join(strands: &mut Vec<Strand>, a: End, b: End) {
    if a.0 == b.0 {
        let path = &mut strands[a.0].path;
        if let (Some(PathEl::MoveTo(start)), Some(last)) = (
            path.elements().first().copied(),
            path.elements_mut().last_mut(),
        ) {
            end_at(last, start);
        }
        path.close_path();
        return;
    }
    let second = strands[b.0].path.clone();
    // The first has to end where they meet, and the second to begin there.
    let mut joined = match a.1 {
        0 => strands[a.0].path.reverse_subpaths(),
        _ => strands[a.0].path.clone(),
    };
    let second = if b.1 == 0 {
        second
    } else {
        second.reverse_subpaths()
    };
    joined.extend(second.elements().iter().skip(1).copied());
    strands[a.0].path = joined;
    strands.remove(b.0);
}

pub(crate) fn end_at(element: &mut PathEl, end: Point) {
    if let PathEl::LineTo(to) | PathEl::QuadTo(_, to) | PathEl::CurveTo(_, _, to) = element {
        *to = end;
    }
}

/// Whether the stroke of `strand` covers all that a cap at `point` would.
fn covers(strand: &Strand, point: Point, width: f64, near: f64, left: &mut usize) -> bool {
    let half = width / 2.0;
    let work = strand.path.elements().len();
    *left = left.saturating_sub(work / 8);
    let around = ink(&strand.path).map(|ink| ink.inflate(near, near));
    if !around.is_some_and(|around| around.contains(point)) {
        return false;
    }
    // Where it ends without a cap of its own it covers half of that.
    let ends = strand.ends().filter(|_| !strand.is_closed());
    let bare = ends.into_iter().flatten().zip(strand.caps);
    if bare
        .filter(|(_, cap)| !cap)
        .any(|((end, _), _)| (end - point).hypot() <= half + near)
    {
        return false;
    }
    *left = left.saturating_sub(work);
    let distance = |segment: PathSeg| segment.nearest(point, near / 4.0).distance_sq;
    strand
        .path
        .segments()
        .map(distance)
        .any(|d| d <= near * near)
}
