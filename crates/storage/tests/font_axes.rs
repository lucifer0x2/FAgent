//! Imports record the axes of a font, so that a commit can refuse one it does not have; a font
//! stored without them (imported before they were recorded) reads with those of its file, on both
//! engines.
#[path = "../../../fixtures/fonts/patched.rs"]
mod patched;
mod postgres_support;
use fagent_storage::*;
use serde_json::{json, Value};
use std::sync::Arc;

const LATO: &[u8] = include_bytes!("../../../fixtures/fonts/Lato-Regular.ttf");

fn import(p: &ProjectHandle, revision: u64, id: &str, bytes: Vec<u8>) {
    p.import_asset(ImportAssetRequest {
        project_id: p.id().into(),
        expected_revision: revision,
        idempotency_key: format!("font-{id}"),
        media_type: "font/ttf".into(),
        bytes,
        font: Some(FontRegistration {
            id: id.into(),
            family: id.into(),
            weight: 400,
            style: "normal".into(),
            license: None,
        }),
    })
    .unwrap();
}

fn commit(p: &ProjectHandle, revision: u64, ops: Value) -> Result<BatchResult> {
    p.apply_batch(BatchRequest {
        project_id: p.id().into(),
        expected_revision: Some(revision),
        strict: false,
        idempotency_key: format!("batch-{revision}"),
        operations: serde_json::from_value(ops).unwrap(),
    })
}

fn font(p: &ProjectHandle, id: &str) -> Font {
    let fonts = p.snapshot().unwrap().fonts;
    fonts.into_iter().find(|font| font.id == id).unwrap()
}

fn tags(font: &Font) -> Vec<&str> {
    let axes = font.axes.as_ref().expect("known");
    axes.iter().map(|axis| axis.tag.as_str()).collect()
}

/// The error of a text in `font` with these axes.
fn refused(p: &ProjectHandle, revision: u64, font: &str, axes: Value) -> StorageError {
    let set = json!([{"op":"update_node","id":"text","props":{"text":"a","fontId":font,
        "fontSize":16,"lineHeight":24,"fontVariations":axes}}]);
    commit(p, revision, set).unwrap_err()
}

/// Imports a variable and a static font and sets axes of both; the project is at revision 4 then.
fn check(p: &ProjectHandle) {
    import(p, 0, "graded", patched::graded());
    import(p, 1, "lato", LATO.to_vec());
    assert_eq!(tags(&font(p, "graded")), ["GRAD", "wdth"]);
    assert!(tags(&font(p, "lato")).is_empty());
    assert_eq!(tags(&font(p, "font_bundled")), ["wght", "wdth"]);
    let node = |id: &str, kind: &str, parent: Value, props: Value| json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props});
    let text = json!({"text":"a","fontId":"graded","fontSize":16,"lineHeight":24,
        "fontVariations":{"GRAD":700,"wdth":62.5}});
    let ops = json!([
        node("page", "page", Value::Null, json!({})),
        node(
            "frame",
            "frame",
            json!("page"),
            json!({"width":100,"height":100})
        ),
        node("text", "text", json!("frame"), text)
    ]);
    commit(p, 2, ops).unwrap();
    // Another font under the text of a style finds its axes too.
    let style = json!([{"op":"upsert_style","style":{"id":"narrow","name":"Narrow","kind":"text",
        "value":{"fontId":"font_bundled","fontSize":16,"lineHeight":24,"fontVariations":{"wdth":70}}}}]);
    commit(p, 3, style).unwrap();
    check_refusals(p, 4);
}

fn check_refusals(p: &ProjectHandle, revision: u64) {
    let error = refused(p, revision, "lato", json!({"wdth":70}));
    assert_eq!(error.code, "FONT_AXIS_MISSING", "{error:?}");
    assert_eq!(error.field.as_deref(), Some("fontVariations.wdth"));
    let error = refused(p, revision, "font_bundled", json!({"GRAD":700}));
    assert_eq!(error.code, "FONT_AXIS_MISSING", "{error:?}");
    assert!(
        error.message.ends_with("it has wdth 62.5..100"),
        "{}",
        error.message
    );
    let error = refused(p, revision, "graded", json!({"GRAD":901}));
    assert_eq!(error.code, "VALIDATION_FAILED", "{error:?}");
    // The font of a text under a style that has the axes.
    let ops = json!([{"op":"update_node","id":"text","props":{"text":"a","styleId":"narrow","fontId":"lato"}}]);
    assert_eq!(
        commit(p, revision, ops).unwrap_err().code,
        "FONT_AXIS_MISSING"
    );
}

/// The font as stored before axes were recorded.
fn without_axes(font: &Font) -> String {
    let mut stored = serde_json::to_value(font).unwrap();
    assert!(stored.as_object_mut().unwrap().remove("axes").is_some());
    stored.to_string()
}

#[test]
fn sqlite_records_axes_and_fills_them_for_older_fonts() {
    let temp = tempfile::tempdir().unwrap();
    let storage = Storage::from(Store::open(temp.path()).unwrap());
    let p = storage.create_project("fixture", "Fixture").unwrap();
    check(&p);
    let (id, fonts) = (p.id().to_owned(), p.snapshot().unwrap().fonts);
    drop((p, storage));
    let db = rusqlite::Connection::open(temp.path().join("fixture/db.sql")).unwrap();
    // An import writes them down; the bundled font never was one.
    let recorded = |id: &str| -> bool {
        let query = "SELECT json_type(data_json,'$.axes')='array' FROM fonts WHERE id=?1";
        let found = db.query_row(query, [id], |row| row.get::<_, Option<bool>>(0));
        found.unwrap().unwrap_or_default()
    };
    assert_eq!(
        ["graded", "lato", "font_bundled"].map(recorded),
        [true, true, false]
    );
    for font in &fonts {
        db.execute(
            "UPDATE fonts SET data_json=?1 WHERE id=?2",
            [without_axes(font), font.id.clone()],
        )
        .unwrap();
    }
    drop(db);
    let storage = Storage::from(Store::open(temp.path()).unwrap());
    let p = storage.open_project(&id).unwrap();
    assert_eq!(p.snapshot().unwrap().fonts, fonts);
    check_refusals(&p, 4);
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_records_axes_and_fills_them_for_older_fonts() {
    let (_, storage) = postgres_support::setup();
    let p = postgres_support::project(&storage, "axes");
    check(&p);
    let fonts = p.snapshot().unwrap().fonts;
    for font in &fonts {
        postgres_support::sql()
            .execute(
                "UPDATE fagent_runtime_v1.entities SET data=$1 WHERE project_id=$2 AND kind='font' AND id=$3",
                &[&without_axes(font), &p.id(), &font.id],
            )
            .unwrap();
    }
    // A backend of its own starts with cold node memory, so it reads the stored rows.
    let cold = Storage::from_shared(Arc::new(postgres_support::backend()));
    let p = cold.open_project(p.id()).unwrap();
    assert_eq!(p.snapshot().unwrap().fonts, fonts);
    check_refusals(&p, 4);
}
