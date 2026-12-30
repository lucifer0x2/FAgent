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

/// The colors of a noise in a style may be other styles.
#[test]
fn a_style_leads_to_the_screens_that_show_it_in_another_style() {
    let d = Design::new();
    let style = |id: &str, value: Value| json!({"op":"upsert_style","style":{"id":id,"name":id,"kind":"fill","value":value}});
    d.apply(json!([
        style("red", json!("#ff0000")),
        style("grain", json!({"type":"noise","colors":[{"styleId":"red"}]})),
        {"op":"update_node","id":"a-other","props":{"fill":{"styleId":"grain"}}},
    ]));
    assert_eq!(d.frames(json!([style("red", json!("#00ff00"))])), ["a"]);
}

/// An icon is a component without a frame of its own: the frame that holds it comes first, then the
/// screens with an instance of it.
#[test]
fn an_icon_leads_to_the_screens_that_show_it() {
    let d = Design::new();
    d.apply(json!([
        {"op":"create_node","id":"icons","kind":"frame","parentId":"p2","props":{"width":50,"height":50}},
        {"op":"create_node","id":"search","kind":"vector","parentId":"icons","props":{"component":{"name":"Search"},"path":"M0 0h9"}},
        {"op":"create_node","id":"a-search","kind":"instance","parentId":"a","props":{"componentId":"search"}},
        {"op":"create_node","id":"chip-search","kind":"instance","parentId":"chip","props":{"componentId":"search"}},
    ]));
    let path = json!([{"op":"update_node","id":"search","props":{"path":"M0 0v9"}}]);
    assert_eq!(d.frames(path), ["icons", "a", "b", "chip", "card"]);
}

/// A token and a style may have the ID of a node.
#[test]
fn a_node_with_the_id_of_a_changed_token_or_style_is_not_a_changed_node() {
    let d = Design::new();
    let twins = json!([
        {"op":"create_node","id":"ink","kind":"rectangle","parentId":"b","props":{"width":5,"height":5}},
        {"op":"create_node","id":"body","kind":"rectangle","parentId":"b","props":{"width":5,"height":5}},
    ]);
    // The nodes alone: no screen shows them through the token or the style of the same ID.
    assert_eq!(d.frames(twins), ["b"]);
    let token = json!([{"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":"#0000ff"}}]);
    assert_eq!(d.frames(token), ["a", "c"]);
    let style = json!([{"op":"upsert_style","style":{"id":"body","name":"Body","kind":"text","value":{"fontId":"font_bundled","fontSize":11,"lineHeight":12}}}]);
    assert_eq!(d.frames(style), ["c"]);
    let node = json!([{"op":"update_node","id":"ink","props":{"fill":"#ff0000"}}]);
    assert_eq!(d.frames(node), ["b"]);
}

/// The most aliases a project can hold, all of one token. A search through every token for each
/// alias took 17 s here in a debug build; one index of them takes a fraction of a second.
#[test]
fn thousands_of_aliases_of_one_token_are_followed_in_one_pass() {
    let d = Design::new();
    let alias = |i: usize| json!({"op":"upsert_token","token":{"id":format!("x{i}"),"name":format!("X{i}"),"type":"color","value":{"aliasId":"ink"}}});
    let ids: Vec<usize> = (0..4093).collect();
    for part in ids.chunks(500) {
        let part: Vec<Value> = part.iter().copied().map(alias).collect();
        d.apply(json!(part));
    }
    let last = json!([{"op":"update_node","id":"b","props":{"fill":{"tokenId":"x4092"}}}]);
    assert_eq!(d.frames(last), ["b"]);
    let ink = json!([{"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":"#0000ff"}}]);
    let started = std::time::Instant::now();
    assert_eq!(d.frames(ink), ["a", "b", "c"]);
    let took = started.elapsed();
    println!("4,094 aliases: {took:?}");
    assert!(took.as_secs() < 10, "{took:?}");
}
