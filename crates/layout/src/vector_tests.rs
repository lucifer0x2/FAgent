//! Vectors in layout: sizes, the scene field, limits, and scenes without them.
use super::*;
use crate::stack_tests::{input, node, rect, run, scene};
use serde_json::{Value, json};

/// Every property a box, an image or a hidden node had before vectors.
fn without_vectors() -> LayoutInput {
    let gradient = json!({"type": "linear", "angle": 30, "stops": [[0, "#fff"], [1, "#00000080"]]});
    serde_json::from_value(json!({
        "schemaVersion": 1, "projectId": "p", "revision": 7, "frameId": "root",
        "viewport": {"width": 390, "height": 300}, "theme": "dark",
        "nodes": [
            {"id": "root", "parentId": null, "kind": "frame", "props": {"fill": "#ffffff",
                "layout": {"mode": "column", "padding": [8, 16], "gap": 4, "align": "stretch"}}},
            {"id": "card", "parentId": "root", "kind": "frame", "props": {"width": "fill",
                "height": 80, "radius": [8, 8, 0, 0], "fill": gradient, "clip": true,
                "shadow": [{"y": 2, "blur": 8, "color": "#0003"}],
                "stroke": {"color": "#123456", "width": 2, "align": "outside", "dash": [4, 2]}}},
            {"id": "pair", "parentId": "card", "kind": "rectangle", "props": {"x": 4, "y": 4.3,
                "width": "50%", "height": 20, "opacity": 0.5,
                "stroke": [{"color": "#000"}, {"color": "#f00", "width": [0, 1, 2, 3]}]}},
            {"id": "photo", "parentId": "root", "kind": "image", "props": {"width": 40.7,
                "height": 30, "assetId": "a", "fit": "cover",
                "crop": {"x": 0.25, "y": 0, "width": 0.5, "height": 1}}},
            {"id": "gone", "parentId": "root", "kind": "group", "props": {"visible": false}},
        ],
        "assets": [{"id": "a", "hash": "h", "url": "/a.png", "mediaType": "image/png"}],
    }))
    .unwrap()
}

fn compute_ready(input: &LayoutInput) -> Scene {
    match compute(input, &MeasureCache::new()).unwrap() {
        LayoutStep::Ready { scene } => scene,
        LayoutStep::Pending { .. } => panic!("no text, must be ready"),
    }
}

/// The hashes were taken before `vector` existed: a scene without one keeps its bytes and its key.
#[test]
fn a_scene_without_vectors_keeps_its_bytes_and_its_key() {
    let input = without_vectors();
    let scene = compute_ready(&input);
    let wire: Value = serde_json::to_value(&scene).unwrap();
    assert_eq!(wire["nodes"].as_array().unwrap().len(), 5);
    assert_eq!(
        (
            scene.provenance.source_scene_key.as_str(),
            crate::util::hash(&scene).as_str(),
        ),
        (
            "74ee0fa6ccf70d4b3dda9f1e4f1c30dd8abd667ba304300812e0400acfba86da",
            "8c2a55d0fd34d439f277d990d67a34f2c89de272d22706902ed5d1ab23ea30ca",
        )
    );
}

fn icon(id: &str, parent: &str, props: Value) -> Value {
    let mut all = json!({"path": "M0 0h120v24H0z", "viewBox": [120, 24]});
    let all_props = all.as_object_mut().unwrap();
    all_props.extend(props.as_object().unwrap().clone());
    node(id, parent, "vector", all)
}

/// A frame of 400×300 with one vector in it.
fn one(props: Value) -> Value {
    let icon = icon("i", "f", props);
    input((400., 300.), json!({"mode": "row"}), json!([icon]))
}

fn vector(props: Value) -> SceneVector {
    *scene(one(props)).nodes[1].vector.clone().unwrap()
}

fn attempt(input: Value) -> Result<LayoutStep, LayoutError> {
    let input: LayoutInput = serde_json::from_value(input).unwrap();
    compute(&input, &MeasureCache::new())
}

fn error(props: Value) -> String {
    let error = attempt(one(props)).unwrap_err();
    assert_eq!(error.code, "LAYOUT_INVALID");
    error.message
}

#[test]
fn a_vector_has_the_size_of_its_view_box_and_keeps_the_ratio() {
    let sizes = [
        (json!({}), [120., 24.]),
        (json!({"width": "hug", "height": "hug"}), [120., 24.]),
        (json!({"height": 20}), [100., 20.]),
        (json!({"width": 60}), [60., 12.]),
        (json!({"width": 60, "height": "hug"}), [60., 12.]),
        (json!({"width": "fill"}), [400., 80.]),
        (json!({"height": "50%"}), [750., 150.]),
        (json!({"width": 30, "height": 30}), [30., 30.]),
        (json!({"maxWidth": 60}), [60., 12.]),
        (json!({"minHeight": 48}), [240., 48.]),
        // The unset side follows what the limits leave of the other.
        (json!({"width": 120, "maxWidth": 60}), [60., 12.]),
        (json!({"height": 24, "minHeight": 48}), [240., 48.]),
        (json!({"width": 120, "maxHeight": 12}), [120., 12.]),
        (
            json!({"viewBox": [0, -960, 960, 960], "width": 24}),
            [24., 24.],
        ),
        // Wider than a node may be.
        (
            json!({"viewBox": [100000, 0.001], "height": 20}),
            [100000., 20.],
        ),
    ];
    for (props, [width, height]) in sizes {
        let b = run(one(props.clone()));
        assert_eq!([b["i"][2], b["i"][3]], [width, height], "{props}");
    }
    let default = node("i", "f", "vector", json!({"path": "M0 0"}));
    let b = run(input(
        (400., 300.),
        json!({"mode": "free"}),
        json!([default]),
    ));
    assert_eq!([b["i"][2], b["i"][3]], [24., 24.]);
}

#[test]
fn a_stretching_parent_does_not_stretch_a_vector() {
    for (mode, props, [width, height]) in [
        ("row", json!({}), [120., 24.]),
        ("row", json!({"width": "fill"}), [300., 60.]),
        ("column", json!({}), [120., 24.]),
        ("column", json!({"height": "fill"}), [1500., 300.]),
        // Said so: a box of that size with the icon in the middle.
        ("row", json!({"height": "fill"}), [1500., 300.]),
        ("column", json!({"width": "fill"}), [300., 60.]),
        (
            "column",
            json!({"width": "fill", "height": 30}),
            [300., 30.],
        ),
    ] {
        let layout = json!({"mode": mode, "align": "stretch"});
        let icon = icon("i", "f", props.clone());
        let b = run(input((300., 300.), layout, json!([icon])));
        assert_eq!([b["i"][2], b["i"][3]], [width, height], "{mode} {props}");
    }
    // A hug parent takes its size; one that fills may be smaller than its view box.
    let kids = json!([
        node(
            "g",
            "f",
            "group",
            json!({"layout": {"mode": "row", "padding": 4}})
        ),
        icon("i", "g", json!({"height": 12})),
        node(
            "h",
            "f",
            "frame",
            json!({"width": 50, "layout": {"mode": "row"}})
        ),
        icon("j", "h", json!({"width": "fill"}))
    ]);
    let b = run(input((300., 300.), json!({"mode": "column"}), kids));
    assert_eq!([b["g"][2], b["g"][3]], [68., 20.]);
    assert_eq!([b["j"][2], b["j"][3]], [50., 10.]);
    assert_eq!(b["h"][3], 10.);
}

/// A side that follows the other one is not stretched, but it is aligned like any child.
#[test]
fn a_vector_that_fills_stands_where_its_parent_aligns_it() {
    for (align, share) in [("start", 0.), ("center", 0.5), ("end", 1.), ("stretch", 0.)] {
        for (mode, props, [width, height]) in [
            ("row", json!({"width": "fill"}), [400., 80.]),
            ("row", json!({"width": "50%"}), [200., 40.]),
            ("column", json!({"height": "fill"}), [200., 300.]),
            ("column", json!({"height": "50%"}), [100., 150.]),
        ] {
            let mut props = props;
            if mode == "column" {
                props["viewBox"] = json!([16, 24]);
            }
            let layout = json!({"mode": mode, "align": align});
            let icon = icon("i", "f", props.clone());
            let b = run(input((400., 300.), layout, json!([icon])));
            let at = match mode {
                "row" => [0., (300. - height) * share],
                _ => [(400. - width) * share, 0.],
            };
            let expected = [at[0], at[1], width, height];
            assert_eq!(b["i"], expected, "{mode} {align} {props}");
        }
    }
}

/// `fill` across a stack that hugs is the length of the longest child, whatever room there is
/// around the stack, and the other side keeps the ratio beside it.
#[test]
fn a_vector_fills_a_stack_that_hugs_up_to_its_longest_child() {
    for (mode, side, [w, h], [width, height]) in [
        ("column", "width", [100., 10.], [120., 24.]),
        ("column", "width", [200., 10.], [200., 40.]),
        ("row", "height", [10., 10.], [120., 24.]),
        ("row", "height", [10., 40.], [200., 40.]),
    ] {
        for outer in ["row", "column", "free"] {
            let layout = json!({"mode": mode, "align": "stretch"});
            let kids = json!([
                node("g", "f", "group", json!({"layout": layout})),
                rect("r", "g", w, h),
                icon("i", "g", json!({side: "fill"})),
            ]);
            let b = run(input((300., 300.), json!({"mode": outer}), kids));
            let (group, vector) = match mode {
                "row" => ([w + width, height], [w, 0., width, height]),
                _ => ([width, h + height], [0., h, width, height]),
            };
            let place = format!("{mode} with {w}x{h} in {outer}");
            assert_eq!(b["i"], vector, "{place}");
            assert_eq!([b["g"][2], b["g"][3]], group, "{place}");
        }
    }
    // As high as the text beside it, which wraps in what the icon leaves: 60 characters of 8 px.
    let props = json!({"text": "x".repeat(60), "fontId": "font_bundled", "width": "fill"});
    let kids = json!([
        node(
            "g",
            "f",
            "group",
            json!({"width": 400, "layout": {"mode": "row", "align": "stretch"}})
        ),
        node("t", "g", "text", props),
        icon("i", "g", json!({"viewBox": [24, 24], "height": "fill"})),
    ]);
    let b = run(input((400., 300.), json!({"mode": "column"}), kids));
    assert_eq!(b["i"], [352., 0., 48., 48.]);
    assert_eq!([b["g"][3], b["t"][2]], [48., 352.]);
    // The frame of a scene may hug too, and a limit holds.
    let mut hugs = input(
        (300., 300.),
        json!({"mode": "row", "align": "stretch"}),
        json!([
            rect("r", "f", 10., 40.),
            icon("i", "f", json!({"height": "fill"})),
            icon("j", "f", json!({"height": "fill", "maxHeight": 12}))
        ]),
    );
    hugs["nodes"][0]["props"]["height"] = json!("hug");
    let b = run(hugs);
    assert_eq!(b["f"][3], 40.);
    assert_eq!(b["i"], [10., 0., 200., 40.]);
    assert_eq!(b["j"], [210., 0., 60., 12.]);
}

/// The boxes that painters fill stay empty; everything a vector paints is in its own field.
#[test]
fn the_scene_keeps_the_paint_of_a_vector_apart() {
    let props = json!({"name": "Icon", "fill": "#ff0000", "radius": 4, "fillRule": "evenodd",
        "viewBox": [1, 2, 24, 24], "opacity": 0.5,
        "stroke": {"color": "#00ff00", "width": 1.5, "cap": "butt", "dash": [4, 2]},
        "shadow": [{"y": 2, "color": "#000"}],
        "path": [{"d": "M1 2h9"},
            {"d": "m1 2 3 4", "fillRule": "nonzero", "fill": "none", "opacity": 0.25,
                "stroke": {"width": 3, "dash": []}},
            {"d": "M1 2z", "stroke": "none"}]});
    let wire = serde_json::to_value(scene(one(props))).unwrap();
    let node = &wire["nodes"][1];
    assert_eq!(
        node["vector"],
        json!({"viewBox": [1.0, 2.0, 24.0, 24.0], "fill": "#ff0000",
            "stroke": {"color": "#00ff00", "width": 1.5, "cap": "butt", "join": "round",
                "dash": [4.0, 2.0]},
            "shadow": [{"x": 0.0, "y": 2.0, "blur": 0.0, "spread": 0.0, "color": "#000", "inset": false}],
            "parts": [{"d": "M1 2h9", "fillRule": "evenodd"},
                {"d": "m1 2 3 4", "fill": "none", "opacity": 0.25,
                    "stroke": {"width": 3.0, "dash": []}},
                {"d": "M1 2z", "fillRule": "evenodd", "stroke": "none"}]})
    );
    assert_eq!(node["fill"], "transparent");
    assert_eq!(
        (&node["radius"], &node["opacity"]),
        (&json!(0.0), &json!(0.5))
    );
    for key in ["stroke", "extraStrokes", "shadow", "textShadow", "hidden"] {
        assert!(node.get(key).is_none(), "{key}: {node}");
    }
    let frame = wire["nodes"][0].as_object().unwrap();
    assert!(!frame.contains_key("vector"));
    let back: SceneNode = serde_json::from_value(node.clone()).unwrap();
    assert_eq!(serde_json::to_value(back).unwrap(), *node);
    // Nothing is stated, so nothing is written: a state may still give it its only paint.
    let plain = serde_json::to_value(vector(json!({"viewBox": [24, 24], "path": "M0 0"})));
    assert_eq!(
        plain.unwrap(),
        json!({"viewBox": [0.0, 0.0, 24.0, 24.0], "parts": [{"d": "M0 0"}]})
    );
}

/// `fill / stroke` of each part: the examples of `web/tests/preview-vector.test.ts`, which reads
/// the same scenes.
fn paints(value: Value) -> Vec<String> {
    let mut vector = json!({"viewBox": [0, 0, 24, 24], "parts": [{"d": "M4 4h16"}]});
    let fields = vector.as_object_mut().unwrap();
    fields.extend(value.as_object().unwrap().clone());
    for part in fields["parts"].as_array_mut().unwrap() {
        part["d"] = json!("M4 4h16");
    }
    let vector: SceneVector = serde_json::from_value(vector).unwrap();
    let paints = vector.paints().map(|part| {
        let fill = match part.fill {
            None => "none",
            Some(VectorFill::Solid(color)) => color,
            Some(VectorFill::Paint(_)) => "gradient",
        };
        let stroke = part.stroke.as_ref();
        let stroke = stroke.map_or("none", |stroke| stroke.color.as_solid());
        format!("{fill} / {stroke}")
    });
    paints.collect()
}

fn round(color: &str) -> Value {
    json!({"color": color, "width": 2, "cap": "round", "join": "round"})
}

#[test]
fn a_part_takes_the_nodes_paints_its_own_win_and_none_paints_nothing() {
    let red = "#ff0000";
    assert_eq!(paints(json!({"fill": red})), ["#ff0000 / none"]);
    assert_eq!(paints(json!({"stroke": round(red)})), ["none / #ff0000"]);
    let parts = json!([{}, {"fill": "#0f0"}, {"fill": "none"}, {"stroke": "none"},
        {"fill": "none", "stroke": {"color": "#abc"}}]);
    assert_eq!(
        paints(json!({"fill": red, "stroke": round("#00f"), "parts": parts})),
        [
            "#ff0000 / #00f",
            "#0f0 / #00f",
            "none / #00f",
            "#ff0000 / none",
            "none / #abc",
        ]
    );
    let gradient = json!({"type": "linear", "angle": 90, "stops": [[0, "#fff"], [1, "#000"]]});
    assert_eq!(
        paints(json!({"fill": gradient, "parts": [{}, {"fill": red}]})),
        ["gradient / none", "#ff0000 / none"]
    );
}

#[test]
fn a_part_that_nobody_gave_a_paint_is_filled_like_text() {
    assert_eq!(paints(json!({})), ["#182230 / none"]);
    // Its sibling that only strokes is not.
    assert_eq!(
        paints(json!({"parts": [{}, {"stroke": round("#ff0000")}]})),
        ["#182230 / none", "none / #ff0000"]
    );
    // A stated "none" is a paint, and so is a stroke that has no color to draw with.
    assert_eq!(paints(json!({"fill": "none"})), ["none / none"]);
    assert_eq!(
        paints(json!({"parts": [{"stroke": "none"}]})),
        ["none / none"]
    );
    assert_eq!(
        paints(json!({"parts": [{"stroke": {"width": 3}}]})),
        ["none / none"]
    );
}

#[test]
fn a_parts_stroke_merges_key_by_key_and_defaults_fill_the_rest() {
    let strokes = |vector: Value| -> Vec<Value> {
        let vector: SceneVector = serde_json::from_value(vector).unwrap();
        let strokes = vector.paints().map(|part| json!(part.stroke));
        strokes.collect()
    };
    let d = "M4 4h16";
    let node =
        json!({"color": "#ff0000", "width": 1.5, "cap": "butt", "join": "round", "dash": [4, 2]});
    let own = strokes(json!({"viewBox": [0, 0, 24, 24], "stroke": node, "parts": [
        {"d": d}, {"d": d, "stroke": {"color": "#00f"}},
        {"d": d, "stroke": {"width": 3, "join": "bevel", "dash": [1, 1]}},
        {"d": d, "stroke": {"dash": []}}, {"d": d, "stroke": {"width": 0}}]}));
    let expected = |color: &str, width: f32, join: &str, dash: [f32; 2]| json!({"color": color, "width": width, "cap": "butt", "join": join, "dash": dash});
    assert_eq!(own[0], expected("#ff0000", 1.5, "round", [4., 2.]));
    assert_eq!(own[1], expected("#00f", 1.5, "round", [4., 2.]));
    assert_eq!(own[2], expected("#ff0000", 3., "bevel", [1., 1.]));
    assert!(own[3].get("dash").is_none(), "{}", own[3]);
    assert_eq!(own[4], Value::Null, "no width, no stroke");
    let lone = strokes(json!({"viewBox": [0, 0, 24, 24],
        "parts": [{"d": d, "stroke": {"color": "#ff0000"}}]}));
    let round = json!({"color": "#ff0000", "width": 1.0, "cap": "round", "join": "round"});
    assert_eq!(lone, [round]);
}

#[test]
fn what_a_vector_cannot_be_is_refused_with_a_reason() {
    assert_eq!(
        error(json!({"path": "M0 0L5 5#junk"})),
        "Vector i: Path data is invalid at character 9 ('#'): expected a number or a command (M L H V C S Q T A Z)"
    );
    let list = json!([{"d": "M0 0"}, {"d": ""}]);
    assert_eq!(
        error(json!({"path": list})),
        "Vector i: path[1].d: Path data must start with M or m"
    );
    for props in [
        json!({"path": null}),
        json!({"path": []}),
        json!({"path": vec![json!({"d": "M0 0"}); 65]}),
        json!({"path": format!("M0 0{}", "h1".repeat(9000))}),
        json!({"viewBox": [24]}),
        json!({"viewBox": [0, 24]}),
        json!({"viewBox": [24, -24]}),
        json!({"viewBox": [24, 100001]}),
        json!({"fill": "red"}),
        json!({"fill": "url(#a)"}),
        json!({"fill": {"type": "linear", "angle": 0, "stops": [[0, "#fff"]]}}),
        json!({"stroke": [{"color": "#000"}]}),
        json!({"stroke": {"color": "#000", "align": "center"}}),
        json!({"stroke": {"color": ["#000", "#fff"]}}),
        json!({"stroke": {"color": "#000", "width": [1, 2]}}),
        json!({"stroke": {"color": "#000", "width": -1}}),
        json!({"stroke": {"color": "none"}}),
        json!({"stroke": {"color": "#000", "dash": [0, 2]}}),
        json!({"path": [{"d": "M0 0", "fill": "blue"}]}),
        json!({"path": [{"d": "M0 0", "opacity": 1.5}]}),
        json!({"path": [{"d": "M0 0", "stroke": {"color": "x"}}]}),
        json!({"path": [{"d": "M0 0", "stroke": {"width": 1e6}}]}),
        json!({"path": [{"d": "M0 0", "stroke": {"dash": [-1, 1]}}]}),
        json!({"layout": {"mode": "row"}}),
    ] {
        assert!(!error(props).is_empty());
    }
    let child = json!([
        icon("i", "f", json!({})),
        node("c", "i", "rectangle", json!({}))
    ]);
    let below = input((400., 300.), json!({"mode": "row"}), child);
    let below = attempt(below).unwrap_err();
    assert_eq!(below.message, "Leaf cannot parent nodes");
}

/// As text, instances and all: 65 times the most one node may have is too much.
#[test]
fn the_path_data_of_a_frame_has_a_budget() {
    let d = format!("M0 0{}", "h1.00001".repeat(2047));
    assert_eq!(d.len(), 16 * 1024 - 4);
    let frame = |count: usize| {
        let icons: Vec<Value> = (0..count)
            .map(|k| icon(&format!("i{k}"), "f", json!({"path": d})))
            .collect();
        attempt(input((400., 300.), json!({"mode": "free"}), json!(icons)))
    };
    assert!(frame(64).is_ok());
    assert_eq!(
        frame(65).unwrap_err().message,
        "Path data of a frame exceeds its 1 MiB budget"
    );
}

#[test]
fn a_path_far_outside_its_view_box_is_reported() {
    let d = "M480-120 120-480l360-360 360 360z";
    let said = |props: Value| scene(one(props)).diagnostics;
    // Material Symbols have an origin of their own.
    let wrong = said(json!({"path": d, "viewBox": [24, 24], "stroke": {"color": "#000"}}));
    assert_eq!(
        wrong,
        [
            "VECTOR_OUTSIDE_VIEW_BOX node=i the path covers 120,-840,720,720 (x,y,width,height), \
          but its viewBox is 0,0,24,24; give the viewBox of the picture it was drawn for"
        ]
    );
    assert!(said(json!({"path": d, "viewBox": [0, -960, 960, 960]})).is_empty());
    // A stroke may reach out, and so may a twentieth of the view box.
    let edge = json!({"path": "M0-1h120v26H0z", "stroke": {"color": "#000", "width": 40}});
    assert!(said(edge).is_empty());
    assert!(said(json!({"path": d, "viewBox": [24, 24], "visible": false})).is_empty());
    assert!(
        said(json!({"path": "M-99-99"})).is_empty(),
        "nothing is drawn"
    );
}

/// What is taken away or cut off by a larger shape is not in the picture.
#[test]
fn a_shape_cut_by_something_larger_than_its_view_box_is_fine() {
    let disc = json!({"d": "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z"});
    let said = |more: &[(&str, &str)]| {
        let more = more.iter().map(|(d, op)| json!({"d": d, "op": op}));
        let path: Vec<Value> = std::iter::once(disc.clone()).chain(more).collect();
        scene(one(json!({ "path": path }))).diagnostics
    };
    let half = "M-30-30h42v90h-42z";
    for op in ["subtract", "intersect"] {
        let all = [(half, op)];
        assert!(said(&all).is_empty(), "{op}: {:?}", said(&all));
    }
    // What is left reaches out.
    let ink = |more: &[(&str, &str)]| said(more)[0].split(" (").next().unwrap().to_owned();
    let wrong = "VECTOR_OUTSIDE_VIEW_BOX node=i the path covers ";
    for op in ["union", "exclude"] {
        assert_eq!(ink(&[(half, op)]), format!("{wrong}-30,-30,52,90"));
    }
    let cut = [(half, "union"), ("M-60-30h55v30h-55z", "intersect")];
    assert_eq!(ink(&cut), format!("{wrong}-30,-30,25,30"));
    let nothing = [("M50 50h9v9h-9z", "intersect"), (half, "subtract")];
    assert!(said(&nothing).is_empty());
}

/// One icon in many places says the same many times. The text after them keeps its warning.
#[test]
fn many_wrong_view_boxes_leave_a_missing_glyph_on_the_list() {
    struct WithoutGlyph;
    impl TextMeasurer for WithoutGlyph {
        fn measure(&mut self, _: &MeasureRequest) -> Result<Measurement, LayoutError> {
            Ok(Measurement {
                missing: vec![0x2603],
                ..Measurement::default()
            })
        }
    }
    let wrong = json!({"path": "M480-120 120-480l360-360 360 360z", "viewBox": [24, 24]});
    let icons = (0..25).map(|k| icon(&format!("i{k}"), "f", wrong.clone()));
    let text = node("t", "f", "text", json!({"text": "\u{2603}"}));
    let kids: Vec<Value> = icons.chain([text]).collect();
    let input = input((400., 300.), json!({"mode": "row"}), json!(kids));
    let input: LayoutInput = serde_json::from_value(input).unwrap();
    let scene = compute_with_measurer(&input, &mut WithoutGlyph).unwrap();
    let said = scene.diagnostics;
    assert!(said[0].starts_with("MISSING_GLYPH node=t "), "{said:?}");
    assert!(said[1].starts_with("VECTOR_OUTSIDE_VIEW_BOX node=i0 "));
    assert_eq!(said.len(), 21);
    assert_eq!(said[20], "GLYPH_DIAGNOSTICS_LIMIT +6 more warnings");
}

#[test]
fn a_hidden_vector_keeps_its_field_and_takes_no_space() {
    let icon = icon("i", "f", json!({"visible": false}));
    let after = rect("r", "f", 10., 10.);
    let kids = json!([icon, after]);
    let scene = scene(input((400., 300.), json!({"mode": "row"}), kids));
    let hidden = &scene.nodes[1];
    assert!(hidden.hidden && hidden.vector.is_some());
    assert_eq!((hidden.bounds.width, scene.nodes[2].bounds.x), (0., 0.));
}

/// The paint of a stroke is the vector's; a part takes it, or has a color of its own.
#[test]
fn a_stroke_and_its_paint_are_the_vectors_and_so_are_its_shadows() {
    let paint = json!({"type": "linear", "stops": [[0, "#000"], [1, "#fff"]]});
    let own = vector(json!({
        "path": [{"d": "M0 0h5"}, {"d": "M0 0h5", "stroke": {"color": "#ff0000"}},
            {"d": "M0 0h5", "stroke": {"width": 3}}],
        "stroke": {"color": paint, "join": "miter", "miterLimit": 9, "dash": [4, 2, 1, 2], "dashOffset": 1},
        "shadow": [{"y": 2, "color": "#000"}]
    }));
    let wire = serde_json::to_value(&own).unwrap();
    assert_eq!(
        wire["stroke"],
        json!({"color": serde_json::to_value(&own.stroke.as_ref().unwrap().color).unwrap(), "width": 1.0,
            "cap": "round", "join": "miter", "miterLimit": 9.0, "dash": [4.0, 2.0, 1.0, 2.0], "dashOffset": 1.0})
    );
    assert_eq!(
        wire["shadow"],
        json!([{"x": 0.0, "y": 2.0, "blur": 0.0, "spread": 0.0, "color": "#000", "inset": false}])
    );
    let strokes: Vec<VectorStroke> = own.paints().filter_map(|part| part.stroke).collect();
    let solid = |i: usize| matches!(&strokes[i].color, Paint::Solid(color) if color == "#ff0000");
    assert_eq!((solid(0), solid(1), solid(2)), (false, true, false));
    assert!(strokes.iter().all(|stroke| stroke.miter_limit == 9.0));
    // Nothing of the kind, nothing in the scene.
    let plain = serde_json::to_value(vector(json!({
        "stroke": {"color": "#000", "miterLimit": 4, "dashOffset": 0}, "shadow": []
    })));
    let plain = plain.unwrap();
    assert!(plain.get("shadow").is_none());
    for key in ["miterLimit", "dash", "dashOffset"] {
        assert!(plain["stroke"].get(key).is_none(), "{key}");
    }
    for bad in [
        json!({"stroke": {"color": "#000", "miterLimit": 0.5}}),
        json!({"stroke": {"color": "#000", "dashOffset": 1e6}}),
        json!({"stroke": {"color": {"type": "linear", "stops": []}}}),
        json!({"path": [{"d": "M0 0", "stroke": {"color": paint}}]}),
        json!({"shadow": [{"color": "#000", "spread": 1}]}),
        json!({"shadow": [{"color": "#000", "inset": true}]}),
        json!({"shadow": vec![json!({"color": "#000"}); 5]}),
    ] {
        error(bad);
    }
    // A scene from elsewhere is held to the same.
    for bad in [
        json!({"shadow": [{"color": "#000", "spread": 1}]}),
        json!({"shadow": vec![json!({"color": "#000"}); 5]}),
        json!({"stroke": {"color": paint, "miterLimit": 101}}),
        json!({"parts": [{"d": "M0 0", "stroke": {"color": paint}}]}),
    ] {
        let mut wire = json!({"viewBox": [0, 0, 24, 24], "parts": []});
        assert!(
            serde_json::from_value::<SceneVector>(wire.clone())
                .unwrap()
                .check()
                .is_ok()
        );
        wire.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        let own: SceneVector = serde_json::from_value(wire).unwrap();
        assert!(own.check().is_err(), "{bad}");
    }
}
