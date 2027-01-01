//! What is drawn in one go, and how far it is from the layered drawing already.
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
            steps: self.steps.max(UNEVEN),
            ..self
        }
    }

    /// Its strength changes from pixel to pixel, as that of a blur does.
    pub fn blurred(self) -> Self {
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
    pub fn mark(area: Rect, clip: usize, steps: f64, error: f64) -> Self {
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
    pub fn differs(&self) -> bool {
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
pub(super) fn rim(radius: f64) -> f64 {
    0.3 * radius
}

/// The sides of `area`, `outside` and `inside` wide, without overlaps.
pub(super) fn sides(area: Rect, outside: f64, inside: f64) -> [Rect; 4] {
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

pub(crate) fn is_empty(r: Rect) -> bool {
    r.width() <= 0.0 || r.height() <= 0.0
}
