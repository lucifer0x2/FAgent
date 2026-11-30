//! Per-node `responsive` entries patch child props at the scene input boundary (Task 58).
use fagent_scene_input::{make_input, SceneOptions, Snapshot};
use serde_json::{json, Value};

fn fixture(card_responsive: Value) -> Snapshot {
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"project","slug":"fixture","name":"Fixture","revision":3,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"lifetime"},"notes":[],
        "tokens":[{"id":"narrow","name":"Narrow","type":"dimension",
            "value":{"default":200,"themes":{"night":150}}}],
        "styles":[],"fonts":[],"assets":[],
        "nodes":[
            {"id":"page","kind":"page","parentId":null,"sortKey":0,"props":{}},
            {"id":"frame","kind":"frame","parentId":"page","sortKey":0,
                "props":{"width":800,"height":600}},
            {"id":"card","kind":"rectangle","parentId":"frame","sortKey":0,
                "props":{"x":10,"width":300,"height":100,"opacity":0.5,
                    "responsive":card_responsive}},
            {"id":"badge","kind":"rectangle","parentId":"frame","sortKey":1,
                "props":{"width":20,"height":20,"visible":false,"opacity":0.4,
                    "responsive":[{"maxWidth":600,"props":{"visible":true}}]}},
            {"id":"master","kind":"frame","parentId":"page","sortKey":1,
                "props":{"component":{"name":"Tile"},"width":100,"height":100,
                    "responsive":[{"maxWidth":600,"props":{"width":50}}]}}
        ]
    }))
    .unwrap()
}

fn entries() -> Value {
    json!([{"maxWidth":400,"props":{"width":{"tokenId":"narrow"}}},
        {"maxWidth":600,"props":{"x":0,"width":250,"visible":false}}])
}

fn input(snapshot: &Snapshot, frame: &str, width: f64, theme: &str) -> Value {
    let options = SceneOptions {
        frame_id: frame.into(),
        width,
        height: 600.,
        theme: theme.into(),
        state: "default".into(),
    };
    make_input(snapshot, &options).unwrap()
}

fn props(input: &Value, id: &str) -> Value {
    let nodes = input["nodes"].as_array().unwrap();
    nodes.iter().find(|n| n["id"] == id).unwrap()["props"].clone()
}

#[test]
fn the_first_inclusive_entry_patches_and_the_base_applies_above() {
    let snapshot = fixture(entries());
    let at = |width, theme| props(&input(&snapshot, "frame", width, theme), "card");
    let narrow = at(400., "default");
    assert_eq!(
        (narrow["width"].clone(), narrow["x"].clone()),
        (json!(200), json!(10))
    );
    assert_eq!(at(400., "night")["width"], 150);
    let hidden = at(600., "default");
    assert_eq!(hidden["width"], 250);
    assert_eq!(hidden["x"], 0);
    assert_eq!(
        (hidden["visible"].clone(), hidden["opacity"].clone()),
        (json!(false), json!(0))
    );
    let base = at(601., "default");
    assert_eq!(base["width"], 300);
    assert_eq!(base["opacity"], 0.5);
    for card in [narrow, hidden, base] {
        assert!(card.get("responsive").is_none(), "{card}");
    }
}

#[test]
fn an_entry_restores_the_authored_opacity_of_a_hidden_base() {
    let snapshot = fixture(json!([]));
    let shown = props(&input(&snapshot, "frame", 600., "default"), "badge");
    assert_eq!(
        (shown["visible"].clone(), shown["opacity"].clone()),
        (json!(true), json!(0.4))
    );
    let hidden = props(&input(&snapshot, "frame", 601., "default"), "badge");
    assert_eq!(
        (hidden["visible"].clone(), hidden["opacity"].clone()),
        (json!(false), json!(0))
    );
}

#[test]
fn the_scene_root_ignores_its_own_list() {
    let snapshot = fixture(json!([]));
    let root = props(&input(&snapshot, "master", 400., "default"), "master");
    assert_eq!(root["width"], 100);
    assert!(root.get("responsive").is_none());
}

#[test]
fn an_empty_list_gives_the_same_input_as_no_list() {
    let with_empty = fixture(json!([]));
    let mut without = with_empty.clone();
    let card = without.nodes.iter_mut().find(|n| n.id == "card").unwrap();
    card.props.as_object_mut().unwrap().remove("responsive");
    for width in [400., 800.] {
        assert_eq!(
            serde_json::to_vec(&input(&with_empty, "frame", width, "default")).unwrap(),
            serde_json::to_vec(&input(&without, "frame", width, "default")).unwrap()
        );
    }
}

/// A master root's list is ignored when the master renders alone, so validation checks
/// its subtree with the base root; the scene then lays out at every width.
#[test]
fn a_master_rendered_alone_validates_and_lays_out_with_its_base_root() {
    let master = |child_height: Value| -> Snapshot {
        serde_json::from_value(json!({
            "schemaVersion":4,"projectId":"project","slug":"fixture","name":"Fixture","revision":3,
            "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"lifetime"},"notes":[],
            "tokens":[],"styles":[],"fonts":[],"assets":[],
            "nodes":[
                {"id":"page","kind":"page","parentId":null,"sortKey":0,"props":{}},
                {"id":"master","kind":"frame","parentId":"page","sortKey":0,
                    "props":{"component":{"name":"Card"},"width":300,"height":"hug",
                        "layout":{"mode":"column"},
                        "responsive":[{"maxWidth":600,"props":{"width":"hug","height":400}}]}},
                {"id":"child","kind":"rectangle","parentId":"master","sortKey":0,
                    "props":{"width":"50%","height":100,
                        "responsive":[{"maxWidth":600,"props":{"height":child_height}}]}}
            ]
        }))
        .unwrap()
    };
    let valid = master(json!(80));
    fagent_scene_input::validate::Candidate::from_snapshot(&valid)
        .validate()
        .unwrap();
    for width in [390., 900.] {
        let input = input(&valid, "master", width, "default");
        assert_eq!(props(&input, "master")["width"], 300);
        let input: fagent_layout::LayoutInput = serde_json::from_value(input).unwrap();
        fagent_layout::compute(&input, &fagent_layout::MeasureCache::new()).unwrap();
    }
    // With the base (hug) root, a fill height at <= 600 has nothing to fill.
    let error = fagent_scene_input::validate::Candidate::from_snapshot(&master(json!("fill")))
        .validate()
        .unwrap_err();
    assert_eq!(error.field.as_deref(), Some("height"), "{error:?}");
    assert!(error.message.ends_with("up to 600"), "{error:?}");
}

/// A nested frame rendered as the scene root applies its own list, as validation does.
#[test]
fn a_nested_scene_root_applies_its_own_list() {
    let snapshot: Snapshot = serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"project","slug":"fixture","name":"Fixture","revision":3,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"lifetime"},"notes":[],
        "tokens":[],"styles":[],"fonts":[],"assets":[],
        "nodes":[
            {"id":"page","kind":"page","parentId":null,"sortKey":0,"props":{}},
            {"id":"frame","kind":"frame","parentId":"page","sortKey":0,
                "props":{"width":800,"height":600}},
            {"id":"panel","kind":"frame","parentId":"frame","sortKey":0,
                "props":{"width":300,"height":"hug","layout":{"mode":"column"},
                    "responsive":[{"maxWidth":600,"props":{"height":400}}]}},
            {"id":"child","kind":"rectangle","parentId":"panel","sortKey":0,
                "props":{"width":10,"height":100,
                    "responsive":[{"maxWidth":600,"props":{"height":"fill"}}]}}
        ]
    }))
    .unwrap();
    fagent_scene_input::validate::Candidate::from_snapshot(&snapshot)
        .validate()
        .unwrap();
    for (width, height) in [(390., json!(400)), (900., json!("hug"))] {
        let input = input(&snapshot, "panel", width, "default");
        let root = props(&input, "panel");
        assert_eq!(root["height"], height);
        assert!(root.get("responsive").is_none());
        let input: fagent_layout::LayoutInput = serde_json::from_value(input).unwrap();
        fagent_layout::compute(&input, &fagent_layout::MeasureCache::new()).unwrap();
    }
}
