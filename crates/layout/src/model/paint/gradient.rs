//! Gradients, in the box they fill, and where they run in it.
use super::solid;
use serde::{Deserialize, Serialize};

/// A position from 0 to 1 and a solid color.
pub type Stop = (f32, String);

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Gradient {
    Linear {
        /// Without `from` and `to`: degrees clockwise from up, as in CSS; 180 when not written.
        angle: f32,
        /// Where the first and the last stop are, in parts of the box; both or neither.
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<[f32; 2]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        to: Option<[f32; 2]>,
        stops: Vec<Stop>,
    },
    Radial {
        center: [f32; 2],
        radius: Option<Radius>,
        /// Turns the ellipse about its center.
        #[serde(skip_serializing_if = "is_zero")]
        angle: f32,
        stops: Vec<Stop>,
    },
    /// Around a center, clockwise from `angle` (0 is up).
    Conic {
        angle: f32,
        center: [f32; 2],
        stops: Vec<Stop>,
    },
    /// Like a radial one, with diamonds for its ellipses.
    Diamond {
        center: [f32; 2],
        radius: Option<Radius>,
        #[serde(skip_serializing_if = "is_zero")]
        angle: f32,
        stops: Vec<Stop>,
    },
}
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
fn is_zero(angle: &f32) -> bool {
    *angle == 0.0
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Radius {
    Circle(f32),
    Ellipse([f32; 2]),
}

/// A gradient's place in a box, in px from the top left corner of that box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Run {
    /// From the first stop to the last, across.
    Line { from: [f64; 2], to: [f64; 2] },
    /// Outward to ellipses or diamonds that reach `radii` along their axes, which are turned by
    /// `angle` radians clockwise.
    Rings {
        center: [f64; 2],
        radii: [f64; 2],
        angle: f64,
        diamond: bool,
    },
    /// Around, clockwise from `angle` radians (0 is up).
    Turn { center: [f64; 2], angle: f64 },
}

impl Gradient {
    pub fn stops(&self) -> &[Stop] {
        match self {
            Self::Linear { stops, .. }
            | Self::Radial { stops, .. }
            | Self::Conic { stops, .. }
            | Self::Diamond { stops, .. } => stops,
        }
    }

    pub(super) fn stops_mut(&mut self) -> &mut [Stop] {
        match self {
            Self::Linear { stops, .. }
            | Self::Radial { stops, .. }
            | Self::Conic { stops, .. }
            | Self::Diamond { stops, .. } => stops,
        }
    }

    /// Where it runs in a box of that size; `None` for a line or rings without a length, as in a
    /// box without a width.
    pub fn run(&self, [width, height]: [f64; 2]) -> Option<Run> {
        let place = |[x, y]: &[f32; 2]| [f64::from(*x) * width, f64::from(*y) * height];
        let rings = |center, radius: &Option<Radius>, angle: f32, diamond: bool| {
            let center = place(center);
            // CSS `farthest-corner`: the ring through that corner, in the shape that reaches the
            // farthest sides. A diamond is 1 where the parts of its radii add up to that.
            let reach = if diamond { 2.0 } else { 2f64.sqrt() };
            let far = |center: f64, side: f64| reach * center.abs().max((side - center).abs());
            let radii = match radius {
                Some(Radius::Circle(r)) => [f64::from(*r); 2],
                Some(Radius::Ellipse(r)) => r.map(f64::from),
                None => [far(center[0], width), far(center[1], height)],
            };
            let angle = f64::from(angle).to_radians();
            let run = Run::Rings {
                center,
                radii,
                angle,
                diamond,
            };
            radii.iter().all(|r| *r > 0.0).then_some(run)
        };
        match self {
            Self::Linear {
                from: Some(from),
                to: Some(to),
                ..
            } => {
                let (from, to) = (place(from), place(to));
                (from != to).then_some(Run::Line { from, to })
            }
            Self::Linear { angle, .. } => {
                // CSS: the line passes through the center at `angle` and is long enough that the
                // corners get the end colors.
                let angle = f64::from(*angle).to_radians();
                let (dx, dy) = (angle.sin(), -angle.cos());
                let length = (width * dx).abs() + (height * dy).abs();
                let (x, y) = (width / 2.0, height / 2.0);
                let half = [dx * length / 2.0, dy * length / 2.0];
                Some(Run::Line {
                    from: [x - half[0], y - half[1]],
                    to: [x + half[0], y + half[1]],
                })
            }
            Self::Radial {
                center,
                radius,
                angle,
                ..
            } => rings(center, radius, *angle, false),
            Self::Diamond {
                center,
                radius,
                angle,
                ..
            } => rings(center, radius, *angle, true),
            Self::Conic { angle, center, .. } => Some(Run::Turn {
                center: place(center),
                angle: f64::from(*angle).to_radians(),
            }),
        }
    }

    /// Whether there is any way from its first to its last stop in a box of that size: a vertical one in a box
    /// without a height has none. Then it is its last stop everywhere, as in CSS and SVG.
    pub fn has_length(&self, size: [f64; 2]) -> bool {
        match self.run(size) {
            Some(Run::Line { from, to }) => (to[0] - from[0]).hypot(to[1] - from[1]) > 1e-6,
            run => run.is_some(),
        }
    }

    /// Whether the painters that only know scene-3's first two gradients draw it as it is.
    pub(super) fn is_plain(&self) -> bool {
        match self {
            Self::Linear { from, to, .. } => from.is_none() && to.is_none(),
            Self::Radial { angle, .. } => *angle == 0.0,
            Self::Conic { .. } | Self::Diamond { .. } => false,
        }
    }

    pub fn valid(&self) -> bool {
        let turn = |angle: &f32| angle.is_finite() && angle.abs() <= 360.0;
        let at = |place: &[f32; 2]| place.iter().all(|v| v.is_finite() && v.abs() <= 10.0);
        let rings = |radius: &Option<Radius>| {
            let radii = match radius {
                None => [1.0; 2],
                Some(Radius::Circle(r)) => [*r; 2],
                Some(Radius::Ellipse(r)) => *r,
            };
            let mut radii = radii.iter();
            radii.all(|r| r.is_finite() && *r > 0.0 && *r <= 100_000.0)
        };
        let placed = match self {
            Self::Linear {
                angle, from, to, ..
            } => {
                turn(angle)
                    && match (from, to) {
                        (None, None) => true,
                        (Some(from), Some(to)) => at(from) && at(to) && from != to,
                        _ => false,
                    }
            }
            Self::Radial {
                center,
                radius,
                angle,
                ..
            }
            | Self::Diamond {
                center,
                radius,
                angle,
                ..
            } => at(center) && rings(radius) && turn(angle),
            Self::Conic { angle, center, .. } => at(center) && turn(angle),
        };
        let stops = self.stops();
        placed
            && (2..=16).contains(&stops.len())
            && stops
                .iter()
                .all(|(p, c)| p.is_finite() && (0.0..=1.0).contains(p) && solid(c))
            && stops.windows(2).all(|w| w[0].0 <= w[1].0)
    }
}
