//! `op` of a path's entries and `taper` of a stroke, from the authored props to the scene.
use fagent_layout::*;
use serde_json::{Value, json};

fn vector(props: Value) -> Result<Scene, LayoutError> {
    let mut all = json!({"path":"M0 0h24v24z"});
    all.as_object_mut()
        .unwrap()
        .extend(props.as_object().unwrap().clone());
    let nodes = json!([{"id":"f","kind":"frame","props":{"layout":{"mode":"column"}}},
        {"id":"n","parentId":"f","kind":"vector","props":all}]);
    let input = json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f",
        "viewport":{"width":300,"height":200},"nodes":nodes});
    let step = compute(
        &serde_json::from_value(input).unwrap(),
        &MeasureCache::new(),
    )?;
    let LayoutStep::Ready { scene } = step else {
        panic!("nothing to measure")
    };
    Ok(scene)
}

fn field(scene: &Scene, name: &str) -> Value {
    serde_json::to_value(&scene.nodes[1]).unwrap()[name].take()
}

fn refusal(result: Result<Scene, LayoutError>) -> String {
    result.map(|_| ()).unwrap_err().message
}

#[test]
fn a_taper_is_in_the_scene_where_it_changes_the_width() {
    let stroke = |stroke: Value| {
        field(&vector(json!({"stroke":stroke})).unwrap(), "vector")["stroke"].take()
    };
    let taper = json!([1.0, 0.25]);
    assert_eq!(
        stroke(json!({"color":"#111","taper":taper}))["taper"],
        taper
    );
    assert!(
        stroke(json!({"color":"#111","taper":[1, 1]}))
            .get("taper")
            .is_none()
    );
    // An entry takes the vector's, and an even one of its own instead.
    let path = json!([{"d":"M0 0h9"}, {"d":"M0 0h9","stroke":{"taper":[1, 1]}},
        {"d":"M0 0h9","stroke":{"taper":[1, 1],"dash":[2, 2]}}]);
    let scene = vector(json!({"path":path,"stroke":{"color":"#111","taper":taper}})).unwrap();
    let vector = scene.nodes[1].vector.as_ref().unwrap();
    let tapers: Vec<_> = vector
        .paints()
        .map(|part| part.stroke.unwrap().taper)
        .collect();
    assert_eq!(tapers, [Some([1.0, 0.25]), None, None]);
}

#[test]
fn a_taper_with_a_dash_or_without_a_width_is_refused() {
    let refused = |props: Value| refusal(vector(props));
    let both = json!({"stroke":{"color":"#111","taper":[1, 0],"dash":[2, 2]}});
    assert!(refused(both).contains("no dash"));
    let path = json!([{"d":"M0 0h9","stroke":{"dash":[2, 2]}}]);
    let entry = json!({"path":path,"stroke":{"color":"#111","taper":[1, 0]}});
    assert!(refused(entry).contains("no dash"));
    for taper in [json!([0, 0]), json!([0, 1.5]), json!([-1, 1])] {
        let stroke = json!({"stroke":{"color":"#111","taper":taper}});
        assert!(refused(stroke).contains("Invalid vector stroke"));
    }
}

#[test]
fn entries_that_are_joined_have_nothing_of_their_own() {
    let path = json!([{"d":"M0 0h9v9z"}, {"d":"M2 2h9v9z","op":"subtract","fillRule":"evenodd"}]);
    let scene = vector(json!({"path":path,"fill":"#111"})).unwrap();
    assert_eq!(field(&scene, "vector")["parts"], path);
    assert!(scene.nodes[1].vector.as_ref().unwrap().is_joined());
    let refused = |more: Value| {
        let mut all = json!({"path":path});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let message = refusal(vector(all));
        assert!(message.contains("op joins"), "{message}");
    };
    refused(json!({"stroke":{"color":"#111"}}));
    refused(json!({"path":[{"d":"M0 0h9v9z","op":"intersect"}]}));
    for own in [
        json!({"fill":"#111"}),
        json!({"opacity":0.5}),
        json!({"stroke":"none"}),
    ] {
        let mut entry = json!({"d":"M0 0h9v9z"});
        entry
            .as_object_mut()
            .unwrap()
            .extend(own.as_object().unwrap().clone());
        refused(json!({"path":[entry, {"d":"M0 0h4v4z","op":"union"}]}));
    }
}
