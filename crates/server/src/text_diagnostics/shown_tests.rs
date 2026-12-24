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
    let warnings = |root: &str| warnings(&scene, root, &["meant".into()]);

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
    let found = warnings(&whole, "frame", &[]);
    let shown = report(vec![("frame", Some(&found))]);
    assert_eq!(shown["total"], 510);
    assert!(shown.get("atLeast").is_none(), "{shown}");

    let glyphs = json!("GLYPH_DIAGNOSTICS_LIMIT +4 more warnings");
    let found = warnings(
        &scene(vec![frame("frame", None)], vec![glyphs]),
        "frame",
        &[],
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
        warnings(&scene(nodes, Vec::new()), prefix, &[])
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
