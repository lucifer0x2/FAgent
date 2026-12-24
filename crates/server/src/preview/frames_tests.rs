//! Each batch is checked on the reader views and on snapshots rebuilt by storage, as a replay
//! reads them.
use super::*;
use fagent_storage::{ProjectHandle, RevisionSnapshot, Storage, Store};
use serde_json::{json, Value};

struct Design {
    _root: tempfile::TempDir,
    store: Storage,
    project: std::sync::Arc<ProjectHandle>,
}

impl Design {
    /// Page `p1` with the screens `a`, `b`, `c` and page `p2` with the masters `chip` (inside
    /// the master `card`, through an instance) and `lone`. `b` shows `card`; `ink` colors the
    /// text style of `c-text` directly and `a-box` through the alias `accent`.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let store: Storage = Store::open(root.path()).unwrap().into();
        let project = store.create_project("frames", "Frames").unwrap();
        let design = Self {
            _root: root,
            store,
            project,
        };
        let frame = |id: &str, page: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":page,"props":{"width":100,"height":80}});
        let master = |id: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":"p2","props":{"component":{"name":id},"width":20,"height":20}});
        let node = |id: &str, kind: &str, parent: &str, props: Value| json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props});
        let seed = json!([
            {"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":"#111111"}},
            {"op":"upsert_token","token":{"id":"accent","name":"Accent","type":"color","value":{"aliasId":"ink"}}},
            {"op":"upsert_token","token":{"id":"spare","name":"Spare","type":"color","value":"#222222"}},
            {"op":"upsert_style","style":{"id":"body","name":"Body","kind":"text","value":{"fontId":"font_bundled","fontSize":10,"lineHeight":12,"fill":{"tokenId":"ink"}}}},
            node("p1", "page", "", json!({"name":"Screens"})),
            node("p2", "page", "", json!({"name":"Parts"})),
            frame("a", "p1"), frame("b", "p1"), frame("c", "p1"),
            node("a-box", "rectangle", "a", json!({"width":10,"height":10,"fill":{"tokenId":"accent"}})),
            node("a-other", "rectangle", "a", json!({"width":10,"height":10})),
            master("chip"), master("card"), master("lone"),
            node("chip-box", "rectangle", "chip", json!({"width":5,"height":5})),
            node("card-chip", "instance", "card", json!({"componentId":"chip"})),
            node("b-card", "instance", "b", json!({"componentId":"card"})),
            node("c-text", "text", "c", json!({"text":"Hi","width":50,"height":12,"styleId":"body"})),
        ]);
        let seed: Vec<Value> = seed
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .map(|mut op| {
                if op["parentId"] == "" {
                    op["parentId"] = Value::Null;
                }
                op
            })
            .collect();
        design.apply(json!(seed));
        design
    }

    fn apply(&self, operations: Value) -> (u64, Vec<String>) {
        let revision = self.store.project_meta(self.project.id()).unwrap().revision;
        let request = json!({"projectId":self.project.id(),"expectedRevision":revision,"idempotencyKey":format!("k{revision}"),"operations":operations});
        let done = self
            .project
            .apply_batch(serde_json::from_value(request).unwrap())
            .unwrap();
        (done.committed_revision, done.changed_ids)
    }

    fn past(&self, revision: u64) -> SharedSnapshot {
        match self
            .store
            .revision_snapshot(self.project.id(), revision)
            .unwrap()
        {
            RevisionSnapshot::Ready(snapshot) => SharedSnapshot::past(snapshot),
            other => panic!("{other:?}"),
        }
    }

    /// The frames `operations` change, found the same way from both kinds of snapshot.
    fn frames(&self, operations: Value) -> Vec<String> {
        let view = || {
            self.store
                .reader_snapshot(self.project.id())
                .unwrap()
                .shared
        };
        let before = view();
        let (revision, ids) = self.apply(operations);
        let found = changed(Some(&before), &view(), &ids).unwrap();
        let (old, new) = (self.past(revision - 1), self.past(revision));
        assert_eq!(changed(Some(&old), &new, &ids).unwrap(), found);
        found
    }
}

#[test]
fn a_screen_is_found_from_any_node_it_holds_or_held() {
    let d = Design::new();
    let fill = |id: &str| json!([{"op":"update_node","id":id,"props":{"fill":"#ff0000"}}]);
    assert_eq!(d.frames(fill("a-box")), ["a"]);
    assert_eq!(d.frames(fill("c")), ["c"]);
    assert_eq!(
        d.frames(json!([{"op":"delete_subtree","id":"a-other"}])),
        ["a"]
    );
    // Moved from one screen to another: both changed.
    let moved = json!([{"op":"reparent_node","id":"a-box","parentId":"c"}]);
    assert_eq!(d.frames(moved), ["a", "c"]);
    let both = json!([{"op":"update_node","id":"c-text","props":{"text":"Bye"}},{"op":"update_node","id":"b","props":{"fill":"#fff"}}]);
    assert_eq!(d.frames(both), ["b", "c"], "document order");
    // A deleted screen has nothing to show; neither has a page name or a note.
    assert!(d
        .frames(json!([{"op":"delete_subtree","id":"c"}]))
        .is_empty());
    let page = json!([{"op":"update_node","id":"p1","props":{"name":"Renamed"}}]);
    assert!(d.frames(page).is_empty());
    let note = json!([{"op":"create_note","id":"n","nodeId":"a","text":"Sticky"}]);
    assert!(d.frames(note).is_empty());
}

#[test]
fn a_screen_added_between_others_does_not_count_them_as_changed() {
    let d = Design::new();
    let new = json!([{"op":"create_node","id":"new","kind":"frame","parentId":"p1","index":0,"props":{"width":10,"height":10}}]);
    assert_eq!(d.frames(new), ["new"]);
}

#[test]
fn masters_styles_and_tokens_lead_to_the_screens_that_show_them() {
    let d = Design::new();
    // chip is in card, card in the screen b: the screen first, then both masters.
    let chip = json!([{"op":"update_node","id":"chip-box","props":{"fill":"#00ff00"}}]);
    assert_eq!(d.frames(chip), ["b", "chip", "card"]);
    let lone = json!([{"op":"update_node","id":"lone","props":{"fill":"#00ff00"}}]);
    assert_eq!(d.frames(lone), ["lone"]);
    let token = |id: &str, value: &str| json!([{"op":"upsert_token","token":{"id":id,"name":id,"type":"color","value":value}}]);
    // Through the alias on a-box and through the style on c-text.
    assert_eq!(d.frames(token("ink", "#0000ff")), ["a", "c"]);
    assert!(d.frames(token("spare", "#0000ff")).is_empty(), "unused");
    assert!(d.frames(token("ink", "#0000ff")).is_empty(), "same value");
    // Held by the batch before reached by reference.
    let mixed = json!([{"op":"update_node","id":"c-text","props":{"text":"New"}},
        {"op":"upsert_token","token":{"id":"accent","name":"Accent","type":"color","value":"#abcdef"}}]);
    assert_eq!(d.frames(mixed), ["c", "a"]);
}
