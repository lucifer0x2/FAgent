//! `op` of a path's entries, `taper` of a stroke and `textPath`, from the authored props to the scene.
use fagent_layout::*;
use serde_json::{Value, json};

/// Every glyph is 10 px wide.
struct Measurer;
impl TextMeasurer for Measurer {
    fn measure(&mut self, r: &MeasureRequest) -> Result<Measurement, LayoutError> {
        assert_eq!(r.width, None, "it is one line");
        let width = 10 * r.text.chars().count();
        let line = json!({"text":r.text,"x":0,"y":20,"width":width});
        let all = json!({"width":width,"height":r.line_height,"lines":[line],"ascent":21});
        Ok(serde_json::from_value(all).unwrap())
    }
}

fn with(kind: &str, base: Value, props: Value) -> Result<Scene, LayoutError> {
    let mut all = base.as_object().unwrap().clone();
    all.extend(props.as_object().unwrap().clone());
    all.retain(|_, value| !value.is_null());
    let nodes = json!([{"id":"f","kind":"frame","props":{"layout":{"mode":"column"}}},
        {"id":"n","parentId":"f","kind":kind,"props":all}]);
    let fonts = json!([{"id":"font_bundled","family":"Noto Sans","hash":"h","url":""}]);
    let input = json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"f",
        "viewport":{"width":300,"height":200},"nodes":nodes,"fonts":fonts});
    compute_with_measurer(&serde_json::from_value(input).unwrap(), &mut Measurer)
}

fn text(props: Value) -> Result<Scene, LayoutError> {
    let base = json!({"width":200,"height":100,"text":"Round","fontSize":20,"lineHeight":28});
    with("text", base, props)
}

fn vector(props: Value) -> Result<Scene, LayoutError> {
    with("vector", json!({"path":"M0 0h24v24z"}), props)
}

fn field(scene: &Scene, name: &str) -> Value {
    serde_json::to_value(&scene.nodes[1]).unwrap()[name].take()
}

fn refusal(result: Result<Scene, LayoutError>) -> String {
    result.map(|_| ()).unwrap_err().message
}

#[test]
fn a_text_begins_on_its_path_where_it_is_aligned() {
    let begin = |props: Value| {
        let scene = text(props).unwrap();
        assert!(scene.diagnostics.is_empty(), "{:?}", scene.diagnostics);
        field(&scene, "textPath")
    };
    let line = "M10 50h160";
    assert_eq!(
        begin(json!({"textPath":{"path":line}})),
        json!({"path":line,"offset":0.0,"bounds":{"x":10.0,"y":50.0,"width":160.0,"height":0.0}})
    );
    // The text is 50 px long.
    let offset = |align: &str, start: Value| {
        let path = json!({"path":line,"start":start});
        begin(json!({"textAlign":align,"textPath":path}))["offset"].clone()
    };
    assert_eq!(offset("left", json!(0.25)), 40.0);
    assert_eq!(offset("center", json!(null)), 55.0);
    assert_eq!(offset("center", json!(0.25)), 75.0);
    assert_eq!(offset("right", json!(0.25)), 110.0);
    // Its box stays, and what draws it straight has it in there.
    let scene = text(json!({"textAlign":"right","textPath":{"path":line}})).unwrap();
    assert_eq!(scene.nodes[1].bounds.height, 100.0);
    assert_eq!(scene.nodes[1].lines[0].x, 150.0);
}

#[test]
fn a_view_box_places_the_path_as_that_of_a_vector() {
    let path = json!({"path":"M0 5h20","viewBox":[20, 5]});
    let scene = text(json!({"textAlign":"center","textPath":path})).unwrap();
    let path = field(&scene, "textPath");
    assert_eq!(path["viewBox"], json!([0.0, 0.0, 20.0, 5.0]));
    // Ten times as large, centered in 200 × 100.
    let bounds = json!({"x":0.0,"y":75.0,"width":200.0,"height":0.0});
    assert_eq!((&path["bounds"], &path["offset"]), (&bounds, &json!(75.0)));
    let node = &scene.nodes[1];
    let at = node
        .text_path
        .as_ref()
        .unwrap()
        .place(&node.bounds)
        .unwrap();
    assert_eq!(at.as_coeffs(), [10.0, 0.0, 0.0, 10.0, 0.0, 25.0]);
}

#[test]
fn a_text_longer_than_its_path_is_reported() {
    let long = |align: &str| {
        let path = json!({"path":"M0 50h30"});
        let scene = text(json!({"textAlign":align,"textPath":path})).unwrap();
        let [said] = &scene.diagnostics[..] else {
            panic!("{:?}", scene.diagnostics);
        };
        assert!(
            said.starts_with(
                "TEXT_PATH_TOO_SHORT node=n the text is 50 px long and textPath has 30"
            ),
            "{said}"
        );
        field(&scene, "textPath")["offset"].clone()
    };
    assert_eq!((long("left"), long("center")), (json!(0.0), json!(-10.0)));
}

#[test]
fn what_a_text_on_a_path_cannot_have_is_refused() {
    let refused = |props: Value, words: &str| {
        let mut all = json!({"textPath":{"path":"M0 50h100"}});
        all.as_object_mut()
            .unwrap()
            .extend(props.as_object().unwrap().clone());
        let message = refusal(text(all));
        assert!(message.contains(words), "{message}");
    };
    refused(json!({"width":"hug"}), "needs a width and a height");
    refused(json!({"height":null}), "needs a width and a height");
    refused(json!({"text":"a\nb"}), "one line");
    refused(json!({"maxLines":1}), "no maxLines");
    refused(json!({"textDecoration":"underline"}), "textDecoration");
    refused(json!({"textPath":{"path":"M0 0"}}), "needs a length");
    refused(json!({"textPath":{"path":"0 0"}}), "must start with M");
    refused(json!({"textPath":{"path":"M0 0h9","start":1.5}}), "0 to 1");
    refused(
        json!({"textPath":{"path":"M0 0h9","viewBox":[0, 5]}}),
        "viewBox takes",
    );
    let long = format!("M0 0{}", "h1".repeat(1100));
    refused(json!({"textPath":{"path":long}}), "it takes 2048");
    assert!(text(json!({"textPath":{"path":"M0 0h9"},"textDecoration":"none"})).is_ok());
}

#[test]
fn a_taper_is_in_the_scene_where_it_changes_the_width() {
    let stroke = |stroke: Value| {
        field(&vector(json!({"stroke":stroke})).unwrap(), "vector")["stroke"].take()
    };
    let taper = json!([1.0, 0.25]);
    assert_eq!(
        stroke(json!({"color":"#111","taper":taper}))["taper"],
        taper
    );
    assert!(
        stroke(json!({"color":"#111","taper":[1, 1]}))
            .get("taper")
            .is_none()
    );
    // An entry takes the vector's, and an even one of its own instead.
    let path = json!([{"d":"M0 0h9"}, {"d":"M0 0h9","stroke":{"taper":[1, 1]}},
        {"d":"M0 0h9","stroke":{"taper":[1, 1],"dash":[2, 2]}}]);
    let scene = vector(json!({"path":path,"stroke":{"color":"#111","taper":taper}})).unwrap();
    let vector = scene.nodes[1].vector.as_ref().unwrap();
    let tapers: Vec<_> = vector
        .paints()
        .map(|part| part.stroke.unwrap().taper)
        .collect();
    assert_eq!(tapers, [Some([1.0, 0.25]), None, None]);
}

#[test]
fn a_taper_with_a_dash_or_without_a_width_is_refused() {
    let refused = |props: Value| refusal(vector(props));
    let both = json!({"stroke":{"color":"#111","taper":[1, 0],"dash":[2, 2]}});
    assert!(refused(both).contains("no dash"));
    let path = json!([{"d":"M0 0h9","stroke":{"dash":[2, 2]}}]);
    let entry = json!({"path":path,"stroke":{"color":"#111","taper":[1, 0]}});
    assert!(refused(entry).contains("no dash"));
    for taper in [json!([0, 0]), json!([0, 1.5]), json!([-1, 1])] {
        let stroke = json!({"stroke":{"color":"#111","taper":taper}});
        assert!(refused(stroke).contains("Invalid vector stroke"));
    }
}

#[test]
fn entries_that_are_joined_have_nothing_of_their_own() {
    let path = json!([{"d":"M0 0h9v9z"}, {"d":"M2 2h9v9z","op":"subtract","fillRule":"evenodd"}]);
    let scene = vector(json!({"path":path,"fill":"#111"})).unwrap();
    assert_eq!(field(&scene, "vector")["parts"], path);
    assert!(scene.nodes[1].vector.as_ref().unwrap().is_joined());
    let refused = |more: Value| {
        let mut all = json!({"path":path});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let message = refusal(vector(all));
        assert!(message.contains("op joins"), "{message}");
    };
    refused(json!({"stroke":{"color":"#111"}}));
    refused(json!({"path":[{"d":"M0 0h9v9z","op":"intersect"}]}));
    for own in [
        json!({"fill":"#111"}),
        json!({"opacity":0.5}),
        json!({"stroke":"none"}),
    ] {
        let mut entry = json!({"d":"M0 0h9v9z"});
        entry
            .as_object_mut()
            .unwrap()
            .extend(own.as_object().unwrap().clone());
        refused(json!({"path":[entry, {"d":"M0 0h4v4z","op":"union"}]}));
    }
}
