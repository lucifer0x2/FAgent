//! The limits, how quickly they refuse, and markup that nobody meant to write.
use super::*;
use crate::vector::markup::read;
use crate::vector::markup::tests::{icon, FILES};
use crate::vector::Drawing;
use fagent_vector::{scan, ViewBox};
use std::time::{Duration, Instant};

/// The shortest of a few runs: other builds may run at the same time.
fn refusal(markup: &str) -> String {
    let mut times = Vec::new();
    let mut error = String::new();
    for _ in 0..5 {
        let start = Instant::now();
        error = read(markup).unwrap_err();
        times.push(start.elapsed());
    }
    let time = times.into_iter().min().unwrap();
    assert!(time < Duration::from_millis(50), "{time:?}: {error}");
    error
}

#[test]
fn limits_are_exact_and_refuse_quickly() {
    let path = "<path d='M1 1h2v2'/>";
    // The <svg> is the first element and the first level.
    let elements = |count: usize| icon(&vec![path; count - 1].join("\n"));
    assert_eq!(read(&elements(1024)).unwrap().shapes.len(), 1023);
    assert_eq!(
        refusal(&elements(1025)),
        "<path> on line 1025 is one too many: a vector takes 1024 elements. Simplify it, or \
         import the picture as a PNG"
    );
    let levels = |count: usize| {
        let groups = count - 2;
        icon(&format!(
            "{}{path}{}",
            "<g>\n".repeat(groups),
            "</g>".repeat(groups)
        ))
    };
    assert_eq!(read(&levels(32)).unwrap().shapes.len(), 1);
    assert_eq!(
        refusal(&levels(33)),
        "<path> on line 33 is too deep: a vector takes 32 levels. Simplify it, or import the \
         picture as a PNG"
    );
    let bytes = |count: usize| {
        let icon = icon(path);
        format!("{icon}{}", " ".repeat(count - icon.len()))
    };
    assert_eq!(read(&bytes(65_536)).unwrap().shapes.len(), 1);
    assert_eq!(
        refusal(&bytes(65 * 1024)),
        "The SVG has 66560 bytes; a vector takes 65536. Simplify it, or import the picture as a \
         PNG"
    );
    let attributes = |count: usize| {
        let all: String = (0..count - 1).map(|i| format!(" a{i}=''")).collect();
        icon(&format!("<path d='M1 1h2v2'{all}/>"))
    };
    assert_eq!(read(&attributes(64)).unwrap().shapes.len(), 1);
    assert_eq!(
        refusal(&attributes(65)),
        "<path> on line 2 has more than 64 attributes. Simplify it, or import the picture as a PNG"
    );
    let prefixes = |count: usize| {
        let one = |i| format!("<g xmlns:a{i}='{i}'/>\n");
        icon(&((0..count).map(one).collect::<String>() + path))
    };
    assert_eq!(read(&prefixes(32)).unwrap().shapes.len(), 1);
    assert_eq!(
        refusal(&prefixes(33)),
        "<g> on line 34 declares more than 32 namespaces. Simplify it, or import the picture as a \
         PNG"
    );
}

const DOCTYPE: &str = "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"\n  \
                       'http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd' >";

#[test]
fn a_doctype_that_only_names_svg_is_left_out() {
    let path = "<path d='M1 1h2v2'/>";
    for doctype in [
        DOCTYPE,
        "<!DOCTYPE svg>",
        "<!DOCTYPE\n\tsvg \r\n>",
        "<!DOCTYPE svg SYSTEM 'a.dtd'>",
        // In quotes everything is text.
        "<!DOCTYPE svg SYSTEM \"> [<!ENTITY a 'b'>]> <svg> é <!--\">",
    ] {
        for (before, after) in [
            ("", ""),
            (
                "\u{feff}<?xml version='1.0'?>\n<!-- <!DOCTYPE html> -->\n",
                "\n<!-- a --><?a?>",
            ),
        ] {
            let markup = format!("{before}{doctype}{after}{}", icon(path));
            let drawing = read(&markup).unwrap_or_else(|error| panic!("{error}: {markup}"));
            assert_eq!(drawing.shapes.len(), 1);
            // Lines count as in the file, with every break.
            let lines = markup.lines().count() - 1;
            let error = read(&markup.replace(path, "<use/>")).unwrap_err();
            assert!(
                error.starts_with(&format!("<use> on line {lines} ")),
                "{error}: {markup}"
            );
            let error = read(&markup.replace(path, "&a;")).unwrap_err();
            assert!(
                error.contains(&format!("\"a\" on line {lines} ")),
                "{error}: {markup}"
            );
        }
    }
}

#[test]
fn other_doctypes_are_refused() {
    let whole = icon("<path d='M1 1h2v2'/>");
    for markup in [
        format!("\n<!DOCTYPE svg [<!ENTITY a 'b'>]>{}", icon("&a;")),
        format!("\n<!DOCTYPE svg []>{whole}"),
        format!("<?xml version='1.0'?>\n<!DOCTYPE svg PUBLIC 'a' 'b' [<!ENTITY a 'b'>]>{whole}"),
        format!("\n<!DOCTYPE html>{whole}"),
        format!("\n<!doctype svg>{whole}"),
        format!("\n<!DOCTYPE svgs>{whole}"),
        format!("\n<!DOCTYPE svg:svg>{whole}"),
        format!("\n<!DOCTYPEsvg>{whole}"),
        format!("\n<!DOCTYPE>{whole}"),
        // As XML has them, and nothing behind them.
        format!("\n<!DOCTYPE svg PUBLIC 'a'>{whole}"),
        format!("\n<!DOCTYPE svg PUBLIC 'a''b'>{whole}"),
        format!("\n<!DOCTYPE svg SYSTEM 'a' 'b'>{whole}"),
        format!("\n<!DOCTYPE svg SYSTEM a>{whole}"),
        format!("\n<!DOCTYPE svg public 'a' 'b'>{whole}"),
        format!("\n<!DOCTYPE svg é>{whole}"),
        // A second one, and those that come too late.
        format!("<!DOCTYPE svg>\n<!DOCTYPE svg>{whole}"),
        "<svg viewBox='0 0 9 9'>\n<!DOCTYPE svg><path d='M1 1h2v2'/></svg>".to_owned(),
        "<svg/>\n<!DOCTYPE svg>".to_owned(),
        // Without an end.
        "\n<!DOCTYPE svg".to_owned(),
        "\n<!DOCTYPE svg SYSTEM '".to_owned(),
        format!("\n<!DOCTYPE svg SYSTEM 'a>{}", whole.replace('\'', "")),
    ] {
        assert_eq!(
            refusal(&markup),
            "<!DOCTYPE> on line 2 is not supported: a vector takes one <!DOCTYPE svg> before the \
             <svg>, without declarations of its own; remove it",
            "{markup}"
        );
    }
    // The parser sees a space and is as strict around it as without one.
    for (markup, error) in [
        (
            "<!DOCTYPE svg><?xml version='1.0'?><svg/>",
            "unexpected XML declaration at 1:15",
        ),
        ("a<!DOCTYPE svg><svg/>", "unknown token at 1:1"),
        ("<!DOCTYPE svg>", "the document does not have a root node"),
    ] {
        assert_eq!(
            refusal(markup),
            format!("The SVG is not valid XML: {error}")
        );
    }
}

#[test]
fn nesting_does_not_overflow_the_stack() {
    // The parser alone fills 2 MiB with 1,000 levels; this is an eighth of that.
    let run = || {
        for levels in [9_000, 21_000] {
            let open = "<g>".repeat(levels);
            for markup in [
                open.clone(),
                icon(&open[..open.len() / 3]),
                format!("<!-- > --><?a > ?><g a='>/>' b=\"'/>\"><![CDATA[</g>]]>{open}")
                    .chars()
                    .take(MAX_SVG_BYTES)
                    .collect(),
                format!("<g a='/'>{}", "<g a='/' >".repeat(levels.min(6_000))),
                format!("{DOCTYPE}{}", &open[..open.len() / 2]),
                format!("<!DOCTYPE svg SYSTEM '</g>'>{}", &open[..open.len() / 2]),
            ] {
                let error = refusal(&markup);
                assert!(
                    error.contains("is too deep: a vector takes 32 levels"),
                    "{error}"
                );
            }
        }
        // Attributes that the parser would compare with each other, and a tag without an end.
        for end in ["/>", ""] {
            for one in ["a", "xmlns:a"] {
                let all: String = (0..4_000).map(|i| format!(" {one}{i}=''")).collect();
                let error = refusal(&format!("<svg{all}{end}"));
                assert!(error.contains("has more than 64 attributes"), "{error}");
            }
        }
    };
    let thread = std::thread::Builder::new().stack_size(256 * 1024);
    thread.spawn(run).unwrap().join().unwrap();
}

#[test]
fn the_worst_that_is_allowed_is_quick_as_well() {
    let many: String = (0..5_000).map(|i| format!("a{i}:b;")).collect();
    let nested = format!(
        "{}<path d='M1 1h2v2'/>{}",
        "<g transform='scale(1)'>".repeat(30),
        "</g>".repeat(30)
    );
    // Two shapes in a faded group, whose subpaths are all looked at in pairs.
    let lines = |x: usize| -> String { (0..900).map(|y| format!("M{x} {y}h1")).collect() };
    let faded = format!(
        "<path d='M1 1h2v2'/><g opacity='.5' fill='none' stroke='#110000' stroke-width='.1'>\
         <path d='{}'/><path d='{}'/></g>",
        lines(1),
        lines(4)
    );
    let arcs = "a1 1 0 111 1".repeat(1_300);
    let clip = |inside: &str| format!("<clipPath id='a'>{inside}</clipPath>");
    let whole = clip("<rect width='24' height='24'/>");
    let used = "<path clip-path='url(#a)' d='M9 9h1v1z'/>";
    let turned = "<g clip-path='url(#a)' transform='rotate(.001)'>".repeat(29);
    let around = |shapes: &str| format!("{whole}{turned}{shapes}{}", "</g>".repeat(29));
    // Definitions of their own, each below the same long style.
    let own: String = (0..330)
        .map(|i| {
            let clip = whole.replace("'a'", &format!("'{i}'"));
            clip + &used.replace("#a", &format!("#{i}"))
        })
        .collect();
    for inside in [
        around(&"<path d='M9 9h1v1z'/>".repeat(900)),
        around(&format!(
            "<path stroke='#110000' stroke-width='.1' d='M.1 12{}'/>",
            "t0 .001".repeat(2_000)
        )),
        clip(&format!("<path d='M0 0{}'/>", "h1".repeat(4_000))) + &used.repeat(900),
        clip(&"<rect width='24' height='24'/>".repeat(900)) + &used.repeat(100),
        format!("<g style='{}'>{own}</g>", "a:b;".repeat(6_000)),
        format!(
            "<a:b xmlns:a='c'>{}</a:b>{used}",
            "<a:b d='e'/>".repeat(1_000)
        ),
        format!("<path d='M1 1h2v2' style='{many}'/>"),
        format!(
            "<path d='M1 1{arcs}' transform='rotate(3)' stroke='#110000' stroke-miterlimit='9'/>"
        ),
        nested,
        faded,
        format!("{}<path d='M1 1h2v2'/>", "x<![CDATA[y]]>".repeat(4_000)),
        format!(
            "<path transform='{}' d='M1 1h2v2'/>",
            "scale(1)".repeat(7_000)
        ),
        "<g fill='none' stroke='none' opacity='1' x='1' y='2' z='3'/>".repeat(1_000)
            + "<path d='M1 1h2v2'/>",
    ] {
        let markup = icon(&inside);
        assert!(markup.len() <= MAX_SVG_BYTES, "{}", markup.len());
        let times = (0..5).map(|_| {
            let start = Instant::now();
            // Too much path data is an answer as well.
            let _ = read(&markup);
            start.elapsed()
        });
        let time = times.min().unwrap();
        assert!(
            time < Duration::from_millis(100),
            "{time:?}: {}",
            &inside[..60]
        );
    }
}

/// What every drawing keeps, whatever it was read from.
fn check_drawing(drawing: &Drawing) {
    assert!(!drawing.shapes.is_empty());
    assert!(drawing.opacity > 0.0 && drawing.opacity <= 1.0);
    assert!(ViewBox::new(&drawing.view_box).is_some());
    for shape in &drawing.shapes {
        assert!(shape.d.starts_with('M'), "{}", shape.d);
        scan(&shape.d).unwrap_or_else(|error| panic!("{error}: {}", shape.d));
        assert!(shape.fill.is_some() || shape.stroke.is_some());
        assert!(shape.opacity > 0.0 && shape.opacity <= 1.0);
        for ink in shape.fill.iter().chain(shape.stroke.iter().map(|s| &s.ink)) {
            assert!(ink.opacity > 0.0 && ink.opacity <= 1.0);
        }
        if let Some(stroke) = &shape.stroke {
            let lengths = stroke.dash.iter().flatten().chain([&stroke.width]);
            assert!(
                lengths.clone().all(|v| *v > 0.0 && v.is_finite()),
                "{stroke:?}"
            );
        }
    }
}

const RICH: &str = r##"<?xml version="1.0"?><!-- é --><!DOCTYPE svg PUBLIC "a>" 'é
  <b>'><svg xmlns="http://www.w3.org/2000/svg" xmlns:x="urn:x" width="24px" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" opacity="90%">
  <title>Rich &amp; full &#x20ac;</title><defs><x:a b="c"><d/></x:a><clipPath id="c"><rect
  x="-20" y="-20" width="70" height="7e1" transform="rotate(5)"/></clipPath></defs><x:e>f</x:e><g
  clip-path="url(#c)" transform="translate(1 -2) rotate(30, 12 12)"><rect x="3" y="3" width="18" height="18" rx="2" stroke-width="2" opacity=".5"/><circle cx="8"
  cy="8" r="1.5" fill="#110000" stroke-dasharray="1 2"/></g><ellipse cx="9" rx="4" ry="2"/><line
  x1="1" x2="9" stroke-linecap="round"/><polygon points="1,2 3,4 5-6"/><path x:y="z"
  style="fill:#002200;stroke:none;fill-rule:evenodd" transform="matrix(1 .5 -.5 1 0 0)"
  d="m1 1 2 2a2 3 20 01.5.5s1 1 2 1q1 1 2 2t1 1Hz9V3zc1 1 2 2 3 3"/><![CDATA[ <g> ]]></svg>"##;

#[test]
fn cut_off_markup_is_refused_and_never_panics() {
    // The odd command is there for what follows; as it stands the path is wrong.
    let rich = RICH.replace("Hz9", "H9");
    check_drawing(&read(&rich).unwrap());
    let files = FILES.iter().map(|(markup, _)| *markup);
    for markup in files.chain([rich.as_str()]) {
        let whole = markup.trim_end();
        for (at, _) in whole.char_indices() {
            assert!(read(&whole[..at]).is_err(), "{at} of {whole}");
        }
    }
}

#[test]
fn random_changes_never_panic() {
    const PIECES: [&str; 56] = [
        "<",
        ">",
        "/>",
        "</g>",
        "<g>",
        "\"",
        "'",
        "=",
        "&",
        ";",
        "&lt;",
        "&#0;",
        "<!--",
        "-->",
        "<![CDATA[",
        "]]>",
        "<?",
        "?>",
        "<!DOCTYPE",
        " ",
        "\n",
        "é",
        "\u{202e}",
        "\0",
        "-",
        ".",
        "e",
        "e9",
        "1e999",
        "-1e300",
        "0",
        "99999",
        "%",
        "px",
        "(",
        ")",
        ",",
        "M",
        "z",
        "a",
        "nan",
        "inf",
        " fill=\"none\"",
        " d=\"M0 0\"",
        " transform=\"scale(0)\"",
        " style=\"opacity:0\"",
        "<path d=\"M1 1h9v9\"/>",
        "xmlns:a=\"\"",
        "<!DOCTYPE svg>",
        "<x:a>",
        "</x:a>",
        "<style/>",
        "<clipPath id=\"c\">",
        "</clipPath>",
        " clip-path=\"url(#c)\"",
        " style=\"clip-path:url('#c')\"",
    ];
    // xorshift with a fixed seed: every run is the same.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let rich = RICH.replace("Hz9", "H9");
    let (mut read_well, mut refused) = (0, 0);
    for round in 0..40_000 {
        let source = if round % 2 == 0 {
            &rich
        } else {
            FILES[random(FILES.len())].0
        };
        let mut markup = source.to_owned();
        for _ in 0..=random(2) {
            let place = |markup: &str, at: usize| {
                let mut at = at;
                while !markup.is_char_boundary(at) {
                    at -= 1;
                }
                at
            };
            let from = place(&markup, random(markup.len() + 1));
            let to = place(&markup, (from + random(12)).min(markup.len())).max(from);
            let piece = PIECES[random(PIECES.len())];
            markup.replace_range(from..to, if random(4) == 0 { "" } else { piece });
        }
        match read(&markup) {
            Ok(drawing) => {
                check_drawing(&drawing);
                read_well += 1;
            }
            Err(error) => {
                assert!(error.len() < 400, "{error}");
                refused += 1;
            }
        }
    }
    // Both ways are taken, or the changes are too large or too small to find anything.
    assert!(
        read_well > 2_000 && refused > 2_000,
        "{read_well} read, {refused} refused"
    );
}
