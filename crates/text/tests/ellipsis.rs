//! `maxLines` and `textOverflow` in the shared measurer (Task 50).
mod support;
use fagent_text::{MeasureRequest, Measurement};
use support::*;
use unicode_segmentation::UnicodeSegmentation;

const PROSE: &str = "The quick brown fox jumps over the lazy dog and keeps running far away";

fn clamp(text: &str, width: f32, max_lines: u32, overflow: Option<&str>) -> MeasureRequest {
    let mut r = request(text);
    r.width = Some(width);
    r.max_lines = Some(max_lines);
    r.text_overflow = overflow.map(Into::into);
    r
}

fn texts(m: &Measurement) -> Vec<&str> {
    m.lines.iter().map(|l| l.text.as_str()).collect()
}

#[test]
fn ellipsis_cuts_to_max_lines_and_ends_with_the_marker() {
    let fonts = set();
    let full = fonts.measure(&clamp(PROSE, 120.0, 100, None)).unwrap();
    assert!(full.lines.len() > 2, "fixture must wrap past two lines");
    let m = fonts
        .measure(&clamp(PROSE, 120.0, 2, Some("ellipsis")))
        .unwrap();
    assert_eq!(m.lines.len(), 2);
    assert_eq!(m.height, 48.0);
    assert_eq!(m.lines[0].text, full.lines[0].text);
    assert!(m.lines[1].text.ends_with('\u{2026}'), "{:?}", texts(&m));
    for line in &m.lines {
        assert!(line.width <= 120.0, "{} is {}", line.text, line.width);
    }
    // Clip keeps the untruncated second line.
    let clip = fonts
        .measure(&clamp(PROSE, 120.0, 2, Some("clip")))
        .unwrap();
    assert_eq!(texts(&clip), texts(&full)[..2]);
    assert_eq!(clip.height, 48.0);
    let default = fonts.measure(&clamp(PROSE, 120.0, 2, None)).unwrap();
    assert_eq!(texts(&default), texts(&clip));
}

#[test]
fn text_that_fits_gets_no_marker() {
    let fonts = set();
    let m = fonts
        .measure(&clamp("Short label", 400.0, 2, Some("ellipsis")))
        .unwrap();
    assert_eq!(texts(&m), ["Short label"]);
    assert_eq!(m.height, 24.0);
}

#[test]
fn remeasuring_at_the_reported_width_is_a_fixpoint() {
    let fonts = set();
    for (width, lines) in [(120.0, 2), (75.0, 1), (200.0, 3), (1.0, 2)] {
        let first = fonts
            .measure(&clamp(PROSE, width, lines, Some("ellipsis")))
            .unwrap();
        let again = fonts
            .measure(&clamp(PROSE, first.width, lines, Some("ellipsis")))
            .unwrap();
        assert_eq!(texts(&again), texts(&first), "width {width}");
        assert_eq!(again.width, first.width);
    }
    // A hug box (max-content) cut on a forced break keeps the marker on the last kept line.
    let mut r = clamp("First line\nSecond line\nThird", 0.0, 2, Some("ellipsis"));
    r.width = None;
    let m = fonts.measure(&r).unwrap();
    assert_eq!(texts(&m), ["First line", "Second line\u{2026}"]);
}

#[test]
fn trailing_whitespace_and_clusters_are_never_left_before_or_split_by_the_marker() {
    let fonts = set();
    // A forced break after trailing NBSP: the marker follows the word, not the NBSP.
    let m = fonts
        .measure(&clamp(
            "Hello\u{a0}\u{a0}\nnext",
            400.0,
            1,
            Some("ellipsis"),
        ))
        .unwrap();
    assert_eq!(texts(&m), ["Hello\u{2026}"]);
    // An empty last paragraph becomes the marker alone.
    let m = fonts
        .measure(&clamp("a\n\nb", 400.0, 2, Some("ellipsis")))
        .unwrap();
    assert_eq!(texts(&m), ["a", "\u{2026}"]);
    // Emoji sequences and flags survive whole or not at all.
    let emoji = "👩\u{200d}💻🇺🇳👩\u{200d}💻🇺🇳👩\u{200d}💻🇺🇳 next words here";
    for width in [20.0, 40.0, 60.0, 90.0] {
        let m = fonts
            .measure(&clamp(emoji, width, 1, Some("ellipsis")))
            .unwrap();
        let kept = m.lines[0].text.trim_end_matches('\u{2026}');
        assert!(emoji.starts_with(kept), "{kept:?}");
        assert!(
            emoji
                .graphemes(true)
                .scan(0, |end, g| {
                    *end += g.len();
                    Some(*end)
                })
                .chain([0])
                .any(|end| end == kept.len()),
            "split cluster at width {width}: {kept:?}"
        );
    }
}

#[test]
fn a_box_too_narrow_for_any_text_keeps_the_marker_alone() {
    let fonts = set();
    let m = fonts
        .measure(&clamp(PROSE, 1.0, 1, Some("ellipsis")))
        .unwrap();
    assert_eq!(texts(&m), ["\u{2026}"]);
    // A long glued word costs logarithmic, not linear, shaping calls.
    let glued = "x\u{a0}".repeat(4000);
    let m = fonts
        .measure(&clamp(&format!("{glued} tail"), 50.0, 1, Some("ellipsis")))
        .unwrap();
    assert!(m.lines[0].text.ends_with('\u{2026}'));
    assert!(m.lines[0].width <= 50.0);
}

#[test]
fn nowrap_counts_forced_lines_and_never_truncates_horizontally() {
    let fonts = set();
    let mut r = clamp(
        &format!("{PROSE}\nsecond\nthird"),
        50.0,
        2,
        Some("ellipsis"),
    );
    r.width = None;
    let m = fonts.measure(&r).unwrap();
    assert_eq!(texts(&m), [PROSE, "second\u{2026}"]);
}

#[test]
fn transformed_text_is_cut_and_the_marker_is_not_transformed() {
    let fonts = set();
    let mut r = clamp("one two three four five six", 60.0, 1, Some("ellipsis"));
    r.text_transform = Some("uppercase".into());
    let m = fonts.measure(&r).unwrap();
    assert!(m.lines[0].text.starts_with("ONE"));
    assert!(m.lines[0].text.ends_with('\u{2026}'));
}

#[test]
fn invalid_limits_are_rejected_and_absent_fields_are_not_serialized() {
    let fonts = set();
    assert!(fonts.measure(&clamp(PROSE, 100.0, 0, None)).is_err());
    assert!(fonts
        .measure(&clamp(PROSE, 100.0, 1, Some("fade")))
        .is_err());
    let json = serde_json::to_string(&request("x")).unwrap();
    assert!(!json.contains("maxLines") && !json.contains("textOverflow"));
    let json = serde_json::to_value(clamp("x", 1.0, 2, Some("ellipsis"))).unwrap();
    assert_eq!(json["maxLines"], 2);
    assert_eq!(json["textOverflow"], "ellipsis");
}
