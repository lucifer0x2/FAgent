//! `@set`: whole values replace as before; partial writes of an object prop (layout keys and
//! flags, `<prop>.<field>=`, descendant overrides and `overrides={…}`, a partial `stroke`)
//! compile to a merging `update_node`, after a replacing one when the statement also writes
//! object values.
use super::tests::{compile, ops};
use super::OcdError;
use serde_json::{json, Value};

const LAYOUT: &str = r#"layout={"mode":"column","padding":32,"gap":8}"#;
const OVERRIDES: &str = r#"overrides={"ph":{"text":"x","fill":{"tokenId":"pri"}}}"#;

fn merged(props: Value) -> Vec<Value> {
    vec![json!({"op":"update_node","id":"card","props":props,"merge":true})]
}

fn replaced(props: Value) -> Value {
    json!({"op":"update_node","id":"card","props":props})
}

fn error(source: &str) -> OcdError {
    compile(source).expect_err(source)
}

#[test]
fn layout_keys_flags_and_fields_merge_into_the_stored_layout() {
    let cases = [
        ("gap=8", json!({"gap":8})),
        ("gap=$g", json!({"gap":{"tokenId":"g"}})),
        ("p=0,12", json!({"padding":[0,12]})),
        ("justify=between", json!({"justify":"space-between"})),
        (
            "col wrap align=center",
            json!({"mode":"column","wrap":true,"align":"center"}),
        ),
        ("layout.gap=8", json!({"gap":8})),
        (
            "layout.padding=8,16 free",
            json!({"padding":[8,16],"mode":"free"}),
        ),
    ];
    for (part, layout) in cases {
        assert_eq!(
            ops(&format!("@set card {part}")),
            merged(json!({"layout":layout})),
            "{part}"
        );
    }
    assert_eq!(
        ops("@set card stroke.width=2 stroke.color=$line"),
        merged(json!({"stroke":{"width":2,"color":{"tokenId":"line"}}}))
    );
    assert_eq!(
        ops("@set card stroke.dash=4,2"),
        merged(json!({"stroke":{"dash":[4,2]}}))
    );
}

/// Which key is written first does not matter, and a string is the line of a look.
#[test]
fn the_keys_of_a_decoration_make_one_look() {
    let red = json!({"line":"underline","color":"#ff0000"});
    for own in [
        "textDecoration.line=underline textDecoration.color=#ff0000",
        "textDecoration.color=#ff0000 textDecoration.line=underline",
    ] {
        let expected = merged(json!({"textDecoration":red}));
        assert_eq!(ops(&format!("@set card {own}")), expected, "{own}");
    }
    assert_eq!(
        ops("@set card textDecoration=underline textDecoration.color=#ff0000"),
        [replaced(json!({"textDecoration":red}))]
    );
    let label = merged(json!({"overrides":{"label":{"textDecoration":red}}}));
    let of_label = [
        r##"overrides={"label":{"textDecoration":"underline"}} label.textDecoration={"color":"#ff0000"}"##,
        r##"overrides={"label":{"textDecoration":{"color":"#ff0000"}}} label.textDecoration={"line":"underline"}"##,
    ];
    for of_label in of_label {
        assert_eq!(ops(&format!("@set card {of_label}")), label, "{of_label}");
    }
}

#[test]
fn a_partial_stroke_merges_and_a_full_one_replaces() {
    assert_eq!(
        ops("@set card stroke=#000"),
        merged(json!({"stroke":{"color":"#000"}}))
    );
    assert_eq!(
        ops("@set card stroke=$line,2"),
        merged(json!({"stroke":{"color":{"tokenId":"line"},"width":2}}))
    );
    assert_eq!(
        ops("@set card stroke=$line,2,center"),
        vec![replaced(
            json!({"stroke":{"color":{"tokenId":"line"},"width":2,"align":"center"}})
        )]
    );
    assert_eq!(
        ops(r##"@set card stroke={"color":"#000"}"##),
        vec![replaced(json!({"stroke":{"color":"#000"}}))]
    );
    // A list is one whole value; `[]` clears every stroke.
    assert_eq!(
        ops(r##"@set card stroke=[{"color":"#000"},{"color":"#f00","width":2}]"##),
        vec![replaced(
            json!({"stroke":[{"color":"#000"},{"color":"#f00","width":2}]})
        )]
    );
    assert_eq!(
        ops("@set card stroke=[]"),
        vec![replaced(json!({"stroke":[]}))]
    );
    // Positional arrays keep their old meaning: a partial array patches, per-side colors work.
    assert_eq!(
        ops(r##"@set card stroke=["#000",2]"##),
        merged(json!({"stroke":{"color":"#000","width":2}}))
    );
    assert_eq!(
        ops(r##"@set card stroke=["#f00","#0f0"],2"##),
        merged(json!({"stroke":{"color":["#f00","#0f0"],"width":2}}))
    );
    // A lone reference object is a positional color that patches, not a stroke list.
    assert_eq!(
        ops(r#"@set card stroke=[{"tokenId":"line"}]"#),
        merged(json!({"stroke":{"color":{"tokenId":"line"}}}))
    );
}

#[test]
fn descendant_keys_merge_one_override() {
    assert_eq!(
        ops("@set card ph.fill=$pri ph.text=Hi label.visible=false"),
        merged(
            json!({"overrides":{"ph":{"fill":{"tokenId":"pri"},"text":"Hi"},
            "label":{"visible":false}}})
        )
    );
    let e = error("@set card layout.=4");
    assert_eq!((e.line, e.column), (1, 18), "{}", e.message);
}

/// A node with the ID `svg` is overridden as the `use` line of a read writes it: the key that makes
/// a vector has no fields.
#[test]
fn svg_with_a_field_is_a_descendant() {
    let expected = json!({"overrides":{"svg":{"text":"x","fill":{"tokenId":"pri"}}}});
    let set = ops("@set card svg.text=\"x\" svg.fill=$pri");
    assert_eq!(set, merged(expected.clone()));
    let made = ops("@in f\n  use#u m svg.text=\"x\" svg.fill=$pri");
    assert_eq!(made[0]["props"]["overrides"], expected["overrides"]);
}

/// FB-17, FB-35: `@set` takes the bare descendant forms of `use` (`ph="x"`, `ph={…}`).
#[test]
fn bare_descendant_keys_match_the_dotted_form() {
    assert_eq!(ops(r#"@set card ph="A""#), ops(r#"@set card ph.text="A""#));
    assert_eq!(
        ops(r#"@set card ph={"text":"A","visible":false}"#),
        ops(r#"@set card ph.text="A" ph.visible=false"#)
    );
    // One merge patch: other overrides of `card` stay, later writes win per field.
    assert_eq!(
        ops(r#"@set card ph="A" ph.fill=$pri label={"visible":false} gap=8"#),
        merged(
            json!({"overrides":{"ph":{"text":"A","fill":{"tokenId":"pri"}},
            "label":{"visible":false}},"layout":{"gap":8}})
        )
    );
    // A bare key that is not a catalog prop is a descendant; storage checks the target.
    assert_eq!(
        ops("@set card opacty=4"),
        merged(json!({"overrides":{"opacty":{"text":"4"}}}))
    );
    let e = error("@set card ph=[1]");
    assert_eq!((e.line, e.column), (1, 14), "{}", e.message);
    assert!(
        e.message.contains("\"text\" or a {json} object"),
        "{}",
        e.message
    );
}

#[test]
fn mixed_statements_replace_objects_then_merge_the_rest() {
    // Scalars and references replace in a merge patch too: one merging update.
    assert_eq!(
        ops("@set card fill=$ink r=8 gap=8"),
        merged(json!({"fill":{"tokenId":"ink"},"radius":8,"layout":{"gap":8}}))
    );
    // A whole object replaces first; the partial writes merge after it.
    assert_eq!(
        ops("@set card stroke=#000,1,inside opacity=0.5 gap=8"),
        vec![
            replaced(json!({"stroke":{"color":"#000","width":1,"align":"inside"}})),
            json!({"op":"update_node","id":"card","merge":true,
                "props":{"opacity":0.5,"layout":{"gap":8}}}),
        ]
    );
    // Partial writes of a prop also written whole complete that object.
    assert_eq!(
        ops(r#"@set card gap=8 layout={"mode":"row"}"#),
        vec![replaced(json!({"layout":{"mode":"row","gap":8}}))]
    );
    let compiled = compile("@set card stroke=#000,1,inside gap=8").unwrap();
    assert_eq!(compiled.positions, [(1, 1), (1, 1)]);
}

#[test]
fn full_objects_and_scalars_compile_to_one_replacing_update() {
    assert_eq!(
        ops(&format!("@set card {LAYOUT}")),
        vec![replaced(
            json!({"layout":{"mode":"column","padding":32,"gap":8}})
        )]
    );
    assert_eq!(
        ops(r#"@set card props={"layout":{"mode":"row"},"opacity":0.5}"#),
        vec![replaced(json!({"layout":{"mode":"row"},"opacity":0.5}))]
    );
    let source = "@set t text=\"Hi\" size=28/32 fill=$ink r=8 w=fill h=hug stroke=#E5E7EB,2,inside";
    let expected = json!({"op":"update_node","id":"t","props":{"text":"Hi","fontSize":28,
        "lineHeight":32,"fill":{"tokenId":"ink"},"radius":8,"width":"fill","height":"hug",
        "stroke":{"color":"#E5E7EB","width":2,"align":"inside"}}});
    assert_eq!(ops(source), vec![expected]);
    assert_eq!(
        ops("@set a .body 10x20 opacity=0.5")[0]["props"],
        json!({"styleId":"body","width":10,"height":20,"opacity":0.5})
    );
}

#[test]
fn node_creation_keeps_the_same_shorthands() {
    let source = "page#p\n  comp#input 10x10\n    text#ph \"x\"\n  \
        frame#card 100x100 col wrap p=32 gap=8 align=center justify=between\n    \
        use#email input ph=\"x\" ph.fill=$pri\n";
    let ops = ops(source);
    assert_eq!(
        ops[3]["props"]["layout"],
        json!({"mode":"column","wrap":true,"padding":32,"gap":8,"align":"center","justify":"space-between"})
    );
    assert_eq!(
        ops[4]["props"]["overrides"],
        json!({"ph":{"text":"x","fill":{"tokenId":"pri"}}})
    );
}

/// FB-9 (a): `overrides={…}` merges per descendant, like `ph={…}`; `null` removes one, and
/// `overrides=null` clears all before the statement's descendant writes.
#[test]
fn whole_overrides_merge_per_descendant() {
    assert_eq!(
        ops("@set card overrides=null"),
        merged(json!({"overrides":null}))
    );
    assert_eq!(
        ops(&format!("@set card {OVERRIDES}")),
        merged(json!({"overrides":{"ph":{"text":"x","fill":{"tokenId":"pri"}}}}))
    );
    assert_eq!(
        ops(r#"@set card overrides={"t1":{"text":"B"}}"#),
        ops(r#"@set card t1={"text":"B"}"#)
    );
    assert_eq!(
        ops(r#"@set card overrides={"t2":null} t1.text="B" layout={"mode":"row"}"#),
        vec![
            replaced(json!({"layout":{"mode":"row"}})),
            json!({"op":"update_node","id":"card","merge":true,
                "props":{"overrides":{"t2":null,"t1":{"text":"B"}}}}),
        ]
    );
    // `null` clears all: descendant writes of the same statement replace, not merge.
    assert_eq!(
        ops(r#"@set card overrides=null t1.text="B" t2={"visible":false}"#),
        vec![replaced(
            json!({"overrides":{"t1":{"text":"B"},"t2":{"visible":false}}})
        )]
    );
    assert_eq!(
        ops(r#"@set card t1.text="B" overrides=null"#),
        ops(r#"@set card overrides=null t1.text="B""#)
    );
}
