//! Features, axes and decorations in the paint contract: what is refused before anything is drawn.
use fagent_paint_core::{validate, PaintScene, RenderOptions, Resources};
use serde_json::{json, Value};

/// A frame with one line of text that has the fields of `look`.
fn check(look: Value) -> Result<(), String> {
    let node = |id: &str, kind: &str| {
        json!({"id":id,"parentId":null,"kind":kind,"fill":"#ffffff","lines":[],
            "bounds":{"x":0,"y":0,"width":90,"height":24},"fontId":null,"fontSize":16,
            "lineHeight":24,"assetId":null,"fit":"contain","opacity":1,"clip":false,"radius":0,
            "crop":null})
    };
    let mut text = node("t", "text");
    text["parentId"] = json!("frame");
    text["lines"] = json!([{"text":"gypsy","x":0,"y":18,"width":44}]);
    let look = look.as_object().unwrap().clone();
    text.as_object_mut().unwrap().extend(look);
    let scene = json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"frame",
            "viewport":{"width":100,"height":100},"theme":"default","state":"default",
            "sceneVersion":"scene-3","rendererVersion":"web-4","sourceSceneKey":"opaque",
            "fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":[node("frame", "frame"), text],"fonts":[],"assets":[],"diagnostics":[]});
    let scene: PaintScene = serde_json::from_value(scene).map_err(|e| e.to_string())?;
    let size = validate(&scene, &Resources::default(), &RenderOptions::default());
    size.map(|_| ()).map_err(|error| error.code)
}

fn gaps(gaps: Value) -> Value {
    json!({"lines":[{"text":"gypsy","x":0,"y":18,"width":44,"gaps":gaps}]})
}

#[test]
fn what_a_layout_writes_is_accepted() {
    for look in [
        json!({}),
        json!({"fontFeatures":{"tnum":1,"liga":0,"aalt":255},"fontVariations":{"wdth":62.5}}),
        json!({"decoration":{"line":"underline","offset":-3.5,"thickness":1.6,"style":"wavy","color":"#ff000080"}}),
        gaps(json!([[0, 9.5], [12.25, 20]])),
    ] {
        assert_eq!(check(look.clone()), Ok(()), "{look}");
    }
}

#[test]
fn hostile_settings_are_refused() {
    let many = |n: usize| -> Value { (0..n).map(|i| (format!("ss{i:02}"), json!(1))).collect() };
    for look in [
        json!({"fontFeatures":{"tn":1}}),
        json!({"fontFeatures":{"tnum":256}}),
        json!({"fontFeatures":many(17)}),
        json!({"fontVariations":{"w\u{1}th":1}}),
        json!({"fontVariations":{"wdth":1e30}}),
        json!({"fontVariations":many(9)}),
        json!({"decoration":{"line":"underline","offset":1,"thickness":1,"style":"curly"}}),
        json!({"decoration":{"line":"underline","offset":1,"thickness":1,"color":"url(#x)"}}),
        gaps(json!([[9, 3]])),
        gaps(json!([[3, 9], [5, 12]])),
        gaps(json!([[-3, 9]])),
        gaps(json!([[0, 1], [2, 3], [4, 5], [6, 7], [8, 9], [10, 11]])),
    ] {
        assert!(check(look.clone()).is_err(), "{look}");
    }
}

#[test]
fn a_text_along_a_path_is_one_line_on_a_sound_path() {
    let bounds = json!({"x":0,"y":20,"width":80,"height":0});
    let path = json!({"path":"M0 20h80","offset":-4,"bounds":bounds});
    let with = |key: &str, value: Value| {
        let mut path = path.clone();
        path[key] = value;
        json!({ "textPath": path })
    };
    let line = json!({"text":"gypsy","x":0,"y":18,"width":44});
    let view = with("viewBox", json!([0, 0, 24, 24]));
    for look in [
        json!({"textPath":path}),
        json!({"textPath":path,"lines":[]}),
        view,
    ] {
        assert_eq!(check(look.clone()), Ok(()), "{look}");
    }
    for look in [
        with("path", json!("20 20")),
        with("path", json!("M0 0")),
        with("offset", json!(1e39)),
        with("viewBox", json!([0, 0, 0, 24])),
        with("bounds", json!({"x":0,"y":20,"width":-1,"height":0})),
        json!({"textPath":path,"lines":[line, line]}),
        json!({"textPath":path,"decoration":{"line":"underline","offset":1,"thickness":1}}),
        json!({"textPath":path,"kind":"rectangle"}),
    ] {
        assert!(check(look.clone()).is_err(), "{look}");
    }
}
