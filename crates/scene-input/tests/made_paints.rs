//! Noise, patterns, meshes and the effects that are made textures (Task 65, P10): their keys and
//! limits, tokens, styles, states, overrides and merge writes; and which node a pattern may repeat,
//! checked in full and for one batch alike.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::validate::{delta, reference_keys, Candidate};
use fagent_scene_input::{read_scope::*, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A root frame `home` in the theme `night`, with boxes, a tile `dots`, a group `box` around `inner`,
/// and `use`, an instance of the component `card`, which has a tile `spot` of its own. A second
/// root frame `other`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"night":"#eeeeee80"}}})),
        add(json!({"id":"half","name":"Half","type":"number",
            "value":{"default":0.5,"themes":{"night":0.25}}})),
    ]);
    let style = json!({"id":"dotted","name":"Dotted","kind":"fill","value":pattern("dots")});
    snapshot.styles.push(serde_json::from_value(style).unwrap());
    let solid = json!({"id":"red","name":"Red","kind":"fill","value":"#ff0000"});
    snapshot.styles.push(serde_json::from_value(solid).unwrap());
    let sized = || json!({"width":40,"height":40});
    let frame = |id: &str, props: Value| node(id, NodeKind::Frame, Some("page"), props);
    let boxed = |id: &str, parent: &str| node(id, NodeKind::Rectangle, Some(parent), sized());
    let whole = json!({"component":{"name":"Card"},"width":100,"height":100});
    snapshot.nodes.extend([
        node("page", NodeKind::Page, None, json!({})),
        frame("home", json!({"width":400,"height":400,"theme":"night"})),
        boxed("a", "home"),
        boxed("b", "home"),
        boxed("dots", "home"),
        node(
            "words",
            NodeKind::Text,
            Some("home"),
            json!({"text":"Go","styleId":"copy"}),
        ),
        node(
            "star",
            NodeKind::Vector,
            Some("home"),
            json!({"path":"M4 12h16"}),
        ),
        node("box", NodeKind::Group, Some("home"), sized()),
        boxed("inner", "box"),
        node(
            "use",
            NodeKind::Instance,
            Some("home"),
            json!({"componentId":"card"}),
        ),
        frame("other", json!({"width":400,"height":400})),
        boxed("away", "other"),
        frame("card", whole),
        boxed("front", "card"),
        boxed("spot", "card"),
    ]);
    snapshot
}

fn pattern(id: &str) -> Value {
    json!({"type":"pattern","nodeId":id})
}

fn merge(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        id: id.into(),
        props,
        merge: true,
    }
}

fn fill(id: &str, fill: Value) -> Operation {
    merge(id, json!({ "fill": fill }))
}

/// `before` after `ops`, checked as a whole and as one batch, which have to agree.
fn commit(before: &Snapshot, ops: &[Operation]) -> Result<Snapshot> {
    let base = Candidate::from_snapshot(before);
    let mut candidate = base.clone();
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    let ids = |keep: &dyn Fn(&String) -> bool| -> Vec<String> {
        changed.iter().filter(|id| keep(id)).cloned().collect()
    };
    let instances = |c: &Candidate| -> Vec<String> {
        let nodes = c.nodes.values().filter(|n| n.kind == NodeKind::Instance);
        nodes.map(|n| n.id.clone()).collect()
    };
    let nodes = ids(&|id| candidate.nodes.contains_key(id));
    let deleted = ids(&|id| base.nodes.contains_key(id) && !candidate.nodes.contains_key(id));
    let styles = ids(&|id| candidate.styles.contains_key(id));
    let batch = delta::Batch {
        nodes: &nodes,
        deleted: &deleted,
        notes: &[],
        tokens: &[],
        styles: &styles,
        max_nodes: MAX_NODES,
    };
    let of = instances(&base);
    let facts = delta::facts(&base, of.iter().map(String::as_str));
    let one = delta::validate_batch(&base, &candidate, &batch, &facts);
    let all = candidate.validate();
    let said = |e: &StorageError| (e.field.clone(), e.message.clone());
    assert_eq!(
        one.as_ref().err().map(said),
        all.as_ref().err().map(said),
        "one batch and the whole project"
    );
    all?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        styles: candidate.styles.into_values().collect(),
        ..before.clone()
    })
}

fn after(ops: &[Operation]) -> Result<Snapshot> {
    commit(&project(), ops)
}

/// The field and the message of the error, and the node it is about.
fn refused(ops: &[Operation]) -> (String, String, Option<String>) {
    let error = after(ops)
        .err()
        .unwrap_or_else(|| panic!("accepted: {ops:?}"));
    let node = error.node.as_ref().and_then(|node| node.node_id.clone());
    (error.field.unwrap_or_default(), error.message, node)
}

fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

/// The input of the scene of `frame`, as a whole project and as one frame gives it.
fn input(snapshot: &Snapshot, frame: &str) -> Value {
    let options = SceneOptions {
        frame_id: frame.into(),
        width: 400.0,
        height: 400.0,
        theme: "default".into(),
        state: "default".into(),
    };
    let input = make_input(snapshot, &options).unwrap();
    let scoped = ScopedSnapshot::validate(snapshot).unwrap();
    let one = scoped.make_input_with_scale(&options, 1.0).unwrap();
    assert_eq!(input, one);
    input
}

fn props<'a>(input: &'a Value, id: &str) -> &'a Value {
    let nodes = input["nodes"].as_array().unwrap();
    &nodes.iter().find(|n| n["id"] == id).unwrap()["props"]
}

#[test]
fn paints_are_kept_as_written_in_every_place_for_one() {
    for paint in [
        json!({"type":"noise"}),
        json!({"type":"noise","size":0.5,"density":1,"colors":["#fff","#0008","#123456"],
            "seed":4294967295_u32}),
        pattern("dots"),
        json!({"type":"pattern","nodeId":"dots","scale":0.01,"gap":10000,"offset":"column"}),
        json!({"type":"mesh","points":[[0,0,"#fff"],[1,0.5,"#0000"],[1,1,"#123"]]}),
    ] {
        for id in ["a", "home", "words", "star", "use"] {
            // The frame is around what would be repeated.
            if id == "home" && paint["type"] == "pattern" {
                continue;
            }
            let snapshot = after(&[fill(id, paint.clone())]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id}, {paint}: {e:?}"));
            assert_eq!(resolved(&snapshot, id)["fill"], paint, "{id}");
        }
        let stroked = json!({"stroke":{"color":paint,"width":2}});
        for id in ["a", "words"] {
            let snapshot = after(&[merge(id, stroked.clone())]).unwrap();
            assert_eq!(resolved(&snapshot, id)["stroke"]["color"], paint, "{id}");
        }
        let states = json!({"states":{"hover":{"fill":paint}}});
        let snapshot = after(&[merge("a", states)]).unwrap();
        assert_eq!(resolved(&snapshot, "a")["states"]["hover"]["fill"], paint);
        let over = json!({"overrides":{"front":{"fill":paint}}});
        let snapshot = after(&[merge("use", over)]).unwrap();
        assert_eq!(resolved(&snapshot, "use/front")["fill"], paint);
        // A paint is a value: it is never merged with the one before.
        let ops = [
            fill("a", json!({"type":"noise","seed":7})),
            fill("a", paint.clone()),
        ];
        assert_eq!(resolved(&after(&ops).unwrap(), "a")["fill"], paint);
    }
}

#[test]
fn tokens_and_styles_are_resolved_in_the_theme_of_the_node() {
    let token = |id: &str| json!({ "tokenId": id });
    let noise = json!({"type":"noise","size":token("size"),"density":token("half"),
        "colors":[token("ink"),{"styleId":"red"}]});
    let mesh =
        json!({"type":"mesh","points":[[0,0,token("ink")],[1,0,{"styleId":"red"}],[0,1,"#fff"]]});
    let tiles = json!({"type":"pattern","nodeId":"dots","scale":token("half"),"gap":token("size")});
    let effects = json!([{"type":"texture","size":token("size"),"radius":token("size")},
        {"type":"halftone","size":token("size"),"colors":[token("ink")]},
        {"type":"dither","size":2,"colors":[token("ink"),{"styleId":"red"}]}]);
    let ops = [
        fill("a", noise),
        fill("b", mesh),
        fill("inner", tiles),
        merge("a", json!({ "effects": effects })),
    ];
    let snapshot = after(&ops).unwrap();
    let props = resolved(&snapshot, "a");
    let ink = "#eeeeee80";
    assert_eq!(
        props["fill"],
        json!({"type":"noise","size":30,"density":0.25,"colors":[ink,"#ff0000"]})
    );
    assert_eq!(
        props["effects"],
        json!([{"type":"texture","size":30,"radius":30},{"type":"halftone","size":30,"colors":[ink]},
            {"type":"dither","size":2,"colors":[ink,"#ff0000"]}])
    );
    assert_eq!(
        resolved(&snapshot, "b")["fill"]["points"],
        json!([[0, 0, ink], [1, 0, "#ff0000"], [0, 1, "#fff"]])
    );
    assert_eq!(
        resolved(&snapshot, "inner")["fill"],
        json!({"type":"pattern","nodeId":"dots","scale":0.25,"gap":30})
    );
    let snapshot = after(&[merge("a", json!({"styleId":"dotted"}))]).unwrap();
    assert_eq!(resolved(&snapshot, "a")["fill"], pattern("dots"));
}

#[test]
fn mistakes_name_their_place() {
    let points = |points: Value| json!({"type":"mesh","points":points});
    let noise = |key: &str, value: Value| json!({"type":"noise",key:value});
    let tiles = |key: &str, value: Value| json!({"type":"pattern","nodeId":"dots",key:value});
    for (paint, field, says) in [
        (noise("size", json!(0.4)), "fill.size", "0.5..100"),
        (noise("size", json!(101)), "fill.size", "0.5..100"),
        (noise("density", json!(1.1)), "fill.density", "0..1"),
        (noise("colors", json!([])), "fill.colors", "1 to 3"),
        (noise("colors", json!("#fff")), "fill.colors", "1 to 3"),
        (
            noise("colors", json!(["#fff", "red"])),
            "fill.colors[1]",
            "#RGB",
        ),
        (noise("seed", json!(1.5)), "fill.seed", "whole number"),
        (noise("seed", json!(-1)), "fill.seed", "whole number"),
        (
            noise("scale", json!(1)),
            "fill.scale",
            "a noise paint, which takes size",
        ),
        (
            json!({"type":"pattern"}),
            "fill.nodeId",
            "nodeId of an authored node",
        ),
        (
            tiles("nodeId", json!("use/spot")),
            "fill.nodeId",
            "authored node",
        ),
        (tiles("scale", json!(0)), "fill.scale", "0.01..100"),
        (tiles("gap", json!(-1)), "fill.gap", "0..10000"),
        (
            tiles("offset", json!("diagonal")),
            "fill.offset",
            "row or column",
        ),
        (json!({"type":"mesh"}), "fill.points", "3 to 16"),
        (
            points(json!([[0, 0, "#fff"], [1, 1, "#fff"]])),
            "fill.points",
            "3 to 16",
        ),
        (
            points(json!([[0, 0, "#fff"], [1, 1.1, "#fff"], [0, 0, "#fff"]])),
            "fill.points[1]",
            "[x 0..1, y 0..1, color]",
        ),
        (
            points(json!([[0, 0, "#fff"], [1, 1], [0, 0, "#fff"]])),
            "fill.points[1]",
            "[x 0..1, y 0..1, color]",
        ),
        (
            points(json!([[0, 0, "#fff"], [1, 1, "#fff"], [0, 0, "blue"]])),
            "fill.points[2]",
            "#RGB",
        ),
        (noise("size", json!({"tokenId":"ink"})), "fill.size", "type"),
    ] {
        let (at, said, _) = refused(&[fill("a", paint.clone())]);
        assert_eq!(at, field, "{paint}: {said}");
        assert!(said.contains(says), "{paint}: {said}");
    }
    let effect = |of: Value| json!([of]);
    for (effects, field, says) in [
        (
            effect(json!({"type":"texture","size":2})),
            "effects[0].radius",
            "0..50",
        ),
        (
            effect(json!({"type":"texture","size":2,"radius":51})),
            "effects[0].radius",
            "0..50",
        ),
        (
            effect(json!({"type":"texture","radius":5})),
            "effects[0].size",
            "0.5..100",
        ),
        (
            effect(json!({"type":"halftone"})),
            "effects[0].size",
            "0.5..100",
        ),
        (
            effect(json!({"type":"halftone","size":4,"radius":2})),
            "effects[0].radius",
            "halftone takes",
        ),
        (
            effect(json!({"type":"halftone","size":4,"colors":["#fff","#000","#f00"]})),
            "effects[0].colors",
            "1 to 2",
        ),
        (
            effect(json!({"type":"dither","size":4,"colors":["#fff"]})),
            "effects[0].colors",
            "2 to 8",
        ),
        (
            effect(json!({"type":"dither","size":4,"colors":["#fff","x"]})),
            "effects[0].colors[1]",
            "#RGB",
        ),
        (
            json!([{"type":"dither","size":4},{"type":"dither","size":2}]),
            "effects[1].type",
            "one effect of each type",
        ),
    ] {
        let (at, said, _) = refused(&[merge("a", json!({ "effects": effects }))]);
        assert_eq!(at, field, "{effects}: {said}");
        assert!(said.contains(says), "{effects}: {said}");
    }
}

#[test]
fn a_pattern_repeats_another_node_of_its_root_frame() {
    let own = "the node itself or one around it";
    for (ops, at, says, on) in [
        (
            vec![fill("a", pattern("dot"))],
            "fill.nodeId",
            "did you mean `dots`?",
            "a",
        ),
        (
            vec![fill("a", pattern("away"))],
            "fill.nodeId",
            "another root frame",
            "a",
        ),
        (
            vec![fill("a", pattern("spot"))],
            "fill.nodeId",
            "another root frame",
            "a",
        ),
        (vec![fill("a", pattern("a"))], "fill.nodeId", own, "a"),
        (
            vec![fill("inner", pattern("box"))],
            "fill.nodeId",
            own,
            "inner",
        ),
        (
            vec![fill("inner", pattern("home"))],
            "fill.nodeId",
            own,
            "inner",
        ),
        (
            vec![merge(
                "a",
                json!({"states":{"hover":{"fill":pattern("a")}}}),
            )],
            "states.hover.fill.nodeId",
            own,
            "a",
        ),
        (
            vec![merge(
                "a",
                json!({"stroke":[{"color":"#fff"},{"color":pattern("away")}]}),
            )],
            "stroke[1].color.nodeId",
            "another root frame",
            "a",
        ),
        // Through a style, and the style itself.
        (
            vec![merge("away", json!({"styleId":"dotted"}))],
            "styleId",
            "another root frame",
            "away",
        ),
        (
            vec![fill("away", json!({"styleId":"dotted"}))],
            "fill.styleId",
            "another root",
            "away",
        ),
        // In a component only what its instances have.
        (
            vec![fill("front", pattern("dots"))],
            "fill.nodeId",
            "another root frame",
            "front",
        ),
        // An override may repeat what is in the instance, or beside it.
        (
            vec![merge(
                "use",
                json!({"overrides":{"front":{"fill":pattern("away")}}}),
            )],
            "fill.nodeId",
            "another root frame",
            "use/front",
        ),
        (
            vec![merge(
                "use",
                json!({"overrides":{"spot":{"fill":pattern("spot")}}}),
            )],
            "fill.nodeId",
            own,
            "use/spot",
        ),
    ] {
        let (field, said, node) = refused(&ops);
        assert_eq!((field.as_str(), node.as_deref()), (at, Some(on)), "{said}");
        assert!(said.contains(says), "{said}");
    }
    for (kind, is_one) in [
        (json!(true), true),
        (json!("luminance"), true),
        (json!(false), false),
    ] {
        let ops = [
            merge("dots", json!({ "isMask": kind })),
            fill("a", pattern("dots")),
        ];
        if !is_one {
            after(&ops).unwrap();
            continue;
        }
        let (field, said, node) = refused(&ops);
        assert_eq!(
            (field.as_str(), node.as_deref()),
            ("fill.nodeId", Some("a"))
        );
        assert!(said.contains("`dots` is a mask"), "{said}");
    }
    // What is in a node is not around it, and a component's tile is that of each instance.
    let ops = [
        fill("box", pattern("inner")),
        fill("front", pattern("spot")),
        merge(
            "use",
            json!({"overrides":{"spot":{"fill":pattern("dots")}}}),
        ),
    ];
    let snapshot = after(&ops).unwrap();
    let scene = input(&snapshot, "home");
    assert_eq!(props(&scene, "box")["fill"]["nodeId"], "inner");
    assert_eq!(props(&scene, "use/front")["fill"]["nodeId"], "use/spot");
    assert_eq!(props(&scene, "use/spot")["fill"]["nodeId"], "dots");
    // The instance's own fill is that of its root, for which `spot` is its own copy too.
    let scene = input(&after(&[fill("use", pattern("spot"))]).unwrap(), "home");
    assert_eq!(props(&scene, "use")["fill"]["nodeId"], "use/spot");
}

/// A master in a frame with other things: its instances elsewhere do not have those.
#[test]
fn a_component_repeats_only_what_is_in_it() {
    let master = Operation::CreateNode {
        id: "chip".into(),
        kind: NodeKind::Frame,
        parent_id: Some("home".into()),
        props: json!({"component":{"name":"Chip"},"width":40,"height":20,"fill":pattern("dots")}),
        index: None,
    };
    let (at, said, node) = refused(&[master]);
    assert_eq!(
        (at.as_str(), node.as_deref()),
        ("fill.nodeId", Some("chip"))
    );
    assert!(said.contains("outside component `chip`"), "{said}");
}

#[test]
fn patterns_that_need_themselves_are_refused() {
    let first = commit(&project(), &[fill("a", pattern("box"))]).unwrap();
    // `a` shows `box`, which would show `a`.
    let error = commit(&first, &[fill("inner", pattern("a"))])
        .err()
        .unwrap();
    assert!(
        error.message.contains("need themselves: `"),
        "{}",
        error.message
    );
    // The same by a move, by a style, and by an override in an instance.
    let moved = commit(&first, &[fill("b", pattern("a"))]).unwrap();
    let into = Operation::ReparentNode {
        id: "b".into(),
        parent_id: "box".into(),
        index: None,
    };
    assert!(commit(&moved, &[into])
        .err()
        .unwrap()
        .message
        .contains("need themselves"));
    let styled = commit(&first, &[merge("inner", json!({"styleId":"dotted"}))]).unwrap();
    let style = json!({"id":"dotted","name":"Dotted","kind":"fill","value":pattern("a")});
    let style = Operation::UpsertStyle {
        style: serde_json::from_value(style).unwrap(),
    };
    assert!(commit(&styled, &[style])
        .err()
        .unwrap()
        .message
        .contains("need themselves"));
    let card = commit(&project(), &[fill("front", pattern("spot"))]).unwrap();
    let turned = merge(
        "use",
        json!({"overrides":{"spot":{"fill":pattern("front")}}}),
    );
    assert!(commit(&card, &[turned])
        .err()
        .unwrap()
        .message
        .contains("need themselves"));

    // A chain is as long as components nest.
    let link = |i: usize| {
        let props = json!({"width":4,"height":4,"fill":match i {
            0 => json!("#fff"),
            _ => pattern(&format!("c{}", i - 1)),
        }});
        Operation::CreateNode {
            id: format!("c{i}"),
            kind: NodeKind::Rectangle,
            parent_id: Some("home".into()),
            props,
            index: None,
        }
    };
    let links = |count: usize| (0..count).map(link).collect::<Vec<_>>();
    assert!(after(&links(9)).is_ok());
    let (_, said, _) = refused(&links(10));
    assert!(said.contains("8 deep"), "{said}");
}

#[test]
fn a_node_that_is_repeated_stays_where_its_patterns_need_it() {
    let before = commit(&project(), &[fill("a", pattern("inner"))]).unwrap();
    let delete = |id: &str| Operation::DeleteSubtree { id: id.into() };
    for id in ["inner", "box"] {
        let error = commit(&before, &[delete(id)]).err().unwrap();
        assert_eq!(error.field.as_deref(), Some("fill.nodeId"));
        assert_eq!(
            error.node.unwrap().node_id.as_deref(),
            Some("a"),
            "names the user"
        );
        assert!(
            error.message.contains("`inner` does not exist"),
            "{}",
            error.message
        );
    }
    let away = Operation::ReparentNode {
        id: "box".into(),
        parent_id: "other".into(),
        index: None,
    };
    let error = commit(&before, &[away]).err().unwrap();
    assert!(error.message.contains("another root frame"));
    // Together with the pattern, or after it, it can go; hidden it stays, and shows nothing.
    assert!(commit(&before, &[delete("inner"), delete("a")]).is_ok());
    assert!(commit(&before, &[fill("a", json!("#fff")), delete("inner")]).is_ok());
    assert!(commit(&before, &[merge("inner", json!({"visible":false}))]).is_ok());
}

/// A change of the repeated node reaches what shows it: it is in the input of the same scene, and the
/// reference indexes find its users.
#[test]
fn a_repeated_node_is_referenced_and_in_the_key_of_its_scene() {
    let snapshot = after(&[fill("a", pattern("dots"))]).unwrap();
    let user = snapshot.nodes.iter().find(|n| n.id == "a").unwrap();
    let keys = reference_keys(&user.props);
    assert!(
        keys.contains("node:dots") && keys.contains("paint:pattern"),
        "{keys:?}"
    );
    assert!(references_of(&json!({"fill":{"type":"noise"}})).is_empty());
    let options = SceneOptions {
        frame_id: "home".into(),
        width: 400.0,
        height: 400.0,
        theme: "default".into(),
        state: "default".into(),
    };
    let key = |snapshot: &Snapshot| {
        let resolved = ResolvedNodes::new(snapshot, "default").unwrap();
        frame_content_basis(snapshot, &resolved, &options).unwrap()
    };
    let changed = commit(&snapshot, &[fill("dots", json!("#ff0000"))]).unwrap();
    assert_ne!(key(&snapshot), key(&changed));
}

#[test]
fn a_copy_repeats_the_copies() {
    let before = commit(
        &project(),
        &[
            fill("inner", pattern("dots")),
            fill("box", pattern("inner")),
            fill("front", pattern("spot")),
        ],
    )
    .unwrap();
    let copy = |id: &str| Operation::DuplicateSubtree {
        id: id.into(),
        prefix: "v2-".into(),
        parent_id: None,
        index: None,
    };
    let snapshot = commit(&before, &[copy("box")]).unwrap();
    assert_eq!(resolved(&snapshot, "v2-box")["fill"], pattern("v2-inner"));
    assert_eq!(resolved(&snapshot, "v2-inner")["fill"], pattern("dots"));
    let snapshot = commit(&before, &[copy("home")]).unwrap();
    assert_eq!(resolved(&snapshot, "v2-inner")["fill"], pattern("v2-dots"));
    let scene = input(&snapshot, "v2-home");
    assert_eq!(
        props(&scene, "v2-use/front")["fill"]["nodeId"],
        "v2-use/spot"
    );

    // Copied with its component, an instance still is one of the first, whose tile it names.
    let before = commit(&before, &[fill("use", pattern("spot"))]).unwrap();
    let snapshot = commit(&before, &[copy("page")]).unwrap();
    let scene = input(&snapshot, "v2-home");
    assert_eq!(props(&scene, "v2-use")["fill"]["nodeId"], "v2-use/spot");
}

/// An override reaches through instances in the component, and there names what those have.
#[test]
fn a_copy_of_instances_in_components_names_the_tiles_they_have() {
    let create = |id: &str, kind: NodeKind, parent: &str, props: Value| Operation::CreateNode {
        id: id.into(),
        kind,
        parent_id: Some(parent.into()),
        props,
        index: None,
    };
    // `panel` has an instance `button` of `card`; `both` is one of `panel`.
    let sized = |more: Value| {
        let mut props = json!({"width":80,"height":80});
        props
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        props
    };
    let whole = sized(json!({"component":{"name":"Panel"}}));
    let of =
        |component: &str, overrides: Value| json!({"componentId":component,"overrides":overrides});
    let within = json!({"front":{"fill":pattern("spot")}});
    let through = json!({"button/front":{"fill":["#fff", pattern("spot")],"states":{"hover":{"fill":pattern("mark")}}},
        "button":{"fill":pattern("spot")}, "mark":{"fill":pattern("dots")}});
    let before = commit(
        &project(),
        &[
            create("panel", NodeKind::Frame, "page", whole),
            create("mark", NodeKind::Rectangle, "panel", sized(json!({}))),
            create("button", NodeKind::Instance, "panel", of("card", within)),
            create("both", NodeKind::Instance, "home", of("panel", through)),
        ],
    )
    .unwrap();
    let copy = Operation::DuplicateSubtree {
        id: "page".into(),
        prefix: "x-".into(),
        parent_id: None,
        index: None,
    };
    let snapshot = commit(&before, &[copy]).unwrap();
    let copied = snapshot.nodes.iter().find(|n| n.id == "x-both").unwrap();
    let overrides = &copied.props["overrides"];
    assert_eq!(
        overrides["button/front"]["fill"],
        json!(["#fff", pattern("spot")])
    );
    // Beside the two is a node of the screen, which is copied.
    assert_eq!(overrides["mark"]["fill"], pattern("x-dots"));
    let scene = input(&snapshot, "x-home");
    let front = &props(&scene, "x-both/button/front");
    assert_eq!(front["fill"][1]["nodeId"], "x-both/button/spot");
    assert_eq!(front["states"]["hover"]["fill"]["nodeId"], "x-both/mark");
    assert_eq!(
        props(&scene, "x-both/button")["fill"]["nodeId"],
        "x-both/button/spot"
    );
}

/// What an instance has of a component that is defined in its own is no component with instances.
#[test]
fn an_override_in_a_copy_of_a_component_in_another_names_the_screen() {
    let small = json!({"component":{"name":"Small"},"width":20,"height":20});
    let ops = [
        Operation::CreateNode {
            id: "small".into(),
            kind: NodeKind::Frame,
            parent_id: Some("card".into()),
            props: small,
            index: None,
        },
        Operation::CreateNode {
            id: "leaf".into(),
            kind: NodeKind::Rectangle,
            parent_id: Some("small".into()),
            props: json!({"width":10,"height":10}),
            index: None,
        },
    ];
    let before = after(&ops).unwrap();
    let dotted = json!({"overrides":{"leaf":{"fill":pattern("dots")}}});
    let snapshot = commit(&before, &[merge("use", dotted)]).unwrap();
    let scene = input(&snapshot, "home");
    assert_eq!(props(&scene, "use/leaf")["fill"]["nodeId"], "dots");
    // The component itself may not.
    assert!(commit(&before, &[fill("leaf", pattern("dots"))]).is_err());
}

/// Noise over a color, and patterns in a list and in a style that is one.
#[test]
fn a_list_of_fills_takes_them_with_opacity_and_blend_mode() {
    let list = json!(["#ffcc00", {"type":"noise","opacity":0.4,"blendMode":"multiply"},
        {"type":"pattern","nodeId":"dots","opacity":{"tokenId":"half"}}]);
    let snapshot = after(&[fill("a", list)]).unwrap();
    let fills = &resolved(&snapshot, "a")["fill"];
    assert_eq!(fills[1]["blendMode"], "multiply");
    assert_eq!(fills[2]["opacity"], 0.25, "in the night theme");
    let scene = input(&snapshot, "home");
    assert_eq!(props(&scene, "a")["fill"][2]["nodeId"], "dots");

    let (at, said, _) = refused(&[fill("a", json!(["#fff", pattern("away")]))]);
    assert_eq!(at, "fill[1].nodeId", "{said}");
    let style =
        json!({"id":"dotted","name":"Dotted","kind":"fill","value":["#fff", pattern("dots")]});
    let style = Operation::UpsertStyle {
        style: serde_json::from_value(style).unwrap(),
    };
    let styled = merge("a", json!({"styleId":"dotted"}));
    assert!(after(&[style.clone(), styled]).is_ok());
    let (at, said, _) = refused(&[style, merge("away", json!({"styleId":"dotted"}))]);
    assert_eq!(at, "styleId", "{said}");
}
