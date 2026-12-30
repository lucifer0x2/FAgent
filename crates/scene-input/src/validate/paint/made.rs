//! Paints that pictures are made for: noise, another node repeated, a mesh of colors.
use super::super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::{GRAIN, MAX_GAP, MAX_MESH_POINTS, MAX_NOISE_COLORS};
use serde_json::{Map, Value};

/// The keys that take a token of a type.
const NUMBERS: &[(&str, &str)] = &[
    ("size", "dimension"),
    ("gap", "dimension"),
    ("density", "number"),
    ("scale", "number"),
];

impl Resolver<'_> {
    pub(super) fn resolve_made(&self, resolved: &mut Value, field: &str) -> Result<()> {
        let at = |key: String, mut e: StorageError| {
            e.field = Some(format!("{field}.{key}"));
            e
        };
        for &(key, kind) in NUMBERS {
            if let Some(v) = resolved.get_mut(key).filter(|v| v.is_object()) {
                *v = self.resolve_value(v, kind).map_err(|e| at(key.into(), e))?;
            }
        }
        let colors = resolved.get_mut("colors").and_then(Value::as_array_mut);
        for (i, color) in colors.into_iter().flatten().enumerate() {
            let own = |e| at(format!("colors[{i}]"), e);
            *color = self.resolve_value(color, "color").map_err(own)?;
        }
        let points = resolved.get_mut("points").and_then(Value::as_array_mut);
        for (i, point) in points.into_iter().flatten().enumerate() {
            if let Some(color) = point.as_array_mut().filter(|p| p.len() == 3) {
                let own = |e| at(format!("points[{i}]"), e);
                color[2] = self.resolve_value(&color[2], "color").map_err(own)?;
            }
        }
        Ok(())
    }
}

/// `o` is one of them and has only keys that it takes. Which node a pattern may repeat is checked at
/// the end of a batch ([`super::super::patterns`]).
pub(super) fn check(o: &Map<String, Value>, field: &str) -> Result<()> {
    let bad =
        |key: &str, message: &str| StorageError::validation(&format!("{field}.{key}"), message);
    let within = |key: &str, min: f32, max: f32| match o.get(key) {
        Some(v) if number(v, min.into(), max.into(), key).is_err() => {
            Err(bad(key, &format!("Expected a number {min}..{max}")))
        }
        _ => Ok(()),
    };
    match o["type"].as_str() {
        Some("noise") => {
            within("size", *GRAIN.start(), *GRAIN.end())?;
            within("density", 0., 1.)?;
            if let Some(seed) = o.get("seed") {
                if seed.as_u64().is_none_or(|seed| seed > u32::MAX.into()) {
                    return Err(bad("seed", "Seed is a whole number 0..4294967295"));
                }
            }
            match o.get("colors") {
                Some(colors) => check_colors(colors, 1..=MAX_NOISE_COLORS, &bad),
                None => Ok(()),
            }
        }
        Some("pattern") => {
            let named = o.get("nodeId").and_then(Value::as_str);
            if !named.is_some_and(valid_id) {
                let message = "A pattern needs the nodeId of an authored node to repeat";
                return Err(bad("nodeId", message));
            }
            within("scale", 0.01, 100.)?;
            within("gap", 0., MAX_GAP)?;
            let offset = o.get("offset").map(|offset| offset.as_str());
            if !matches!(offset, None | Some(Some("row" | "column"))) {
                let message =
                    "Pattern offset is row or column: every other one is half a tile further on";
                return Err(bad("offset", message));
            }
            Ok(())
        }
        _ => check_points(o.get("points"), &bad),
    }
}

/// `colors[i]` in errors, like the points of a mesh.
pub(in super::super) fn check_colors(
    colors: &Value,
    count: std::ops::RangeInclusive<usize>,
    bad: &dyn Fn(&str, &str) -> StorageError,
) -> Result<()> {
    let list = colors.as_array().filter(|list| count.contains(&list.len()));
    let list = list.ok_or_else(|| {
        let (least, most) = (count.start(), count.end());
        bad("colors", &format!("Colors are a list of {least} to {most}"))
    })?;
    for (i, value) in list.iter().enumerate() {
        color(value).map_err(|e| bad(&format!("colors[{i}]"), &e.message))?;
    }
    Ok(())
}

fn check_points(points: Option<&Value>, bad: &dyn Fn(&str, &str) -> StorageError) -> Result<()> {
    let list = points.and_then(Value::as_array);
    let list = list.filter(|list| (3..=MAX_MESH_POINTS).contains(&list.len()));
    let list = list.ok_or_else(|| {
        let message = "Mesh points are 3 to 16 [x 0..1, y 0..1, color], placed in parts of the box";
        bad("points", message)
    })?;
    for (i, point) in list.iter().enumerate() {
        let key = format!("points[{i}]");
        let point = point.as_array().filter(|p| p.len() == 3);
        let part = |v: &Value| number(v, 0., 1., "").is_ok();
        let placed = point.filter(|p| part(&p[0]) && part(&p[1]));
        let [_, _, own] = placed.map(Vec::as_slice).unwrap_or_default() else {
            return Err(bad(&key, "A mesh point is [x 0..1, y 0..1, color]"));
        };
        color(own).map_err(|e| bad(&key, &e.message))?;
    }
    Ok(())
}
