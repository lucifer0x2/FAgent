//! Several mistakes in one source are reported together, and never a consequence of one.
use super::compile;

/// `line:column message` of every error, the primary one first.
fn errors(source: &str) -> Vec<String> {
    let failed = compile(source).expect_err(source);
    let errors = failed.issues.errors.iter();
    errors
        .map(|e| format!("{}:{} {}", e.line, e.column, e.message))
        .collect()
}

/// The positions only.
fn places(source: &str) -> Vec<(usize, usize)> {
    let failed = compile(source).expect_err(source);
    let errors = failed.issues.errors.iter();
    errors.map(|e| (e.line, e.column)).collect()
}

#[test]
fn independent_mistakes_come_together_phase_by_phase() {
    let source = "page#p\n  frame#f 390x844 column\n    txt#t \"Hi\"\n    rect#r fillx44 colr=#fff\n    text#u \"Ölçü\" y=1 \"end\n    rect#s gpa=2\n";
    assert_eq!(
        errors(source),
        [
            "5:23 Unterminated string; close it with \" on the same line",
            "2:19 Unexpected `column`; expected key=value, a flag (row, col, free, wrap, clip), WxH, .style or a final \"text\"",
            "3:5 Unknown node kind `txt`; use page, frame, group, rect, text, image, vector, comp, icon or use",
            "4:12 `fillx44` is no size: WxH takes two numbers; write w=fill h=44",
            "5:12 A quoted text must be the last item on its line",
            "4:20 Unknown key `colr`",
            "6:12 Unknown key `gpa`",
        ]
    );
    let failed = compile(source).unwrap_err();
    let suggested = |line| {
        let error = failed.issues.errors.iter().find(|e| e.line == line);
        error.unwrap().suggestion.clone()
    };
    assert_eq!(suggested(4).as_deref(), Some("w=fill h=44"));
    assert_eq!(suggested(2).as_deref(), Some("col"));
}

#[test]
fn every_wrong_attribute_of_a_line_counts() {
    assert_eq!(
        places("page#p\n  frame#f 10x10 colr=1 gap=8 rowe=2 pading=3\n"),
        [(2, 17), (2, 30), (2, 37)]
    );
    assert_eq!(
        places("@set card stroke.!=1 layout.!=2 gap=\n"),
        [(1, 18), (1, 29), (1, 37)]
    );
    assert_eq!(places("@style s w=1 h=2 size=12\n"), [(1, 10), (1, 14)]);
}

#[test]
fn words_after_one_that_fits_nowhere_are_not_judged() {
    // `gap = 8` and an unquoted text are one mistake each.
    assert_eq!(places("page#p\n  frame#f 10x10 gap = 8 hh=2\n"), [(2, 17)]);
    assert_eq!(places("page#p\n  text#t Sign in now=1\n"), [(2, 10)]);
    // What stands before it still is.
    assert_eq!(
        places("page#p\n  text#t colr=1 Sign in\n"),
        [(2, 17), (2, 10)]
    );
}

#[test]
fn a_value_or_statement_over_several_lines_is_one_mistake() {
    for (source, at) in [
        (
            "page#p\n  text#t \"One\nSome more, frames too\nuse our app, text us\n  and \"the end\"\"\n  rect#r 1x1\n",
            (2, 10),
        ),
        (
            "page#p\n  rect#r props={\n    \"fill\":\"#fff\",\n    \"opacity\":1\n  }\n  rect#s 1x1\n",
            (2, 16),
        ),
        ("page#p\n  frame#f 10x10\n        gap=8 p=4\n    rect#r 1x1\n", (3, 9)),
    ] {
        assert_eq!(places(source), [at], "{source}");
    }
    // A line that was left out may have been a parent.
    let source = "page#p\n  frame#f row p={\n  frame row\n    frame row\n        rect#r 1x1\n";
    assert_eq!(places(source), [(2, 17)]);
    // An empty line is none.
    let source = "page#p\n  text#t \"One\n\n  frame#f 1x1\n      rect#r 1x1\n";
    assert_eq!(places(source), [(2, 10), (5, 7)]);
    // The lines after it count again.
    let source = "page#p\n  text#t \"One\n    two\"\n  rect#r colr=1\n@set t \"x\n  y\"\n@del\n";
    assert_eq!(places(source), [(2, 10), (5, 8), (7, 1), (4, 10)]);
}

#[test]
fn what_a_line_lost_is_not_reported_missing() {
    for (source, at) in [
        ("page#p\n  frame#f w=10 h!=20\n", (2, 16)),
        ("@set card layout.!=1\n", (1, 18)),
        ("@style s colour=1\n", (1, 10)),
        ("@token x foo type=colour\n", (1, 19)),
        ("@note card \"why\n", (1, 12)),
        ("page#p\n  use#a \"input\n", (2, 9)),
        ("@move a \"b\n", (1, 9)),
    ] {
        assert_eq!(places(source), [at], "{source}");
    }
}

#[test]
fn a_wrong_line_does_not_fail_the_lines_under_or_after_it() {
    // An unreadable parent, one with a wrong key, a wrong `@in` and a wrong master.
    for (source, at) in [
        (
            "page#p\n  fram#f 10x10\n    text \"a\"\n      text \"b\"\n  frame#g 10x10\n",
            (2, 3),
        ),
        ("page#p colr=1\n  frame#f 10x10\n", (1, 8)),
        ("@inn card\n  rect#r 1x1\n  rect 1x1\n", (1, 1)),
        ("@in card row\n  rect 1x1\n", (1, 10)),
        (
            "page#p\n  comp#c 10x10\n    txt#ph \"x\"\n  use#a c ph=\"y\"\n",
            (3, 5),
        ),
        (
            "page#p\n  comp#c 10x10\n    text colr=1 \"x\"\n  use#a c ph=\"y\"\n",
            (3, 10),
        ),
        (
            "page#p\n  component#c 10x10\n    text#ph \"x\"\n  use#a c pj=\"y\"\n",
            (2, 3),
        ),
    ] {
        assert_eq!(places(source), [at], "{source}");
    }
    // A line's ID counts even when the line is wrong.
    assert_eq!(
        places("page#p\n  rect#a colr=1\n  rect#a 1x1\n"),
        [(2, 10), (3, 8)]
    );
    // So do its descendants for a `use` of the master they are in.
    assert_eq!(
        places("page#p\n  comp#c 10x10\n    text#ph colr=1\n  use#a c ph=\"y\" pj=\"z\"\n"),
        [(3, 13), (4, 18)]
    );
}

#[test]
fn wrong_nesting_is_one_mistake() {
    // Four spaces per level, tabs, no indentation at all, a jump.
    for source in [
        "page#p\n    frame#f 10x10\n        rect#a 1x1\n        rect#b 1x1\n",
        "page#p\n\tframe#f 10x10\n\t\trect#a 1x1\n",
        "page#p\nframe#f 10x10\nrect#a 1x1\n",
        "page#p\n   frame#f w=10\n     rect#a 1x1\n",
    ] {
        assert_eq!(places(source).len(), 1, "{source}");
    }
    // Lines are still checked on their own, and nothing that needs their place is said.
    let source = "@in x\n   frame#f 10x10\n  rect 1x1\n    rect#a colr=1\npage#p\n  frame#g w=10\n";
    assert_eq!(places(source), [(2, 4), (4, 12)]);
}

#[test]
fn at_most_eight_errors_are_kept_and_the_compiler_stops() {
    let source = |n: usize| format!("page#p\n{}", "  rect colr=1\n".repeat(n));
    let failed = compile(&source(8)).unwrap_err();
    assert_eq!((failed.issues.errors.len(), failed.issues.more), (8, false));
    let failed = compile(&source(400)).unwrap_err();
    assert_eq!((failed.issues.errors.len(), failed.issues.more), (8, true));
}

#[test]
fn lines_without_an_error_still_compile() {
    let failed = compile("page#p\n  frame#f 10x10\n    rect#a colr=1\n    rect#b 2x2\n@del c\n");
    let partial = failed.unwrap_err().partial;
    let ids: Vec<_> = partial
        .operations
        .iter()
        .map(|op| op["id"].clone())
        .collect();
    assert_eq!(ids, ["p", "f", "b", "c"]);
    assert_eq!(partial.positions[2], (4, 5));
}
