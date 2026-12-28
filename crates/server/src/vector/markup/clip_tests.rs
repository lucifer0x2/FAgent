//! `clip-path`: left out where it cuts nothing off, else refused with its place.
use super::*;
use crate::vector::markup::read;
use crate::vector::markup::tests::{drawing, icon};
use fagent_vector::kurbo::{self, Rect, Shape as _, StrokeOpts};

/// Figma's, around everything.
const WHOLE: &str = "<rect width='24' height='24' fill='white'/>";
const SQUARE: &str = "<path d='M3 3h18v18H3z'/>";

fn clip(id: &str, inside: &str) -> String {
    format!("<clipPath id='{id}'>{inside}</clipPath>")
}

/// `shapes` in a clip that is `inside`.
fn clipped(inside: &str, shapes: &str) -> String {
    let clip = clip("a", inside);
    format!("<g clip-path='url(#a)'>{shapes}</g><defs>{clip}</defs>")
}

fn is_accepted(inside: &str) -> bool {
    match read(&icon(inside)) {
        Ok(_) => true,
        Err(error) => {
            assert!(error.contains(CUT), "{error}: {inside}");
            false
        }
    }
}

#[test]
fn a_clip_around_everything_is_left_out() {
    let expected = drawing(SQUARE);
    for rectangle in [
        WHOLE,
        "<path d='M0 0h24v24H0z'/>",
        "<path d='M0 0h24v24H0V0z'/>",
        "<path d='M24 24H0V0h24v24'/>",
        "<path d='m.1.2h23.9v23.8h-23.9v-23.8z'/>",
        "<polygon points='0,0 0,24 24,24 24,0'/>",
        "<path d='M12-12l24 24-24 24-24-24z' clip-rule='evenodd'/>",
        "<rect x='3' y='3' width='18' height='18' rx='0'/>",
        "<rect x='-9' y='-9' width='99' height='99' style='width:40px'/>",
        "<rect width='1' height='1' transform='scale(24)'/>",
        "<!-- a --><title>Clip</title>\n<rect width='24' height='24'><desc/></rect> ",
        "<x:a xmlns:x='http://example.com/x'/><rect width='24' height='24' clip-path='none'/>",
    ] {
        assert_eq!(
            drawing(&clipped(rectangle, SQUARE)),
            expected,
            "{rectangle}"
        );
    }
    let definition = clip("a", WHOLE);
    let on_path = |attribute: &str| SQUARE.replace("/>", &format!(" {attribute}/>"));
    for inside in [
        format!("<defs>{definition}</defs><g clip-path='url(#a)'>{SQUARE}</g>"),
        format!("{definition}{}", on_path("clip-path='url(#a)'")),
        format!(
            "{}<g>{definition}</g>",
            on_path("style='fill-rule:nonzero;clip-path:url(#a)'")
        ),
        format!("{definition}{}", on_path("clip-path='url(\"#a\")'")),
        format!(
            "{definition}{}",
            on_path("style=\"clip-path: URL( '#a' )\"")
        ),
        // The style wins.
        format!(
            "{definition}{}",
            on_path("clip-path='url(#b)' style='clip-path:url(#a)'")
        ),
        on_path("clip-path='url(#b)' style='clip-path:none'"),
        // In the shape itself, and where nothing is drawn.
        format!("<path d='M3 3h18v18H3z' clip-path='url(#a)'>{definition}</path>"),
        format!(
            "<g display='none'>{definition}</g>{}",
            on_path("clip-path='url(#a)'")
        ),
        definition.replace("<clipPath", "<clipPath clipPathUnits='userSpaceOnUse'")
            + &on_path("clip-path='url(#a)'"),
        // The first one with an id has it.
        format!(
            "{definition}{}{}",
            clip("a", "<circle r='1'/>"),
            on_path("clip-path='url(#a)'")
        ),
        // Nobody uses these.
        format!("{SQUARE}<clipPath><use/><circle r='1'/></clipPath><g><clipPath id='b'/></g>"),
        // Nothing is inside.
        format!("{SQUARE}{definition}<g clip-path='url(#a)'/>"),
        format!("{SQUARE}{definition}<g transform='scale(0)' clip-path='url(#a)'>{SQUARE}</g>"),
    ] {
        assert_eq!(drawing(&inside), expected, "{inside}");
    }
}

/// Ink outside of the view box is painted, so a clip there would show.
#[test]
fn a_clip_that_cuts_is_refused_with_its_place() {
    let message = |element: &str, line: usize| {
        Err(format!(
            "clip-path on <{element}> on line {line} is not supported: a vector cannot cut, and \
             shapes inside reach over the edge of this one; cut the shapes themselves, or import a \
             PNG instead"
        ))
    };
    for shapes in [
        "<path d='M3 3h22v9z'/>",
        "<path d='M3-3h9v9z'/>",
        "<path d='M3 3h9v9z'/><circle cx='1' cy='12' r='2'/>",
        "<path d='M3 1h9' stroke='#110000' stroke-width='3'/>",
        "<path d='M40 40h9v9z'/>",
    ] {
        let inside = clipped(WHOLE, shapes);
        assert_eq!(read(&icon(&inside)), message("g", 2), "{inside}");
    }
    let small = clip("small", "<rect x='3' y='3' width='17' height='18'/>");
    let whole = clip("whole", WHOLE);
    let used = "clip-path='url(#small)'";
    for (inside, element, line) in [
        (format!("{small}\n{}", SQUARE.replace("/>", &format!(" {used}/>"))), "path", 3),
        // Outside of it nothing is cut; the inner one is the one that cuts.
        (
            format!("{small}{whole}<g clip-path='url(#whole)'>\n<g {used}>{SQUARE}</g></g>"),
            "g",
            3,
        ),
        (
            format!("{small}{whole}<g {used}>\n<g clip-path='url(#whole)'>{SQUARE}</g></g>"),
            "g",
            2,
        ),
        // As that of the element around it, but in units of its own.
        (
            format!("{small}<g {used}>\n<path d='M2 2h8v8H2z' transform='scale(2)' clip-path='inherit'/></g>")
                .replace("width='17' height='18'", "width='18' height='18'"),
            "path",
            3,
        ),
    ] {
        assert_eq!(read(&icon(&inside)), message(element, line), "{inside}");
    }
    // The one that cuts is not around the shape.
    let beside = format!("{small}<g {used}><path d='M4 4h2v2z'/></g>{SQUARE}");
    assert_eq!(drawing(&beside).shapes.len(), 2);
}

#[test]
fn only_a_plain_rectangle_is_taken() {
    let used = "<g clip-path='url(#a)'><path d='M9 9h1v1z'/></g>\n";
    for definition in [
        clip("a", ""),
        clip("a", "text"),
        clip("a", &WHOLE.repeat(2)),
        clip("a", "<use href='#b'/>"),
        clip("a", "<text>a</text>"),
        clip("a", "<g><rect width='24' height='24'/></g>"),
        clip("a", "<circle cx='12' cy='12' r='30'/>"),
        clip("a", "<rect width='24' height='24' rx='1'/>"),
        clip("a", "<rect width='24' height='0'/>"),
        clip("a", "<rect width='24' height='24'><use/></rect>"),
        clip("a", "<rect width='24' height='24' display='none'/>"),
        clip("a", "<rect width='24' height='24' visibility='hidden'/>"),
        clip("a", "<rect width='24' height='24' clip-path='url(#b)'/>"),
        clip("a", "<rect width='24' height='24' clip-path='inherit'/>"),
        clip("a", "<path/>"),
        clip("a", "<path d='M0 0h24v24z'/>"),
        clip("a", "<path d='M0 0h24v24H1z'/>"),
        clip("a", "<path d='M0 0h24L30 24H6z'/>"),
        clip("a", "<path d='M0 0h24v0h-24z'/>"),
        clip("a", "<path d='M0 0h24v24H0zM1 1h9v9H1z'/>"),
        clip("a", "<path d='M0 0h24v24q-12 0-24 0z'/>"),
        clip("a", WHOLE).replace(" id", " clip-path='url(#b)' id"),
        clip("a", WHOLE).replace(" id", " visibility='hidden' id"),
        clip("a", WHOLE).replace(" id", " clipPathUnits='objectBoundingBox' id"),
    ] {
        let error = read(&icon(&format!("{used}{definition}"))).unwrap_err();
        assert_eq!(
            error,
            "clip-path on <g> on line 2 is not supported: a vector takes only one plain rectangle \
             that cuts nothing off, and <clipPath> on line 3 is something else; remove it, or \
             import a PNG instead",
            "{definition}"
        );
    }
    // Hidden by what is around it, unless something nearer says otherwise.
    let hidden = format!("<g visibility='hidden'>{}</g>", clip("a", WHOLE));
    assert!(read(&icon(&format!("{used}{hidden}"))).is_err());
    let shown = hidden.replace("<rect", "<rect style='visibility:visible'");
    assert!(is_accepted(&format!("{used}{shown}")));
}

#[test]
fn a_clip_that_cannot_be_read_names_what_is_wrong() {
    let whole = clip("a", WHOLE);
    let rule = "it takes url(#…) with the id of a <clipPath> in the file";
    for value in [
        "url(#b)",
        "url(#)",
        "url(#A)",
        "url(b.svg#a)",
        "url(#a",
        "url(#a) border-box",
        "url(#%61)",
        "circle(9px)",
        "inset(0)",
        "border-box",
        "url(#g)",
    ] {
        let used = format!("<g id='g' clip-path='{value}'>{SQUARE}</g>{whole}");
        let error = read(&icon(&used)).unwrap_err();
        let value = shapes::quoted(value);
        let expected = format!("clip-path={value} on <g> on line 2 is not supported: {rule}");
        assert_eq!(error, expected);
    }
    for (rectangle, message) in [
        (
            "<rect width='100%' height='24'/>",
            "<rect> on line 3: width=\"100%\" is not supported: write a number without a unit",
        ),
        (
            "<path d='M0 0h24v24junk'/>",
            "<path> on line 3: Path data is invalid at character 11 ('j'): expected a number or a \
             command (M L H V C S Q T A Z)",
        ),
        (
            "<rect width='24' height='24' transform='turn(3)'/>",
            "transform=\"turn(3)\" on <rect> on line 3 is not supported: it takes matrix, \
             translate, scale, rotate, skewX and skewY",
        ),
        (
            "<rect width='24' height='24' mask='url(#b)'/>",
            "mask on <rect> on line 3 is not supported: a vector takes shapes with solid colors. \
             Import a PNG instead",
        ),
    ] {
        let inside = clipped(&format!("\n{rectangle}"), SQUARE);
        assert_eq!(read(&icon(&inside)).unwrap_err(), message);
    }
}

/// `true` where the ink ends at the edge, `false` where it is 1/20 further.
#[test]
fn strokes_count_with_their_width_caps_and_joins() {
    let stroke = "fill='none' stroke='#110000' stroke-width='2'";
    let round = "stroke-linecap='round' stroke-linejoin='round'";
    for [x, y, width, height, shape] in [
        [
            "2",
            "2",
            "20",
            "20",
            "<rect x='3' y='3' width='18' height='18'/>",
        ],
        ["2", "4", "9", "2", "<path d='M2 5h9'/>"],
        [
            "1",
            "4",
            "11",
            "2",
            "<path d='M2 5h9' stroke-linecap='round'/>",
        ],
        [
            "1",
            "4",
            "11",
            "2",
            "<path d='M2 5h9' stroke-linecap='square'/>",
        ],
        ["2", "2", "20", "20", "<circle cx='12' cy='12' r='9'/>"],
        ["2", "2", "10", "9", "<path d='M2 3h9v8'/>"],
        [
            "2.5",
            "2.5",
            "19",
            "19",
            "<g transform='scale(.5)'><rect x='6' y='6' width='36' height='36'/></g>",
        ],
        [
            "11",
            "7",
            "2",
            "10",
            "<path d='M7 12h10' transform='rotate(90 12 12)'/>",
        ],
    ] {
        let clip = |over: f64| {
            let number = |text: &str| text.parse::<f64>().unwrap();
            let (width, height) = (number(width) - over, number(height) - over);
            format!("<rect x='{x}' y='{y}' width='{width}' height='{height}'/>")
        };
        for paint in [
            stroke.to_owned(),
            format!("{stroke} stroke-dasharray='2 1'"),
        ] {
            let shape = format!("<g {paint}>{shape}</g>");
            assert!(is_accepted(&clipped(&clip(0.0), &shape)), "{shape}");
            assert!(!is_accepted(&clipped(&clip(0.05), &shape)), "{shape}");
        }
    }
    // As sets of outline icons are drawn, right up to the edge.
    let line = format!("<path {stroke} {round} d='M1 1h22v22'/>");
    assert!(is_accepted(&clipped(WHOLE, &line)));
}

#[test]
fn a_clip_is_in_the_units_of_the_element_that_names_it() {
    let small = "<rect width='10' height='10'/>";
    let shape = "<path d='M0 0h10v10H0z'/>";
    for (group, clip, shape, expected) in [
        // Its own transform moves the clip and the shape alike.
        ("translate(5 5) scale(1.2)", small, shape, true),
        ("rotate(30)", small, shape, true),
        ("skewX(20) scale(1 -2)", small, shape, true),
        ("rotate(30)", small, "<circle cx='5' cy='5' r='5'/>", true),
        (
            "rotate(30)",
            small,
            "<circle cx='5' cy='5' r='5.1'/>",
            false,
        ),
        (
            "translate(5 5)",
            small,
            "<path d='M0 0h10.1v10H0z'/>",
            false,
        ),
        // That of the clip only the clip.
        (
            "",
            "<rect width='10' height='10' transform='translate(1)'/>",
            shape,
            false,
        ),
        (
            "",
            "<rect width='10' height='10' transform='scale(2 1)'/>",
            shape,
            true,
        ),
        // Within the box of the turned rectangle, but not within it.
        (
            "",
            "<rect x='4' y='4' width='16' height='16' transform='rotate(45 12 12)'/>",
            "<path d='M3 3h2v2z'/>",
            false,
        ),
        (
            "",
            "<rect x='4' y='4' width='16' height='16' transform='rotate(45 12 12)'/>",
            "<path d='M12 1v22'  stroke='#110000' stroke-width='.1'/>",
            true,
        ),
        (
            "",
            "<path d='M12 1L23 12 12 23 1 12z'/>",
            "<path d='M12 1L23 12 12 23 1 12z'/>",
            true,
        ),
        (
            "",
            "<rect width='10' height='10' transform='scale(0)'/>",
            shape,
            false,
        ),
    ] {
        let inside = clipped(clip, shape).replacen("<g ", &format!("<g transform='{group}' "), 1);
        assert_eq!(is_accepted(&inside), expected, "{inside}");
    }
    // Both transforms: the clipPath's outside.
    let inside = clipped(
        "<rect width='1' height='1' transform='translate(1 1)'/>",
        "<path d='M2 2h2v2H2z'/>",
    );
    let scaled = inside.replace("<clipPath", "<clipPath transform='scale(2)'");
    assert!(!is_accepted(&inside) && is_accepted(&scaled));
}

/// A thousandth of the view box, whatever its size.
#[test]
fn what_files_round_off_does_not_count_as_cut() {
    for side in [1.0, 24.0, 960.0] {
        let read = |over: f64| {
            let far = side * (1.0 + over);
            read(&format!(
                "<svg viewBox='0 0 {side} {side}'><clipPath id='a'><path d='M0 0h{side}v{side}H0z'/>\
                 </clipPath><path clip-path='url(#a)' d='M0 0H{far}V{side}z'/></svg>"
            ))
        };
        assert!(read(0.9e-3).is_ok() && read(1.1e-3).is_err(), "{side}");
    }
}

#[test]
fn more_than_can_be_looked_at_is_refused() {
    let line = |curves: usize| {
        let curves = "t0 .001".repeat(curves);
        format!("<path stroke='#110000' stroke-width='.1' d='M.1 12{curves}'/>")
    };
    let nested = |curves: usize| {
        let open = "<g clip-path='url(#a)'>".repeat(20);
        let (close, clip) = ("</g>".repeat(20), clip("a", WHOLE));
        read(&icon(&format!("{open}{}{close}{clip}", line(curves))))
    };
    assert!(is_accepted(&clipped(WHOLE, &line(1_000))));
    assert!(nested(200).is_ok());
    assert_eq!(
        nested(210).unwrap_err(),
        "clip-path on <g> on line 2 is not supported: too much inside is near its edge to see that \
         it cuts nothing off; remove it if it does not"
    );
}

/// Turned and scaled clips and strokes, against the outline that kurbo makes of the stroke.
#[test]
fn random_clips_are_accepted_when_the_outline_lies_in_them() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |from: f64, to: f64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        from + (to - from) * (state % 1_000) as f64 / 1_000.0
    };
    let mut counts = [0; 2];
    for _ in 0..3_000 {
        let turn = |random: &mut dyn FnMut(f64, f64) -> f64| {
            let [scale, angle, x, y] = [(0.6, 1.4), (-180.0, 180.0), (-4.0, 4.0), (-4.0, 4.0)]
                .map(|(from, to)| random(from, to));
            let text = format!("translate({x} {y}) rotate({angle}) scale({scale})");
            (shapes::transform(&text).unwrap(), text)
        };
        let (group, group_text) = turn(&mut random);
        let (own, own_text) = turn(&mut random);
        let [x, y] = [random(-12.0, -6.0), random(-12.0, -6.0)];
        let [width, height] = [random(16.0, 24.0), random(16.0, 24.0)];
        let mut n = || random(-6.0, 6.0);
        let d = format!(
            "M{} {}L{} {}Q{} {} {} {}z",
            n(),
            n(),
            n(),
            n(),
            n(),
            n(),
            n(),
            n()
        );
        let inside = format!(
            "<clipPath id='a' transform='{own_text}'>\
             <rect x='{x}' y='{y}' width='{width}' height='{height}'/></clipPath>\
             <g transform='{group_text}' clip-path='url(#a)'>\
             <path d='{d}' stroke='#110000' stroke-width='2'/></g>"
        );
        // In units of the group, and from there into those of the rectangle.
        let path = scan(&d).unwrap().outline;
        let style = kurbo::Stroke::new(2.0)
            .with_caps(kurbo::Cap::Butt)
            .with_join(kurbo::Join::Miter)
            .with_miter_limit(4.0);
        let outline = kurbo::stroke(&path, &style, &StrokeOpts::default(), 1e-4);
        let ink = (own.inverse() * outline).bounding_box();
        let around = Rect::new(x, y, x + width, y + height);
        let over = [
            around.x0 - ink.x0,
            around.y0 - ink.y0,
            ink.x1 - around.x1,
            ink.y1 - around.y1,
        ];
        let scale = (group * own).determinant().abs().sqrt();
        let over = over.into_iter().fold(f64::MIN, f64::max) * scale;
        let is_accepted = is_accepted(&inside);
        counts[usize::from(is_accepted)] += 1;
        // Coordinates are rounded, and the outline is a little off.
        if (over - 0.024).abs() > 2e-3 {
            assert_eq!(is_accepted, over < 0.024, "{over}: {inside}");
        }
    }
    assert!(counts.iter().all(|count| *count > 500), "{counts:?}");
}
