//! The paints of a scene: one arm per kind, so that a new kind is refused until it has its limits.
use super::{finite, invalid, positive};
use crate::{color, RenderError};
use fagent_layout::{Gradient, Paint, Radius};

/// `kind` is that of the node it fills.
pub(super) fn check(paint: &Paint, kind: &str) -> Result<(), RenderError> {
    let gradient = match paint {
        Paint::Solid(s) => {
            color::rgba8(s)?;
            return Ok(());
        }
        Paint::Gradient(g) => g,
    };
    if kind == "text" {
        return Err(RenderError::new(
            "UNSUPPORTED_FEATURE",
            "Text gradient is not a scene-3 paint",
        ));
    }
    let placed = match gradient {
        Gradient::Linear { angle, .. } => angle.is_finite(),
        Gradient::Radial { center, radius, .. } => {
            let r = match radius {
                None => [1.0; 2],
                Some(Radius::Circle(r)) => [*r; 2],
                Some(Radius::Ellipse(r)) => *r,
            };
            center.iter().all(|v| finite(*v)) && r.into_iter().all(|r| positive(r) && r > 0.0)
        }
    };
    let stops = paint.stops();
    if !placed
        || !(2..=16).contains(&stops.len())
        || stops
            .iter()
            .any(|(p, _)| !p.is_finite() || !(0.0..=1.0).contains(p))
        || stops.windows(2).any(|p| p[0].0 > p[1].0)
    {
        return Err(invalid());
    }
    for (_, c) in stops {
        color::rgba8(c)?;
    }
    Ok(())
}
