use super::{apply, STATE_SHADOW_INVALID};
use serde_json::{json, Value};

fn scene(state_props: Value, resting: Value, visible: bool) -> Value {
    let mut scene = json!({"diagnostics":[],"nodes":[{"id":"a","opacity":1,"shadow":resting}]});
    let input = json!({"state":"focus","nodes":[{"id":"a",
        "props":{"visible":visible,"states":{"focus":state_props}}}]});
    apply(&mut scene, &input);
    scene
}

fn run(state_props: Value, resting: Value, visible: bool) -> Value {
    scene(state_props, resting, visible)["nodes"][0].clone()
}

#[test]
fn invalid_state_shadow_keeps_the_resting_shadow_and_reports_it() {
    let resting = json!([{"x":0.,"y":2.,"blur":4.,"spread":0.,"color":"#123","inset":false}]);
    for bad in [
        json!({"shadow":[{"y":8}]}),
        json!({"shadow":{"y":8,"color":"#000"}}),
        json!({"shadow":[{"y":8,"color":"#000","offsetX":1}]}),
        json!({"shadow":[{"blur":-1,"color":"#000"}]}),
        json!({"shadow":[{"color":{"tokenId":"unresolved"}}]}),
        json!({"shadow":vec![json!({"color":"#000"}); 9]}),
    ] {
        let out = scene(bad.clone(), resting.clone(), true);
        assert_eq!(out["nodes"][0]["shadow"], resting, "{bad}");
        assert_eq!(out["diagnostics"], json!([STATE_SHADOW_INVALID]), "{bad}");
    }
}

#[test]
fn state_shadow_replaces_resting_layers_with_normalized_defaults() {
    let node = run(
        json!({"shadow":[{"y":8,"color":"#000"},{"inset":true,"spread":2,"color":"#fff"}]}),
        json!([{"x":0.,"y":2.,"blur":4.,"spread":0.,"color":"#123","inset":false}]),
        true,
    );
    assert_eq!(
        node["shadow"],
        json!([
            {"x":0.,"y":8.,"blur":0.,"spread":0.,"color":"#000","inset":false},
            {"x":0.,"y":0.,"blur":0.,"spread":2.,"color":"#fff","inset":true}
        ])
    );
}

#[test]
fn empty_state_shadow_removes_the_resting_shadow() {
    let node = run(
        json!({"shadow":[]}),
        json!([{"x":0.,"y":2.,"blur":4.,"spread":0.,"color":"#123","inset":false}]),
        true,
    );
    assert!(node.get("shadow").is_none(), "{node}");
}

#[test]
fn hidden_node_keeps_zero_opacity_with_a_state_shadow() {
    let node = run(json!({"shadow":[{"y":8,"color":"#000"}]}), json!([]), false);
    assert_eq!(node["opacity"], json!(0));
    assert_eq!(node["shadow"][0]["y"], json!(8.));
}

fn state_stroke(dash: Value) -> Value {
    let mut scene = json!({"nodes":[{"id":"b"}],"diagnostics":[]});
    let stroke = json!({"color":"#000","width":2,"dash":dash});
    let input = json!({"state":"hover",
        "nodes":[{"id":"b","props":{"states":{"hover":{"stroke":stroke}}}}]});
    apply(&mut scene, &input);
    scene["nodes"][0]["stroke"].take()
}

#[test]
fn a_state_stroke_keeps_its_dash_and_null_or_empty_means_solid() {
    let c = "#000";
    let solid = json!({"color":[c,c,c,c],"width":[2,2,2,2],"align":"inside"});
    let mut dashed = solid.clone();
    dashed["dash"] = json!([4, 2]);
    assert_eq!(state_stroke(json!([4, 2])), dashed);
    assert_eq!(state_stroke(Value::Null), solid);
    assert_eq!(state_stroke(json!([])), solid);
}
