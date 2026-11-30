//! P02a notes: cascade on delete_subtree, durability across reopen, bundle round trips.
mod bundle_support;
mod common;
mod notes_support;
use bundle_support::*;
use common::*;
use fagent_storage::*;
use notes_support::*;
use serde_json::json;

#[test]
fn deleting_a_subtree_removes_its_notes_only() {
    let (_temp, _store, p) = setup();
    let mut ops = initial();
    ops.push(create(
        "other",
        NodeKind::Frame,
        Some("page"),
        json!({"width":10,"height":10}),
    ));
    ops.extend([
        note("on-page", "page", "p"),
        note("on-frame", "frame", "f"),
        note("on-rect", "rect", "r"),
        note("on-other", "other", "o"),
    ]);
    p.apply_batch(request(&p, 0, "initial", ops)).unwrap();
    let del = vec![Operation::DeleteSubtree { id: "frame".into() }];
    let r = p.apply_batch(request(&p, 1, "delete", del)).unwrap();
    for id in ["on-frame", "on-rect", "frame", "rect", "text"] {
        assert!(r.changed_ids.contains(&id.to_string()), "{id}");
    }
    let left: Vec<_> = p
        .snapshot()
        .unwrap()
        .notes
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(left, ["on-other", "on-page"]);
}

#[test]
fn notes_survive_reopen_and_bundle_round_trips() {
    let (temp, store, p) = setup();
    let mut ops = initial();
    ops.extend([
        note("a", "frame", "Crème brûlée — intent"),
        reply("a", "ok"),
    ]);
    ops.push(update("a", Some(true)));
    p.apply_batch(request(&p, 0, "initial", ops)).unwrap();
    let before = notes_json(&p);
    let bundle = p.export_bundle().unwrap();
    drop(p);
    drop(store);
    let store = Store::open(temp.path()).unwrap();
    assert_eq!(notes_json(&store.open_project("fixture").unwrap()), before);
    let imported = store.import_bundle("copy", &bundle.bytes).unwrap();
    assert_eq!(notes_json(&imported), before);
    let destination = tempfile::tempdir().unwrap();
    let restored = Store::open(destination.path())
        .unwrap()
        .restore_bundle("restored", &bundle.bytes)
        .unwrap();
    assert_eq!(notes_json(&restored), before);
    let original = unpack(&bundle.bytes);
    for sql in [
        "UPDATE notes SET data_json=json_set(data_json,'$.nodeId','missing')",
        "UPDATE notes SET data_json=json_set(data_json,'$.id','different')",
        "UPDATE notes SET data_json=json_set(data_json,'$.text','')",
    ] {
        let mut files = original.clone();
        edit_database(&mut files, sql);
        reject(&store, temp.path(), &pack(files));
    }
}

/// A note on a virtual node (`card/title`) is stored on the instance with its
/// `virtualPath`, which reopen, bundle import and restore keep; a bundle with a
/// malformed path, or a path on a non-instance anchor, is rejected.
#[test]
fn virtual_notes_survive_reopen_and_bundle_round_trips() {
    let (temp, store, p) = setup();
    let mut ops = initial();
    ops.extend([
        create(
            "card-master",
            NodeKind::Frame,
            Some("page"),
            json!({"component":{"name":"Card"},"width":200,"height":100}),
        ),
        create(
            "title",
            NodeKind::Rectangle,
            Some("card-master"),
            json!({"width":100,"height":20}),
        ),
        create(
            "card",
            NodeKind::Instance,
            Some("frame"),
            json!({"componentId":"card-master"}),
        ),
        note("v", "card/title", "Intent on the instance's title"),
    ]);
    p.apply_batch(request(&p, 0, "initial", ops)).unwrap();
    let before = notes_json(&p);
    assert_eq!(
        before,
        json!([{"id":"v","nodeId":"card","virtualPath":"title",
            "text":"Intent on the instance's title","author":"designer"}])
    );
    let bundle = p.export_bundle().unwrap();
    drop(p);
    drop(store);
    let store = Store::open(temp.path()).unwrap();
    assert_eq!(notes_json(&store.open_project("fixture").unwrap()), before);
    let imported = store.import_bundle("copy", &bundle.bytes).unwrap();
    assert_eq!(notes_json(&imported), before);
    let destination = tempfile::tempdir().unwrap();
    let restored = Store::open(destination.path())
        .unwrap()
        .restore_bundle("restored", &bundle.bytes)
        .unwrap();
    assert_eq!(notes_json(&restored), before);
    let original = unpack(&bundle.bytes);
    for sql in [
        "UPDATE notes SET data_json=json_set(data_json,'$.virtualPath','title//x')",
        "UPDATE notes SET data_json=json_set(data_json,'$.virtualPath','')",
        "UPDATE notes SET data_json=json_set(data_json,'$.virtualPath','a/b/c/d/e/f/g/h/i')",
        "UPDATE notes SET data_json=json_set(data_json,'$.nodeId','frame')",
    ] {
        let mut files = original.clone();
        edit_database(&mut files, sql);
        reject(&store, temp.path(), &pack(files));
    }
}
