//! How far a pixel at the edge of a clip can be from what a layer gives, when each part is cut on
//! its own instead.
//!
//! An edge that covers `a` of a pixel: a layer blends its parts with alphas `p` first and takes
//! `a` of that; cut one by one, each part blends with `a p`. Whatever the colors, a channel
//! differs by at most `(1 - a) + a ∏ (1 - p) - ∏ (1 - a p)`, which is 0 for a single part and only
//! grows with every `p` and every part. So the largest alphas that all parts near a pixel can
//! have there bound it.
use super::blur;
use super::part::{is_empty, sides, Part};
use super::sweep::{each_stack, GaveUp, Work};
use crate::cull::Shape;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::ControlFlow;
use vello_common::kurbo::Rect;

/// How far a pixel may be from the layered drawing in all, in 255ths: the project's pixel
/// comparisons count those that are further.
pub(crate) const MOST: f64 = 8.0;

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
    /// What the blending of the parts has in it, for each stretch of the edge. They do not overlap.
    mixes: Vec<(Rect, f64)>,
}

/// The errors at the edge of `shape` when it cuts `parts` one by one; `None` when they may be more
/// than [`MOST`]. `pixel` is the side of a device pixel in scene px, with some room for what the
/// renderer flattens and rounds.
pub(crate) fn error(
    shape: &Shape,
    parts: &[Part],
    pixel: f64,
    work: &mut Work,
) -> Result<Option<Edge>, GaveUp> {
    let bounds = shape.bounds();
    let round = shape.radius();
    work.spend(4 * parts.len())?;
    let near: Vec<&Part> = parts
        .iter()
        .filter(|part| !shape.holds(part.area.inflate(pixel, pixel)))
        .collect();
    let mut edge = Edge::default();
    // Whatever shares a pixel with the edge along `side` is in `side` and a pixel around it, all of
    // it: the areas looked at overlap. What is found is noted for `own` part of it.
    let mut stretch = |side: Rect, own: Rect, distance: &dyn Fn(Rect) -> f64| {
        let zone = side.inflate(pixel, pixel);
        work.spend(4 * near.len())?;
        let mut here: Vec<Here> = near
            .iter()
            .filter(|part| !is_empty(part.area.intersect(zone)))
            .map(|part| see(part, shape, zone, distance(part.core), pixel))
            .collect();
        let mix = stacked(&mut here, pixel, work)?;
        edge.mixes.push((own, mix.unwrap_or(f64::INFINITY)));
        Ok(mix.is_some())
    };
    let Rect { x0, y0, x1, y1 } = bounds;
    let straight = bounds.inflate(-round, -round);
    let (rows, columns) = ((straight.y0, straight.y1), (straight.x0, straight.x1));
    let around = |side: Rect| side.inflate(pixel, pixel);
    // Without round corners the upper and the lower side have the corners.
    let inset = if round > 0.0 { 0.0 } else { 2.0 * pixel };
    let (low, high) = (rows.0 + inset, (rows.1 - inset).max(rows.0 + inset));
    let upright = |x: f64| {
        (
            Rect::new(x, rows.0, x, rows.1),
            around(Rect::new(x, low, x, high)),
        )
    };
    let level = |y: f64| Rect::new(columns.0, y, columns.1, y);
    let ((left, left_own), (right, right_own)) = (upright(x0), upright(x1));
    let fits = stretch(left, left_own, &|c| c.x0 - x0)?
        && stretch(right, right_own, &|c| x1 - c.x1)?
        && stretch(level(y0), around(level(y0)), &|c| c.y0 - y0)?
        && stretch(level(y1), around(level(y1)), &|c| y1 - c.y1)?;
    if !fits {
        return Ok(None);
    }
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
            let corner = Rect::new(x, y, cx, cy).abs();
            if !stretch(corner, around(corner), &distance)? {
                return Ok(None);
            }
        }
    }
    Ok(Some(edge))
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

/// The largest error by blending of any parts that share a pixel; `None` when all their errors may
/// be more than [`MOST`].
fn stacked(parts: &mut [Here], pixel: f64, work: &mut Work) -> Result<Option<f64>, GaveUp> {
    let mut most = Some(0.0_f64);
    let near = |part: &Here| part.area.inflate(pixel / 2.0, pixel / 2.0);
    each_stack(
        parts,
        near,
        |_| true,
        work,
        |stack, work| {
            // What `blend` does with up to 2 ⋅ MOST of them.
            work.spend(200 + 60 * stack.len())?;
            let (total, mix) = blend(stack);
            most = most.filter(|_| total <= MOST).map(|most| most.max(mix));
            Ok(match most {
                Some(_) => ControlFlow::Continue(()),
                None => ControlFlow::Break(()),
            })
        },
    )?;
    Ok(most)
}

/// The error of `parts` that all reach one pixel, and what blending has in it.
fn blend(parts: &[Here]) -> (f64, f64) {
    // How far off a blur may be is not for the clip to decide.
    let blurs = parts.iter().map(|part| part.blur).sum::<f64>();
    let own = blurs.min(blur::MOST) + parts.iter().map(|part| part.error).sum::<f64>();
    let visible = parts.iter().filter(|part| part.alpha > 0.0);
    // Each of them rounds by half a step at least, so there are few when this is not reached.
    if own > MOST || visible.clone().count() < 2 {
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

/// A part, or a side of one, where it rounds.
#[derive(Clone, Copy)]
struct Spot {
    area: Rect,
    blur: f64,
    error: f64,
    clip: Option<usize>,
}

impl Spot {
    /// Of all of a set that may share a pixel.
    fn sum(stack: &[Self]) -> f64 {
        let blurs = stack.iter().map(|spot| spot.blur).sum::<f64>();
        blurs.min(blur::MOST) + stack.iter().map(|spot| spot.error).sum::<f64>()
    }
}

/// Where `parts` round or are off, besides the edge of the clip around them.
fn spots<'a>(parts: impl Iterator<Item = &'a Part>, pixel: f64) -> Vec<Spot> {
    let half = pixel / 2.0;
    let mut spots = Vec::new();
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
    spots
}

/// Whether `parts` are no further off than [`MOST`], besides the edge of a clip around them.
pub(crate) fn fits(parts: &[Part], pixel: f64, work: &mut Work) -> Result<bool, GaveUp> {
    work.spend(4 * parts.len())?;
    let mut fits = true;
    each_stack(
        &mut spots(parts.iter(), pixel),
        |spot| spot.area,
        |_| true,
        work,
        |stack, _| {
            fits = Spot::sum(stack) <= MOST;
            Ok(match fits {
                true => ControlFlow::Continue(()),
                false => ControlFlow::Break(()),
            })
        },
    )?;
    Ok(fits)
}

/// What the deepest of `parts` that share a pixel round away together, or more than [`MOST`].
pub(crate) fn deepest(parts: &[Part], pixel: f64, work: &mut Work) -> f64 {
    let mut most = 0.0_f64;
    let done = each_stack(
        &mut spots(parts.iter(), pixel),
        |spot| spot.area,
        |_| true,
        work,
        |stack, _| {
            most = most.max(Spot::sum(stack));
            Ok(match most <= MOST {
                true => ControlFlow::Continue(()),
                false => ControlFlow::Break(()),
            })
        },
    );
    done.map_or(f64::INFINITY, |()| most)
}

/// How far `parts` in a layer, or on the board, are from the layered drawing, and the clips that
/// have to keep their layers so that it is no more than [`MOST`]. Within one clip it is no more.
pub(crate) fn overlapping(parts: &[Part], pixel: f64, work: &mut Work) -> (f64, BTreeSet<usize>) {
    let differ = || parts.iter().filter(|part| part.differs());
    let clips = RefCell::new(BTreeSet::new());
    // With its layer a clip has other errors: they are found out in the next walk.
    let alive = |spot: &Spot| {
        let clips = clips.borrow();
        clips.is_empty() || !spot.clip.is_some_and(|clip| clips.contains(&clip))
    };
    let mut most = 0.0_f64;
    let done = work.spend(4 * parts.len()).and_then(|()| {
        each_stack(
            &mut spots(differ(), pixel),
            |spot| spot.area,
            alive,
            work,
            |stack, _| {
                let error = Spot::sum(stack);
                let first = stack[0].clip;
                if first.is_some() && stack.iter().all(|spot| spot.clip == first) {
                    most = most.max(error.min(MOST));
                } else {
                    if error > MOST {
                        let all = stack.iter().filter_map(|spot| spot.clip);
                        clips.borrow_mut().extend(all);
                    }
                    most = most.max(error);
                }
                Ok(ControlFlow::Continue(()))
            },
        )
    });
    let mut clips = clips.into_inner();
    if done == Err(GaveUp) {
        clips.extend(differ().filter_map(|part| part.clip));
        most = f64::INFINITY;
    }
    (most, clips)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> Work {
        let mut work = Work::new();
        work.ask();
        work
    }

    fn how_far(parts: &[Part], pixel: f64) -> (f64, Vec<usize>) {
        let (error, clips) = overlapping(parts, pixel, &mut asked());
        (error, clips.into_iter().collect())
    }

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
        let most = |parts: &[Part]| {
            let mut most = 0.0_f64;
            let on = |stack: &[Spot], _: &mut Work| {
                most = most.max(Spot::sum(stack));
                Ok(ControlFlow::Continue(()))
            };
            let mut spots = spots(parts.iter(), 0.5);
            each_stack(&mut spots, |spot| spot.area, |_| true, &mut asked(), on).unwrap();
            most
        };
        let part = |area| Part::solid(area, 0.1);
        assert_eq!(most(&boxes.map(part)), 4.5);
        // The same turned, which is swept the other way.
        let turned = boxes.map(|r| part(Rect::new(r.y0, 5.0 * r.x0, r.y1, 5.0 * r.x1)));
        assert_eq!(most(&turned), 4.5);
        // Opaque ones round where their edges meet.
        let opaque = |area| Part::filled(area, 0.0, 1.0);
        assert_eq!(most(&boxes.map(opaque)), 1.0);
        assert_eq!(most(&[opaque(boxes[0]); 5]), 2.5);
        // Six faint ones are too many, five are not.
        for (count, enough) in [(5, true), (6, false)] {
            let parts = vec![part(boxes[0]); count];
            assert_eq!(fits(&parts, 0.5, &mut asked()), Ok(enough), "{count}");
        }
    }

    #[test]
    fn parts_without_a_size_are_nothing() {
        let flat = Part::solid(Rect::new(0.0, 5.0, 10.0, 5.0), 0.5);
        let odd = Part::solid(Rect::new(f64::NAN, 0.0, 10.0, f64::NAN), 0.5);
        let shape = Shape::sharp(Rect::new(0.0, 0.0, 10.0, 10.0));
        for parts in [vec![], vec![flat], vec![odd], vec![flat, odd, flat]] {
            assert_eq!(fits(&parts, 0.5, &mut asked()), Ok(true));
            assert!(how_far(&parts, 0.5).1.is_empty());
            let edge = error(&shape, &parts, 0.5, &mut asked()).unwrap();
            assert!(edge.is_some());
        }
    }

    /// Two boxes meet a little below the top of the clip, whose left edge cuts both: wherever that
    /// is, they share a pixel of the edge.
    #[test]
    fn boxes_that_meet_near_a_corner_are_seen_together() {
        for radius in [0.0, 6.0] {
            let shape = Shape::round(Rect::new(10.5, 10.25, 90.0, 90.0), radius);
            for step in 0..80 {
                let y = 10.0 + 0.125 * f64::from(step);
                let upper = Part::filled(Rect::new(0.0, 0.0, 40.0, y), 0.0, 1.0);
                let lower = Part::filled(Rect::new(0.0, y, 40.0, 60.0), 0.0, 1.0);
                // Those that are not even near the edge do not count.
                if y < 10.5 {
                    continue;
                }
                let edge = error(&shape, &[upper, lower], 1.25, &mut asked()).unwrap();
                assert!(edge.is_none(), "radius {radius}, meeting at {y}");
            }
        }
    }

    #[test]
    fn clips_that_overlap_add_up() {
        let boxes = [0.0, 4.0].map(|x| Rect::new(x, 0.0, x + 10.0, 10.0));
        let top = |area: Rect| Edge {
            mixes: vec![(Rect { y1: 1.0, ..area }, 5.0)],
        };
        let marks = |i: usize| marks(&Shape::sharp(boxes[i]), i, &top(boxes[i]));
        let mut parts: Vec<Part> = marks(0).collect();
        assert_eq!(how_far(&parts, 0.5), (5.5, vec![]));
        parts.extend(marks(1));
        assert_eq!(how_far(&parts, 0.5), (11.0, vec![0, 1]));
    }

    #[test]
    fn clips_without_an_answer_keep_their_layers() {
        let area = Rect::new(0.0, 0.0, 10.0, 10.0);
        let parts: Vec<Part> = (0..9000).map(|i| Part::mark(area, i, 1e-9, 0.0)).collect();
        let (error, clips) = overlapping(&parts, 0.5, &mut asked());
        assert_eq!((error, clips.len()), (f64::INFINITY, 9000));
    }
}
