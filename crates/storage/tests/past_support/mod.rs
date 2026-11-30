//! Task 39: one commit of every write type, and the check that every earlier revision
//! rebuilds exactly as `snapshot()` returned it when it was current. Shared by the
//! SQLite and PostgreSQL tests.
#![allow(dead_code)]
use fagent_storage::*;
use serde_json::{json, Value};

/// The write types of AC4, one commit each, in order.
pub enum Step {
    Batch(Value),
    Asset(ImportAssetRequest),
}

fn ops(value: Value) -> Step {
    Step::Batch(value)
}

pub fn png() -> Vec<u8> {
    // Complete 1x1 RGBA PNG.
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 0, 1, 0, 0, 5, 0, 1,
        13, 10, 45, 180, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

fn font(bytes: Vec<u8>, family: &str) -> ImportAssetRequest {
    ImportAssetRequest {
        project_id: String::new(),
        expected_revision: 0,
        idempotency_key: String::new(),
        media_type: "font/ttf".into(),
        bytes,
        font: Some(FontRegistration {
            id: "font_custom".into(),
            family: family.into(),
            weight: 400,
            style: "normal".into(),
            license: Some("test fixture header, not a usable font".into()),
        }),
    }
}

pub fn script() -> Vec<Step> {
    let image = ImportAssetRequest {
        project_id: String::new(),
        expected_revision: 0,
        idempotency_key: String::new(),
        media_type: "image/png".into(),
        bytes: png(),
        font: None,
    };
    vec![
        // 1: create.
        ops(json!([
            {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"Home"}},
            {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":400,"height":300,"layout":{"mode":"column","gap":8}}},
            {"op":"create_node","id":"side","kind":"frame","parentId":"page","props":{"x":500,"width":200,"height":200}},
            {"op":"create_node","id":"title","kind":"text","parentId":"frame","props":{"text":"Crème","width":"fill","height":"hug","fontId":"font_bundled","fontSize":20,"lineHeight":28}},
            {"op":"create_node","id":"box","kind":"rectangle","parentId":"frame","props":{"width":40,"height":40,"fill":"#1a7aff"}}
        ])),
        // 2: update (replace) and 3: merge update.
        ops(json!([{"op":"update_node","id":"title","props":{"text":"Brûlée","fontSize":24}}])),
        ops(json!([{"op":"update_node","id":"frame","merge":true,"props":{"layout":{"gap":16}}}])),
        // 4: reparent and reorder.
        ops(json!([
            {"op":"reparent_node","id":"box","parentId":"side","index":0},
            {"op":"create_node","id":"chip","kind":"rectangle","parentId":"frame","props":{"width":10,"height":10}},
            {"op":"reorder_node","id":"chip","index":0}
        ])),
        // 5: token and style writes.
        ops(json!([
            {"op":"upsert_token","token":{"id":"tok","name":"Tok","type":"color","value":"#112233"}},
            {"op":"upsert_style","style":{"id":"sty","name":"Sty","kind":"fill","value":"#445566"}}
        ])),
        // 6: token overwrite, 7: an update that changes no row.
        ops(
            json!([{"op":"upsert_token","token":{"id":"tok","name":"Tok","type":"color","value":"#abcdef"}}]),
        ),
        ops(json!([{"op":"update_node","id":"title","props":{"fontSize":24}}])),
        // 8–10: note create, edit and delete.
        ops(json!([{"op":"create_note","id":"n1","nodeId":"title","text":"First"}])),
        ops(json!([{"op":"update_note","id":"n1","text":"Edited","resolved":true}])),
        ops(json!([{"op":"delete_note","id":"n1"}])),
        // 11: a note on the side frame's child, then 12: delete_subtree with its cascade.
        ops(json!([{"op":"create_note","id":"n2","nodeId":"box","text":"Goes with box"}])),
        ops(json!([{"op":"delete_subtree","id":"side"}])),
        // 13: duplicate_subtree.
        ops(json!([{"op":"duplicate_subtree","id":"frame","prefix":"copy_","parentId":"page"}])),
        // 14: asset import, 15: font registration, 16: font re-registration.
        Step::Asset(image),
        Step::Asset(font(vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], "Custom")),
        Step::Asset(font(
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            "Custom Two",
        )),
        // 17: a node edit after the resource commits.
        ops(json!([{"op":"update_node","id":"chip","props":{"fill":"#000000"}}])),
        // 18: a component, its instance and a note on a virtual node (Task 54).
        ops(json!([
            {"op":"create_node","id":"card_master","kind":"frame","parentId":"page","props":{"component":{"name":"Card"},"width":120,"height":60}},
            {"op":"create_node","id":"label","kind":"rectangle","parentId":"card_master","props":{"width":60,"height":20}},
            {"op":"create_node","id":"card","kind":"instance","parentId":"frame","props":{"componentId":"card_master"}},
            {"op":"create_note","id":"nv","nodeId":"card/label","text":"On the instance label"}
        ])),
        // 19: a reply on that note.
        ops(json!([{"op":"reply_note","id":"nv","text":"Reply"}])),
        // 20: a stroke list (Task 55).
        ops(
            json!([{"op":"update_node","id":"chip","props":{"stroke":[{"color":"#000000","width":1},{"color":"#ff0000","width":2}]}}]),
        ),
    ]
}

/// Runs `script` on `p` (at revision 0) and returns `snapshot()` after each commit,
/// index = revision.
pub fn run(p: &ProjectHandle) -> Vec<Snapshot> {
    let mut saved = vec![p.snapshot().unwrap()];
    for (index, step) in script().into_iter().enumerate() {
        let revision = index as u64;
        let key = format!("step-{index}");
        let committed = match step {
            Step::Batch(value) => {
                let operations = serde_json::from_value(value).unwrap();
                let request = BatchRequest {
                    project_id: p.id().into(),
                    expected_revision: Some(revision),
                    strict: false,
                    idempotency_key: key,
                    operations,
                };
                p.apply_batch(request).unwrap().committed_revision
            }
            Step::Asset(mut request) => {
                request.project_id = p.id().into();
                request.expected_revision = revision;
                request.idempotency_key = key;
                p.import_asset(request).unwrap().result.committed_revision
            }
        };
        assert_eq!(committed, revision + 1, "step {index}");
        saved.push(p.snapshot().unwrap());
    }
    saved
}

/// Every saved revision rebuilds exactly.
pub fn check_all(p: &ProjectHandle, saved: &[Snapshot]) {
    for (revision, expected) in saved.iter().enumerate() {
        match p.revision_snapshot(revision as u64).unwrap() {
            RevisionSnapshot::Ready(past) => {
                assert_eq!(&past, expected, "revision {revision}")
            }
            other => panic!("revision {revision}: {other:?}"),
        }
    }
}
