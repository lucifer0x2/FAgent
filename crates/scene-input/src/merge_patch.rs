//! `update_node` with `merge:true`: an RFC 7386 JSON merge patch of the node's props. Objects
//! merge key by key, `null` deletes a key, and any other value (arrays included) replaces.
//! A patch object holding `tokenId`, `styleId` or `type` is a value (a reference or a
//! gradient), not a record, so it replaces the stored value instead of mixing with it. A
//! `textDecoration` with a `line` is one, too ([`under_look`]).
use serde_json::{json, Map, Value};

/// Keys that make an object one atomic value.
const VALUE_KEYS: [&str; 3] = ["tokenId", "styleId", "type"];

/// Merges `patch` into the stored top-level props.
pub fn merge_props(stored: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (key, value) in patch {
        if value.is_null() {
            stored.remove(key);
            continue;
        }
        let target = stored.entry(key.clone()).or_insert(Value::Null);
        if let ("textDecoration", Some(look)) = (key.as_str(), value.as_object()) {
            under_look(target, look);
        }
        merge(target, value);
    }
}

/// Makes a stored `textDecoration` what the keys of `patch` go into, in an override as in a merge
/// patch. One that has a `line` is a look of its own, and nothing of the stored one shows through; one
/// without changes the look that is there.
pub(crate) fn under_look(stored: &mut Value, patch: &Map<String, Value>) {
    if patch.get("line").is_some_and(|line| !line.is_null()) {
        *stored = json!({});
    } else {
        line_as_look(stored);
    }
}

/// A `textDecoration` that is a string is the `line` of a look without anything else.
pub fn line_as_look(decoration: &mut Value) {
    if decoration.is_string() {
        *decoration = json!({"line": decoration.take()});
    }
}

/// True for a record that a merge patch merges into: an object that is not a value.
pub fn merges(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|fields| !VALUE_KEYS.iter().any(|key| fields.contains_key(*key)))
}

fn merge(target: &mut Value, patch: &Value) {
    match patch.as_object() {
        Some(fields) if merges(patch) => {
            if !target.is_object() {
                *target = Value::Object(Map::new());
            }
            merge_props(target.as_object_mut().expect("set above"), fields);
        }
        _ => *target = patch.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merged(stored: Value, patch: Value) -> Value {
        let mut stored = stored.as_object().unwrap().clone();
        merge_props(&mut stored, patch.as_object().unwrap());
        Value::Object(stored)
    }

    #[test]
    fn records_merge_nulls_delete_and_values_replace() {
        let stored = json!({"name":"Card","layout":{"mode":"column","gap":4,"padding":[8,8]},
            "overrides":{"ph":{"text":"x","fill":{"styleId":"s"}},"title":{"text":"T"}},
            "fill":{"type":"linear","angle":90,"stops":[]}});
        let patch = json!({"layout":{"gap":8,"padding":[4]},"name":null,
            "overrides":{"ph":{"fill":{"tokenId":"pri"}}},"fill":"#fff"});
        assert_eq!(
            merged(stored, patch),
            json!({"layout":{"mode":"column","gap":8,"padding":[4]},
                "overrides":{"ph":{"text":"x","fill":{"tokenId":"pri"}},"title":{"text":"T"}},
                "fill":"#fff"})
        );
    }

    #[test]
    fn a_decoration_with_a_line_replaces_and_one_without_changes_it() {
        let after = |stored: Value, patch: Value| {
            let of = |look: Value| json!({"overrides":{"t":{"textDecoration":look}}});
            let mut merged = merged(of(stored), of(patch));
            merged["overrides"]["t"]["textDecoration"].take()
        };
        let wavy = json!({"line":"underline","style":"wavy","thickness":4});
        let thick = json!({"line":"underline","thickness":4});
        assert_eq!(after(wavy.clone(), json!({"style":null})), thick);
        assert_eq!(
            after(wavy.clone(), json!({"line":"line-through","color":null})),
            json!({"line":"line-through"})
        );
        assert_eq!(after(wavy.clone(), json!("underline")), "underline");
        let red = json!({"color":"#f00"});
        assert_eq!(
            after(json!("underline"), red.clone()),
            json!({"line":"underline","color":"#f00"})
        );
        assert_eq!(after(json!({}), red.clone()), red);
        // Only the line goes: what is left is a change of another look.
        assert_eq!(
            after(wavy, json!({"line":null})),
            json!({"style":"wavy","thickness":4})
        );
    }

    #[test]
    fn a_missing_or_scalar_target_becomes_the_patched_record() {
        let patch = json!({"stroke":{"color":"#000","dash":null},"layout":{"gap":2}});
        assert_eq!(
            merged(json!({"stroke":"none"}), patch),
            json!({"stroke":{"color":"#000"},"layout":{"gap":2}})
        );
    }
}
