use super::*;
use serde_json::{Value, json};
fn input(props: Value) -> LayoutInput {
    serde_json::from_value(json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f","viewport":{"width":200,"height":120},"nodes":[{"id":"f","parentId":null,"kind":"frame","props":props}]})).unwrap()
}
#[test]
fn paint_defaults_and_shorthand_only_normalize_scene() {
    let i = input(
        json!({"radius":[4,8,12],"stroke":{"color":["#000","#fff"],"width":[1,2]},"fill":{"type":"radial","stops":[[0,"#fff"],[1,"#0000"]]},"shadow":[{"y":4,"color":"#0004"}]}),
    );
    let LayoutStep::Ready { scene } = compute(&i, &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let wire = serde_json::to_value(scene).unwrap();
    let n = &wire["nodes"][0];
    assert_eq!(n["radius"], json!([4., 8., 12., 8.]));
    assert_eq!(n["stroke"]["width"], json!([1., 2., 1., 2.]));
    assert_eq!(
        n["stroke"]["color"],
        json!(["#000", "#fff", "#000", "#fff"])
    );
    assert_eq!(n["fill"]["center"], json!([0.5, 0.5]));
    assert!(n["fill"]["radius"].is_null());
    assert_eq!(
        n["shadow"],
        json!([{"x":0.,"y":4.,"blur":0.,"spread":0.,"color":"#0004","inset":false}])
    );
    assert_eq!(
        serde_json::to_value(i).unwrap()["nodes"][0]["props"]["radius"],
        json!([4., 8., 12.])
    );
}
#[test]
fn rejects_direct_invalid_paint_without_storage() {
    for props in [
        json!({"radius":[]}),
        json!({"radius":[-1]}),
        json!({"shadow":[{"blur":1001,"color":"#000"}]}),
        json!({"fill":{"type":"linear","stops":[[0.8,"#fff"],[0.2,"#000"]]}}),
        json!({"stroke":{"color":"blue"}}),
        json!({"stroke":{"color":[],"width":1}}),
    ] {
        assert!(
            compute(&input(props.clone()), &MeasureCache::new()).is_err(),
            "{props}"
        );
    }
}
#[test]
fn legacy_solid_scalar_and_empty_shadows_keep_old_shapes() {
    let LayoutStep::Ready { scene } = compute(
        &input(json!({"fill":"#fff","radius":7,"shadow":[]})),
        &MeasureCache::new(),
    )
    .unwrap() else {
        panic!()
    };
    let n = &serde_json::to_value(scene).unwrap()["nodes"][0];
    assert_eq!(n["radius"], 7.);
    assert_eq!(n["fill"], "#fff");
    assert!(n.get("shadow").is_none());
}
/// Rejected at the input boundary (serde) or by validation; never reaches the scene.
fn rejected(kind: &str, props: Value) -> bool {
    let raw = json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f","viewport":{"width":200,"height":120},"nodes":[
        {"id":"f","parentId":null,"kind":"frame","props":{}},
        {"id":"n","parentId":"f","kind":kind,"props":props}],
        "fonts":[{"id":"font_bundled","family":"Noto Sans","hash":"h","url":"/font.ttf"}]});
    serde_json::from_value::<LayoutInput>(raw)
        .map_or(true, |i| compute(&i, &MeasureCache::new()).is_err())
}
#[test]
fn direct_inputs_cannot_bypass_storage_paint_rules() {
    let stops = |n: usize| {
        (0..n)
            .map(|i| json!([i as f64 / n as f64, "#000"]))
            .collect::<Vec<_>>()
    };
    let nine = (0..9).map(|_| json!({"color":"#000"})).collect::<Vec<_>>();
    let text = |look: Value| {
        let mut props = json!({"text":"x","fontId":"font_bundled","fontSize":12,"lineHeight":16});
        let look = look.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(look);
        props
    };
    for (kind, props) in [
        ("rectangle", json!({"radius":[1,2,3,4,5]})),
        ("rectangle", json!({"radius":{"topLeft":4}})),
        ("rectangle", json!({"radius":100001})),
        (
            "rectangle",
            json!({"fill":{"type":"mesh","stops":stops(2)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","angle":361,"stops":stops(2)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","stops":stops(1)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","stops":stops(17)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","stops":[[0,"#000"],[1.5,"#fff"]]}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","stops":[[0,"#000"],[1,"red"]]}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"linear","center":[0,0],"stops":stops(2)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"radial","radius":[0,4],"stops":stops(2)}}),
        ),
        (
            "rectangle",
            json!({"fill":{"type":"radial","center":[11,0],"stops":stops(2)}}),
        ),
        (
            "text",
            text(json!({"fill":{"type":"linear","stops":stops(1)}})),
        ),
        (
            "text",
            text(json!({"shadow":[{"color":"#000","spread":1}]})),
        ),
        (
            "text",
            text(json!({"shadow":[{"color":"#000","inset":true}]})),
        ),
        ("text", text(json!({"shadow":nine[..5]}))),
        (
            "text",
            text(json!({"stroke":{"color":"#000","width":[1,2]}})),
        ),
        ("text", text(json!({"stroke":{"color":["#000","#fff"]}}))),
        (
            "text",
            text(json!({"stroke":{"color":"#000","dash":[1,2]}})),
        ),
        (
            "text",
            text(json!({"stroke":[{"color":"#000"},{"color":"#fff"}]})),
        ),
        (
            "rectangle",
            json!({"stroke":{"color":{"type":"linear","stops":stops(1)}}}),
        ),
        ("rectangle", json!({"shadow":nine})),
        (
            "rectangle",
            json!({"shadow":[{"color":"#000","offsetX":1}]}),
        ),
        (
            "rectangle",
            json!({"shadow":[{"color":"#000","spread":-1001}]}),
        ),
        ("rectangle", json!({"shadow":[{"y":1}]})),
        ("rectangle", json!({"shadow":[{"color":"rgba(0,0,0,.5)"}]})),
        (
            "rectangle",
            json!({"stroke":{"color":"#000","width":[1,2,3,4,5]}}),
        ),
    ] {
        assert!(rejected(kind, props.clone()), "{kind} {props}");
    }
    // Controls: the same shapes pass when valid, so each rejection above is the paint rule.
    let sweep = json!({"type":"linear","stops":stops(2)});
    for look in [
        json!({"fill":"#000"}),
        json!({"fill":sweep}),
        json!({"shadow":nine[..4]}),
        json!({"stroke":{"color":sweep,"width":2,"align":"center"}}),
        json!({"stroke":[]}),
    ] {
        assert!(!rejected("text", text(look.clone())), "{look}");
    }
    assert!(!rejected(
        "rectangle",
        json!({"radius":[1,2,3,4],"fill":{"type":"radial","radius":[2,4],"center":[10,0],"stops":stops(16)},"shadow":(0..8).map(|_| json!({"color":"#000","spread":-1000})).collect::<Vec<_>>()})
    ));
}
#[test]
fn css_shorthand_expands_one_to_four_values_for_radius_and_stroke() {
    for (short, full) in [
        (json!([5]), json!([5., 5., 5., 5.])),
        (json!([5, 6]), json!([5., 6., 5., 6.])),
        (json!([5, 6, 7]), json!([5., 6., 7., 6.])),
        (json!([5, 6, 7, 8]), json!([5., 6., 7., 8.])),
    ] {
        let i = input(json!({"radius":short,"stroke":{"color":"#000","width":short}}));
        let LayoutStep::Ready { scene } = compute(&i, &MeasureCache::new()).unwrap() else {
            panic!()
        };
        let n = &serde_json::to_value(scene).unwrap()["nodes"][0];
        assert_eq!(n["radius"], full);
        assert_eq!(n["stroke"]["width"], full);
    }
    let LayoutStep::Ready{scene} = compute(&input(json!({"fill":{"type":"linear","stops":[[0,"#fff"],[0.5,"#0008"],[0.5,"#000"],[1,"#0000"]]}})), &MeasureCache::new()).unwrap() else { panic!() };
    let n = &serde_json::to_value(scene).unwrap()["nodes"][0];
    assert_eq!(
        n["fill"],
        json!({"type":"linear","angle":180.,"stops":[[0.,"#fff"],[0.5,"#0008"],[0.5,"#000"],[1.,"#0000"]]}),
        "hard stops keep order"
    );
}

#[test]
fn extra_fills_are_in_a_scene_only_when_there_are_some() {
    let i = input(json!({"fill":{"type":"linear","stops":[[0,"#fff"],[1,"#0000"]]}}));
    let LayoutStep::Ready { mut scene } = compute(&i, &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let wire = serde_json::to_value(&scene).unwrap();
    assert!(wire["nodes"][0].get("extraFills").is_none());
    let node = &mut scene.nodes[0];
    assert_eq!(node.fills().count(), 1);
    node.extra_fills = vec![Paint::from("#0003").into(), node.fill.clone().into()];
    let stops: Vec<_> = node.fills().map(|(fill, _)| fill.stops().len()).collect();
    assert_eq!(stops, [2, 0, 2], "bottom first");
    let wire = serde_json::to_value(&scene).unwrap();
    assert_eq!(wire["nodes"][0]["extraFills"][0], "#0003");
    let read: Scene = serde_json::from_value(wire).unwrap();
    assert_eq!(read.nodes[0].extra_fills.len(), 2);
}

/// `fill` of the only box in a scene, and what is painted over it.
fn scene_fills(fill: &Value) -> (Value, Value) {
    let LayoutStep::Ready { scene } =
        compute(&input(json!({ "fill": fill })), &MeasureCache::new()).unwrap()
    else {
        panic!()
    };
    let mut wire = serde_json::to_value(&scene).unwrap();
    let read: Scene = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(read).unwrap(),
        wire,
        "reads as written"
    );
    let node = &mut wire["nodes"][0];
    (node["fill"].take(), node["extraFills"].take())
}

#[test]
fn a_paint_that_canvas_does_not_know_goes_over_a_transparent_fill() {
    let stops = json!([[0., "#fff"], [1., "#0000"]]);
    for (fill, expected) in [
        (
            json!({"type":"linear","from":[0,0],"to":[1,0.5],"stops":stops}),
            json!({"type":"linear","angle":180.,"from":[0.,0.],"to":[1.,0.5],"stops":stops}),
        ),
        (
            json!({"type":"radial","angle":30,"stops":stops}),
            json!({"type":"radial","center":[0.5,0.5],"radius":null,"angle":30.,"stops":stops}),
        ),
        (
            json!({"type":"conic","stops":stops}),
            json!({"type":"conic","angle":0.,"center":[0.5,0.5],"stops":stops}),
        ),
        (
            json!({"type":"diamond","radius":40,"stops":stops}),
            json!({"type":"diamond","center":[0.5,0.5],"radius":40.,"stops":stops}),
        ),
        (
            json!({"type":"image","assetId":"a"}),
            json!({"type":"image","assetId":"a","fit":"cover"}),
        ),
        (
            json!({"type":"image","assetId":"a","fit":"tile","scale":0.5}),
            json!({"type":"image","assetId":"a","fit":"tile","scale":0.5}),
        ),
    ] {
        assert_eq!(
            scene_fills(&fill),
            (json!("transparent"), json!([expected]))
        );
    }
    // One without a turn is the radial gradient that every painter draws.
    let plain = json!({"type":"radial","center":[0.5,0.5],"radius":null,"stops":stops});
    let turned_by_nothing = json!({"type":"radial","angle":0,"stops":stops});
    assert_eq!(scene_fills(&turned_by_nothing), (plain, Value::Null));
}

#[test]
fn new_paints_have_limits_without_storage() {
    let stops = json!([[0, "#fff"], [1, "#000"]]);
    for fill in [
        json!({"type":"linear","from":[0,0],"stops":stops}),
        json!({"type":"linear","from":[0,0],"to":[0,0],"stops":stops}),
        json!({"type":"linear","from":[0,0],"to":[11,0],"stops":stops}),
        json!({"type":"conic","angle":361,"stops":stops}),
        json!({"type":"conic","radius":4,"stops":stops}),
        json!({"type":"diamond","radius":0,"stops":stops}),
        json!({"type":"image"}),
        json!({"type":"image","assetId":""}),
        json!({"type":"image","assetId":"a","scale":2}),
        json!({"type":"image","assetId":"a","fit":"tile","scale":0}),
        json!({"type":"image","assetId":"a","fit":"tile","crop":{"x":0,"y":0,"width":1,"height":1}}),
        json!({"type":"image","assetId":"a","crop":{"x":0.5,"y":0,"width":0.6,"height":1}}),
        json!({"type":"image","assetId":"a","stops":stops}),
        json!({"type":"conic","from":[0,0],"to":[1,1],"stops":stops}),
        json!({"type":"radial","assetId":"a","stops":stops}),
        json!({"type":"linear","center":[0,0],"stops":stops}),
        json!({"type":"image","assetId":"a","tint":1}),
        json!({"assetId":"a"}),
        json!(["red"]),
        json!([["#fff"]]),
        json!(vec!["#fff"; 9]),
        json!({"type":"solid","color":"#fff","blendMode":"screen"}),
        json!([{"type":"solid","color":"#fff","blendMode":"glow"}]),
        json!({"type":"image","assetId":"a","opacity":-1}),
        json!({"type":"noise","size":0.4}),
        json!({"type":"noise","density":2}),
        json!({"type":"noise","colors":[]}),
        json!({"type":"noise","colors":["#fff","red"]}),
        json!({"type":"noise","seed":-1}),
        json!({"type":"pattern"}),
        json!({"type":"pattern","nodeId":""}),
        json!({"type":"pattern","nodeId":"a","gap":-1}),
        json!({"type":"pattern","nodeId":"a","offset":"both"}),
        json!({"type":"pattern","nodeId":"a","fit":"tile"}),
        json!({"type":"mesh","points":[[0,0,"#fff"],[1,0,"#000"]]}),
        json!({"type":"mesh","points":[[0,0,"#fff"],[2,0,"#000"],[0,1,"#000"]]}),
        json!(4),
    ] {
        assert!(rejected("rectangle", json!({ "fill": fill })), "{fill}");
    }
}

#[test]
fn made_textures_are_in_a_scene_as_written_and_within_limits() {
    let effects = json!([{"type":"texture","size":4.0,"radius":6.0}, {"type":"halftone","size":4.0},
        {"type":"dither","size":2.0,"colors":["#000","#fff"]}]);
    let noise = json!({"type":"noise","opacity":0.5});
    let pattern = json!({"type":"pattern","nodeId":"f","gap":2.0,"offset":"row","opacity":0.5});
    let props = json!({"fill":["#fff", noise, pattern],"effects":effects});
    let LayoutStep::Ready { scene } = compute(&input(props), &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let node = &serde_json::to_value(scene).unwrap()["nodes"][0];
    assert_eq!(node["effects"], effects);
    // The opacity of noise is in its colors.
    let noise = json!({"type":"noise","size":1.0,"density":0.5,"colors":["#00000080"],"seed":0});
    assert_eq!(node["extraFills"], json!([noise, pattern]));
    // Canvas2D would fail on one in `fill`; what is in `extraFills` it is known to leave out.
    let mesh = json!({"type":"mesh","points":[[0.0,0.0,"#fff"],[1.0,0.0,"#000"],[0.0,1.0,"#f00"]]});
    for paint in [noise, pattern, mesh] {
        let (fill, extra) = scene_fills(&paint);
        assert_eq!((fill, extra), (json!("transparent"), json!([paint])));
    }
    for effect in [
        json!({"type":"texture","size":4}),
        json!({"type":"texture","size":101,"radius":1}),
        json!({"type":"texture","size":4,"radius":51}),
        json!({"type":"halftone"}),
        json!({"type":"halftone","size":4,"radius":1}),
        json!({"type":"halftone","size":4,"colors":["#000","#fff","#f00"]}),
        json!({"type":"dither","size":4,"colors":["#000"]}),
        json!({"type":"dither","size":4,"colors":["#000","white"]}),
        json!({"type":"blur","radius":4,"size":2}),
        json!({"type":"blur","radius":[0,4,8]}),
        json!({"type":"blur","radius":[0,251]}),
        json!({"type":"blur","radius":[0,4],"angle":361}),
        json!({"type":"blur","radius":[0,4],"depth":1}),
        json!({"type":"texture","size":4,"radius":[0,4]}),
        json!({"type":"halftone","size":4,"angle":4}),
        json!({"type":"glass","radius":[0,4]}),
        json!({"type":"glass","size":4}),
        json!({"type":"glass","depth":201}),
        json!({"type":"glass","refraction":1.1}),
        json!({"type":"glass","lightAngle":-361}),
    ] {
        assert!(
            rejected("rectangle", json!({ "effects": [effect] })),
            "{effect}"
        );
    }
}

#[test]
fn a_node_has_one_blur_and_one_backdrop() {
    let blur = |radius: Value| json!({"type":"blur","radius":radius});
    let backdrop = |radius: Value| json!({"type":"backdrop-blur","radius":radius});
    let glass = json!({"type":"glass"});
    for twice in [
        json!([blur(json!(4)), blur(json!([0, 4]))]),
        json!([backdrop(json!(4)), backdrop(json!([0, 4]))]),
        json!([backdrop(json!(4)), glass]),
        json!([glass, glass]),
    ] {
        assert!(rejected("rectangle", json!({"effects":twice})), "{twice}");
    }
    let both = json!([blur(json!([0, 4])), glass]);
    assert!(!rejected("rectangle", json!({"effects":both})));
    assert!(rejected("text", json!({"effects":both})));
}

#[test]
fn a_list_of_fills_is_the_bottom_one_and_those_over_it() {
    let red = json!({"type":"solid","color":"#f00","blendMode":"multiply"});
    for (fill, bottom, over) in [
        (json!([]), json!("transparent"), Value::Null),
        (json!(["#fff"]), json!("#fff"), Value::Null),
        (
            json!(["#fff", "#0003", red]),
            json!("#fff"),
            json!(["#0003", red]),
        ),
        // Canvas2D would draw the bottom one as any other.
        (
            json!([red, "#fff"]),
            json!("transparent"),
            json!([red, "#fff"]),
        ),
        (
            json!({"type":"solid","color":"#ffffff","opacity":0.2}),
            json!("#ffffff33"),
            Value::Null,
        ),
    ] {
        assert_eq!(scene_fills(&fill), (bottom, over), "{fill}");
    }
    assert!(!rejected("rectangle", json!({"fill":vec!["#fff"; 8]})));
    let text =
        json!({"text":"x","fontId":"font_bundled","fontSize":12,"lineHeight":16,"fill":["#fff"]});
    assert!(rejected("text", text));
}

#[test]
fn gradients_run_where_css_puts_them() {
    let run = |fill: Value, size: [f64; 2]| {
        let Paint::Gradient(gradient) = serde_json::from_value(fill).unwrap() else {
            panic!()
        };
        gradient.run(size)
    };
    let near = |a: [f64; 2], b: [f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
    let Some(Run::Line { from, to }) = run(
        json!({"type":"linear","angle":90,"stops":[]}),
        [200.0, 100.0],
    ) else {
        panic!()
    };
    assert!(near(from, [0.0, 50.0]) && near(to, [200.0, 50.0]));
    let handles = json!({"type":"linear","from":[0.25,0],"to":[1,1],"stops":[]});
    let line = Run::Line {
        from: [50.0, 0.0],
        to: [200.0, 100.0],
    };
    assert_eq!(run(handles.clone(), [200.0, 100.0]), Some(line));
    assert_eq!(run(handles, [0.0, 0.0]), None, "a line without a length");
    // The farthest corner is on the last ring: 150 and 50 px from the center.
    for (kind, reach) in [("radial", 2f64.sqrt()), ("diamond", 2.0)] {
        let fill = json!({"type":kind,"center":[0.25,0.5],"stops":[]});
        let Some(Run::Rings { radii, center, .. }) = run(fill, [200.0, 100.0]) else {
            panic!()
        };
        assert!(near(center, [50.0, 50.0]) && near(radii, [150.0 * reach, 50.0 * reach]));
    }
}

fn first_node(props: Value) -> (Value, String) {
    let LayoutStep::Ready { scene } = compute(&input(props), &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let key = scene.provenance.source_scene_key.clone();
    (
        serde_json::to_value(scene).unwrap()["nodes"][0].clone(),
        key,
    )
}

#[test]
fn corner_smoothing_is_in_a_scene_only_where_it_shows() {
    let with = |smoothing: Value| json!({"radius":[4,0],"cornerSmoothing":smoothing});
    let (plain, key) = first_node(json!({"radius":[4,0]}));
    assert!(plain.get("cornerSmoothing").is_none());
    // Absent, null and 0 are the same scene, byte for byte, under the same key.
    for none in [json!(null), json!(0), json!(0.0)] {
        assert_eq!(first_node(with(none)), (plain.clone(), key.clone()));
    }
    let (smooth, other) = first_node(with(json!(0.5)));
    assert_eq!(smooth["cornerSmoothing"], 0.5);
    assert_ne!(other, key);
    let mut rest = smooth;
    rest.as_object_mut().unwrap().remove("cornerSmoothing");
    assert_eq!(rest, plain);
    // Square corners have nothing to smooth.
    let (square, _) = first_node(json!({"cornerSmoothing":1}));
    assert_eq!(square, first_node(json!({})).0);
    for bad in [json!(-0.1), json!(1.5)] {
        let error = compute(&input(with(bad)), &MeasureCache::new()).unwrap_err();
        assert_eq!(error.message, "Invalid corner smoothing");
    }
}

fn text_node(look: Value) -> Value {
    let mut props = json!({"text":"x","fontId":"f","fontSize":12,"lineHeight":16,"visible":false});
    let look = look.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(look);
    // Hidden, so that nothing has to be measured.
    let i: LayoutInput = serde_json::from_value(
        json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f",
        "viewport":{"width":200,"height":120},"nodes":[
            {"id":"f","parentId":null,"kind":"frame","props":{}},
            {"id":"n","parentId":"f","kind":"text","props":props}]}),
    )
    .unwrap();
    let LayoutStep::Ready { scene } = compute(&i, &MeasureCache::new()).unwrap() else {
        panic!()
    };
    serde_json::to_value(scene).unwrap()["nodes"][1].clone()
}

/// `stroke` and `shadow` mean the box to a renderer that does not know those of a text.
#[test]
fn a_text_has_scene_fields_of_its_own() {
    let plain = text_node(json!({}));
    let sweep = json!({"type":"linear","angle":90.0,"stops":[[0.0,"#000"],[1.0,"#fff"]]});
    let n = text_node(json!({"stroke":{"color":sweep,"width":[2]},
        "shadow":[{"y":4,"color":"#0004"}],"fill":sweep}));
    assert_eq!(
        n["textStroke"],
        json!({"paint":sweep,"width":2.0,"align":"outside"})
    );
    assert_eq!(n["textShadow"][0]["y"], 4.0);
    assert_eq!(n["fill"], sweep);
    let none = text_node(json!({"stroke":{"color":"#000","width":0},"shadow":[]}));
    assert_eq!(none, plain);
    for n in [n, plain] {
        for field in ["stroke", "extraStrokes", "shadow"] {
            assert!(n.get(field).is_none(), "{field}: {n}");
        }
    }
}

#[test]
fn a_painted_stroke_has_its_paint_and_the_mean_of_it() {
    let sweep = json!({"type":"linear","angle":90.0,"stops":[[0.0,"#f00"],[1.0,"#00f8"]]});
    let props = json!({"stroke":{"color":sweep,"width":[1,2],"align":"outside"}});
    let LayoutStep::Ready { scene } = compute(&input(props), &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let stroke = &serde_json::to_value(scene).unwrap()["nodes"][0]["stroke"];
    assert_eq!(stroke["paint"], sweep);
    assert_eq!(stroke["width"], json!([1.0, 2.0, 1.0, 2.0]));
    // Premultiplied: red counts for 1 of 1.53, blue for 0.53.
    assert_eq!(
        stroke["color"],
        json!(["#a60059c4", "#a60059c4", "#a60059c4", "#a60059c4"])
    );
}

/// Whoever loads images for a scene asks the nodes.
#[test]
fn a_node_names_the_images_of_all_its_paints() {
    let image = |id: &str| json!({"type":"image","assetId":id});
    let props = json!({"fill":image("a"),
        "stroke":[{"color":image("b")},{"color":"#000"},{"color":image("c")}]});
    let LayoutStep::Ready { scene } = compute(&input(props), &MeasureCache::new()).unwrap() else {
        panic!()
    };
    let named: Vec<_> = scene.nodes[0].paint_assets().collect();
    assert_eq!(named, ["a", "b", "c"]);
    let text = text_node(json!({"fill":image("a"),"stroke":{"color":image("b")}}));
    let text: SceneNode = serde_json::from_value(text).unwrap();
    assert!(text.paint_assets().eq(["a", "b"]));
    let icon = json!({"viewBox":[0,0,24,24],"parts":[],"fill":image("c"),
        "stroke":{"color":image("d")}});
    let mut icon = json!({"vector":icon});
    icon.as_object_mut()
        .unwrap()
        .extend(text_node(json!({})).as_object().unwrap().clone());
    let icon: SceneNode = serde_json::from_value(icon).unwrap();
    assert!(icon.paint_assets().eq(["c", "d"]));
}
