//! Root frame size: a numeric width, and a numeric height or `hug`. A hug root's height is
//! its stacked content, so every layout rule (base and breakpoints) must be a row or column;
//! free children never size their parent.
use super::breakpoints;
use crate::error::*;
use serde_json::{Map, Value};

fn width_error() -> StorageError {
    StorageError::validation("width", "Root frames require a numeric width")
}

fn height_error() -> StorageError {
    let message = "Root frames require a numeric height or \"hug\"";
    StorageError::validation("height", message)
}

/// The error `e` of the size checks a root frame shares with other nodes, in a root frame's
/// own words when it is about a size word: the shared ones offer `fill`, `hug` or a percentage,
/// which a root frame refuses. Only the message changes.
pub(super) fn in_root_words(e: StorageError, p: &Map<String, Value>) -> StorageError {
    let word = |key: &str| p.get(key).filter(|size| size.is_string());
    match e.field.as_deref() {
        Some("width") if word("width").is_some() => width_error(),
        Some("height") if word("height").is_some_and(|size| size != "hug") => height_error(),
        _ => e,
    }
}

/// Checks resolved props of a frame placed directly under a page that is not a component.
pub(super) fn check_root_size(p: &Map<String, Value>) -> Result<()> {
    if !p.get("width").is_some_and(Value::is_number) {
        return Err(width_error());
    }
    match p.get("height") {
        Some(height) if height.is_number() => Ok(()),
        Some(height) if height == "hug" => {
            let stacks = match p.get("layout").and_then(Value::as_object) {
                Some(layout) => breakpoints::rules(layout)?
                    .into_iter()
                    .all(|rule| matches!(rule["mode"].as_str(), Some("row" | "column"))),
                None => false,
            };
            if stacks {
                Ok(())
            } else {
                Err(StorageError::validation(
                    "height",
                    "Root height hug requires a row or column layout in every rule",
                ))
            }
        }
        _ => Err(height_error()),
    }
}
