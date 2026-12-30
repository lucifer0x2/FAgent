//! `maxLines` / `textOverflow` in layout: the cut a measurer may leave undone (Task 50).
use super::*;
use serde_json::{Value, json};

/// Returns four lines whatever the request asks, like the Chromium export measurer.
struct FourLines(Vec<MeasureRequest>);
impl TextMeasurer for FourLines {
    fn measure(&mut self, request: &MeasureRequest) -> Result<Measurement, LayoutError> {
        self.0.push(request.clone());
        let lines = [40.0, 90.0, 60.0, 120.0]
            .iter()
            .enumerate()
            .map(|(i, width)| TextLine {
                text: format!("line {i}"),
                x: 0.0,
                y: 18.0 + i as f32 * 24.0,
                width: *width,
                ink_bounds: None,
                gaps: Box::default(),
            })
            .collect();
        Ok(Measurement {
            width: 120.0,
            height: 96.0,
            lines,
            ascent: 15.0,
            ..Measurement::default()
        })
    }
}

fn input(text_props: Value) -> LayoutInput {
    let mut props = json!({"width":"hug","height":"hug","text":"a b c d","lineHeight":24});
    props
        .as_object_mut()
        .unwrap()
        .extend(text_props.as_object().unwrap().clone());
    serde_json::from_value(
        json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f",
        "viewport":{"width":300,"height":200},"nodes":[
        {"id":"f","kind":"frame","props":{"layout":{"mode":"column"}}},
        {"id":"t","parentId":"f","kind":"text","props":props}],
        "fonts":[{"id":"font_bundled","family":"Noto Sans","hash":"h","url":"/font.ttf"}]}),
    )
    .unwrap()
}

fn text_node(scene: &Scene) -> &SceneNode {
    scene.nodes.iter().find(|n| n.id == "t").unwrap()
}

#[test]
fn layout_cuts_lines_a_measurer_left_and_hugs_the_kept_ones() {
    let mut m = FourLines(Vec::new());
    let scene = compute_with_measurer(&input(json!({"maxLines":2})), &mut m).unwrap();
    let t = text_node(&scene);
    assert_eq!(t.lines.len(), 2);
    assert_eq!((t.bounds.width, t.bounds.height), (90.0, 48.0));
    assert!(scene.diagnostics.is_empty(), "{:?}", scene.diagnostics);
    assert!(
        m.0.iter()
            .all(|r| r.max_lines == Some(2) && r.text_overflow.is_none())
    );

    let mut m = FourLines(Vec::new());
    let scene = compute_with_measurer(
        &input(json!({"maxLines":2,"textOverflow":"ellipsis"})),
        &mut m,
    )
    .unwrap();
    assert_eq!(text_node(&scene).lines.len(), 2);
    assert!(
        m.0.iter()
            .all(|r| r.text_overflow.as_deref() == Some("ellipsis"))
    );
    assert_eq!(
        scene.diagnostics,
        [
            "TEXT_ELLIPSIS_UNAVAILABLE node=t: measurer does not apply textOverflow:ellipsis; lines clipped at maxLines"
        ]
    );
}

#[test]
fn limits_above_the_line_count_and_overflow_without_max_lines_change_nothing() {
    let mut m = FourLines(Vec::new());
    let scene = compute_with_measurer(
        &input(json!({"maxLines":10,"textOverflow":"ellipsis"})),
        &mut m,
    )
    .unwrap();
    let t = text_node(&scene);
    assert_eq!((t.lines.len(), t.bounds.height), (4, 96.0));
    assert!(scene.diagnostics.is_empty());
    let mut m = FourLines(Vec::new());
    let scene = compute_with_measurer(&input(json!({"textOverflow":"ellipsis"})), &mut m).unwrap();
    assert_eq!(text_node(&scene).lines.len(), 4);
    assert!(
        m.0.iter()
            .all(|r| r.max_lines.is_none() && r.text_overflow.is_none())
    );
}

#[test]
fn invalid_limits_are_layout_errors() {
    for bad in [
        json!({"maxLines":0}),
        json!({"maxLines":10001}),
        json!({"textOverflow":"fade"}),
    ] {
        let error = compute(&input(bad), &MeasureCache::new()).unwrap_err();
        assert_eq!(error.code, "LAYOUT_INVALID");
    }
    let wrong_type = serde_json::from_value::<Props>(json!({"maxLines":1.5}));
    assert!(wrong_type.is_err());
}

#[test]
fn absent_keys_keep_props_and_requests_byte_identical() {
    let props = serde_json::to_value(Props::default()).unwrap();
    assert!(props.get("maxLines").is_none() && props.get("textOverflow").is_none());
    let LayoutStep::Pending { requests } =
        compute(&input(json!({})), &MeasureCache::new()).unwrap()
    else {
        panic!("must be pending")
    };
    let json = serde_json::to_string(&requests[0]).unwrap();
    assert!(!json.contains("maxLines") && !json.contains("textOverflow"));
    // `clip` is the default and never reaches the measurer.
    let LayoutStep::Pending { requests: clip } = compute(
        &input(json!({"maxLines":2,"textOverflow":"clip"})),
        &MeasureCache::new(),
    )
    .unwrap() else {
        panic!("must be pending")
    };
    assert!(clip[0].text_overflow.is_none());
    assert_ne!(clip[0].key, requests[0].key);
}
