//! Note directives (`@note … author=`, `@reply`, `@note-set`, `@resolve`, `@note-del`),
//! `@order`, `@dup`, and override targets on `use` (typos fail with a suggestion).
use super::tests::{compile, ops};
use super::OcdError;
use serde_json::json;

fn error(source: &str) -> OcdError {
    compile(source).expect_err(source)
}

#[test]
fn notes_take_an_author_and_text_on_either_side() {
    let expected =
        json!({"op":"create_note","id":"n1","nodeId":"card","text":"why","author":"Ann"});
    for source in [
        "@note card \"why\" author=Ann id=n1",
        "@note card id=n1 author=\"Ann\" \"why\"",
    ] {
        assert_eq!(ops(source), vec![expected.clone()], "{source}");
    }
    // The default ID depends on node and text only.
    let plain = &ops("@note card \"why\"")[0]["id"];
    assert_eq!(&ops("@note card \"why\" author=Ann")[0]["id"], plain);
}

#[test]
fn notes_can_be_replied_to_edited_resolved_and_deleted() {
    let source = "@reply n1 \"ok\" author=Bo\n@note-set n1 \"new\" resolved=false node=btn\n\
        @note-set n1 resolved=true\n@resolve n1\n@note-del n1\n@order btn 0\n";
    assert_eq!(
        ops(source),
        vec![
            json!({"op":"reply_note","id":"n1","text":"ok","author":"Bo"}),
            json!({"op":"update_note","id":"n1","text":"new","resolved":false,"nodeId":"btn"}),
            json!({"op":"update_note","id":"n1","resolved":true}),
            json!({"op":"update_note","id":"n1","resolved":true}),
            json!({"op":"delete_note","id":"n1"}),
            json!({"op":"reorder_node","id":"btn","index":0}),
        ]
    );
}

#[test]
fn bad_note_and_order_lines_point_at_the_problem() {
    let cases = [
        (
            "@note card \"why\" by=Ann",
            (1, 18),
            "@note takes \"text\" and id=, author=",
        ),
        ("@reply n1", (1, 2), "@reply needs a quoted text"),
        (
            "@reply n1 \"ok\" id=x",
            (1, 16),
            "@reply takes \"text\" and author=",
        ),
        ("@note-set n1", (1, 2), "@note-set needs"),
        (
            "@note-set n1 resolved=yes",
            (1, 23),
            "resolved takes true or false",
        ),
        ("@note-set n1 node=a//b", (1, 19), "Invalid node ID"),
        ("@resolve n1 \"x\"", (1, 13), "@resolve takes only IDs"),
        ("@note-del", (1, 1), "@note-del needs 1 argument"),
        ("@order btn", (1, 1), "@order needs 2 argument"),
        ("@order btn first", (1, 12), "index takes an integer"),
        ("@frob x", (1, 1), "@order"),
    ];
    for (source, at, message) in cases {
        let e = error(source);
        assert_eq!((e.line, e.column), at, "{source}: {}", e.message);
        assert!(e.message.contains(message), "{source}: {}", e.message);
    }
}

#[test]
fn dup_takes_an_optional_parent_then_index() {
    let source = "@dup card v2-\n@dup card v3- row\n@dup card v4_ row 0\n";
    assert_eq!(
        ops(source),
        vec![
            json!({"op":"duplicate_subtree","id":"card","prefix":"v2-"}),
            json!({"op":"duplicate_subtree","id":"card","prefix":"v3-","parentId":"row"}),
            json!({"op":"duplicate_subtree","id":"card","prefix":"v4_","parentId":"row","index":0}),
        ]
    );
    let e = error("@dup card");
    assert!(
        e.message.contains("@dup id prefix [parentId] [index]"),
        "{}",
        e.message
    );
}

const MASTER: &str = "page#p\n  comp#input 10x10\n    text#ph \"x\"\n    rect#icon 1x1\n";

#[test]
fn use_keys_must_be_instance_props_or_master_descendants() {
    let ok = format!("{MASTER}  use#a input w=20 ph=\"y\" icon.fill=#fff name=A\n");
    assert_eq!(
        ops(&ok)[4]["props"]["overrides"],
        json!({"ph":{"text":"y"},"icon":{"fill":"#fff"}})
    );
    for (line, column, suggestion) in [
        ("  use#a input pj=\"y\"", 15, Some("ph")),
        ("  use#a input icn.fill=#fff", 15, Some("icon")),
        ("  use#a input widht=20", 15, None),
        ("  use#a input wdth=20", 15, Some("width")),
    ] {
        let e = error(&format!("{MASTER}{line}\n"));
        assert_eq!((e.line, e.column), (5, column), "{line}: {}", e.message);
        assert!(e.message.contains("nor a descendant"), "{}", e.message);
        assert_eq!(e.suggestion.as_deref(), suggestion, "{line}");
    }
    // A node prop that instances do not take, with the master known or not.
    for source in [
        format!("{MASTER}  use#a input text=\"y\"\n"),
        "page#p\n  use#a input size=14\n".into(),
    ] {
        let e = error(&source);
        assert!(
            e.message.contains("is not an instance property"),
            "{}",
            e.message
        );
    }
    // The way it names is one that storage takes.
    let advice = |key: &str| error(&format!("page#p\n  use#a input {key}=x\n")).message;
    assert!(advice("text").ends_with("with <descendantId>.text=…"));
    for key in ["path", "viewBox", "font"] {
        let message = advice(key);
        assert!(message.contains("cannot be overridden"), "{message}");
        assert!(
            message.ends_with(&format!("write {key}.text=…")),
            "{message}"
        );
    }
    // A stored master is checked by storage: any other key compiles as a target.
    assert_eq!(
        ops("page#p\n  use#a stored titel=\"y\"\n")[1]["props"]["overrides"],
        json!({"titel":{"text":"y"}})
    );
}

/// A page of a long source goes on under `@in`: what it adds to a master of the same source is
/// a descendant like any other, of each master around it.
#[test]
fn nodes_added_to_a_master_under_in_are_its_descendants() {
    let source = "page#p\n  comp#card 10x10\n    comp#head 5x5\n      text#a \"x\"\n\
        @in head\n  frame#box 1x1\n@in box\n  text#b \"x\"\n\
        @in p\n  use#u card b=\"1\" box.fill=#fff a=\"2\"\n  use#v head b=\"3\"\n";
    let last = ops(source).pop().unwrap();
    assert_eq!(last["props"]["overrides"], json!({"b":{"text":"3"}}));
    let e = error(&format!("{source}  use#w head c=\"4\"\n"));
    assert_eq!((e.line, e.column), (12, 14), "{}", e.message);
    // `@in` another node leaves the master above it.
    let e = error("page#p\n  comp#m 1x1\n    text#a \"x\"\n    @in q\n      text#b \"x\"\n  use#u m b=\"y\"\n");
    assert_eq!((e.line, e.column), (6, 11), "{}", e.message);
    // Only the first part of the master is here, so storage checks the target.
    let page = "@in head\n  text#b \"x\"\n@in p\n  use#v head a=\"1\"\n";
    assert_eq!(ops(page)[1]["props"]["overrides"]["a"]["text"], "1");
}

/// Nothing goes into an icon, so any target in it is a mistake the compiler can place.
#[test]
fn an_icon_has_no_descendants_to_name() {
    let icon = "page#p\n  frame#f 9x9 row\n    icon#search path=M0,0h9 stroke=#000\n";
    let ok = format!("{icon}    use#s search 16x16 stroke=#fff\n");
    let own = json!({"componentId":"search","width":16,"height":16,"stroke":{"color":"#fff"}});
    assert_eq!(ops(&ok)[3]["props"], own);
    for (line, suggestion) in [
        ("    use#s search lens.stroke=#fff\n", None),
        ("    use#s search strok.width=3\n", Some("stroke")),
    ] {
        let e = error(&format!("{icon}{line}"));
        assert_eq!((e.line, e.column), (4, 18), "{}", e.message);
        assert!(e.message.contains("nor a descendant"), "{}", e.message);
        assert_eq!(e.suggestion.as_deref(), suggestion, "{line}");
    }
    let e = error(&format!("{icon}    use#s search a/b.stroke=#fff\n"));
    assert!(e.message.contains("not a descendant"), "{}", e.message);
    // The line of the icon has an error of its own: its instances are still checked.
    let broken = icon.replace("stroke=#000", "colr=1");
    let failed = super::compile(&format!("{broken}    use#s search lens.stroke=#fff\n"));
    let errors = failed.unwrap_err().issues.errors;
    let lines: Vec<_> = errors.iter().map(|e| e.line).collect();
    assert_eq!(lines, [3, 4], "{errors:?}");
}

/// What a move or a copy brings to a master of the source is not known here, so storage checks
/// the targets.
#[test]
fn a_master_that_a_node_joined_takes_any_target() {
    let master = "page#p\n  comp#m 10x10\n    frame#box 5x5\n";
    for joined in [
        "@move b m",
        "@move b box",
        "@dup b copy- m",
        "@dup box copy-",
    ] {
        let source =
            format!("{master}{joined}\n@in m\n  rect#a 1x1\n@in p\n  use#u m b.fill=#fff\n");
        let last = ops(&source).pop().unwrap();
        let overrides = json!({"b":{"fill":"#fff"}});
        assert_eq!(last["props"]["overrides"], overrides, "{joined}");
    }
    // Elsewhere it changes nothing.
    let e = error(&format!(
        "{master}@move b p\n@in p\n  use#u m b.fill=#fff\n"
    ));
    assert_eq!((e.line, e.column), (6, 11), "{}", e.message);
}

/// Every line under a node repeats its ID, so one that is too long is not kept at all.
#[test]
fn an_id_longer_than_a_project_takes_is_refused_where_it_stands() {
    let (longest, long) = ("a".repeat(128), "a".repeat(100_000));
    assert_eq!(ops(&format!("page#{longest}\n"))[0]["id"], longest);
    let children = "    rect 1x1\n".repeat(400);
    for source in [
        format!("page#p\n  comp#{long} 1x1\n{children}"),
        format!("page#p\n@in {long}\n{children}"),
    ] {
        let e = error(&source);
        assert!(e.message.contains("is too long"), "{}", e.message);
        assert!(e.message.len() < 200);
    }
}

/// FB-12, FB-30: sizing and layout keys override a descendant; layout keys patch the root.
#[test]
fn use_overrides_sizes_and_layout() {
    let source = format!(
        "{MASTER}  use#a input ph={{\"width\":164}} ph.w=fill icon.layout={{\"justify\":\"center\"}} p=4 gap=8\n"
    );
    let props = &ops(&source)[4]["props"];
    assert_eq!(
        props["overrides"],
        json!({"ph":{"width":"fill"},"icon":{"layout":{"justify":"center"}}})
    );
    assert_eq!(props["layout"], json!({"padding":4,"gap":8}));
    let source = format!("{MASTER}  use#m1 input ph={{\"width\":164}}\n");
    assert_eq!(
        ops(&source)[4]["props"]["overrides"],
        json!({"ph":{"width":164}})
    );
}

/// FB-28: `btn/label` reaches a descendant of a nested instance's master.
#[test]
fn use_and_set_take_paths_through_nested_instances() {
    let source = "page#p\n  comp#card 10x10\n    use#btn button\n  \
        use#c card btn/label=\"Buy\" btn/label.fill=#fff btn/icon/glyph.visible=false\n";
    assert_eq!(
        ops(source)[3]["props"]["overrides"],
        json!({"btn/label":{"text":"Buy","fill":"#fff"},"btn/icon/glyph":{"visible":false}})
    );
    assert_eq!(
        ops(r#"@set c btn/label="Sell" btn/label.text="Sell""#)[0]["props"],
        json!({"overrides":{"btn/label":{"text":"Sell"}}})
    );
    // The first segment is checked against a master of this source.
    let e = error("page#p\n  comp#card 10x10\n    use#btn button\n  use#c card btnn/label=\"x\"\n");
    assert_eq!((e.line, e.column), (4, 14), "{}", e.message);
    assert_eq!(e.suggestion.as_deref(), Some("btn"));
    // A segment that spells a prop shorthand is still a missing descendant, not a prop.
    let e = error("page#p\n  comp#card 10x10\n    use#btn button\n  use#c card w/label=\"x\"\n");
    assert!(e.message.contains("not a descendant"), "{}", e.message);
    assert!(!e.message.contains("instance property"), "{}", e.message);
    // With a stored master, storage checks the path.
    assert_eq!(
        ops("page#p\n  use#c stored w/label=\"x\"\n")[1]["props"]["overrides"],
        json!({"w/label":{"text":"x"}})
    );
    for bad in ["btn//label", "/label", "btn/"] {
        let e = error(&format!("@set c {bad}=\"x\""));
        assert!(
            e.message.contains("Invalid override target"),
            "{bad}: {}",
            e.message
        );
    }
}
