//! Vectors in exported files: what is written, and that numbers and paint survive it.
use super::scene_to_svg;
use serde_json::{json, Value};
use std::collections::HashMap;

const D: &str = "M20 6 9 17l-5-5";

fn node(id: &str, parent: Option<&str>, kind: &str, b: [f64; 4], extra: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":kind,"bounds":{"x":b[0],"y":b[1],"width":b[2],"height":b[3]},"lines":[],"fontId":null,"fontSize":16,"lineHeight":24,"fill":"transparent","assetId":null,"fit":"contain","opacity":1,"clip":false,"radius":0,"crop":null});
    node.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    node
}

fn vector(parent: Option<&str>, b: [f64; 4], vector: Value) -> Value {
    let mut all = json!({"viewBox": [0, 0, 24, 24], "parts": [{"d": D}]});
    let fields = all.as_object_mut().unwrap();
    fields.extend(vector.as_object().unwrap().clone());
    node("icon", parent, "vector", b, json!({"vector": all}))
}

fn markup(nodes: Vec<Value>, id_attribute: bool) -> String {
    let scene = json!({"nodes": nodes, "fonts": []});
    let svg = scene_to_svg(&scene, &HashMap::new(), id_attribute).unwrap();
    assert!(!svg.has_text);
    svg.markup
}

/// The file of one vector of 48×48.
fn alone(own: Value) -> String {
    markup(vec![vector(None, [0.0, 0.0, 48.0, 48.0], own)], false)
}

/// The attributes of each `<path>`.
fn paths(markup: &str) -> Vec<HashMap<String, String>> {
    let doc = roxmltree::Document::parse(markup).unwrap();
    let paths = doc
        .descendants()
        .filter(|n| n.has_tag_name("path") || n.tag_name().name() == "path");
    let own = paths.map(|n| {
        let attributes = n.attributes();
        attributes
            .map(|a| (a.name().into(), a.value().into()))
            .collect()
    });
    own.collect()
}

fn ink() -> Value {
    json!({"color": "#17324D", "width": 2, "cap": "round", "join": "round"})
}

#[test]
fn a_vector_alone_is_one_svg_with_its_own_view_box() {
    let whole = |own: Value| alone(own);
    assert_eq!(
        whole(json!({"stroke": ink()})),
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" viewBox=\"0 0 24 24\">\
             <path d=\"{D}\" fill=\"none\" stroke=\"#17324d\" stroke-width=\"2\" \
             stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"
        )
    );
    let material = whole(json!({"viewBox": [0, -960, 960, 960], "fill": "#000"}));
    assert!(
        material.contains(" viewBox=\"0 -960 960 960\">"),
        "{material}"
    );
    let fine = whole(json!({"viewBox": [0.1, 0, 0.7, 1e-5], "fill": "#000"}));
    assert!(fine.contains(" viewBox=\"0.1 0 0.7 0.00001\">"), "{fine}");
    // Neither with an ID nor faded does it need another <svg>.
    let mut faded = vector(None, [0.0, 0.0, 48.0, 48.0], json!({}));
    faded["opacity"] = json!(0.5);
    let faded = markup(vec![faded], true);
    assert_eq!(faded.matches("<svg").count(), 1);
    assert!(
        faded.contains("<g id=\"icon\"><g opacity=\"0.5\"><path"),
        "{faded}"
    );
}

#[test]
fn a_frame_places_its_vectors_whole_and_centered() {
    let frame = node(
        "frame",
        None,
        "frame",
        [0.0, 0.0, 200.0, 100.0],
        json!({"fill": "#ffffff"}),
    );
    let wide = json!({"viewBox": [0, -960, 960, 960], "stroke": ink()});
    let markup = markup(
        vec![frame, vector(Some("frame"), [10.0, 20.0, 96.0, 48.0], wide)],
        false,
    );
    assert_eq!(markup.matches("<svg").count(), 1);
    // Half of 1/10: 48 px for 960 units, 24 px in from the left.
    assert!(
        markup.contains("<g transform=\"matrix(0.05 0 0 0.05 34 68)\"><path"),
        "{markup}"
    );
    // Its box is not painted, and what is outside of it is not cut.
    assert_eq!(markup.matches("<rect").count(), 1);
    assert!(!markup.contains("clip"), "{markup}");
}

#[test]
fn parts_get_their_paints_and_defaults_of_svg_are_left_out() {
    let plain = &paths(&alone(json!({})))[0];
    assert_eq!(plain["fill"], "#182230");
    assert!(!plain.contains_key("stroke") && !plain.contains_key("fill-rule"));
    let stroke = json!({"color": "#ff000080", "width": 1.1, "cap": "butt", "join": "miter", "dash": [4, 0.3]});
    let parts = json!([
        {"d": D},
        {"d": D, "fill": "none", "opacity": 0.5},
        {"d": D, "fill": "#00F8", "stroke": "none", "opacity": 0.5, "fillRule": "evenodd"},
        {"d": D, "stroke": {"cap": "square", "join": "bevel", "dash": []}},
        {"d": D, "fill": "none", "stroke": "none"},
        {"d": D, "opacity": 0},
    ]);
    let all = paths(&alone(
        json!({"fill": "#fff", "stroke": stroke, "parts": parts}),
    ));
    assert_eq!(all.len(), 4, "what paints nothing is not written");
    let is = |k: usize, name: &str, value: &str| {
        assert_eq!(
            all[k].get(name).map(String::as_str),
            Some(value),
            "{k} {name}"
        );
    };
    let not = |k: usize, name: &str| assert!(!all[k].contains_key(name), "{k} {name}");
    is(0, "fill", "#ffffff");
    is(0, "stroke", "#ff0000");
    is(0, "stroke-opacity", "0.501960784");
    is(0, "stroke-width", "1.1");
    is(0, "stroke-dasharray", "4 0.3");
    for name in ["fill-opacity", "stroke-linecap", "stroke-linejoin"] {
        not(0, name);
    }
    is(1, "fill", "none");
    is(1, "stroke-opacity", "0.250980392");
    is(2, "fill", "#0000ff");
    is(2, "fill-rule", "evenodd");
    is(2, "fill-opacity", "0.266666667");
    not(2, "stroke");
    is(3, "stroke-linecap", "square");
    is(3, "stroke-linejoin", "bevel");
    not(3, "stroke-dasharray");
}

#[test]
fn a_gradient_spans_the_box_in_the_units_of_the_path() {
    let stops = json!([[0, "#ff0000"], [1, "#0000ff"]]);
    let linear = json!({"type": "linear", "angle": 90, "stops": stops});
    let parts = json!([{"d": D}, {"d": D, "opacity": 0.5}, {"d": D, "fill": "#fff"}]);
    let own = json!({"fill": linear, "parts": parts});
    // 96×48 around 48×48: a unit is 2 px, and the box begins 12 units left of the view box.
    let wide = markup(vec![vector(None, [0.0, 0.0, 96.0, 48.0], own)], false);
    let doc = roxmltree::Document::parse(&wide).unwrap();
    let gradients = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "linearGradient");
    let gradients: Vec<_> = gradients.collect();
    assert_eq!(gradients.len(), 1);
    let get = |name: &str| gradients[0].attribute(name).unwrap();
    assert_eq!(get("gradientTransform"), "matrix(0.5 0 0 0.5 -12 0)");
    assert_eq!([get("x1"), get("x2")], ["0", "96"]);
    let fill = format!("url(#{})", get("id"));
    let all = paths(&wide);
    assert_eq!([&all[0]["fill"], &all[1]["fill"]], [&fill, &fill]);
    assert_eq!(
        (all[1]["fill-opacity"].as_str(), all[2]["fill"].as_str()),
        ("0.5", "#ffffff")
    );
    let radial = json!({"type": "radial", "center": [0.5, 0.5], "radius": 24, "stops": stops});
    let round = alone(json!({"fill": radial}));
    assert!(
        round.contains("gradientTransform=\"matrix(0.5 0 0 0.5 0 0) translate(24 24) scale(1 1)\""),
        "{round}"
    );
}

/// The kinds of paint that SVG has no gradient for are patterns, in the units of the path too.
#[test]
fn every_other_paint_is_a_pattern_in_the_units_of_the_path() {
    let stops = json!([[0, "#ff0000"], [1, "#0000ff"]]);
    let parts = json!([{"d": D}, {"d": D, "opacity": 0.5}, {"d": D, "fill": "#fff"}]);
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 20, 0, 0, 0, 10]);
    let image = super::Image::new("image/png", png).unwrap();
    let images = HashMap::from([("photo".to_owned(), image)]);
    for (fill, cell) in [
        (
            json!({"type":"conic","stops":stops}),
            ["-96", "-48", "288", "144"],
        ),
        (
            json!({"type":"diamond","stops":stops}),
            ["-96", "-48", "288", "144"],
        ),
        (
            json!({"type":"image","assetId":"photo"}),
            ["-96", "-48", "288", "144"],
        ),
        (
            json!({"type":"image","assetId":"photo","fit":"tile","scale":2}),
            ["0", "0", "40", "20"],
        ),
    ] {
        let own = json!({"fill": fill, "parts": parts});
        let scene = json!({"nodes":[vector(None, [0.0, 0.0, 96.0, 48.0], own)],"fonts":[]});
        let file = scene_to_svg(&scene, &images, false).unwrap().markup;
        let doc = roxmltree::Document::parse(&file).unwrap();
        let pattern = doc
            .descendants()
            .find(|n| n.tag_name().name() == "pattern")
            .unwrap();
        let get = |name: &str| pattern.attribute(name).unwrap();
        assert_eq!(get("patternTransform"), "matrix(0.5 0 0 0.5 -12 0)");
        assert_eq!(
            [get("x"), get("y"), get("width"), get("height")],
            cell,
            "{fill}"
        );
        // The paths of the pattern come before those of the vector.
        let all = paths(&file);
        let own = &all[all.len() - 3..];
        let used = format!("url(#{})", get("id"));
        assert_eq!([&own[0]["fill"], &own[1]["fill"]], [&used, &used]);
        assert_eq!(
            (&*own[1]["fill-opacity"], &*own[2]["fill"]),
            ("0.5", "#ffffff")
        );
    }
    let gone = json!({"fill":{"type":"image","assetId":"gone"}});
    let scene = json!({"nodes":[vector(None, [0.0, 0.0, 48.0, 48.0], gone)],"fonts":[]});
    let error = scene_to_svg(&scene, &images, false).err().unwrap();
    assert_eq!(error.0.code, "RESOURCE_NOT_READY");
}

/// Layout refuses such a path; the file has to hold what it is given all the same.
#[test]
fn path_data_stays_in_its_attribute() {
    let d = "M0 0\"/><script>alert(1)</script>";
    let markup = alone(json!({"parts": [{"d": d}], "fill": "#fff"}));
    assert_eq!(paths(&markup)[0]["d"], d);
    assert!(!markup.contains("<script"), "{markup}");
    let url = alone(json!({"fill": "url(https://example.invalid)", "stroke": ink()}));
    assert!(!url.contains("example"), "{url}");
}

#[test]
fn hidden_and_empty_vectors_write_nothing() {
    let frame = node("frame", None, "frame", [0.0, 0.0, 100.0, 100.0], json!({}));
    let mut hidden = vector(Some("frame"), [0.0, 0.0, 0.0, 0.0], json!({}));
    hidden["hidden"] = json!(true);
    let mut flat = vector(Some("frame"), [0.0, 0.0, 24.0, 0.0], json!({}));
    flat["id"] = json!("flat");
    assert!(paths(&markup(vec![frame, hidden, flat], false)).is_empty());
}

/// Turns every `<name>.scene.json` in the folder `VECTOR_PARITY` into `<name>.svg`, for
/// `spikes/vector-parity/run.mjs`.
#[test]
#[ignore = "only for spikes/vector-parity"]
fn writes_the_files_of_the_parity_run() {
    let folder = std::env::var_os("VECTOR_PARITY").expect("VECTOR_PARITY=<folder>");
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(name) = name.strip_suffix(".scene.json") else {
            continue;
        };
        let scene: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let svg = scene_to_svg(&scene, &HashMap::new(), false).unwrap();
        std::fs::write(path.with_file_name(format!("{name}.svg")), svg.markup).unwrap();
    }
}

/// Its file has the units of the view box, in which the blur is another length.
#[test]
fn a_blurred_vector_alone_blurs_as_far_as_in_its_frame() {
    let mut icon = vector(None, [10.0, 10.0, 96.0, 48.0], json!({"fill": "#111827"}));
    icon["effects"] = json!([{"type": "blur", "radius": 4}]);
    let file = markup(vec![icon.clone()], false);
    let doc = roxmltree::Document::parse(&file).unwrap();
    let tag = |name: &str| doc.descendants().find(|n| n.has_tag_name(name)).unwrap();
    // 24 units are 48 px high; the box is twice as wide as the view box, which is in its middle.
    assert_eq!(tag("feGaussianBlur").attribute("stdDeviation"), Some("2"));
    let area = ["x", "y", "width", "height"].map(|side| tag("filter").attribute(side).unwrap());
    assert_eq!(area, ["-18.5", "-6.5", "61", "37"]);
    let used = format!("url(#{})", tag("filter").attribute("id").unwrap());
    assert!(doc
        .descendants()
        .any(|n| n.attribute("filter") == Some(&*used)));
}

/// Entries have colors of their own, or the paint of the vector over the box of the node.
#[test]
fn a_stroke_has_its_paint_pattern_and_miters() {
    let paint = json!({"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff80"]]});
    let stroke = json!({"color":paint,"width":2,"cap":"butt","join":"miter","miterLimit":9.5,
        "dash":[4,2,0.3,2],"dashOffset":-1.5});
    let parts = json!([{"d":D},{"d":D,"stroke":{"color":"#00ff00","join":"round"}},
        {"d":D,"opacity":0.5,"stroke":{"dash":[]}}]);
    let both =
        json!({"stroke":stroke,"fill":{"type":"conic","stops":paint["stops"]},"parts":parts});
    let all = alone(both);
    let own = paths(&all);
    // The wedges of the conic fill are paths too.
    let own = &own[own.len() - 3..];
    let doc = roxmltree::Document::parse(&all).unwrap();
    let line = doc.descendants().find(|n| n.has_tag_name("linearGradient"));
    let line = line.unwrap();
    let used = format!("url(#{})", line.attribute("id").unwrap());
    // From one side of the box of 48 px to the other, 24 units.
    let ends = ["x1", "x2"].map(|end| line.attribute(end).unwrap().parse::<f64>().unwrap());
    assert_eq!((ends[0], ends[1]), (0.0, 48.0));
    assert_eq!(
        line.attribute("gradientTransform"),
        Some("matrix(0.5 0 0 0.5 0 0)")
    );
    let first = [
        ("stroke", &*used),
        ("stroke-width", "2"),
        ("stroke-miterlimit", "9.5"),
        ("stroke-dasharray", "4 2 0.3 2"),
        ("stroke-dashoffset", "-1.5"),
    ];
    for (name, value) in first {
        assert_eq!(own[0].get(name).map(String::as_str), Some(value), "{name}");
    }
    assert!(!own[0].contains_key("stroke-opacity"));
    assert!(own[0]["fill"].starts_with("url(#oc-pattern"));
    assert_eq!(own[1]["stroke"], "#00ff00");
    // Round joins have no miters.
    assert!(!own[1].contains_key("stroke-miterlimit"));
    assert_eq!(
        (&*own[2]["stroke"], &*own[2]["stroke-opacity"]),
        (&*used, "0.5")
    );
    assert!(!own[2].contains_key("stroke-dasharray") && !own[2].contains_key("stroke-dashoffset"));
}

/// An image and a mesh are stretched over all of a stroke, the box of 48 px and 2 px around it.
#[test]
fn a_picture_covers_the_stroke_it_is_on() {
    let mesh = json!({"type":"mesh","points":[[0,0,"#ff0000"],[1,0,"#00ff00"],[0,1,"#0000ff"]]});
    let look =
        |stroke: &Value, fill: &Value| json!({"stroke":stroke,"fill":fill,"parts":[{"d":D}]});
    let line = json!({"color":mesh,"width":2,"cap":"butt","join":"miter"});
    let all = alone(look(&line, &mesh));
    let doc = roxmltree::Document::parse(&all).unwrap();
    let images = doc.descendants().filter(|n| n.has_tag_name("image"));
    let places: Vec<_> = images
        .map(|n| ["x", "y", "width", "height"].map(|key| n.attribute(key).unwrap().to_owned()))
        .collect();
    assert_eq!(places, [["0", "0", "48", "48"], ["-2", "-2", "52", "52"]]);
}

/// It goes through a filter as a black copy of all that is painted, whatever that lets through.
#[test]
fn a_shadow_is_a_filter_over_what_is_painted() {
    let shadow = json!([{"x":3,"y":2,"blur":8,"color":"#13182a80"},{"y":-1,"color":"#ff0000"}]);
    let own = json!({"fill":"#ff000040","shadow":shadow,"parts":[{"d":D,"fillRule":"evenodd"},
        {"d":"M1 1h2","fill":"none","stroke":{"color":"#00f8","width":2,"dash":[1,1]}},
        {"d":"M9 9h9","fill":"#00000000"},{"d":"M8 8h8","opacity":0}]});
    let frame = node("frame", None, "frame", [0.0, 0.0, 200.0, 100.0], json!({}));
    let mut icon = vector(Some("frame"), [10.0, 20.0, 48.0, 48.0], own.clone());
    icon["opacity"] = json!(0.5);
    let placed = markup(vec![frame, icon], false);
    let doc = roxmltree::Document::parse(&placed).unwrap();
    let cast = doc
        .descendants()
        .find(|n| n.attribute("filter").is_some())
        .unwrap();
    // It fades with the icon, and its lengths are px: the units change inside of it.
    assert_eq!(cast.parent().unwrap().attribute("opacity"), Some("0.5"));
    let inner = cast.first_child().unwrap();
    assert_eq!(inner.attribute("transform"), Some("matrix(2 0 0 2 10 20)"));
    let copies: Vec<_> = inner.children().collect();
    let look = |k: usize| {
        [
            "fill",
            "fill-rule",
            "fill-opacity",
            "stroke",
            "stroke-opacity",
            "stroke-dasharray",
        ]
        .map(|name| copies[k].attribute(name))
    };
    assert_eq!(copies.len(), 2, "{placed}");
    assert_eq!(
        look(0),
        [Some("#000000"), Some("evenodd"), None, None, None, None]
    );
    assert_eq!(
        look(1),
        [Some("none"), None, None, Some("#000000"), None, Some("1 1")]
    );
    let over = cast.next_sibling().unwrap();
    assert_eq!(
        (over.attribute("opacity"), over.children().count()),
        (None, 2)
    );
    let of = |file: &str| -> Vec<String> {
        let doc = roxmltree::Document::parse(file).unwrap();
        let filter = doc
            .descendants()
            .find(|n| n.has_tag_name("filter"))
            .unwrap();
        let steps = filter.descendants().map(|n| {
            let attributes = n.attributes().filter(|a| {
                !["id", "filterUnits", "color-interpolation-filters"].contains(&a.name())
            });
            let attributes = attributes.map(|a| format!(" {}={}", a.name(), a.value()));
            n.tag_name().name().to_owned() + &attributes.collect::<String>()
        });
        steps.collect()
    };
    // The first is on top.
    let steps = |area: &str, blur: &str, by: [&str; 2]| {
        vec![
            format!("filter {area}"),
            format!("feGaussianBlur in=SourceAlpha stdDeviation={blur} result=b0"),
            format!("feOffset in=b0 {} result=o0", by[0]),
            "feFlood flood-color=#13182a flood-opacity=0.501960784".into(),
            "feComposite in2=o0 operator=in result=s0".into(),
            format!("feOffset in=SourceAlpha {} result=o1", by[1]),
            "feFlood flood-color=#ff0000 flood-opacity=1".into(),
            "feComposite in2=o1 operator=in result=s1".into(),
            "feMerge".into(),
            "feMergeNode in=s1".into(),
            "feMergeNode in=s0".into(),
        ]
    };
    let area = "x=-16 y=-16 width=232 height=132";
    assert_eq!(of(&placed), steps(area, "4", ["dx=3 dy=2", "dx=0 dy=-1"]));
    // Alone the file has the units of the view box, half of a px each.
    let area = "x=-8 y=-8 width=40 height=40";
    assert_eq!(
        of(&alone(own)),
        steps(area, "2", ["dx=1.5 dy=1", "dx=0 dy=-0.5"])
    );
}

/// Each is then an element of its own, the last of the list lowest, and all of them fade as one.
#[test]
fn a_shadow_that_blends_has_a_filter_of_its_own() {
    let shadow =
        json!([{"y":2,"color":"#ff0000"},{"y":4,"color":"#0000ff","blendMode":"multiply"}]);
    let own = json!({"fill":"#00000000","extraFills":[{"type":"solid","color":"#00ff00"}],
        "shadow":shadow,"parts":[{"d":D}]});
    let mut icon = vector(Some("frame"), [10.0, 10.0, 24.0, 24.0], own);
    icon["opacity"] = json!(0.5);
    let frame = node("frame", None, "frame", [0.0, 0.0, 100.0, 100.0], json!({}));
    let markup = markup(vec![frame, icon], false);
    let file = roxmltree::Document::parse(&markup).unwrap();
    let casts = file.descendants().filter(|n| n.has_attribute("filter"));
    let casts: Vec<_> = casts.collect();
    assert_eq!(casts.len(), 2, "{markup}");
    let ids: Vec<_> = casts
        .iter()
        .map(|n| n.attribute("filter").unwrap())
        .collect();
    assert_ne!(ids[0], ids[1]);
    for (cast, mode, color) in [
        (casts[0], Some("mix-blend-mode:multiply"), "#0000ff"),
        (casts[1], None, "#ff0000"),
    ] {
        let modes = cast.ancestors().filter_map(|n| n.attribute("style"));
        let modes: Vec<_> = modes.filter(|style| style.contains("blend")).collect();
        assert_eq!(modes.first().copied(), mode, "{markup}");
        let id = cast
            .attribute("filter")
            .unwrap()
            .trim_start_matches("url(#");
        let id = id.trim_end_matches(')');
        let filter = file.descendants().find(|n| n.attribute("id") == Some(id));
        let mut floods = filter.unwrap().descendants();
        let flood = floods.find(|n| n.tag_name().name() == "feFlood").unwrap();
        assert_eq!(flood.attribute("flood-color"), Some(color));
        // It is cast by the fill over the one that is not seen.
        let path = cast.descendants().find(|n| n.has_attribute("d")).unwrap();
        assert_eq!(path.attribute("fill"), Some("#000000"));
    }
    let faded = file
        .descendants()
        .filter(|n| n.attribute("opacity") == Some("0.5"));
    assert_eq!(faded.count(), 1, "{markup}");
}

/// A `clip-path` makes a group: around the icon it would leave its shadow nothing to blend with.
#[test]
fn a_clip_is_in_what_a_blending_shadow_draws() {
    for (mode, around) in [("normal", true), ("multiply", false)] {
        let own = json!({"shadow":[{"y":4,"color":"#00f","blendMode":mode}]});
        let (kind, white) = ("frame", json!({"fill":"#fff"}));
        let nodes = vec![
            node("root", None, kind, [0.0, 0.0, 100.0, 100.0], white),
            node(
                "frame",
                Some("root"),
                kind,
                [5.0, 5.0, 50.0, 50.0],
                json!({"clip":true}),
            ),
            vector(Some("frame"), [10.0, 10.0, 24.0, 24.0], own),
        ];
        let markup = markup(nodes, false);
        let file = roxmltree::Document::parse(&markup).unwrap();
        let cast = file
            .descendants()
            .find(|n| n.has_attribute("filter"))
            .unwrap();
        let blends = |n: &roxmltree::Node| {
            let style = n.attribute("style");
            style.is_some_and(|style| style.contains("mix-blend-mode"))
        };
        // Everything around the element with the mode, or around the shadow without one.
        let part = cast.ancestors().find(blends).unwrap_or(cast);
        assert_eq!(blends(&part), !around, "{markup}");
        let mut outside = part.ancestors().skip(1);
        let clipped = outside.any(|n| n.has_attribute("clip-path"));
        assert_eq!(clipped, around, "{markup}");
    }
}
