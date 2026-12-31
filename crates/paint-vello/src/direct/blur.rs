//! Which shadows can be computed instead of blurred by a filter.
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
    /// [`is_settled`].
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
    let moved = bounds + Vec2::new(f64::from(s.x), f64::from(s.y));
    let spread = f64::from(s.spread) * if s.inset { -1.0 } else { 1.0 };
    let core = moved.inflate(spread, spread);
    if core.width() <= 0.0 || core.height() <= 0.0 {
        return None;
    }
    let (most, far) = error(sigma * scale);
    let sliver = sliver(n, sigma);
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
        settled: is_settled(n, s, color, scale),
    })
}

/// How far off `s`, a shadow of `n` in `color`, is at the most when it is computed in `band`.
pub(super) fn most(n: &SceneNode, s: &Shadow, color: Color, band: Band) -> f64 {
    if !band.filters || shadow::is_too_wide(s, band.scale, band.widest) {
        return 0.0;
    }
    blur(0, n, s, color, band.scale).map_or(0.0, |blur| blur.near.1)
}

/// For each of `nodes`, which of its shadows can be computed as close to what the filter draws as
/// [`MOST`]: those that are [`is_settled`], which do not count, and all of the others or none of them.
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
            computed[i] = Computed::None;
        } else if band.filters {
            let own: Vec<Blur> = own.into_iter().filter(|blur| !blur.settled).collect();
            let sum: f64 = own.iter().map(|blur| blur.near.1).sum();
            // What the filter draws adds nothing.
            if sum > MOST {
                computed[i] = Computed::Settled;
            } else {
                let near = |blur: &Blur| (blur.near.0, blur.near.1 - blur.far, blur.node);
                let far = |blur: &Blur| (blur.area, blur.far, blur.node);
                let both = own.iter().flat_map(|blur| [near(blur), far(blur)]);
                parts.extend(both.filter(|(area, ..)| !is_empty(*area)));
            }
        }
    }
    // Neighbors add up: of the nodes of a stack that is off too far only the settled ones are computed.
    let computed = RefCell::new(computed);
    work.ask();
    let done = each_stack(
        &mut parts,
        |part| part.0,
        |part| computed.borrow()[part.2] == Computed::All,
        work,
        |stack, _| {
            if stack.iter().map(|part| part.1).sum::<f64>() > MOST {
                let mut computed = computed.borrow_mut();
                for part in stack {
                    computed[part.2] = Computed::Settled;
                }
            }
            Ok(ControlFlow::Continue(()))
        },
    );
    let mut computed = computed.into_inner();
    if done == Err(GaveUp) {
        for part in &parts {
            computed[part.2] = Computed::Settled;
        }
    }
    computed
}
