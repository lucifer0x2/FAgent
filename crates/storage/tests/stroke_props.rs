mod common;
use common::*;
use fagent_storage::*;
use serde_json::{json, Value};
use std::sync::Arc;

fn token(id: &str, token_type: &str, value: Value) -> Operation {
    Operation::UpsertToken {
        token: Token {
            id: id.into(),
            name: id.into(),
            token_type: token_type.into(),
            value,
        },
    }
}

/// A project with the initial tree, a color token, a dimension token and a fill style.
fn project() -> (tempfile::TempDir, Store, Arc<Project>) {
    let (temp, store, p) = setup();
    let mut ops = vec![
        token("line", "color", json!("#D0D5DD")),
        token("hairline", "dimension", json!(2)),
        Operation::UpsertStyle {
            style: Style {
                id: "edge".into(),
                name: "Edge".into(),
                kind: "fill".into(),
                value: json!({"tokenId":"line"}),
            },
        },
    ];
    ops.extend(initial());
    p.apply_batch(request(&p, 0, "initial", ops)).unwrap();
    (temp, store, p)
}

fn rect(id: &str, stroke: Value) -> Operation {
    create(
        id,
        NodeKind::Rectangle,
        Some("frame"),
        json!({"width":40,"height":20,"stroke":stroke}),
    )
}

fn reject(p: &Project, op: Operation) -> StorageError {
    p.apply_batch(request(p, 1, "reject", vec![op]))
        .unwrap_err()
}

#[test]
fn accepts_uniform_per_side_token_and_style_strokes_on_box_kinds() {
    let (_temp, _store, p) = project();
    let sides = json!(["#D0D5DD", "#D0D5DD", "#667085", "#D0D5DD"]);
    let ops = vec![
        rect("a", json!({"color":"#D0D5DD"})),
        rect("b", json!({"color":sides,"width":[1,1,2,1]})),
        rect(
            "c",
            json!({"color":{"tokenId":"line"},"width":{"tokenId":"hairline"},"align":"outside"}),
        ),
        rect("d", json!({"color":{"styleId":"edge"}})),
        rect(
            "e",
            json!({"color":"#000","width":[0,0,{"tokenId":"hairline"},0]}),
        ),
        create(
            "f",
            NodeKind::Frame,
            Some("frame"),
            json!({"width":10,"height":10,"stroke":{"color":"#000"}}),
        ),
        create(
            "g",
            NodeKind::Group,
            Some("frame"),
            json!({"stroke":{"color":"#000","align":"center"}}),
        ),
    ];
    let result = p.apply_batch(request(&p, 1, "strokes", ops)).unwrap();
    assert_eq!(result.committed_revision, 2);
    let s = p.snapshot().unwrap();
    let node = |id: &str| s.nodes.iter().find(|n| n.id == id).unwrap().clone();
    assert_eq!(
        node("c").props["stroke"]["color"],
        json!({"tokenId":"line"}),
        "authored kept"
    );
    let resolved = resolved_nodes(&s).unwrap();
    let stroke = |id: &str| resolved.iter().find(|n| n.id == id).unwrap().props["stroke"].clone();
    assert_eq!(
        stroke("c"),
        json!({"color":"#D0D5DD","width":2,"align":"outside"})
    );
    assert_eq!(stroke("d"), json!({"color":"#D0D5DD"}));
    assert_eq!(stroke("e"), json!({"color":"#000","width":[0,0,2,0]}));
}

#[test]
fn stroke_on_image_is_accepted() {
    let (_temp, _store, p) = project();
    let asset = p.import_asset(asset_request(&p, 1, "png")).unwrap();
    let op = create(
        "pic",
        NodeKind::Image,
        Some("frame"),
        json!({"width":10,"height":10,"assetId":asset.asset.id,"stroke":{"color":"#000"}}),
    );
    p.apply_batch(request(&p, 2, "pic", vec![op])).unwrap();
}

#[test]
fn a_text_takes_one_outline_and_a_page_none() {
    let (_temp, _store, p) = project();
    let update = |id: &str, stroke: Value| Operation::UpdateNode {
        merge: true,
        id: id.into(),
        props: json!({ "stroke": stroke }),
    };
    let e = reject(&p, update("page", json!({"color":"#000"})));
    assert_eq!(e.field.as_deref(), Some("props.stroke"));
    let node = e.node.as_deref().unwrap();
    assert_eq!(node.node_kind.as_deref(), Some("page"));
    assert!(e.message.contains("inside a frame"), "{}", e.message);
    let e = reject(&p, update("text", json!({"color":"#000","width":[1,2]})));
    assert_eq!(e.field.as_deref(), Some("stroke.width"));
    let outline = json!({"color":{"tokenId":"line"},"width":{"tokenId":"hairline"}});
    let op = update("text", outline.clone());
    p.apply_batch(request(&p, 1, "outline", vec![op])).unwrap();
    let s = p.snapshot().unwrap();
    let text = |nodes: Vec<Node>| nodes.into_iter().find(|n| n.id == "text").unwrap().props;
    assert_eq!(text(s.nodes.clone())["stroke"], outline, "authored kept");
    assert_eq!(
        text(resolved_nodes(&s).unwrap())["stroke"],
        json!({"color":"#D0D5DD","width":2})
    );
}

#[test]
fn malformed_values_name_the_stroke_field() {
    let (_temp, _store, p) = project();
    for (stroke, field, hint) in [
        (
            json!({"color":"#fff","width":[]}),
            "stroke.width",
            "[top, right, bottom, left]",
        ),
        (json!({"color":"#fff","width":-1}), "stroke.width", ""),
        (
            json!({"color":"#fff","align":"middle"}),
            "stroke.align",
            "inside, center or outside",
        ),
        (
            json!({"color":"#fff","weight":2}),
            "stroke.weight",
            "color, width, align, dash, dashOffset and cap",
        ),
        (json!({"width":1}), "stroke.color", "requires color"),
        (json!({"color":"red"}), "stroke.color", "#RRGGBB"),
        (
            json!({"color":["#fff","#fff","#fff","#fff","#fff"]}),
            "stroke.color",
            "[top, right, bottom, left]",
        ),
        (json!("1px solid #ddd"), "stroke", "object"),
    ] {
        let e = reject(&p, rect("bad", stroke.clone()));
        assert_eq!(e.field.as_deref(), Some(field), "{stroke}: {e:?}");
        assert!(e.message.contains(hint), "{stroke}: {}", e.message);
        assert_eq!(e.node.as_ref().unwrap().node_id.as_deref(), Some("bad"));
    }
}

#[test]
fn border_aliases_suggest_stroke() {
    let (_temp, _store, p) = project();
    for (key, value) in [
        ("border", json!({"color":"#000"})),
        ("strokeWidth", json!(1)),
    ] {
        let op = create(
            "bad",
            NodeKind::Rectangle,
            Some("frame"),
            json!({key: value}),
        );
        let e = reject(&p, op);
        assert_eq!(e.field.as_deref(), Some(format!("props.{key}").as_str()));
        assert_eq!(
            e.node.as_ref().unwrap().suggestion.as_deref(),
            Some("stroke")
        );
    }
}

#[test]
fn catalog_lists_stroke_for_all_that_is_drawn() {
    for kind in &NODE_KINDS {
        let listed = allowed_props(kind).contains(&"stroke");
        // Instances support stroke as paint on the expanded component root.
        let expected = *kind != NodeKind::Page;
        assert_eq!(listed, expected, "{kind:?}");
    }
}

#[test]
fn dashed_strokes_take_pairs_of_lengths_and_one_width_and_color() {
    let (_temp, _store, p) = project();
    let ops = vec![
        rect("a", json!({"color":"#000","dash":[4,2]})),
        rect(
            "b",
            json!({"color":["#000","#000"],"width":[2,2,2,2],"dash":[0.5,10000]}),
        ),
        rect(
            "c",
            json!({"color":{"tokenId":"line"},"width":{"tokenId":"hairline"},"dash":[4,2],
                "align":"center"}),
        ),
        // `[]` is solid, so per-side widths and colors are fine.
        rect(
            "e",
            json!({"color":["#000","#fff"],"width":[1,2],"dash":[]}),
        ),
        create(
            "d",
            NodeKind::Rectangle,
            Some("frame"),
            json!({"width":40,"height":20,
                "states":{"hover":{"stroke":{"color":"#000","width":2,"dash":[3,1]}}}}),
        ),
    ];
    p.apply_batch(request(&p, 1, "dashes", ops)).unwrap();
    let resolved = resolved_nodes(&p.snapshot().unwrap()).unwrap();
    let stroke = |id: &str| resolved.iter().find(|n| n.id == id).unwrap().props["stroke"].clone();
    assert_eq!(
        stroke("c"),
        json!({"color":"#D0D5DD","width":2,"dash":[4,2],"align":"center"})
    );
    let bad_dash = "lengths in px";
    for (stroke, hint) in [
        (json!({"color":"#000","dash":[4]}), bad_dash),
        (json!({"color":"#000","dash":[4,2,1]}), bad_dash),
        (
            json!({"color":"#000","dash":[1,1,1,1,1,1,1,1,1,1]}),
            bad_dash,
        ),
        (json!({"color":"#000","dash":[0,2]}), bad_dash),
        (json!({"color":"#000","dash":[-1,2]}), bad_dash),
        (json!({"color":"#000","dash":["4",2]}), bad_dash),
        (
            json!({"color":"#000","dash":[{"tokenId":"hairline"},2]}),
            bad_dash,
        ),
        (json!({"color":"#000","dash":[10001,1]}), bad_dash),
        // Positive in f64 but 0 as the f32 a scene carries.
        (json!({"color":"#000","dash":[1e-46,2]}), bad_dash),
        (json!({"color":"#000","dash":4}), bad_dash),
        (
            json!({"color":"#000","width":[1,2],"dash":[4,2]}),
            "one width",
        ),
        (
            json!({"color":["#000","#000","#fff","#000"],"dash":[4,2]}),
            "one color",
        ),
    ] {
        let e = reject(&p, rect("bad", stroke.clone()));
        assert_eq!(e.field.as_deref(), Some("stroke.dash"), "{stroke}: {e:?}");
        assert!(e.message.contains(hint), "{stroke}: {}", e.message);
    }
    for key in ["style", "dashArray", "dashed"] {
        let e = reject(&p, rect("bad", json!({"color":"#000", key: "dashed"})));
        assert_eq!(e.field.as_deref(), Some(format!("stroke.{key}").as_str()));
        assert!(e.message.contains("use dash:[on, off]"), "{}", e.message);
    }
    let state = json!({"hover":{"stroke":{"color":"#000","width":[1,2],"dash":[4,2]}}});
    let op = create(
        "bad",
        NodeKind::Rectangle,
        Some("frame"),
        json!({"width":40,"height":20,"states":state}),
    );
    let e = reject(&p, op);
    assert_eq!(
        e.field.as_deref(),
        Some("props.states.hover.stroke.dash"),
        "{e:?}"
    );
}

#[test]
fn stroke_lists_resolve_per_entry_and_name_the_entry_in_errors() {
    let (_temp, _store, p) = project();
    let list = json!([{"color":{"tokenId":"line"},"width":{"tokenId":"hairline"}},
        {"color":{"styleId":"edge"},"width":2,"align":"outside","dash":[4,2]}]);
    let ops = vec![
        rect("a", list.clone()),
        rect("b", json!([])),
        create(
            "c",
            NodeKind::Rectangle,
            Some("frame"),
            json!({"width":40,"height":20,"states":{"focus":{"stroke":list}}}),
        ),
    ];
    p.apply_batch(request(&p, 1, "lists", ops)).unwrap();
    let s = p.snapshot().unwrap();
    let authored = &s.nodes.iter().find(|n| n.id == "a").unwrap().props["stroke"];
    assert_eq!(authored, &list, "the authored list is kept");
    let resolved = resolved_nodes(&s).unwrap();
    let props = |id: &str| resolved.iter().find(|n| n.id == id).unwrap().props.clone();
    let want = json!([{"color":"#D0D5DD","width":2},
        {"color":"#D0D5DD","width":2,"align":"outside","dash":[4,2]}]);
    assert_eq!(props("a")["stroke"], want);
    assert_eq!(props("c")["states"]["focus"]["stroke"], want);
    let ok = json!({"color":"#000"});
    for (stroke, field, hint) in [
        (
            json!([ok, {"color":"#000","width":-1}]),
            "stroke[1].width",
            "",
        ),
        (
            json!([ok, {"width":1}]),
            "stroke[1].color",
            "requires color",
        ),
        (json!([{"color":{"tokenId":"nope"}}]), "stroke[0].color", ""),
        (
            json!([ok, {"color":"#000","width":[1,2],"dash":[4,2]}]),
            "stroke[1].dash",
            "one width",
        ),
        (json!([ok, ok, ok, ok, ok]), "stroke", "list of up to 4"),
        (json!([ok, "#000"]), "stroke", "list of up to 4"),
    ] {
        let e = reject(&p, rect("bad", stroke.clone()));
        assert_eq!(e.field.as_deref(), Some(field), "{stroke}: {e:?}");
        assert!(e.message.contains(hint), "{stroke}: {}", e.message);
    }
    let state = json!({"focus":{"stroke":[ok, {"color":"#000","width":-1}]}});
    let op = create(
        "bad",
        NodeKind::Rectangle,
        Some("frame"),
        json!({"width":40,"height":20,"states":state}),
    );
    let e = reject(&p, op);
    assert_eq!(
        e.field.as_deref(),
        Some("props.states.focus.stroke[1].width"),
        "{e:?}"
    );
}
