//! `opacity` on elements: the same picture as in SVG, or none.
use crate::vector::markup::read;
use crate::vector::markup::tests::{drawing, icon};
use crate::vector::{convert, Color, Drawing, Ink};
use fagent_vector::kurbo::{BezPath, Cap, Join, Point, Rect, Shape as _};
use fagent_vector::{scan, Outline, StrokeStyle, ViewBox};
use serde_json::{json, Value};

const LEFT: &str = "<rect x='1' y='1' width='6' height='6'/>";
const RIGHT: &str = "<rect x='12' y='1' width='6' height='6'/>";
/// Over a part of `LEFT`.
const OVER: &str = "<rect x='5' y='5' width='6' height='6'/>";
const BOTH_PAINTS: &str =
    "<rect x='1' y='12' width='6' height='6' fill='#110000' stroke='#002200' stroke-width='2'/>";

/// The opacity of the whole, and of each shape.
fn opacities(inside: &str) -> (f64, Vec<f64>) {
    let drawing = drawing(inside);
    let shapes = drawing.shapes.iter().map(|shape| shape.opacity);
    (drawing.opacity, shapes.collect())
}

#[test]
fn an_element_around_everything_fades_the_node() {
    for (inside, expected) in [
        (format!("<g opacity='.5'>{LEFT}{OVER}{BOTH_PAINTS}</g>"), 0.5),
        // The only shape, although it has two paints.
        (BOTH_PAINTS.replace("/>", " opacity='.5'/>"), 0.5),
        // What paints nothing does not count.
        (
            format!("<path d='M0 0h24v24H0z' fill='none'/><g opacity='.5'>{LEFT}{OVER}</g><g/>"),
            0.5,
        ),
        // Inside each other.
        (
            format!("<g opacity='.5'><g style='opacity:50%' opacity='1'><g opacity='.5'>{LEFT}{OVER}</g></g></g>"),
            0.125,
        ),
        (format!("<g opacity='7'>{LEFT}{OVER}</g>"), 1.0),
        // That of the parent once more: opacity is not inherited otherwise.
        (
            format!("<g opacity='.5'><g opacity='inherit'>{LEFT}{OVER}</g></g>"),
            0.25,
        ),
    ] {
        let (whole, parts) = opacities(&inside);
        assert_eq!(whole, expected, "{inside}");
        assert!(parts.iter().all(|part| *part == 1.0), "{inside}");
    }
    let root = icon(&format!("{LEFT}{OVER}")).replace("<svg", "<svg opacity='.5'");
    assert_eq!(read(&root).unwrap().opacity, 0.5);
}

#[test]
fn an_element_around_a_part_is_a_factor_where_nothing_shows_through() {
    let line = "<path d='M1 12h6' fill='none' stroke='#110000' stroke-width='2'/>";
    for (inside, whole, parts) in [
        (
            format!("<g opacity='.5'>{LEFT}</g>{OVER}"),
            1.0,
            vec![0.5, 1.0],
        ),
        // Two shapes with room between them, below a third.
        (
            format!("<g opacity='.5'>{LEFT}{RIGHT}</g>{OVER}"),
            1.0,
            vec![0.5, 0.5, 1.0],
        ),
        // Edge at edge.
        (
            format!("<g opacity='.5'>{LEFT}<rect x='7' y='1' width='3' height='6'/></g>{RIGHT}"),
            1.0,
            vec![0.5, 0.5, 1.0],
        ),
        // A fill and a stroke, each in a shape of its own.
        (
            format!("<g opacity='.5'>{LEFT}{line}</g>{RIGHT}"),
            1.0,
            vec![0.5, 0.5, 1.0],
        ),
        // A part in a part in the whole.
        (
            format!("<g opacity='.5'><g opacity='.5'>{LEFT}<g opacity='.5'>{RIGHT}</g></g>{BOTH_PAINTS}</g>"),
            0.5,
            vec![0.5, 0.25, 1.0],
        ),
    ] {
        assert_eq!(opacities(&inside), (whole, parts), "{inside}");
    }
    // The opacities of the paints alone let the fill show through in SVG as well.
    let paints = BOTH_PAINTS.replace("/>", " fill-opacity='.5' stroke-opacity='.4'/>");
    let shape = &drawing(&format!("{paints}{RIGHT}")).shapes[0];
    let stroke = shape.stroke.as_ref().unwrap();
    let all = [
        shape.opacity,
        shape.fill.as_ref().unwrap().opacity,
        stroke.ink.opacity,
    ];
    assert_eq!(all, [1.0, 0.5, 0.4]);
}

#[test]
fn what_would_show_through_is_refused_with_its_place() {
    let through = "a fill would show through its stroke";
    let each_other = "shapes that overlap would show through each other";
    let faded = BOTH_PAINTS.replace("/>", " opacity='.5'/>");
    // Lines whose strokes meet, although they do not.
    let lines = "<g fill='none' stroke='#110000' stroke-width='4'><path d='M1 12h6M1 20h6'/><path d='M1 15h6'/></g>";
    for (inside, element, why) in [
        (format!("{LEFT}\n{faded}"), "<rect> on line 3", through),
        (
            format!("{LEFT}<g\nopacity='.5'>{RIGHT}\n{BOTH_PAINTS}</g>"),
            "<g> on line 2",
            through,
        ),
        (
            format!("{RIGHT}\n<g opacity='.5'>{LEFT}{OVER}</g>"),
            "<g> on line 3",
            each_other,
        ),
        (
            format!("{RIGHT}\n<g opacity='.5'>{lines}</g>"),
            "<g> on line 3",
            each_other,
        ),
        // The first of two; a part of the whole; one that is right in one that is not.
        (
            format!("\n{faded}{RIGHT}\n{faded}"),
            "<rect> on line 3",
            through,
        ),
        (
            format!("<g opacity='.5'>{RIGHT}\n<g opacity='.5'>{LEFT}{OVER}</g></g>"),
            "<g> on line 3",
            each_other,
        ),
        (
            format!("{RIGHT}<g opacity='.5'>\n<g opacity='.5'>{LEFT}</g>{OVER}</g>"),
            "<g> on line 2",
            each_other,
        ),
    ] {
        let message = format!(
            "opacity on {element} is not supported: {why}. Put one opacity on the <svg>, for all \
             of it, or write lighter colors"
        );
        assert_eq!(read(&icon(&inside)), Err(message), "{inside}");
    }
}

#[test]
fn the_node_takes_it_unless_the_line_has_one() {
    let props = |inside: &str, own: Value| {
        let made = convert(&icon(inside), own.as_object().unwrap());
        Value::Object(made.unwrap_or_else(|error| panic!("{error}")).props)
    };
    let faded = format!("<g opacity='.7'><g opacity='.1'>{LEFT}</g></g>");
    let path = "M1 1h6v6H1z";
    // Without the digits that the product has in the machine.
    assert_eq!(
        props(&faded, json!({})),
        json!({"path":path,"fill":"#182230","opacity":0.07})
    );
    for own in [json!({"opacity":0.5}), json!({"opacity":1})] {
        let mut expected = own.clone();
        expected["path"] = path.into();
        expected["fill"] = "#182230".into();
        assert_eq!(props(&faded, own), expected);
    }
    // In several colors, beside the factor of a part.
    let colors = format!("<g opacity='.5'><g opacity='.4'>{LEFT}</g>{BOTH_PAINTS}</g>");
    let props = props(&colors, json!({}));
    assert_eq!(props["opacity"], json!(0.5));
    assert_eq!(props["path"][0]["opacity"], json!(0.4));
    assert_eq!(props["path"][1].get("opacity"), None);
}

/// Color and alpha, multiplied, as painters add them up.
type Pixel = [f64; 4];

fn over(top: Pixel, below: Pixel) -> Pixel {
    std::array::from_fn(|i| top[i] + below[i] * (1.0 - top[3]))
}

fn faded(pixel: Pixel, opacity: f64) -> Pixel {
    pixel.map(|value| value * opacity)
}

/// A drawing as SVG has it, painted here without any of the code under test.
enum Tree {
    Group(f64, Vec<Tree>),
    Box {
        at: Rect,
        fill: Option<(usize, f64)>,
        stroke: Option<(usize, f64)>,
        opacity: f64,
    },
}

const COLORS: [(&str, [f64; 3]); 2] =
    [("#110000", [17.0, 0.0, 0.0]), ("#002200", [0.0, 34.0, 0.0])];

impl Tree {
    fn markup(&self) -> String {
        match self {
            Self::Group(opacity, all) => {
                let all: String = all.iter().map(Self::markup).collect();
                format!("<g opacity='{opacity}'>{all}</g>")
            }
            Self::Box {
                at,
                fill,
                stroke,
                opacity,
            } => {
                let paint = |name: &str, paint: &Option<(usize, f64)>| match paint {
                    Some((color, opacity)) => {
                        format!("{name}='{}' {name}-opacity='{opacity}'", COLORS[*color].0)
                    }
                    None => format!("{name}='none'"),
                };
                let (fill, stroke) = (paint("fill", fill), paint("stroke", stroke));
                format!(
                    "<rect x='{}' y='{}' width='{}' height='{}' {fill} {stroke} stroke-width='2' opacity='{opacity}'/>",
                    at.x0, at.y0, at.width(), at.height()
                )
            }
        }
    }

    fn at(&self, point: Point) -> Pixel {
        match self {
            Self::Group(opacity, all) => {
                let all = all
                    .iter()
                    .fold([0.0; 4], |below, tree| over(tree.at(point), below));
                faded(all, *opacity)
            }
            Self::Box {
                at,
                fill,
                stroke,
                opacity,
            } => {
                let color = |paint: &Option<(usize, f64)>, inside: bool| match paint {
                    Some((color, opacity)) if inside => {
                        let [r, g, b] = COLORS[*color].1;
                        faded([r, g, b, 1.0], *opacity)
                    }
                    _ => [0.0; 4],
                };
                let on_edge =
                    at.inflate(1.0, 1.0).contains(point) && !at.inset(-1.0).contains(point);
                let fill = color(fill, at.contains(point));
                faded(over(color(stroke, on_edge), fill), *opacity)
            }
        }
    }
}

/// What a vector paints, bottom first: each paint with the factor of its shape. The opacity of the
/// drawing is still to be applied to all of it as one.
fn paints(drawing: &Drawing) -> Vec<(BezPath, Pixel)> {
    let color = |ink: &Ink, opacity: f64| {
        let Color::Literal(hex) = &ink.color else {
            panic!("{ink:?}")
        };
        let part = |at: usize| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap());
        faded([part(1), part(3), part(5), 1.0], ink.opacity * opacity)
    };
    let mut paints = Vec::new();
    for shape in &drawing.shapes {
        let path = scan(&shape.d).unwrap().outline;
        if let Some(stroke) = &shape.stroke {
            let style = StrokeStyle {
                width: stroke.width,
                cap: Cap::Butt,
                join: Join::Miter,
                miter_limit: 4.0,
                dash: None,
            };
            let outline = Outline::stroke(&path, &style, &ViewBox::DEFAULT, &mut 0).path;
            paints.push((outline, color(&stroke.ink, shape.opacity)));
        }
        if let Some(fill) = &shape.fill {
            let below = paints.len() - usize::from(shape.stroke.is_some());
            paints.insert(below, (path, color(fill, shape.opacity)));
        }
    }
    paints
}

#[test]
fn random_groups_are_the_same_picture_or_refused() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    fn tree(random: &mut impl FnMut(u64) -> u64, depth: u64) -> Tree {
        let opacity =
            |random: &mut dyn FnMut(u64) -> u64| [1.0, 1.0, 0.5, 0.25][random(4) as usize];
        if depth > 0 && random(3) > 0 {
            let opacity = opacity(random);
            let count = 1 + random(3);
            return Tree::Group(
                opacity,
                (0..count).map(|_| tree(random, depth - 1)).collect(),
            );
        }
        let corner = Point::new((1 + 4 * random(5)) as f64, (1 + 4 * random(5)) as f64);
        let size = [2.0, 4.0, 6.0][random(3) as usize];
        let kind = random(5);
        let mut paint = |is_there: bool| {
            let paint = (random(2) as usize, [1.0, 0.5][random(2) as usize]);
            is_there.then_some(paint)
        };
        Tree::Box {
            at: Rect::from_origin_size(corner, (size, size)),
            fill: paint(kind != 0),
            stroke: paint(kind < 2),
            opacity: opacity(random),
        }
    }
    let (mut wholes, mut factors, mut refused) = (0, 0, 0);
    for round in 0..1_500 {
        // Sometimes one group around everything.
        let mut all = vec![tree(&mut random, 3)];
        if round % 3 > 0 {
            all.push(tree(&mut random, 1));
        }
        let tree = Tree::Group(1.0, all);
        let markup = icon(&tree.markup());
        let drawing = match read(&markup) {
            Ok(drawing) => drawing,
            Err(error) => {
                assert!(error.contains("would show through"), "{error}\n{markup}");
                refused += 1;
                continue;
            }
        };
        wholes += usize::from(drawing.opacity < 1.0);
        factors += usize::from(drawing.shapes.iter().any(|s| s.opacity < 1.0));
        let paints = paints(&drawing);
        // Beside the edges, which all are at whole numbers.
        for at in 0..24 * 24 {
            let point = Point::new(f64::from(at % 24) + 0.5, f64::from(at / 24) + 0.5);
            let here = paints.iter().filter(|(path, _)| path.winding(point) != 0);
            let all = here.fold([0.0; 4], |below, (_, color)| over(*color, below));
            let (expected, actual) = (tree.at(point), faded(all, drawing.opacity));
            let near = expected
                .iter()
                .zip(actual)
                .all(|(a, b)| (a - b).abs() < 1e-9);
            assert!(
                near,
                "{round} at {point}: {expected:?} {actual:?}\n{markup}"
            );
        }
    }
    let all = [wholes, factors, refused];
    assert!(all.iter().all(|count| *count > 150), "{all:?}");
}
