//! Which shadows can be computed instead of blurred by a filter.
//!
//! The computed one is the better one: it is within 1.5 of 255 of the Gaussian of the exact shape. The filter
//! blurs whole pixels of a shape whose arcs were drawn as chords, up to a quarter of a pixel inside of them. A
//! wide shadow looks the same either way. One that is as thin as a line moves by a part of a pixel, most of all
//! at round corners, and may be off by much in a few pixels: how much of that is fine is another question
//! than for what covers more ([`allowed`]).
use super::part::{is_empty, rim, sides};
use super::sweep::{each_stack, GaveUp, Work};
use super::{edge, Band};
use crate::shadow;
use crate::{color, geometry, stroke};
use fagent_layout::{SceneNode, Shadow};
use std::cell::RefCell;
use std::ops::ControlFlow;
use vello_common::kurbo::{Rect, Vec2};
use vello_common::peniko::Color;

/// Up to how much, in 255ths, shadows that are not thin may be off, for an edge that a clip cuts. The rest of
/// what a pixel may be off there is for the clip.
pub(super) const MOST: f64 = 4.0;

/// A blur of this deviation, device px, is computed whatever lies around it: it is nearer to a Gaussian
/// than the filter's, which needs a layer far larger than the box then.
const WIDE: f64 = 12.0;

/// A blur of a smaller deviation, device px, is a line.
const THIN: f64 = 3.0;

/// How far a computed shadow may be off, in 255ths, where it is black on white or the other way round. One that
/// is no line may be off by as much as anything else. Designs have half of that contrast at most: what
/// shows of a line is off by 20 at the most, and by 40 inside of its box, where it is part of an outline and
/// as light as what is around it.
fn allowed(s: &Shadow, scale: f64) -> f64 {
    match (shadow::std_dev(s) * scale < THIN, s.inset) {
        (false, _) => edge::MOST,
        (true, false) => 40.0,
        (true, true) => 80.0,
    }
}

/// How much of what is [`allowed`] for one line may come together in one place: they are rarely all off the most in
/// the same pixel. Those that are no lines are, and may be off together by as much as one alone.
const LINES: f64 = 1.5;

/// What each shadow rounds, in 255ths, where many faint ones lie on one another.
const STEP: f64 = 0.5;

/// Which shadows of a node are computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Computed {
    /// None of them, as without a plan.
    None,
    /// Those that are [`is_settled`]. The others are too far off together, or with those of neighbors.
    Settled,
    All,
}

impl Computed {
    /// Whether `s`, a shadow of `n` in `color`, is one of them in the band of `scale`.
    pub fn has(self, n: &SceneNode, s: &Shadow, color: Color, scale: f64) -> bool {
        match self {
            Self::None => false,
            Self::Settled => is_settled(n, s, color, scale),
            Self::All => true,
        }
    }

    /// Whether one of the outer or the `inset` shadows of `n`, in their parsed `colors`, is left to the
    /// filter. `widest` is [`Band::widest`].
    pub fn needs_filter(
        self,
        n: &SceneNode,
        colors: &[Option<Color>],
        inset: bool,
        (widest, scale): (f64, f64),
    ) -> bool {
        let is_left = |(s, color): (&Shadow, &Option<Color>)| {
            s.inset == inset
                && shadow::std_dev(s) > 0.0
                && !shadow::is_too_wide(s, scale, widest)
                && color.is_some_and(|color| !is_settled(n, s, color, scale))
        };
        match self {
            Self::None => true,
            Self::Settled => n.shadow.iter().zip(colors).any(is_left),
            Self::All => false,
        }
    }
}

/// Whether `s`, a shadow of `n` in `color`, is computed whatever lies around it in the band of `scale`:
/// it is [`WIDE`], and its corners do not matter.
fn is_settled(n: &SceneNode, s: &Shadow, color: Color, scale: f64) -> bool {
    let sigma = shadow::std_dev(s);
    sigma * scale >= WIDE && f64::from(color::alpha(color)) * sliver(n, sigma) <= 2.0
}

/// How far a computed blur of the box of `n` may be off by its corners, in 255ths: it knows little of
/// how smoothed ones differ from round ones.
fn sliver(n: &SceneNode, sigma: f64) -> f64 {
    255.0 * geometry::corners(n).from_slivers_blurred(sigma)
}

/// How far the computed blur of a box and the one of the filter are apart at most, for an opaque shadow whose
/// deviation is `sigma` device px, in 255ths: along round corners, whatever their radius. Measured (see the
/// tests). The filter is off by up to 4 where it is wide, which is not counted.
fn error(sigma: f64) -> f64 {
    (20.0 / sigma).clamp(1.5, 255.0)
}

/// How far off `s`, a shadow of `n` in `color`, is at the most when it is computed at `scale`; `None` when it
/// needs no filter.
fn off(n: &SceneNode, s: &Shadow, color: Color, scale: f64) -> Option<f64> {
    let sigma = shadow::std_dev(s);
    let alpha = f64::from(color::alpha(color));
    let core = core(n, s);
    let shows = sigma > 0.0 && alpha > 0.0 && core.width() > 0.0 && core.height() > 0.0;
    shows.then(|| alpha * error(sigma * scale).max(sliver(n, sigma)).min(255.0))
}

/// The box that `s`, a shadow of `n`, is the blur of.
fn core(n: &SceneNode, s: &Shadow) -> Rect {
    let moved = geometry::rect(&n.bounds) + Vec2::new(f64::from(s.x), f64::from(s.y));
    let spread = f64::from(s.spread) * if s.inset { -1.0 } else { 1.0 };
    moved.inflate(spread, spread)
}

/// Where computed shadows are off, by how much of what is [`allowed`], and whether they are lines.
#[derive(Clone, Copy)]
struct Place {
    area: Rect,
    share: f64,
    line: bool,
}

/// Those of the `shadows` of `n`, each with its share, at `scale`: a line along the sides of the box that it is moved
/// to, any other where most of it is. The light and the dark edge of a glass are on different sides.
fn places(n: &SceneNode, shadows: &[(&Shadow, f64)], scale: f64) -> Vec<Place> {
    let mut places = Vec::new();
    // Inside of the box, and around it.
    let mut lines = [(0.0_f64, [0.0; 4]); 2];
    for &(s, share) in shadows.iter().filter(|(_, share)| *share > 0.0) {
        let sigma = shadow::std_dev(s);
        if sigma * scale >= THIN {
            let near = core(n, s).inflate(1.5 * sigma, 1.5 * sigma);
            let (area, line) = (near.intersect(shadow::area(n, s)), false);
            places.push(Place { area, share, line });
            continue;
        }
        let (reach, along) = &mut lines[usize::from(!s.inset)];
        let moved = f64::from(s.x.abs().max(s.y.abs()) + s.spread.abs());
        *reach = reach.max(moved + 1.5 * sigma + 1.0 / scale);
        // The way into the box from its upper, lower, left and right side.
        for (sum, inwards) in along.iter_mut().zip([s.y, -s.y, s.x, -s.x]) {
            let shows = if s.inset {
                inwards >= 0.0
            } else {
                inwards <= 0.0
            };
            *sum += if shows { share } else { 0.0 };
        }
    }
    let bounds = geometry::rect(&n.bounds);
    let [(inside, inner), (outside, outer)] = lines;
    let round = rim(geometry::corners(n).largest());
    let inner = sides(bounds, 0.0, inside + round).into_iter().zip(inner);
    let outer = sides(bounds, outside, 0.0).into_iter().zip(outer);
    let line = true;
    places.extend((inner.chain(outer)).map(|(area, share)| Place { area, share, line }));
    places.retain(|place| place.share > 0.0 && !is_empty(place.area));
    places
}

/// How far off `s`, a shadow of `n` in `color`, is at the most when it is computed in `band`.
pub(super) fn most(n: &SceneNode, s: &Shadow, color: Color, band: Band) -> f64 {
    if !band.filters || shadow::is_too_wide(s, band.scale, band.widest) {
        return 0.0;
    }
    off(n, s, color, band.scale).unwrap_or(0.0)
}

/// For each of `nodes`, which of its shadows can be computed as close to what the filter draws as is
/// [`allowed`]: those that are [`is_settled`], which do not count, and all of the others or none of them.
/// `shown` names the nodes that are drawn.
///
/// A blur too wide for the filter ([`shadow::is_too_wide`]) is computed with layers as well, so it
/// is off by nothing here, however far it may be from a real blur.
pub(super) fn choose(
    nodes: &[SceneNode],
    shown: impl Fn(usize) -> bool,
    colors: impl Fn(usize) -> Vec<Option<Color>>,
    band: Band,
    work: &mut Work,
) -> Vec<Computed> {
    let mut computed = vec![Computed::All; nodes.len()];
    let mut parts: Vec<(Place, usize)> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.shadow.is_empty() || !shown(i) {
            continue;
        }
        // By how much of what is allowed each is off, and where.
        let own: Vec<(&Shadow, f64)> = (n.shadow.iter().zip(colors(i)))
            .filter(|(s, _)| !shadow::is_too_wide(s, band.scale, band.widest))
            .filter_map(|(s, color)| {
                let off = off(n, s, color?, band.scale)?;
                let settled = is_settled(n, s, color?, band.scale);
                let share = (off + STEP) / allowed(s, band.scale);
                Some((s, if settled { 0.0 } else { share }))
            })
            .collect();
        if own.is_empty() {
            continue;
        }
        let padding = stroke::inside_edges(n).map_or(geometry::corners(n), |e| e.inner_r);
        let even = |inset: bool| {
            let radius = if inset { padding } else { geometry::corners(n) };
            let round = band.filters || shadow::is_as_round(radius, band.scale);
            !n.shadow.iter().any(|s| s.inset == inset) || shadow::is_circular(radius) && round
        };
        if !even(false) || !even(true) {
            computed[i] = Computed::None;
        } else if band.filters {
            // What the filter draws adds nothing.
            if own.iter().any(|(_, share)| *share > 1.0) {
                computed[i] = Computed::Settled;
                continue;
            }
            let places = places(n, &own, band.scale).into_iter();
            parts.extend(places.map(|place| (place, i)));
        }
    }
    // They add up: of the nodes of a stack that is off too far only the settled ones are computed.
    let computed = RefCell::new(computed);
    work.ask();
    let done = each_stack(
        &mut parts,
        |part| part.0.area,
        |part| computed.borrow()[part.1] == Computed::All,
        work,
        |stack, _| {
            let sum = |lines: bool| -> f64 {
                let own = stack.iter().filter(|part| part.0.line == lines);
                own.map(|part| part.0.share).sum()
            };
            if sum(true) > LINES || sum(false) > 1.0 {
                let mut computed = computed.borrow_mut();
                for part in stack {
                    computed[part.1] = Computed::Settled;
                }
            }
            Ok(ControlFlow::Continue(()))
        },
    );
    let mut computed = computed.into_inner();
    if done == Err(GaveUp) {
        for part in &parts {
            computed[part.1] = Computed::Settled;
        }
    }
    computed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Corners;
    use crate::lod_tests::Rng;
    use crate::painter::Painter;
    use vello_common::kurbo::{Rect, Shape};
    use vello_common::peniko::ImageAlphaType;
    use vello_cpu::{Pixmap, RenderContext};

    const SIDE: u16 = 110;

    fn round(source: Rect, radius: f64, smoothing: f64) -> Corners {
        let corners = Corners::new(source.size(), [radius; 4], smoothing);
        geometry::reduced(source, corners)
    }

    /// The red of each pixel of a white ground with the blur of an opaque black box on it.
    fn shown(source: Rect, corners: Corners, sigma: f64, computed: bool) -> Vec<u8> {
        let mut context = RenderContext::new(SIDE, SIDE);
        let all = Rect::new(0.0, 0.0, SIDE.into(), SIDE.into());
        context.set_paint(Color::WHITE);
        context.fill_rect(&all);
        context.set_paint(Color::BLACK);
        if computed {
            let (area, corners) = (all.to_path(0.1), geometry::blurred(corners));
            let p: &mut RenderContext = &mut context;
            Painter::fill_blurred_rounded_rect_in(p, &area, &source, corners, sigma as f32, false);
        } else {
            context.push_filter_layer(shadow::blur(sigma));
            context.fill_path(&geometry::rounded(source, corners));
            context.pop_layer();
        }
        context.flush();
        let mut pixmap = Pixmap::new(SIDE, SIDE);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        let pixels = pixmap.take_rgba8(ImageAlphaType::Alpha);
        pixels.chunks(4).map(|pixel| pixel[0]).collect()
    }

    #[test]
    fn computed_and_filtered_blurs_are_no_further_apart_than_counted() {
        for sigma in [
            0.2, 0.25, 0.35, 0.5, 0.7, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 11.0,
        ] {
            for (radius, smoothing) in [
                (0.0, 0.0),
                (4.0, 0.0),
                (12.0, 0.0),
                (60.0, 0.0),
                (8.0, 0.6),
                (22.0, 0.6),
                (12.0, 1.0),
                (22.0, 1.0),
            ] {
                let mut rng = Rng::new(7);
                let (mut most, mut counted) = (0, 0.0_f64);
                for _ in 0..12 {
                    let at = [rng.range(30.0, 40.0), rng.range(30.0, 40.0)];
                    let size = [rng.range(8.0, 50.0), rng.range(8.0, 50.0)];
                    let source = Rect::from_origin_size((at[0], at[1]), (size[0], size[1]));
                    let corners = round(source, radius, smoothing);
                    let [a, b] = [true, false].map(|how| shown(source, corners, sigma, how));
                    let apart = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b));
                    most = apart.max().unwrap().max(most);
                    let slivers = 255.0 * corners.from_slivers_blurred(sigma);
                    counted = counted.max(error(sigma).max(slivers));
                }
                let name = format!("deviation {sigma}, radius {radius}, {smoothing} smooth");
                println!("{name}: {most}, counted {counted:.0}");
                assert!(f64::from(most) <= 1.25 * counted + 2.0, "{name}: {most}");
            }
        }
    }

    /// At a round corner of a thin blur, where they are furthest apart.
    #[test]
    fn the_computed_blur_is_the_better_one() {
        let source = Rect::new(30.3, 30.7, 80.3, 80.7);
        let (radius, sigma) = (12.0, 0.5);
        // The Gaussian of the exact shape, by many samples.
        let real = |x: f64, y: f64| {
            let (mut sum, mut all) = (0.0, 0.0);
            for (i, j) in (-40..=40).flat_map(|i| (-40..=40).map(move |j| (i, j))) {
                let (x, y) = (f64::from(i) * 0.05 + x, f64::from(j) * 0.05 + y);
                let weight = (-f64::from(i * i + j * j) * 0.005).exp();
                let middle = source.inflate(-radius, -radius);
                let (cx, cy) = (x.clamp(middle.x0, middle.x1), y.clamp(middle.y0, middle.y1));
                all += weight;
                sum += weight * f64::from(u8::from((x - cx).hypot(y - cy) <= radius));
            }
            255.0 * (1.0 - sum / all)
        };
        let corners = round(source, radius, 0.0);
        let [computed, filtered] = [true, false].map(|how| shown(source, corners, sigma, how));
        let apart = |of: &[u8]| {
            let pixels = of.iter().enumerate().map(|(i, value)| {
                let at = |i: usize| i as f64 + 0.5;
                let side = usize::from(SIDE);
                (f64::from(*value) - real(at(i % side), at(i / side))).abs()
            });
            pixels.fold(0.0, f64::max)
        };
        let (computed, filtered) = (apart(&computed), apart(&filtered));
        println!("off by {computed:.1} computed and {filtered:.1} filtered");
        assert!(computed < 6.0 && filtered > 20.0, "{computed}, {filtered}");
    }
}
