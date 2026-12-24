use super::*;
use crate::{state::Config, RenderBackend};
use fagent_storage::Store;

struct Design {
    root: tempfile::TempDir,
    state: AppState,
    project: String,
}

impl Design {
    /// The screens `a`, which holds `x`, and `b`, rendered by the native backend.
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let project = store.create_project("looks", "Looks").unwrap();
        let project = project.id().to_owned();
        let config = Config::for_backend(root.path().into(), 0, RenderBackend::Vello);
        let state = AppState::new(store, config);
        let design = Self {
            root,
            state,
            project,
        };
        let frame = |id: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":40,"height":30,"fill":"#ffffff"}});
        let seed = json!([
            {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
            frame("a"),
            frame("b"),
            {"op":"create_node","id":"x","kind":"rectangle","parentId":"a","props":{"width":10,"height":10}},
        ]);
        design.commit(seed).await;
        design
    }

    /// A commit on top of whatever is there, as a non-strict batch makes it.
    async fn commit(&self, operations: Value) -> Value {
        let args = json!({"projectId":self.project,"idempotencyKey":uuid::Uuid::new_v4().simple().to_string(),"operations":operations});
        domain::mutate(&self.state, "apply_batch", args)
            .await
            .unwrap()
    }

    /// The project as a caller reads it now.
    fn read(&self) -> SharedSnapshot {
        let store = &self.state.store;
        store.reader_snapshot(&self.project).unwrap().shared
    }
}

/// Storage that cannot give the committed revision back (here one it never had) ends the
/// picture, not the result: `preview` names the revision and the reason.
#[tokio::test]
async fn a_revision_that_cannot_be_read_is_an_error_in_the_preview_alone() {
    let d = Design::new().await;
    let done = json!({"projectId":d.project,"committedRevision":9,"changedIds":["a"]});
    let (about, png) = look(&d.state, None, &done, 256).await;
    assert_eq!(about["revision"], 9);
    assert_eq!(about["error"]["code"], "REVISION_UNAVAILABLE", "{about}");
    assert!(png.is_none() && about.get("nodeIds").is_none());
}

/// Another writer moves `x` to `b` between the read before a batch and its commit, which
/// deletes `x`: the screen that lost it is `b`, whatever the caller had seen before.
#[tokio::test]
async fn frames_are_those_the_commit_changed_not_an_earlier_one_of_somebody_else() {
    let d = Design::new().await;
    let seen = d.read();
    d.commit(json!([{"op":"reparent_node","id":"x","parentId":"b"}]))
        .await;
    let done = d.commit(json!([{"op":"delete_subtree","id":"x"}])).await;
    for before in [Some(seen), None] {
        let (about, png) = look(&d.state, before, &done, 256).await;
        assert_eq!(about["nodeIds"], json!(["b"]), "{about}");
        assert!(about.get("incomplete").is_none(), "{about}");
        assert!(png.is_some());
    }
}

/// The revision under the commit can be gone while the commit itself is still readable. What
/// the comparison would have told is then not known, and `incomplete` says so.
#[tokio::test]
async fn a_commit_without_a_readable_predecessor_says_what_it_does_not_know() {
    let d = Design::new().await;
    let deleted = json!([
        {"op":"delete_subtree","id":"x"},
        {"op":"update_node","id":"b","props":{"fill":"#000000"}},
    ]);
    let done = d.commit(deleted).await;
    let db = rusqlite::Connection::open(d.root.path().join("looks/db.sql")).unwrap();
    db.execute("UPDATE commits SET before_json = NULL", [])
        .unwrap();
    let (about, png) = look(&d.state, None, &done, 256).await;
    assert_eq!(about["nodeIds"], json!(["b"]), "{about}");
    let incomplete = about["incomplete"].as_str().unwrap();
    assert!(incomplete.contains("Revision 1 "), "{incomplete}");
    assert!(png.is_some());
}
