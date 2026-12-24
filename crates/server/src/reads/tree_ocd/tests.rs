//! `nodeFormat:"ocd"` against the object form of the same read, and against storage.
use super::tests_decode::{all, read};
use super::tests_fixture::{design, node, Project};
use crate::ocd::compile;
use crate::reads::{index::TreeIndex, pagination, scoped_tree_fixture, viewports::Computed};
use crate::reads::{tree, tree_authored, tree_legacy, ReadRequest};
use fagent_storage::{read_scope::ScopedSnapshot, Snapshot, PROPS};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Every page of a read from the scoped and the full reader, which must agree byte for byte.
fn pages(s: &Snapshot, args: &Value) -> Vec<Value> {
    tool_pages(s, "get_design_context", args)
}

fn tool_pages(s: &Snapshot, tool: &str, args: &Value) -> Vec<Value> {
    let (mut args, mut out) = (args.clone(), Vec::new());
    args["projectId"] = json!(s.project_id);
    let budget = args["budget"].as_u64().unwrap_or(65_536) as usize;
    loop {
        let one = |scoped: bool| {
            let req: ReadRequest = serde_json::from_value(args.clone()).unwrap();
            let computed = req.viewports.is_some().then(|| computed(s));
            let (scope, offset) = pagination::scope(s, tool, &req).unwrap();
            let page = match scoped {
                true => {
                    let scoped = ScopedSnapshot::validate(s).unwrap();
                    // As `tree::read_shared` routes them.
                    let id = args["nodeId"].as_str().unwrap_or_default();
                    match tool == "get_outline" && !id.contains('/') {
                        true => tree_authored::read(&scoped, tool, req, scope, offset),
                        false => tree::read_scoped(&scoped, tool, req, scope, offset, computed),
                    }
                }
                false => tree_legacy::read(s, tool, req, scope, offset, computed),
            };
            page.unwrap_or_else(|e| panic!("{args} {:?}", e.value()))
        };
        let page = one(true);
        assert_eq!(page.to_string(), one(false).to_string(), "{args}");
        assert!(page.to_string().len() <= budget, "{args}");
        let next = page["nextCursor"].clone();
        assert_eq!(page["truncated"], !next.is_null());
        out.push(page);
        if next.is_null() {
            return out;
        }
        assert!(out.len() < 500);
        args["cursor"] = next;
    }
}

/// Made-up measurements at two viewports: equal, different, hidden and missing ones.
fn computed(s: &Snapshot) -> Computed {
    let expanded = fagent_storage::instances::expand(&s.nodes).unwrap();
    let (mut bounds, mut lines) = (BTreeMap::new(), BTreeMap::new());
    for (i, node) in expanded.iter().enumerate() {
        let mut first = json!({"x":i,"y":0.5,"width":100.015625,"height":20});
        let second = match i % 4 {
            0 => first.clone(),
            1 => json!({"x":i,"y":3,"width":80,"height":4.25}),
            _ => Value::Null,
        };
        if i % 3 == 0 {
            first["hidden"] = json!(true);
        }
        let line = json!([{"text":"a // b=c \"d\"","x":0,"y":12,"width":9}]);
        let line = if node.props.get("text").is_some() {
            line
        } else {
            json!([])
        };
        bounds.insert(node.id.clone(), vec![first, second]);
        let second = if i % 2 == 0 {
            line.clone()
        } else {
            Value::Null
        };
        lines.insert(node.id.clone(), vec![line, second]);
    }
    let viewport = |width| json!({"viewport":{"width":width,"height":800},"status":"ready"});
    Computed {
        metadata: json!({"status":"ready","viewports":[viewport(390),viewport(320)]}),
        bounds,
        reflow: Some(true),
        lines,
        diagnostics: Vec::new(),
    }
}

/// A node as both forms can say it. `sortKey` is the order of the lines, `childCount` the
/// number of virtual nodes the printed master gives, and `overrides` and `componentId` repeat
/// props; `textEscaped` is how the text itself is written.
fn facts(mut node: Value) -> Value {
    let object = node.as_object_mut().unwrap();
    for key in [
        "sortKey",
        "childCount",
        "overrides",
        "componentId",
        "textEscaped",
        "computed",
    ] {
        object.remove(key);
    }
    node
}

/// The OCD pages of `args` say everything its object pages say.
fn same_as_objects(s: &Snapshot, args: Value) {
    let budgetless = |mut args: Value| {
        args.as_object_mut().unwrap().remove("budget");
        args.as_object_mut().unwrap().remove("limit");
        args
    };
    let objects = pages(s, &budgetless(args.clone()));
    let mut compact = budgetless(args.clone());
    compact["compact"] = json!(true);
    let compact = pages(s, &compact);
    let mut wanted = args.clone();
    wanted["nodeFormat"] = json!("ocd");
    let ocd = pages(s, &wanted);
    let actual = read(&ocd);

    // The needed masters, in any order, then the scope in order; a master whose tree is in the
    // scope or in another master is not repeated.
    let components = all(&objects, "components");
    let defined = components
        .iter()
        .flat_map(|c| c["nodes"].as_array().unwrap());
    let mut masters: BTreeMap<String, Value> = BTreeMap::new();
    for node in defined {
        let mut node = facts(node.clone());
        if node["kind"] == "instance" {
            // Its component's props with its own on top; the component is defined beside it.
            node.as_object_mut().unwrap().remove("resolvedProps");
        }
        masters.insert(node["id"].as_str().unwrap().into(), node);
    }
    let scope: Vec<_> = all(&objects, "nodes").into_iter().map(facts).collect();
    let (read_masters, read_scope) = actual.nodes.split_at(actual.nodes.len() - scope.len());
    for (expected, actual) in scope.iter().zip(read_scope) {
        // The filter hides props from both forms, resolved ones included.
        let mut actual = actual.clone();
        if let (Some(keys), Some(props)) = (
            args["properties"].as_array(),
            actual
                .get_mut("resolvedProps")
                .and_then(Value::as_object_mut),
        ) {
            props.retain(|key, _| keys.contains(&json!(key)));
        }
        if args["properties"].is_array() && expected["kind"] == "instance" {
            // An instance line always names its component and overrides.
            actual["props"] = expected["props"].clone();
        }
        assert_eq!(&actual, expected, "{args}");
    }
    let mut seen = BTreeSet::new();
    for node in read_masters {
        let id = node["id"].as_str().unwrap();
        assert!(seen.insert(id), "{id} twice");
        let mut node = node.clone();
        node.as_object_mut().unwrap().remove("computedBounds");
        assert_eq!(&node, &masters[id], "{args}");
    }
    for (id, node) in &masters {
        let printed = seen.contains(id.as_str()) || scope.iter().any(|n| n["id"] == **id);
        assert!(printed, "{args} lacks {node}");
    }

    for (field, printed) in [("tokens", &actual.tokens), ("styles", &actual.styles)] {
        let expected = all(&compact, field);
        assert_eq!(
            printed.len() + all(&ocd, field).len(),
            expected.len(),
            "{field}"
        );
        for mut item in expected {
            let resolved = item
                .as_object_mut()
                .unwrap()
                .remove("resolvedValue")
                .unwrap();
            let Some(printed) = printed.get(item["id"].as_str().unwrap()) else {
                continue;
            };
            assert_eq!(*printed, item);
            if field == "tokens" {
                let theme = ocd[0]["theme"].as_str().unwrap();
                assert_eq!(actual.token(item["id"].as_str().unwrap(), theme), resolved);
            }
        }
    }
    for field in ["notes", "assets", "fonts"] {
        assert_eq!(all(&ocd, field), all(&compact, field), "{field}");
    }
    assert_eq!(ocd[0]["resources"], "referenced");
    for field in [
        "navigation",
        "reflow",
        "theme",
        "scope",
        "revision",
        "projectId",
    ] {
        assert_eq!(ocd[0][field], compact[0][field], "{field}");
    }
    let mut measured = ocd[0]["computed"].clone();
    if let Some(computed) = measured.as_object_mut() {
        assert!(computed.remove("boundsFormat").is_some());
    }
    assert_eq!(measured, compact[0]["computed"]);
    if args["budget"].is_null() {
        for field in ["diagnostics", "animated"] {
            assert_eq!(ocd[0][field], compact[0][field], "{field}");
        }
    }
    // Measurements of virtual children, which the object form keeps on their instance.
    let mut children = BTreeMap::new();
    for node in all(&objects, "nodes") {
        for (id, value) in node["computed"]["children"]
            .as_object()
            .into_iter()
            .flatten()
        {
            let text = value["lines"][0].as_array().is_some_and(|l| !l.is_empty());
            let lines = if text {
                value["lines"].clone()
            } else {
                Value::Null
            };
            children.insert(id.clone(), json!({"bounds":value["bounds"],"lines":lines}));
        }
    }
    assert_eq!(actual.virtual_children, children);
}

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

fn source(pages: &[Value]) -> String {
    pages
        .iter()
        .map(|p| p["source"].as_str().unwrap())
        .collect()
}

/// Nodes as a write leaves them: `sortKey` only orders siblings, so its order is compared.
fn stored(s: &Snapshot) -> Vec<Value> {
    let index = TreeIndex::new(&s.nodes);
    let mut out = Vec::new();
    for page in ["library", "home"] {
        for (node, _) in index.preorder(Some(page)) {
            out.push(
                json!({"id":node.id,"parentId":node.parent_id,"kind":node.kind,"props":node.props}),
            );
        }
    }
    out
}

#[test]
fn the_source_of_a_self_contained_frame_creates_the_same_nodes_in_an_empty_project() {
    let project = design();
    let s = project.snapshot();
    let covered: BTreeSet<_> = s
        .nodes
        .iter()
        .flat_map(|n| n.props.as_object().unwrap().keys())
        .chain(
            s.styles
                .iter()
                .flat_map(|s| s.value.as_object().into_iter().flat_map(|o| o.keys())),
        )
        .collect();
    for spec in PROPS {
        assert!(
            covered.iter().any(|key| *key == spec.key),
            "{} is not in the fixture",
            spec.key
        );
    }
    for args in [
        json!({}),
        json!({"theme":"night"}),
        json!({"budget":5000}),
        json!({"limit":5}),
    ] {
        let mut args = args;
        args["frameId"] = json!("main");
        args["nodeFormat"] = json!("ocd");
        let source = source(&pages(&s, &args));
        // Every value has a shorthand or a key of its own: nothing fell back to raw props.
        assert!(!source.contains(" props={"), "{source}");
        let compiled = compile(&source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        assert!(compiled.auto_ids.is_empty());
        let copy = Project::empty();
        copy.apply(json!(compiled.operations));
        let copy = copy.snapshot();
        assert_eq!(stored(&copy), stored(&s), "{args}");
        for token in &copy.tokens {
            assert!(s.tokens.contains(token), "{token:?}");
        }
        for style in &copy.styles {
            assert!(s.styles.contains(style), "{style:?}");
        }
        assert_eq!(
            (copy.tokens.len(), copy.styles.len()),
            (s.tokens.len() - 1, s.styles.len() - 1)
        );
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
                args.as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                let mut lines = args.clone();
                lines["nodeFormat"] = json!("ocd");
                let lines = tool_pages(s, "get_outline", &lines);
                args.as_object_mut().unwrap().remove("limit");
                args.as_object_mut().unwrap().remove("budget");
                let objects = all(&tool_pages(s, "get_outline", &args), "nodes");
                let actual = read(&lines).nodes;
                assert_eq!(actual.len(), objects.len(), "{args}");
                for (line, object) in actual.iter().zip(&objects) {
                    let props = line["props"].as_object().unwrap();
                    for key in ["id", "parentId", "kind", "childCount", "omittedChildren"] {
                        assert_eq!(line[key], object[key], "{key} {args} {line}");
                    }
                    for key in ["name", "componentId", "overrides"] {
                        let value = props.get(key).unwrap_or(&Value::Null);
                        assert_eq!(*value, object[key], "{key} {args}");
                    }
                    for (key, value) in object["props"].as_object().into_iter().flatten() {
                        assert_eq!(props[key], *value, "{key} {args}");
                    }
                }
                assert!(lines[0].get("nodes").is_none() && lines[0].get("limits").is_none());
            }
        }
    }
}
