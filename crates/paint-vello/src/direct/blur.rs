//! Which nodes' shadows can be computed instead of blurred by a filter.
use super::edge::{each_stack, is_empty};
use super::Band;
use crate::shadow;
use crate::{color, geometry, stroke};
use fagent_layout::{SceneNode, Shadow};
use vello_common::kurbo::{Rect, Vec2};
use vello_common::peniko::Color;

/// Up to how much, in 255ths, computed shadows may add up to anywhere. The rest of what a pixel
/// may be off is for the edges of clips.
pub(super) const MOST: f64 = 4.0;

/// One shadow of a node.
#[derive(Clone, Copy)]
struct Blur {
    /// Its node.
    node: usize,
    /// Within one and a half deviations of the edge of its box, where the formula is off most,
    /// and by how much.
    near: (Rect, f64),
    /// Everything it covers, and how far it is off outside of `near`.
    area: Rect,
    far: f64,
}

/// How far the computed blur of a box `side` wide with corners of `radius` is off by, for an
/// opaque shadow: at the most, and beyond one and a half deviations. In 255ths, all in device px.
///
/// Measured against the Gaussian for boxes up to ten times as long as wide, `sigma` from 0.02 to
/// 2 sides and every radius. The filter blurs whole pixels, which shows when it is narrow.
fn error(side: f64, radius: f64, sigma: f64) -> (f64, f64) {
    let gentle = sigma <= 0.2 * side && radius <= 0.35 * side;
    let (most, far) = if gentle { (6.0, 2.2) } else { (21.0, 6.5) };
    let narrow = 10.0 / (sigma * sigma);
    ((most + narrow).min(255.0), (far + narrow).min(255.0))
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
    let radius = geometry::corners(n)
        .iter()
        .flatten()
        .fold(0.0, |m, &v| v.max(m));
    let moved = bounds + Vec2::new(f64::from(s.x), f64::from(s.y));
    let spread = f64::from(s.spread) * if s.inset { -1.0 } else { 1.0 };
    let core = moved.inflate(spread, spread);
    let side = core.width().min(core.height());
    if side <= 0.0 {
        return None;
    }
    let (most, far) = error(
        side * scale,
        (radius + spread).max(0.0) * scale,
        sigma * scale,
    );
    let area = shadow::area(n, s);
    Some(Blur {
        node,
        near: (
            core.inflate(1.5 * sigma, 1.5 * sigma).intersect(area),
            alpha * most,
        ),
        area,
        far: alpha * far,
    })
}

/// For each of `nodes`, how far off its computed shadows are, in 255ths, or `None` when the
/// filter has to draw them; all at once. `shown` names those that are drawn.
pub(super) fn choose(
    nodes: &[SceneNode],
    shown: impl Fn(usize) -> bool,
    colors: impl Fn(usize) -> Vec<Option<Color>>,
    band: Band,
) -> Vec<Option<f64>> {
    let mut errors: Vec<Option<f64>> = vec![Some(0.0); nodes.len()];
    let mut blurs = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.shadow.is_empty() || !shown(i) {
            continue;
        }
        let own: Vec<Blur> = n
            .shadow
            .iter()
            .zip(colors(i))
            .filter_map(|(s, color)| blur(i, n, s, color?, band.scale))
            .collect();
        if own.is_empty() {
            continue;
        }
        let sum: f64 = own.iter().map(|blur| blur.near.1).sum();
        let padding = stroke::inside_edges(n).map_or(geometry::corners(n), |e| e.inner_r);
        let even = |inset: bool| {
            let radius = if inset { padding } else { geometry::corners(n) };
            !n.shadow.iter().any(|s| s.inset == inset) || shadow::is_even(radius)
        };
        let blurs_of = |s: &&Shadow| shadow::std_dev(s) > 0.0;
        let widest = |s: &Shadow| shadow::is_too_wide(s, band.scale, band.widest);
        if n.shadow.iter().filter(blurs_of).all(widest) {
            errors[i] = Some(sum.min(MOST));
        } else if !even(false) || !even(true) {
            errors[i] = None;
        } else if band.filters {
            errors[i] = (sum <= MOST).then_some(sum);
            // What the filter draws adds nothing.
            if sum <= MOST {
                blurs.extend(own);
            }
        }
    }
    // Neighbors add up: no node of a stack that is off too far is computed.
    let mut parts: Vec<(Rect, f64, usize)> = blurs
        .iter()
        .flat_map(|blur| {
            let near = (blur.near.0, blur.near.1 - blur.far, blur.node);
            [near, (blur.area, blur.far, blur.node)]
        })
        .filter(|(area, ..)| !is_empty(*area))
        .collect();
    each_stack(
        &mut parts,
        |part| part.0,
        |stack| {
            if stack.iter().map(|part| part.1).sum::<f64>() > MOST {
                for part in stack {
                    errors[part.2] = None;
                }
            }
        },
    );
    errors
}
