//! Vectors in the paint contract: what is refused before anything is allocated or drawn.
use fagent_paint_core::{validate, PaintScene, RenderOptions, Resources};
use serde_json::{json, Value};

fn scene(nodes: Vec<Value>) -> PaintScene {
    let mut all = vec![node("frame", None, "frame")];
    all.extend(nodes);
    serde_json::from_value(json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"frame",
            "viewport":{"width":100,"height":100},"theme":"default","state":"default",
            "sceneVersion":"scene-3","rendererVersion":"web-4","sourceSceneKey":"opaque",
            "fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":all,"fonts":[],"assets":[],"diagnostics":[]}))
    .unwrap()
}

fn node(id: &str, parent: Option<&str>, kind: &str) -> Value {
    json!({"id":id,"parentId":parent,"kind":kind,"fill":"transparent","lines":[],
        "bounds":{"x":0,"y":0,"width":24,"height":24},"fontId":null,"fontSize":16,
        "lineHeight":24,"assetId":null,"fit":"contain","opacity":1,"clip":false,"radius":0,
        "crop":null})
}

fn vector(id: &str, vector: Value) -> Value {
    let mut node = node(id, Some("frame"), "vector");
    node["vector"] = vector;
    node
}

fn icon(patch: Value) -> Value {
    let mut icon = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M20 6 9 17l-5-5"}],
        "stroke":{"color":"#000000","width":2,"cap":"round","join":"round"}});
    let fields = icon.as_object_mut().unwrap();
    fields.extend(patch.as_object().unwrap().clone());
    icon
}

fn check(nodes: Vec<Value>) -> Result<(), String> {
    let options = RenderOptions::default();
    let size = validate(&scene(nodes), &Resources::default(), &options);
    size.map(|_| ()).map_err(|error| {
        assert_eq!(error.code, "SCENE_INVALID");
        error.message
    })
}

#[test]
fn a_vector_is_accepted_and_nothing_else_has_its_field() {
    assert_eq!(check(vec![vector("icon", icon(json!({})))]), Ok(()));
    let gradient = json!({"type":"linear","angle":90,"stops":[[0,"#fff"],[1,"#000"]]});
    assert_eq!(
        check(vec![vector("icon", icon(json!({"fill":gradient})))]),
        Ok(())
    );
    let mut boxed = node("box", Some("frame"), "rectangle");
    boxed["vector"] = icon(json!({}));
    assert!(check(vec![boxed]).is_err());
    assert!(check(vec![node("icon", Some("frame"), "vector")]).is_err());
    assert!(check(vec![node("icon", Some("frame"), "star")]).is_err());
}

/// Painters that do not know vectors fill boxes: there must be nothing for them to fill.
#[test]
fn a_vector_that_looks_like_a_box_is_refused() {
    let side = |v: Value| json!([v, v, v, v]);
    let stroke = json!({"color":side(json!("#000")),"width":side(json!(1)),"align":"inside"});
    for (key, value) in [
        ("fill", json!("#ff0000")),
        ("stroke", stroke),
        ("radius", json!(4)),
        ("shadow", json!([{"color":"#000","blur":4}])),
    ] {
        let mut icon = vector("icon", icon(json!({})));
        icon[key] = value;
        assert_eq!(check(vec![icon]), Err("Invalid vector".into()), "{key}");
    }
}

#[test]
fn hostile_vectors_are_refused() {
    for patch in [
        json!({"viewBox":[0,0,0,24]}),
        json!({"viewBox":[0,0,24,1e9]}),
        json!({"parts":[]}),
        json!({"parts":[{"d":""}]}),
        json!({"parts":[{"d":"M0 0L1e999 5"}]}),
        json!({"parts":[{"d":"M0 0L5 5\"/><script>"}]}),
        json!({"parts":[{"d":format!("M0 0{}","h1".repeat(9000))}]}),
        json!({"parts":vec![json!({"d":"M0 0"});65]}),
        json!({"parts":[{"d":"M0 0","fill":"url(#a)"}]}),
        json!({"parts":[{"d":"M0 0","opacity":2}]}),
        json!({"fill":"red"}),
        json!({"stroke":{"color":"#000","width":1e9}}),
        json!({"stroke":{"color":"#000","dash":[0,1]}}),
    ] {
        let refused = check(vec![vector("icon", icon(patch.clone()))]);
        assert_eq!(refused, Err("Invalid vector".into()), "{patch}");
    }
    let long = format!("M0 0{}", "h1.00001".repeat(2047));
    let many = |count: usize| {
        let one = |i: usize| vector(&format!("i{i}"), icon(json!({"parts":[{"d":long}]})));
        check((0..count).map(one).collect())
    };
    assert_eq!(many(64), Ok(()));
    assert_eq!(many(65), Err("Scene path data budget exceeded".into()));
}
