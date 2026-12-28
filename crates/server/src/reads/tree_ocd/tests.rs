//! `nodeFormat:"ocd"` against the object form of the same read, and against storage.
use super::tests_compare::{pages, same_as_objects, same_outline};
use super::tests_fixture::{design, node, Project};
use crate::reads::{index::TreeIndex, pagination, scoped_tree_fixture, tree_legacy, ReadRequest};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[test]
fn every_page_size_and_option_says_what_the_object_form_says() {
    let project = design();
    let s = project.snapshot();
    let viewports = json!([{"width":390,"height":800},{"width":320,"height":800}]);
    for base in [
        json!({}),
        json!({"theme":"night","statesMode":"resolved"}),
        json!({"viewports":viewports,"notes":"all"}),
        json!({"instances":"expand","viewports":viewports,"statesMode":"resolved"}),
        json!({"depth":0}),
        json!({"depth":1,"theme":"night"}),
        json!({"depth":2,"instances":"expand"}),
        json!({"properties":["name","text","fill","visible","states"],"statesMode":"resolved"}),
        json!({"notes":"none","instances":"expand","properties":["width"]}),
    ] {
        for (page, frames) in [
            (json!({}), &["main", "panel", "card"][..]),
            (json!({"budget":5000}), &["main"]),
            (json!({"limit":9}), &["card"]),
        ] {
            let mut args = base.clone();
            args.as_object_mut()
                .unwrap()
                .extend(page.as_object().unwrap().clone());
            for frame in frames {
                args["frameId"] = json!(frame);
                same_as_objects(&s, args.clone());
            }
        }
    }
}

#[test]
fn scopes_under_themes_and_shared_masters_say_what_the_object_form_says() {
    let (_dir, storage, id) = scoped_tree_fixture::fixture();
    let stored = storage.snapshot(&id).unwrap();
    for s in [&stored, &scoped_tree_fixture::reordered(&stored)] {
        for frame in ["frame", "definitions", "nested-master"] {
            for theme in ["default", "night", "day"] {
                for instances in ["reference", "expand"] {
                    let args = json!({"frameId":frame,"theme":theme,"instances":instances,"statesMode":"resolved"});
                    same_as_objects(s, args.clone());
                    if theme == "night" {
                        let mut small = args;
                        small["limit"] = json!(2);
                        same_as_objects(s, small);
                    }
                }
            }
        }
    }
}

#[test]
fn what_ocd_cannot_say_stays_in_its_json_form_on_the_same_page() {
    let project = Project::empty();
    project.apply(json!([
        // Two theme names that are attributes of an `@token` line.
        {"op":"upsert_token","token":{"id":"odd","name":"odd","type":"color","value":{"default":"#fff","themes":{"type":"#000"}}}},
        // Only a fill: as a line it would be a fill style.
        {"op":"upsert_style","style":{"id":"ink","name":"ink","kind":"text","value":{"fill":"#111"}}},
        {"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}},
        node("f", "frame", "p", json!({"width":10,"height":10,"fill":{"tokenId":"odd"},"layout":{"mode":"row"}})),
        node("t", "text", "f", json!({"text":"x","styleId":"ink","fontId":"lato","fontSize":10,"lineHeight":10,"width":4,"height":10}))
    ]));
    let mut s = project.snapshot();
    let args = json!({"frameId":"f","nodeFormat":"ocd","theme":"type"});
    let page = pages(&s, &args).remove(0);
    assert_eq!(
        page["tokens"],
        json!([{"id":"odd","name":"odd","type":"color","value":{"default":"#fff","themes":{"type":"#000"}},"resolvedValue":"#000"}])
    );
    assert_eq!(page["styles"][0]["value"], json!({"fill":"#111"}));
    assert_eq!(
        page["source"],
        "page#p\n  frame#f 10x10 row fill=$odd\n    text#t .ink 4x10 font=lato size=10/10 \"x\"\n"
    );
    // A stored row no write would leave: the root has no height, which a line would add.
    s.nodes.iter_mut().find(|n| n.id == "f").unwrap().props =
        json!({"width":10,"layout":{"mode":"row"}});
    let req: ReadRequest =
        serde_json::from_value(json!({"projectId":s.project_id,"frameId":"f","nodeFormat":"ocd"}))
            .unwrap();
    let nodes = s.nodes.clone();
    let index = TreeIndex::new(&nodes);
    let ordered = index.preorder(Some("f"));
    let mut resolved = nodes.clone();
    for node in &mut resolved {
        node.props["effectiveTheme"] = json!("default");
    }
    let by_id = resolved.iter().map(|n| (n.id.as_str(), n)).collect();
    let referenced = crate::reads::compact::Referenced::default();
    let source = super::Source {
        snapshot: &s,
        req: &req,
        theme: "default",
        index: &index,
        authored: &index,
        expanded: &index,
        resolved: &by_id,
        computed: None,
        ordered: &ordered,
        referenced: &referenced,
    };
    let tokens = |_: &str| Ok(BTreeMap::new());
    let page = super::respond(json!({"source":""}), source, tokens, Vec::new(), 0, "").unwrap();
    assert_eq!(
        page["nodes"][0]["props"],
        json!({"width":10,"layout":{"mode":"row"}})
    );
    let text = page["source"].as_str().unwrap();
    assert!(
        text.starts_with("page#p\n  // f is in nodes: OCD cannot say it\n@in f\n  text#t"),
        "{text}"
    );
}

#[test]
fn a_line_larger_than_the_budget_is_an_error_that_names_the_node() {
    let project = Project::empty();
    let text = "word ".repeat(900);
    project.apply(json!([
        {"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}},
        node("f", "frame", "p", json!({"width":10,"height":10})),
        node("t", "text", "f", json!({"text":text,"fontId":"lato","fontSize":10,"lineHeight":10}))
    ]));
    let s = project.snapshot();
    let req =
        json!({"projectId":s.project_id,"frameId":"f","nodeFormat":"ocd","budget":2048,"limit":2});
    let req: ReadRequest = serde_json::from_value(req).unwrap();
    let read = |offset| {
        let (scope, _) = pagination::scope(&s, "get_design_context", &req).unwrap();
        tree_legacy::read(&s, "get_design_context", req.clone(), scope, offset, None)
    };
    assert_eq!(read(0).unwrap()["truncated"], true);
    let error = read(1).unwrap_err().value()["error"].clone();
    assert_eq!(error["code"], "CONTEXT_ITEM_TOO_LARGE", "{error}");
    assert_eq!(
        (&error["field"], &error["itemId"]),
        (&json!("source"), &json!("t"))
    );
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("pass properties"));
}

/// The summary of what is animated takes only room the first entry of a page leaves, counted as
/// the page writes it: each line of an instance's measured children is indented.
#[test]
fn an_optional_summary_never_keeps_an_entry_from_its_page() {
    let project = Project::empty();
    let create = |id: String, parent: &str, props: Value| node(&id, "rectangle", parent, props);
    let size = json!({"width":5,"height":5});
    let page = json!({"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}});
    let master = json!({"component":{"name":"m"},"width":9,"height":9});
    let mut ops = vec![page, node("m", "frame", "p", master)];
    ops.extend((0..100).map(|i| create(format!("c{i}"), "m", size.clone())));
    ops.push(node("f", "frame", "p", size.clone()));
    ops.push(node("i", "instance", "f", json!({"componentId":"m"})));
    ops.extend((0..60).map(|i| create(format!("t{i}"), "f", size.clone())));
    project.apply(json!(ops));
    let still = project.snapshot();
    let fade = json!([{"name":"fade","duration":200,"keyframes":[{"opacity":0.5}]}]);
    let animate = |i| json!({"op":"update_node","id":format!("t{i}"),"props":{"animations":fade}});
    project.apply((0..60).map(animate).collect());
    let moving = project.snapshot();
    let viewports = json!([{"width":390,"height":800},{"width":320,"height":800}]);
    for budget in (7_000..11_000).step_by(250) {
        let args = json!({"frameId":"f","nodeFormat":"ocd","viewports":viewports,"budget":budget});
        // `pages` fails on the error of an entry that is too large.
        assert!(pages(&still, &args)[0].get("animated").is_none());
        let some = |page: &Value| !page["animated"].is_null();
        assert!(pages(&moving, &args).iter().any(some), "{budget}");
    }
}

/// `get_outline` lines hold the entries of the object form, in the same order.
#[test]
fn an_outline_as_lines_says_what_the_object_form_says() {
    let project = design();
    let s = project.snapshot();
    let mut deep = Vec::new();
    let mut parent = "main".to_owned();
    for i in 0..12 {
        let id = format!("deep-{i}");
        // Names that look like lines, indentation or comments, and the same name everywhere.
        let name = "x\n      page#main \"y\" // childCount=9";
        deep.push(node(&id, "group", &parent, json!({ "name": name })));
        parent = id;
    }
    project.apply(json!(deep));
    let s = [s, project.snapshot()];
    for s in &s {
        for scope in [
            json!({}),
            json!({"nodeId":"home"}),
            json!({"nodeId":"tile"}),
            json!({"frameId":"panel"}),
            json!({"nodeId":"go/button-icon"}),
        ] {
            for extra in [
                json!({}),
                json!({"depth":1}),
                json!({"depth":0}),
                json!({"limit":3}),
                json!({"budget":1200}),
                json!({"properties":["text","width","layout","component"]}),
            ] {
                let mut args = scope.clone();
                let extra = extra.as_object().unwrap().clone();
                args.as_object_mut().unwrap().extend(extra);
                same_outline(s, args);
            }
        }
    }
}

/// A master inside the frame that uses it is defined in its place: whole, whatever the filter
/// and the depth leave of the frame, and once.
#[test]
fn a_master_in_the_scope_is_defined_once_and_whole() {
    let project = Project::empty();
    let rect = json!({"name":"R","width":1,"height":1,"fill":"#111"});
    let master = json!({"component":{"name":"M"},"width":10,"height":10,"fill":"#222"});
    project.apply(json!([
        {"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}},
        node("f", "frame", "p", json!({"name":"F","width":90,"height":90,"fill":"#333"})),
        node("g", "group", "f", json!({"name":"G","width":90,"height":90})),
        node("m", "frame", "g", master),
        node("m-in", "frame", "m", json!({"width":5,"height":5,"fill":"#444"})),
        node("m-r", "rectangle", "m-in", rect.clone()),
        node("i", "instance", "f", json!({"componentId":"m","opacity":0.5,"overrides":{"m-r":{"fill":"#fff"}}})),
        node("r", "rectangle", "f", rect)
    ]));
    let s = project.snapshot();
    let viewports = json!([{"width":390,"height":800},{"width":320,"height":800}]);
    for depth in [
        json!(null),
        json!(0),
        json!(1),
        json!(2),
        json!(3),
        json!(4),
    ] {
        for properties in [json!(null), json!(["name"]), json!(["fill", "height"])] {
            for viewports in [json!(null), viewports.clone()] {
                for page in [json!({}), json!({"limit":1}), json!({"limit":3})] {
                    let mut args = json!({"frameId":"f"});
                    let options = [
                        ("depth", &depth),
                        ("properties", &properties),
                        ("viewports", &viewports),
                    ];
                    for (key, value) in options.into_iter().filter(|(_, v)| !v.is_null()) {
                        args[key] = value.clone();
                    }
                    args.as_object_mut()
                        .unwrap()
                        .extend(page.as_object().unwrap().clone());
                    same_as_objects(&s, args);
                }
            }
        }
    }
    let filtered = json!({"frameId":"f","properties":["name"],"nodeFormat":"ocd"});
    let text = pages(&s, &filtered).remove(0)["source"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        text.contains("rect#m-r 1x1 fill=#111 \"R\"") && text.contains("rect#r \"R\""),
        "{text}"
    );
}

/// A filter hides what decides a resolved value: the comment then gives that value.
#[test]
fn a_filter_never_leaves_a_value_that_the_line_contradicts() {
    let project = Project::empty();
    let text =
        json!({"text":"x","fontFamily":"Lato","fontWeight":700,"fontSize":10,"lineHeight":10});
    let mut nodes = vec![
        json!({"op":"upsert_token","token":{"id":"bold","name":"bold","type":"number","value":700}}),
        json!({"op":"upsert_style","style":{"id":"strong","name":"strong","kind":"text","value":{"fontFamily":"Lato","fontWeight":{"tokenId":"bold"},"fontSize":10,"lineHeight":10}}}),
        json!({"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}}),
        node("f", "frame", "p", json!({"width":90,"height":90})),
        node("bold-text", "text", "f", text),
        node(
            "styled",
            "text",
            "f",
            json!({"text":"x","styleId":"strong"}),
        ),
        node(
            "light",
            "text",
            "f",
            json!({"text":"x","styleId":"strong","fontWeight":400}),
        ),
    ];
    let shown = json!([{"maxWidth":300,"props":{"visible":true}}]);
    let hidden = json!([{"maxWidth":300,"props":{"visible":false}}]);
    for (i, props) in [
        json!({"visible":false}),
        json!({"visible":false,"opacity":0.6}),
        json!({"visible":false,"opacity":0}),
        json!({"visible":false,"responsive":shown}),
        json!({"visible":false,"opacity":0.6,"responsive":shown}),
        json!({"visible":true,"opacity":0.6,"responsive":hidden}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut props = props;
        props["width"] = json!(1);
        props["height"] = json!(1);
        nodes.push(node(&format!("n{i}"), "rectangle", "f", props));
    }
    project.apply(json!(nodes));
    let s = project.snapshot();
    let keys = [
        "visible",
        "opacity",
        "responsive",
        "fontFamily",
        "fontWeight",
        "fontId",
        "styleId",
        "fontStyle",
    ];
    for mask in 0..1usize << keys.len() {
        let some = keys.iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1);
        let some: Vec<_> = some.map(|(_, key)| key).collect();
        same_as_objects(&s, json!({"frameId":"f","properties":some}));
    }
    same_as_objects(&s, json!({"frameId":"f"}));
    let args = json!({"frameId":"f","properties":["visible","opacity"],"nodeFormat":"ocd"});
    let text = pages(&s, &args).remove(0)["source"]
        .as_str()
        .unwrap()
        .to_owned();
    for line in [
        "rect#n1 visible=false opacity=0.6\n",
        "rect#n3 visible=false // resolved={\"opacity\":null}\n",
        "rect#n4 visible=false opacity=0.6 // resolved={\"opacity\":0.6}\n",
    ] {
        assert!(text.contains(line), "{line} {text}");
    }
}
