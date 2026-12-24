use super::*;

fn node(id: &str, parent: Option<&str>) -> Value {
    json!({"id":id,"parentId":parent,"kind":"text","opacity":1.0})
}

fn issue(id: &str, severity: &str) -> Value {
    json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":severity,"nodeId":id,"fontId":"f","scope":"s","intentionalOverflow":false,"outsideLineCount":3,
        "box":{"x":10.0,"y":10.0,"width":50.0,"height":20.0},"message":"long",
        "examples":[
            {"lineIndex":0,"advance":{"x":10.0,"baselineY":24.0,"width":62.345678,"outsideOwnBox":true},"ink":{"x":10.4,"y":12.0,"width":61.0,"height":15.0,"outsideOwnBox":true},"clipNodeIds":["frame"]},
            {"lineIndex":1,"advance":{"x":10.0,"baselineY":44.0,"width":30.0,"outsideOwnBox":false},"ink":{"x":10.0,"y":32.0,"width":30.0,"height":15.25,"outsideOwnBox":true},"clipNodeIds":["frame","card"]}]})
}

fn summary(omitted: u64) -> Value {
    json!({"code":SUMMARY,"reportedNodes":1,"omittedNodes":omitted})
}

fn scene(nodes: Vec<Value>, diagnostics: Vec<Value>) -> Value {
    json!({"nodes":nodes,"diagnostics":diagnostics})
}

#[test]
fn an_overflow_says_by_how_much_and_what_clips_it() {
    let scene = scene(
        vec![node("frame", None), node("title", Some("frame"))],
        vec![issue("title", "warning"), summary(0)],
    );
    let found = warnings(&scene, "frame");
    assert_eq!(
        report(vec![("frame", Some(&found))]),
        json!({"total":1,"items":[{"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":"title","outsideLineCount":3,
            "outsideBy":{"right":12.35,"bottom":17.25},"clipNodeIds":["frame","card"]}]})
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
    let mut nodes = vec![node("frame", None), node("sibling", Some("frame"))];
    let mut issues = Vec::new();
    for i in 0..10 {
        nodes.push(node(&format!("s{i}"), Some("sibling")));
        issues.push(issue(&format!("s{i}"), "warning"));
    }
    nodes.push(node("card", Some("frame")));
    let mut hidden = node("ghost", Some("card"));
    hidden["hidden"] = json!(true);
    let mut faded = node("faded", Some("card"));
    faded["opacity"] = json!(0.0);
    nodes.extend([hidden, faded, node("under", Some("faded"))]);
    nodes.push(node("label", Some("card")));
    for id in ["ghost", "faded", "under", "label", "card"] {
        issues.push(issue(id, if id == "card" { "info" } else { "warning" }));
    }
    issues.push(json!(
        "MISSING_GLYPH node=label font=f: cmap has no mapping for U+1F984"
    ));
    issues.push(json!(
        "MISSING_GLYPH node=s1 font=f: cmap has no mapping for U+1F984"
    ));
    issues.push(json!("Asset photo failed readiness"));
    issues.push(json!("STATE_NOT_DECLARED"));
    issues.push(json!({"code":"OTHER","severity":"info","nodeId":"label"}));
    let scene = scene(nodes, issues);

    let card = report(vec![("card", Some(&warnings(&scene, "card")))]);
    assert_eq!(card["total"], 2, "{card}");
    assert_eq!(card["items"][0]["nodeId"], "label");
    assert_eq!(
        card["items"][1],
        json!({"code":"MISSING_GLYPH","severity":"warning","nodeId":"label","message":"font=f: cmap has no mapping for U+1F984"})
    );
    let sibling = report(vec![("sibling", Some(&warnings(&scene, "sibling")))]);
    assert_eq!(sibling["total"], 11);
    assert_eq!(sibling["items"].as_array().unwrap().len(), LISTED);
    assert_eq!(warnings(&scene, "gone"), Warnings::default());
}

#[test]
fn a_list_the_scene_had_cut_gives_a_least_total() {
    let nodes = || vec![node("frame", None), node("a", Some("frame"))];
    let total = |diagnostics: Vec<Value>| {
        let found = warnings(&scene(nodes(), diagnostics), "frame");
        let report = report(vec![("frame", Some(&found))]);
        (report["total"].clone(), report.get("atLeast").cloned())
    };
    let all = Some(json!(true));
    let warning = issue("a", "warning");
    assert_eq!(
        total(vec![warning.clone(), summary(3)]),
        (json!(1), all.clone())
    );
    // Info comes last, so a cut that kept some of it kept every warning.
    let info = issue("a", "info");
    assert_eq!(total(vec![warning, info, summary(3)]), (json!(1), None));
    let glyphs = json!("GLYPH_DIAGNOSTICS_LIMIT +4 more warnings");
    assert_eq!(total(vec![glyphs]), (json!(0), all));
}

#[test]
fn pictures_take_turns_and_unknown_ones_are_named() {
    let many = |prefix: &str| {
        let ids: Vec<_> = (0..6).map(|i| format!("{prefix}{i}")).collect();
        let nodes = ids.iter().map(|id| node(id, None)).collect::<Vec<_>>();
        let issues = ids.iter().map(|id| issue(id, "warning")).collect();
        let mut scene = scene(nodes, issues);
        for node in scene["nodes"].as_array_mut().unwrap() {
            node["parentId"] = json!(prefix);
        }
        let root = node(prefix, None);
        scene["nodes"].as_array_mut().unwrap().insert(0, root);
        warnings(&scene, prefix)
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
