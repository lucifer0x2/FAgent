//! Drawings built by hand and what they become. Every result is checked as a commit checks it, and
//! many are compared with the drawing: what is painted at places all over the view box, once as the
//! file says and once as layout gives the props to the painters.
use super::*;
use fagent_layout::{compute, FillRule, LayoutInput, LayoutStep, MeasureCache, VectorFill};
use fagent_scene_input::validate::resolved_nodes;
use fagent_scene_input::Snapshot;
use fagent_vector::kurbo::{flatten, BezPath, Cap, Join, PathEl, Point, Rect, Shape as _};
use fagent_vector::{limits::MAX_SCENE_DASHES, scan, Dashes, Outline, StrokeStyle, MITER_LIMIT};

const CHECK: &str = "M20 6 9 17l-5-5";
const HOUSE: &str = "M3 10 12 3l9 7v11H3z";
/// Boxes that overlap; the second turns the other way.
const LEFT: &str = "M2 2h12v12H2z";
const RIGHT_BACK: &str = "M8 8v12h12V8z";
/// A box beside `LEFT`.
const BESIDE: &str = "M16 2v5h5V2z";

fn literal(hex: &str) -> Color {
    Color::Literal(hex.into())
}

fn ink(color: Color, opacity: f64) -> Ink {
    Ink { color, opacity }
}

fn shape(d: &str, fill: Option<Color>, stroke: Option<Color>) -> Shape {
    let stroke = stroke.map(|color| Stroke {
        ink: ink(color, 1.0),
        width: 2.0,
        cap: "round",
        join: "round",
        dash: None,
    });
    Shape {
        d: d.into(),
        fill: fill.map(|color| ink(color, 1.0)),
        stroke,
        even_odd: false,
        opacity: 1.0,
    }
}

fn filled(d: &str) -> Shape {
    shape(d, Some(Color::Current), None)
}

fn stroked(d: &str) -> Shape {
    shape(d, None, Some(Color::Current))
}

/// What Lucide, Heroicons and Tabler write for a dot in an outline icon.
fn dot(d: &str) -> Shape {
    shape(d, Some(Color::Current), Some(Color::Current))
}

fn drawing(shapes: Vec<Shape>) -> Drawing {
    Drawing {
        view_box: [0.0, 0.0, 24.0, 24.0],
        size: Some([24.0, 24.0]),
        opacity: 1.0,
        shapes,
    }
}

/// `drawing` with `own` as props, which a commit takes.
fn made(drawing: Drawing, own: Value) -> (Value, Option<Recolor>) {
    let made = props(drawing, own.as_object().unwrap()).unwrap_or_else(|e| panic!("{own}: {e}"));
    let made = (Value::Object(made.props), made.recolor);
    resolved(&made.0);
    made
}

fn icon(shapes: Vec<Shape>, own: Value) -> (Value, Option<Recolor>) {
    made(drawing(shapes), own)
}

fn refused(shapes: Vec<Shape>, own: Value) -> String {
    let made = props(drawing(shapes), own.as_object().unwrap());
    made.err().unwrap_or_else(|| panic!("accepted {own}"))
}

/// The props of a vector in a small project, checked and with references resolved.
fn resolved(props: &Value) -> Value {
    let color = |id: &str, value: &str| json!({"id":id,"name":id,"type":"color","value":value});
    let fill = |id: &str, value: Value| json!({"id":id,"name":id,"kind":"fill","value":value});
    let project = json!({
        "schemaVersion":4,"projectId":"project","slug":"fixture","name":"Fixture","revision":1,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"lifetime"},
        "tokens":[color("ink", "#111827"), color("pri", "#2563EB"),
            {"id":"thin","name":"thin","type":"dimension","value":1.5}],
        "styles":[fill("accent", json!({"tokenId":"pri"})), fill("fade", gradient())],
        "fonts":[],"assets":[],"nodes":[
            {"id":"page","kind":"page","parentId":null,"sortKey":0,"props":{}},
            {"id":"bar","kind":"frame","parentId":"page","sortKey":0,"props":{"width":390,"height":56}},
            {"id":"icon","kind":"vector","parentId":"bar","sortKey":0,"props":props}]});
    let project: Snapshot = serde_json::from_value(project).unwrap();
    match resolved_nodes(&project) {
        Ok(nodes) => nodes.into_iter().find(|n| n.id == "icon").unwrap().props,
        Err(e) => panic!("{props}: {:?} {}", e.field, e.message),
    }
}

fn gradient() -> Value {
    json!({"type":"linear","stops":[[0,"#FFFFFF"],[1,"#000000"]]})
}

/// Something painted: an outline to fill, by which rule, with which color and alpha.
struct Paint {
    outline: BezPath,
    ink: Rect,
    even_odd: bool,
    color: [f64; 4],
}

fn fill_paint(d: &str, even_odd: bool, color: &str, opacity: f64) -> Paint {
    // A fill closes what is open; `winding` does not.
    let path = scan(d).unwrap().outline;
    let subpaths = path
        .elements()
        .chunk_by(|_, next| !matches!(next, PathEl::MoveTo(_)));
    let closed = subpaths.flat_map(|subpath| subpath.iter().copied().chain([PathEl::ClosePath]));
    paint(closed.collect(), even_odd, rgba(color, opacity))
}

fn stroke_paint(d: &str, style: &StrokeStyle, color: &str, opacity: f64, view: &ViewBox) -> Paint {
    let path = scan(d).unwrap().outline;
    let stroke = Outline::stroke(&path, style, view, &mut MAX_SCENE_DASHES.clone());
    paint(stroke.path, false, rgba(color, opacity * stroke.alpha))
}

fn paint(outline: BezPath, even_odd: bool, color: [f64; 4]) -> Paint {
    // Lines, because `winding` can be wrong for curves that are their own mirror image.
    let mut lines = BezPath::new();
    flatten(&outline, 1e-3, |line| lines.push(line));
    Paint {
        ink: fagent_vector::ink(&outline).unwrap_or_default(),
        outline: lines,
        even_odd,
        color,
    }
}

fn rgba(hex: &str, opacity: f64) -> [f64; 4] {
    let part = |at: usize| match hex.get(at..at + 2) {
        Some(part) => f64::from(u8::from_str_radix(part, 16).unwrap()) / 255.0,
        None => 1.0,
    };
    [part(1), part(3), part(5), part(7) * opacity]
}

/// `paints` over each other at `SIDE` × `SIDE` places of `view`: premultiplied colors.
fn picture(paints: &[Paint], view: &ViewBox) -> Vec<[f64; 4]> {
    const SIDE: usize = 40;
    // Not on a grid that shapes could lie on.
    let place =
        |i: usize, start: f64, length: f64| start + length * (i as f64 + 0.4637) / SIDE as f64;
    let places = (0..SIDE * SIDE).map(|i| {
        let x = place(i % SIDE, view.x, view.width);
        Point::new(x, place(i / SIDE, view.y, view.height))
    });
    let seen = places.map(|place| {
        paints.iter().fold([0.0; 4], |under, paint| {
            let near = paint.ink.contains(place);
            let turns = if near {
                paint.outline.winding(place)
            } else {
                0
            };
            let inside = if paint.even_odd {
                turns % 2 != 0
            } else {
                turns != 0
            };
            if !inside {
                return under;
            }
            let [r, g, b, alpha] = paint.color;
            let over = [r * alpha, g * alpha, b * alpha, alpha];
            std::array::from_fn(|i| over[i] + under[i] * (1.0 - alpha))
        })
    });
    seen.collect()
}

/// What the file paints. `current` stands for `currentColor` and for a fill that is not given.
fn of_file(drawing: &Drawing, current: &str) -> Vec<Paint> {
    let view = ViewBox::new(&drawing.view_box).unwrap();
    let hex = |ink: &Ink| match &ink.color {
        Color::Current => current.to_owned(),
        Color::Literal(hex) => hex.clone(),
    };
    let mut paints = Vec::new();
    for shape in &drawing.shapes {
        if let Some(ink) = &shape.fill {
            let opacity = ink.opacity * shape.opacity;
            paints.push(fill_paint(&shape.d, shape.even_odd, &hex(ink), opacity));
        }
        if let Some(stroke) = &shape.stroke {
            let style = StrokeStyle {
                width: stroke.width,
                cap: match stroke.cap {
                    "butt" => Cap::Butt,
                    "square" => Cap::Square,
                    _ => Cap::Round,
                },
                join: match stroke.join {
                    "miter" => Join::Miter,
                    "bevel" => Join::Bevel,
                    _ => Join::Round,
                },
                miter_limit: MITER_LIMIT,
                dash: stroke.dash.and_then(|dash| Dashes::new(&dash, 0.0)),
            };
            let opacity = stroke.ink.opacity * shape.opacity;
            paints.push(stroke_paint(
                &shape.d,
                &style,
                &hex(&stroke.ink),
                opacity,
                &view,
            ));
        }
    }
    paints
}

/// What a painter gets for a vector with `props`: they go through the checks and through layout.
fn of_props(props: &Value) -> Vec<Paint> {
    let input = json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"bar",
        "viewport":{"width":390,"height":56},"theme":"default","fonts":[],"assets":[],"nodes":[
            {"id":"bar","parentId":null,"kind":"frame","props":{}},
            {"id":"icon","parentId":"bar","kind":"vector","props":resolved(props)}]});
    let input: LayoutInput = serde_json::from_value(input).unwrap();
    let Ok(LayoutStep::Ready { scene }) = compute(&input, &MeasureCache::new()) else {
        panic!("{props}: no scene");
    };
    let vector = scene.nodes.iter().find_map(|node| node.vector.as_deref());
    let vector = vector.unwrap();
    let view = vector.view().unwrap();
    let mut paints = Vec::new();
    for part in vector.paints() {
        let opacity = f64::from(part.opacity);
        match part.fill {
            Some(VectorFill::Solid(color)) => {
                let even_odd = part.fill_rule == FillRule::Evenodd;
                paints.push(fill_paint(part.d, even_odd, color, opacity));
            }
            Some(VectorFill::Paint(_)) => panic!("{props}: no solid"),
            None => {}
        }
        if let Some(stroke) = &part.stroke {
            paints.push(stroke_paint(
                part.d,
                &stroke.into(),
                stroke.color.as_solid(),
                opacity,
                &view,
            ));
        }
    }
    paints
}

/// How many places of two pictures differ by more than alpha as one byte can.
fn differences(a: &[Paint], b: &[Paint], view: &[f64; 4]) -> usize {
    let view = ViewBox::new(view).unwrap();
    let far = |(a, b): (&[f64; 4], &[f64; 4])| (0..4).any(|i| (a[i] - b[i]).abs() > 0.012);
    let (a, b) = (picture(a, &view), picture(b, &view));
    a.iter().zip(&b).filter(|pair| far(*pair)).count()
}

/// Fails unless `props` paint what `drawing` does with `current` for its missing color.
fn same_picture(drawing: &Drawing, props: &Value, current: &str) {
    let (file, node) = (of_file(drawing, current), of_props(props));
    let differ = differences(&file, &node, &drawing.view_box);
    assert_eq!(differ, 0, "places differ: {drawing:?}\n{props}");
}

fn entries(props: &Value) -> usize {
    props["path"].as_array().map_or(1, Vec::len)
}

#[test]
fn colors_are_read_as_css_writes_them() {
    for (value, hex) in [
        ("#f0a", "#FF00AA"),
        ("#F0A8", "#FF00AA88"),
        ("#f0af", "#FF00AA"),
        ("#a0041e", "#A0041E"),
        ("#A0041E80", "#A0041E80"),
        ("#a0041eFF", "#A0041E"),
        ("rgb(255,0,170)", "#FF00AA"),
        ("rgb( 255 , 0 , 170 )", "#FF00AA"),
        ("rgb(255 0 170)", "#FF00AA"),
        ("RGB(100%, 0%, 50%)", "#FF0080"),
        ("rgb(300, -5, 0)", "#FF0000"),
        ("rgba(255,0,170,.5)", "#FF00AA80"),
        ("rgba(255,0,170,1)", "#FF00AA"),
        ("rgb(255 0 170 / 50%)", "#FF00AA80"),
        ("hsl(120, 100%, 50%)", "#00FF00"),
        ("red", "#FF0000"),
        ("RebeccaPurple", "#663399"),
        (" black\n", "#000000"),
        ("lightgoldenrodyellow", "#FAFAD2"),
    ] {
        assert_eq!(color(value), Ok(Some(literal(hex))), "{value}");
    }
    for value in [
        "currentColor",
        "currentcolor",
        "CURRENTCOLOR",
        " currentColor ",
    ] {
        assert_eq!(color(value), Ok(Some(Color::Current)), "{value}");
    }
    for value in [
        "none",
        "None",
        "transparent",
        "Transparent",
        "#0000",
        "#ff00aa00",
        "rgba(1,2,3,0)",
        "rgb(1 2 3 / 0%)",
    ] {
        assert_eq!(color(value), Ok(None), "{value}");
    }
    let long = "(".repeat(70_000);
    for value in [
        "",
        " ",
        "#",
        "#12",
        "#12345",
        "#1234567",
        "#123456789",
        "#ggg",
        "#ééé",
        "ff00aa",
        "url(#paint)",
        "url(#paint) red",
        "red blue",
        "rgb(1,2)",
        "rgb(1,2,3",
        "rgb(1,2 3)",
        "rgb(1px,2,3)",
        "rgb",
        "inherit",
        "context-fill",
        "blurple",
        "color(display-p3 1 0 0)",
        "lab(50% 40 59)",
        "é",
        "/*",
        &long,
    ] {
        assert_eq!(color(value), Err(()), "{value:.40}");
    }
}

#[test]
fn an_icon_nobody_gave_a_color_has_the_default_one() {
    // Stored, although a vector without paint looks the same: see `one_color`.
    let fill = icon(vec![filled(HOUSE)], json!({}));
    let props = json!({"path":HOUSE,"fill":"#182230"});
    assert_eq!(fill, (props, Some(Recolor::Fill)));
    same_picture(&drawing(vec![filled(HOUSE)]), &fill.0, "#182230");

    let stroke = icon(vec![stroked(CHECK)], json!({}));
    let props = json!({"path":CHECK,"stroke":{"color":"#182230","width":2}});
    assert_eq!(stroke, (props, Some(Recolor::Stroke)));
    same_picture(&drawing(vec![stroked(CHECK)]), &stroke.0, "#182230");

    let red = icon(
        vec![shape(HOUSE, Some(literal("#FF0000")), None)],
        json!({}),
    );
    assert_eq!(red.0, json!({"path":HOUSE,"fill":"#FF0000"}));
}

/// AC 2 of phase 4: whichever paint the file uses and whichever the line names.
#[test]
fn one_color_files_take_the_color_of_the_line() {
    let ink = json!({"tokenId":"ink"});
    for color in [Color::Current, literal("#FF0000")] {
        let house = || vec![shape(HOUSE, Some(color.clone()), None)];
        let check = || vec![shape(CHECK, None, Some(color.clone()))];
        for own in [
            json!({"fill":ink}),
            json!({"stroke":{"color":ink}}),
            // The width of a stroke that the file does not have.
            json!({"stroke":{"color":ink,"width":2}}),
            json!({"fill":ink,"stroke":{"width":2}}),
        ] {
            let made = icon(house(), own);
            assert_eq!(
                made,
                (json!({"path":HOUSE,"fill":ink}), Some(Recolor::Fill))
            );
        }
        for own in [json!({"fill":ink}), json!({"stroke":{"color":ink}})] {
            let made = icon(check(), own);
            let props = json!({"path":CHECK,"stroke":{"color":ink,"width":2}});
            assert_eq!(made, (props, Some(Recolor::Stroke)));
        }
        // Both keys: each as it is written.
        let own = json!({"fill":"#FFFFFF","stroke":{"color":ink}});
        let (props, recolor) = icon(house(), own.clone());
        let written = json!({"path":HOUSE,"fill":"#FFFFFF","stroke":{"color":ink}});
        assert_eq!((props, recolor), (written, Some(Recolor::Both)));
        let (props, recolor) = icon(check(), own);
        let written = json!({"path":CHECK,"fill":"#FFFFFF","stroke":{"color":ink,"width":2}});
        assert_eq!((props, recolor), (written, Some(Recolor::Both)));
    }
}

#[test]
fn a_stroke_on_the_line_is_merged_key_by_key() {
    let mut line = stroked(CHECK);
    let stroke = line.stroke.as_mut().unwrap();
    (stroke.width, stroke.cap, stroke.join) = (1.5, "butt", "miter");
    stroke.dash = Some([4.0, 2.0]);
    let stroke = |own: Value| {
        let (props, _) = icon(vec![line.clone()], json!({ "stroke": own }));
        props["stroke"].clone()
    };
    assert_eq!(
        stroke(json!({"color":{"tokenId":"ink"}})),
        json!({"color":{"tokenId":"ink"},"width":1.5,"cap":"butt","join":"miter","dash":[4,2]})
    );
    assert_eq!(
        stroke(json!({"width":{"tokenId":"thin"},"cap":"round","dash":[]})),
        json!({"color":"#182230","width":{"tokenId":"thin"},"cap":"round","join":"miter","dash":[]})
    );
    // An entry must not bring back what the line replaced.
    let mut thin = stroked("M2 2h4");
    thin.stroke.as_mut().unwrap().width = 1.0;
    let shapes = vec![stroked(CHECK), thin];
    let (props, recolor) = icon(shapes.clone(), json!({}));
    assert_eq!(recolor, Some(Recolor::Stroke));
    assert_eq!(
        props["path"],
        json!([{"d":CHECK},{"d":"M2 2h4","stroke":{"width":1}}])
    );
    same_picture(&drawing(shapes.clone()), &props, "#182230");
    let (props, _) = icon(shapes, json!({"stroke":{"width":1.25}}));
    assert_eq!(props["stroke"], json!({"color":"#182230","width":1.25}));
    assert_eq!(props["path"], json!([{"d":CHECK},{"d":"M2 2h4"}]));
}

#[test]
fn a_file_that_fills_and_strokes_in_one_color_takes_one_color_for_both() {
    let ink = json!({"tokenId":"ink"});
    let shapes = || vec![stroked(CHECK), filled("M18 18h4v4h-4z")];
    let parts = json!([{"d":CHECK,"fill":"none"},{"d":"M18 18h4v4h-4z","stroke":"none"}]);
    let (props, recolor) = icon(shapes(), json!({}));
    let paint = json!({"path":parts,"fill":"#182230","stroke":{"color":"#182230","width":2}});
    assert_eq!((&props, recolor), (&paint, Some(Recolor::Both)));
    same_picture(&drawing(shapes()), &props, "#182230");
    for own in [
        json!({"fill":ink}),
        json!({"stroke":{"color":ink}}),
        json!({"fill":ink,"stroke":{"color":ink}}),
    ] {
        let (props, _) = icon(shapes(), own);
        let paint = json!({"path":parts,"fill":ink,"stroke":{"color":ink,"width":2}});
        assert_eq!(props, paint);
        same_picture(&drawing(shapes()), &props, "#111827");
    }
    let own = json!({"fill":"#FFFFFF","stroke":{"color":ink}});
    let (props, _) = icon(shapes(), own);
    assert_eq!(
        (&props["fill"], &props["stroke"]["color"]),
        (&json!("#FFFFFF"), &ink)
    );
    let (props, recolor) = icon(shapes(), json!({"fill":"none"}));
    assert_eq!(
        (&props["fill"], recolor),
        (&json!("none"), Some(Recolor::Stroke))
    );
    // A fill that the line turns off stays off in a state that only names a stroke.
    for (hover, fill) in [
        (json!({"stroke":{"color":ink}}), None),
        (json!({"stroke":{"color":ink},"fill":"none"}), Some("none")),
        (json!({"fill":"#FFFFFF"}), Some("#FFFFFF")),
    ] {
        let own = json!({"fill":"none","states":{ "hover": hover }});
        let (props, _) = icon(shapes(), own);
        let hover = &props["states"]["hover"];
        assert_eq!(hover.get("fill").and_then(Value::as_str), fill, "{hover}");
        assert!(hover["stroke"].get("color").is_some(), "{hover}");
    }
    let own = json!({"states":{"hover":{"stroke":{ "color": ink }}}});
    assert_eq!(icon(shapes(), own).0["states"]["hover"]["fill"], ink);
}

/// Lucide draws dots half as large as its strokes, filled and stroked. The stroke covers them, so it
/// alone recolors the icon.
#[test]
fn a_dot_in_an_outline_icon_takes_the_color_of_the_stroke() {
    let round = "M7 7.5a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0";
    for d in [round.to_owned(), format!("{round}z")] {
        let shapes = || vec![stroked(CHECK), dot(&d)];
        let ink = json!({"tokenId":"ink"});
        for own in [json!({ "fill": ink }), json!({"stroke":{ "color": ink }})] {
            let (props, recolor) = icon(shapes(), own);
            let stroke = json!({"color":ink,"width":2});
            assert_eq!(props, json!({"path":format!("{CHECK}{d}"),"stroke":stroke}));
            assert_eq!(recolor, Some(Recolor::Stroke));
            same_picture(&drawing(shapes()), &props, "#111827");
        }
    }
}

#[test]
fn none_and_styles_on_the_line() {
    let accent = json!({"styleId":"accent"});
    // SVG habits: they say what the file does.
    let (props, _) = icon(
        vec![stroked(CHECK)],
        json!({"fill":"none","stroke":{"color":"#FF0000"}}),
    );
    let stroke = json!({"color":"#FF0000","width":2});
    assert_eq!(props, json!({"path":CHECK,"fill":"none","stroke":stroke}));
    let (props, _) = icon(
        vec![filled(HOUSE)],
        json!({"fill":"#FF0000","stroke":{"color":"none"}}),
    );
    assert_eq!(props, json!({"path":HOUSE,"fill":"#FF0000"}));
    let both = shape(HOUSE, Some(Color::Current), Some(Color::Current));
    let (props, recolor) = icon(vec![both], json!({"stroke":{"color":"none"}}));
    assert_eq!(
        (props, recolor),
        (json!({"path":HOUSE,"fill":"#182230"}), Some(Recolor::Fill))
    );
    // The outline of a solid icon.
    let own = json!({"fill":"none","stroke":{"color":"#FF0000","width":1.5}});
    let (props, recolor) = icon(vec![filled(HOUSE)], own.clone());
    assert_eq!(props["stroke"], own["stroke"]);
    assert_eq!(
        (&props["fill"], recolor),
        (&json!("none"), Some(Recolor::Stroke))
    );
    // Nothing would be left.
    let error = refused(vec![filled(HOUSE)], json!({"fill":"none"}));
    assert!(
        error.starts_with("The SVG only fills its shapes, so a fill of none"),
        "{error}"
    );
    let error = refused(
        vec![stroked(CHECK)],
        json!({"fill":"#FFF","stroke":{"color":"none"}}),
    );
    assert!(
        error.starts_with("The SVG only strokes its lines, so a stroke of none"),
        "{error}"
    );

    // A fill style is a fill.
    let own = json!({"styleId":"accent"});
    let (props, _) = icon(
        vec![shape(HOUSE, Some(literal("#FF0000")), None)],
        own.clone(),
    );
    assert_eq!(props, json!({"path":HOUSE,"styleId":"accent"}));
    let (props, recolor) = icon(vec![stroked(CHECK)], own);
    assert_eq!(
        props,
        json!({"path":CHECK,"stroke":{"color":accent,"width":2}})
    );
    assert_eq!(recolor, Some(Recolor::Stroke));
    // `fill` wins over the style, which must not fill the icon once it has moved.
    let (props, _) = icon(
        vec![stroked(CHECK)],
        json!({"styleId":"accent","fill":"#FF0000"}),
    );
    assert_eq!(
        props,
        json!({"path":CHECK,"stroke":{"color":"#FF0000","width":2}})
    );
    let (props, _) = icon(
        vec![filled(HOUSE)],
        json!({"styleId":"accent","stroke":{"color":"#000"}}),
    );
    assert_eq!(
        props,
        json!({"path":HOUSE,"styleId":"accent","stroke":{"color":"#000"}})
    );

    // A gradient fills, but cannot stroke.
    let (props, _) = icon(vec![filled(HOUSE)], json!({"fill":gradient()}));
    assert_eq!(props["fill"], gradient());
    let error = refused(vec![stroked(CHECK)], json!({"fill":gradient()}));
    assert!(
        error.contains("a stroke takes one solid color, not a gradient"),
        "{error}"
    );
    let own = json!({"fill":gradient(),"stroke":{"color":"#000"}});
    assert_eq!(icon(vec![stroked(CHECK)], own).0["fill"], gradient());
}

/// Nor can the color of a stroke be animated: a fill that is would paint what the lines enclose.
#[test]
fn an_animated_fill_needs_a_file_that_fills() {
    let tinted = |frame: Value| json!([{"name":"in","on":"load","duration":150,"keyframes":[{"opacity":0.5}, frame]}]);
    let tint = || tinted(json!({"fill":{"tokenId":"pri"},"scale":1.1}));
    let with = |mut own: Value, animations: Value| {
        own["animations"] = animations;
        own
    };
    // Whichever key has the color of the line, if any, and also with a dot that the stroke hides.
    for own in [
        json!({}),
        json!({"fill":{"tokenId":"ink"}}),
        json!({"stroke":{"color":{"tokenId":"ink"}}}),
        json!({"stroke":{"width":3}}),
        json!({"styleId":"accent"}),
    ] {
        for shapes in [
            vec![stroked(CHECK)],
            vec![
                shape(CHECK, None, Some(literal("#FF0000"))),
                shape(
                    "M7 7h1v1H7z",
                    Some(literal("#FF0000")),
                    Some(literal("#FF0000")),
                ),
            ],
        ] {
            assert_eq!(
                refused(shapes, with(own.clone(), tint())),
                "The SVG only strokes its lines, and the color of a stroke cannot be animated: a \
                 fill in animations would paint what the lines enclose. Give a state a stroke \
                 color, or animate opacity"
            );
        }
    }
    let solid = || vec![filled(HOUSE)];
    let both = || {
        vec![
            shape(HOUSE, Some(Color::Current), Some(Color::Current)),
            stroked(CHECK),
        ]
    };
    let colors = || {
        let red = shape(HOUSE, Some(literal("#FF0000")), None);
        vec![red, shape(CHECK, None, Some(literal("#0000FF")))]
    };
    let ink = || json!({"fill":{"tokenId":"ink"}});
    for (shapes, own) in [
        (solid(), with(ink(), tint())),
        (both(), with(ink(), tint())),
        (colors(), with(json!({}), tint())),
        // Without a fill in it.
        (
            vec![stroked(CHECK)],
            with(ink(), tinted(json!({"rotate":90}))),
        ),
        // Who gives both paints means both.
        (
            vec![stroked(CHECK)],
            with(
                json!({"fill":"#FFFFFF","stroke":{"color":"#000000"}}),
                tint(),
            ),
        ),
    ] {
        let (props, _) = icon(shapes, own.clone());
        assert_eq!(props["animations"], own["animations"]);
    }
    // A component has no animations, which is for the checks of the node to say.
    for shapes in [vec![stroked(CHECK)], solid()] {
        let own = with(json!({"component":{"name":"find"}}), tint());
        let made = props(drawing(shapes), own.as_object().unwrap()).unwrap();
        assert_eq!(made.props["animations"], own["animations"]);
    }
    // Only what the file fills takes it.
    let (props, _) = icon(both(), with(ink(), tint()));
    assert_eq!(props["path"][1]["fill"], "none", "{props}");
}

/// The checks of the node name the field of a stroke that is none at all.
#[test]
fn a_stroke_that_is_no_object_is_left_to_the_checks() {
    for stroke in [json!([{"color":"#000"}]), json!(3), Value::Null] {
        for shape in [stroked(CHECK), filled(HOUSE)] {
            let own = json!({ "stroke": stroke });
            let made = props(drawing(vec![shape]), own.as_object().unwrap()).unwrap();
            assert_eq!(made.props["stroke"], stroke);
        }
    }
}

#[test]
fn a_state_recolors_what_the_file_paints() {
    let own = json!({"fill":"#111111","states":{"hover":{"fill":{"tokenId":"pri"}},
        "pressed":{"opacity":0.5}}});
    let (props, _) = icon(vec![stroked(CHECK)], own.clone());
    let states = json!({"hover":{"stroke":{"color":{"tokenId":"pri"}}},"pressed":{"opacity":0.5}});
    assert_eq!(props["states"], states);
    let (props, _) = icon(vec![filled(HOUSE)], own.clone());
    assert_eq!(props["states"], own["states"]);
    // Where the line paints both, a state means what it says.
    let own = json!({"states":{"hover":{"stroke":{"color":"none"},"opacity":0.5}}});
    let (props, _) = icon(vec![filled(HOUSE)], own);
    assert_eq!(props["states"], json!({"hover":{"opacity":0.5}}));
    let own = json!({"fill":"#FFFFFF","stroke":{"color":"#000000"},
        "states":{"hover":{"fill":"#EEEEEE"}}});
    let (props, _) = icon(vec![stroked(CHECK)], own.clone());
    assert_eq!(props["states"], own["states"]);
}

#[test]
fn a_duotone_icon_stays_recolorable() {
    // Phosphor: a part of the same color at 0.2 under the outline.
    let bell = fixture("phosphor-bell-duotone");
    let parts = bell["parts"].as_array().unwrap();
    let shapes = parts.iter().map(|part| {
        let mut shape = filled(part["d"].as_str().unwrap());
        shape.opacity = part["opacity"].as_f64().unwrap_or(1.0);
        shape
    });
    let bell = Drawing {
        view_box: [0.0, 0.0, 256.0, 256.0],
        size: None,
        opacity: 1.0,
        shapes: shapes.collect(),
    };
    let own = json!({"fill":{"tokenId":"pri"},"width":32});
    let (props, recolor) = made(bell.clone(), own);
    assert_eq!(recolor, Some(Recolor::Fill));
    assert_eq!(props["path"], json!(parts));
    assert_eq!(props["viewBox"], json!([256, 256]));
    same_picture(&bell, &props, "#2563EB");

    // In one shape, from the opacity of the paint: two entries, as an alpha would fix the color.
    let mut tinted = dot(HOUSE);
    tinted.fill.as_mut().unwrap().opacity = 0.2;
    let (props, _) = icon(
        vec![tinted.clone()],
        json!({"stroke":{"color":{"tokenId":"ink"}}}),
    );
    let path = json!([{"d":HOUSE,"stroke":"none","opacity":0.2},{"d":HOUSE,"fill":"none"}]);
    assert_eq!(props["path"], path);
    assert_eq!(props["fill"], json!({"tokenId":"ink"}));
    same_picture(&drawing(vec![tinted]), &props, "#111827");

    // From the alphas of one literal.
    let shapes = || {
        let faint = shape(LEFT, Some(literal("#FF000033")), None);
        vec![faint, shape(RIGHT_BACK, Some(literal("#FF0000")), None)]
    };
    let (props, recolor) = icon(shapes(), json!({}));
    assert_eq!(
        (&props["fill"], recolor),
        (&json!("#FF0000"), Some(Recolor::Fill))
    );
    assert_eq!(
        props["path"],
        json!([{"d":LEFT,"opacity":0.2},{"d":RIGHT_BACK}])
    );
    same_picture(&drawing(shapes()), &props, "#182230");
}

#[test]
fn the_same_alpha_everywhere_belongs_to_the_color() {
    let house = || vec![shape(HOUSE, Some(literal("#0000008A")), None)];
    assert_eq!(
        icon(house(), json!({})).0,
        json!({"path":HOUSE,"fill":"#0000008A"})
    );
    assert_eq!(
        icon(house(), json!({"fill":"#F00"})).0,
        json!({"path":HOUSE,"fill":"#F00"})
    );
    // An opacity is one of the shape and stays.
    let mut faint = filled(HOUSE);
    faint.fill.as_mut().unwrap().opacity = 0.7;
    faint.opacity = 0.1;
    let (props, _) = icon(vec![faint], json!({"fill":"#F00"}));
    assert_eq!(
        props,
        json!({"path":[{"d":HOUSE,"opacity":0.07}],"fill":"#F00"})
    );
}

fn fixture(name: &str) -> Value {
    let icons: Vec<Value> =
        serde_json::from_str(include_str!("../../../vector/fixtures/icons.json")).unwrap();
    icons.into_iter().find(|icon| icon["name"] == name).unwrap()
}

/// AC 2 of phase 4. The file gives its black part no fill.
#[test]
fn the_rocket_keeps_its_colors_and_its_black_part() {
    let rocket = fixture("twemoji-rocket");
    let parts = rocket["parts"].as_array().unwrap();
    let shapes = parts.iter().map(|part| {
        let color = match part["fill"].as_str().unwrap() {
            "#000000" => Color::Current,
            hex => literal(hex),
        };
        shape(part["d"].as_str().unwrap(), Some(color), None)
    });
    let rocket = Drawing {
        view_box: [0.0, 0.0, 36.0, 36.0],
        size: None,
        opacity: 1.0,
        shapes: shapes.collect(),
    };
    let (props, recolor) = made(rocket.clone(), json!({}));
    assert_eq!(recolor, None);
    // The fixture has the entries as they should be.
    assert_eq!(props, json!({"path":parts,"viewBox":[36,36]}));
    same_picture(&rocket, &props, "#000000");
    // Also when the line has paint, of any kind, which stays without an effect.
    for own in [
        json!({"fill":{"tokenId":"ink"}}),
        json!({"styleId":"fade"}),
        json!({"fill":"none","stroke":{"color":{"tokenId":"ink"},"width":2}}),
        json!({"stroke":{"color":"none"}}),
    ] {
        let (props, recolor) = made(rocket.clone(), own);
        assert_eq!(recolor, None);
        same_picture(&rocket, &props, "#000000");
    }
}

#[test]
fn several_colors_with_strokes_and_opacities() {
    let (red, blue) = (literal("#FF0000"), literal("#0000FF"));
    let mut line = shape(CHECK, None, Some(blue.clone()));
    line.stroke.as_mut().unwrap().cap = "butt";
    let mut faint = shape(BESIDE, Some(red.clone()), Some(blue.clone()));
    faint.fill.as_mut().unwrap().opacity = 0.2;
    let mut half = shape(LEFT, Some(red.clone()), None);
    (half.opacity, half.even_odd) = (0.5, true);
    let shapes = vec![line, faint, half];
    let (props, recolor) = icon(shapes.clone(), json!({}));
    let path = json!([
        {"d":CHECK,"stroke":{"color":"#0000FF","width":2,"cap":"butt"}},
        {"d":BESIDE,"fill":"#FF000033","stroke":{"color":"#0000FF","width":2}},
        {"d":LEFT,"fill":"#FF0000","fillRule":"evenodd","opacity":0.5}]);
    assert_eq!((props, recolor), (json!({ "path": path }), None));
    // What the line says of a stroke is not merged into those of the file.
    for own in [
        json!({}),
        json!({"fill":"#00FF00","stroke":{"color":"#00FF00","width":4,"join":"bevel","dash":[1,1]}}),
    ] {
        let (props, _) = icon(shapes.clone(), own);
        same_picture(&drawing(shapes.clone()), &props, "#000000");
    }

    // Nor does a paint of a state, or an animated one, reach the shapes without that paint.
    let hover = json!({"hover":{"fill":"#00FF00","stroke":{"color":"#00FF00"}}});
    let tint =
        json!([{"name":"tint","on":"hover","duration":150,"keyframes":[{"fill":"#00FF00"}]}]);
    for (own, fill, stroke) in [
        (json!({ "states": hover }), json!("none"), json!("none")),
        (json!({ "animations": tint }), json!("none"), Value::Null),
        (
            json!({"states":{"hover":{"opacity":0.5}}}),
            Value::Null,
            Value::Null,
        ),
    ] {
        let (props, _) = icon(shapes.clone(), own);
        assert_eq!(props["path"][0]["fill"], fill, "{props}");
        assert_eq!(props["path"][2]["stroke"], stroke, "{props}");
        same_picture(&drawing(shapes.clone()), &props, "#000000");
    }

    // One shape in two colors needs no list, unless the line has paint of its own.
    let both = || vec![shape(HOUSE, Some(red.clone()), Some(blue.clone()))];
    let (props, recolor) = icon(both(), json!({}));
    let paint = json!({"path":HOUSE,"fill":"#FF0000","stroke":{"color":"#0000FF","width":2}});
    assert_eq!((props, recolor), (paint, None));
    let (props, _) = icon(both(), json!({"fill":"#00FF00"}));
    same_picture(&drawing(both()), &props, "#000000");
    // Black that is written and black that is not are one color.
    let black = shape(LEFT, Some(literal("#000000")), None);
    let (props, recolor) = icon(vec![black, filled(BESIDE)], json!({}));
    let path = format!("{LEFT}{BESIDE}");
    let made = (json!({"path":path,"fill":"#000000"}), Some(Recolor::Fill));
    assert_eq!((props, recolor), made);
}

#[test]
fn a_size_other_than_the_view_box_is_written() {
    // Material Symbols: 960 units, drawn at 24 px.
    let symbol = || Drawing {
        view_box: [0.0, -960.0, 960.0, 960.0],
        size: Some([24.0, 24.0]),
        opacity: 1.0,
        shapes: vec![filled("M240-200h120v-240z")],
    };
    let (props, _) = made(symbol(), json!({}));
    let view = json!([0, -960, 960, 960]);
    assert_eq!(
        (&props["viewBox"], &props["width"], &props["height"]),
        (&view, &json!(24), &json!(24))
    );
    for own in [
        json!({"width":16}),
        json!({"height":{"tokenId":"thin"}}),
        json!({"width":"hug"}),
    ] {
        let (props, _) = made(symbol(), own.clone());
        let size = |props: &Value| [props.get("width").cloned(), props.get("height").cloned()];
        assert_eq!(size(&props), size(&own));
    }
    let sized = |view_box, size| {
        let shapes = vec![filled(HOUSE)];
        let (mut props, _) = made(
            Drawing {
                view_box,
                size,
                opacity: 1.0,
                shapes,
            },
            json!({}),
        );
        let all = props.as_object_mut().unwrap();
        all.retain(|key, _| key != "path" && key != "fill");
        props
    };
    assert_eq!(sized([0.0, 0.0, 24.0, 24.0], None), json!({}));
    assert_eq!(sized([0.0, 0.0, 24.0, 24.0], Some([24.0, 24.0])), json!({}));
    assert_eq!(sized([0.0, 0.0, 24.0, 24.0], Some([0.0, 24.0])), json!({}));
    assert_eq!(
        sized([0.0, 0.0, 36.0, 36.0], None),
        json!({"viewBox":[36,36]})
    );
    assert_eq!(
        sized([-1.5, 0.0, 120.0, 24.5], Some([60.0, 12.25])),
        json!({"viewBox":[-1.5,0,120,24.5],"width":60,"height":12.25})
    );
}

#[test]
fn what_the_file_gives_cannot_be_written_beside_it() {
    for key in ["path", "viewBox", "fillRule"] {
        let error = refused(vec![filled(HOUSE)], json!({ key: "x" }));
        let message = format!(
            "The SVG gives path, viewBox and fillRule: leave out {key}, or write path instead of svg"
        );
        assert_eq!(error, message);
    }
    // Everything else stays.
    let own = json!({"name":"Home","x":4,"opacity":0.5,"visible":false,"links":[{"to":"bar"}],
        "fill":"#FF0000"});
    let mut expected = own.clone();
    expected["path"] = json!(HOUSE);
    assert_eq!(icon(vec![filled(HOUSE)], own).0, expected);
}

#[test]
fn limits_and_drawings_of_nothing() {
    let overlapping = |count: usize| (0..count).map(|_| filled(LEFT)).collect::<Vec<_>>();
    assert_eq!(entries(&icon(overlapping(64), json!({})).0), 64);
    assert_eq!(
        refused(overlapping(65), json!({})),
        "The SVG has 65 shapes that overlap or differ in paint; a vector takes 64. Simplify it, or \
         import the picture as a PNG"
    );
    let long = |shapes: usize| {
        let d = format!("M0 0{}", "h1".repeat(1022));
        (0..shapes).map(|_| stroked(&d)).collect::<Vec<_>>()
    };
    let bytes = |shapes: usize| {
        let error = refused(long(shapes), json!({}));
        let start = format!(
            "Path data has {} bytes; a vector takes 16384",
            shapes * 2048
        );
        assert!(error.starts_with(&start), "{error}");
    };
    assert_eq!(entries(&icon(long(4), json!({})).0), 1);
    let error = refused(long(5), json!({}));
    assert!(error.contains("more than 4096 commands"), "{error}");
    bytes(9);
    bytes(1024);

    let nothing = "The SVG paints nothing";
    assert!(refused(vec![], json!({})).starts_with(nothing));
    let mut hidden = dot(HOUSE);
    hidden.opacity = 0.0;
    let mut thin = stroked(CHECK);
    thin.stroke.as_mut().unwrap().width = 0.0;
    assert!(refused(vec![hidden, thin, shape(HOUSE, None, None)], json!({})).starts_with(nothing));
    let error = refused(vec![filled("M0 0h1#")], json!({}));
    assert!(
        error.starts_with("Path data is invalid at character 7"),
        "{error}"
    );
}

#[path = "merge_tests.rs"]
mod merge;
