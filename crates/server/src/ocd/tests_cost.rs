//! A source costs what its length does, however it is written: each of these fits the 2 MiB a
//! source may have.
use super::{compile, MAX_BATCH_BYTES};
use std::time::{Duration, Instant};

/// The positions of the errors of `source`, found in time.
fn places(source: &str) -> Vec<(usize, usize)> {
    assert!(source.len() <= MAX_BATCH_BYTES);
    let started = Instant::now();
    let failed = compile(source).expect_err("a mistake");
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
    let errors = failed.issues.errors.iter();
    errors.map(|e| (e.line, e.column)).collect()
}

/// Every level between a line and the one above it was opened: a quarter of a gigabyte for the longest line.
#[test]
fn a_line_may_be_indented_by_a_megabyte() {
    let deep = 500_000;
    let spaces = "  ".repeat(deep);
    let jump = format!("page#p\n{spaces}frame#f 1x1\n{spaces}  rect#a colr=1\n  rect#b gpa=1\n");
    assert_eq!(
        places(&jump),
        [(2, 2 * deep + 1), (3, 2 * deep + 10), (4, 10)]
    );
    // One that cannot be read is told for that alone.
    let unread = format!("page#p\n{spaces}fram#f\n{spaces}  rect#a 1x1\n");
    assert_eq!(places(&unread), [(2, 2 * deep + 1)]);
}

/// Every `x` of a word was tried as the one between the numbers of a size.
#[test]
fn a_word_may_be_a_megabyte_long() {
    let word = format!("{}{}", "1".repeat(900_000), "x".repeat(900_000));
    let unknown = format!("page#p\n  rect#a {word}\n");
    assert_eq!(places(&unknown), [(2, 10)]);
    let after_open_text = format!("page#p\n  text#a \"b\ntext {word}\n");
    assert_eq!(places(&after_open_text), [(2, 10)]);
}

/// Each name of a field path became an object in the one before; dropping them overflowed the
/// stack, which ends the process.
#[test]
fn a_field_path_has_a_deepest_level() {
    let path = ".a".repeat(500_000);
    assert_eq!(places(&format!("@set a layout{path}=1\n")), [(1, 15)]);
    assert!(compile("@set a states.hover.stroke.color=#fff\n").is_ok());
}
