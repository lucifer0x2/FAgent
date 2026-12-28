//! Compares the OCD form of a read with its object form, and a copy made from it with storage.
use super::tests_decode::{all, read, Read, ELSEWHERE};
use crate::reads::{index::TreeIndex, pagination, viewports::Computed};
use crate::reads::{tree, tree_authored, tree_legacy, ReadRequest};
use fagent_storage::read_scope::{ReadView, ScopedSnapshot};
use fagent_storage::{NodeKind, Snapshot};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Every page of a read from the scoped reader, on a snapshot and on a node-memory view, and
/// from the full one, which must agree byte for byte.
pub fn pages(s: &Snapshot, args: &Value) -> Vec<Value> {
    tool_pages(s, "get_design_context", args)
}

pub fn tool_pages(s: &Snapshot, tool: &str, args: &Value) -> Vec<Value> {
    let (mut args, mut out) = (args.clone(), Vec::new());
    args["projectId"] = json!(s.project_id);
    let budget = args["budget"].as_u64().unwrap_or(65_536) as usize;
    let scoped = ScopedSnapshot::validate(s).unwrap();
    // Node memory orders siblings by their key alone, which storage keeps distinct.
    let mut keys = BTreeSet::new();
    let distinct = s
        .nodes
        .iter()
        .all(|n| keys.insert((&n.parent_id, n.sort_key)));
    let view = ReadView::new(s.clone());
    let memory = distinct.then(|| view.scoped());
    loop {
        let one = |scoped: Option<&ScopedSnapshot>| {
            let req: ReadRequest = serde_json::from_value(args.clone()).unwrap();
            let computed = req.viewports.is_some().then(|| computed(s));
            let (scope, offset) = pagination::scope(s, tool, &req).unwrap();
            // As `tree::read_shared` routes them.
            let id = args["nodeId"].as_str().unwrap_or_default();
            let page = match scoped {
                Some(scoped) if tool == "get_outline" && !id.contains('/') => {
                    tree_authored::read(scoped, tool, req, scope, offset)
                }
                Some(scoped) => tree::read_scoped(scoped, tool, req, scope, offset, computed),
                None => tree_legacy::read(s, tool, req, scope, offset, computed),
            };
            page.unwrap_or_else(|e| panic!("{args} {:?}", e.value()))
        };
        let page = one(Some(&scoped));
        for other in [None, memory.as_ref()] {
            assert_eq!(page.to_string(), one(other).to_string(), "{args}");
        }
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
    let (component, overrides) = (node["componentId"].clone(), node["overrides"].clone());
    if node["kind"] == "instance" {
        // An instance line always names its component and overrides, filtered or not.
        for (key, value) in [("componentId", component), ("overrides", overrides)] {
            if !value.is_null() {
                node["props"][key] = value;
            }
        }
    }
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
    if object["kind"] == "instance" {
        // Its component's props with its own on top; the component is defined beside it.
        object.remove("resolvedProps");
    }
    node
}

fn id(node: &Value) -> &str {
    node["id"].as_str().unwrap()
}

/// The OCD pages of `args` say everything its object pages say.
pub fn same_as_objects(s: &Snapshot, args: Value) {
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

    same_nodes(&objects, &actual, &args);
    same_order(s, &actual, &args);
    same_resources(s, &objects, &compact, &ocd, &actual);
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
    same_virtual_children(&objects, &actual);
}

/// The lines of an outline say what its object form says, in the same order.
pub fn same_outline(s: &Snapshot, mut args: Value) {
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
        let counts = ["childCount", "omittedChildren", "pathBytes", "pathParts"];
        for key in ["id", "parentId", "kind"].into_iter().chain(counts) {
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
    for page in &lines {
        let elsewhere = page["source"].as_str().unwrap().contains(ELSEWHERE);
        assert_eq!(page.get("nodes").is_some(), elsewhere);
        assert!(page.get("limits").is_none());
    }
}

/// Every listed node and every node of a needed master once, and nothing else. A node of a
/// master is complete, listed or not.
fn same_nodes(objects: &[Value], actual: &Read, args: &Value) {
    let mut scope = all(objects, "nodes");
    let mut expected: BTreeMap<String, Value> = BTreeMap::new();
    let components = all(objects, "components");
    let defined = components.iter().map(|c| c["nodes"].as_array().unwrap());
    for node in defined.flatten() {
        expected.insert(id(node).into(), facts(node.clone()));
    }
    let masters: BTreeSet<String> = expected.keys().cloned().collect();
    for node in &mut scope {
        match expected.get_mut(id(node)) {
            Some(complete) if !node["computedBounds"].is_null() => {
                complete["computedBounds"] = node["computedBounds"].clone()
            }
            Some(_) => {}
            None => _ = expected.insert(id(node).into(), facts(node.clone())),
        }
    }
    let mut seen = BTreeSet::new();
    for node in &actual.nodes {
        assert!(seen.insert(id(node)), "{args}: {} twice", id(node));
        let mut node = node.clone();
        let wanted = expected
            .get(id(&node))
            .unwrap_or_else(|| panic!("{args}: {node} is not in the object form"));
        // The filter hides props from both forms, resolved ones included.
        let filter = args["properties"].as_array();
        if let Some(keys) = filter.filter(|_| !masters.contains(id(&node))) {
            if let Some(props) = node.get_mut("resolvedProps").and_then(Value::as_object_mut) {
                props.retain(|key, _| keys.contains(&json!(key)));
            }
        }
        if wanted.get("computedBounds").is_none() {
            node.as_object_mut().unwrap().remove("computedBounds");
        }
        assert_eq!(&node, wanted, "{args}");
    }
    for id in expected.keys() {
        assert!(seen.contains(id.as_str()), "{args} lacks {id}");
    }
    let scope: Vec<_> = scope.iter().map(id).collect();
    let order = actual.nodes.iter().map(id);
    let order: Vec<_> = order.filter(|id| scope.contains(id)).collect();
    assert_eq!(order, scope, "{args}");
}

/// The siblings a reader has under each parent are in project order.
fn same_order(s: &Snapshot, actual: &Read, args: &Value) {
    let index = TreeIndex::new(&s.nodes);
    for (parent, children) in &actual.children {
        // Virtual parents have the order of the lines, compared with the object form.
        let known = index.get(parent).is_some() && !actual.incomplete.contains(parent);
        if !known || args["instances"] == "expand" {
            continue;
        }
        let stored = index.children(parent).into_iter().map(|n| n.id.as_str());
        let stored: Vec<_> = stored
            .filter(|id| children.iter().any(|c| c == id))
            .collect();
        assert_eq!(*children, stored, "{args}: children of {parent}");
    }
}

/// The resources of the compact form and those the printed pages name, which the object forms
/// do not show.
fn same_resources(
    s: &Snapshot,
    objects: &[Value],
    compact: &[Value],
    ocd: &[Value],
    actual: &Read,
) {
    let pages = || s.nodes.iter().filter(|n| n.kind == NodeKind::Page);
    let above = pages().filter(|n| actual.pages.contains(&n.id));
    let shown = actual.nodes.iter().map(|n| &n["props"]);
    let needed = named(s, above.map(|n| &n.props).chain(shown).collect());
    // A read cut by `depth` names those of masters it does not reach, as the compact form does.
    let possible = named(s, pages().map(|n| &n.props).collect());
    for (field, printed) in [("tokens", &actual.tokens), ("styles", &actual.styles)] {
        let elsewhere = all(ocd, field);
        let kept = all(compact, field);
        let kept: BTreeSet<_> = kept.iter().map(id).collect();
        let items = || printed.values().chain(&elsewhere);
        let mut expected = all(objects, field);
        expected.retain(|item| {
            let key = (field, id(item).to_owned());
            let there = items().any(|x| id(x) == id(item));
            let kept = kept.contains(id(item));
            match there {
                true => assert!(kept || possible.contains(&key), "{key:?} is not named"),
                false => assert!(!needed.contains(&key), "no {key:?}"),
            }
            there
        });
        assert_eq!(printed.len() + elsewhere.len(), expected.len(), "{field}");
        for mut item in expected {
            let Some(printed) = printed.get(id(&item)) else {
                assert!(elsewhere.contains(&item), "{item}");
                continue;
            };
            let resolved = item.as_object_mut().unwrap().remove("resolvedValue");
            assert_eq!(*printed, item);
            if field == "tokens" {
                let theme = ocd[0]["theme"].as_str().unwrap();
                assert_eq!(Some(actual.token(id(&item), theme)), resolved);
            }
        }
    }
    // A theme in use has a token that declares it, when there is one: in the compact form it may
    // be one that nothing names.
    let tokens = |pages| all(pages, "tokens").into_iter();
    let printed: Vec<_> = tokens(ocd).chain(actual.tokens.values().cloned()).collect();
    for node in &actual.nodes {
        let theme = node["effectiveTheme"].as_str().unwrap();
        let declares = |token: &Value| token["value"]["themes"].get(theme).is_some();
        let declared = printed.iter().any(declares);
        assert!(
            declared || !tokens(objects).any(|t| declares(&t)),
            "{theme}"
        );
    }
}

/// The tokens and styles `props` name, directly or through each other.
fn named<'a>(s: &'a Snapshot, mut pending: Vec<&'a Value>) -> BTreeSet<(&'static str, String)> {
    let mut found = BTreeSet::new();
    while let Some(value) = pending.pop() {
        for (key, inner) in value.as_object().into_iter().flatten() {
            let id = inner.as_str().unwrap_or_default();
            let (field, target) = match key.as_str() {
                "tokenId" | "aliasId" => {
                    let token = s.tokens.iter().find(|t| t.id == id);
                    ("tokens", token.map(|t| &t.value))
                }
                "styleId" => {
                    let style = s.styles.iter().find(|x| x.id == id);
                    ("styles", style.map(|x| &x.value))
                }
                _ => {
                    pending.push(inner);
                    continue;
                }
            };
            if found.insert((field, id.to_owned())) {
                pending.extend(target);
            }
        }
        pending.extend(value.as_array().into_iter().flatten());
    }
    found
}

/// Measurements of virtual children, which the object form keeps on their instance.
fn same_virtual_children(objects: &[Value], actual: &Read) {
    let mut children = BTreeMap::new();
    for node in all(objects, "nodes") {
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

/// The pages joined as they are, `@in` lines included: what an agent has after the last one.
pub fn source(pages: &[Value]) -> String {
    pages
        .iter()
        .map(|p| p["source"].as_str().unwrap())
        .collect()
}
