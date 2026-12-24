use super::*;

/// The object form a row stands for, with exact numbers replaced by the rounded ones.
fn unpack(row: &Value, columns: &[&str], theme: &str) -> Value {
    let mut node = json!({"effectiveTheme":theme});
    for (name, value) in columns.iter().zip(row.as_array().unwrap()) {
        match *name {
            "id" => node["id"] = value.clone(),
            "lines" => node["lines"] = value.clone(),
            "extra" => {
                for (key, value) in value.as_object().unwrap() {
                    node[key] = value.clone();
                }
            }
            side => node["bounds"][side] = value.clone(),
        }
    }
    node
}

#[test]
fn a_row_says_what_the_node_says_and_leaves_out_only_empty_columns() {
    let theme = json!("default");
    let all = ["bounds", "lines"];
    let title = json!({"id":"title","kind":"text","effectiveTheme":"default","bounds":{"x":16.0,"y":24.015625,"width":120.5,"height":28.0},
        "lines":[{"text":"Crème, \"brûlée\"","x":0.0,"y":21.375,"width":103.671875,"inkBounds":{"x":1.25,"y":-15.1234567,"width":101.0,"height":19.0}},
                 {"text":"next","x":0.0,"y":49.375,"width":30.0}]});
    assert_eq!(
        node(&title, &all, &theme),
        json!([
            "title",
            16,
            24.016,
            120.5,
            28,
            [
                [
                    "Crème, \"brûlée\"",
                    0,
                    21.375,
                    103.672,
                    1.25,
                    -15.123,
                    101,
                    19
                ],
                ["next", 0, 49.375, 30]
            ]
        ])
    );
    let plain = json!({"id":"box","effectiveTheme":"default","bounds":{"x":0.0,"y":0.0,"width":10.0,"height":0.5},"lines":[]});
    assert_eq!(node(&plain, &all, &theme), json!(["box", 0, 0, 10, 0.5]));
    let ghost = json!({"id":"ghost","hidden":true,"effectiveTheme":"dark","bounds":{"x":8.0,"y":8.0,"width":0.0,"height":0.0},"lines":[]});
    let row = node(&ghost, &all, &theme);
    assert_eq!(
        row,
        json!(["ghost", 8, 8, 0, 0, [], {"hidden":true,"effectiveTheme":"dark"}])
    );
    let back = unpack(&row, &columns(&all), "default");
    assert_eq!(back["hidden"], true);
    assert_eq!(back["effectiveTheme"], "dark");
    assert_eq!(back["bounds"]["x"], 8);

    assert_eq!(
        columns(&["bounds"]),
        ["id", "x", "y", "width", "height", "extra"]
    );
    assert_eq!(columns(&["lines"]), ["id", "lines", "extra"]);
    assert_eq!(node(&plain, &["lines"], &theme), json!(["box"]));
    assert_eq!(
        node(&ghost, &["bounds"], &theme)[5],
        json!({"hidden":true,"effectiveTheme":"dark"})
    );
}

/// Every overflow of one grid step or more keeps its sign and is off by at most 0.002 px,
/// and edges that meet still meet within that, so neither a comparison against the layout's
/// 0.5 px tolerance nor one for a single pixel can change its answer.
#[test]
fn rounding_never_hides_or_invents_an_overflow() {
    let grid = |step: i64| step as f64 / 64.0;
    let shown = |n: f64| number(&json!(n)).as_f64().unwrap();
    let mut seed = 11_u64;
    let mut random = |below: i64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as i64) % below
    };
    for _ in 0..20_000 {
        let (x, width) = (random(64 * 2000), random(64 * 2000));
        let inner = random(width + 1);
        // The child starts inside the parent and ends `over` grid steps past its right edge.
        for over in [-64, -1, 0, 1, 32, 64, 65] {
            let child_width = width - inner + over;
            let parent_edge = shown(grid(x)) + shown(grid(width));
            let child_edge = shown(grid(x + inner)) + shown(grid(child_width));
            let seen = child_edge - parent_edge;
            assert!(
                (seen - grid(over)).abs() <= 0.002 + 1e-9,
                "{seen} for {over}"
            );
            if over != 0 {
                assert_eq!(seen > 0.0, over > 0, "{seen} for {over}");
            }
        }
        // A rounded value names exactly one position of the layout grid.
        assert_eq!((shown(grid(x)) * 64.0).round() as i64, x);
    }
    assert_eq!(number(&json!(-0.0)), json!(0));
    assert_eq!(number(&json!(1e20)), json!(1e20));
    assert_eq!(number(&Value::Null), Value::Null);
}

#[test]
fn diagnostics_state_the_scene_and_each_message_once() {
    let item = |id: &str, message: &str| json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":id,"scope":"s","sourceSceneKey":"k","outsideLineCount":2,"box":{"x":1.0,"y":2.0,"width":3.3333333,"height":4.0},"message":message});
    let mut list = vec![
        json!("MISSING_GLYPH node=a font=f"),
        item("a", "wide"),
        item("b", "wide"),
        item("c", "cut"),
        json!({"code":"TEXT_OVERFLOW_SUMMARY","scope":"s","sourceSceneKey":"k","reportedNodes":3,"omittedNodes":9,"provenance":{"theme":"default"}}),
        json!({"code":"OTHER","sourceSceneKey":"k","value":0.123456}),
    ];
    diagnostics(&mut list);
    let small = |id: &str| json!({"code":"TEXT_CONTENT_OUTSIDE_BOX","severity":"warning","nodeId":id,"outsideLineCount":2,"box":{"x":1,"y":2,"width":3.333,"height":4}});
    let with = |id: &str, message: &str| {
        let mut item = small(id);
        item["message"] = json!(message);
        item
    };
    assert_eq!(list[0], "MISSING_GLYPH node=a font=f");
    assert_eq!(list[1], with("a", "wide"));
    assert_eq!(list[2], small("b"));
    assert_eq!(list[3], with("c", "cut"));
    assert_eq!(
        list[4],
        json!({"code":"TEXT_OVERFLOW_SUMMARY","reportedNodes":3,"omittedNodes":9})
    );
    assert_eq!(
        list[5],
        json!({"code":"OTHER","sourceSceneKey":"k","value":0.123456}),
        "only overflow items are rewritten"
    );
}
