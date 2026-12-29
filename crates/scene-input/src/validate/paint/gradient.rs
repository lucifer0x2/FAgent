//! Gradients: where they run and their stops.
use super::super::values::*;
use crate::error::*;
use serde_json::{Map, Value};

/// `o` is one of them and has only keys that it takes.
pub(super) fn check(o: &Map<String, Value>, field: &str) -> Result<()> {
    let bad =
        |key: &str, message: &str| StorageError::validation(&format!("{field}.{key}"), message);
    if let Some(angle) = o.get("angle") {
        number(angle, -360., 360., &format!("{field}.angle"))?;
    }
    let place = |v: &Value| {
        let pair = v.as_array().filter(|a| a.len() == 2);
        pair.is_some_and(|a| a.iter().all(|v| number(v, -10., 10., "place").is_ok()))
    };
    if o.get("center").is_some_and(|center| !place(center)) {
        return Err(bad(
            "center",
            "Gradient center is [x, y] as fractions of the node bounds, -10..10",
        ));
    }
    handles(o, place).map_err(|(key, message)| bad(key, message))?;
    if let Some(radius) = o.get("radius") {
        let valid = |v: &Value| {
            v.as_f64()
                .is_some_and(|n| n.is_finite() && n as f32 > 0. && n <= 100_000.)
        };
        if !(valid(radius)
            || radius
                .as_array()
                .is_some_and(|a| a.len() == 2 && a.iter().all(valid)))
        {
            return Err(bad("radius", "Gradient radius is a positive pixel number or [rx, ry]; omit it to reach the farthest corner"));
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

/// Checks `from` and `to`, which a linear gradient takes instead of `angle`.
fn handles(
    o: &Map<String, Value>,
    place: impl Fn(&Value) -> bool,
) -> std::result::Result<(), (&'static str, &'static str)> {
    let (from, to) = (o.get("from"), o.get("to"));
    if from.is_none() && to.is_none() {
        return Ok(());
    }
    for (key, end) in [("from", from), ("to", to)] {
        if !end.is_some_and(&place) {
            return Err((
                key,
                "Gradient handles are from and to, both [x, y] as fractions of the node bounds, -10..10",
            ));
        }
    }
    if o.contains_key("angle") {
        return Err(("angle", "Use either angle or from and to"));
    }
    // As the numbers of a scene, in which two that differ may be the same.
    let numbers =
        |end: Option<&Value>| [0, 1].map(|i| end.and_then(|v| Some(v[i].as_f64()? as f32)));
    if numbers(from) == numbers(to) {
        return Err(("to", "from and to must be different points"));
    }
    Ok(())
}
