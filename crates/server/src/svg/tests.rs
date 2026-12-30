//! `scene_to_svg` on a fixture scene, parsed back with roxmltree; no browser.
use super::{scene_to_svg, Image};
use serde_json::{json, Value};
use std::collections::HashMap;

fn node(id: &str, parent: Option<&str>, kind: &str, b: [f64; 4], extra: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":kind,"bounds":{"x":b[0],"y":b[1],"width":b[2],"height":b[3]},"lines":[],"fontId":null,"fontSize":16,"lineHeight":24,"fill":"transparent","assetId":null,"fit":"contain","opacity":1,"clip":false,"radius":0,"crop":null});
    node.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    node
}

/// Frame fill, a clipping faded group with an 8-digit hex fill and a rounded rect inside, text
/// with two lines and a cropped rounded `cover` image.
fn scene() -> Value {
    json!({"provenance":{"viewport":{"width":120,"height":80}},"fonts":[{"id":"f1","family":"Noto Sans","weight":600,"style":"italic"}],"assets":[],"nodes":[
        node("frame", None, "frame", [0.0, 0.0, 120.0, 80.0], json!({"fill":"#ffffff"})),
        node("group", Some("frame"), "group", [10.0, 10.0, 60.0, 40.0], json!({"fill":"#11223380","clip":true,"radius":8,"opacity":0.5})),
        node("rect", Some("group"), "rectangle", [12.0, 12.0, 30.0, 20.0], json!({"fill":"#EF4444","radius":6,"opacity":0.8})),
        node("text", Some("frame"), "text", [70.25, 10.0, 40.0, 40.0], json!({"fontId":"f1","fontSize":12,"fill":"#182230","lines":[{"text":"a<b & \"c\"","x":0,"y":14,"width":30},{"text":" two","x":1.5,"y":30.125,"width":20}]})),
        node("image", Some("frame"), "image", [10.0, 55.0, 40.0, 20.0], json!({"assetId":"a1","fit":"cover","radius":4,"crop":{"x":0.25,"y":0,"width":0.5,"height":1}})),
    ]})
}

fn images() -> HashMap<String, Image> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 200, 0, 0, 0, 100]);
    HashMap::from([("a1".into(), Image::new("image/png", png).unwrap())])
}

fn svg(id_attribute: bool) -> String {
    scene_to_svg(&scene(), &images(), id_attribute)
        .unwrap()
        .markup
}

fn named<'a>(doc: &'a roxmltree::Document, tag: &str) -> Vec<roxmltree::Node<'a, 'a>> {
    doc.descendants()
        .filter(|n| n.tag_name().name() == tag)
        .collect()
}

fn in_clip_path(node: &roxmltree::Node) -> bool {
    node.ancestors().any(|a| a.tag_name().name() == "clipPath")
}

#[test]
fn root_and_element_counts_follow_the_scene() {
    let markup = svg(false);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let root = doc.root_element();
    assert_eq!(
        root.tag_name().namespace(),
        Some("http://www.w3.org/2000/svg")
    );
    assert_eq!(root.attribute("width"), Some("120"));
    assert_eq!(root.attribute("height"), Some("80"));
    assert_eq!(root.attribute("viewBox"), Some("0 0 120 80"));
    let painted: Vec<_> = named(&doc, "rect")
        .into_iter()
        .filter(|n| !in_clip_path(n))
        .collect();
    assert_eq!(painted.len(), 3, "frame, group and rect have fills");
    assert_eq!(named(&doc, "text").len(), 2);
    assert_eq!(named(&doc, "image").len(), 1);
    assert_eq!(
        named(&doc, "clipPath").len(),
        2,
        "group clip + image radius"
    );
    // The rect inside the clipping group is drawn under that group's clip.
    let rect = painted
        .iter()
        .find(|n| n.attribute("rx") == Some("6"))
        .unwrap();
    assert!(rect.ancestors().any(|a| a.attribute("clip-path").is_some()));
    assert_eq!(rect.attribute("opacity"), Some("0.8"));
    let group_opacity = rect
        .ancestors()
        .find_map(|a| a.attribute("opacity").filter(|_| a.has_tag_name("g")));
    assert_eq!(group_opacity, Some("0.5"), "the group composites once");
}

#[test]
fn text_lines_sit_at_bounds_plus_line_and_round_trip() {
    let markup = svg(false);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let texts = named(&doc, "text");
    let at = |n: &roxmltree::Node, key| n.attribute(key).unwrap().parse::<f64>().unwrap();
    assert!((at(&texts[0], "x") - 70.25).abs() < 0.001);
    assert!((at(&texts[0], "y") - 24.0).abs() < 0.001);
    assert!((at(&texts[1], "x") - 71.75).abs() < 0.001);
    assert!((at(&texts[1], "y") - 40.125).abs() < 0.001);
    assert_eq!(texts[0].text(), Some("a<b & \"c\""));
    assert_eq!(texts[1].text(), Some(" two"));
    assert_eq!(texts[0].attribute("font-family"), Some("'Noto Sans'"));
    assert_eq!(texts[0].attribute("font-weight"), Some("600"));
    assert_eq!(texts[0].attribute("font-style"), Some("italic"));
    assert_eq!(texts[0].attribute("font-size"), Some("12"));
}

#[test]
fn eight_digit_hex_splits_into_fill_opacity() {
    let markup = svg(false);
    assert!(
        markup.contains("fill=\"#112233\" fill-opacity=\"0.502\""),
        "{markup}"
    );
    assert!(markup.contains("fill=\"#ef4444\""), "{markup}");
    let long_hex = markup.match_indices('#').any(|(i, _)| {
        let rest = &markup.as_bytes()[i + 1..];
        rest.len() > 8 && rest[..8].iter().all(u8::is_ascii_hexdigit)
    });
    assert!(!long_hex, "{markup}");
}

#[test]
fn cropped_image_uses_a_viewbox_of_natural_pixels() {
    let markup = svg(false);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let image = &named(&doc, "image")[0];
    let viewport = image.parent_element().unwrap();
    assert_eq!(viewport.attribute("viewBox"), Some("50 0 100 100"));
    assert_eq!(
        viewport.attribute("preserveAspectRatio"),
        Some("xMidYMid slice")
    );
    assert_eq!(image.attribute("width"), Some("200"));
    assert!(image
        .attribute("href")
        .unwrap()
        .starts_with("data:image/png;base64,"));
}

#[test]
fn id_attribute_marks_each_node_once() {
    let ids = |markup: &str| -> Vec<String> {
        let doc = roxmltree::Document::parse(markup).unwrap();
        doc.descendants()
            .filter_map(|n| n.attribute("id"))
            .filter(|id| !id.starts_with("oc-clip-"))
            .map(str::to_owned)
            .collect()
    };
    assert!(ids(&svg(false)).is_empty());
    let mut marked = ids(&svg(true));
    marked.sort();
    assert_eq!(marked, ["frame", "group", "image", "rect", "text"]);
}

#[test]
fn small_icon_stays_small_and_flags_text() {
    let icon = json!({"fonts":[{"id":"f1","family":"Noto Sans","weight":400,"style":"normal"}],"nodes":[
        node("icon", None, "frame", [0.0, 0.0, 24.0, 24.0], json!({"fill":"#2563eb","radius":6})),
        node("glyph", Some("icon"), "text", [4.0, 2.0, 16.0, 20.0], json!({"fontId":"f1","fontSize":14,"fill":"#ffffff","lines":[{"text":"A","x":3,"y":15,"width":9}]})),
    ]});
    let svg = scene_to_svg(&icon, &HashMap::new(), false).unwrap();
    assert!(
        svg.markup.len() <= 600,
        "{} bytes: {}",
        svg.markup.len(),
        svg.markup
    );
    assert!(svg.has_text);
    roxmltree::Document::parse(&svg.markup).unwrap();
    let shapes = scene_to_svg(
        &json!({"nodes":[scene()["nodes"][0].clone()]}),
        &HashMap::new(),
        false,
    )
    .unwrap();
    assert!(!shapes.has_text);
}

#[test]
fn missing_image_bytes_fail_instead_of_a_partial_svg() {
    let error = scene_to_svg(&scene(), &HashMap::new(), false)
        .err()
        .unwrap();
    assert_eq!(error.0.code, "RESOURCE_NOT_READY");
}

#[test]
fn xml_invalid_control_characters_are_dropped() {
    let mut scene = scene();
    scene["nodes"][3]["lines"][0]["text"] = json!("ctrl:\u{1}\u{8}\u{1b}\u{fffe}\tok\u{7f}");
    let markup = scene_to_svg(&scene, &images(), false).unwrap().markup;
    let doc = roxmltree::Document::parse(&markup).unwrap();
    assert_eq!(named(&doc, "text")[0].text(), Some("ctrl:\tok\u{7f}"));
}

#[test]
fn xml_invalid_characters_are_dropped_from_font_family() {
    let mut scene = scene();
    scene["fonts"][0]["family"] = json!("Fam\u{1}ily\u{1b}\u{ffff}");
    let markup = scene_to_svg(&scene, &images(), false).unwrap().markup;
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let family = named(&doc, "text")[0].attribute("font-family");
    assert_eq!(family, Some("'Family'"));
}

#[test]
fn hidden_subtrees_write_no_markup() {
    let scene = json!({"provenance":{"viewport":{"width":40,"height":20}},"fonts":[],"assets":[],"nodes":[
        node("frame", None, "frame", [0.0, 0.0, 40.0, 20.0], json!({"fill":"#ffffff"})),
        node("ghost", Some("frame"), "frame", [0.0, 0.0, 0.0, 0.0], json!({"fill":"#ff0000","hidden":true})),
        node("ghost-child", Some("ghost"), "rectangle", [0.0, 0.0, 0.0, 0.0], json!({"fill":"#00ff00","hidden":true})),
        node("shown", Some("frame"), "rectangle", [10.0, 0.0, 10.0, 10.0], json!({"fill":"#0000ff"})),
    ]});
    let markup = scene_to_svg(&scene, &HashMap::new(), true).unwrap().markup;
    assert!(markup.contains("id=\"shown\""));
    assert!(!markup.contains("ghost"), "{markup}");
    assert!(!markup.contains("#ff0000") && !markup.contains("#00ff00"));
}

#[test]
fn every_fill_is_a_shape_and_opacity_takes_them_as_one() {
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let look = json!({"fill":"#ffffff","extraFills":[fade,"#00000033"],"opacity":0.5,"radius":4});
    let scene = json!({"provenance":{"viewport":{"width":40,"height":40}},"fonts":[],"assets":[],
        "nodes":[node("a", None, "rectangle", [0.0, 0.0, 40.0, 40.0], look)]});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let fills: Vec<_> = named(&doc, "rect")
        .iter()
        .map(|rect| rect.attribute("fill").unwrap().to_owned())
        .collect();
    let gradient = named(&doc, "linearGradient")[0].attribute("id").unwrap();
    let gradient = format!("url(#{gradient})");
    assert_eq!(fills, ["#ffffff", gradient.as_str(), "#000000"]);
    let group = named(&doc, "rect")[0].parent().unwrap();
    assert_eq!(group.attribute("opacity"), Some("0.5"));
    assert!(named(&doc, "rect")
        .iter()
        .all(|r| r.attribute("opacity").is_none()));
}

/// The markup of a 40 × 20 box at (10, 5) with `paint`.
fn painted(paint: Value, more: Value) -> String {
    let mut look = json!({"extraFills":[paint],"radius":4});
    look.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let scene = json!({"provenance":{"viewport":{"width":60,"height":30}},"fonts":[],"assets":[],
        "nodes":[node("a", None, "rectangle", [10.0, 5.0, 40.0, 20.0], look)]});
    scene_to_svg(&scene, &images(), false).unwrap().markup
}

/// The element that `fill` of the only box refers to.
fn server<'a>(doc: &'a roxmltree::Document) -> roxmltree::Node<'a, 'a> {
    let rect = named(doc, "rect")[0];
    assert_eq!(rect.attribute("rx"), Some("4"));
    let id = rect.attribute("fill").unwrap();
    let id = id.strip_prefix("url(#").and_then(|id| id.strip_suffix(")"));
    let found = doc.descendants().find(|n| n.attribute("id") == id);
    found.expect("the paint is defined")
}

fn two() -> Value {
    json!([[0, "#ff0000"], [1, "#0000ff80"]])
}

#[test]
fn gradients_that_svg_has_are_its_own() {
    let markup = painted(
        json!({"type":"linear","from":[0,0.5],"to":[0.5,1],"stops":two()}),
        json!({"opacity":0.5}),
    );
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let line = server(&doc);
    let ends = ["x1", "y1", "x2", "y2"].map(|key| line.attribute(key).unwrap());
    assert_eq!(ends, ["10", "15", "30", "25"]);
    // One fill needs no group for its opacity.
    assert_eq!(named(&doc, "rect")[0].attribute("opacity"), Some("0.5"));
    let markup = painted(
        json!({"type":"radial","radius":[30,10],"angle":-30,"stops":two()}),
        json!({}),
    );
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let ring = server(&doc);
    assert_eq!(ring.tag_name().name(), "radialGradient");
    assert_eq!(
        ring.attribute("gradientTransform"),
        Some("translate(30 15) rotate(-30) scale(3 1)")
    );
}

#[test]
fn a_diamond_is_two_mirrored_gradients_in_a_pattern() {
    let markup = painted(
        json!({"type":"diamond","angle":10,"stops":two()}),
        json!({}),
    );
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let pattern = server(&doc);
    let cell = ["x", "y", "width", "height"].map(|key| pattern.attribute(key).unwrap());
    assert_eq!(cell, ["10", "5", "40", "20"]);
    assert_eq!(pattern.attribute("viewBox"), Some("10 5 40 20"));
    let lines = named(&doc, "linearGradient");
    assert_eq!(lines.len(), 2);
    for line in lines {
        assert_eq!(
            line.attribute("gradientTransform"),
            Some("translate(30 15) rotate(10) scale(40 20)")
        );
        let stops: Vec<_> = line.children().filter(|n| n.is_element()).collect();
        let [first, last] = [stops[0], *stops.last().unwrap()];
        assert_eq!(first.attribute("stop-color"), last.attribute("stop-color"));
        let middle = stops.iter().find(|n| n.attribute("offset") == Some("0.5"));
        assert_eq!(middle.unwrap().attribute("stop-color"), Some("#ff0000"));
    }
    let parts = named(&doc, "path");
    assert!(parts
        .iter()
        .all(|p| p.attribute("shape-rendering") == Some("crispEdges")));
}

#[test]
fn a_conic_gradient_is_wedges_that_end_at_its_stops() {
    let stops = json!([
        [0, "#ff0000"],
        [0.3, "#ff0000"],
        [0.3, "#00ff00"],
        [1, "#00ff00"]
    ]);
    let markup = painted(json!({"type":"conic","stops":stops}), json!({}));
    let doc = roxmltree::Document::parse(&markup).unwrap();
    assert_eq!(server(&doc).tag_name().name(), "pattern");
    let wedges = named(&doc, "path");
    assert_eq!(wedges.len(), 65, "one is cut at 0.3");
    let red = wedges
        .iter()
        .filter(|w| w.attribute("fill") == Some("#ff0000"));
    // 19 whole ones of 1/64 up to 0.297, and the rest of the 20th.
    assert_eq!(red.count(), 20);
    let green = wedges
        .iter()
        .filter(|w| w.attribute("fill") == Some("#00ff00"));
    assert_eq!(green.count(), 45);
}

#[test]
fn image_paints_are_patterns_of_the_original_file() {
    let image = |more: Value| {
        let mut paint = json!({"type":"image","assetId":"a1"});
        paint
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        painted(paint, json!({}))
    };
    let markup = image(json!({"fit":"tile","scale":0.05}));
    let doc = roxmltree::Document::parse(&markup).unwrap();
    // 200 × 100 pixels.
    let of = |node: roxmltree::Node, keys: [&str; 4]| {
        keys.map(|key| node.attribute(key).unwrap().to_owned())
    };
    let place = ["x", "y", "width", "height"];
    assert_eq!(of(server(&doc), place), ["10", "5", "10", "5"]);
    assert_eq!(of(named(&doc, "image")[0], place), ["10", "5", "10", "5"]);
    let href = named(&doc, "image")[0].attribute("href").unwrap();
    assert!(href.starts_with("data:image/png;base64,"));

    let markup = image(json!({"fit":"contain"}));
    let doc = roxmltree::Document::parse(&markup).unwrap();
    assert_eq!(of(server(&doc), place), ["10", "5", "40", "20"]);
    let fit = named(&doc, "image")[0].attribute("preserveAspectRatio");
    assert_eq!(fit, Some("xMidYMid meet"));

    let markup = image(json!({"crop":{"x":0.5,"y":0,"width":0.5,"height":1}}));
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let part = server(&doc).first_element_child().unwrap();
    assert_eq!(part.attribute("viewBox"), Some("100 0 100 100"));
    assert_eq!(
        part.attribute("preserveAspectRatio"),
        Some("xMidYMid slice")
    );

    let scene = json!({"provenance":{"viewport":{"width":60,"height":30}},"fonts":[],"assets":[],
        "nodes":[node("a", None, "rectangle", [0.0, 0.0, 9.0, 9.0],
            json!({"extraFills":[{"type":"image","assetId":"gone"}]}))]});
    let error = scene_to_svg(&scene, &images(), false).err().unwrap();
    assert_eq!(error.0.code, "RESOURCE_NOT_READY");
}

/// The file keeps the image as it was imported: what is done to it is a filter with the painters' numbers.
#[test]
fn an_adjusted_image_has_a_filter_wherever_it_is() {
    let adjust = json!({"exposure":-1,"saturation":-1});
    let image = json!({"assetId":"a1","fit":"cover","adjust":adjust,"radius":4});
    let crop = json!({"x":0,"y":0,"width":0.5,"height":1});
    let paint = |more: Value| {
        let mut paint = json!({"type":"image","assetId":"a1","adjust":adjust});
        let more = more.as_object().unwrap().clone();
        paint.as_object_mut().unwrap().extend(more);
        painted(paint, json!({}))
    };
    let scene = json!({"provenance":{"viewport":{"width":60,"height":30}},"fonts":[],"assets":[],
        "nodes":[node("a", None, "image", [0.0, 0.0, 9.0, 9.0], image)]});
    for markup in [
        scene_to_svg(&scene, &images(), false).unwrap().markup,
        paint(json!({})),
        paint(json!({"fit":"tile"})),
        paint(json!({"crop":crop})),
    ] {
        let doc = roxmltree::Document::parse(&markup).unwrap();
        let images = named(&doc, "image");
        assert_eq!(images.len(), 1);
        let id = named(&doc, "filter")[0].attribute("id").unwrap();
        assert_eq!(images[0].attribute("filter"), Some(&*format!("url(#{id})")));
        for channel in ["feFuncR", "feFuncG", "feFuncB"] {
            let table = named(&doc, channel)[0].attribute("tableValues").unwrap();
            let table: Vec<f64> = table.split(' ').map(|v| v.parse().unwrap()).collect();
            // Half as bright, and half a step of 255 more.
            assert_eq!((table.len(), table[0], table[32]), (33, 0.00196, 0.50196));
        }
        let matrix = named(&doc, "feColorMatrix")[0].attribute("values").unwrap();
        let gray = "0.2126 0.7152 0.0722 0 0";
        assert_eq!(matrix, format!("{gray} {gray} {gray} 0 0 0 1 0"));
    }
    assert!(!painted(json!({"type":"image","assetId":"a1"}), json!({})).contains("filter"));
}

/// As in the renderer: what an image covers does not show through it when both fade.
#[test]
fn a_faded_image_is_one_with_the_fills_under_it() {
    let sweep = json!({"type":"conic","stops":two()});
    let look = json!({"assetId":"a1","fit":"cover","extraFills":[sweep],"opacity":0.5});
    let scene = json!({"provenance":{"viewport":{"width":60,"height":30}},"fonts":[],"assets":[],
        "nodes":[node("a", None, "image", [0.0, 0.0, 9.0, 9.0], look)]});
    let markup = scene_to_svg(&scene, &images(), false).unwrap().markup;
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let faded = doc.descendants().filter(|n| n.has_attribute("opacity"));
    let faded: Vec<_> = faded.collect();
    assert_eq!(faded.len(), 1, "{markup}");
    let inside = |tag: &str| faded[0].descendants().any(|n| n.has_tag_name(tag));
    assert!(inside("image") && inside("pattern"), "{markup}");
}

/// A color has its opacity in its alpha; the pixels of an image need a group.
#[test]
fn an_image_paint_fades_in_its_pattern() {
    for fit in ["cover", "tile"] {
        let markup = painted(
            json!({"type":"image","assetId":"a1","fit":fit,"opacity":0.25}),
            json!({}),
        );
        let doc = roxmltree::Document::parse(&markup).unwrap();
        let image = named(&doc, "image")[0];
        assert_eq!(image.parent().unwrap().attribute("opacity"), Some("0.25"));
        assert_eq!(server(&doc).tag_name().name(), "pattern");
    }
}

#[test]
fn smoothed_corners_are_a_path_for_fills_clips_and_images() {
    let corners = |more: Value| {
        let mut look = json!({"radius":24,"cornerSmoothing":0.6,"fill":"#2456d6"});
        look.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        look
    };
    let at = [10.0, 20.0, 100.0, 90.0];
    let scene = json!({"provenance":{"viewport":{"width":120,"height":120}},"fonts":[],"assets":[],
    "nodes":[
        node("frame", None, "frame", [0.0, 0.0, 120.0, 120.0], json!({"fill":"#ffffff"})),
        node("card", Some("frame"), "frame", at, corners(json!({"clip":true}))),
        node("child", Some("card"), "rectangle", [0.0, 0.0, 120.0, 120.0], json!({"fill":"#00a35c"})),
        node("pill", Some("frame"), "rectangle", [10.0, 0.0, 100.0, 48.0], corners(json!({}))),
    ]});
    let markup = scene_to_svg(&scene, &HashMap::new(), false).unwrap().markup;
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let paths = named(&doc, "path");
    // The fill and the clip of the card; a pill keeps its half circles and is a rectangle.
    let [fill, clip] = &paths[..] else {
        panic!("{markup}");
    };
    assert_eq!(fill.attribute("fill"), Some("#2456d6"));
    assert_eq!(clip.parent().unwrap().tag_name().name(), "clipPath");
    let d = fill.attribute("d").unwrap();
    assert_eq!(clip.attribute("d"), Some(d));
    assert!(named(&doc, "rect")
        .iter()
        .any(|r| r.attribute("rx") == Some("24")));
    // The corner of Figma's own export for 24 at 60 %, moved to (10, 20), and to three digits.
    let start = "M48.4 20L71.6 20C85.041 20 91.762 20 96.896 22.616C101.412 24.917 105.083 28.588 107.384 33.104";
    assert!(d.starts_with(start), "{d}");
    let end = "C10 44.959 10 38.238 12.616 33.104C14.917 28.588 18.588 24.917 23.104 22.616C28.238 20 34.959 20 48.4 20Z";
    assert!(d.ends_with(end), "{d}");

    let photo = node(
        "photo",
        None,
        "image",
        at,
        corners(json!({"assetId":"a1","fit":"cover"})),
    );
    let scene = json!({"provenance":{"viewport":{"width":120,"height":120}},"fonts":[],"assets":[],"nodes":[photo]});
    let markup = scene_to_svg(&scene, &images(), false).unwrap().markup;
    assert_eq!(
        markup.matches(d).count(),
        2,
        "its fill and its clip: {markup}"
    );
}

/// A layer blur is one filter around everything in the node; the picture's edge does not cut it.
#[test]
fn a_blurred_layer_is_a_group_with_a_filter() {
    let blurred = |radius: f64, opacity: f64| {
        let effects = json!([{"type":"backdrop-blur","radius":9},{"type":"blur","radius":radius}]);
        let look = json!({"fill":"#ffffff","effects":effects,"opacity":opacity});
        let vector = json!({"viewBox":[0,0,24,24],"fill":"#123456","parts":[{"d":"M0 0h24v24z"}]});
        let scene = json!({"provenance":{"viewport":{"width":120,"height":80}},"fonts":[],
        "assets":[],"nodes":[
            node("frame", None, "frame", [0.0, 0.0, 120.0, 80.0], json!({"fill":"#3d6bd9"})),
            node("card", Some("frame"), "frame", [10.0, 10.0, 60.0, 40.0], look),
            node("dot", Some("card"), "rectangle", [12.0, 12.0, 9.0, 9.0], json!({"fill":"#ff0000"})),
            node("icon", Some("frame"), "vector", [80.0, 10.0, 24.0, 24.0], json!({"vector":vector,
                "effects":[{"type":"blur","radius":radius}]})),
        ]});
        scene_to_svg(&scene, &HashMap::new(), true).unwrap().markup
    };
    let markup = blurred(2.5, 0.5);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let filters = named(&doc, "filter");
    // Both nodes have the same one.
    assert_eq!(filters.len(), 1);
    let area = ["x", "y", "width", "height"].map(|side| filters[0].attribute(side).unwrap());
    assert_eq!(
        area,
        ["-8.5", "-8.5", "137", "97"],
        "3 deviations around the picture"
    );
    let blur = filters[0].first_element_child().unwrap();
    assert_eq!(blur.attribute("stdDeviation"), Some("2.5"));
    let find = |id: &str| {
        doc.descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap()
    };
    let named = format!("url(#{})", filters[0].attribute("id").unwrap());
    for (id, opacity, shapes) in [("card", Some("0.5"), 2), ("icon", None, 1)] {
        let group = find(id)
            .children()
            .find(|n| n.has_attribute("filter"))
            .unwrap();
        assert_eq!(group.attribute("filter"), Some(&*named), "{id}");
        assert_eq!(
            group.attribute("opacity"),
            opacity,
            "{id}: the filter comes first"
        );
        let shape = |n: &roxmltree::Node<'_, '_>| n.has_tag_name("rect") || n.has_tag_name("path");
        let inside = group.descendants().filter(shape);
        assert_eq!(inside.count(), shapes, "{id}");
    }
    let plain = blurred(0.0, 1.0);
    assert!(
        !plain.contains("filter") && !plain.contains("<g opacity"),
        "{plain}"
    );
}
