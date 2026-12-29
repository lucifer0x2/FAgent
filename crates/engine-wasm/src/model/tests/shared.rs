//! A model over a shared view shows exactly what one over the parsed snapshot shows.
use super::*;
use fagent_scene_wasm::read_scope::ReadView;
use fagent_scene_wasm::Snapshot;
use std::sync::Arc;

#[allow(dead_code)]
#[path = "../../../examples/paint_bench/fixture.rs"]
mod fixture;

fn view(json: &str) -> Arc<ReadView> {
    let snapshot: Snapshot = serde_json::from_str(json).unwrap();
    Arc::new(ReadView::new(snapshot))
}

/// Components, overrides, every kind of paint, and notes on those `noted` that ask for their
/// overflow.
fn board(noted: fn(&Value) -> bool) -> (String, Vec<fixture::RootFrame>) {
    let board = fixture::build(2);
    let mut snapshot: Value = serde_json::from_str(&board.json).unwrap();
    let nodes = snapshot["nodes"].as_array().unwrap().iter();
    let nodes: Vec<Value> = nodes.filter(|n| noted(n)).cloned().collect();
    assert!(!nodes.is_empty());
    let note = |(at, node): (usize, &Value)| {
        json!({"id":format!("n{at}"),"nodeId":node["id"],"text":"Intentional overflow: yes",
            "author":"a"})
    };
    snapshot["notes"] = nodes.iter().enumerate().map(note).collect();
    // Node memory keeps resources in the order they came, a snapshot lists them by ID.
    snapshot["fonts"].as_array_mut().unwrap().reverse();
    (snapshot.to_string(), board.frames)
}

#[test]
fn every_frame_is_the_same_from_a_shared_view() {
    same_frames(|node| node["kind"] == "text");
}

/// Such a note counts for every instance of the component.
#[test]
fn a_note_on_a_component_is_the_same_from_a_shared_view() {
    same_frames(|node| node["props"]["component"].is_object());
}

fn same_frames(noted: fn(&Value) -> bool) {
    let (json, frames) = board(noted);
    let mut parsed = Model::new();
    let mut sorted: Value = serde_json::from_str(&json).unwrap();
    sorted["fonts"].as_array_mut().unwrap().reverse();
    parsed.load_snapshot(&sorted.to_string()).unwrap();
    let mut shared = Model::new();
    shared.load_view(view(&json));
    let mut models = [&mut parsed, &mut shared];
    for model in &mut models {
        for font in &fixture::FONTS {
            let hash = fixture::sha256_hex(font.bytes);
            model.load_font(font.id, &hash, font.bytes).unwrap();
        }
    }
    let revision = models[0].snapshot_revision().unwrap();
    assert_eq!(models[1].snapshot_revision(), Some(revision));
    assert!(frames.len() > 5);
    for frame in &frames {
        let request = json!([{"frameId":frame.id,"width":frame.width,"height":frame.height}]);
        let [a, b] = [0, 1].map(|at: usize| {
            let model = &mut *models[at];
            let keys = model.frame_keys(revision, &request.to_string()).unwrap();
            let size = [frame.width, frame.height];
            let digest = model.frame_digest(revision, &frame.id, size).unwrap();
            assert!(keys.contains(&digest), "{keys}");
            let fonts = model.required_fonts(revision, &frame.id, size[0], size[1]);
            let summary = model.compute(revision, &frame.id, size[0], size[1], &digest);
            assert!(model.commit(&frame.id));
            let shown = &model.frame(&frame.id).unwrap().scene;
            let scene = shown.nodes.iter().map(|n| format!("{n:?}"));
            (
                keys,
                fonts.unwrap(),
                summary.unwrap(),
                scene.collect::<Vec<_>>(),
            )
        });
        assert_eq!(a, b, "{}", frame.id);
    }
}

#[test]
fn a_view_of_another_project_drops_the_frames_of_the_last_one() {
    let mut model = loaded(3);
    model.compute(3, "frame", 200.0, 100.0, "d").unwrap();
    assert!(model.commit("frame"));
    let next = snapshot(4, "Hello engine");
    model.load_view(view(&next.to_string()));
    assert!(
        model.frame("frame").is_some(),
        "the same project keeps them"
    );
    let mut other = next;
    other["projectId"] = json!("another");
    model.load_view(view(&other.to_string()));
    assert!(model.frame("frame").is_none());
    assert_eq!(model.snapshot_revision(), Some(4));
}

#[test]
fn resolved_nodes_go_when_they_are_told_to_and_the_digest_stays() {
    let mut model = Model::new();
    model.load_view(view(&snapshot(3, "Hello engine").to_string()));
    model.load_font("font", HASH, FONT).unwrap();
    let size = [200.0, 100.0];
    let digest = model.frame_digest(3, "frame", size).unwrap();
    assert_eq!(model.resolved_frames(), 1);
    let before = model.compute(3, "frame", 200.0, 100.0, &digest).unwrap();
    model.forget_resolved("frame");
    assert_eq!(model.resolved_frames(), 0);
    assert_eq!(model.frame_digest(3, "frame", size).unwrap(), digest);
    assert_eq!(
        model.resolved_frames(),
        0,
        "a known digest resolves nothing"
    );
    let wider = model.frame_digest(3, "frame", [220.0, 100.0]).unwrap();
    assert_ne!(wider, digest, "it is the digest of one viewport");
    model.forget_resolved("frame");
    let after = model.compute(3, "frame", 200.0, 100.0, &digest).unwrap();
    assert_eq!(before, after);
    assert_eq!(
        model.frame_digest(3, "gone", size).unwrap_err().code,
        "INVALID_REQUEST"
    );
}
