//! Node opacity of leaf text: one `<g opacity>` when the node's own elements overlap
//! (decoration, lines whose ink meets), per-element opacity otherwise.
use super::scene_to_svg;
use serde_json::{json, Value};
use std::collections::HashMap;

fn text(extra: Value) -> String {
    let mut text = json!({"id":"t","parentId":"f","kind":"text","bounds":{"x":10,"y":10,"width":200,"height":100},"fontId":null,"fontSize":40,"fill":"#000000","opacity":0.5,
        "lines":[{"text":"HHHH","x":0,"y":40,"width":110,"inkBounds":{"x":2,"y":-29,"width":106,"height":29}}]});
    text.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let scene = json!({"nodes":[
        {"id":"f","parentId":null,"kind":"frame","bounds":{"x":0,"y":0,"width":220,"height":120},"fill":"#ffffff"},
        text,
    ]});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    roxmltree::Document::parse(&markup).unwrap();
    markup
}

/// The markup after the frame's own `<rect>`, i.e. the text node's elements.
fn body(markup: &str) -> &str {
    let start = markup.find("fill=\"#ffffff\"/>").unwrap() + "fill=\"#ffffff\"/>".len();
    &markup[start..markup.len() - "</svg>".len()]
}

#[test]
fn decorated_translucent_text_composites_glyphs_and_decoration_once() {
    let markup = text(json!({"decoration":{"line":"line-through","offset":-12,"thickness":3}}));
    let own = body(&markup);
    assert!(own.starts_with("<g opacity=\"0.5\"><text "), "{own}");
    assert!(own.ends_with("/></g>"), "{own}");
    let inner = &own["<g opacity=\"0.5\">".len()..];
    assert!(
        !inner.contains(" opacity="),
        "no per-element opacity: {own}"
    );
    assert!(own.contains("<rect x=\"10\" y=\"38\" width=\"110\" height=\"3\" fill=\"#000000\"/>"));
    // A translucent colour still paints glyph and decoration separately, as CSS does.
    let markup = text(
        json!({"fill":"#00000080","decoration":{"line":"underline","offset":4,"thickness":2}}),
    );
    assert_eq!(body(&markup).matches("fill-opacity=\"0.502\"").count(), 2);
}

#[test]
fn undecorated_single_line_and_separate_lines_keep_per_element_opacity() {
    let single = text(json!({}));
    assert!(!single.contains("<g"), "{single}");
    assert!(body(&single).starts_with("<text x=\"10\" y=\"50\" font-family=\"sans-serif\" font-size=\"40\" letter-spacing=\"0\" style=\"white-space:pre;font-kerning:normal\" fill=\"#000000\" opacity=\"0.5\" xml:space=\"preserve\">HHHH</text>"), "{single}");
    // Negative tracking stays one `<text>`, whose own opacity composites its glyphs once.
    assert!(!text(json!({"letterSpacing":-20})).contains("<g"));
    let ink = json!({"x":0,"y":-29,"width":100,"height":38});
    let line = |y: f64| json!({"text":"gjpq","x":0,"y":y,"width":100,"inkBounds":ink});
    let apart = text(json!({"lines":[line(40.0), line(90.0)]}));
    assert!(!apart.contains("<g") && apart.matches(" opacity=\"0.5\"").count() == 2);
    // Descenders of line one (to y 49) reach the ascent of line two (from y 46).
    assert!(text(json!({"lines":[line(40.0), line(75.0)]})).contains("<g opacity=\"0.5\">"));
    let bare = json!([{"text":"a","x":0,"y":40,"width":10},{"text":"b","x":0,"y":90,"width":10}]);
    assert!(text(json!({ "lines": bare })).contains("<g opacity=\"0.5\">"));
}

#[test]
fn features_and_axes_are_css_of_the_text() {
    let markup = text(
        json!({"opacity":1,"fontFeatures":{"liga":0,"tnum":1},"fontVariations":{"wdth":85.5}}),
    );
    let document = roxmltree::Document::parse(&markup).unwrap();
    let style = |markup: &roxmltree::Document| {
        let text = markup.descendants().find(|n| n.has_tag_name("text"));
        text.unwrap().attribute("style").unwrap().to_owned()
    };
    assert_eq!(
        style(&document),
        "white-space:pre;font-kerning:normal;font-feature-settings:'liga' 0,'tnum' 1;font-variation-settings:'wdth' 85.5"
    );
    // A tag is any four characters: none of them ends the string, the attribute or the element.
    let markup = text(json!({"fontFeatures":{"'\"<\\":1}}));
    let document = roxmltree::Document::parse(&markup).unwrap();
    assert!(style(&document).ends_with(";font-feature-settings:'\\'\"<\\\\' 1"));
}

fn decorated(look: Value, more: Value) -> String {
    let mut d = json!({"line":"underline","offset":4,"thickness":2});
    let fields = d.as_object_mut().unwrap();
    fields.extend(look.as_object().unwrap().clone());
    let mut all = json!({"opacity":1,"decoration":d});
    let fields = all.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    let markup = text(all);
    body(&markup).to_owned()
}

#[test]
fn each_style_is_a_few_elements() {
    let plain = json!({});
    let double = decorated(json!({"style":"double"}), plain.clone());
    assert!(
        double.contains("<rect x=\"10\" y=\"54\" width=\"110\" height=\"2\" fill=\"#000000\"/>")
    );
    assert!(
        double.contains("<rect x=\"10\" y=\"57\" width=\"110\" height=\"2\" fill=\"#000000\"/>")
    );
    let dashed = decorated(json!({"style":"dashed"}), plain.clone());
    assert!(
        dashed.contains("<path d=\"M10 54h6v2h-6zM20.4 54h6v2h-6zM"),
        "{dashed}"
    );
    assert!(
        dashed.ends_with("M114 54h6v2h-6z\" fill=\"#000000\"/>"),
        "{dashed}"
    );
    // Two half circles each.
    let dotted = decorated(json!({"style":"dotted","thickness":4}), plain.clone());
    assert!(
        dotted.contains("<path d=\"M10 56A2 2 0 0 1 14 56V56A2 2 0 0 1 10 56zM"),
        "{dotted}"
    );
    let wavy = decorated(json!({"style":"wavy"}), plain);
    assert!(
        wavy.contains("<path d=\"M10 57.5C15.5 65 15.5 50 21 57.5C26.5 65 "),
        "{wavy}"
    );
    assert!(
        wavy.ends_with("fill=\"none\" stroke=\"#000000\" stroke-width=\"2\"/>"),
        "{wavy}"
    );
}

#[test]
fn a_decoration_leaves_room_for_ink() {
    let lines = json!([{"text":"HgH","x":0,"y":40,"width":110,"gaps":[[40,60]]}]);
    let solid = decorated(json!({}), json!({ "lines": lines }));
    assert!(
        solid.contains("<rect x=\"10\" y=\"54\" width=\"40\" height=\"2\""),
        "{solid}"
    );
    assert!(
        solid.contains("<rect x=\"70\" y=\"54\" width=\"50\" height=\"2\""),
        "{solid}"
    );
    let wavy = decorated(json!({"style":"wavy"}), json!({ "lines": lines }));
    assert_eq!(wavy.matches("<path").count(), 1);
    assert_eq!(wavy.matches('M').count(), 2, "{wavy}");
}

/// In CSS an underline is behind the text and a strike-through over it, which shows in another color.
#[test]
fn a_color_of_its_own_shows_the_order() {
    let red = json!({"color":"#ff000080"});
    let under = decorated(red.clone(), json!({}));
    let rect = "<rect x=\"10\" y=\"54\" width=\"110\" height=\"2\" fill=\"#ff0000\" fill-opacity=\"0.502\"/><text";
    assert!(under.starts_with(rect), "{under}");
    let mut through = red;
    through["line"] = json!("line-through");
    let through = decorated(through, json!({}));
    assert!(
        through.starts_with("<text") && through.contains("</text><rect"),
        "{through}"
    );
    // Of the text's own opacity it has its part once.
    let faint = decorated(
        json!({"color":"#f00","style":"wavy"}),
        json!({"opacity":0.5}),
    );
    assert!(faint.starts_with("<g opacity=\"0.5\"><path"), "{faint}");
}
