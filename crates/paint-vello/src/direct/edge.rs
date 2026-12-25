//! How far a pixel at the edge of a clip can be from what a layer gives, when each part is cut on
//! its own instead.
//!
//! An edge that covers `a` of a pixel: a layer blends its parts with alphas `p` first and takes
//! `a` of that; cut one by one, each part blends with `a p`. Whatever the colors, a channel
//! differs by at most `(1 - a) + a ∏ (1 - p) - ∏ (1 - a p)`, which is 0 for a single part and only
//! grows with every `p` and every part. So the largest alphas that all parts near a pixel can
//! have there bound it.
use super::blur;
use crate::cull::Shape;
use vello_common::kurbo::Rect;

/// Something drawn in one go. Errors are in 255ths.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    /// Everything it covers, scene px.
    pub area: Rect,
    pub alpha: f64,
    /// A blurred box: the box and the standard deviation. A solid part has its area and 0.
    pub core: Rect,
    pub sigma: f64,
    /// How far a computed blur is off.
    pub blur: f64,
    /// How far the clips and layers in it are off already.
    pub error: f64,
    /// What rounding a pixel to 8 bits after it takes: [`rounding`].
    pub steps: f64,
    /// An opaque box leaves nothing to round but along its edges, up to this far inside.
    pub rim: Option<f64>,
    /// The outermost clip around it that has no layer.
    pub clip: Option<usize>,
}

impl Part {
    pub fn solid(area: Rect, alpha: f64) -> Self {
        Self {
            area,
            alpha,
            core: area,
            sigma: 0.0,
            blur: 0.0,
            error: 0.0,
            steps: rounding(alpha),
            rim: None,
            clip: None,
        }
    }

    /// It may be fainter in places than its alpha says.
    pub fn uneven(self) -> Self {
        Self {
            steps: UNEVEN,
            ..self
        }
    }

    /// A box with corners of `radius`.
    pub fn filled(area: Rect, radius: f64, alpha: f64) -> Self {
        Self {
            rim: (alpha >= 1.0).then_some(rim(radius)),
            ..Self::solid(area, alpha)
        }
    }

    /// Nothing visible: what clip `clip` without a layer adds to the errors over `area`.
    fn mark(area: Rect, clip: usize, steps: f64, error: f64) -> Self {
        Self {
            steps,
            error,
            clip: Some(clip),
            ..Self::solid(area, 0.0)
        }
    }

    /// What clip `clip` of `shape` leaves of it without a layer.
    pub fn cut(self, shape: &Shape, clip: usize) -> Option<Self> {
        let area = self.area.intersect(shape.bounds());
        (!is_empty(area)).then_some(Self {
            area,
            rim: self.rim.map(|own| own.max(rim(shape.radius()))),
            clip: Some(clip),
            ..self
        })
    }

    /// Whether it may look unlike the same part in the layered drawing.
    fn differs(&self) -> bool {
        self.clip.is_some() || self.error > 0.0 || self.blur > 0.0
    }
}

/// What a part of `alpha` rounds away: up to half a step without a layer, and up to a whole one in
/// a layer, where color and alpha round on their own.
///
/// Many faint parts do so in the same direction, and all of it adds up. Stronger ones change the
/// pixel by more than a step, so that they round up as often as down. What is counted for them, and
/// for parts whose strength changes from pixel to pixel ([`UNEVEN`]), is an estimate, which the
/// random designs of `direct_random_tests` have to confirm.
fn rounding(alpha: f64) -> f64 {
    const FAINT: f64 = 0.25;
    if alpha < FAINT {
        1.5
    } else {
        0.5
    }
}

/// [`rounding`] of a part that is faint in places.
const UNEVEN: f64 = 1.0;

/// How far from the straight edges of a box its round corners reach inside.
fn rim(radius: f64) -> f64 {
    0.3 * radius
}

/// The sides of `area`, `outside` and `inside` wide, without overlaps.
fn sides(area: Rect, outside: f64, inside: f64) -> [Rect; 4] {
    let all = area.inflate(outside, outside);
    let inside = inside.min(area.width() / 2.0).min(area.height() / 2.0);
    let hole = area.inflate(-inside, -inside);
    [
        Rect::new(all.x0, all.y0, all.x1, hole.y0),
        Rect::new(all.x0, hole.y1, all.x1, all.y1),
        Rect::new(all.x0, hole.y0, hole.x0, hole.y1),
        Rect::new(hole.x1, hole.y0, all.x1, hole.y1),
    ]
}

/// What clip `clip` of `shape` with `edge` adds to the errors when it has no layer.
pub(crate) fn marks(shape: &Shape, clip: usize, edge: &Edge) -> impl Iterator<Item = Part> {
    /// The layer that is not there rounds once more.
    const LAYER: f64 = 0.5;
    let mixes = edge.mixes.iter().filter(|(_, mix)| *mix > 0.0);
    let mixes: Vec<Part> = mixes
        .map(|&(area, mix)| Part::mark(area, clip, 0.0, mix))
        .collect();
    std::iter::once(Part::mark(shape.bounds(), clip, LAYER, 0.0)).chain(mixes)
}

pub(crate) fn is_empty(r: Rect) -> bool {
    r.width() <= 0.0 || r.height() <= 0.0
}

/// A part as the pixels of one stretch of the edge see it.
#[derive(Clone, Copy)]
struct Here {
    area: Rect,
    /// Its largest alpha there.
    alpha: f64,
    /// It lies in the clip, so it covers no more of a pixel than the clip does.
    inside: bool,
    blur: f64,
    /// Its other errors, with what it rounds.
    error: f64,
}

/// The errors at the edge of a clip.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edge {
    /// The largest.
    pub total: f64,
    /// What the blending of the parts has in it, for each stretch of the edge.
    mixes: Vec<(Rect, f64)>,
}

/// The errors at the edge of `shape` when it cuts `parts` one by one. `pixel` is the side of a device pixel in
/// scene px, with some room for what the renderer flattens and rounds.
pub(crate) fn error(shape: &Shape, parts: &[Part], pixel: f64) -> Edge {
    let bounds = shape.bounds();
    let round = shape.radius();
    let near: Vec<&Part> = parts
        .iter()
        .filter(|part| !shape.holds(part.area.inflate(pixel, pixel)))
        .collect();
    let mut edge = Edge::default();
    let mut stretch = |side: Rect, distance: &dyn Fn(Rect) -> f64| {
        // Across the edge everything within a pixel shares one.
        let zone = side.inflate(pixel, pixel);
        let mut here: Vec<Here> = near
            .iter()
            .filter(|part| !is_empty(part.area.intersect(zone)))
            .map(|part| see(part, shape, zone, distance(part.core), pixel))
            .collect();
        let (total, mix) = stacked(&mut here, pixel);
        edge.total = edge.total.max(total);
        edge.mixes.push((zone, mix));
    };
    let Rect { x0, y0, x1, y1 } = bounds;
    let straight = bounds.inflate(-round, -round);
    let (rows, columns) = ((straight.y0, straight.y1), (straight.x0, straight.x1));
    // Without corners the upper and lower side have them, so that no two stretches overlap.
    let inset = if round > 0.0 { 0.0 } else { 2.0 * pixel };
    let (low, high) = (rows.0 + inset, (rows.1 - inset).max(rows.0 + inset));
    stretch(Rect::new(x0, low, x0, high), &|c| c.x0 - x0);
    stretch(Rect::new(x1, low, x1, high), &|c| x1 - c.x1);
    stretch(Rect::new(columns.0, y0, columns.1, y0), &|c| c.y0 - y0);
    stretch(Rect::new(columns.0, y1, columns.1, y1), &|c| y1 - c.y1);
    if round > 0.0 {
        for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
            let (cx, cy) = (
                if x == x0 { columns.0 } else { columns.1 },
                if y == y0 { rows.0 } else { rows.1 },
            );
            // How far a box stays inside this corner's arc.
            let distance = |c: Rect| {
                let far = |low: f64, high: f64, center: f64, edge: f64| {
                    if edge < center {
                        center - low
                    } else {
                        high - center
                    }
                };
                let (dx, dy) = (far(c.x0, c.x1, cx, x), far(c.y0, c.y1, cy, y));
                if dx > 0.0 && dy > 0.0 {
                    round - dx.hypot(dy)
                } else {
                    round - dx.max(dy)
                }
            };
            stretch(Rect::new(x, y, cx, cy).abs(), &distance);
        }
    }
    edge
}

fn see(part: &Part, shape: &Shape, zone: Rect, distance: f64, pixel: f64) -> Here {
    let alpha = if part.sigma > 0.0 {
        part.alpha * left_of_blur(distance - pixel, part.sigma)
    } else {
        part.alpha
    };
    Here {
        area: part.area.intersect(zone),
        alpha,
        inside: shape.holds(part.area),
        blur: part.blur,
        error: part.error + part.steps,
    }
}

/// What a Gaussian leaves of a box's edge `distance` outside of it, or inside when negative.
fn left_of_blur(distance: f64, sigma: f64) -> f64 {
    // The tail of the normal distribution: within 6 %.
    let x = distance.abs() / sigma;
    let outside = 0.5 * (-0.717 * x - 0.416 * x * x).exp();
    if distance < 0.0 {
        1.0 - outside / 1.06
    } else {
        outside * 1.06
    }
}

/// The largest error of any parts that share a pixel.
/// In all, and of that by blending.
fn stacked(parts: &mut [Here], pixel: f64) -> (f64, f64) {
    let mut most = (0.0_f64, 0.0_f64);
    each_stack(
        parts,
        |part| part.area.inflate(pixel / 2.0, pixel / 2.0),
        |stack| {
            let (total, mix) = blend(stack);
            most = (most.0.max(total), most.1.max(mix));
        },
    );
    most
}

/// Calls `f` with sets of `parts` such that whatever shares a point is within one of them: not
/// with every subset, so `f` has to look for something that only grows with more parts.
pub(super) fn each_stack<T: Copy>(parts: &mut [T], area: impl Fn(&T) -> Rect, f: impl FnMut(&[T])) {
    // Along the side on which fewer of them are next to each other: rows of a list are not
    // compared with all the others.
    let (mut all, mut widths, mut heights) = (None::<Rect>, 0.0, 0.0);
    for part in parts.iter() {
        let area = area(part);
        all = Some(all.map_or(area, |all| all.union(area)));
        (widths, heights) = (widths + area.width(), heights + area.height());
    }
    let Some(all) = all else { return };
    if widths * all.height() <= heights * all.width() {
        sweep(parts, area, f);
    } else {
        let turned = |part: &T| {
            let r = area(part);
            Rect::new(r.y0, r.x0, r.y1, r.x1)
        };
        sweep(parts, turned, f);
    }
}

fn sweep<T: Copy>(parts: &mut [T], area: impl Fn(&T) -> Rect, mut f: impl FnMut(&[T])) {
    parts.sort_by(|a, b| area(a).x0.total_cmp(&area(b).x0));
    let (mut open, mut column, mut stack) = (Vec::<T>::new(), Vec::<T>::new(), Vec::<T>::new());
    for part in parts.iter() {
        let from = area(part);
        open.retain(|other| area(other).x1 > from.x0);
        open.push(*part);
        // All of them reach `from.x0`; those next to this part in the other direction matter.
        column.clear();
        column.extend(open.iter().filter(|other| {
            let other = area(other);
            other.y1 > from.y0 && other.y0 < from.y1
        }));
        column.sort_by(|a, b| area(a).y0.total_cmp(&area(b).y0));
        stack.clear();
        for part in &column {
            let at = area(part).y0;
            // One that only grows is part of a later one.
            if stack.iter().any(|other| area(other).y1 <= at) {
                f(&stack);
                stack.retain(|other| area(other).y1 > at);
            }
            stack.push(*part);
        }
        // A part without a size is not even next to itself.
        if !stack.is_empty() {
            f(&stack);
        }
    }
}

/// The error of `parts` that all reach one pixel, and what blending has in it.
fn blend(parts: &[Here]) -> (f64, f64) {
    // Blurs are never further off than that in one place.
    let blurs = parts.iter().map(|part| part.blur).sum::<f64>();
    let own = blurs.min(blur::MOST) + parts.iter().map(|part| part.error).sum::<f64>();
    let visible = parts.iter().filter(|part| part.alpha > 0.0);
    if visible.clone().count() < 2 {
        return (own, 0.0);
    }
    // Parts next to each other share the pixel: together they cover it once at most.
    let mut rows: Vec<Vec<Here>> = Vec::new();
    for part in visible {
        let beside = |row: &&mut Vec<Here>| {
            row.iter().all(|other| {
                let both = part.area.intersect(other.area);
                both.width() <= 1e-6 || both.height() <= 1e-6
            })
        };
        match rows.iter_mut().find(beside) {
            Some(row) => row.push(*part),
            None => rows.push(vec![*part]),
        }
    }
    let split: Vec<usize> = (0..rows.len()).filter(|&r| rows[r].len() > 1).collect();
    if split.len() > 5 {
        return (f64::INFINITY, f64::INFINITY);
    }
    let mut most = 0.0_f64;
    // Each such row is worst when one of it has the pixel, or when all have as much of it.
    for choice in 0..1_u32 << split.len() {
        for step in 1..16 {
            let a = f64::from(step) / 16.0;
            let (mut layered, mut single) = (1.0, 1.0);
            for (r, row) in rows.iter().enumerate() {
                let alpha = |part: &Here| part.alpha * if part.inside { a } else { 1.0 };
                let shared = split.iter().position(|&s| s == r);
                if shared.is_some_and(|bit| choice >> bit & 1 == 1) {
                    for part in row {
                        let p = alpha(part) / row.len() as f64;
                        layered *= 1.0 - p;
                        single *= 1.0 - a * p;
                    }
                } else {
                    let p = row.iter().map(alpha).fold(0.0, f64::max);
                    layered *= 1.0 - p;
                    single *= 1.0 - a * p;
                }
            }
            most = most.max(1.0 - a + a * layered - single);
        }
    }
    let mix = 255.0 * most;
    (own + mix, mix)
}

/// The largest error of any of `parts` besides the edge of the clip around them: `f` gets it for
/// each set that may share a pixel, with the clips they are in.
fn each_error(parts: &[Part], pixel: f64, mut f: impl FnMut(f64, &[Spot])) {
    /// Beyond this many it is not worth finding out.
    const MOST: usize = 4000;
    let half = pixel / 2.0;
    let mut spots = Vec::with_capacity(parts.len());
    for part in parts {
        let spot = Spot {
            area: part.area,
            blur: part.blur,
            error: part.error + part.steps,
            clip: part.clip,
        };
        match part.rim {
            Some(rim) => {
                let sides = sides(part.area, half, rim + half);
                spots.extend(sides.map(|area| Spot { area, ..spot }));
            }
            None => spots.push(spot),
        }
    }
    if spots.len() > MOST {
        return f(f64::INFINITY, &spots);
    }
    let area = |spot: &Spot| spot.area;
    each_stack(&mut spots, area, |stack| {
        let blurs = stack.iter().map(|spot| spot.blur).sum::<f64>();
        let rest = stack.iter().map(|spot| spot.error).sum::<f64>();
        f(blurs.min(blur::MOST) + rest, stack);
    });
}

/// A part, or a side of one, where it rounds.
#[derive(Clone, Copy)]
struct Spot {
    area: Rect,
    blur: f64,
    error: f64,
    clip: Option<usize>,
}

/// The largest error of `parts` without that at the edge of a clip around them.
pub(crate) fn anywhere(parts: &[Part], pixel: f64) -> f64 {
    let mut most = 0.0_f64;
    each_error(parts, pixel, |error, _| most = most.max(error));
    most
}

/// How far `parts` in a layer, or on the board, are from the layered drawing, and the clips that
/// have to keep their layers so that it is no more than `limit`. Within one clip it is no more.
pub(crate) fn overlapping(parts: &[Part], pixel: f64, limit: f64) -> (f64, Vec<usize>) {
    let differ: Vec<Part> = parts.iter().filter(|p| p.differs()).copied().collect();
    let (mut most, mut clips) = (0.0_f64, Vec::new());
    each_error(&differ, pixel, |error, stack| {
        let first = stack[0].clip;
        if first.is_some() && stack.iter().all(|spot| spot.clip == first) {
            most = most.max(error.min(limit));
            return;
        }
        if error > limit {
            clips.extend(stack.iter().filter_map(|spot| spot.clip));
        }
        most = most.max(error);
    });
    clips.sort_unstable();
    clips.dedup();
    (most, clips)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(alpha: f64, inside: bool) -> Here {
        Here {
            area: Rect::new(0.0, 0.0, 10.0, 10.0),
            alpha,
            inside,
            blur: 0.0,
            error: 1.0,
        }
    }

    /// Both ways to draw `parts` over a black pixel, white, for every coverage of the edge.
    fn tried(alphas: &[(f64, bool)]) -> f64 {
        let mut most = 0.0_f64;
        for step in 0..=200 {
            let a = f64::from(step) / 200.0;
            // All colors at an end of the range: what shows of the ground is what differs.
            let p = |&(alpha, inside): &(f64, bool)| alpha * if inside { a } else { 1.0 };
            let layered: f64 = alphas.iter().map(|part| 1.0 - p(part)).product();
            let single: f64 = alphas.iter().map(|part| 1.0 - a * p(part)).product();
            most = most.max((1.0 - a + a * layered - single).abs());
        }
        255.0 * most
    }

    #[test]
    fn the_bound_holds_for_every_coverage_and_grows_with_every_part() {
        let mut last = 0.0;
        for count in 1..9 {
            let alphas = vec![(0.3, false); count];
            let parts = vec![here(0.3, false); count];
            let (total, mix) = blend(&parts);
            assert!(mix >= tried(&alphas) - 0.3, "{count}: {mix}");
            assert!(
                (total - mix - count as f64).abs() < 1e-9,
                "{count}: {total}"
            );
            assert!(count == 1 || mix > last, "{count}");
            last = mix;
        }
        // One part is cut exactly, two opaque ones are not, less so when they end at the edge.
        assert_eq!(blend(&[here(1.0, false)]).1, 0.0);
        let crossing = blend(&[here(1.0, false); 2]).1;
        let touching = blend(&[here(1.0, true); 2]).1;
        assert!((crossing - 63.75).abs() < 0.1, "{crossing}");
        assert!((26.0..27.5).contains(&touching), "{touching}");
    }

    #[test]
    fn parts_side_by_side_share_a_pixel() {
        let mut next = here(1.0, true);
        next.area = Rect::new(0.0, 10.0, 10.0, 20.0);
        let seam = blend(&[here(1.0, true), next]).1;
        assert!(seam > 5.0 && seam < 7.0, "{seam}");
    }

    #[test]
    fn every_overlap_is_found() {
        let boxes = [
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(5.0, 5.0, 15.0, 15.0),
            Rect::new(8.0, 0.0, 20.0, 7.0),
            Rect::new(30.0, 0.0, 40.0, 10.0),
        ];
        let part = |area| Part::solid(area, 0.1);
        assert_eq!(anywhere(&boxes.map(part), 0.5), 4.5);
        // The same turned, which is swept the other way.
        let turned = boxes.map(|r| part(Rect::new(r.y0, 5.0 * r.x0, r.y1, 5.0 * r.x1)));
        assert_eq!(anywhere(&turned, 0.5), 4.5);
        // Opaque ones round where their edges meet.
        let opaque = |area| Part::filled(area, 0.0, 1.0);
        assert_eq!(anywhere(&boxes.map(opaque), 0.5), 1.0);
        assert_eq!(anywhere(&[opaque(boxes[0]); 5], 0.5), 2.5);
    }

    #[test]
    fn parts_without_a_size_are_nothing() {
        let flat = Part::solid(Rect::new(0.0, 5.0, 10.0, 5.0), 0.5);
        let odd = Part::solid(Rect::new(f64::NAN, 0.0, 10.0, f64::NAN), 0.5);
        let shape = Shape::sharp(Rect::new(0.0, 0.0, 10.0, 10.0));
        for parts in [vec![], vec![flat], vec![odd], vec![flat, odd, flat]] {
            assert!(anywhere(&parts, 0.5) <= 3.0);
            assert!(overlapping(&parts, 0.5, 8.0).1.is_empty());
            assert!(error(&shape, &parts, 0.5).total <= 3.0);
        }
    }

    #[test]
    fn clips_that_overlap_add_up() {
        let boxes = [0.0, 4.0].map(|x| Rect::new(x, 0.0, x + 10.0, 10.0));
        let top = |area: Rect| Edge {
            total: 5.0,
            mixes: vec![(Rect { y1: 1.0, ..area }, 5.0)],
        };
        let marks = |i: usize| marks(&Shape::sharp(boxes[i]), i, &top(boxes[i]));
        let mut parts: Vec<Part> = marks(0).collect();
        assert_eq!(overlapping(&parts, 0.5, 8.0), (5.5, vec![]));
        parts.extend(marks(1));
        assert_eq!(overlapping(&parts, 0.5, 8.0), (11.0, vec![0, 1]));
    }
}
