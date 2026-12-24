//! Per-node `responsive` patches: `[{maxWidth, props}]`, selected like `layout.breakpoints`
//! (the first entry whose `maxWidth` is at or above the render viewport width wins; above
//! every threshold the base props apply). Applied once at the scene input boundary.
use serde_json::{json, Map, Value};

/// Keys an entry's `props` may set; they replace the node's base values.
pub const RESPONSIVE_KEYS: [&str; 9] = [
    "visible",
    "x",
    "y",
    "width",
    "height",
    "minWidth",
    "maxWidth",
    "minHeight",
    "maxHeight",
];

/// The thresholds of an authored `responsive` list (`Null` when absent), skipping
/// malformed entries.
pub fn thresholds(list: &Value) -> impl Iterator<Item = u32> + '_ {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["maxWidth"].as_u64())
        .filter_map(|width| u32::try_from(width).ok())
}

/// The entry patch selected at `width`, if any.
fn selected(props: &Map<String, Value>, width: f64) -> Option<&Map<String, Value>> {
    props
        .get("responsive")?
        .as_array()?
        .iter()
        .find(|entry| entry["maxWidth"].as_f64().is_some_and(|max| width <= max))?
        .get("props")?
        .as_object()
}

/// Merges the entry selected at `width` over the base keys; the list stays.
pub fn patch(props: &mut Map<String, Value>, width: f64) {
    if let Some(entry) = selected(props, width).cloned() {
        props.extend(entry);
    }
}

/// The scene input boundary: patch at `width` (`None` for the scene root, whose box is
/// the viewport), drop the list, and mirror `visible:false` as zero opacity, as
/// resolution does for nodes without a list.
pub fn apply(props: &mut Map<String, Value>, width: Option<f64>) {
    if !props.contains_key("responsive") {
        return;
    }
    if let Some(width) = width {
        patch(props, width);
    }
    props.remove("responsive");
    if props.get("visible") == Some(&Value::Bool(false)) {
        props.insert("opacity".into(), json!(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn applied(value: Value, width: Option<f64>) -> Value {
        let mut map = props(value);
        apply(&mut map, width);
        Value::Object(map)
    }

    const LIST: &str = r#"[{"maxWidth":400,"props":{"width":100}},
        {"maxWidth":600,"props":{"width":200,"visible":false}}]"#;

    fn node() -> Value {
        json!({"width":300,"opacity":0.5,"responsive":serde_json::from_str::<Value>(LIST).unwrap()})
    }

    #[test]
    fn first_inclusive_entry_wins_and_the_base_applies_above() {
        assert_eq!(
            applied(node(), Some(400.)),
            json!({"width":100,"opacity":0.5})
        );
        assert_eq!(
            applied(node(), Some(600.)),
            json!({"width":200,"opacity":0,"visible":false})
        );
        assert_eq!(
            applied(node(), Some(601.)),
            json!({"width":300,"opacity":0.5})
        );
    }

    #[test]
    fn an_entry_restores_visibility_over_a_hidden_base() {
        let base = json!({"visible":false,"opacity":0.4,
            "responsive":[{"maxWidth":600,"props":{"visible":true}}]});
        assert_eq!(
            applied(base.clone(), Some(500.)),
            json!({"visible":true,"opacity":0.4})
        );
        assert_eq!(
            applied(base, Some(700.)),
            json!({"visible":false,"opacity":0})
        );
    }

    #[test]
    fn the_scene_root_only_drops_its_list() {
        assert_eq!(applied(node(), None), json!({"width":300,"opacity":0.5}));
        let plain = json!({"width":1,"visible":false,"opacity":0});
        assert_eq!(applied(plain.clone(), Some(1.)), plain);
    }

    #[test]
    fn thresholds_skip_malformed_entries() {
        let value = json!({"responsive":[{"maxWidth":5},{"maxWidth":"x"},{"maxWidth":9}]});
        assert_eq!(thresholds(&value["responsive"]).collect::<Vec<_>>(), [5, 9]);
    }
}
