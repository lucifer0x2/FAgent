//! Shape and placement of a node's `responsive` list; per-width size checks live in layout.
use super::{scope::Resolver, values::number};
use crate::responsive::RESPONSIVE_KEYS;
use crate::{error::*, model::*};
use fagent_layout::{percentage, valid_breakpoint_width, MAX_BREAKPOINTS};
use serde_json::Value;

/// Checks a resolved list: at most 8 `{maxWidth, props}` entries with strictly increasing
/// integer thresholds, and entry values valid for the base keys they replace.
pub(super) fn check_responsive(list: &Value) -> Result<()> {
    let invalid = |field: String, message: &str| StorageError::validation(&field, message);
    let entries = list
        .as_array()
        .filter(|entries| entries.len() <= MAX_BREAKPOINTS)
        .ok_or_else(|| {
            invalid(
                "props.responsive".into(),
                "Responsive must be an array with at most 8 entries",
            )
        })?;
    let mut previous = 0;
    for (i, entry) in entries.iter().enumerate() {
        let field = format!("props.responsive[{i}]");
        let props = entry
            .as_object()
            .filter(|entry| entry.len() == 2)
            .and_then(|entry| entry.get("props"))
            .and_then(Value::as_object)
            .ok_or_else(|| invalid(field.clone(), "Each entry must contain maxWidth and props"))?;
        previous = entry["maxWidth"]
            .as_u64()
            .and_then(|width| u32::try_from(width).ok())
            .filter(|width| valid_breakpoint_width(*width, previous))
            .ok_or_else(|| {
                invalid(
                    format!("{field}.maxWidth"),
                    "maxWidth must be a strictly increasing integer in 1..100000",
                )
            })?;
        for (key, value) in props {
            let field = format!("{field}.props.{key}");
            match key.as_str() {
                "visible" if value.is_boolean() => {}
                "visible" => return Err(invalid(field, "Visible must be a boolean")),
                "x" | "y" => number(value, -100_000., 100_000., &field)?,
                "width" | "height" if matches!(value.as_str(), Some("fill" | "hug")) => {}
                "width" | "height" if value.as_str().and_then(percentage).is_some() => {}
                "width" | "height" if value.is_string() => {
                    return Err(invalid(
                        field,
                        "Use fill, hug or a literal decimal percentage from 0% to 100%",
                    ))
                }
                key if RESPONSIVE_KEYS.contains(&key) => number(value, 0., 100_000., &field)?,
                _ => {
                    return Err(invalid(
                        field,
                        "Entries may set only visible, x, y, width, height and min/max sizes",
                    ))
                }
            }
        }
    }
    Ok(())
}

/// The first entry of `list` that sets a position, as `(index, "x" | "y")`.
pub(super) fn position_entry(list: &Value) -> Option<(usize, &'static str)> {
    let entries = list.as_array().into_iter().flatten().enumerate();
    entries
        .filter_map(|(i, entry)| {
            let key = ["x", "y"]
                .into_iter()
                .find(|key| entry["props"].get(key).is_some())?;
            Some((i, key))
        })
        .next()
}

impl Resolver<'_> {
    /// Checks the list's shape and placement. A non-empty list on a plain root frame is
    /// rejected (its box is the viewport); a component root and a page-level instance
    /// (both scene roots when rendered alone) take entries without `x`/`y`.
    pub(super) fn check_responsive_node(&self, n: &Node, list: &Value) -> Result<()> {
        let parent = n.parent_id.as_ref().and_then(|id| self.find(id));
        let page_child = parent.is_some_and(|p| p.kind == NodeKind::Page);
        // An instance is validated as its placed root frame, under the authored id.
        let instance = self
            .lookup
            .node(&n.id)
            .is_some_and(|authored| authored.kind == NodeKind::Instance);
        let component = n.props.get("component").is_some();
        let empty = list.as_array().is_some_and(Vec::is_empty);
        if n.kind == NodeKind::Frame && page_child && !component && !instance && !empty {
            return Err(StorageError::validation(
                "props.responsive",
                "A root frame's box is the viewport; put responsive on its children",
            ));
        }
        check_responsive(list)?;
        let message = if component && page_child {
            "Position belongs to each instance; component root entries cannot set x or y"
        } else if instance && page_child {
            "A page-level instance is a scene root; its entries cannot set x or y"
        } else {
            return Ok(());
        };
        match position_entry(list) {
            Some((i, key)) => Err(StorageError::validation(
                &format!("props.responsive[{i}].props.{key}"),
                message,
            )),
            None => Ok(()),
        }
    }
}
