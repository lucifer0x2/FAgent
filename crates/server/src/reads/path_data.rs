//! Path data in tree reads (Task 61). A vector holds up to 16 KiB of it, which hardly any reader
//! of a design wants, so every form of `get_design_context`, `get_outline` and `get_subtree`
//! leaves `path` out and says how much there is, unless `properties` names it. `find_nodes` and
//! `get_changes` return what they are asked for and do not come here.
use fagent_storage::Node;
use serde_json::{json, Value};

pub(super) const KEY: &str = "path";

/// Whether a read with this `properties` filter returns path data.
fn asked(properties: Option<&Vec<String>>) -> bool {
    properties.is_some_and(|keys| keys.iter().any(|key| key == KEY))
}

/// The bytes of all path data of `node`, and the number of entries of a list. `None` when it has
/// none or `properties` asks for it.
fn left_out(node: &Node, properties: Option<&Vec<String>>) -> Option<(usize, Option<usize>)> {
    match node.props.get(KEY).filter(|_| !asked(properties))? {
        Value::String(d) => Some((d.len(), None)),
        Value::Array(entries) => {
            let data = entries.iter().filter_map(|entry| entry["d"].as_str());
            Some((data.map(str::len).sum(), Some(entries.len())))
        }
        _ => None,
    }
}

/// Takes the path data of `node` out of its JSON form and puts `pathBytes`, and `pathParts` for
/// a list, beside `props`. An instance of an icon has path data in its resolved props only: it goes
/// too, and the size stands at the icon.
pub(super) fn omit(value: &mut Value, node: &Node, properties: Option<&Vec<String>>) {
    if asked(properties) {
        return;
    }
    for field in ["props", "resolvedProps"] {
        if let Some(props) = value.get_mut(field).and_then(Value::as_object_mut) {
            props.remove(KEY);
        }
    }
    let Some((bytes, parts)) = left_out(node, properties) else {
        return;
    };
    value["pathBytes"] = json!(bytes);
    if let Some(parts) = parts {
        value["pathParts"] = json!(parts);
    }
}

/// The same for the comment of an OCD line: `path=45B`, or `path=614B/6` for six entries. No
/// line reads as path data, so a pasted one fails and says how to copy the node.
pub(super) fn fact(node: &Node, properties: Option<&Vec<String>>) -> Option<String> {
    let (bytes, parts) = left_out(node, properties)?;
    let parts = parts.map_or(String::new(), |parts| format!("/{parts}"));
    Some(format!("{KEY}={bytes}B{parts}"))
}
