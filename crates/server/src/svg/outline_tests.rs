//! Joined shapes, tapered strokes and text along a path in SVG files: how each is written, and that a
//! file stays one that an XML reader takes. How it looks is in `web/tests/pictures.mjs`.
use super::scene_to_svg;
use serde_json::{json, Value};
use std::collections::HashMap;

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";

fn file(kind: &str, more: Value) -> String {
    let mut node = json!({"id":"n","parentId":null,"kind":kind,"bounds":{"x":0,"y":0,"width":48,"height":48},
        "fill":"transparent","opacity":1});
    node.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let fonts = json!([{"id":"font","family":"Face","weight":400,"style":"normal"}]);
    let scene = json!({"nodes":[node],"fonts":fonts});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    roxmltree::Document::parse(&markup).unwrap();
    let start = markup.find('>').unwrap() + 1;
    markup[start..markup.len() - "</svg>".len()].to_owned()
}

fn vector(own: Value) -> String {
    let mut all = json!({"viewBox":[0,0,24,24]});
    all.as_object_mut()
        .unwrap()
        .extend(own.as_object().unwrap().clone());
    file("vector", json!({"vector":all}))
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

#[test]
fn a_text_along_a_path_names_it() {
    let path = json!({"path":"M0 5q10-10 20 0","viewBox":[0, 0, 20, 10],"offset":3.5,
        "bounds":{"x":0,"y":12,"width":48,"height":12}});
    let line = json!({"text":"a & b","x":0,"y":20,"width":30});
    let look =
        json!({"lines":[line],"fontId":"font","fontSize":16,"fill":"#111111","textPath":path});
    let written = file("text", look.clone());
    assert!(
        written.starts_with("<defs><path id=\"oc-path-1\" d=\"M0 24Q24 0 48 24\"/></defs><text "),
        "{written}"
    );
    let end = " xml:space=\"preserve\"><textPath href=\"#oc-path-1\" startOffset=\"3.5\">a &amp; b</textPath></text>";
    assert!(written.ends_with(end), "{written}");
    assert!(!written.contains(" x=\""), "{written}");
    // Its outline goes the same way, and it fades as one.
    let mut dressed = look;
    dressed["textStroke"] = json!({"paint":"#ff000080","width":2,"align":"center"});
    dressed["opacity"] = json!(0.5);
    let written = file("text", dressed);
    assert_eq!(written.matches("<textPath ").count(), 2);
    assert_eq!(written.matches("<path ").count(), 1);
    assert!(written.starts_with("<g opacity=\"0.5\">"), "{written}");
}
