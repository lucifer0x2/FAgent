//! Context variants contain only keys that differ from the resting resolved value.
use serde::Deserialize;
use serde_json::{Map, Value};

pub(super) fn requested(req: &super::ReadRequest) -> bool {
    req.states_mode.as_deref() == Some("resolved")
        && req
            .properties
            .as_ref()
            .is_none_or(|f| f.iter().any(|k| k == "states"))
}

pub(super) fn differing(props: &Value, kind: &fagent_storage::NodeKind) -> Option<Value> {
    let states = props.get("states")?.as_object()?;
    Some(Value::Object(
        states
            .iter()
            .map(|(name, state)| {
                let overrides = state
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(key, value)| {
                        let default = match key.as_str() {
                            "opacity" => Value::from(1),
                            "radius" | "cornerSmoothing" => Value::from(0),
                            "shadow" | "effects" => Value::Array(Vec::new()),
                            "blendMode" => Value::from("normal"),
                            "fill" if *kind == fagent_storage::NodeKind::Text => {
                                Value::from("#182230")
                            }
                            _ => Value::Null,
                        };
                        let resting = props.get(*key).unwrap_or(&default);
                        if resting.is_number() && value.is_number() {
                            resting.as_f64() != value.as_f64()
                        } else if *key == "shadow" {
                            normalized_shadow(resting) != normalized_shadow(value)
                        } else {
                            resting != *value
                        }
                    })
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect::<Map<_, _>>();
                (name.clone(), Value::Object(overrides))
            })
            .collect(),
    ))
}

/// Shadow layers with their defaults filled in, so `{"y":8}` equals `{"x":0,"y":8.0}`; a
/// list that does not parse stays as authored and compares structurally.
fn normalized_shadow(value: &Value) -> Value {
    Vec::<fagent_layout::Shadow>::deserialize(value)
        .ok()
        .and_then(|layers| serde_json::to_value(layers).ok())
        .unwrap_or_else(|| value.clone())
}

#[cfg(test)]
mod tests {
    use super::differing;
    use fagent_storage::NodeKind;
    use serde_json::json;

    #[test]
    fn equivalent_state_shadow_is_not_reported_as_differing() {
        let props = json!({"shadow":[{"y":8,"color":"#000"}],"states":{
            "focus":{"shadow":[{"x":0,"y":8.0,"color":"#000","inset":false}]},
            "hover":{"shadow":[{"y":8,"blur":2,"color":"#000"}]},
            "pressed":{"shadow":[]}}});
        let states = differing(&props, &NodeKind::Rectangle).unwrap();
        assert_eq!(states["focus"], json!({}));
        assert_eq!(states["hover"]["shadow"][0]["blur"], 2);
        assert_eq!(states["pressed"]["shadow"], json!([]));
        // No resting shadow equals an empty state list.
        let bare = json!({"states":{"focus":{"shadow":[]}}});
        assert_eq!(
            differing(&bare, &NodeKind::Frame).unwrap()["focus"],
            json!({})
        );
    }
}
