//! What becomes of the `svg` values of a batch, by themselves.
use super::*;
use std::cell::{Cell, RefCell};

const SOLID: &str = "<svg viewBox='0 0 24 24'><path d='M3 3h9v9z'/></svg>";

/// `shape` in an icon.
fn drawn(shape: &str) -> String {
    format!("<svg viewBox='0 0 24 24'>{shape}</svg>")
}

fn icon(id: &str, svg: impl Into<Value>) -> Value {
    json!({"op":"create_node","id":id,"kind":"vector","parentId":"f","props":{"svg":svg.into()}})
}

fn no_files(name: &str) -> Result<String> {
    panic!("{name} was read");
}

fn told(error: &StorageError) -> (&str, Option<&str>, Option<usize>, &str) {
    let node = error.node.as_ref().and_then(|node| node.node_id.as_deref());
    assert_eq!(error.field.as_deref(), Some("props.svg"), "{error}");
    (&error.code, node, error.op_index, &error.message)
}

#[test]
fn markup_and_files_become_props_and_nothing_else_changes() {
    let mut operations = vec![
        json!({"op":"delete_subtree","id":"old"}),
        icon("a", format!("\n  {SOLID}")),
        icon("b", "sub/b.svg"),
        icon("c", "sub/b.svg"),
        json!({"op":"update_node","id":"f","props":{"width":10}}),
        icon("d", "d.svg"),
    ];
    operations[1]["props"]["width"] = json!(16);
    let reads = RefCell::new(Vec::new());
    let read = |name: &str| {
        reads.borrow_mut().push(name.to_owned());
        Ok(drawn(&format!("<path d='M1 1h{}v9z'/>", name.len())))
    };
    assert!(any(&operations));
    let taken = take(&mut operations, read);
    assert!(taken.errors.is_empty());
    let made = |id: &str, props: Value| json!({"op":"create_node","id":id,"kind":"vector","parentId":"f","props":props});
    assert_eq!(
        operations,
        [
            json!({"op":"delete_subtree","id":"old"}),
            made("a", json!({"width":16,"path":"M3 3h9v9z","fill":"#182230"})),
            made("b", json!({"path":"M1 1h9v9z","fill":"#182230"})),
            made("c", json!({"path":"M1 1h9v9z","fill":"#182230"})),
            json!({"op":"update_node","id":"f","props":{"width":10}}),
            made("d", json!({"path":"M1 1h5v9z","fill":"#182230"})),
        ]
    );
    assert_eq!(reads.into_inner(), ["sub/b.svg", "d.svg"]);
    assert!(!any(&operations));
    // An XML declaration may come first only, which it does without the space around the markup.
    let declared = format!("\n  <?xml version='1.0'?>\n{SOLID}");
    let mut operations = [icon("a", declared)];
    assert!(take(&mut operations, no_files).errors.is_empty());
    assert_eq!(operations[0]["props"]["path"], "M3 3h9v9z");
}

#[test]
fn each_wrong_value_names_its_node_and_none_is_left() {
    let mut operations = vec![
        icon("number", 24),
        icon("none", Value::Null),
        icon("use", drawn("\n<use/>")),
        json!({"op":"create_node","id":"box","kind":"frame","parentId":"f","props":{"svg":"a.svg"}}),
        json!({"op":"update_node","id":"old","props":{"svg":"a.svg","width":8}}),
        json!({"op":"update_node","id":"old","merge":true,"props":{"svg":null}}),
        icon("gone", "a.svg"),
        icon("gone-too", "a.svg"),
    ];
    let reads = Cell::new(0);
    let read = |_: &str| {
        reads.set(reads.get() + 1);
        Err(StorageError::new("FILE_NOT_FOUND", "gone"))
    };
    let taken = take(&mut operations, read);
    let value = "svg takes SVG markup, or the name of a file in the project's inbox";
    let update = "svg only creates a vector: set path (and viewBox) to change what it draws, or delete the node and create it again";
    let element = "<use> on line 2 is not supported: a vector takes shapes with solid colors. Import a PNG instead";
    let invalid = "VALIDATION_FAILED";
    let expected = [
        (invalid, Some("number"), Some(0), value),
        (invalid, Some("none"), Some(1), value),
        (invalid, Some("use"), Some(2), element),
        (invalid, Some("box"), Some(3), "Only a vector takes svg"),
        (invalid, Some("old"), Some(4), update),
        (invalid, Some("old"), Some(5), update),
        ("FILE_NOT_FOUND", Some("gone"), Some(6), "gone"),
        ("FILE_NOT_FOUND", Some("gone-too"), Some(7), "gone"),
    ];
    assert_eq!(taken.errors.iter().map(told).collect::<Vec<_>>(), expected);
    assert_eq!(reads.get(), 1);
    assert!(!any(&operations));
    // The vectors draw nothing, so that a preview finds what else is wrong.
    assert_eq!(operations[0]["props"], json!({"path":"M0 0"}));
    assert_eq!(operations[3]["props"], json!({}));
    assert_eq!(operations[4]["props"], json!({"width":8}));
    let first = taken.checked().err().unwrap();
    assert_eq!(told(&first), expected[0]);
    assert_eq!(first.node.unwrap().others.len(), expected.len() - 1);
}

#[test]
fn the_work_for_one_batch_is_bounded() {
    // As many uses of the largest file as fit convert, and none after the one that does not.
    let fit = MAX_MARKUP / fagent_storage::MAX_SVG_BYTES;
    let file = SOLID.to_owned() + &" ".repeat(fagent_storage::MAX_SVG_BYTES - SOLID.len());
    let mut operations: Vec<Value> = (0..500).map(|i| icon(&format!("i{i}"), "a.svg")).collect();
    operations[499] = icon("i499", "<svg>");
    let taken = take(&mut operations, |_| Ok(file.clone()));
    let errors: Vec<_> = taken.errors.iter().map(told).collect();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        (errors[0].1, errors[0].2),
        (Some(&*format!("i{fit}")), Some(fit))
    );
    assert!(
        errors[0].3.contains("SVG markup of this batch"),
        "{}",
        errors[0].3
    );
    let paths = operations.iter().map(|op| op["props"]["path"].as_str());
    let converted = paths.filter(|path| *path == Some("M3 3h9v9z")).count();
    assert_eq!(converted, fit);
    assert!(!any(&operations));

    // So is a batch of mistakes: one more than are told says that there are more.
    let wrong = |i: usize| icon(&format!("i{i}"), drawn("<use/>"));
    let mut operations: Vec<Value> = (0..500).map(wrong).collect();
    let taken = take(&mut operations, no_files);
    assert_eq!(taken.errors.len(), 9);
    assert!(!any(&operations));
}

#[test]
fn a_result_lists_twenty_icons_by_the_keys_that_recolor_them() {
    let list = |count: usize| {
        let line =
            |fill: &str| format!("<path d='M3 3h9v9z' fill='{fill}' stroke='currentColor'/>");
        let colors = drawn("<path d='M3 3h9v9z'/><path fill='red' d='M1 1h2v2z'/>");
        let mut operations = vec![
            icon("colors", colors),
            icon("outline", drawn(&line("none"))),
            icon("both", drawn(&line("currentColor"))),
        ];
        operations.extend((0..count).map(|i| icon(&format!("i{i}"), SOLID)));
        let mut result = json!({"committedRevision":1});
        let icons = take(&mut operations, no_files).checked();
        icons.ok().unwrap().report(&mut result);
        assert_eq!(result["committedRevision"], 1);
        result["svg"].take()
    };
    let ids = |count: usize| {
        let ids = (0..count).map(|i| format!("i{i}"));
        std::iter::once("both".to_owned())
            .chain(ids)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        list(0),
        json!({"stroke":["outline","both"],"fill":["both"]})
    );
    assert_eq!(
        list(18),
        json!({"stroke":["outline","both"],"fill":ids(18)})
    );
    // An icon that is in both lists counts once.
    let counted = json!({"stroke":["outline","both"],"fill":ids(18),"count":21});
    assert_eq!(list(19), counted);

    // Nothing to recolor, nothing to say.
    let mut operations = [icon(
        "colors",
        drawn("<path d='M3 3h9v9z'/><path fill='red' d='M1 1h2v2z'/>"),
    )];
    let mut result = json!({});
    let icons = take(&mut operations, no_files).checked();
    icons.ok().unwrap().report(&mut result);
    assert_eq!(result, json!({}));
}

#[test]
fn an_error_about_a_converted_path_names_svg() {
    let mut operations = [icon("a", SOLID)];
    let icons = take(&mut operations, no_files).checked().ok().unwrap();
    let field = |field: &str, index: usize| {
        let error = StorageError::validation(field, "too long").at(index);
        icons.blame(error.into()).0.field.unwrap()
    };
    assert_eq!(field("props.path", 0), "props.svg");
    assert_eq!(field("props.path[2].d", 0), "props.svg");
    assert_eq!(field("props.stroke.width", 0), "props.stroke.width");
    // Somebody wrote this one.
    assert_eq!(field("props.path", 1), "props.path");
}

/// The slowest files that a search over about 200 kinds of markup found, as whole batches: 500 icons or
/// 2 MiB. Only optimized code says anything:
///
/// ```sh
/// CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo test -p fagent-server --lib -- full_batches --ignored --nocapture
/// ```
#[test]
#[ignore = "measures time, with optimized code"]
fn full_batches_are_converted_in_time() {
    let round = "stroke='#000' stroke-width='24' stroke-linecap='round' stroke-linejoin='round'";
    let dots = |count: usize, d: &str| {
        drawn(&format!(
            "<g {round}>{}</g>",
            format!("<path d='{d}'/>").repeat(count)
        ))
    };
    let lines = format!("<path transform='rotate(3)' d='M0 0{}'/>", "h1".repeat(900));
    let arcs = format!(
        "<path transform='scale(1 1e-9)' d='M0 0{}'/>",
        "a1 1 0 111 0".repeat(100)
    );
    let apart = (0..850).map(|i| {
        let at = |i: usize| format!("M{} {}h.1", i % 45, i / 45);
        format!("<path d='{}{}'/>", at(2 * i), at(2 * i + 1))
    });
    let faded = format!(
        "<g fill='none' stroke='#000' stroke-width='.1'><g opacity='.5'>{}</g><path d='M0 50h1'/></g>",
        apart.collect::<String>()
    );
    let hidden =
        |shape: &str| drawn(&(shape.repeat(63_000 / shape.len()) + "<path d='M3 3h9v9z'/>"));
    let long = |command: &str| {
        dots(
            1,
            &format!("M9 9{}z", command.repeat(16_000 / command.len())),
        )
    };
    // Clips in one another, each turned a little: every shape is looked at in each of them.
    let turned = |shapes: &str| {
        let open = "<g clip-path='url(#a)' transform='rotate(.001)'>".repeat(28);
        let close = "</g>".repeat(28);
        drawn(&format!(
            "<clipPath id='a'><rect width='24' height='24'/></clipPath>{open}{shapes}{close}"
        ))
    };
    let grid = (0..150).map(|i| format!("<path d='M{} {}h.5v.5z'/>", 4 + i % 15, 4 + i / 15));
    let grid: String = grid.collect();
    // So near to an edge that each curve of it has to be looked at.
    let beside = format!(
        "<path fill='none' stroke='#000' stroke-width='.1' d='M.1 12{}'/>",
        "t0 .001".repeat(110)
    );
    for (name, markup) in [
        ("clips around shapes", turned(&grid)),
        ("clips beside curves", turned(&beside)),
        (
            "dots",
            dots(6, &format!("M9 9{}z", "c9 9 1 0 0 1".repeat(14))),
        ),
        ("faded shapes that are apart", drawn(&faded)),
        ("one long dot", long("s1 1 0 1")),
        ("cubics", long("c9 9 1 0 0 1")),
        ("turned lines without area", hidden(&lines)),
        ("turned arcs without area", hidden(&arcs)),
    ] {
        let count = (MAX_MARKUP / markup.len()).min(500);
        let mut operations: Vec<Value> = (0..count)
            .map(|i| icon(&format!("i{i}"), "a.svg"))
            .collect();
        for op in &mut operations {
            op["props"]["stroke"] = json!({"width":20});
        }
        let start = std::time::Instant::now();
        let taken = take(&mut operations, |_| Ok(markup.clone()));
        let time = start.elapsed();
        println!(
            "{name:26} {count:3} icons of {:5} B in {time:.2?}",
            markup.len()
        );
        assert!(taken.errors.is_empty(), "{name}: {}", taken.errors[0]);
        assert!(time.as_secs() < 2, "{name}: {time:?}");
    }
}
