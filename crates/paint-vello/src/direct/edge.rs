//! How far a pixel at the edge of a clip can be from what a layer gives, when each part is cut on
//! its own instead.
//!
//! An edge that covers `a` of a pixel: a layer blends its parts with alphas `p` first and takes
//! `a` of that; cut one by one, each part blends with `a p`. Whatever the colors, a channel
//! differs by at most `(1 - a) + a ∏ (1 - p) - ∏ (1 - a p)`, which is 0 for a single part and only
//! grows with every `p` and every part. So the largest alphas that all parts near a pixel can
//! have there bound it.
use crate::cull::Shape;
use vello_common::kurbo::Rect;

/// What drawing one more translucent part over a pixel may round away, in 255ths: in a layer or
/// without one, but not the same.
pub(crate) const ROUNDING: f64 = 1.0;

/// Something drawn in one go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    /// Everything it covers, scene px.
    pub area: Rect,
    pub alpha: f64,
    /// A blurred box: the box and the standard deviation. A solid part has its area and 0.
    pub core: Rect,
    pub sigma: f64,
    /// How far it may already be from the layered drawing, in 255ths.
    pub error: f64,
}

impl Part {
    pub fn solid(area: Rect, alpha: f64) -> Self {
        Self {
            area,
            alpha,
            core: area,
            sigma: 0.0,
            error: 0.0,
        }
    }

    /// What a clip to `bounds` leaves of it.
    pub fn within(self, bounds: Rect) -> Option<Self> {
        let area = self.area.intersect(bounds);
        (!is_empty(area)).then_some(Self { area, ..self })
    }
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
    error: f64,
}

/// The largest error at the edge of `shape`, in 255ths. `pixel` is the side of a device pixel in
/// scene px, with some room for what the renderer flattens and rounds.
pub(crate) fn error(shape: &Shape, parts: &[Part], pixel: f64) -> f64 {
    let bounds = shape.bounds();
    let round = shape.radius();
    let near: Vec<&Part> = parts
        .iter()
        .filter(|part| !shape.holds(part.area.inflate(pixel, pixel)))
        .collect();
    let mut most = 0.0_f64;
    // The straight stretches: across the edge everything within a pixel shares one.
    let (left, right) = (bounds.x0, bounds.x1);
    let (top, bottom) = (bounds.y0, bounds.y1);
    let stretch = |side: Rect, distance: &dyn Fn(Rect) -> f64| {
        let zone = side.inflate(pixel, pixel);
        let mut here: Vec<Here> = near
            .iter()
            .filter(|part| !is_empty(part.area.intersect(zone)))
            .map(|part| see(part, shape, zone, distance(part.core), pixel))
            .collect();
        stacked(&mut here, pixel)
    };
    let (x0, x1) = (left + round, right - round);
    let (y0, y1) = (top + round, bottom - round);
    most = most.max(stretch(Rect::new(left, y0, left, y1), &|c| c.x0 - left));
    most = most.max(stretch(Rect::new(right, y0, right, y1), &|c| right - c.x1));
    most = most.max(stretch(Rect::new(x0, top, x1, top), &|c| c.y0 - top));
    most = most.max(stretch(Rect::new(x0, bottom, x1, bottom), &|c| {
        bottom - c.y1
    }));
    if round > 0.0 {
        for (x, y) in [(left, top), (right, top), (right, bottom), (left, bottom)] {
            let (cx, cy) = (
                if x == left { x0 } else { x1 },
                if y == top { y0 } else { y1 },
            );
            let zone = Rect::new(x, y, cx, cy).abs();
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
            most = most.max(stretch(zone, &distance));
        }
    }
    most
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
        error: part.error,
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
fn stacked(parts: &mut [Here], pixel: f64) -> f64 {
    let mut most = 0.0_f64;
    each_stack(
        parts,
        |part| part.area.inflate(pixel / 2.0, pixel / 2.0),
        |stack| most = most.max(blend(stack)),
    );
    most
}

/// Calls `f` with sets of `parts` such that whatever shares a point is within one of them.
pub(super) fn each_stack<T: Copy>(
    parts: &mut [T],
    area: impl Fn(&T) -> Rect,
    mut f: impl FnMut(&[T]),
) {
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
            stack.retain(|other| area(other).y1 > at);
            stack.push(*part);
            f(&stack);
        }
    }
}

/// The error of `parts` that all reach one pixel.
fn blend(parts: &[Here]) -> f64 {
    // Blurs are never further off than that in one place. Each part rounds: the edge makes all of
    // them translucent.
    let blurs = parts.iter().map(|part| part.error).sum::<f64>();
    let own = blurs.min(super::blur::MOST) + ROUNDING * parts.len() as f64;
    if parts.len() < 2 {
        return own;
    }
    // Parts next to each other share the pixel: together they cover it once at most.
    let mut rows: Vec<Vec<Here>> = Vec::new();
    for part in parts {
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
        return f64::INFINITY;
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
    own + 255.0 * most
}

/// How many of `parts` that let something through lie over each other at most, or more than that.
pub(crate) fn translucent(parts: &[Part]) -> usize {
    /// Beyond this many it is not worth finding out.
    const MOST: usize = 2000;
    let mut parts: Vec<Rect> = parts
        .iter()
        .filter(|part| part.alpha < 1.0 || part.sigma > 0.0)
        .map(|part| part.area)
        .collect();
    if parts.len() > MOST {
        return parts.len();
    }
    let mut most = 0;
    each_stack(
        &mut parts,
        |area| *area,
        |stack| most = most.max(stack.len()),
    );
    most
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(alpha: f64, inside: bool) -> Here {
        Here {
            area: Rect::new(0.0, 0.0, 10.0, 10.0),
            alpha,
            inside,
            error: 0.0,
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
            let bound = blend(&parts);
            let exact = bound - ROUNDING * f64::from(count as u32);
            assert!(exact >= tried(&alphas) - 0.3, "{count}: {bound}");
            assert!(count == 1 || bound > last, "{count}");
            last = bound;
        }
        // One part is cut exactly, two opaque ones are not, less so when they end at the edge.
        assert_eq!(blend(&[here(1.0, false)]), ROUNDING);
        let crossing = blend(&[here(1.0, false); 2]) - 2.0 * ROUNDING;
        let touching = blend(&[here(1.0, true); 2]) - 2.0 * ROUNDING;
        assert!((crossing - 63.75).abs() < 0.1, "{crossing}");
        assert!((26.0..27.5).contains(&touching), "{touching}");
    }

    #[test]
    fn parts_side_by_side_share_a_pixel() {
        let mut next = here(1.0, true);
        next.area = Rect::new(0.0, 10.0, 10.0, 20.0);
        let seam = blend(&[here(1.0, true), next]) - 2.0 * ROUNDING;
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
        let part = |area| Part::solid(area, 0.5);
        assert_eq!(translucent(&boxes.map(part)), 3);
        assert_eq!(translucent(&boxes.map(|area| Part::solid(area, 1.0))), 0);
    }
}
