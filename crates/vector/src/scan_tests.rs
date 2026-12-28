//! What the parser takes, refuses, and says about it.
use super::*;
use crate::tests::{icons, Random};

fn outline(d: &str) -> BezPath {
    scan(d).unwrap_or_else(|e| panic!("{d}: {e}")).outline
}

fn message(d: &str) -> String {
    scan(d).unwrap_err().to_string()
}

/// How far the points of two paths with the same commands are apart; `None` when they have others.
fn apart(a: &BezPath, b: &BezPath) -> Option<f64> {
    let far = |pairs: &[(Point, Point)]| {
        let far = pairs.iter().map(|(p, q)| (*p - *q).hypot());
        far.fold(0.0, f64::max)
    };
    if a.elements().len() != b.elements().len() {
        return None;
    }
    let pairs = a.elements().iter().zip(b.elements());
    pairs
        .map(|pair| match pair {
            (PathEl::MoveTo(a), PathEl::MoveTo(b)) => Some(far(&[(*a, *b)])),
            (PathEl::LineTo(a), PathEl::LineTo(b)) => Some(far(&[(*a, *b)])),
            (PathEl::QuadTo(a, b), PathEl::QuadTo(c, d)) => Some(far(&[(*a, *c), (*b, *d)])),
            (PathEl::CurveTo(a, b, c), PathEl::CurveTo(d, e, f)) => {
                Some(far(&[(*a, *d), (*b, *e), (*c, *f)]))
            }
            (PathEl::ClosePath, PathEl::ClosePath) => Some(0.0),
            _ => None,
        })
        .try_fold(0.0, |most, far| Some(far?.max(most)))
}

#[test]
fn real_icons_are_read_as_kurbo_reads_them() {
    let icons = icons();
    assert_eq!(icons.len(), 14);
    for (name, parts) in &icons {
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        for (path, d) in scan_node(&parts).unwrap().iter().zip(&parts) {
            let theirs = BezPath::from_svg(d).unwrap();
            // They differ in how an arc ends: here exactly where the text says.
            let far = apart(&path.outline, &theirs).unwrap_or_else(|| panic!("{name}: {d}"));
            assert!(far < 1e-9, "{name}: {far}");
        }
    }
}

/// What `from_svg` takes and drops the rest of, or makes infinite.
#[test]
fn what_kurbo_lets_through_is_refused_with_its_place() {
    assert_eq!(
        message("M0 0L5 5#junk"),
        "Path data is invalid at character 9 ('#'): expected a number or a command (M L H V C S Q T A Z)"
    );
    assert_eq!(
        message("M0 0L5 5,,6 6"),
        "Path data is invalid at character 10 (','): expected a number"
    );
    assert_eq!(message(""), "Path data must start with M or m");
    assert_eq!(
        message("M0 0L1e999 5"),
        "Path data at character 6 leaves the range of ±100000"
    );
}

#[test]
fn other_mistakes_name_what_was_expected() {
    let syntax = |d: &str| match scan(d) {
        Err(PathError::Syntax {
            at,
            found,
            expected,
        }) => (at, found, expected),
        other => panic!("{d}: {other:?}"),
    };
    use Expected::*;
    for (d, at, found, expected) in [
        ("M0", 3, None, Number),
        ("M0 0L", 6, None, Number),
        ("M0 0L5 5,", 10, None, Number),
        ("M0 0L5 5,z", 10, Some('z'), Number),
        ("M,0 0", 2, Some(','), Number),
        ("M0 0L5.", 8, None, Number),
        ("M0 0L5. 5", 8, Some(' '), Number),
        ("M0 0L- 5", 7, Some(' '), Number),
        ("M0 0L1e 5", 8, Some(' '), Number),
        ("M0 0LNaN 5", 6, Some('N'), Number),
        ("M0 0Z5 5", 6, Some('5'), Command),
        ("M0 0B5 5", 5, Some('B'), NumberOrCommand),
        ("M0 0A5 5 0 2 0 5 5", 12, Some('2'), Flag),
        ("M0 0A5 5 0 1", 13, None, Flag),
        // Characters, not bytes.
        ("M0 0 \u{e9}", 6, Some('\u{e9}'), NumberOrCommand),
        ("M0 0L5 5\u{2212}1", 9, Some('\u{2212}'), NumberOrCommand),
    ] {
        assert_eq!(syntax(d), (at, found, expected), "{d}");
    }
    for d in ["L5 5", "5 5", " z", "\u{fe0f}M0 0", ",M0 0"] {
        assert_eq!(scan(d), Err(PathError::Start), "{d}");
    }
    assert_eq!(
        message("M0 0L"),
        "Path data ends too early: expected a number"
    );
    // A control character is shown as an escape, and only one character is.
    let long = format!("M0 0\u{1b}{}", "x".repeat(9000));
    let message = message(&long);
    assert!(message.contains("('\\u{1b}')"), "{message}");
    assert!(message.len() < 120, "{message}");
}

#[test]
fn the_whole_grammar_is_read() {
    // Each line is one path written in two ways.
    for (short, long) in [
        ("M1 2 3 4 5 6", "M1 2L3 4L5 6"),
        ("m1 2 3 4 5 6", "M1 2L4 6L9 12"),
        ("  M\t1,2\n,3 -4z ", "M1 2L3 -4Z"),
        ("M1 1H5V6h-1v-2", "M1 1L5 1L5 6L4 6L4 4"),
        ("M1-2-3.5.5", "M1 -2L-3.5 0.5"),
        ("M+1e1 2E-1L1.5e+1.5", "M10 .2L15 .5"),
        ("M1 1c1 0 2 1 2 2s1 2 2 2", "M1 1C2 1 3 2 3 3C3 4 4 5 5 5"),
        ("M0 0q2 0 2 2t2 2t2 2", "M0 0Q2 0 2 2Q2 4 4 4Q6 4 6 6"),
        // Only a curve of the same kind is mirrored.
        ("M0 0Q2 0 2 2S4 4 6 4", "M0 0Q2 0 2 2C2 2 4 4 6 4"),
        ("M0 0C1 0 2 1 2 2T4 4", "M0 0C1 0 2 1 2 2Q2 2 4 4"),
        (
            "M0 0C1 0 2 1 0 0zS4 4 6 4",
            "M0 0C1 0 2 1 0 0ZM0 0C0 0 4 4 6 4",
        ),
        // Flags need nothing between them.
        ("M1 1a2 2 0 013 3", "M1 1A2 2 0 0 1 4 4"),
        ("M1 1a2 2 0 11.5.5", "M1 1A2 2 0 1 1 1.5 1.5"),
        ("M1 1A-2-2 0 0 1 4 4", "M1 1A2 2 0 0 1 4 4"),
        // After a closed subpath the next one starts at the same point.
        ("M1 1h2v2zl5 5", "M1 1L3 1L3 3ZM1 1L6 6"),
        ("M1 1h2v2zm5 5h1", "M1 1L3 1L3 3ZM6 6L7 6"),
        // No radius, or nowhere to go: a line.
        ("M1 1A0 2 0 0 1 4 4", "M1 1L4 4"),
        ("M1 1A2 2 0 0 1 1 1", "M1 1L1 1"),
        ("M1 1A2 2 0 0 1 1 1.0000000000000002", "M1 1L1 1"),
    ] {
        let far = apart(&outline(short), &outline(long));
        assert!(far.is_some_and(|far| far < 1e-12), "{short}: {far:?}");
    }
    assert_eq!(scan("M1 2 3 4 5 6zm1 1").unwrap().commands, 5);
}

#[test]
fn arcs_end_where_the_text_says() {
    let circle = outline("M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0z");
    let elements = circle.elements();
    assert_eq!(elements[elements.len() - 1], PathEl::ClosePath);
    let PathEl::CurveTo(.., end) = elements[elements.len() - 2] else {
        panic!("{circle:?}");
    };
    assert_eq!(end, Point::new(3.0, 11.0));
}

#[test]
fn limits_hold_for_all_entries_together() {
    let whole = |error| Err(NodeError { part: None, error });
    let half = format!("M0 0{}", "h1".repeat(MAX_PATH_BYTES / 4));
    assert_eq!(scan_node(&[]), whole(PathError::Parts(0)));
    assert_eq!(scan_node(&["M0 0"; 65]), whole(PathError::Parts(65)));
    assert!(scan_node(&["M0 0"; 64]).is_ok());
    let bytes = 2 * half.len();
    assert_eq!(scan_node(&[&half, &half]), whole(PathError::Bytes(bytes)));
    let part = scan_node(&["M0 0", "M0 0L"]).unwrap_err();
    assert_eq!(part.part, Some(1));
    // Two bytes for a command, so the bytes would allow twice as many.
    let most = format!("M0 0{}", "zh1".repeat(MAX_COMMANDS / 2 - 1)) + "z";
    assert_eq!(scan(&most).unwrap().commands, MAX_COMMANDS);
    assert_eq!(scan(&(most.clone() + "z")), Err(PathError::Commands));
    assert_eq!(scan_node(&[&most, "M0 0"]), whole(PathError::Commands));
    assert_eq!(
        PathError::Bytes(20480).to_string(),
        "Path data has 20480 bytes; a vector takes 16384. Simplify it, or import the picture as a PNG"
    );
}

#[test]
fn relative_commands_and_mirrored_points_stay_in_range() {
    let at = |d: &str| match scan(d) {
        Err(PathError::Range { at }) => at,
        other => panic!("{d}: {other:?}"),
    };
    assert_eq!(at("M100001 0"), 2);
    assert_eq!(at("M0 0l60000 0 60000 0"), 14);
    assert_eq!(at("M0 0C0 0-60000 0 60000 0S0 0 0 0"), 26);
    // The arc bulges out, or its radii have to grow until it reaches its end.
    assert_eq!(at("M99999 0A9 9 0 0 1 99999 18"), 10);
    assert_eq!(at("M0 0A100000 .00002 0 0 1 0 90000"), 6);
    assert!(scan("M-100000 0H100000").is_ok());
}

/// Whatever it is given, the parser returns, and only with points that are in range.
#[test]
fn random_text_never_panics_or_leaves_the_range() {
    const WORDS: [&str; 44] = [
        "M", "m", "L", "l", "H", "h", "V", "v", "C", "c", "S", "s", "Q", "q", "T", "t", "A", "a",
        "Z", "z", " ", ",", "-", "+", ".", "0", "1", "5", "24", "1e", "1e5", "-1e-9", "99999",
        "1e-300", "1e999", "\n", "\u{0}", "#", "\u{e9}", "NaN", "inf", "0.1", ".5.5", "e",
    ];
    const VALUES: [&str; 14] = [
        "0", "1", "-1", ".5", "24", "1e-5", "1e-12", "-1e-200", "50000", "-99999", "100000",
        "0.00001", "359", "-7.25",
    ];
    let mut random = Random::new(61);
    let (mut good, mut arcs) = (0, 0);
    for round in 0..100_000 {
        let mut d = String::new();
        if round % 2 == 0 {
            for _ in 0..random.below(24) {
                d.push_str(WORDS[random.below(WORDS.len())]);
            }
        } else {
            // Mostly valid: what a parser finds is where the numbers get odd.
            d.push_str("M0 0");
            for _ in 0..1 + random.below(6) {
                let letter = b"MmLlHhVvCcSsQqTtAaZz"[random.below(20)];
                d.push(char::from(letter));
                let count = match letter.to_ascii_uppercase() {
                    b'Z' => 0,
                    b'H' | b'V' => 1,
                    b'C' => 6,
                    b'S' | b'Q' => 4,
                    b'A' => 7,
                    _ => 2,
                };
                for index in 0..count {
                    let flag = letter.eq_ignore_ascii_case(&b'A') && matches!(index, 3 | 4);
                    let value = if flag {
                        ["0", "1"][random.below(2)]
                    } else {
                        VALUES[random.below(VALUES.len())]
                    };
                    d.push(' ');
                    d.push_str(value);
                }
            }
        }
        match scan(&d) {
            Ok(path) => {
                good += 1;
                arcs += usize::from(d.contains(['a', 'A']));
                let mut points = path.outline.elements().iter().flat_map(points);
                assert!(points.all(near), "{d:?}");
            }
            Err(error) => assert!(error.to_string().len() < 200, "{d:?}"),
        }
    }
    assert!(good > 10_000 && arcs > 2_000, "{good}, {arcs}");
}
