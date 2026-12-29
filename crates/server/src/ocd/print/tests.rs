//! Printing and compiling are inverse: over every catalog key, awkward strings and random
//! values. Storage-level round trips are in `tests/ocd_context.rs`.
use super::super::compile;
use super::*;
use fagent_storage::{allowed_props, Node, NodeKind, Style, Token, NODE_KINDS};
use serde_json::{json, Map, Value};

fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn new(id: &str, kind: NodeKind, parent: Option<&str>, props: Value) -> Node {
    let parent_id = parent.map(str::to_owned);
    let sort_key = 0;
    Node {
        id: id.into(),
        parent_id,
        sort_key,
        kind,
        props,
    }
}

/// Numbers compare by value: the compiler writes `24.0` as `24`.
fn normal(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(normal).collect(),
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), normal(v))).collect(),
        other => other.clone(),
    }
}

/// The line of `node` under `parent`, checked by compiling both as one source.
fn line(node: &Node, parent: Option<&Node>) -> String {
    let props = object(node.props.clone());
    let text = super::node(node, &props, parent, None)
        .unwrap_or_else(|| panic!("no line for {} {}", node.kind.as_str(), node.props));
    assert_eq!(text.lines().count(), 1, "{text}");
    let source = match parent {
        None => text.clone(),
        Some(parent) => {
            let above = object(parent.props.clone());
            let above = super::node(parent, &above, None, None).unwrap();
            let indent = "  ".repeat(usize::from(parent.kind != NodeKind::Page));
            let root = if indent.is_empty() { "" } else { "page#root\n" };
            format!("{root}{indent}{above}\n{indent}  {text}")
        }
    };
    let compiled = compile(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
    let op = compiled.operations.last().unwrap();
    assert_eq!(op["id"], *node.id, "{source}");
    assert_eq!(op["kind"], node.kind.as_str(), "{source}");
    assert_eq!(normal(&op["props"]), normal(&node.props), "{source}");
    assert!(compiled.auto_ids.is_empty(), "{source}");
    text
}

/// The path of a virtual node may be longer than the one ID a project takes.
#[test]
fn a_virtual_node_with_a_long_path_has_a_line() {
    let id = format!("{}/{}", "a".repeat(100), "b".repeat(100));
    let node = new(
        &id,
        NodeKind::Rectangle,
        Some("p"),
        json!({"width":1,"height":2}),
    );
    let line = super::node(&node, &object(node.props.clone()), None, None);
    assert_eq!(line, Some(format!("rect#{id} 1x2")));
}

/// Values of every shape the catalog takes, and strings that look like something else.
fn samples() -> Vec<Value> {
    vec![
        json!(0),
        json!(24),
        json!(24.0),
        json!(-0.25),
        json!(1e-7),
        json!(true),
        json!(false),
        json!("fill"),
        json!("50%"),
        json!("12.5%"),
        json!("#E5E7EB"),
        json!("24"),
        json!("true"),
        json!("null"),
        json!("$ink"),
        json!("a,b"),
        json!("a b // c"),
        json!(""),
        json!("5x10"),
        json!({"tokenId":"ink"}),
        json!({"styleId":"paint"}),
        json!({"mode":"row","gap":8}),
        json!([]),
        json!([8]),
        json!([8, 16]),
        json!([{"tokenId":"space"}, 16, 0]),
        json!([{"on":"click","to":"home"}]),
        json!([["#000", "#111"], 2]),
        json!({}),
        json!({"a":{"b":[1,{"c":"d=e, {f}"}]}}),
    ]
}

#[test]
fn every_catalog_key_of_every_kind_reads_back_with_any_value() {
    let parent = new(
        "stack",
        NodeKind::Frame,
        Some("root"),
        json!({"width":10,"height":10}),
    );
    for kind in NODE_KINDS {
        for key in allowed_props(&kind) {
            for value in samples() {
                let mut props = json!({});
                if kind == NodeKind::Instance {
                    if key == "componentId" {
                        continue; // Printed after `use#id`; any other value is no instance.
                    }
                    props["componentId"] = json!("button");
                }
                props[key] = value;
                let node = new("n", kind.clone(), Some("stack"), props);
                line(&node, (kind != NodeKind::Page).then_some(&parent));
            }
        }
    }
}

#[test]
fn shorthands_are_used_where_the_whole_value_fits() {
    let stack = new(
        "s",
        NodeKind::Frame,
        None,
        json!({"layout":{"mode":"column"},"width":400}),
    );
    for (kind, props, expected) in [
        (
            NodeKind::Frame,
            json!({"name":"Card","width":400,"height":44.5,"fill":{"tokenId":"paper"},"radius":[8,8,0,0],
                "stroke":{"color":"#E5E7EB","width":2,"align":"inside"},"clip":false,
                "layout":{"mode":"row","wrap":true,"padding":[0,12],"gap":{"tokenId":"space"},"align":"center","justify":"space-between"}}),
            r#"frame#n 400x44.5 row wrap p=0,12 gap=$space align=center justify=between fill=$paper clip=false r=8,8,0,0 stroke=#E5E7EB,2,inside "Card""#,
        ),
        (
            NodeKind::Frame,
            json!({"component":{"name":"Input"},"name":"Field","width":"fill","height":"hug"}),
            r#"comp#n name="Input" w=fill h=hug "Field""#,
        ),
        (
            NodeKind::Vector,
            json!({"component":{"name":"n"},"path":"M0 0h9","stroke":{"color":{"tokenId":"ink"},"width":2}}),
            r#"icon#n stroke=$ink,2 path="M0 0h9""#,
        ),
        (
            NodeKind::Vector,
            json!({"component":{"name":"Search it"},"name":"Lens","path":"M0,0h9","width":16,"height":16}),
            r#"icon#n name="Search it" 16x16 path="M0,0h9" "Lens""#,
        ),
        // Only a plain `{name}` is what `icon` writes.
        (
            NodeKind::Vector,
            json!({"component":{"name":"n","tags":[]},"path":"M0,0h9"}),
            r#"vector#n component={"name":"n","tags":[]} path="M0,0h9""#,
        ),
        (
            NodeKind::Text,
            json!({"text":"Sign in","styleId":"h1","name":"title","width":"fill","height":"hug","fontSize":14,"lineHeight":{"tokenId":"lh"},"fontFamily":"Open Sans","fontWeight":700}),
            r#"text#n .h1 w=fill h=hug name=title family="Open Sans" weight=700 size=14/$lh "Sign in""#,
        ),
        (
            NodeKind::Text,
            json!({"text":"24","fontId":"lato","fontSize":14}),
            r#"text#n w=null h=null font=lato size=14 "24""#,
        ),
        (
            NodeKind::Instance,
            json!({"componentId":"input","x":4,"overrides":{"ph":{"text":"Email"},"a/b":{"text":"1","fill":{"tokenId":"ink"},"layout":{"gap":4}},"fill":{"text":"x"},"box":{"layout":{"mode":"row"}}}}),
            r#"use#n input x=4 a/b="1" a/b.gap=4 a/b.fill=$ink box.layout={"mode":"row"} fill.text=x ph="Email""#,
        ),
        // No shorthand says these: the value is JSON.
        (
            NodeKind::Group,
            json!({"layout":{"mode":"row","wrap":false}}),
            r#"group#n layout={"mode":"row","wrap":false}"#,
        ),
        (
            NodeKind::Rectangle,
            json!({"stroke":{"color":{"styleId":"line"},"width":1}}),
            r#"rect#n stroke={"color":{"styleId":"line"},"width":1}"#,
        ),
        (
            NodeKind::Rectangle,
            json!({"stroke":[{"color":"#000","dash":[4,2]}],"styleId":"5x10"}),
            r##"rect#n props={"stroke":[{"color":"#000","dash":[4,2]}],"styleId":"5x10"}"##,
        ),
        // `between` is not what storage calls it, so the shorthand would change it.
        (
            NodeKind::Group,
            json!({"layout":{"justify":"between"}}),
            r#"group#n props={"layout":{"justify":"between"}}"#,
        ),
    ] {
        assert_eq!(
            line(&new("n", kind, Some("s"), props), Some(&stack)),
            expected
        );
    }
}

#[test]
fn strings_with_quotes_newlines_and_hidden_characters_stay_on_one_line() {
    for text in [
        "He said \"hi\"\n\\ // no\tend",
        "Crème 🦄 中",
        "\u{E5C8}\u{200B}",
        "\u{2028}\u{85}\r\n",
    ] {
        let props = json!({"text":text,"name":text,"width":"hug","height":"hug"});
        line(
            &new("t", NodeKind::Text, None, props),
            None::<&Node>.or(Some(&page())),
        );
        let props = json!({"componentId":"m","name":text,"overrides":{"t":{"text":text}}});
        line(&new("u", NodeKind::Instance, None, props), Some(&page()));
        line(&new("p", NodeKind::Page, None, json!({"name":text})), None);
    }
    let icon = new(
        "t",
        NodeKind::Text,
        None,
        json!({"text":"\u{E5C8}","width":1,"height":1}),
    );
    assert_eq!(line(&icon, Some(&page())), "text#t 1x1 \"\\uE5C8\"");
}

fn page() -> Node {
    new("home", NodeKind::Page, None, json!({"name":"Home"}))
}

/// The compiler's text sizes depend on the parent; whatever they are, the line says what is
/// stored.
#[test]
fn text_sizes_are_explicit_under_every_layout() {
    let breakpoints = json!([{"maxWidth":600,"layout":{"mode":"column","align":"stretch"}}]);
    for mode in ["row", "column", "free"] {
        for align in [
            Value::Null,
            json!("start"),
            json!("center"),
            json!("stretch"),
        ] {
            for responsive in [false, true] {
                let mut layout = json!({"mode":mode});
                if !align.is_null() {
                    layout["align"] = align.clone();
                }
                if responsive {
                    layout["breakpoints"] = breakpoints.clone();
                }
                for width in [json!(300), json!("hug")] {
                    let props = json!({"layout":layout,"width":width,"height":200});
                    let parent = new("s", NodeKind::Frame, Some("root"), props);
                    for sizes in [
                        json!({}),
                        json!({"width":"hug"}),
                        json!({"height":40}),
                        json!({"width":"fill","height":"hug"}),
                    ] {
                        let mut props = sizes;
                        props["text"] = json!("x");
                        line(&new("t", NodeKind::Text, Some("s"), props), Some(&parent));
                    }
                }
            }
        }
    }
}

#[test]
fn a_filtered_line_does_not_claim_that_hidden_sizes_are_unset() {
    let stack = new(
        "s",
        NodeKind::Frame,
        None,
        json!({"layout":{"mode":"column"}}),
    );
    let node = new(
        "t",
        NodeKind::Text,
        None,
        json!({"text":"x","width":"fill","height":"hug"}),
    );
    let shown = object(json!({"text":"x"}));
    assert_eq!(
        super::node(&node, &shown, Some(&stack), None).unwrap(),
        "text#t \"x\""
    );
    // A root frame whose height the filter hides is no root frame without a height.
    let root = new(
        "f",
        NodeKind::Frame,
        None,
        json!({"name":"F","width":1,"height":1}),
    );
    let shown = object(json!({"name":"F"}));
    assert_eq!(
        super::node(&root, &shown, Some(&page()), None).unwrap(),
        "frame#f \"F\""
    );
}

#[test]
fn what_no_line_can_say_is_reported() {
    let node = |kind, props: Value| {
        let node = new("n", kind, None, props.clone());
        super::node(&node, &object(props), Some(&page()), None)
    };
    // The compiler would give this root frame a height.
    assert_eq!(
        node(NodeKind::Frame, json!({"layout":{"mode":"row"}})),
        None
    );
    assert_eq!(
        node(NodeKind::Instance, json!({"name":"no component"})),
        None
    );
    assert_eq!(node(NodeKind::Instance, json!({"componentId":7})), None);
}

fn printed_token(kind: &str, name: &str, value: Value) -> Option<String> {
    let printed = Token {
        id: "t".into(),
        name: name.into(),
        token_type: kind.into(),
        value,
    };
    let line = token(&printed)?;
    let op = compile(&line).unwrap().operations.remove(0);
    assert_eq!(normal(&op["token"]), normal(&json!(printed)), "{line}");
    Some(line)
}

#[test]
fn tokens_read_back_with_types_names_themes_and_aliases() {
    let themed = |themes: Value| json!({"default":{"aliasId":"base"},"themes":themes});
    for (kind, name, value, expected) in [
        ("color", "t", json!("#fff"), "@token t #fff"),
        (
            "dimension",
            "Gap \"m\"",
            json!(16),
            r#"@token t 16 name="Gap \"m\"""#,
        ),
        ("number", "t", json!(-0.5), "@token t -0.5 type=number"),
        (
            "color",
            "t",
            json!({"aliasId":"base"}),
            "@token t $base type=color",
        ),
        (
            "color",
            "t",
            themed(json!({"clip":"#000","dim-2":{"aliasId":"b2"}})),
            "@token t $base clip=#000 dim-2=$b2 type=color",
        ),
    ] {
        assert_eq!(printed_token(kind, name, value).as_deref(), Some(expected));
    }
    // `name=` and `type=` are attributes of the line, so no line has themes of that name.
    for theme in ["name", "type"] {
        let value = json!({"default":"#fff","themes":{theme:"#000"}});
        assert_eq!(printed_token("color", "t", value), None);
    }
    assert_eq!(
        printed_token("color", "t", json!({"default":"#fff","themes":{}})),
        None
    );
}

#[test]
fn styles_read_back_or_are_reported() {
    let printed = |kind: &str, name: &str, value: Value| {
        let printed = Style {
            id: "s".into(),
            name: name.into(),
            kind: kind.into(),
            value,
        };
        let line = style(&printed)?;
        let op = compile(&line).unwrap().operations.remove(0);
        assert_eq!(normal(&op["style"]), normal(&json!(printed)), "{line}");
        Some(line)
    };
    let gradient = json!({"type":"linear","stops":[[0,"#fff"],[1,{"tokenId":"ink"}]]});
    for (kind, name, value, expected) in [
        (
            "fill",
            "Ink",
            json!({"tokenId":"ink"}),
            r#"@style s name="Ink" fill=$ink"#,
        ),
        (
            "fill",
            "s",
            gradient,
            r##"@style s fill={"stops":[[0,"#fff"],[1,{"tokenId":"ink"}]],"type":"linear"}"##,
        ),
        (
            "text",
            "s",
            json!({"fontId":"f","fontSize":14,"lineHeight":20,"textTransform":"uppercase"}),
            "@style s font=f size=14/20 textTransform=uppercase",
        ),
    ] {
        assert_eq!(printed(kind, name, value).as_deref(), Some(expected));
    }
    // A line with only `fill=` is a fill style; an empty text style has no line.
    assert_eq!(printed("text", "s", json!({"fill":"#fff"})), None);
    assert_eq!(printed("text", "s", json!({})), None);
}

/// A small deterministic generator (xorshift), so a failure repeats.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
    fn text(&mut self) -> String {
        let parts = [
            "a", "Z", "0", "9.5", " ", "\"", "\\", "\n", "\t", "//", " // ", "=", ",", ".", "#",
            "$", "%", "{", "}", "[", "]", "null", "true", "x", "-", "é", "\u{E001}", "🦄", "/",
        ];
        (0..self.below(7)).map(|_| self.pick(&parts)).collect()
    }
    fn value(&mut self, depth: usize) -> Value {
        match self.below(if depth == 0 { 6 } else { 8 }) {
            0 => json!(self.below(2000)),
            1 => json!(self.below(4_000_000) as f64 / 64.0 - 1000.0),
            2 => json!(self.below(2) == 0),
            3 => json!({ "tokenId": self.pick(&["ink", "a-b", "1", "x y"]) }),
            4 | 5 => json!(self.text()),
            6 => (0..self.below(5)).map(|_| self.value(depth - 1)).collect(),
            _ => {
                let fields = (0..self.below(4)).map(|_| {
                    let key = self.pick(&["mode", "gap", "color", "width", "align", "text", "p.q"]);
                    (key.to_owned(), self.value(depth - 1))
                });
                Value::Object(fields.collect())
            }
        }
    }
}

#[test]
fn random_nodes_read_back() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let parent = new(
        "s",
        NodeKind::Frame,
        Some("root"),
        json!({"layout":{"mode":"column"},"width":9,"height":9}),
    );
    for _ in 0..4000 {
        let kind = random.pick(&NODE_KINDS);
        let keys = allowed_props(&kind);
        let mut props = json!({});
        for _ in 0..random.below(9) {
            props[random.pick(&keys)] = random.value(3);
        }
        if kind == NodeKind::Instance {
            props["componentId"] = json!("m");
            let targets = ["t", "a/b", "fill", "w", "index", "props", "name", "x1"];
            let patches = (0..random.below(4)).map(|_| {
                let patch = json!({"text":random.value(1),"fill":random.value(2)});
                (random.pick(&targets).to_owned(), patch)
            });
            props["overrides"] = Value::Object(patches.collect());
        }
        let node = new("n", kind.clone(), Some("s"), props);
        line(&node, (kind != NodeKind::Page).then_some(&parent));
    }
}

/// The example that teaches reading this form is what the printer writes.
#[test]
fn the_example_of_the_implement_skill_is_printed_text() {
    let guide = include_str!("../../../skills/implement-frame.md");
    let (_, after) = guide.split_once("```ocd\n").unwrap();
    let example: String = after
        .lines()
        .take_while(|line| line.trim() != "```")
        .map(|line| format!("{}\n", line.strip_prefix("   ").unwrap()))
        .collect();
    let mut nodes: Vec<(Node, usize)> = Vec::new();
    let mut printed = String::new();
    for op in compile(&example).unwrap().operations {
        let text = if let Some(item) = op.get("token") {
            token(&serde_json::from_value(item.clone()).unwrap()).unwrap()
        } else if let Some(item) = op.get("style") {
            style(&serde_json::from_value(item.clone()).unwrap()).unwrap()
        } else {
            let above = nodes.iter().find(|(n, _)| op["parentId"] == *n.id).cloned();
            let kind = serde_json::from_value(op["kind"].clone()).unwrap();
            let parent = above.as_ref().map(|(n, _)| n);
            let node = new(
                op["id"].as_str().unwrap(),
                kind,
                parent.map(|n| &*n.id),
                op["props"].clone(),
            );
            let depth = above.as_ref().map_or(0, |(_, depth)| depth + 1);
            let text = line(&node, parent);
            nodes.push((node, depth));
            format!("{}{text}", "  ".repeat(depth))
        };
        printed += &format!("{text}\n");
    }
    assert_eq!(printed, example);
}
