use super::*;

/// A clipping frame that cuts nothing below.
fn frame(id: &str, parent: Option<&str>) -> Value {
    json!({"id":id,"parentId":parent,"kind":"frame","opacity":1.0,"clip":true,
        "bounds":{"x":0.0,"y":0.0,"width":200.0,"height":100.0}})
}

/// Text with a line 60 wide in a box 50 wide.
fn node(id: &str, parent: &str) -> Value {
    json!({"id":id,"parentId":parent,"kind":"text","opacity":1.0,
        "bounds":{"x":10.0,"y":10.0,"width":50.0,"height":20.0},"lines":[{"x":0.0,"y":14.0,"width":60.0}]})
}

fn issue(id: &str, severity: &str) -> Value {
    json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":severity,"nodeId":id,"fontId":"f","scope":"s","intentionalOverflow":false,"outsideLineCount":3,
        "box":{"x":10.0,"y":10.0,"width":50.0,"height":20.0},"message":"long",
        "examples":[
            {"lineIndex":0,"advance":{"x":10.0,"baselineY":24.0,"width":62.345678,"outsideOwnBox":true},"ink":{"x":10.4,"y":12.0,"width":61.0,"height":15.0,"outsideOwnBox":true},"clipNodeIds":["frame"]},
            {"lineIndex":1,"advance":{"x":10.0,"baselineY":44.0,"width":30.0,"outsideOwnBox":false},"ink":{"x":10.0,"y":32.0,"width":30.0,"height":15.25,"outsideOwnBox":true},"clipNodeIds":["frame","card"]}]})
}

fn scene(nodes: Vec<Value>, diagnostics: Vec<Value>) -> Value {
    json!({"nodes":nodes,"diagnostics":diagnostics})
}

#[test]
fn an_overflow_says_by_how_much_and_what_clips_it() {
    assert_eq!(
        overflow(&issue("title", "warning")),
        json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":"title","outsideLineCount":3,
            "outsideBy":{"right":12.35,"bottom":17.25},"clipNodeIds":["frame","card"]})
    );
    // Text inside its box that only a clip cuts has nothing to say about the box.
    let mut cut = issue("title", "warning");
    cut["box"] = json!({"x":0.0,"y":0.0,"width":500.0,"height":500.0});
    assert!(overflow(&cut).get("outsideBy").is_none());
    let mut no_ink = issue("title", "warning");
    no_ink["examples"] =
        json!([{"advance":{"x":4.0,"baselineY":0.0,"width":20.0},"ink":null,"clipNodeIds":[]}]);
    let no_ink = overflow(&no_ink);
    assert_eq!(no_ink["outsideBy"], json!({"left":6.0}));
    assert!(no_ink.get("clipNodeIds").is_none());
}

#[test]
fn only_visible_nodes_of_the_picture_count_and_before_the_list_is_cut() {
    let mut nodes = vec![frame("frame", None), frame("sibling", Some("frame"))];
    nodes.extend((0..10).map(|i| node(&format!("s{i}"), "sibling")));
    nodes.push(frame("card", Some("frame")));
    let mut hidden = node("ghost", "card");
    hidden["hidden"] = json!(true);
    let mut faded = node("faded", "card");
    faded["opacity"] = json!(0.0);
    nodes.extend([hidden, faded, node("under", "faded")]);
    nodes.extend([node("label", "card"), node("meant", "card")]);
    let texts = json!([
        "MISSING_GLYPH node=label font=f: cmap has no mapping for U+1F984",
        "MISSING_GLYPH node=s1 font=f: cmap has no mapping for U+1F984",
        "Asset photo failed readiness",
        "STATE_NOT_DECLARED",
        {"code":"OTHER","severity":"info","nodeId":"label"},
        // The scene's own items are about the whole frame: they are not repeated here.
        issue("label", "warning"),
    ]);
    let scene = scene(nodes, texts.as_array().unwrap().clone());
    let warnings = |root: &str| warnings(&scene, root, &["meant".into()], &Value::Null);

    let card = report(vec![("card", Some(&warnings("card")))]);
    assert_eq!(card["total"], 2, "{card}");
    assert_eq!(
        card["items"][0],
        json!({"code":"MISSING_GLYPH","severity":"warning","nodeId":"label","message":"font=f: cmap has no mapping for U+1F984"})
    );
    assert_eq!(
        card["items"][1],
        json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":"label","outsideLineCount":1,"outsideBy":{"right":10.0}})
    );
    let sibling = report(vec![("sibling", Some(&warnings("sibling")))]);
    assert_eq!(sibling["total"], 11);
    assert_eq!(sibling["items"].as_array().unwrap().len(), LISTED);
    // The invisible parent is not in this picture, so what it hides elsewhere shows here.
    let under = report(vec![("under", Some(&warnings("under")))]);
    assert_eq!(under["total"], 1, "{under}");
    assert_eq!(warnings("faded"), Warnings::default());
    assert_eq!(warnings("gone"), Warnings::default());
}

/// The scene keeps 500 overflow items and 20 glyph items of its whole frame.
#[test]
fn overflows_are_counted_past_the_cap_of_the_scene_and_glyphs_at_least() {
    let mut nodes = vec![frame("frame", None)];
    nodes.extend((0..510).map(|i| node(&format!("t{i}"), "frame")));
    let mut whole = scene(nodes, Vec::new());
    crate::text_diagnostics::append(&mut whole, &[]);
    let found = warnings(&whole, "frame", &[], &Value::Null);
    let shown = report(vec![("frame", Some(&found))]);
    assert_eq!(shown["total"], 510);
    assert!(shown.get("atLeast").is_none(), "{shown}");

    let glyphs = json!("GLYPH_DIAGNOSTICS_LIMIT +4 more warnings");
    let found = warnings(
        &scene(vec![frame("frame", None)], vec![glyphs]),
        "frame",
        &[],
        &Value::Null,
    );
    assert_eq!(
        report(vec![("frame", Some(&found))]),
        json!({"total":0,"items":[],"atLeast":true})
    );
}

#[test]
fn pictures_take_turns_and_unknown_ones_are_named() {
    let many = |prefix: &str| {
        let mut nodes = vec![frame(prefix, None)];
        nodes.extend((0..6).map(|i| node(&format!("{prefix}{i}"), prefix)));
        warnings(&scene(nodes, Vec::new()), prefix, &[], &Value::Null)
    };
    let (a, b, clean) = (many("a"), many("b"), Warnings::default());
    let shown = report(vec![("a", Some(&a)), ("c", Some(&clean)), ("b", Some(&b))]);
    let ids: Vec<_> = shown["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["nodeId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a0", "b0", "a1", "b1", "a2"]);
    assert_eq!(shown["total"], 12);
    // The same node in two pictures is one warning.
    let twice = report(vec![("a", Some(&a)), ("a-again", Some(&a))]);
    assert_eq!(twice["total"], 6);
    assert_eq!(twice["items"].as_array().unwrap().len(), LISTED);

    // Clean, partly unknown and wholly unknown are three different answers.
    assert_eq!(
        report(vec![("c", Some(&clean))]),
        json!({"total":0,"items":[]})
    );
    assert_eq!(
        report(vec![("c", Some(&clean)), ("d", None)]),
        json!({"total":0,"items":[],"notChecked":["d"]})
    );
    assert_eq!(report(vec![("d", None)]), json!({"notChecked":["d"]}));
}

#[test]
fn vectors_are_reported_for_the_picture_that_shows_them() {
    let vector =
        |id: &str, parent: &str| json!({"id":id,"parentId":parent,"kind":"vector","opacity":1});
    let nodes = vec![
        frame("frame", None),
        frame("bar", Some("frame")),
        vector("search", "bar"),
        frame("card", Some("frame")),
        vector("bell", "card"),
        vector("star", "card"),
    ];
    let mut scene = scene(
        nodes,
        vec![json!(
            "VECTOR_OUTSIDE_VIEW_BOX node=star the path covers 120,-840,720,720"
        )],
    );
    let codes = |scene: &Value, root: &str| warnings(scene, root, &[], &Value::Null).found;
    let pair = |code: &str, node: &str| [code, node, ""].map(str::to_owned);
    let outside = pair("VECTOR_OUTSIDE_VIEW_BOX", "star");
    assert_eq!(codes(&scene, "card"), std::slice::from_ref(&outside));
    assert!(codes(&scene, "bar").is_empty());

    // Chromium leaves them out: the scene names `search`, a picture names its own first one.
    crate::vector_diagnostics::append(&mut scene, None);
    assert_eq!(
        codes(&scene, "card"),
        [outside, pair("VECTOR_NOT_DRAWN", "bell")]
    );
    assert_eq!(codes(&scene, "bar"), [pair("VECTOR_NOT_DRAWN", "search")]);
    let card = report(vec![(
        "card",
        Some(&warnings(&scene, "card", &[], &Value::Null)),
    )]);
    let message = card["items"][1]["message"].as_str().unwrap();
    assert!(
        message.starts_with("2 vector nodes are missing from this PNG"),
        "{message}"
    );
    assert!(!message.contains("node="));
}

/// What a picture lacks is told however much else is wrong in it, or in the pictures beside it.
#[test]
fn missing_vectors_are_listed_past_other_warnings() {
    let picture = |root: &str, vectors: usize| {
        let ids: Vec<_> = (0..vectors).map(|i| format!("{root}{i}")).collect();
        let vector = |id: &String| json!({"id":id,"parentId":root,"kind":"vector","opacity":1});
        let outside = |id: &String| json!(format!("VECTOR_OUTSIDE_VIEW_BOX node={id} the path"));
        let nodes = std::iter::once(frame(root, None)).chain(ids.iter().map(vector));
        let mut scene = scene(nodes.collect(), ids.iter().map(outside).collect());
        crate::vector_diagnostics::append(&mut scene, None);
        warnings(&scene, root, &[], &Value::Null)
    };
    let listed = |pictures: &[Warnings]| -> Vec<String> {
        let shown = report(pictures.iter().map(|found| ("", Some(found))).collect());
        let items = shown["items"].as_array().unwrap().iter();
        items
            .map(|item| format!("{} {}", item["code"], item["nodeId"]).replace('"', ""))
            .collect()
    };
    let undrawn = "VECTOR_NOT_DRAWN a0".to_owned();
    let one = listed(&[picture("a", LISTED + 1)]);
    assert_eq!((one.len(), one.last()), (LISTED, Some(&undrawn)), "{one:?}");
    let two = listed(&[picture("a", LISTED), picture("b", LISTED)]);
    assert_eq!((two.len(), two.last()), (LISTED, Some(&undrawn)), "{two:?}");
    assert!(two[1].starts_with("VECTOR_OUTSIDE_VIEW_BOX b"), "{two:?}");
}

/// Of any picture: one that has nothing else to tell must not take the place of what is wrong in
/// another.
#[test]
fn what_changes_nothing_is_told_last_and_of_the_texts_in_the_picture() {
    let set = |id: &str, parent: &str, features: Value| {
        json!({"id":id,"parentId":parent,"kind":"text","opacity":1,"fontId":"f",
            "fontFeatures":features})
    };
    let mut nodes = vec![frame("a", None), frame("b", Some("a"))];
    nodes.extend([
        set("gone", "a", json!({"ss07":1})),
        set("off", "b", json!({"ss07":0,"ss08":1})),
        set("one", "b", json!({"ss07":1,"tnum":1})),
        set("two", "b", json!({"ss07":1})),
    ]);
    nodes[2]["opacity"] = json!(0);
    nodes.extend((0..5).map(|i| node(&format!("t{i}"), "a")));
    let said = [
        fagent_layout::missing_feature("f", "ss07", &["gone", "one", "two"]),
        fagent_layout::missing_feature("f", "ss08", &["off"]),
    ];
    let scene = scene(nodes, said.map(Value::from).to_vec());
    let of = |root: &str| warnings(&scene, root, &[], &Value::Null);
    let (a, b) = (of("a"), of("b"));
    let told = |shown: &Value| {
        let items = shown["items"].as_array().unwrap().iter();
        let nodes = items.map(|item| json!([item["nodeId"], item["property"], item["message"]]));
        Vec::from_iter(nodes)
    };
    let message = |feature: &str, texts: &str| {
        json!(format!(
            "font=f: the face has no feature {feature}; it changes nothing{texts}"
        ))
    };
    assert_eq!(
        told(&report(vec![("b", Some(&b))])),
        [
            json!([
                "one",
                "fontFeatures.ss07",
                message("ss07", " in 2 texts (one, two)")
            ]),
            json!(["off", "fontFeatures.ss08", message("ss08", "")]),
        ]
    );
    let both = report(vec![("b", Some(&b)), ("a", Some(&a))]);
    assert_eq!(both["total"], 7, "{both}");
    let codes = both["items"].as_array().unwrap().iter();
    assert!(codes
        .map(|item| &item["code"])
        .all(|code| code == "TEXT_CONTENT_OUTSIDE_BOX"));
}

/// A text may lack several properties, too.
#[test]
fn each_missing_property_of_a_text_is_told() {
    let text = json!({"id":"a","parentId":"frame","kind":"text","opacity":1,
        "extraFills":[{"type":"conic"}],"textShadow":[{}],"fontFeatures":{"tnum":1},"textPath":{"path":"M0 0h9"}});
    let mut scene = scene(vec![frame("frame", None), text], vec![]);
    fagent_scene_input::scene_diagnostics::report_canvas(&mut scene);
    let of = |root: &str| warnings(&scene, root, &[], &Value::Null);
    let (frame, alone) = (of("frame"), of("a"));
    let shown = report(vec![("frame", Some(&frame)), ("a", Some(&alone))]);
    assert_eq!(shown["total"], 4, "{shown}");
    let items = shown["items"].as_array().unwrap().iter();
    let properties: Vec<_> = items.map(|item| &item["property"]).collect();
    let all = ["fill", "shadow", "fontFeatures", "textPath"];
    assert_eq!(properties, all, "{shown}");
}

/// A box with smoothed corners.
fn smooth(id: &str, parent: &str) -> Value {
    let mut boxed = frame(id, Some(parent));
    let own =
        json!({"radius":8,"cornerSmoothing":0.6,"bounds":{"x":0,"y":0,"width":90,"height":40}});
    let own = own.as_object().unwrap().clone();
    boxed.as_object_mut().unwrap().extend(own);
    boxed
}

/// Backdrops beyond the limit and patterns of nothing are told for the picture that has them.
#[test]
fn effects_and_patterns_that_do_not_show_are_told() {
    let sized = |id: &str, parent: &str, more: Value| {
        let mut node = frame(id, Some(parent));
        node["bounds"] = json!({"x":0,"y":0,"width":9,"height":9});
        let more = more.as_object().unwrap().clone();
        node.as_object_mut().unwrap().extend(more);
        node
    };
    let glass = json!({"effects":[{"type":"glass"}]});
    let mut nodes = vec![
        frame("frame", None),
        frame("many", Some("frame")),
        frame("few", Some("frame")),
        sized("gone", "frame", json!({"hidden":true})),
        sized(
            "tiled",
            "few",
            json!({"extraFills":[{"type":"pattern","nodeId":"gone"}]}),
        ),
    ];
    nodes.extend((0..40).map(|i| sized(&format!("b{i}"), "many", glass.clone())));
    nodes.extend((0..4).map(|i| sized(&format!("c{i}"), "few", glass.clone())));
    let mut scene = scene(nodes, vec![]);
    fagent_scene_input::scene_diagnostics::report_effects(&mut scene);
    // One that is faded out does not count, for the scene as for the picture.
    let mut faded = scene.clone();
    let first = faded["nodes"].as_array_mut().unwrap().iter_mut();
    first.for_each(|n| n["opacity"] = json!(f64::from(n["id"] != "b0")));
    faded["diagnostics"] = json!([]);
    fagent_scene_input::scene_diagnostics::report_effects(&mut faded);
    let first = &warnings(&faded, "frame", &[], &Value::Null).items[0];
    assert_eq!(first["nodeId"], "b33");
    assert_eq!(faded["diagnostics"][0]["nodeIds"][0], "b33");
    let told = |root: &str| {
        let shown = report(vec![(
            root,
            Some(&warnings(&scene, root, &[], &Value::Null)),
        )]);
        let items = shown["items"].as_array().unwrap().iter();
        let items = items.map(|item| json!([item["code"], item["nodeId"], item["count"]]));
        json!([shown["total"], items.collect::<Vec<_>>()])
    };
    let empty = json!(["PATTERN_EMPTY", "tiled", 1]);
    assert_eq!(
        told("frame"),
        json!([2, [["EFFECT_LIMIT", "b32", 12], empty]])
    );
    assert_eq!(told("many"), json!([1, [["EFFECT_LIMIT", "b32", 8]]]));
    // Drawn alone it has room for all of them.
    assert_eq!(told("few"), json!([1, [empty]]));
    assert_eq!(told("b39"), json!([0, []]));
}

/// One node may lack several properties, in one picture and in the next.
#[test]
fn each_missing_property_of_a_node_is_told() {
    let mut boxed = smooth("a", "frame");
    boxed["extraFills"] = json!([{"type":"conic"}]);
    boxed["stroke"] = json!({"dash":[0.01, 8],"cap":"round"});
    boxed["rotate"] = json!(30);
    let mut scene = scene(vec![frame("frame", None), boxed], vec![]);
    fagent_scene_input::scene_diagnostics::report_canvas(&mut scene);
    let of = |root: &str| warnings(&scene, root, &[], &Value::Null);
    let (frame, alone) = (of("frame"), of("a"));
    let shown = report(vec![("frame", Some(&frame)), ("a", Some(&alone))]);
    assert_eq!(shown["total"], 4, "{shown}");
    let items = shown["items"].as_array().unwrap().iter();
    let properties: Vec<_> = items.map(|item| &item["property"]).collect();
    let all = ["fill", "cornerSmoothing", "stroke", "rotate"];
    assert_eq!(properties, all, "{shown}");
}

/// What Canvas2D leaves out of boxes is told like a missing vector, beside one.
#[test]
fn a_missing_property_is_told_for_the_picture_that_lacks_it() {
    let mut filled = frame("a", Some("frame"));
    filled["extraFills"] = json!([{"type":"conic"}]);
    let mut nodes = vec![frame("frame", None), frame("card", Some("frame"))];
    nodes.extend([filled, smooth("b", "card")]);
    nodes.push(json!({"id":"v","parentId":"card","kind":"vector","opacity":1}));
    let outside: Vec<_> = (0..LISTED)
        .map(|i| {
            let id = format!("v{i}");
            nodes.push(json!({"id":id,"parentId":"card","kind":"vector","opacity":1}));
            json!(format!("VECTOR_OUTSIDE_VIEW_BOX node={id} the path"))
        })
        .collect();
    let mut scene = scene(nodes, outside);
    let codes = |scene: &Value, root: &str| -> Vec<String> {
        let shown = report(vec![(
            root,
            Some(&warnings(scene, root, &[], &Value::Null)),
        )]);
        let items = shown["items"].as_array().unwrap().iter();
        items
            .map(|item| format!("{} {}", item["code"], item["nodeId"]).replace('"', ""))
            .collect()
    };
    // The scene of a `vello` server says nothing about it.
    assert!(codes(&scene, "a").is_empty());
    crate::vector_diagnostics::append(&mut scene, None);
    fagent_scene_input::scene_diagnostics::report_canvas(&mut scene);
    assert_eq!(codes(&scene, "a"), ["CANVAS_NOT_DRAWN a"]);
    // Both are listed, whatever else there is.
    let card = codes(&scene, "card");
    assert_eq!(card.len(), LISTED, "{card:?}");
    for code in ["CANVAS_NOT_DRAWN b", "VECTOR_NOT_DRAWN v"] {
        assert!(card.contains(&code.to_owned()), "{card:?}");
    }
}
