//! Gradients, in the box they fill.
use super::solid;
use serde::{Deserialize, Serialize};

/// A position from 0 to 1 and a solid color.
pub type Stop = (f32, String);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Gradient {
    Linear {
        #[serde(default = "angle")]
        angle: f32,
        stops: Vec<Stop>,
    },
    Radial {
        #[serde(default = "center")]
        center: [f32; 2],
        #[serde(default)]
        radius: Option<Radius>,
        stops: Vec<Stop>,
    },
}
fn angle() -> f32 {
    180.0
}
fn center() -> [f32; 2] {
    [0.5, 0.5]
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Radius {
    Circle(f32),
    Ellipse([f32; 2]),
}
impl Gradient {
    pub fn stops(&self) -> &[Stop] {
        match self {
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => stops,
        }
    }
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Linear { angle, .. } => {
                if !angle.is_finite() || angle.abs() > 360.0 {
                    return false;
                }
            }
            Self::Radial { center, radius, .. } => {
                if center.iter().any(|v| !v.is_finite() || v.abs() > 10.0) {
                    return false;
                }
                let radii = match radius {
                    None => [1.0; 2],
                    Some(Radius::Circle(r)) => [*r; 2],
                    Some(Radius::Ellipse(r)) => *r,
                };
                if radii
                    .iter()
                    .any(|r| !r.is_finite() || *r <= 0.0 || *r > 100_000.0)
                {
                    return false;
                }
            }
        }
        let stops = self.stops();
        (2..=16).contains(&stops.len())
            && stops
                .iter()
                .all(|(p, c)| p.is_finite() && (0.0..=1.0).contains(p) && solid(c))
            && stops.windows(2).all(|w| w[0].0 <= w[1].0)
    }
}
