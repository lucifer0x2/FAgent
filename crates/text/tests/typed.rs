//! Fonts with features and axes: runs, measurements and outlines, and what a face does not have.
#[path = "support/outlines.rs"]
mod outlines;
#[path = "../../../fixtures/fonts/patched.rs"]
mod patched;
mod support;
use fagent_text::{Font, FontSet, InkBand, MeasureRequest, Tags};
use support::*;

fn tags<T: Copy>(all: &[(&str, T)]) -> Tags<T> {
    all.iter().map(|(tag, v)| ((*tag).into(), *v)).collect()
}

fn typed(font: &Font, features: &[(&str, u16)], axes: &[(&str, f32)]) -> Font {
    font.typed(&tags(features), &tags(axes))
}

fn face(bytes: &[u8]) -> Font {
    let font = Font::from_bytes(bytes, &hash(bytes)).unwrap();
    font.with_face("Test", 400, "normal").unwrap()
}

fn width(font: &Font, text: &str) -> f64 {
    font.positioned_run(text, 100.0, 0.0).unwrap().advance
}

fn glyphs(font: &Font, text: &str, spacing: f32) -> Vec<u32> {
    let run = font.positioned_run(text, 16.0, spacing).unwrap();
    run.glyphs.iter().map(|glyph| glyph.id.to_u32()).collect()
}

/// One face under the ID `f`, and a request for it.
fn measured(bytes: &[u8], text: &str) -> (FontSet, MeasureRequest) {
    let mut fonts = FontSet::new();
    fonts.insert("f", face(bytes)).unwrap();
    let request = MeasureRequest {
        font_id: "f".into(),
        font_hash: hash(bytes),
        family: "Test".into(),
        ..request(text)
    };
    (fonts, request)
}

#[test]
fn tabular_digits_are_all_as_wide() {
    let bytes = patched::proportional_digits();
    let plain = face(&bytes);
    assert!(width(&plain, "1") < width(&plain, "8") - 10.0);
    let equal = typed(&plain, &[("tnum", 1)], &[]);
    for digit in "0123456789".chars() {
        assert_eq!(
            width(&equal, &digit.to_string()),
            width(&equal, "0"),
            "{digit}"
        );
    }

    let (fonts, mut wanted) = measured(&bytes, "1,117.11");
    let narrow = fonts.measure(&wanted).unwrap();
    assert!(
        !narrow.typed,
        "a request without settings gets the answer of before"
    );
    wanted.font_features = tags(&[("tnum", 1)]);
    let ones = fonts.measure(&wanted).unwrap();
    wanted.text = "8,880.88".into();
    let eights = fonts.measure(&wanted).unwrap();
    assert_eq!(ones.width, eights.width);
    assert!(ones.width > narrow.width && ones.typed);
}

#[test]
fn a_feature_changes_glyphs_and_plans_are_not_mixed_up() {
    let plain = font();
    let without = glyphs(&plain, "office", 0.0);
    let split = typed(&plain, &[("liga", 0)], &[]);
    assert_eq!(without.len(), 4, "ffi is one glyph");
    assert_eq!(glyphs(&split, "office", 0.0).len(), 6);
    let small = typed(&plain, &[("smcp", 1)], &[]);
    assert_ne!(glyphs(&small, "office", 0.0), without);
    // The plans are shared, in any order.
    for _ in 0..2 {
        assert_eq!(glyphs(&plain, "office", 0.0), without);
        assert_eq!(glyphs(&split, "office", 0.0).len(), 6);
    }
    assert_eq!(
        glyphs(&small.typed(&Tags::new(), &Tags::new()), "office", 0.0),
        without
    );
}

#[test]
fn an_authored_ligature_survives_letter_spacing() {
    let plain = font();
    assert_eq!(glyphs(&plain, "office", 1.0).len(), 6);
    let joined = typed(&plain, &[("liga", 1)], &[]);
    assert_eq!(glyphs(&joined, "office", 1.0).len(), 4);
    // The ligature is spaced as one, as in Chromium.
    let tracked = |spacing| {
        joined
            .positioned_run("office", 16.0, spacing)
            .unwrap()
            .advance
    };
    assert!((tracked(1.0) - tracked(0.0) - 4.0).abs() < 1e-3);
    let other = typed(&plain, &[("tnum", 1)], &[]);
    assert_eq!(glyphs(&other, "office", 1.0).len(), 6);
}

/// What a script joins without being asked is spaced as in a text without features.
#[test]
fn a_feature_leaves_the_space_of_other_letters_alone() {
    let plain = font();
    let long = |font: &Font, text: &str| font.positioned_run(text, 20.0, 4.0).unwrap().advance;
    // Four letters with their marks, of which two are one cluster.
    for text in ["\u{1019}\u{103c}\u{1014}\u{103a}\u{1019}\u{102c}", "office"] {
        for feature in ["zzzz", "tnum"] {
            let set = typed(&plain, &[(feature, 1)], &[]);
            assert_eq!(long(&set, text), long(&plain, text), "{text} {feature}");
        }
    }
    let joined = typed(&plain, &[("liga", 1)], &[]);
    let both = "\u{1019}\u{103c}\u{1014}\u{103a}\u{1019}\u{102c} office";
    let apart = joined.positioned_run(both, 20.0, 0.0).unwrap().advance;
    let spaces =
        (long(&plain, both) - plain.positioned_run(both, 20.0, 0.0).unwrap().advance) / 4.0;
    // Two less, for the ligature.
    assert!((long(&joined, both) - apart - 4.0 * (spaces.round() - 2.0)).abs() < 1e-3);
}

/// Why `MAX_FEATURE_VALUE` is 255.
#[test]
fn the_shaper_keeps_eight_bits_of_a_value() {
    let plain = font();
    let with = |value| glyphs(&typed(&plain, &[("smcp", value)], &[]), "office", 0.0);
    assert_ne!(with(1), with(0));
    assert_eq!(with(256), with(0));
    assert_eq!(with(257), with(1));
}

#[test]
fn every_axis_changes_widths_and_outlines() {
    let bytes = patched::graded();
    let plain = face(&bytes);
    let mut seen = vec![(
        width(&plain, "Agency"),
        outlines::outlines(&plain, 32.0, "Ag"),
    )];
    for axes in [
        &[("wdth", 62.5)][..],
        &[("wdth", 85.0)],
        &[("GRAD", 900.0)],
        &[("GRAD", 900.0), ("wdth", 62.5)],
    ] {
        let set = typed(&plain, &[], axes);
        let new = (width(&set, "Agency"), outlines::outlines(&set, 32.0, "Ag"));
        for old in &seen {
            assert_ne!(old.0, new.0, "{axes:?}");
            assert_ne!(old.1, new.1, "{axes:?}");
        }
        seen.push(new);
    }
    // An axis stops at its end.
    let narrow = typed(&plain, &[], &[("wdth", 62.5)]);
    let beyond = typed(&plain, &[], &[("wdth", 1.0)]);
    assert_eq!(width(&beyond, "Agency"), width(&narrow, "Agency"));
}

#[test]
fn an_axis_keeps_the_weight_of_the_face() {
    let bold = font().with_face("Noto", 900, "normal").unwrap();
    let narrow = typed(&bold, &[], &[("wdth", 62.5)]);
    let light = typed(&font(), &[], &[("wdth", 62.5)]);
    assert!(width(&light, "Agency") < width(&narrow, "Agency"));
    assert!(width(&narrow, "Agency") < width(&bold, "Agency"));
}

#[test]
fn what_a_face_does_not_have_changes_nothing_and_is_said() {
    let (fonts, mut wanted) = measured(BYTES, "Agency 12");
    let plain = fonts.measure(&wanted).unwrap();
    wanted.font_features = tags(&[("ss19", 1), ("tnum", 1), ("ss20", 0)]);
    wanted.font_variations = tags(&[("GRAD", 50.0), ("wdth", 100.0)]);
    let odd = fonts.measure(&wanted).unwrap();
    assert_eq!(odd.width, plain.width);
    assert_eq!(
        (odd.missing_features, odd.missing_axes),
        (vec!["ss19".into()], vec!["GRAD".into()])
    );
    // `kern` is in the other table.
    assert!(font().lacks_features(&tags(&[("kern", 1)])).is_empty());
}

#[test]
fn an_underline_finds_the_ink_in_its_way() {
    let (fonts, mut wanted) = measured(BYTES, "nag is up");
    wanted.font_size = 40.0;
    let band = InkBand {
        top: 2.5,
        bottom: 5.5,
        reach: 4.0,
    };
    assert!(fonts.measure(&wanted).unwrap().lines[0].gaps.is_empty());
    wanted.ink_band = Some(band);
    let line = fonts.measure(&wanted).unwrap().lines.remove(0);
    let [g, p] = line.gaps[..] else {
        panic!("the g and the p: {:?}", line.gaps);
    };
    let before = |text: &str| {
        let run = font().positioned_run(text, 40.0, 0.0).unwrap();
        run.advance as f32
    };
    // The bowl of the g, and the stem of the p.
    assert!(
        before("na") - 4.0 <= g[0] && g[1] <= before("nag") + 4.0,
        "{g:?}"
    );
    assert!(g[1] - g[0] > 20.0);
    assert!(
        before("nag is u") <= p[0] + 4.0 && p[1] <= line.width,
        "{p:?}"
    );
    assert!(
        (11.0..14.0).contains(&(p[1] - p[0])),
        "a stem of 4 px: {p:?}"
    );

    // Lower than any letter, and between the baseline and the x-height.
    let gaps = |top, bottom| {
        let mut wanted = wanted.clone();
        wanted.ink_band = Some(InkBand {
            top,
            bottom,
            reach: 0.0,
        });
        fonts.measure(&wanted).unwrap().lines.remove(0).gaps
    };
    assert!(gaps(30.0, 34.0).is_empty());
    assert_eq!(gaps(-10.0, -8.0).len(), 7, "every letter");
    // A line of one pixel has a band without height.
    assert_eq!(gaps(4.0, 4.0).len(), 2);
}
