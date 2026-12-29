//! `textPath`: a text of one line that runs along a path, in a box that is there without it.
use super::{values::*, vector::quoted};
use crate::error::*;
use fagent_layout::TextPathInput;
use serde_json::{Map, Value};

const KEYS: [&str; 3] = ["path", "viewBox", "start"];

/// Checks its value.
pub(super) fn check(value: &Value) -> Result<()> {
    let entries = value.as_object().ok_or_else(|| {
        StorageError::validation(
            "textPath",
            "textPath is an object {path, viewBox?, start?}, for example {\"path\":\"M0 60Q100 0 200 60\"}",
        )
    })?;
    if let Some(key) = entries.keys().find(|key| !KEYS.contains(&key.as_str())) {
        let field = format!("textPath.{}", quoted(key));
        let message = "Unsupported key; textPath takes path, viewBox and start. textAlign places the text on it";
        return Err(StorageError::validation(&field, message));
    }
    if let Some(view_box) = entries.get("viewBox") {
        super::vector::view_box(view_box, "textPath.viewBox")?;
    }
    if let Some(start) = entries.get("start") {
        number(start, 0., 1., "textPath.start").map_err(|_| {
            let message =
                "start is the share of the path, 0 to 1, that is left free before the text";
            StorageError::validation("textPath.start", message)
        })?;
    }
    let input: TextPathInput = serde_json::from_value(value.clone()).map_err(|_| {
        StorageError::validation("textPath.path", "textPath requires path, its SVG path data")
    })?;
    let wrong = |message: String| StorageError::validation("textPath.path", &message);
    input.check().map_err(wrong)
}

/// Checks the resolved `props` of a text that has one: what could not be laid out or would do nothing.
pub(super) fn check_text(props: &Map<String, Value>) -> Result<()> {
    if !props.contains_key("textPath") {
        return Ok(());
    }
    let refuse = |field: &str, message: &str| Err(StorageError::validation(field, message));
    let sides = ["width", "height"];
    let is_open = |side: Option<&Value>| side.is_none_or(|side| side == "hug");
    if let Some(side) = sides.into_iter().find(|side| is_open(props.get(*side))) {
        return refuse(side, "A text with textPath has nothing to hug: give it a width and a height, the box that the path is placed in");
    }
    let entries = props.get("responsive").and_then(Value::as_array);
    for (i, entry) in entries.into_iter().flatten().enumerate() {
        if let Some(side) = sides.into_iter().find(|side| entry["props"][side] == "hug") {
            let field = format!("props.responsive[{i}].props.{side}");
            return refuse(&field, "A text with textPath has nothing to hug");
        }
    }
    if props
        .get("text")
        .and_then(Value::as_str)
        .is_some_and(|text| text.contains(['\n', '\r']))
    {
        return refuse("text", "A text with textPath is one line: leave out the line break, or use a text for each line");
    }
    let straight = "Not with textPath, along which a text is one line; it is as long as the path";
    if let Some(key) = ["maxLines", "textOverflow"]
        .into_iter()
        .find(|key| props.contains_key(*key))
    {
        return refuse(key, straight);
    }
    let line = props
        .get("textDecoration")
        .map(|look| look.get("line").unwrap_or(look));
    if line.is_some_and(|line| line != "none") {
        return refuse("textDecoration", "A text with textPath has no underline: draw one as a vector with the same path and a stroke");
    }
    Ok(())
}
