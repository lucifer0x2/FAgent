//! `rotate`, `flip` and `repeat`: how a layer is put where it is seen. Layout knows nothing of them.
use super::{scope::Resolver, values::number};
use crate::{error::*, model::NodeKind};
use fagent_layout::{MAX_REPEATS, MAX_STEP, MAX_TURN};
use serde_json::{Map, Value};

/// In an override it takes away what the component has.
const NONE: &str = "none";

/// The keys of this file.
const KEYS: &[&str] = &["rotate", "flip", "repeat"];

const REPEATS: &str =
    "{type:\"linear\", count, offset:[x, y]} or {type:\"radial\", count, center?, angle?}";

impl Resolver<'_> {
    pub(super) fn resolve_repeat(&self, repeat: &mut Value) -> Result<()> {
        let resolve = |v: &mut Value, kind: &str, at: &str| -> Result<()> {
            if v.is_object() {
                *v = self.resolve_value(v, kind).map_err(|mut e| {
                    e.field = Some(format!("repeat.{at}"));
                    e
                })?;
            }
            Ok(())
        };
        if let Some(v) = repeat.get_mut("angle") {
            resolve(v, "number", "angle")?;
        }
        // Whole, as a scene has it, for what writes every number with a point.
        if let Some(count) = repeat.get_mut("count") {
            let whole = count.as_f64().filter(|n| n.fract() == 0.0 && *n > 0.0);
            if let Some(whole) = whole.filter(|n| *n <= MAX_REPEATS.into()) {
                *count = Value::from(whole as u32);
            }
        }
        let offset = repeat.get_mut("offset").and_then(Value::as_array_mut);
        for (k, v) in offset.into_iter().flatten().enumerate() {
            resolve(v, "dimension", &format!("offset[{k}]"))?;
        }
        Ok(())
    }
}

pub(super) fn rotate(v: &Value) -> Result<()> {
    let most = f64::from(MAX_TURN);
    number(v, -most, most, "rotate").map_err(|_| {
        let message = format!("rotate is a number of degrees -{most}..{most}, clockwise, or a number token; 90 and not \"90deg\"");
        StorageError::validation("rotate", &message)
    })
}

pub(super) fn flip(v: &Value) -> Result<()> {
    let name = v.as_str().unwrap_or_default();
    if matches!(name, "x" | "y" | "xy") || name == NONE {
        return Ok(());
    }
    let hint = match name.to_ascii_lowercase().as_str() {
        "horizontal" | "h" | "horizontally" | "left" | "right" => ". Did you mean 'x'?",
        "vertical" | "v" | "vertically" | "top" | "bottom" => ". Did you mean 'y'?",
        "both" | "yx" | "x y" => ". Did you mean 'xy'?",
        _ => "",
    };
    let message = format!("flip is \"x\" (left and right change places), \"y\" (top and bottom), \"xy\" or \"{NONE}\"{hint}");
    Err(StorageError::validation("flip", &message))
}

pub(super) fn repeat(v: &Value) -> Result<()> {
    let bad =
        |at: &str, message: &str| Err(StorageError::validation(&format!("repeat{at}"), message));
    if v == NONE {
        return Ok(());
    }
    let Some(own) = v.as_object() else {
        return bad("", &format!("repeat is {REPEATS}, or \"{NONE}\""));
    };
    let keys: &[&str] = match own.get("type").and_then(Value::as_str) {
        Some("linear") => &["type", "count", "offset"],
        Some("radial") => &["type", "count", "center", "angle"],
        _ => return bad(".type", &format!("A repeat is {REPEATS}")),
    };
    if let Some(key) = own.keys().find(|key| !keys.contains(&key.as_str())) {
        let message = format!("Unsupported key; this repeat takes {}", keys.join(", "));
        return bad(&format!(".{key}"), &message);
    }
    let count = own.get("count").and_then(Value::as_f64);
    if !count.is_some_and(|n| n.fract() == 0.0 && (2.0..=MAX_REPEATS.into()).contains(&n)) {
        let message = format!("count is a whole number 2..{MAX_REPEATS}, with the node itself");
        return bad(".count", &message);
    }
    let pair = |key: &str, most: f64| match own.get(key).and_then(Value::as_array) {
        Some(list) => list.len() == 2 && list.iter().all(|v| number(v, -most, most, "").is_ok()),
        None => false,
    };
    if keys.contains(&"offset") && !pair("offset", MAX_STEP.into()) {
        let message = format!("offset is [x, y], the way from one to the next: px -{MAX_STEP}..{MAX_STEP} or dimension tokens");
        return bad(".offset", &message);
    }
    if own.contains_key("center") && !pair("center", 100.0) {
        return bad(
            ".center",
            "center is [x, y] in parts of the box, -100..100: [0.5, 0.5] is its middle",
        );
    }
    if let Some(angle) = own.get("angle") {
        let most = f64::from(MAX_TURN);
        if number(angle, -most, most, "").is_err() {
            let message = format!("angle is a number of degrees -{most}..{most} from one to the next; without it they go around once");
            return bad(".angle", &message);
        }
    }
    Ok(())
}

/// A frame on a page is the screen itself: there is nothing around it to turn it in.
pub(super) fn not_on_a_page(props: &Map<String, Value>, kind: &NodeKind) -> Result<()> {
    let is_set = |key: &&&str| {
        let none = |v: &Value| v == NONE || v.as_f64() == Some(0.0);
        props.get(**key).is_some_and(|v| !none(v))
    };
    let Some(key) = KEYS.iter().find(is_set) else {
        return Ok(());
    };
    let message = format!(
        "A {} on a page is not turned or repeated; give {key} to a layer in it",
        kind.as_str()
    );
    Err(StorageError::validation(key, &message))
}
