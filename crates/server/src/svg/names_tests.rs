//! What the IDs in a file are made of, and what is in it once.
use super::scene_to_svg;
use roxmltree::Document;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn node(id: &str, parent: Option<&str>, look: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":"rectangle","fill":"transparent","lines":[],
        "fontSize":16,"bounds":{"x":0,"y":0,"width":40,"height":40}});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    node
}

fn file(nodes: &[Value]) -> String {
    let mut all = vec![node("frame", None, json!({"kind":"frame"}))];
    all.extend_from_slice(nodes);
    let scene = json!({"nodes":all,"fonts":[]});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    let doc = Document::parse(&markup).unwrap();
    let ids: Vec<_> = doc
        .descendants()
        .filter_map(|n| n.attribute("id"))
        .collect();
    let once: HashSet<_> = ids.iter().collect();
    assert_eq!(once.len(), ids.len(), "{markup}");
    // Whatever is referred to is there.
    for part in markup.split('#').skip(1) {
        let named = part.split([')', '"']).next().unwrap();
        assert!(!named.starts_with("oc-") || ids.contains(&named), "{named}");
    }
    markup
}

fn ids(markup: &str) -> HashSet<String> {
    let doc = Document::parse(markup).unwrap();
    let ids = doc.descendants().filter_map(|n| n.attribute("id"));
    ids.map(str::to_owned).collect()
}

fn gradient(color: &str) -> Value {
    json!({"type":"linear","angle":90,"stops":[[0,color],[1,"#0000"]]})
}

/// Files with one of `look` each, which have the same elements with other numbers in them.
fn pairs() -> Vec<(&'static str, [Vec<Value>; 2])> {
    let one = |look: Value| vec![node("a", Some("frame"), look)];
    let dots = |color: &str, more: Value| {
        let tile = node(
            "dots",
            Some("frame"),
            json!({"fill":gradient(color),"clip":true}),
        );
        let mut paint = json!({"type":"pattern","nodeId":"dots"});
        let more = more.as_object().unwrap().clone();
        paint.as_object_mut().unwrap().extend(more);
        let user = node("a", Some("frame"), json!({"extraFills":[paint]}));
        vec![tile, user]
    };
    let masked = |radius: u32, kind: &str| {
        let star = json!({"fill":"#fff","radius":radius,"isMask":kind});
        vec![
            node("star", Some("frame"), star),
            node("a", Some("frame"), json!({"fill":"#ff0000"})),
        ]
    };
    let blurred =
        |radius: u32| one(json!({"fill":"#ff0000","effects":[{"type":"blur","radius":radius}]}));
    let copied = |radius: u32| {
        let two = json!({"type":"linear","count":2,"offset":[9,0]});
        one(json!({"fill":"#ff0000","radius":radius,"repeat":two}))
    };
    let cast = |x: u32| {
        let vector = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M4 12h16"}],"fill":"#ff0000",
            "shadow":[{"x":x,"y":0,"blur":4,"spread":0,"color":"#000000","inset":false}]});
        one(json!({"kind":"vector","vector":vector}))
    };
    let lined = |x: u32| {
        let line = json!([{"text":"Go","x":x,"y":20,"width":20}]);
        let stroke = json!({"paint":gradient("#00ff00"),"width":2,"align":"outside"});
        one(json!({"kind":"text","fill":"#ff000080","lines":line,"textStroke":stroke}))
    };
    vec![
        (
            "a gradient over a fill",
            ["#f00", "#00f"].map(|c| one(json!({"fill":"#fff","extraFills":[gradient(c)]}))),
        ),
        (
            "a mask",
            ["#f00", "#00f"].map(|c| one(json!({"fill":"#fff","mask":gradient(c)}))),
        ),
        (
            "a layer that masks",
            [masked(4, "alpha"), masked(9, "alpha")],
        ),
        ("how it masks", [masked(4, "alpha"), masked(4, "luminance")]),
        ("a tile", [dots("#f00", json!({})), dots("#00f", json!({}))]),
        (
            "its gap",
            [
                dots("#f00", json!({"gap":2})),
                dots("#f00", json!({"gap":3})),
            ],
        ),
        ("a blur", [blurred(2), blurred(3)]),
        ("copies", [copied(2), copied(3)]),
        ("a shadow", [cast(1), cast(2)]),
        ("an outline", [lined(1), lined(2)]),
    ]
}

/// Several files may be in one page, where the first element with an ID is the one that is meant.
#[test]
fn an_id_is_made_of_what_is_in_the_element() {
    for (what, [one, other]) in pairs() {
        let (first, second) = (file(&one), file(&other));
        assert_eq!(
            first,
            file(&one),
            "{what}: the same export is the same file"
        );
        let (own, others) = (ids(&first), ids(&second));
        assert!(!own.is_empty(), "{what}: {first}");
        // An element that both have is the same in both.
        for id in own.intersection(&others) {
            let element = |markup: &str| {
                let doc = Document::parse(markup).unwrap();
                let found = doc
                    .descendants()
                    .find(|n| n.attribute("id") == Some(id))
                    .unwrap();
                markup[found.range()].to_owned()
            };
            assert_eq!(element(&first), element(&second), "{what}");
        }
        assert_ne!(own, others, "{what}");
    }
}

/// Files that could be written before keep every byte, and what is new is nowhere near them.
#[test]
fn what_there_always_was_has_numbers() {
    let look = json!({"fill":gradient("#f00"),"clip":true,"radius":4});
    let plain = [
        node("a", Some("frame"), look),
        node("b", Some("a"), json!({"fill":gradient("#0f0")})),
    ];
    let numbered = ["oc-gradient-1", "oc-clip-2", "oc-gradient-3"].map(str::to_owned);
    assert_eq!(ids(&file(&plain)), HashSet::from(numbered.clone()));
    let mut newer = plain.to_vec();
    newer[1]["rotate"] = json!(5);
    let newer = ids(&file(&newer));
    assert!(newer.len() == 3 && newer.iter().all(|id| !numbered.contains(id)));
}

/// Every link of the chain has eight patterns of the next one: written out that is eight times as much.
#[test]
fn a_node_that_patterns_repeat_is_written_once() {
    let chain = |links: usize, each: usize| {
        let link = |i: usize| {
            let fills = (0..each)
                .map(|gap| json!({"type":"pattern","nodeId":format!("n{}", i + 1),"gap":gap}));
            let fills = if i == links {
                Vec::new()
            } else {
                fills.collect()
            };
            let color = format!("#0000{i:02x}");
            node(
                &format!("n{i}"),
                Some("frame"),
                json!({"fill":color,"extraFills":fills}),
            )
        };
        file(&(0..=links).map(link).collect::<Vec<_>>())
    };
    let markup = chain(8, 8);
    // Where it stands and as a tile, but for the first one.
    for i in 1..=8 {
        assert_eq!(markup.matches(&format!("\"#0000{i:02x}\"")).count(), 2);
    }
    let doc = Document::parse(&markup).unwrap();
    let count = |tag: &str| doc.descendants().filter(|n| n.has_tag_name(tag)).count();
    assert_eq!((count("pattern"), count("use")), (64, 64));
    // None is in another: a `<use>` would copy it.
    let is_inside = |n: roxmltree::Node| {
        let mut around = n.ancestors().skip(1);
        around.any(|a| a.has_tag_name("g") || a.has_tag_name("pattern"))
    };
    let mut patterns = doc.descendants().filter(|n| n.has_tag_name("pattern"));
    assert!(!patterns.any(is_inside), "{markup}");
    assert!(markup.len() < 60_000, "{}", markup.len());
}

/// A file ends as soon as it is too large, not when it has been written.
#[test]
fn a_file_that_is_too_large_is_given_up() {
    let path = "M0 0h1".repeat(200_000);
    let vector = json!({"viewBox":[0,0,24,24],"parts":[{"d":path}],"fill":"#ff0000"});
    let icons = (0..80).map(|i| {
        node(
            &format!("v{i}"),
            Some("frame"),
            json!({"kind":"vector","vector":vector}),
        )
    });
    let mut nodes = vec![node("frame", None, json!({"kind":"frame"}))];
    nodes.extend(icons);
    // This one would fail as well, if anything got as far.
    nodes.push(node("bad", Some("frame"), json!({"kind":"image"})));
    let scene = json!({"nodes":nodes,"fonts":[]});
    let error = scene_to_svg(&scene, &HashMap::new(), false).err().unwrap();
    assert_eq!(error.0.code, "PIXEL_BUDGET");
}
