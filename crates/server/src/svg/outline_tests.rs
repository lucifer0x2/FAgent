//! Text along a path in SVG files: how it is written, and that a file stays one that an XML reader takes.
//! How it looks is in `web/tests/pictures.mjs`.
use super::scene_to_svg;
use serde_json::{json, Value};
use std::collections::HashMap;

fn text(more: Value) -> String {
    let mut node = json!({"id":"n","parentId":null,"kind":"text","bounds":{"x":0,"y":0,"width":48,"height":48},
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

/// It is no straight text for that.
#[test]
fn a_text_whose_path_has_no_place_is_not_written() {
    let path = json!({"path":"M0 5h20","viewBox":[0, 0, 20, 10],"offset":0,
        "bounds":{"x":0,"y":0,"width":0,"height":0}});
    let look = json!({"lines":[{"text":"a","x":0,"y":20,"width":30}],"fontId":"font",
        "fontSize":16,"fill":"#111111","textPath":path,
        "bounds":{"x":0,"y":0,"width":48,"height":0}});
    assert_eq!(text(look), "");
}

#[test]
fn a_text_along_a_path_names_it() {
    let path = json!({"path":"M0 5q10-10 20 0","viewBox":[0, 0, 20, 10],"offset":3.5,
        "bounds":{"x":0,"y":12,"width":48,"height":12}});
    let line = json!({"text":"a & b","x":0,"y":20,"width":30});
    let look =
        json!({"lines":[line],"fontId":"font","fontSize":16,"fill":"#111111","textPath":path});
    let written = text(look.clone());
    assert!(
        written.starts_with("<defs><path id=\"oc-path-1\" d=\"M0 24Q24 0 48 24\"/></defs><text "),
        "{written}"
    );
    let end = " xml:space=\"preserve\"><textPath href=\"#oc-path-1\" startOffset=\"3.5\">a &amp; b</textPath></text>";
    assert!(written.ends_with(end), "{written}");
    assert!(!written.contains(" x=\""), "{written}");
    // It fades as one.
    let mut faint = look;
    faint["opacity"] = json!(0.5);
    let written = text(faint);
    assert_eq!(written.matches("<path ").count(), 1);
    assert!(written.starts_with("<g opacity=\"0.5\">"), "{written}");
}
