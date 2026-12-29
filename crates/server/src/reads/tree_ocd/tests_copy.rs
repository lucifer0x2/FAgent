//! The pages as an agent writes them to another project: joined, `@in` lines included, or one
//! batch after the other. The copy has the same nodes, tokens and styles.
use super::tests_compare::{pages, source};
use super::tests_fixture::{design, node, Project};
use crate::ocd::compile;
use crate::reads::index::TreeIndex;
use fagent_storage::{Snapshot, PROPS};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub fn operations(source: &str) -> Value {
    let compiled = compile(source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    assert!(compiled.auto_ids.is_empty(), "{source}");
    json!(compiled.operations)
}

/// `operations` with the path data that the lines of vectors leave out, which a copy between
/// projects has to read on its own (`properties:["path"]`).
pub fn with_paths(mut operations: Value, s: &Snapshot) -> Value {
    let created = operations.as_array_mut().unwrap().iter_mut();
    for op in created.filter(|op| op["kind"] == "vector") {
        assert!(op["props"].get("path").is_none(), "{op}");
        let node = s.nodes.iter().find(|n| op["id"] == *n.id).unwrap();
        op["props"]["path"] = node.props["path"].clone();
    }
    operations
}

/// Every node of `copy` is the one of `s`, in the same place among those that were copied,
/// and what a frame and its masters hold is there.
pub fn same_nodes(copy: &Snapshot, s: &Snapshot, frame: &str, context: &str) {
    let (made, stored) = (TreeIndex::new(&copy.nodes), TreeIndex::new(&s.nodes));
    let mut complete = vec![frame];
    for node in &copy.nodes {
        let original = stored.get(&node.id).expect("a node of the project");
        let of = |n: &fagent_storage::Node| json!([n.parent_id, n.kind, n.props]);
        assert_eq!(of(node), of(original), "{context}");
        complete.extend(node.typed_props().component_id());
        let children: Vec<_> = made.children(&node.id);
        let children: Vec<_> = children.iter().map(|n| n.id.as_str()).collect();
        let expected = stored.children(&node.id);
        let expected: Vec<_> = expected.iter().map(|n| n.id.as_str()).collect();
        let copied = expected.iter().filter(|id| children.contains(id));
        assert!(
            copied.eq(&children),
            "{context}: {children:?} of {expected:?}"
        );
    }
    for root in complete {
        for (node, _) in stored.preorder(Some(root)) {
            assert!(made.get(&node.id).is_some(), "{context} lacks {}", node.id);
        }
    }
    let same = |a: Vec<Value>, b: Vec<Value>| a.iter().all(|item| b.contains(item));
    let items = |list: &Value| list.as_array().unwrap().clone();
    for (made, stored) in [
        (json!(copy.tokens), json!(s.tokens)),
        (json!(copy.styles), json!(s.styles)),
    ] {
        assert!(same(items(&made), items(&stored)), "{context}");
    }
}

#[test]
fn the_pages_of_a_self_contained_frame_create_the_same_nodes_in_an_empty_project() {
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
    let mut sizes = vec![
        json!({}),
        json!({"theme":"night"}),
        json!({"budget":4000}),
        json!({"budget":5000}),
    ];
    sizes.extend((1..40).map(|limit| json!({ "limit": limit })));
    let mut seen = BTreeSet::new();
    for mut args in sizes {
        args["frameId"] = json!("main");
        args["nodeFormat"] = json!("ocd");
        let pages = pages(&s, &args);
        let source = source(&pages);
        if !seen.insert(source.clone()) {
            continue;
        }
        // Every value has a shorthand or a key of its own: nothing fell back to raw props.
        assert!(!source.contains(" props={"), "{source}");
        let joined = operations(&source);
        // Without its path data a vector is refused, not made by mistake.
        let error = Project::empty().try_apply(joined.clone()).unwrap_err();
        assert_eq!(error.field.as_deref(), Some("props.path"));
        assert!(error
            .message
            .contains("copy the node with duplicate_subtree"));
        let copy = Project::empty();
        copy.apply(with_paths(joined.clone(), &s));
        let copy = copy.snapshot();
        same_nodes(&copy, &s, "main", &args.to_string());
        assert_eq!(
            (copy.nodes.len(), copy.tokens.len(), copy.styles.len()),
            (s.nodes.len(), s.tokens.len() - 1, s.styles.len() - 1)
        );
        // Each page compiles alone too, to its part of the whole, so one batch after the other
        // makes the same nodes.
        let sources = pages.iter().map(|p| p["source"].as_str().unwrap());
        let alone = sources.filter(|text| !text.is_empty()).map(operations);
        let alone: Vec<_> = alone.collect();
        let parts = alone.iter().flat_map(|ops| ops.as_array().unwrap());
        assert!(parts.eq(joined.as_array().unwrap()), "{args}");
        if args["limit"] == 7 {
            let copy = Project::empty();
            alone
                .into_iter()
                .for_each(|ops| copy.apply(with_paths(ops, &s)));
            same_nodes(&copy.snapshot(), &s, "main", "page after page");
        }
    }
}

/// The copy a reader makes of `frame`, from pages of every size, and the lines of one page.
fn copied(s: &Snapshot, frame: &str) -> String {
    for limit in 1..12 {
        let args = json!({"frameId":frame,"nodeFormat":"ocd","limit":limit});
        let copy = Project::empty();
        copy.apply(operations(&source(&pages(s, &args))));
        same_nodes(&copy.snapshot(), s, frame, &format!("limit {limit}"));
    }
    source(&pages(s, &json!({"frameId":frame,"nodeFormat":"ocd"})))
}

/// A page stands above the first node on it with all its props, so the source also has what
/// those name. The object forms show no page.
#[test]
fn a_printed_page_brings_the_tokens_and_styles_it_names() {
    let project = Project::empty();
    let token = |id: &str, value: Value| json!({"op":"upsert_token","token":{"id":id,"name":id,"type":"color","value":value}});
    let page = |id: &str, props: Value| json!({"op":"create_node","id":id,"kind":"page","parentId":null,"props":props});
    project.apply(json!([
        token("cream", json!({"default":"#FFF8E7","themes":{"night":"#101010"}})),
        token("paper", json!({"aliasId":"cream"})),
        token("dots", json!("#EEEEEE")),
        token("other", json!("#ABCDEF")),
        {"op":"upsert_style","style":{"id":"canvas","name":"canvas","kind":"fill","value":{"tokenId":"dots"}}},
        page("home", json!({"name":"Home","fill":{"tokenId":"paper"}})),
        page("library", json!({"styleId":"canvas"})),
        page("unused", json!({"fill":{"tokenId":"other"}})),
        master("m", "library", 0),
        rect("m-b", "m"),
        node("f", "frame", "home", json!({"width":9,"height":9})),
        instance("i", "m", "f", "#fff"),
    ]));
    let s = project.snapshot();
    let text = copied(&s, "f");
    let printed = |text: &str| -> Vec<_> {
        let lines = text.lines().filter(|line| line.starts_with('@'));
        lines
            .map(|line| line.split(' ').nth(1).unwrap().to_owned())
            .collect()
    };
    assert_eq!(printed(&text), ["cream", "dots", "paper", "canvas"]);
    // Expanded, no master is printed, so neither is its page.
    let expanded = json!({"frameId":"f","nodeFormat":"ocd","instances":"expand"});
    let expanded = source(&pages(&s, &expanded));
    assert_eq!(printed(&expanded), ["cream", "paper"]);
    let compact = pages(&s, &json!({"frameId":"f","compact":true})).remove(0);
    assert_eq!(
        (&compact["tokens"], &compact["styles"]),
        (&json!([]), &json!([]))
    );
}

fn page(id: &str) -> Value {
    json!({"op":"create_node","id":id,"kind":"page","parentId":null,"props":{}})
}

fn master(id: &str, parent: &str, index: usize) -> Value {
    let props = json!({"component":{"name":id},"width":10,"height":10});
    let mut op = node(id, "frame", parent, props);
    op["index"] = json!(index);
    op
}

/// `use` of `component`, as a child of `parent`.
fn instance(id: &str, component: &str, parent: &str, fill: &str) -> Value {
    let overrides = json!({format!("{component}-b"):{"fill":fill}});
    let props = json!({"componentId":component,"overrides":overrides});
    node(id, "instance", parent, props)
}

fn rect(id: &str, parent: &str) -> Value {
    node(
        id,
        "rectangle",
        parent,
        json!({"width":1,"height":1,"fill":"#111"}),
    )
}

#[test]
fn a_master_split_over_pages_still_takes_overrides() {
    let project = Project::empty();
    project.apply(json!([
        page("p"),
        master("m", "p", 0),
        rect("m-a", "m"),
        node("m-in", "frame", "m", json!({"width":5,"height":5})),
        rect("m-b", "m-in"),
        node("f", "frame", "p", json!({"width":9,"height":9})),
        instance("i", "m", "f", "#fff"),
    ]));
    let s = project.snapshot();
    copied(&s, "f");
    let args = json!({"frameId":"f","nodeFormat":"ocd","limit":3});
    let pages = pages(&s, &args);
    let text =
        "@in m-in\n  rect#m-b 1x1 fill=#111\n@in p\n  frame#f 9x9\n    use#i m m-b.fill=#fff\n";
    assert_eq!(pages[1]["source"], text);
}

#[test]
fn masters_keep_their_order_and_a_moved_one_says_its_place() {
    let project = Project::empty();
    // In project order `f`, `z`, `a`, `y`; `z` holds an instance of `y`.
    project.apply(json!([
        page("p"),
        master("y", "p", 0),
        rect("y-b", "y"),
        master("z", "p", 0),
        rect("z-b", "z"),
        instance("z-y", "y", "z", "#eee"),
        master("a", "p", 1),
        rect("a-b", "a"),
        json!({"op":"create_node","id":"f","kind":"frame","parentId":"p","index":0,"props":{"width":9,"height":9}}),
        instance("i", "a", "f", "#fff"),
        instance("j", "z", "f", "#fff"),
    ]));
    let text = copied(&project.snapshot(), "f");
    let lines = text
        .lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   "));
    let heads: Vec<_> = lines
        .map(|l| l.split(" 10x10").next().unwrap().trim())
        .collect();
    assert_eq!(
        heads,
        [
            "comp#y",
            "comp#z index=0",
            "comp#a index=1",
            "frame#f index=0 9x9"
        ]
    );
}
