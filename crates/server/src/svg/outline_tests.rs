//! Joined shapes, tapered strokes and text along a path in SVG files: how each is written, and that a
//! file stays one that an XML reader takes. How it looks is in `web/tests/pictures.mjs`.
use super::{scene_to_svg, Tapers};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";

fn file(nodes: Vec<Value>) -> String {
    let fonts = json!([{"id":"font","family":"Face","weight":400,"style":"normal"}]);
    let scene = json!({"nodes":nodes,"fonts":fonts});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    roxmltree::Document::parse(&markup).unwrap();
    markup
}

/// What is in the file of a node alone.
fn alone(node: Value) -> String {
    let markup = file(vec![node]);
    let start = markup.find('>').unwrap() + 1;
    markup[start..markup.len() - "</svg>".len()].to_owned()
}

fn node(id: &str, parent: Option<&str>, vector: &Value) -> Value {
    let mut all = json!({"viewBox":[0,0,24,24]});
    let own = vector.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(own);
    json!({"id":id,"parentId":parent,"kind":"vector","fill":"transparent","opacity":1,
        "bounds":{"x":0,"y":0,"width":48,"height":48},"vector":all})
}

fn vector(own: Value) -> String {
    alone(node("n", None, &own))
}

fn text(look: &Value) -> String {
    let mut node = json!({"id":"n","parentId":null,"kind":"text","opacity":1,
        "bounds":{"x":0,"y":0,"width":48,"height":48}});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    alone(node)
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
    let more = json!([{"type":"solid","color":"#00ff0080","blendMode":"multiply"}]);
    let shadow = json!([{"y":2,"color":"#000000"}]);
    let own = json!({"parts":parts,"fill":sweep,"extraFills":more,"shadow":shadow});
    let written = vector(own);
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
    // The shadow and both fills are seen through that.
    let painted = doc
        .descendants()
        .filter(|n| n.attribute("mask") == Some(&*format!("url(#{last})")));
    let fills: Vec<_> = painted.map(|n| n.attribute("fill").unwrap()).collect();
    assert_eq!(fills.len(), 3, "{written}");
    assert_eq!((fills[0], fills[2]), ("#000000", "#00ff00"));
    assert!(fills[1].starts_with("url(#oc-"), "{written}");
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
    let frame = json!({"id":"f","parentId":null,"kind":"frame","fill":"transparent",
        "bounds":{"x":0,"y":0,"width":99,"height":48}});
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
    // Over the fill of the same path, and in black in its shadow.
    let mut both = own;
    both["fill"] = json!("#ff0000");
    both["shadow"] = json!([{"y":2,"color":"#000000"}]);
    let written = vector(both);
    let fill = "<path d=\"M2 12h20\" fill=\"#ff0000\"/>";
    assert!(
        written.contains(&format!("{fill}{outline} fill=\"#17324d\"")),
        "{written}"
    );
    assert!(
        written.contains(&format!("{outline} fill=\"#000\"/>")),
        "{written}"
    );
}

/// It is no straight text for that.
#[test]
fn a_text_whose_path_has_no_place_is_not_written() {
    let path = json!({"path":"M0 5h20","viewBox":[0, 0, 20, 10],"offset":0,
        "bounds":{"x":0,"y":0,"width":0,"height":0}});
    let look = json!({"lines":[{"text":"a","x":0,"y":20,"width":30}],"fontId":"font",
        "fontSize":16,"fill":"#111111","textPath":path,
        "bounds":{"x":0,"y":0,"width":48,"height":0}});
    let mut dressed = look.clone();
    dressed["fill"] = json!({"type":"linear","stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    dressed["textStroke"] = json!({"paint":"#ff0000","width":2,"align":"outside"});
    for look in [look, dressed] {
        assert_eq!(text(&look), "");
    }
}

/// Masks and paints end somewhere: beyond every letter, which the space after it pushes off the path.
#[test]
fn what_is_around_a_spaced_text_on_a_path_reaches_as_far() {
    let left = |space: f64| {
        let path =
            json!({"path":"M0 20h48","offset":0,"bounds":{"x":0,"y":20,"width":48,"height":0}});
        let line = json!({"text":"a","x":0,"y":20,"width":30});
        let look = json!({"lines":[line],"fontId":"font","fontSize":16,"fill":"#11111180",
            "letterSpacing":space,"textPath":path,
            "textStroke":{"paint":"#ff0000","width":2,"align":"outside"}});
        let doc = format!("<svg>{}</svg>", text(&look));
        let doc = roxmltree::Document::parse(&doc).unwrap();
        let mask = doc.descendants().find(|n| n.has_tag_name("mask")).unwrap();
        mask.attribute("x").unwrap().parse::<f64>().unwrap()
    };
    assert_eq!(left(0.0) - left(100.0), 50.0);
    assert_eq!(left(0.0) - left(-60.0), 30.0);
}

#[test]
fn a_text_along_a_path_names_it() {
    let path = json!({"path":"M0 5q10-10 20 0","viewBox":[0, 0, 20, 10],"offset":3.5,
        "bounds":{"x":0,"y":12,"width":48,"height":12}});
    let line = json!({"text":"a & b","x":0,"y":20,"width":30});
    let look =
        json!({"lines":[line],"fontId":"font","fontSize":16,"fill":"#111111","textPath":path});
    let written = text(&look);
    let start =
        "<defs><path id=\"oc-path-be0a5f2ffa972cad\" d=\"M0 24Q24 0 48 24\"></path></defs><text ";
    assert!(written.starts_with(start), "{written}");
    let end = " xml:space=\"preserve\"><textPath href=\"#oc-path-be0a5f2ffa972cad\" startOffset=\"3.5\">a &amp; b</textPath></text>";
    assert!(written.ends_with(end), "{written}");
    assert!(!written.contains(" x=\""), "{written}");
    // Its outline goes the same way, and it fades as one.
    let mut dressed = look;
    dressed["textStroke"] = json!({"paint":"#ff000080","width":2,"align":"center"});
    dressed["opacity"] = json!(0.5);
    let written = text(&dressed);
    assert_eq!(written.matches("<textPath ").count(), 2);
    assert_eq!(written.matches("<path ").count(), 1);
    assert!(written.starts_with("<g opacity=\"0.5\">"), "{written}");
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
