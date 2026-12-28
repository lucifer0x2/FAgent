//! Linear and radial gradients.
use super::super::values::*;
use crate::error::*;
use serde_json::{Map, Value};

/// `o` is one of the two and has only keys that it takes.
pub(super) fn check(o: &Map<String, Value>, field: &str) -> Result<()> {
    let bad =
        |key: &str, message: &str| StorageError::validation(&format!("{field}.{key}"), message);
    if let Some(angle) = o.get("angle") {
        number(angle, -360., 360., &format!("{field}.angle"))?;
    }
    if let Some(center) = o.get("center") {
        if !center.as_array().is_some_and(|a| {
            a.len() == 2 && a.iter().all(|v| number(v, -10., 10., "center").is_ok())
        }) {
            return Err(bad(
                "center",
                "Radial center is [x, y] as fractions of the node bounds",
            ));
        }
    }
    if let Some(radius) = o.get("radius") {
        let valid = |v: &Value| {
            v.as_f64()
                .is_some_and(|n| n.is_finite() && n > 0. && n <= 100_000.)
        };
        if !(valid(radius)
            || radius
                .as_array()
                .is_some_and(|a| a.len() == 2 && a.iter().all(valid)))
        {
            return Err(bad("radius", "Radial radius is a positive pixel number (circle) or [rx, ry] (ellipse); omit it for the CSS default"));
        }
    }
    let stops = o
        .get("stops")
        .and_then(Value::as_array)
        .filter(|s| (2..=16).contains(&s.len()))
        .ok_or_else(|| {
            bad(
                "stops",
                "Gradient stops must be 2 to 16 [position 0..1, color] pairs",
            )
        })?;
    let mut previous = 0.;
    for (i, stop) in stops.iter().enumerate() {
        let key = format!("stops[{i}]");
        let pair = stop.as_array().filter(|p| p.len() == 2).ok_or_else(|| {
            bad(
                &key,
                "Each stop is [position 0..1, color] with non-decreasing positions",
            )
        })?;
        number(&pair[0], previous, 1., &format!("{field}.{key}"))?;
        color(&pair[1]).map_err(|_| {
            bad(
                &key,
                "Stop color must be #RGB, #RGBA, #RRGGBB, #RRGGBBAA or a color token",
            )
        })?;
        previous = pair[0].as_f64().unwrap();
    }
    Ok(())
}
