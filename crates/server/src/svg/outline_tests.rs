//! Joined shapes and tapered strokes in SVG files: how each is written, and that a file stays one that
//! an XML reader takes. How it looks is in `web/tests/pictures.mjs`.
use super::{scene_to_svg, Tapers};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";

fn file(nodes: Vec<Value>) -> String {
    let scene = json!({"nodes":nodes,"fonts":[]});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    roxmltree::Document::parse(&markup).unwrap();
    markup
}

fn node(id: &str, parent: Option<&str>, vector: &Value) -> Value {
    let mut all = json!({"viewBox":[0,0,24,24]});
    let own = vector.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(own);
    json!({"id":id,"parentId":parent,"kind":"vector","fill":"transparent","opacity":1,
        "bounds":{"x":0,"y":0,"width":48,"height":48},"vector":all})
}

fn vector(own: Value) -> String {
    let markup = file(vec![node("n", None, &own)]);
    let start = markup.find('>').unwrap() + 1;
    markup[start..markup.len() - "</svg>".len()].to_owned()
}

#[test]
fn a_shape_that_a_fill_rule_makes_is_one_path() {
    let ring = json!([{"d":DISC},{"d":"m8 8h8v8h-8z","op":"subtract"}]);
    assert_eq!(
        vector(json!({"parts":ring,"fill":"#ff0000"})),
        format!("<path d=\"{DISC}M8 8L16 8L16 16L8 16Z\" fill-rule=\"evenodd\" fill=\"#ff0000\"/>")
    );
    // Added up in an opaque color each is painted by itself.
    let sum = json!([{"d":DISC},{"d":"M2 2L22 22V2L2 22z","op":"union"}]);
    let paths = format!(
        "<path d=\"{DISC}\" fill=\"#182230\"/><path d=\"M2 2L22 22V2L2 22z\" fill=\"#182230\"/>"
    );
    assert_eq!(vector(json!({ "parts": sum })), paths);
    let none = json!([{"d":"M0 0h4v4h-4z"},{"d":"M9 9h4v4h-4z","op":"intersect"}]);
    assert_eq!(vector(json!({"parts":none,"fill":"#ff0000"})), "");
}

#[test]
fn any_other_shape_is_a_mask_over_its_paint() {
    let parts = json!([{"d":DISC},{"d":"M12 0h20v20h-20z","op":"subtract"},
        {"d":"M0 6h24v9h-24z","op":"intersect","fillRule":"evenodd"},{"d":"M0 8h9v20h-9z","op":"exclude"},
        {"d":"M4 4h4v4h-4z"}]);
    let sweep = json!({"type":"linear","stops":[[0,"#ff0000"],[1,"#0000ff80"]]});
    let written = vector(json!({"parts":parts,"fill":sweep}));
    let doc = format!("<svg>{written}</svg>");
    let doc = roxmltree::Document::parse(&doc).unwrap();
    let masks: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("mask"))
        .collect();
    let paths = |of: &roxmltree::Node| of.children().filter(|n| n.has_tag_name("path")).count();
    assert_eq!(masks.iter().map(paths).collect::<Vec<_>>(), [2, 3]);
    // The second has what the first shows of the third entry.
    let [first, last] = [0, 1].map(|i| masks[i].attribute("id").unwrap());
    let cut = masks[1]
        .children()
        .find(|n| n.has_tag_name("path"))
        .unwrap();
    assert_eq!(cut.attribute("mask"), Some(&*format!("url(#{first})")));
    assert_eq!(cut.attribute("fill-rule"), Some("evenodd"));
    // The fill is seen through that.
    let painted = doc
        .descendants()
        .filter(|n| n.attribute("mask") == Some(&*format!("url(#{last})")));
    let fills: Vec<_> = painted.map(|n| n.attribute("fill").unwrap()).collect();
    assert_eq!(fills.len(), 1, "{written}");
    assert!(fills[0].starts_with("url(#oc-"), "{written}");
}

/// Several files may be in one page, where the first element with an ID is the one that is meant.
#[test]
fn a_mask_is_named_after_what_is_in_it() {
    let cut = |d: &str, op: &str| json!({"parts":[{"d":DISC},{"d":"M12 0h20v20h-20z","op":op},{"d":d,"op":"intersect"}],"fill":"#ff0000"});
    let ids = |markup: &str| {
        let doc = format!("<svg>{markup}</svg>");
        let doc = roxmltree::Document::parse(&doc).unwrap();
        let masks = doc.descendants().filter(|n| n.has_tag_name("mask"));
        let ids = masks.map(|n| n.attribute("id").unwrap().to_owned());
        ids.collect::<Vec<_>>()
    };
    let one = vector(cut("M0 6h24v9h-24z", "subtract"));
    assert_eq!(one, vector(cut("M0 6h24v9h-24z", "subtract")));
    let own = ids(&one);
    assert_eq!(own.len(), 2);
    assert!(own[0] != own[1] && own.iter().all(|id| id.starts_with("oc-mask-")));
    let others = [
        cut("M0 7h24v9h-24z", "subtract"),
        cut("M0 6h24v9h-24z", "exclude"),
    ];
    for other in others {
        let other = ids(&vector(other));
        assert!(
            other.iter().all(|id| !own.contains(id)),
            "{own:?} {other:?}"
        );
    }
    // The same icon twice in a file has its masks once.
    let icon = cut("M0 6h24v9h-24z", "subtract");
    let frame = json!({"id":"f","parentId":null,"kind":"frame","bounds":{"x":0,"y":0,"width":99,"height":48}});
    let both = file(vec![
        frame,
        node("a", Some("f"), &icon),
        node("b", Some("f"), &icon),
    ]);
    assert_eq!(ids(&both), own);
    assert_eq!(
        both.matches(&format!("mask=\"url(#{})\"", own[1])).count(),
        2
    );
}

#[test]
fn a_tapered_stroke_is_the_path_around_it() {
    let stroke = json!({"color":"#17324d80","width":4,"cap":"butt","taper":[1, 0.5]});
    let own = json!({"parts":[{"d":"M2 12h20"}],"stroke":stroke});
    let outline = "<path d=\"M2 14L22 13L22 11L2 10Z\"";
    let written = vector(own.clone());
    assert_eq!(
        written,
        format!("{outline} fill=\"#17324d\" fill-opacity=\"0.501960784\"/>")
    );
    // Over the fill of the same path.
    let mut both = own;
    both["fill"] = json!("#ff0000");
    let written = vector(both);
    let fill = "<path d=\"M2 12h20\" fill=\"#ff0000\"/>";
    assert!(
        written.contains(&format!("{fill}{outline} fill=\"#17324d\"")),
        "{written}"
    );
}

/// A wave of 12 curves.
fn wave() -> String {
    format!("M1.2 12{}", "c0.5-6 1.3-6 1.8 0".repeat(12))
}

/// The painter shares the outline of all of them.
#[test]
fn copies_of_a_tapered_icon_are_as_fine_as_the_first() {
    let stroke = json!({"color":"#17324d","width":1.5,"taper":[1, 0.2]});
    let icon = json!({"parts":[{"d":wave()}],"stroke":stroke});
    let root = json!({"id":"f","parentId":null,"kind":"frame","fill":"transparent","opacity":1,
        "bounds":{"x":0,"y":0,"width":48,"height":48}});
    let copies = (0..500).map(|i| node(&format!("n{i}"), Some("f"), &icon));
    let markup = file(std::iter::once(root).chain(copies).collect());
    let mut paths = markup.split("<path ").skip(1);
    let first = paths.next().unwrap();
    assert_eq!(paths.clone().count(), 499);
    assert!(paths.all(|path| path.split('"').nth(1) == first.split('"').nth(1)));
    // What is another one: a color is not, a width is.
    let mut tapers = Tapers::default();
    let mut outline = |key: &str, value: Value| {
        let mut own = icon.clone();
        own["stroke"][key] = value;
        own["viewBox"] = json!([0, 0, 24, 24]);
        let vector = serde_json::from_value(own).unwrap();
        tapers.of(&vector).unwrap()[0].clone().unwrap()
    };
    let one = outline("color", json!("#ff0000"));
    assert!(Arc::ptr_eq(&one, &outline("color", json!("#00ff00"))));
    assert!(!Arc::ptr_eq(&one, &outline("width", json!(1.6))));
    assert!(!Arc::ptr_eq(&one, &outline("taper", json!([1, 0.3]))));
}

#[test]
fn many_copies_do_not_make_a_file_any_size() {
    // As long as all paths of a frame may be.
    let copies = 2000;
    let d = wave().repeat(2);
    assert!(d.len() * copies < fagent_vector::limits::MAX_FRAME_PATH_BYTES);
    let icon = json!({"viewBox":[0,0,24,24],"parts":[{"d":d}],"stroke":{"color":"#17324d","width":1.5,"taper":[1, 0.2]}});
    let vector = serde_json::from_value(icon).unwrap();
    let mut tapers = Tapers::default();
    let sizes = (0..copies).map(|_| tapers.of(&vector).unwrap()[0].as_deref().unwrap().len());
    let sizes: Vec<usize> = sizes.collect();
    let all: usize = sizes.iter().sum();
    assert!(all < 32 << 20, "{all}");
    assert!(sizes[0] > 3 * sizes[copies - 1]);
}
