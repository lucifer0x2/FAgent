//! `fontFeatures`, `fontVariations` and `textDecoration` with a look of its own, from the authored
//! props to the measure request and the scene.
use fagent_layout::*;
use serde_json::{Value, json};

fn input(text: Value) -> LayoutInput {
    let mut props = json!({"width":"hug","height":"hug","text":"Total 1,204","fontSize":20,
        "lineHeight":28,"textDecoration":"underline","letterSpacing":0.5});
    let more = text.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(more);
    let nodes = json!([{"id":"f","kind":"frame","props":{"layout":{"mode":"column"}}},
        {"id":"t","parentId":"f","kind":"text","props":props}]);
    let fonts = json!([{"id":"font_bundled","family":"Noto Sans","hash":"h","url":""}]);
    serde_json::from_value(
        json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f",
        "viewport":{"width":300,"height":200},"nodes":nodes,"fonts":fonts}),
    )
    .unwrap()
}

/// The first request a layout of `text` makes.
fn request(text: Value) -> MeasureRequest {
    match compute(&input(text), &MeasureCache::new()).unwrap() {
        LayoutStep::Pending { mut requests } => requests.remove(0),
        LayoutStep::Ready { .. } => panic!("nothing is measured yet"),
    }
}

/// Knows features and axes when it is `true`, as the native measurer does.
struct Measurer(bool);
impl TextMeasurer for Measurer {
    fn measure(&mut self, r: &MeasureRequest) -> Result<Measurement, LayoutError> {
        let mut line = json!({"text":r.text,"x":0,"y":20,"width":90});
        if self.0 && r.ink_band.is_some() {
            line["gaps"] = json!([[10, 14.5]]);
        }
        let measured = json!({"width":90,"height":r.line_height,"lines":[line],"ascent":21,
            "typed":self.0,"gaps":self.0});
        Ok(serde_json::from_value(measured).unwrap())
    }
}

fn scene(text: Value) -> Scene {
    compute_with_measurer(&input(text), &mut Measurer(true)).unwrap()
}

fn decoration(text: Value) -> Value {
    serde_json::to_value(&scene(text).nodes[1].decoration).unwrap()
}

/// Keys and bytes as they were before there were settings.
#[test]
fn text_without_settings_keeps_its_keys_and_bytes() {
    for none in [json!({}), json!({"fontFeatures":{},"fontVariations":{}})] {
        assert_eq!(
            request(none.clone()).key,
            "de35d9926d95619dd3925e0fb51303d96e28fb6ef97afc8c0963d91d24722f1b"
        );
        let scene = scene(none);
        assert_eq!(
            scene.provenance.source_scene_key,
            "bb27ecc0e956f2ad2482da67c6445ef0199c6e828de3f4562d9ca3b7a70a0d5e"
        );
        assert_eq!(
            serde_json::to_string(&scene.nodes[1]).unwrap(),
            r##"{"id":"t","effectiveTheme":"default","parentId":"f","kind":"text","bounds":{"x":0.0,"y":0.0,"width":90.0,"height":28.0},"lines":[{"text":"Total 1,204","x":0.0,"y":20.0,"width":90.0}],"fontId":"font_bundled","fontSize":20.0,"lineHeight":28.0,"letterSpacing":0.5,"decoration":{"line":"underline","offset":1.0,"thickness":2.0},"fill":"#182230","assetId":null,"fit":"contain","opacity":1.0,"clip":false,"radius":0.0,"crop":null}"##
        );
    }
}

#[test]
fn settings_reach_the_request_and_the_scene() {
    let set = json!({"fontFeatures":{"tnum":1,"liga":0},"fontVariations":{"wdth":85}});
    let asked = request(set.clone());
    let sent = serde_json::to_value(&asked).unwrap();
    assert_eq!(sent["fontFeatures"], json!({"liga":0,"tnum":1}));
    assert_eq!(sent["fontVariations"], json!({"wdth":85.0}));
    let keys = [
        json!({}),
        json!({"fontFeatures":{"tnum":1}}),
        json!({"fontFeatures":{"tnum":0}}),
        json!({"fontVariations":{"wdth":85}}),
        json!({"fontVariations":{"wdth":86}}),
        set.clone(),
    ]
    .map(|text| request(text).key);
    let apart: std::collections::BTreeSet<_> = keys.iter().collect();
    assert_eq!(apart.len(), keys.len());

    let scene = scene(set);
    let node = serde_json::to_value(&scene.nodes[1]).unwrap();
    assert_eq!(node["fontFeatures"], json!({"liga":0,"tnum":1}));
    assert_eq!(node["fontVariations"], json!({"wdth":85.0}));
    assert!(scene.diagnostics.is_empty());
}

#[test]
fn a_measurer_that_does_not_know_settings_is_reported() {
    let said = |text: Value| {
        let input = input(text);
        compute_with_measurer(&input, &mut Measurer(false))
            .unwrap()
            .diagnostics
    };
    assert!(said(json!({"textDecoration":{"line":"underline","style":"wavy"}})).is_empty());
    for text in [
        json!({"fontFeatures":{"tnum":1}}),
        json!({"fontVariations":{"wdth":85}}),
        json!({"textDecoration":{"line":"underline","skipInk":true}}),
    ] {
        let said = said(text);
        assert_eq!(said.len(), 1);
        assert!(
            said[0].starts_with("TEXT_FEATURES_UNAVAILABLE node=t: "),
            "{said:?}"
        );
    }
}

/// Glyphs set with them would not fit the lines, which were measured without them.
#[test]
fn a_scene_has_the_settings_its_lines_were_measured_with() {
    let set = json!({"fontFeatures":{"tnum":1},"fontVariations":{"wdth":85},
        "textDecoration":{"line":"underline","style":"wavy","skipInk":true}});
    let settings = |knows: bool| {
        let scene = compute_with_measurer(&input(set.clone()), &mut Measurer(knows)).unwrap();
        let node = serde_json::to_value(&scene.nodes[1]).unwrap();
        assert_eq!(node["decoration"]["style"], "wavy");
        [&node["fontFeatures"], &node["fontVariations"]].map(|tags| !tags.is_null())
    };
    assert_eq!((settings(true), settings(false)), ([true; 2], [false; 2]));
}

#[test]
fn what_the_face_does_not_have_is_said() {
    struct Lacking;
    impl TextMeasurer for Lacking {
        fn measure(&mut self, _: &MeasureRequest) -> Result<Measurement, LayoutError> {
            Ok(Measurement {
                typed: true,
                missing_axes: vec!["GRAD".into(), "slnt".into()],
                missing_features: vec!["ss07".into()],
                ..Measurement::default()
            })
        }
    }
    let input = input(json!({"fontFeatures":{"ss07":1}}));
    let said = compute_with_measurer(&input, &mut Lacking)
        .unwrap()
        .diagnostics;
    assert_eq!(said.len(), 2);
    assert!(said[0].starts_with("FONT_AXIS_MISSING node=t font=font_bundled: "));
    assert!(said[0].contains("GRAD, slnt"));
    assert!(said[1].starts_with("FONT_FEATURE_MISSING node=t font=font_bundled: "));
    assert!(said[1].contains("ss07"));
}

/// A list of these texts is longer than that of a scene's diagnostics. It must not push the one that
/// says that something is wrong off it.
#[test]
fn what_many_texts_have_in_common_is_said_once() {
    struct Face(bool);
    impl TextMeasurer for Face {
        fn measure(&mut self, r: &MeasureRequest) -> Result<Measurement, LayoutError> {
            let missing = |tag: &&String| tag.starts_with("ss");
            Ok(Measurement {
                typed: self.0,
                missing_features: match self.0 {
                    true => r.font_features.keys().filter(missing).cloned().collect(),
                    false => Vec::new(),
                },
                missing: r
                    .text
                    .contains('\u{2603}')
                    .then_some(0x2603)
                    .into_iter()
                    .collect(),
                ..Measurement::default()
            })
        }
    }
    let mut many = input(json!({"fontFeatures":{"ss07":1,"tnum":1}}));
    let text = many.nodes.remove(1);
    let copy = |id: String, look: fn(&mut Props)| {
        let mut copy = text.clone();
        copy.id = id;
        look(&mut copy.props);
        copy
    };
    many.nodes
        .extend((0..25).map(|i| copy(format!("t{i}"), |_| ())));
    many.nodes.push(copy("two".into(), |p| {
        p.font_features.as_mut().unwrap().insert("ss19".into(), 1);
    }));
    many.nodes.push(copy("snow".into(), |p| {
        p.text = Some("\u{2603}".into());
        p.font_features = None;
    }));
    let said = |knows: bool| {
        let scene = compute_with_measurer(&many, &mut Face(knows)).unwrap();
        scene.diagnostics
    };
    let [snow, of_all, of_one] = &said(true)[..] else {
        panic!("{:?}", said(true));
    };
    assert!(snow.starts_with("MISSING_GLYPH node=snow "), "{snow}");
    assert_eq!(
        of_all,
        "FONT_FEATURE_MISSING node=t0 font=font_bundled: the face has no feature ss07; it changes \
         nothing in 26 texts (t0, t1, t2, t3, t4, …)"
    );
    assert_eq!(
        of_one,
        "FONT_FEATURE_MISSING node=two font=font_bundled: the face has no feature ss19; it changes \
         nothing"
    );
    let [unset, snow] = &said(false)[..] else {
        panic!("{:?}", said(false));
    };
    assert_eq!(
        unset,
        "TEXT_FEATURES_UNAVAILABLE node=t0: measurer does not apply fontFeatures in 26 texts \
         (t0, t1, t2, t3, t4, …); drawn without"
    );
    assert!(snow.starts_with("MISSING_GLYPH node=snow "), "{snow}");
}

/// The numbers are those Chromium 156 draws at this size of text.
#[test]
fn a_decoration_has_the_size_of_its_style() {
    let of = |look: Value| decoration(json!({"textDecoration":look,"fontSize":16}));
    let line = json!({"line":"underline","offset":1.0,"thickness":1.0});
    assert_eq!(of(json!("underline")), line);
    assert_eq!(of(json!({"line":"underline"})), line);
    assert_eq!(of(json!({"line":"underline","style":"solid"})), line);
    assert_eq!(of(json!("none")), Value::Null);
    assert_eq!(of(json!({"line":"none","style":"wavy"})), Value::Null);
    let double = json!({"line":"underline","offset":1.0,"thickness":1.0,"style":"double"});
    assert_eq!(of(json!({"line":"underline","style":"double"})), double);
    for (style, thickness) in [("dotted", 2.0), ("dashed", 2.0), ("wavy", 1.6_f32)] {
        let drawn = json!({"line":"underline","offset":1.0,"thickness":thickness,"style":style});
        assert_eq!(of(json!({"line":"underline","style":style})), drawn);
    }
    let own = json!({"line":"underline","thickness":3.5,"offset":-2,"color":"#ff0000"});
    let drawn = json!({"line":"underline","offset":-2.0,"thickness":3.5,"color":"#ff0000"});
    assert_eq!(of(own), drawn);
    // The top of the line follows its thickness.
    let thick = of(json!({"line":"underline","thickness":5}));
    assert_eq!(
        (&thick["offset"], &thick["thickness"]),
        (&json!(3.0), &json!(5.0))
    );
    let through = of(json!({"line":"line-through","thickness":4}));
    assert_eq!(
        through["offset"],
        json!(-9.0),
        "a third of the ascent, and half of the line"
    );
    assert_eq!(of(json!({"line":"underline","thickness":0})), Value::Null);
}

#[test]
fn room_for_ink_is_asked_for_and_kept_in_the_lines() {
    let skip = |more: Value| {
        let mut look = json!({"line":"underline","skipInk":true});
        look.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"textDecoration":look})
    };
    let band = |more: Value| request(skip(more)).ink_band;
    let of = |top, bottom, reach| Some(InkBand { top, bottom, reach });
    // 2 px thick, 1 px down: half a px of ink on either side does not count.
    assert_eq!(band(json!({})), of(1.5, 2.5, 2.0));
    assert_eq!(band(json!({"style":"double"})), of(1.5, 5.5, 2.0));
    assert_eq!(
        band(json!({"thickness":0.5,"offset":4})),
        of(4.25, 4.25, 0.5)
    );
    assert_eq!(
        band(json!({"thickness":40,"offset":4})),
        of(4.5, 43.5, 13.0)
    );
    let wavy = band(json!({"style":"wavy"})).unwrap();
    // Its middle is 3.5 px below the top, and it goes 7.5 / 2√3 + 1 px up and down from there.
    assert!(
        (wavy.top - 1.835).abs() < 0.01 && (wavy.bottom - 7.165).abs() < 0.01,
        "{wavy:?}"
    );
    assert_eq!(band(json!({"skipInk":false})), None);
    assert_eq!(band(json!({"line":"line-through"})), None);
    assert_ne!(request(skip(json!({}))).key, request(json!({})).key);

    let lines = |text| serde_json::to_value(&scene(text).nodes[1].lines).unwrap();
    assert_eq!(lines(skip(json!({})))[0]["gaps"], json!([[10.0, 14.5]]));
    assert!(lines(json!({}))[0].get("gaps").is_none());
}

#[test]
fn bad_settings_are_layout_errors() {
    let many = |n: usize| -> Value { (0..n).map(|i| (format!("ss{i:02}"), json!(1))).collect() };
    let fails = |text: Value| {
        let Ok(input) = serde_json::from_value::<Props>(text.clone()) else {
            return;
        };
        let mut whole = self::input(json!({}));
        whole.nodes[1].props = input;
        let error = compute(&whole, &MeasureCache::new()).unwrap_err();
        assert_eq!(error.code, "LAYOUT_INVALID", "{text}");
    };
    for bad in [
        json!({"fontFeatures":{"tn":1}}),
        json!({"fontFeatures":{"tnüm":1}}),
        json!({"fontFeatures":{"tnum":256}}),
        json!({"fontFeatures":many(17)}),
        json!({"fontVariations":{"wght":500}}),
        json!({"fontVariations":{"ital":1}}),
        json!({"fontVariations":{"opsz":12}}),
        json!({"fontVariations":many(9)}),
        json!({"textDecoration":"wavy"}),
        json!({"textDecoration":{"line":"overline"}}),
        json!({"textDecoration":{"line":"underline","thickness":-1}}),
        json!({"textDecoration":{"line":"underline","offset":1001}}),
        json!({"textDecoration":{"line":"underline","color":"red"}}),
    ] {
        assert!(
            serde_json::from_value::<Props>(bad.clone()).is_ok(),
            "{bad}"
        );
        fails(bad);
    }
    let style = json!({"textDecoration":{"line":"underline","style":"curly"}});
    assert!(serde_json::from_value::<Props>(style).is_err());
}
