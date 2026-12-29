//! Paints of the type `pattern`, which repeat the picture of another node (`nodeId`): where they
//! are, and which node that is once instances are expanded.
use crate::{Node, NodeKind};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The keys of a node's properties that a paint can be below.
const PAINTED: &[&str] = &["fill", "stroke", "states", "overrides"];

/// Calls `found` with every pattern in `value` that names a node, wherever in it that is, and with
/// the way there from `at` (`fill`, `stroke[1].color`).
pub(crate) fn each(value: &Value, at: &str, found: &mut dyn FnMut(&str, &str)) {
    match value {
        Value::Object(map) => {
            if let Some(id) = node_of(map) {
                found(at, id);
                return;
            }
            for (key, value) in map {
                if value.is_object() || value.is_array() {
                    each(value, &format!("{at}.{key}"), found);
                }
            }
        }
        Value::Array(items) => {
            for (i, value) in items.iter().enumerate() {
                if value.is_object() || value.is_array() {
                    each(value, &format!("{at}[{i}]"), found);
                }
            }
        }
        _ => {}
    }
}

/// [`each`] without the way there, which every node and scene is asked for.
pub(crate) fn repeated<'v>(value: &'v Value, found: &mut dyn FnMut(&'v str)) {
    match value {
        Value::Object(map) => match node_of(map) {
            Some(id) => found(id),
            None => map.values().for_each(|value| repeated(value, found)),
        },
        Value::Array(items) => items.iter().for_each(|value| repeated(value, found)),
        _ => {}
    }
}

/// The node that the paint `map` repeats, if it is a pattern.
fn node_of(map: &Map<String, Value>) -> Option<&str> {
    let is_pattern = map.get("type").is_some_and(|kind| kind == "pattern");
    map.get("nodeId")?.as_str().filter(|_| is_pattern)
}

/// The parts of a node's `props` that a pattern can be in, with their keys.
pub(crate) fn painted(props: &Value) -> impl Iterator<Item = (&'static str, &Value)> {
    let props = props.as_object();
    let value = move |key: &'static str| Some((key, props?.get(key)?));
    PAINTED.iter().filter_map(move |key| value(key))
}

/// Whether `props`, those of a node or a style's value, have a pattern.
pub(crate) fn has_pattern(props: &Value) -> bool {
    let mut any = false;
    // A fill style is a paint or a list of them.
    if props.is_array() || props.get("type").is_some() {
        repeated(props, &mut |_| any = true);
    }
    for (_, value) in painted(props) {
        repeated(value, &mut |_| any = true);
    }
    any
}

/// The node that `named` means for node `user`, of those that `exist`: in an instance the
/// instance's own copy (`card/dots` for `card/title`), from the innermost instance outward, else the
/// node of that ID.
pub(crate) fn meant(user: &str, named: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut around = Some(user);
    while let Some(prefix) = around {
        let id = format!("{prefix}/{named}");
        if exists(&id) {
            return Some(id);
        }
        around = prefix.rsplit_once('/').map(|(outer, _)| outer);
    }
    exists(named).then(|| named.to_owned())
}

/// Puts the IDs that the patterns of `nodes`, one frame's expanded nodes, mean in the place of
/// those they are written with. One that means none of them stays as it is and shows nothing.
pub(crate) fn place(nodes: &mut [Node]) {
    if !nodes.iter().any(|node| has_pattern(&node.props)) {
        return;
    }
    let ids: HashSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    for node in nodes.iter_mut().filter(|n| n.kind != NodeKind::Page) {
        let user = node.id.clone();
        let meant = |named: &str| meant(&user, named, |id| ids.contains(id));
        rename(&mut node.props, &meant);
    }
}

/// Gives every pattern in the painted parts of `props` the node that `meant` says for it.
pub(crate) fn rename(props: &mut Value, meant: &dyn Fn(&str) -> Option<String>) {
    rename_at(props, &|_, named| meant(named));
}

/// [`rename`] for the props of an instance too: `meant` also gets the node of the component that an
/// override is for, `""` for what is not in one.
pub(crate) fn rename_at(props: &mut Value, meant: &dyn Fn(&str, &str) -> Option<String>) {
    let Some(props) = props.as_object_mut() else {
        return;
    };
    for (key, value) in props
        .iter_mut()
        .filter(|(k, _)| PAINTED.contains(&k.as_str()))
    {
        match value.as_object_mut().filter(|_| key == "overrides") {
            Some(patches) => patches
                .iter_mut()
                .for_each(|(target, patch)| rename_in(patch, &|named| meant(target, named))),
            None => rename_in(value, &|named| meant("", named)),
        }
    }
}

fn rename_in(value: &mut Value, meant: &dyn Fn(&str) -> Option<String>) {
    match value {
        Value::Object(map) => match node_of(map).map(meant) {
            Some(None) => {}
            Some(Some(id)) => {
                map.insert("nodeId".into(), Value::String(id));
            }
            None => map.values_mut().for_each(|value| rename_in(value, meant)),
        },
        Value::Array(items) => items.iter_mut().for_each(|value| rename_in(value, meant)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_id_means_the_nearest_copy() {
        let ids = ["dots", "card/dots", "card/btn/dots", "card/btn", "other"];
        let meant = |user: &str, named: &str| meant(user, named, |id| ids.contains(&id));
        assert_eq!(meant("card/btn/label", "dots").unwrap(), "card/btn/dots");
        // The instance's own fill, which may be its master's.
        assert_eq!(meant("card/btn", "dots").unwrap(), "card/btn/dots");
        assert_eq!(meant("card/title", "dots").unwrap(), "card/dots");
        assert_eq!(meant("card/btn/label", "other").unwrap(), "other");
        assert_eq!(meant("title", "dots").unwrap(), "dots");
        assert_eq!(meant("title", "gone"), None);
    }

    #[test]
    fn patterns_are_found_where_paints_are() {
        let dots = |id: &str| json!({"type":"pattern","nodeId":id});
        let props = json!({"fill":dots("a"),"stroke":[{"color":"#fff"},{"color":dots("b")}],
            "states":{"hover":{"fill":dots("c")}},"overrides":{"x":{"fill":dots("d")}},
            "links":[{"to":"e"}],"name":dots("f")});
        let mut found = Vec::new();
        for (key, value) in painted(&props) {
            each(value, key, &mut |at, id| found.push(format!("{at} {id}")));
        }
        assert_eq!(
            found,
            [
                "fill a",
                "stroke[1].color b",
                "states.hover.fill c",
                "overrides.x.fill d"
            ]
        );
        assert!(has_pattern(&props) && has_pattern(&dots("a")));
        assert!(!has_pattern(&json!({"fill":{"type":"image","nodeId":"a"}})));
    }
}
