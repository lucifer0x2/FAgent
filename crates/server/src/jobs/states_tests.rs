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
fn a_state_fill_replaces_every_resting_one() {
    let mut scene =
        json!({"diagnostics":[],"nodes":[{"id":"a","fill":"#fff","extraFills":["#0003"]}]});
    let input = |state: Value| json!({"state":"hover","nodes":[{"id":"a","props":{"states":{"hover":state}}}]});
    apply(&mut scene, &input(json!({"opacity":0.5})));
    assert_eq!(scene["nodes"][0]["extraFills"], json!(["#0003"]));
    apply(&mut scene, &input(json!({"fill":"#111"})));
    assert_eq!(
        scene["nodes"][0],
        json!({"id":"a","fill":"#111","opacity":0.5})
    );
}

/// A state fill goes where the same fill goes at rest, with its defaults.
#[test]
fn a_state_fill_that_canvas_does_not_know_goes_over_a_transparent_one() {
    let mut scene = json!({"diagnostics":[],"nodes":[{"id":"a","kind":"frame","fill":"#fff"}]});
    let input = |fill: Value| json!({"state":"hover","nodes":[{"id":"a","props":{"states":{"hover":{"fill":fill}}}}]});
    apply(
        &mut scene,
        &input(json!({"type":"image","assetId":"photo"})),
    );
    assert_eq!(scene["nodes"][0]["fill"], "transparent");
    assert_eq!(
        scene["nodes"][0]["extraFills"],
        json!([{"type":"image","assetId":"photo","fit":"cover"}])
    );
    let stops = json!([[0., "#fff"], [1., "#000"]]);
    apply(&mut scene, &input(json!({"type":"radial","stops":stops})));
    assert_eq!(
        scene["nodes"][0]["fill"],
        json!({"type":"radial","center":[0.5,0.5],"radius":null,"stops":stops})
    );
    assert!(scene["nodes"][0].get("extraFills").is_none());
}

#[test]
fn state_effects_replace_the_resting_ones() {
    let resting = json!([{"type":"blur","radius":4.0}]);
    let run = |kind: &str, state: Value| {
        let mut scene = json!({"diagnostics":[],"nodes":[{"id":"a","effects":resting}]});
        if kind == "vector" {
            scene["nodes"][0]["vector"] = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M0 0h5"}]});
        }
        let states = json!({"hover":state});
        let input = json!({"state":"hover","nodes":[{"id":"a","props":{"states":states}}]});
        apply(&mut scene, &input);
        scene["nodes"][0].get("effects").cloned()
    };
    for kind in ["rectangle", "vector"] {
        assert_eq!(run(kind, json!({"opacity":0.5})), Some(resting.clone()));
        let more = json!([{"type":"backdrop-blur","radius":0},{"type":"blur","radius":9}]);
        let shown = json!([{"type":"blur","radius":9.0}]);
        assert_eq!(run(kind, json!({"effects":more})), Some(shown), "{kind}");
        assert_eq!(run(kind, json!({"effects":[]})), None, "{kind}");
        // Validation refuses it; the resting one stays.
        let bad = json!([{"type":"blur"}]);
        assert_eq!(run(kind, json!({"effects":bad})), Some(resting.clone()));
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
    let solid = json!({"color":[c,c,c,c],"width":[2.,2.,2.,2.],"align":"inside"});
    let mut dashed = solid.clone();
    dashed["dash"] = json!([4., 2.]);
    assert_eq!(state_stroke(json!([4, 2])), dashed);
    assert_eq!(state_stroke(Value::Null), solid);
    assert_eq!(state_stroke(json!([])), solid);
}

fn state_strokes(state: Value, resting: Value) -> Value {
    let mut scene = json!({"nodes":[{"id":"b","stroke":resting["stroke"],
        "extraStrokes":resting["extraStrokes"]}],"diagnostics":[]});
    let input = json!({"state":"hover",
        "nodes":[{"id":"b","props":{"states":{"hover":{"stroke":state}}}}]});
    apply(&mut scene, &input);
    scene["nodes"][0].take()
}

#[test]
fn a_state_stroke_list_replaces_every_resting_stroke() {
    let quad = |v: Value| json!([v, v, v, v]);
    let resting = json!({"stroke":{"color":quad(json!("#111")),"width":quad(json!(1)),
        "align":"inside"},"extraStrokes":[{"color":quad(json!("#222")),"width":quad(json!(2)),
        "align":"outside"}]});
    let list = json!([{"color":"#000","width":0},{"color":"#00f"},
        {"color":"#f00","width":2,"align":"outside","dash":[4,2]}]);
    let node = state_strokes(list, resting.clone());
    assert_eq!(node["stroke"]["color"], quad(json!("#00f")));
    assert_eq!(node["extraStrokes"].as_array().unwrap().len(), 1, "{node}");
    assert_eq!(node["extraStrokes"][0]["dash"], json!([4., 2.]));
    let one = state_strokes(json!({"color":"#0f0"}), resting.clone());
    assert_eq!(one["stroke"]["color"], quad(json!("#0f0")));
    assert!(
        one.get("extraStrokes").is_none(),
        "an object replaces the list: {one}"
    );
    let none = state_strokes(json!([]), resting);
    assert!(
        none.get("stroke").is_none() && none.get("extraStrokes").is_none(),
        "{none}"
    );
}

fn state_vector(state: Value, vector: Value) -> Value {
    let mut scene = json!({"nodes":[{"id":"v","kind":"vector","fill":"transparent","opacity":1,
        "vector":vector}],"diagnostics":[]});
    let input = json!({"state":"hover","nodes":[{"id":"v","props":{"states":{"hover":state}}}]});
    apply(&mut scene, &input);
    scene["nodes"][0].take()
}

/// A stroke that is given as a color alone keeps its width: on a box it would become 1 px wide.
#[test]
fn a_state_changes_the_paint_of_a_vector_in_its_own_field() {
    let resting = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M4 4h16"}],"stroke":
        {"color":"#111111","width":2.5,"cap":"butt","join":"round","dash":[4.,2.]}});
    let hover = json!({"stroke":{"color":"#ff0000"},"opacity":0.5});
    let node = state_vector(hover, resting.clone());
    let mut stroke = resting["stroke"].clone();
    stroke["color"] = json!("#ff0000");
    assert_eq!(node["vector"]["stroke"], stroke);
    assert_eq!(node["vector"]["parts"], resting["parts"]);
    assert_eq!(
        (&node["opacity"], &node["fill"]),
        (&json!(0.5), &json!("transparent"))
    );
    assert!(node.get("stroke").is_none() && node["vector"].get("fill").is_none());
    // The whole stroke, as resolved states will have it, says the same.
    let whole = state_vector(json!({"stroke":stroke}), resting.clone());
    assert_eq!(whole["vector"]["stroke"], stroke);
    let solid = state_vector(json!({"stroke":{"dash":[],"width":3}}), resting.clone());
    assert!(solid["vector"]["stroke"].get("dash").is_none());
    assert_eq!(solid["vector"]["stroke"]["width"], json!(3.0));

    let filled = state_vector(json!({"fill":"#00ff00"}), resting.clone());
    assert_eq!(filled["vector"]["fill"], "#00ff00");
    assert_eq!(filled["fill"], "transparent", "its box is not filled");
    let stops = json!([[0, "#fff"], [1, "#000"]]);
    let faded = state_vector(
        json!({"fill":{"type":"linear","stops":stops}}),
        resting.clone(),
    );
    assert_eq!(faded["vector"]["fill"]["angle"], 180.0);
    // Any paint stays in that field, also one that a box has over a transparent fill.
    let photo = json!({"type":"image","assetId":"photo"});
    let pictured = state_vector(json!({"fill":photo}), resting);
    assert_eq!(
        pictured["vector"]["fill"],
        json!({"type":"image","assetId":"photo","fit":"cover"})
    );
    assert!(pictured.get("extraFills").is_none());

    // Without a resting stroke it needs a color, and gets the defaults of a vector.
    let bare = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M4 4h16"}]});
    let first = state_vector(json!({"stroke":{"color":"#ff0000"}}), bare.clone());
    assert_eq!(
        first["vector"]["stroke"],
        json!({"color":"#ff0000","width":1.0,"cap":"round","join":"round"})
    );
    for none in [
        json!({"stroke":{"width":3}}),
        json!({"stroke":["#f00"]}),
        json!({"radius":4,"shadow":[]}),
    ] {
        let node = state_vector(none, bare.clone());
        assert_eq!(node["vector"], bare);
        assert!(node.get("radius").is_none() && node.get("shadow").is_none());
    }
}

#[test]
fn a_state_smooths_corners_where_it_leaves_any() {
    let after = |props: Value, state: Value| {
        let mut node = json!({"id":"a","radius":props["radius"]});
        if props["radius"] != 0 && !props["cornerSmoothing"].is_null() {
            node["cornerSmoothing"] = props["cornerSmoothing"].clone();
        }
        let mut scene = json!({"diagnostics":[],"nodes":[node]});
        let mut props = props;
        props["states"] = json!({"hover":state});
        apply(
            &mut scene,
            &json!({"state":"hover","nodes":[{"id":"a","props":props}]}),
        );
        let node = &scene["nodes"][0];
        (node["radius"].clone(), node.get("cornerSmoothing").cloned())
    };
    let round = json!({"radius":8});
    let smooth = json!({"radius":8,"cornerSmoothing":0.6});
    let square = json!({"radius":0,"cornerSmoothing":0.6});
    for (props, state, radius, smoothing) in [
        (
            &round,
            json!({"cornerSmoothing":1}),
            json!(8),
            Some(json!(1)),
        ),
        (&smooth, json!({"cornerSmoothing":0}), json!(8), None),
        (&smooth, json!({"radius":20}), json!(20), Some(json!(0.6))),
        (&smooth, json!({"radius":0}), json!(0), None),
        (&smooth, json!({"radius":[0,0]}), json!([0, 0, 0, 0]), None),
        (
            &square,
            json!({"radius":[0,9]}),
            json!([0, 9, 0, 9]),
            Some(json!(0.6)),
        ),
        (&smooth, json!({"opacity":0.5}), json!(8), Some(json!(0.6))),
    ] {
        assert_eq!(
            after(props.clone(), state.clone()),
            (radius, smoothing),
            "{props} {state}"
        );
    }
}

/// From a paint to a color and back, key by key; its shadows are replaced as a whole.
#[test]
fn a_state_changes_the_paint_of_a_stroke_and_the_shadow_of_a_vector() {
    let shadow =
        |y: f64| json!([{"x":0.,"y":y,"blur":0.,"spread":0.,"color":"#123","inset":false}]);
    let resting = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M0 0h5"}],"shadow":shadow(2.0),
        "stroke":{"color":"#111111","width":2.0,"cap":"butt","join":"round","dash":[4.,2.,1.,2.],
            "dashOffset":1.0}});
    let conic = json!({"type":"conic","stops":[[0,"#fff"],[1,"#000"]]});
    let read =
        json!({"type":"conic","angle":0.,"center":[0.5,0.5],"stops":[[0.,"#fff"],[1.,"#000"]]});
    let hover = json!({"stroke":{"color":conic},"shadow":[{"y":8,"color":"#123"}]});
    let node = state_vector(hover, resting.clone());
    let mut painted = resting["stroke"].clone();
    painted["color"] = read;
    assert_eq!(node["vector"]["stroke"], painted);
    assert_eq!(node["vector"]["shadow"], shadow(8.0));
    assert!(node.get("shadow").is_none() && node.get("stroke").is_none());
    let mut other = resting.clone();
    other["stroke"] = painted;
    let back = json!({"stroke":{"color":"#ff0000","miterLimit":8,"dash":[3,3]},"shadow":[]});
    let node = state_vector(back, other);
    assert_eq!(
        node["vector"]["stroke"],
        json!({"color":"#ff0000","width":2.0,"cap":"butt","join":"round","miterLimit":8.0,
            "dash":[3.,3.],"dashOffset":1.0})
    );
    assert!(node["vector"].get("shadow").is_none());
    // What a box may have and a vector may not.
    let mut scene =
        json!({"nodes":[{"id":"v","kind":"vector","opacity":1,"vector":resting}],"diagnostics":[]});
    let inset = json!({"shadow":[{"color":"#000","inset":true}]});
    let input = json!({"state":"hover","nodes":[{"id":"v","props":{"states":{"hover":inset}}}]});
    apply(&mut scene, &input);
    assert_eq!(scene["nodes"][0]["vector"], resting);
    assert_eq!(scene["diagnostics"], json!([STATE_SHADOW_INVALID]));
}

/// Its box fields stay empty: every renderer reads them as the border and shadow of a box.
#[test]
fn a_state_dresses_the_glyphs_of_a_text_in_fields_of_their_own() {
    let resting = json!({"id":"t","kind":"text","opacity":1,"fill":"#111",
        "textStroke":{"paint":"#fff","width":2.0,"align":"outside"},
        "textShadow":[{"x":0.,"y":2.,"blur":4.,"spread":0.,"color":"#123","inset":false}]});
    let hovered = |state: Value| {
        let mut scene = json!({"nodes":[resting.clone()],"diagnostics":[]});
        let input =
            json!({"state":"hover","nodes":[{"id":"t","props":{"states":{"hover":state}}}]});
        apply(&mut scene, &input);
        for field in ["stroke", "extraStrokes", "shadow", "extraFills"] {
            assert!(scene["nodes"][0].get(field).is_none(), "{field}");
        }
        scene
    };
    let conic = json!({"type":"conic","stops":[[0,"#fff"],[1,"#000"]]});
    let node = hovered(
        json!({"fill":conic,"stroke":[{"color":conic,"align":"center"}],
        "shadow":[{"y":8,"color":"#000"}]}),
    );
    let node = &node["nodes"][0];
    let read =
        json!({"type":"conic","angle":0.,"center":[0.5,0.5],"stops":[[0.,"#fff"],[1.,"#000"]]});
    assert_eq!(node["fill"], read);
    assert_eq!(
        node["textStroke"],
        json!({"paint":read,"width":1.0,"align":"center"})
    );
    assert_eq!(node["textShadow"][0]["y"], 8.0);
    let none = &hovered(json!({"stroke":[],"shadow":[]}))["nodes"][0];
    assert!(none.get("textStroke").is_none() && none.get("textShadow").is_none());
    // What a box may have and a text may not.
    let bad = hovered(json!({"shadow":[{"y":8,"spread":2,"color":"#000"}]}));
    assert_eq!(bad["nodes"][0], resting);
    assert_eq!(bad["diagnostics"], json!([STATE_SHADOW_INVALID]));
}

/// A list replaces every resting fill, a mode the resting one; both as a layout has them.
#[test]
fn a_state_lists_fills_and_blends() {
    let after = |mut node: Value, state: Value| {
        node["id"] = json!("a");
        let mut scene = json!({"diagnostics":[],"nodes":[node]});
        let input =
            json!({"state":"hover","nodes":[{"id":"a","props":{"states":{"hover":state}}}]});
        apply(&mut scene, &input);
        scene["nodes"][0].take()
    };
    let glow = json!({"type":"solid","color":"#ff0000","blendMode":"screen"});
    let resting = json!({"parentId":"f","kind":"rectangle","fill":"#fff","extraFills":["#0003"],
        "blendMode":"multiply"});
    let node = after(resting.clone(), json!({"fill":["#111", glow]}));
    assert_eq!(
        (&node["fill"], &node["extraFills"]),
        (&json!("#111"), &json!([glow]))
    );
    assert_eq!(node["blendMode"], "multiply");
    let node = after(resting.clone(), json!({"fill":[glow]}));
    assert_eq!(
        (&node["fill"], &node["extraFills"]),
        (&json!("transparent"), &json!([glow]))
    );
    let node = after(resting.clone(), json!({"fill":[]}));
    assert_eq!(node["fill"], "transparent");
    assert!(node.get("extraFills").is_none());

    let node = after(resting.clone(), json!({"blendMode":"hue"}));
    assert_eq!(node["blendMode"], "hue");
    let node = after(resting.clone(), json!({"blendMode":"normal"}));
    assert!(node.get("blendMode").is_none());
    let mut root = resting;
    root["parentId"] = Value::Null;
    root.as_object_mut().unwrap().remove("blendMode");
    assert!(after(root, json!({"blendMode":"hue"}))
        .get("blendMode")
        .is_none());

    let text = json!({"parentId":"f","kind":"text","fill":"#fff"});
    let faint = json!({"type":"solid","color":"#ff0000","opacity":0.5});
    assert_eq!(after(text, json!({"fill":faint}))["fill"], "#ff000080");

    let icon = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M4 4h16"}],"extraFills":["#0003"]});
    let node = state_vector(json!({"fill":["#111", glow]}), icon.clone());
    assert_eq!(node["vector"]["fill"], "#111");
    assert_eq!(node["vector"]["extraFills"], json!([glow]));
    let node = state_vector(json!({"fill":"#222"}), icon);
    assert!(node["vector"].get("extraFills").is_none());
    assert!(node.get("extraFills").is_none());
}
