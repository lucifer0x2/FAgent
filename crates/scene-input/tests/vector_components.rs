//! A vector as a component of its own (Task 61, phase 3): what an instance of an icon is, which
//! keys it takes, where it may stand, and that components count as before.
mod fixture_support;
use fagent_scene_input::{
    instances::INSTANCE_KEYS,
    validate::{
        delta::{facts, validate_batch, Batch},
        Candidate,
    },
    *,
};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

/// The icon `search` in the frame `icons` on the page `library`, whose frame `master` is a
/// component too, and the frame `bar` on the page `home`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let token = |id: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"type":"color","value":value})).unwrap()
    };
    snapshot.tokens.extend([
        token("ink", json!("#111827")),
        token(
            "pri",
            json!({"default":"#2563EB","themes":{"night":"#93C5FD"}}),
        ),
    ]);
    let frame = json!({"width":390,"height":56});
    snapshot.nodes.extend([
        node("icons", NodeKind::Frame, Some("library"), frame.clone()),
        node(
            "search",
            NodeKind::Vector,
            Some("icons"),
            json!({"component":{"name":"search"},"path":SEARCH,"stroke":{"color":{"tokenId":"ink"},"width":2},
                "states":{"hover":{"stroke":{"color":"#ff0000"}}}}),
        ),
        node("home", NodeKind::Page, None, json!({})),
        node("bar", NodeKind::Frame, Some("home"), frame),
    ]);
    snapshot
}

fn create(id: &str, kind: NodeKind, parent: &str, props: Value) -> Operation {
    Operation::CreateNode {
        id: id.into(),
        kind,
        parent_id: Some(parent.into()),
        props,
        index: None,
    }
}

/// An instance `use` of `search` with `props` of its own.
fn instance(parent: &str, props: Value) -> Operation {
    let mut props = props;
    props["componentId"] = json!("search");
    create("use", NodeKind::Instance, parent, props)
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        ..before
    })
}

fn refused(ops: &[Operation]) -> StorageError {
    match commit(ops) {
        Err(error) => error,
        Ok(_) => panic!("accepted: {ops:?}"),
    }
}

/// The nodes of the instance `use` in `theme`.
fn placed(snapshot: &Snapshot, theme: &str) -> Vec<Node> {
    let nodes = resolved_expanded_nodes(snapshot, theme).unwrap();
    let own = |n: &Node| n.id == "use" || n.id.starts_with("use/");
    nodes.into_iter().filter(own).collect()
}

/// AC 1: one node of the kind of its master, with the instance's own paint, size and states over
/// those of the icon.
#[test]
fn an_instance_of_an_icon_is_one_vector() {
    let own = json!({"width":16,"height":16,"stroke":{"color":{"tokenId":"pri"}},"opacity":0.5,
        "states":{"hover":{"opacity":1}}});
    let snapshot = commit(&[instance("bar", own)]).unwrap();
    for (theme, color) in [("default", "#2563EB"), ("night", "#93C5FD")] {
        let [only] = &placed(&snapshot, theme)[..] else {
            panic!("more than one node");
        };
        assert_eq!(only.kind, NodeKind::Vector);
        assert_eq!(only.parent_id.as_deref(), Some("bar"));
        // The width of the icon's stroke stays, at rest and hovered.
        assert_eq!(
            only.props,
            json!({"path":SEARCH,"width":16,"height":16,"opacity":0.5,"effectiveTheme":theme,
                "stroke":{"color":color,"width":2},
                "states":{"hover":{"opacity":1,"stroke":{"color":"#ff0000","width":2}}}})
        );
    }
    // An instance of a frame stays a frame.
    let framed = create(
        "use",
        NodeKind::Instance,
        "bar",
        json!({"componentId":"master","clip":false,"layout":{"mode":"row"}}),
    );
    let nodes = placed(&commit(&[framed]).unwrap(), "default");
    assert_eq!(nodes[0].kind, NodeKind::Frame);
    assert_eq!(nodes.len(), 2);
}

/// AC 2, for keys on the instance and for an override of an instance inside a master.
#[test]
fn keys_a_vector_does_not_take_fail_on_the_instance_by_name() {
    let wrong = [
        ("layout", json!({"mode":"row"})),
        ("theme", json!("night")),
        ("clip", json!(true)),
        ("radius", json!(4)),
        ("cornerSmoothing", json!(0.6)),
        ("repeat", json!({"type":"radial","count":4})),
    ];
    let left: Vec<&str> = INSTANCE_KEYS
        .iter()
        .copied()
        .filter(|key| wrong.iter().all(|(other, _)| other != key))
        .collect();
    for (key, value) in &wrong {
        let error = refused(&[instance("bar", json!({(*key):value}))]);
        assert_eq!(
            (error.code.as_str(), error.op_index),
            ("VALIDATION_FAILED", Some(0))
        );
        assert_eq!(error.field.as_deref(), Some(&*format!("props.{key}")));
        assert_eq!(
            error.message,
            format!("'{key}' does not apply to an instance of `search`, which is a vector; put the instance in a frame for that")
        );
        let node = error.node.unwrap();
        assert_eq!(
            (node.node_id.as_deref(), node.node_kind.as_deref()),
            (Some("use"), Some("instance"))
        );
        assert_eq!(node.allowed_keys.unwrap(), left, "{key}");
        // An instance of a frame takes the same key.
        let mut framed = json!({"componentId":"master"});
        framed[*key] = value.clone();
        commit(&[create("use", NodeKind::Instance, "bar", framed)]).unwrap();
    }
    let nested = create(
        "ic",
        NodeKind::Instance,
        "master",
        json!({"componentId":"search"}),
    );
    let button = |patch: Value| {
        create(
            "use",
            NodeKind::Instance,
            "bar",
            json!({"componentId":"master","overrides":{"ic":patch}}),
        )
    };
    let error = refused(&[nested.clone(), button(json!({"radius":4}))]);
    assert_eq!(error.field.as_deref(), Some("props.overrides.ic.radius"));
    // The icon itself is no target of its instance.
    let error = refused(&[instance(
        "bar",
        json!({"overrides":{"search":{"fill":"#fff"}}}),
    )]);
    assert_eq!(error.field.as_deref(), Some("props.overrides.search"));
    // AC 3: the override recolors it and adds a state; everything else is the icon's.
    let patch = json!({"stroke":{"color":{"tokenId":"pri"}},
        "states":{"pressed":{"stroke":{"color":"#00ff00"}}}});
    let snapshot = commit(&[nested, button(patch)]).unwrap();
    let nodes = placed(&snapshot, "night");
    let ic = nodes.iter().find(|n| n.id == "use/ic").unwrap();
    assert_eq!(ic.kind, NodeKind::Vector);
    assert_eq!(ic.props["stroke"], json!({"color":"#93C5FD","width":2}));
    assert_eq!(
        ic.props["states"],
        json!({"hover":{"stroke":{"color":"#ff0000","width":2}},
            "pressed":{"stroke":{"color":"#00ff00","width":2}}})
    );
}

/// AC 4: created, moved or pointed at an icon, an instance under a page fails like the icon.
#[test]
fn an_instance_of_an_icon_stands_where_an_icon_may() {
    let message = "A page shows only frames; put the vector in a frame, for example frame#icons";
    let own = refused(&[create(
        "own",
        NodeKind::Vector,
        "home",
        json!({ "path": SEARCH }),
    )]);
    assert_eq!(own.message, message);
    let framed = create(
        "use",
        NodeKind::Instance,
        "home",
        json!({"componentId":"master"}),
    );
    commit(std::slice::from_ref(&framed)).unwrap();
    let moved = Operation::ReparentNode {
        id: "use".into(),
        parent_id: "home".into(),
        index: None,
    };
    let pointed = update("use", json!({"componentId":"search"}));
    for ops in [
        vec![instance("home", json!({}))],
        vec![instance("bar", json!({})), moved],
        vec![framed, pointed],
    ] {
        let error = refused(&ops);
        assert_eq!(
            (error.code, error.field, error.message.as_str()),
            (own.code.clone(), own.field.clone(), message)
        );
        assert_eq!(error.op_index, Some(ops.len() - 1));
        assert_eq!(error.node.unwrap().node_id.as_deref(), Some("use"));
    }
}

/// AC 4: an icon has no slots, so nothing goes into an instance of it, whatever it names.
#[test]
fn an_instance_of_an_icon_takes_no_children() {
    for props in [json!({}), json!({"slotId":"search"})] {
        let child = create("child", NodeKind::Rectangle, "use", props);
        let error = refused(&[instance("bar", json!({})), child]);
        assert_eq!(error.field.as_deref(), Some("parentId"));
        assert_eq!(
            error.message,
            "Instance `use` takes no children: its master `search` is a vector, which has no slots"
        );
        assert_eq!(error.node.unwrap().node_id.as_deref(), Some("child"));
    }
}

/// AC 5: an icon at the end of a chain of masters counts as a component frame there does.
#[test]
fn an_icon_counts_as_one_component_level() {
    let chain = |length: usize, last: &str| {
        let mut ops = Vec::new();
        for i in (0..length).rev() {
            let target = match i + 1 == length {
                true => last.to_owned(),
                false => format!("c{}", i + 1),
            };
            let size = json!({"width":10,"height":10,"component":{"name":"C"}});
            ops.push(create(&format!("c{i}"), NodeKind::Frame, "library", size));
            let props = json!({ "componentId": target });
            ops.push(create(
                &format!("i{i}"),
                NodeKind::Instance,
                &format!("c{i}"),
                props,
            ));
        }
        ops
    };
    for last in ["search", "master"] {
        commit(&chain(7, last)).unwrap();
        assert_eq!(refused(&chain(8, last)).code, "INSTANCE_DEPTH", "{last}");
    }
}

/// An instance has the path of its icon and cannot change it. It is read at the icon alone, not
/// again for each instance under each theme: thousands of them would hold up a commit for seconds.
#[test]
fn the_path_of_an_icon_is_read_once_for_all_its_instances() {
    let nested = json!({"componentId":"search"});
    let framed = json!({"componentId":"master"});
    let snapshot = commit(&[
        instance("bar", json!({})),
        create("ic", NodeKind::Instance, "master", nested),
    ])
    .unwrap();
    let mut candidate = Candidate::from_snapshot(&snapshot);
    // No commit stores this; it shows who reads the path.
    candidate.nodes.get_mut("search").unwrap().props["path"] = json!("M0 0#");
    for id in ["use", "ic"] {
        validate::check_node(&candidate, &candidate.nodes[id]).unwrap();
    }
    // Nor is it for the icon in a button, by a batch that adds the button.
    let mut after = candidate.clone();
    let mut changed = BTreeSet::new();
    let button = create("button", NodeKind::Instance, "bar", framed);
    after.apply(&button, &mut changed).unwrap();
    let batch = Batch {
        nodes: &["button".into()],
        deleted: &[],
        notes: &[],
        tokens: &[],
        styles: &[],
        max_nodes: MAX_NODES,
    };
    let users = ["use", "ic", "nested"];
    let before = facts(&candidate, users.into_iter());
    let next = validate_batch(&candidate, &after, &batch, &before).unwrap();
    // The button, its label and its icon.
    assert_eq!(next.total(), before.total() + 3);
    let error = candidate.validate().unwrap_err();
    assert_eq!(error.field.as_deref(), Some("props.path"));
    assert_eq!(error.node.unwrap().node_id.as_deref(), Some("search"));
    // What the instance states is still checked on the path's entries.
    let entry = json!([{"d":"M0 0h5","stroke":{"width":3}}]);
    candidate.nodes.get_mut("search").unwrap().props =
        json!({"component":{"name":"search"},"path":entry});
    let error = validate::check_node(&candidate, &candidate.nodes["use"]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("props.path[0].stroke.color"));
}

/// An icon is always laid out in a frame, so its own `fill` needs room like that of any child; left
/// to the layout, the frame of all icons would not be drawn.
#[test]
fn an_icon_does_not_fill_a_parent_that_hugs_it() {
    let row = |width: Value| {
        let layout = json!({"mode":"row"});
        create(
            "row",
            NodeKind::Group,
            "icons",
            json!({"width":width,"height":24,"layout":layout}),
        )
    };
    let icon = |width: Value| {
        create(
            "wide",
            NodeKind::Vector,
            "row",
            json!({"component":{"name":"Wide"},"path":SEARCH,"width":width}),
        )
    };
    commit(&[row(json!(100)), icon(json!("fill"))]).unwrap();
    commit(&[row(json!("hug")), icon(json!(48))]).unwrap();
    let error = refused(&[row(json!("hug")), icon(json!("fill"))]);
    assert_eq!(error.field.as_deref(), Some("width"));
    assert_eq!(error.node.unwrap().node_id.as_deref(), Some("wide"));
}

/// `component` on a vector has the shape it has on a frame, and what names a component says so.
#[test]
fn the_component_of_a_vector_is_checked_like_that_of_a_frame() {
    let error = refused(&[update("search", json!({"component":{"name":""}}))]);
    assert_eq!(error.field.as_deref(), Some("props.component"));
    // Links and motion stay out of components.
    let error = refused(&[update("search", json!({"links":[{"to":"bar"}]}))]);
    assert_eq!(
        error.message,
        "Component subtrees cannot carry links, flowStart or animations"
    );
    // Without its `component` nothing can be made of it.
    let unset = Operation::UpdateNode {
        id: "search".into(),
        props: json!({"component":null}),
        merge: true,
    };
    let error = refused(&[instance("bar", json!({})), unset]);
    assert_eq!(error.field.as_deref(), Some("props.componentId"));
    assert_eq!(
        error.message,
        "`search` is a vector without props.component; an instance needs a component frame or vector"
    );
    let error = refused(&[create(
        "use",
        NodeKind::Instance,
        "bar",
        json!({"componentId":"serch"}),
    )]);
    assert_eq!(
        error.node.unwrap().suggestion.as_deref(),
        Some("search"),
        "icons are among the components"
    );
    let boxed = json!({"component":{"name":"Box"}});
    let error = refused(&[create("box", NodeKind::Rectangle, "bar", boxed)]);
    assert_eq!(
        error.message,
        "Only a frame or a vector can be a component ('component' on rectangle node)"
    );
}
