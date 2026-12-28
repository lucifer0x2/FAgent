//! SVG files into drawings: real ones, what is inherited, and what is refused with its place.
use super::*;
use crate::vector::Color;

const SETTINGS: &str = include_str!("fixtures/settings-symbol.svg");
const HOME_SYMBOL: &str = include_str!("fixtures/home-symbol.svg");
const HOME_TWOTONE: &str = include_str!("fixtures/home-twotone.svg");
const BATTERY: &str = include_str!("fixtures/battery-50-twotone.svg");
const PALETTE: &str = include_str!("fixtures/palette-outlined.svg");
const OPEN_IN_FULL: &str = include_str!("fixtures/open-in-full.svg");

/// Every file, with how many shapes it paints.
pub(in crate::vector) const FILES: [(&str, usize); 14] = [
    (HOME_SYMBOL, 1),
    (include_str!("fixtures/search-symbol.svg"), 1),
    (SETTINGS, 1),
    (include_str!("fixtures/favorite-symbol.svg"), 1),
    (include_str!("fixtures/delete-symbol.svg"), 1),
    (include_str!("fixtures/home.svg"), 1),
    (HOME_TWOTONE, 2),
    (PALETTE, 5),
    (include_str!("fixtures/palette-twotone.svg"), 6),
    (include_str!("fixtures/star-half.svg"), 1),
    (include_str!("fixtures/savings-twotone.svg"), 2),
    (OPEN_IN_FULL, 1),
    (BATTERY, 2),
    (include_str!("fixtures/users-round.svg"), 1),
];

/// `inside` in an `<svg>` of 24×24. It begins on line 2.
pub(in crate::vector) fn icon(inside: &str) -> String {
    format!("<svg xmlns=\"{SVG}\" viewBox=\"0 0 24 24\">\n{inside}\n</svg>")
}

pub(in crate::vector) fn drawing(inside: &str) -> Drawing {
    read(&icon(inside)).unwrap_or_else(|error| panic!("{error}\n{inside}"))
}

/// The only shape of `inside`.
fn only(inside: &str) -> Shape {
    let mut shapes = drawing(inside).shapes;
    assert_eq!(shapes.len(), 1, "{inside}");
    shapes.remove(0)
}

fn literal(hex: &str) -> Color {
    Color::Literal(hex.to_owned())
}

fn color(ink: &Option<Ink>) -> Option<Color> {
    ink.as_ref().map(|ink| ink.color.clone())
}

#[test]
fn real_files_keep_the_text_of_their_paths() {
    let paths = |markup: &str| -> Vec<String> {
        let shapes = read(markup).unwrap().shapes;
        shapes.into_iter().map(|shape| shape.d).collect()
    };
    assert_eq!(paths(SETTINGS), ["M370-80l-16-128q-13-5-24.5-12T307-235l-119 50L78-375l103-78q-1-7-1-13.5v-27q0-6.5 1-13.5L78-585l110-190 119 50q11-8 23-15t24-12l16-128h220l16 128q13 5 24.5 12t22.5 15l119-50 110 190-103 78q1 7 1 13.5v27q0 6.5-2 13.5l103 78-110 190-118-50q-11 8-23 15t-24 12L590-80H370Zm70-80h79l14-106q31-8 57.5-23.5T639-327l99 41 39-68-86-65q5-14 7-29.5t2-31.5q0-16-2-31.5t-7-29.5l86-65-39-68-99 42q-22-23-48.5-38.5T533-694l-13-106h-79l-14 106q-31 8-57.5 23.5T321-633l-99-41-39 68 86 64q-5 15-7 30t-2 32q0 16 2 31t7 30l-86 65 39 68 99-42q22 23 48.5 38.5T427-266l13 106Zm42-180q58 0 99-41t41-99q0-58-41-99t-99-41q-59 0-99.5 41T342-480q0 58 40.5 99t99.5 41Zm-2-140Z"]);
    assert_eq!(paths(HOME_SYMBOL), ["M240-200h120v-200q0-17 11.5-28.5T400-440h160q17 0 28.5 11.5T600-400v200h120v-360L480-740 240-560v360Zm-80 0v-360q0-19 8.5-36t23.5-28l240-180q21-16 48-16t48 16l240 180q15 11 23.5 28t8.5 36v360q0 33-23.5 56.5T720-120H560q-17 0-28.5-11.5T520-160v-200h-80v200q0 17-11.5 28.5T400-120H240q-33 0-56.5-23.5T160-200Zm320-270Z"]);
    assert_eq!(
        paths(HOME_TWOTONE),
        [
            "M12 3L2 12h3v8h6v-6h2v6h6v-8h3L12 3zm5 15h-2v-6H9v6H7v-7.81l5-4.5 5 4.5V18z",
            "M7 10.19V18h2v-6h6v6h2v-7.81l-5-4.5z",
        ]
    );
    assert_eq!(
        paths(BATTERY),
        [
            "M17 5.33C17 4.6 16.4 4 15.67 4H14V2h-4v2H8.33C7.6 4 7 4.6 7 5.33V13h10V5.33z",
            "M7 13v7.67C7 21.4 7.6 22 8.33 22h7.33c.74 0 1.34-.6 1.34-1.33V13H7z",
        ]
    );
    assert_eq!(
        paths(PALETTE),
        [
            "M12,22C6.49,22,2,17.51,2,12S6.49,2,12,2s10,4.04,10,9c0,3.31-2.69,6-6,6h-1.77c-0.28,0-0.5,0.22-0.5,0.5 c0,0.12,0.05,0.23,0.13,0.33c0.41,0.47,0.64,1.06,0.64,1.67C14.5,20.88,13.38,22,12,22z M12,4c-4.41,0-8,3.59-8,8s3.59,8,8,8 c0.28,0,0.5-0.22,0.5-0.5c0-0.16-0.08-0.28-0.14-0.35c-0.41-0.46-0.63-1.05-0.63-1.65c0-1.38,1.12-2.5,2.5-2.5H16 c2.21,0,4-1.79,4-4C20,7.14,16.41,4,12,4z",
            "M8 11.5a1.5 1.5 0 0 1-3 0 1.5 1.5 0 0 1 3 0z",
            "M11 7.5a1.5 1.5 0 0 1-3 0 1.5 1.5 0 0 1 3 0z",
            "M16 7.5a1.5 1.5 0 0 1-3 0 1.5 1.5 0 0 1 3 0z",
            "M19 11.5a1.5 1.5 0 0 1-3 0 1.5 1.5 0 0 1 3 0z",
        ]
    );
    assert_eq!(
        paths(OPEN_IN_FULL),
        ["M21,11 21,3 13,3 16.29,6.29 6.29,16.29 3,13 3,21 11,21 7.71,17.71 17.71,7.71z"]
    );
}

#[test]
fn real_files_paint_one_color_and_leave_out_what_is_invisible() {
    for (markup, count) in FILES {
        let drawing = read(markup).unwrap();
        assert_eq!(drawing.shapes.len(), count, "{markup}");
        assert_eq!(drawing.size, Some([24.0, 24.0]));
        let symbol = markup.contains("-960");
        let expected = if symbol {
            [0.0, -960.0, 960.0, 960.0]
        } else {
            [0.0, 0.0, 24.0, 24.0]
        };
        assert_eq!(drawing.view_box, expected);
        for shape in &drawing.shapes {
            assert_eq!(color(&shape.fill), Some(Color::Current), "{markup}");
            assert_eq!((&shape.stroke, shape.even_odd), (&None, false), "{markup}");
        }
    }
    let faint = |markup: &str| -> Vec<(f64, f64)> {
        let shapes = read(markup).unwrap().shapes;
        let faint = |shape: &Shape| (shape.opacity, shape.fill.as_ref().unwrap().opacity);
        shapes.iter().map(faint).collect()
    };
    // On a path, on a group, and of the fill alone.
    assert_eq!(faint(HOME_TWOTONE), [(1.0, 1.0), (0.3, 1.0)]);
    assert_eq!(faint(FILES[10].0), [(0.3, 1.0), (1.0, 1.0)]);
    assert_eq!(faint(BATTERY), [(1.0, 0.3), (1.0, 1.0)]);
}

#[test]
fn the_view_box_is_given_or_the_size() {
    let read = |attributes: &str| {
        let drawing = read(&format!("<svg {attributes}><path d='M1 1h2v2'/></svg>"))?;
        Ok::<_, String>((drawing.view_box, drawing.size))
    };
    let icon = [0.0, 0.0, 24.0, 24.0];
    for (attributes, expected) in [
        ("viewBox='0 0 24 24'", (icon, None)),
        (
            "viewBox='-1,-2 , 24 30' width='12' height='15px'",
            ([-1.0, -2.0, 24.0, 30.0], Some([12.0, 15.0])),
        ),
        (
            "width='48' height='24'",
            ([0.0, 0.0, 48.0, 24.0], Some([48.0, 24.0])),
        ),
        // One of them, or in units that are no pixels.
        ("viewBox='0 0 24 24' width='24'", (icon, None)),
        ("viewBox='0 0 24 24' width='1em' height='1em'", (icon, None)),
        (
            "viewBox='0 0 24 24' width='100%' height='100%'",
            (icon, None),
        ),
        ("viewBox='0 0 24 24' width='0' height='24'", (icon, None)),
        // `style` wins.
        (
            "viewBox='0 0 24 24' width='1em' height='9' style='width:32px;HEIGHT: 16px'",
            (icon, Some([32.0, 16.0])),
        ),
        // Harmless.
        (
            "viewBox='0 0 24 24' preserveAspectRatio='none' version='1.1' class='a' id='b' \
             data-x='<' aria-hidden='true' style='enable-background:new 0 0 24 24;--x:1'",
            (icon, None),
        ),
    ] {
        let attributes = attributes.replace('<', "&lt;");
        assert_eq!(read(&attributes), Ok(expected), "{attributes}");
    }
    for (attributes, message) in [
        (
            "",
            "<svg> on line 1 needs a viewBox, or width and height as numbers",
        ),
        (
            "width='24'",
            "<svg> on line 1 needs a viewBox, or width and height as numbers",
        ),
        (
            "viewBox='0 0 24'",
            "viewBox=\"0 0 24\" on <svg> on line 1 is not supported: it takes x, y, width and \
             height, the last two greater than 0",
        ),
        (
            "viewBox='0 0 0 24'",
            "viewBox=\"0 0 0 24\" on <svg> on line 1 is not supported: it takes x, y, width and \
             height, the last two greater than 0",
        ),
    ] {
        assert_eq!(read(attributes), Err(message.to_owned()));
    }
}

/// A vector is drawn whole and centered, whatever its size is.
#[test]
fn a_picture_that_is_stretched_or_moved_in_its_size_is_refused() {
    let read = |attributes: &str| {
        read(&format!(
            "<svg viewBox='0 0 24 24' {attributes}><path d='M1 1h2v2'/></svg>"
        ))
    };
    for ratio in ["none", "xMinYMid", "xMidYMax meet", "xMidYMid slice"] {
        let ratio = format!("preserveAspectRatio='{ratio}'");
        let error = read(&format!("width='200' height='20' {ratio}")).unwrap_err();
        assert_eq!(
            error,
            "preserveAspectRatio on <svg> on line 1 is not supported: a vector is drawn whole and \
             in the middle of its size; give the <svg> a size in the ratio of its viewBox"
        );
        // Nothing to stretch or to move.
        for size in ["", "width='48' height='48'", "width='48'"] {
            assert!(read(&format!("{size} {ratio}")).is_ok(), "{size} {ratio}");
        }
    }
    for ratio in ["xMidYMid", "xMidYMid meet", " xMidYMid  meet ", ""] {
        let sized = format!("width='200' height='20' preserveAspectRatio='{ratio}'");
        assert_eq!(read(&sized).unwrap().size, Some([200.0, 20.0]), "{ratio}");
    }
}

#[test]
fn paint_is_inherited_and_the_style_attribute_wins() {
    let shapes = drawing(
        r##"<g fill="#110000" stroke="#002200" stroke-width="3" stroke-linecap="round"
              stroke-linejoin="bevel" stroke-dasharray="4 2" fill-rule="evenodd"
              fill-opacity=".5" stroke-opacity="25%">
             <path d="M1 1h2v2z"/>
             <g fill="none" style="stroke-width: 1px; stroke-linecap: SQUARE; stroke: #000033">
               <rect width="5" height="5" stroke="#444444" stroke-dasharray="3"/>
             </g>
             <path d="M1 1h2v2z" stroke="none" style="fill:#123456" fill="#654321"
                   fill-rule="nonzero" fill-opacity="1"/>
             <path d="M1 1h2v2z" stroke-dasharray="none" fill="inherit"/>
           </g>
           <path d="M1 1h2v2z"/>"##,
    )
    .shapes;
    let ink = |hex: &str, opacity: f64| Ink {
        color: literal(hex),
        opacity,
    };
    let outer = Stroke {
        ink: ink("#002200", 0.25),
        width: 3.0,
        cap: "round",
        join: "bevel",
        dash: Some([4.0, 2.0]),
    };
    let first = Shape {
        d: "M1 1h2v2z".into(),
        fill: Some(ink("#110000", 0.5)),
        stroke: Some(outer.clone()),
        even_odd: true,
        opacity: 1.0,
    };
    let expected = [
        first.clone(),
        Shape {
            d: "M0 0h5v5H0z".into(),
            fill: None,
            stroke: Some(Stroke {
                ink: ink("#444444", 0.25),
                width: 1.0,
                cap: "square",
                dash: Some([3.0, 3.0]),
                ..outer.clone()
            }),
            // Without a fill there is no rule for it.
            even_odd: false,
            opacity: 1.0,
        },
        Shape {
            fill: Some(ink("#123456", 1.0)),
            stroke: None,
            even_odd: false,
            ..first.clone()
        },
        Shape {
            stroke: Some(Stroke {
                dash: None,
                ..outer
            }),
            ..first.clone()
        },
        // Nothing leaves the group.
        Shape {
            fill: Some(Ink {
                color: Color::Current,
                opacity: 1.0,
            }),
            stroke: None,
            even_odd: false,
            ..first
        },
    ];
    assert_eq!(shapes, expected);
}

#[test]
fn a_stroke_has_the_defaults_of_the_standard() {
    let stroke = only(r##"<path d="M1 1h2" stroke="#110000"/>"##).stroke;
    let ink = Ink {
        color: literal("#110000"),
        opacity: 1.0,
    };
    let expected = Stroke {
        ink,
        width: 1.0,
        cap: "butt",
        join: "miter",
        dash: None,
    };
    assert_eq!(stroke, Some(expected));
}

#[test]
fn hidden_parts_are_dropped_and_can_be_shown_again_only_with_visibility() {
    let shape = only(
        r#"<g visibility="hidden"><path d="M1 1h2v2"/><path d="M2 2h2v2" visibility="visible"/></g>
           <g display="none"><path d="M3 3h2v2" display="inline" visibility="visible"/>
             <image/><path d="what is not shown is not read"/></g>
           <path d="M4 4h2v2" style="display: none"/>"#,
    );
    assert_eq!(shape.d, "M2 2h2v2");
}

#[test]
fn what_paints_nothing_is_left_out() {
    for nothing in [
        r#"<path d="M0 0h24v24H0z" fill="none"/>"#,
        r#"<path d="M0 0h24v24H0z" fill="transparent"/>"#,
        r#"<path d="M0 0h24v24H0z" stroke="none" fill="none"/>"#,
        r##"<path d="M0 0h24v24H0z" stroke="#110000" stroke-width="0" fill="none"/>"##,
        r##"<path d="M0 0h24v24H0z" stroke="#110000" stroke-opacity="0" fill-opacity="0"/>"##,
        r#"<path d="M0 0h24v24H0z" opacity="0"/>"#,
        r#"<path d="M0 0h24v24H0z" transform="scale(0)"/>"#,
        r#"<path d="M0 0h24v24H0z" transform="scale(1 0)"/>"#,
        r#"<path/>"#,
        r#"<path d=""/>"#,
        r##"<path d="M5 5" stroke="#110000"/>"##,
        r#"<path d="M5 5L9 9"/>"#,
        r#"<line x1="1" x2="5"/>"#,
        r#"<rect width="5"/>"#,
        r#"<circle cx="5" cy="5"/>"#,
        r#"<polygon points=""/>"#,
        r#"<g/>"#,
        r#"<title>Icon</title><desc><b xmlns="other">of</b></desc><metadata><a/></metadata>"#,
        r#"<defs/><defs><!-- none --><title/></defs>"#,
        "text",
    ] {
        let shape = only(&format!("{nothing}<path d=\"M1 1h2v2\"/>"));
        assert_eq!(shape.d, "M1 1h2v2", "{nothing}");
        let error = read(&icon(nothing)).unwrap_err();
        assert_eq!(error, "<svg> on line 1 paints nothing", "{nothing}");
    }
    // The black that a line has by the standard is not a color of the file.
    let line = only(r##"<line x1="1" y1="1" x2="9" y2="9" stroke="#110000"/>"##);
    assert_eq!((line.d.as_str(), line.fill), ("M1 1 9 9", None));
    let cross = only(r##"<path d="M18 6L6 18M6 6l12 12" stroke="#110000"/>"##);
    assert_eq!(cross.fill, None);
    // One point with a line of no length is a dot.
    let dot = only(r##"<path d="M5 5h0" stroke="#110000" stroke-linecap="round"/>"##);
    assert_eq!(dot.d, "M5 5h0");
}

#[test]
fn current_color_is_what_the_file_says_it_is() {
    for (inside, fill) in [
        (r#"<path d="M1 1h2v2"/>"#, Color::Current),
        (
            r#"<path d="M1 1h2v2" fill="currentColor"/>"#,
            Color::Current,
        ),
        (
            r##"<path d="M1 1h2v2" color="#110000" fill="currentColor"/>"##,
            literal("#110000"),
        ),
        (
            r##"<g fill="currentColor" color="#110000"><g style="color:#002200">
                 <path d="M1 1h2v2" color="currentColor"/></g></g>"##,
            literal("#002200"),
        ),
        // `none` is no color, so browsers keep the one around it.
        (
            r##"<g color="#110000"><path d="M1 1h2v2" color="none" fill="currentColor"/></g>"##,
            literal("#110000"),
        ),
        // No fill is black and not `color`.
        (r##"<path d="M1 1h2v2" color="#110000"/>"##, Color::Current),
    ] {
        assert_eq!(color(&only(inside).fill), Some(fill), "{inside}");
    }
}

#[test]
fn transforms_add_up_and_strokes_grow_with_them() {
    let shape = only(
        r##"<g transform="translate(2 2)"><g transform="scale(.5)">
             <path d="M4 4h8v3z" transform="translate(1)" stroke="#110000" stroke-width="3"
                   stroke-dasharray="4 1"/></g></g>"##,
    );
    assert_eq!(shape.d, "M4.5 4H8.5V5.5z");
    let stroke = shape.stroke.unwrap();
    assert_eq!((stroke.width, stroke.dash), (1.5, Some([2.0, 0.5])));

    // In CSS, and rounded to 1/10,000 of 24 or finer.
    let shape = only(
        r##"<circle cx="3" cy="3" r="2" style="transform: translate(1px, 1.23456px) scale(1.33333)"
              transform="scale(9)" stroke="#110000" stroke-width="1"/>"##,
    );
    assert!(shape.d.starts_with("M7.667 5.235C"), "{}", shape.d);
    assert_eq!(shape.stroke.unwrap().width, 1.333);
    let thin = r##"<g transform="scale(.0001)"><path d="M0 0h90000" stroke="#110000"/></g>"##;
    assert_eq!(only(thin).stroke.unwrap().width, 0.0001);

    // Uneven is fine without a stroke.
    let shape = only(r#"<rect width="4" height="4" transform="scale(1 2)"/>"#);
    assert_eq!(shape.d, "M0 0H4V8H0z");
}

/// `<element …> on line N is not supported: …` and its relatives, all of them whole.
#[test]
fn what_a_vector_cannot_show_is_refused_with_its_place() {
    let elements = [
        "use",
        "style",
        "script",
        "image",
        "text",
        "linearGradient",
        "radialGradient",
        "pattern",
        "mask",
        "filter",
        "foreignObject",
        "svg",
        "symbol",
        "marker",
        "switch",
        "a",
        "animate",
        "set",
        "view",
        "PATH",
        "video",
    ];
    for name in elements {
        let message = format!("<{name}> on line 3 {UNSUPPORTED}");
        for inside in [
            format!("<path d='M1 1h2v2'/>\n<{name}/>"),
            format!("<g><g>\n<{name}><path d='M1 1h2v2'/></{name}></g></g>"),
            format!("<defs>\n<{name}/></defs>"),
            format!("<path d='M1 1h2v2'>\n<{name}/></path>"),
        ] {
            assert_eq!(read(&icon(&inside)), Err(message.clone()), "{inside}");
        }
    }
    assert_eq!(
        read(&icon("<path d='M1 1h2v2'/>\n<linearGradient id='a'/>")).unwrap_err(),
        "<linearGradient> on line 3 is not supported: a vector takes shapes with solid colors. \
         Import a PNG instead"
    );
    for (inside, what) in [
        (
            "<defs>\n<path d='M1 1h2v2'/></defs>",
            "<path> on line 3 in <defs>",
        ),
        (
            "<h:p xmlns:h='http://www.w3.org/1999/xhtml'/>",
            "<h:p> on line 2",
        ),
        ("<path xmlns='' d='M1 1h2v2'/>", "<path> on line 2"),
        ("<g mask='url(#a)'/>", "mask on <g> on line 2"),
        ("<g\n\nfilter='blur(2px)'/>", "filter on <g> on line 2"),
        (
            "\n<path marker-end='url(#a)'/>",
            "marker-end on <path> on line 3",
        ),
        (
            "<path marker-start='url(#a)'/>",
            "marker-start on <path> on line 2",
        ),
        (
            "<path marker-mid='url(#a)'/>",
            "marker-mid on <path> on line 2",
        ),
        (
            "<path style='marker:url(#a)'/>",
            "marker on <path> on line 2",
        ),
        (
            "<g style='mix-blend-mode:multiply'/>",
            "mix-blend-mode on <g> on line 2",
        ),
        ("<g style='rotate:5deg'/>", "rotate on <g> on line 2"),
        (
            "<path style='offset:path(\"M9 9h9\")'/>",
            "offset on <path> on line 2",
        ),
        // Browsers take these for the properties without the prefix.
        (
            "<path style='-webkit-filter:blur(2px)'/>",
            "filter on <path> on line 2",
        ),
        (
            "<g style='-webkit-mask-image:url(#a)'/>",
            "mask-image on <g> on line 2",
        ),
        // Shown to some, or to nobody.
        (
            "<g systemLanguage='fr'/>",
            "systemLanguage on <g> on line 2",
        ),
        (
            "<path requiredExtensions=''/>",
            "requiredExtensions on <path> on line 2",
        ),
        (
            "<path style='d:path(\"M0 0h9\")'/>",
            "d on <path> on line 2",
        ),
        (
            "<path fill='url(#a)'/>",
            "fill=\"url(#a)\" on <path> on line 2",
        ),
        (
            "<path style='stroke:url(#a) red'/>",
            "stroke=\"url(#a) red\" on <path> on line 2",
        ),
        (
            "<g fill='url(#a-very-long-name-of-a-gradient)'/>",
            "fill=\"url(#a-very-long-nam…\" on <g> on line 2",
        ),
    ] {
        let message = format!("{what} {UNSUPPORTED}");
        assert_eq!(read(&icon(inside)), Err(message), "{inside}");
    }
    let sheet = format!("\n<?xml-stylesheet href='a.css'?>{}", icon(""));
    let message = format!("<?xml-stylesheet?> on line 2 {UNSUPPORTED}");
    assert_eq!(read(&sheet), Err(message));
    for name in ["background", "clip-path"] {
        let root = format!("<svg xmlns='{SVG}' viewBox='0 0 9 9' style='{name}:url(#a)'/>");
        let message = format!("{name} on <svg> on line 1 {UNSUPPORTED}");
        assert_eq!(read(&root), Err(message));
    }
}

#[test]
fn values_that_cannot_be_followed_are_refused_with_what_can() {
    let stroked = "<path d='M1 1L9 1L1 2' stroke='#110000' stroke-width='2'";
    let dashed = &format!("{stroked} stroke-dasharray='1 2'");
    for (inside, message) in [
        (
            &format!("<g transform='scale(1 2)'>\n{stroked}/></g>"),
            "<path> on line 3 is not supported: its transform makes the stroke wider in one \
             direction than in the other. Scale evenly, or import a PNG instead",
        ),
        (
            &format!("{stroked} vector-effect='non-scaling-stroke'/>"),
            "vector-effect on <path> on line 2 is not supported: the stroke of a vector grows \
             with it; remove it",
        ),
        (
            &format!("{stroked} paint-order='stroke' fill='#110000'/>"),
            "paint-order on <path> on line 2 is not supported: a vector paints the stroke over \
             the fill; draw the shape twice",
        ),
        (
            &format!("{stroked} stroke-miterlimit='20'/>"),
            "stroke-miterlimit on <path> on line 2 is not supported: a vector cuts corners at 4, \
             which shows here; use 4, or round joins",
        ),
        (
            &format!("{dashed} stroke-dashoffset='1'/>"),
            "stroke-dashoffset on <path> on line 2 is not supported: a dash begins where the \
             path begins; remove it",
        ),
        (
            &format!("{dashed} pathLength='1'/>"),
            "pathLength on <path> on line 2 is not supported: a dash is measured in units of the \
             viewBox; remove it",
        ),
        (
            &"<g stroke-dasharray='4 2 1'/>".to_owned(),
            "stroke-dasharray=\"4 2 1\" on <g> on line 2 is not supported: a vector takes two \
             numbers greater than 0",
        ),
        (
            &"<g stroke-width='-1'/>".to_owned(),
            "stroke-width=\"-1\" on <g> on line 2 is not supported: write a number without a unit",
        ),
        (
            &"<g opacity='much'/>".to_owned(),
            "opacity=\"much\" on <g> on line 2 is not supported: write a number from 0 to 1",
        ),
        (
            &"<g stroke-linejoin='arcs'/>".to_owned(),
            "stroke-linejoin=\"arcs\" on <g> on line 2 is not supported: a vector takes miter, \
             round, bevel",
        ),
        (
            &"<g transform='rotate(1turn)'/>".to_owned(),
            "transform=\"rotate(1turn)\" on <g> on line 2 is not supported: it takes matrix, \
             translate, scale, rotate, skewX and skewY",
        ),
        (
            &"<g transform='scale(2)' transform-origin='center'/>".to_owned(),
            "transform-origin on <g> on line 2 is not supported: write translate(x y) before the \
             transform and translate(-x -y) after it",
        ),
        (
            // The other half of it is the middle.
            &"<g transform='scale(2)' transform-origin='0'/>".to_owned(),
            "transform-origin on <g> on line 2 is not supported: write translate(x y) before the \
             transform and translate(-x -y) after it",
        ),
        (
            &"<g transform='scale(2)' style='transform-box:fill-box'/>".to_owned(),
            "transform-box on <g> on line 2 is not supported: a transform is in units of the \
             viewBox; remove it",
        ),
        (
            &format!("<g transform='scale(9)'>{stroked} stroke-dasharray='1 2000'/></g>"),
            "stroke-dasharray on <path> on line 2 is not supported: a vector takes dashes of up \
             to 10000 units of the viewBox",
        ),
        (
            &"<path d='M1 1h9' stroke='#110000' stroke-width='100001'/>".to_owned(),
            "stroke-width on <path> on line 2 is not supported: a vector takes up to 100000 units \
             of the viewBox",
        ),
        (
            &"<g style='/* red */ fill:#110000'/>".to_owned(),
            "style=\"/* red */ fill:#1100…\" on <g> on line 2 is not supported: write name:value \
             pairs with ; between them",
        ),
        (
            &"\n<path d='M1 1L5 5 #junk'/>".to_owned(),
            "<path> on line 3: Path data is invalid at character 10 ('#'): expected a number or \
             a command (M L H V C S Q T A Z)",
        ),
        (
            &"<path d='L5 5'/>".to_owned(),
            "<path> on line 2: Path data must start with M or m",
        ),
        (
            &"<path transform='scale(1e5)' d='M1 1h9v9z'/>".to_owned(),
            "<path> on line 2: its transform leaves the range of ±100000",
        ),
        (
            &"<rect width='100%' height='9'/>".to_owned(),
            "<rect> on line 2: width=\"100%\" is not supported: write a number without a unit",
        ),
        (
            &"<polygon points='1 2 3'/>".to_owned(),
            "<polygon> on line 2: points=\"1 2 3\" is invalid: it takes pairs of numbers",
        ),
    ] {
        assert_eq!(read(&icon(inside)), Err(message.to_owned()), "{inside}");
    }
    let root = "<svg viewBox='0 0 9 9' transform='rotate(90)'/>";
    assert_eq!(
        read(root).unwrap_err(),
        "transform on <svg> on line 1 is not supported: put it on a <g> around the shapes"
    );
}

#[test]
fn what_would_not_change_the_picture_is_accepted() {
    for attributes in [
        // As drawing programs write it on everything.
        "clip-path='none' mask='none' filter='none' marker-end='none' vector-effect='none' \
         stroke-dashoffset='0' style='mix-blend-mode:normal;isolation:auto;paint-order:normal'",
        "clip-rule='evenodd' shape-rendering='crispEdges' class='st0' onclick='alert(1)'",
        // Without a stroke, a dash or a pointed corner.
        "vector-effect='non-scaling-stroke' stroke-miterlimit='20' paint-order='stroke'",
        "stroke='#110000' stroke-dashoffset='4' pathLength='1' stroke-miterlimit='10'",
        "stroke='#110000' stroke-miterlimit='2' stroke-linejoin='round' paint-order='fill stroke'",
        "stroke='#110000' stroke-width='2' transform='rotate(30) scale(-1 1)'",
        "transform='scale(2)' transform-origin='0px 0' style='transform-box:view-box'",
        "transform='none' transform-origin='0' style='transform-box:fill-box'",
        "style='-webkit-filter:none;-webkit-font-smoothing:antialiased'",
    ] {
        only(&format!("<path d='M1 1h4v4h-4z' {attributes}/>"));
    }
    // With prefixes, as other programs write them.
    let prefixed = format!(
        "\u{feff}<?xml version='1.0' encoding='UTF-8'?>\n<!-- made by hand -->\n\
         <s:svg xmlns:s='{SVG}' xmlns:i='http://example.com/i' i:version='1' viewBox='0 0 9 9'>\
         <s:path i:label='x' d='M1 1h2v2'/></s:svg>"
    );
    assert_eq!(read(&prefixed).unwrap().shapes.len(), 1);
}

/// Notes that programs keep for themselves, wherever they put them.
#[test]
fn elements_and_attributes_of_other_namespaces_are_left_out() {
    let notes = "<x:view xmlns:x='http://example.com/x' fill='url(#a)' style='junk'>text\n\
         <x:grid/><path d='junk'/><use/><g fill='#110000'/></x:view>";
    let path = "<path d='M1 1h2v2' fill='#110000'/>";
    for inside in [
        format!("{notes}{path}{notes}"),
        format!("<defs>{notes}</defs>{path}"),
        format!("<g><g>{notes}</g>{notes}{path}</g>"),
        path.replace("/>", &format!(">{notes}</path>")),
        path.replace(
            "/>",
            " xmlns:x='http://example.com/x' x:d='junk' x:style='fill:none' x:clip-path='url(#a)' \
             x:transform='junk' x:href='#a'/>",
        ),
    ] {
        let shape = only(&inside);
        assert_eq!(shape.d, "M1 1h2v2", "{inside}");
        assert_eq!(color(&shape.fill), Some(literal("#110000")), "{inside}");
    }
    let error = read(&icon(&format!("{path}<x:view/>"))).unwrap_err();
    assert_eq!(
        error,
        "The SVG is not valid XML: the prefix \"x\" on line 2 is not declared"
    );
}

/// A sheet is for the whole document, and an animation for whatever it names.
#[test]
fn what_acts_on_other_elements_is_refused_wherever_it_stands() {
    let xhtml = format!("xmlns:h='{XHTML}'");
    let around = [
        ("<metadata>", "</metadata>"),
        ("<title>", "</title>"),
        ("<g><desc><b>", "</b></desc></g>"),
        ("<x:a xmlns:x='http://example.com/x'><x:b>", "</x:b></x:a>"),
        (
            "<defs><x:a xmlns:x='http://example.com/x'>",
            "</x:a></defs>",
        ),
        ("<clipPath>", "</clipPath>"),
        ("<g display='none'>", "</g>"),
    ];
    for (open, close) in around {
        for (element, name) in [
            ("<style>path{fill:red}</style>".to_owned(), "style"),
            ("<style xmlns=''/>".to_owned(), "style"),
            (format!("<h:style {xhtml}/>"), "h:style"),
            (format!("<h:link {xhtml} rel='stylesheet'/>"), "h:link"),
            ("<set href='#a' attributeName='d'/>".to_owned(), "set"),
            ("<animate/>".to_owned(), "animate"),
        ] {
            let inside = format!("<path id='a' d='M1 1h2v2'/>{open}\n{element}{close}");
            let message = format!("<{name}> on line 3 {UNSUPPORTED}");
            assert_eq!(read(&icon(&inside)), Err(message), "{inside}");
        }
        // Of these namespaces only: that is no sheet for a browser.
        let other = "<x:style xmlns:x='http://example.com/x'/>";
        only(&format!("<path d='M1 1h2v2'/>{open}{other}{close}"));
    }
}

#[test]
fn markup_that_is_no_svg_says_why() {
    let other = "write <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">…</svg>";
    for (markup, message) in [
        ("<html/>", format!("<html> on line 1 is no SVG: {other}")),
        (
            "<svg xmlns='https://www.w3.org/2000/svg' viewBox='0 0 9 9'/>",
            format!("<svg> on line 1 is no SVG: {other}"),
        ),
        (
            "",
            "The SVG is not valid XML: the document does not have a root node".into(),
        ),
        (
            "<svg>\n<g></svg>",
            "The SVG is not valid XML: </svg> on line 2 closes <g>".into(),
        ),
        (
            "<svg>\n<g>",
            "The SVG is not valid XML: the root node was opened but never closed".into(),
        ),
        (
            "<svg>\n<g a:b=''/></svg>",
            "The SVG is not valid XML: the prefix \"a\" on line 2 is not declared".into(),
        ),
        (
            "<svg fill='' fill=''/>",
            "The SVG is not valid XML: \"fill\" on line 1 is there twice".into(),
        ),
        (
            "<svg>&nbsp;</svg>",
            "The SVG is not valid XML: the entity \"nbsp\" on line 1 is unknown; write the \
             character"
                .into(),
        ),
        (
            "<svg><g fill=red/></svg>",
            "The SVG is not valid XML: expected a quote not 'r' at 1:14".into(),
        ),
    ] {
        assert_eq!(read(markup), Err(message), "{markup}");
    }
}

#[test]
fn a_message_quotes_forty_characters_at_most() {
    let long = "q".repeat(300);
    for markup in [
        format!("<{long}/>"),
        format!("<svg viewBox='{long}'/>"),
        format!("<svg {long}:a=''/>"),
        format!("<svg {long}='' {long}=''/>"),
        format!("<svg>&{long};</svg>"),
        format!("<svg><{long}></{long}q></svg>"),
        icon(&format!("<{long}/>")),
        icon(&format!("<g fill='{long}'/>")),
        icon(&format!("<g style='{long}'/>")),
        icon(&format!("<g transform='{long}'/>")),
        icon(&format!("<g stroke-width='{long}'/>")),
        icon(&format!("<rect width='{long}'/>")),
        icon(&format!("<polygon points='{long}'/>")),
        icon(&format!("<path d='{long}'/>")),
        icon(&format!("<path d='M{long}'/>")),
        icon(&format!("{}<{long}/>", "<g>".repeat(31))),
    ] {
        let error = read(&markup).unwrap_err();
        let quoted = error.matches('q').count();
        // "quote" and "required" may be words of the message.
        assert!(quoted <= 42 && error.len() < 260, "{quoted}: {error}");
    }
}
