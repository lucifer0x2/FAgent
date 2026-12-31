//! Which nodes' shadows can be computed instead of blurred by a filter.
use super::part::is_empty;
use super::sweep::{each_stack, GaveUp, Work};
use super::Band;
use crate::shadow;
use crate::{color, geometry, stroke};
use fagent_layout::{SceneNode, Shadow};
use std::cell::RefCell;
use std::ops::ControlFlow;
use vello_common::kurbo::{Rect, Vec2};
use vello_common::peniko::Color;

/// Up to how much, in 255ths, computed shadows may add up to anywhere. The rest of what a pixel
/// may be off is for the edges of clips.
pub(super) const MOST: f64 = 4.0;

/// A blur of this deviation, device px, is computed whatever lies around it: it is nearer to a Gaussian
/// than the filter's, which needs a layer far larger than the box then.
const WIDE: f64 = 12.0;

/// One shadow of a node.
#[derive(Clone, Copy)]
struct Blur {
    /// Its node.
    node: usize,
    /// Within one and a half deviations of the edge of its box, where the two are apart most,
    /// and by how much.
    near: (Rect, f64),
    /// Everything it covers, and how far it is off outside of `near`.
    area: Rect,
    far: f64,
    /// [`WIDE`], and its corners do not matter.
    settled: bool,
}

/// How far the computed blur of a box and the one of the filter are apart, for an opaque shadow whose
/// deviation is `sigma` device px: at the most, and beyond one and a half deviations. In 255ths.
///
/// Measured for boxes with round corners of every size. The computed one is within 1.5 of the
/// Gaussian. The filter is off by up to 4 where it is wide, which is not counted there. It blurs whole
/// pixels, which shows when it is narrow.
fn error(sigma: f64) -> (f64, f64) {
    if sigma >= WIDE {
        return (1.5, 1.5);
    }
    let narrow = 1.0 / (sigma * sigma);
    (
        (2.0 + 24.0 * narrow).min(255.0),
        (2.0 + 5.0 * narrow).min(255.0),
    )
}

/// How far off `s`, a shadow of `n` in `color`, is when it is computed at `scale`; `None` when it
/// cannot be, or needs no filter.
fn blur(node: usize, n: &SceneNode, s: &Shadow, color: Color, scale: f64) -> Option<Blur> {
    let sigma = shadow::std_dev(s);
    let alpha = f64::from(color::alpha(color));
    if sigma <= 0.0 || alpha <= 0.0 {
        return None;
    }
    let bounds = geometry::rect(&n.bounds);
    let corners = geometry::corners(n);
    let moved = bounds + Vec2::new(f64::from(s.x), f64::from(s.y));
    let spread = f64::from(s.spread) * if s.inset { -1.0 } else { 1.0 };
    let core = moved.inflate(spread, spread);
    if core.width() <= 0.0 || core.height() <= 0.0 {
        return None;
    }
    let (most, far) = error(sigma * scale);
    // What is computed knows little of how smoothed corners differ from round ones.
    let sliver = 255.0 * corners.from_slivers_blurred(sigma);
    let (most, far) = ((most + sliver).min(255.0), (far + sliver / 3.0).min(255.0));
    let area = shadow::area(n, s);
    Some(Blur {
        node,
        near: (
            core.inflate(1.5 * sigma, 1.5 * sigma).intersect(area),
            alpha * most,
        ),
        area,
        far: alpha * far,
        settled: sigma * scale >= WIDE && alpha * sliver <= 2.0,
    })
}

/// How far off `s`, a shadow of `n` in `color`, is at the most when it is computed in `band`.
pub(super) fn most(n: &SceneNode, s: &Shadow, color: Color, band: Band) -> f64 {
    if !band.filters || shadow::is_too_wide(s, band.scale, band.widest) {
        return 0.0;
    }
    blur(0, n, s, color, band.scale).map_or(0.0, |blur| blur.near.1)
}

/// For each of `nodes`, whether its shadows can be computed, all at once, as close to what the
/// filter draws as [`MOST`]; [`WIDE`] ones do not count. `shown` names those that are drawn.
///
/// A blur too wide for the filter ([`shadow::is_too_wide`]) is computed with layers as well, so it
/// is off by nothing here, however far it may be from a real blur.
pub(super) fn choose(
    nodes: &[SceneNode],
    shown: impl Fn(usize) -> bool,
    colors: impl Fn(usize) -> Vec<Option<Color>>,
    band: Band,
    work: &mut Work,
) -> Vec<bool> {
    let mut computed = vec![true; nodes.len()];
    let mut parts: Vec<(Rect, f64, usize)> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.shadow.is_empty() || !shown(i) {
            continue;
        }
        let filtered = |s: &Shadow| !shadow::is_too_wide(s, band.scale, band.widest);
        let own: Vec<Blur> = n
            .shadow
            .iter()
            .zip(colors(i))
            .filter(|(s, _)| filtered(s))
            .filter_map(|(s, color)| blur(i, n, s, color?, band.scale))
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
            computed[i] = false;
        } else if band.filters {
            let own: Vec<Blur> = own.into_iter().filter(|blur| !blur.settled).collect();
            let sum: f64 = own.iter().map(|blur| blur.near.1).sum();
            computed[i] = sum <= MOST;
            // What the filter draws adds nothing.
            if computed[i] {
                let near = |blur: &Blur| (blur.near.0, blur.near.1 - blur.far, blur.node);
                let far = |blur: &Blur| (blur.area, blur.far, blur.node);
                let both = own.iter().flat_map(|blur| [near(blur), far(blur)]);
                parts.extend(both.filter(|(area, ..)| !is_empty(*area)));
            }
        }
    }
    // Neighbors add up: no node of a stack that is off too far is computed.
    let computed = RefCell::new(computed);
    work.ask();
    let done = each_stack(
        &mut parts,
        |part| part.0,
        |part| computed.borrow()[part.2],
        work,
        |stack, _| {
            if stack.iter().map(|part| part.1).sum::<f64>() > MOST {
                let mut computed = computed.borrow_mut();
                stack.iter().for_each(|part| computed[part.2] = false);
            }
            Ok(ControlFlow::Continue(()))
        },
    );
    let mut computed = computed.into_inner();
    if done == Err(GaveUp) {
        parts.iter().for_each(|part| computed[part.2] = false);
    }
    computed
}
