use super::*;
use crate::tab::{
    fixture::{self, node},
    Stack as Laid,
};
use serde_json::{json, Value};

fn rule(is_row: bool, gap: f32) -> Stack {
    Stack {
        is_row,
        wrap: false,
        gap,
        padding: [1.0, 2.0, 3.0, 4.0],
        insets: [0.0; 4],
    }
}

/// Sizes and boxes, the paddings apart from the gaps.
fn told(bands: Vec<Band>) -> [Vec<(f64, [f64; 4])>; 2] {
    let (gaps, paddings): (Vec<Band>, Vec<Band>) = bands.into_iter().partition(|b| b.is_gap);
    [paddings, gaps].map(|bands| bands.iter().map(|b| (b.size, b.rect)).collect())
}

#[test]
fn the_padding_is_in_the_stroke_and_around_the_children() {
    let mut rule = rule(true, 5.0);
    rule.insets = [10.0, 20.0, 30.0, 40.0];
    let [paddings, gaps] = told(bands(&rule, [100.0, 200.0, 300.0, 100.0], &[]));
    let expected = [
        (1.0, [140.0, 210.0, 240.0, 1.0]),
        (2.0, [378.0, 211.0, 2.0, 56.0]),
        (3.0, [140.0, 267.0, 240.0, 3.0]),
        (4.0, [140.0, 211.0, 4.0, 56.0]),
    ];
    assert_eq!(paddings, expected);
    assert!(gaps.is_empty());
    // A side without padding has no band.
    rule.padding = [0.0, 2.0, 0.0, 0.0];
    let [paddings, _] = told(bands(&rule, [100.0, 200.0, 300.0, 100.0], &[]));
    assert_eq!(paddings, [(2.0, [378.0, 210.0, 2.0, 60.0])]);
}

#[test]
fn a_gap_is_as_wide_as_the_space_there_is() {
    let children = [
        [4.0, 1.0, 10.0, 20.0],
        [19.0, 11.0, 10.0, 5.0],
        [60.0, 1.0, 10.0, 20.0],
    ];
    let [_, gaps] = told(bands(&rule(true, 5.0), [0.0, 0.0, 80.0, 44.0], &children));
    // As high as there is room for the children.
    let expected = [
        (5.0, [14.0, 1.0, 5.0, 40.0]),
        (31.0, [29.0, 1.0, 31.0, 40.0]),
    ];
    assert_eq!(gaps, expected);
    let children = children.map(|[x, y, width, height]| [y, x, height, width]);
    let [_, gaps] = told(bands(&rule(false, 5.0), [0.0, 0.0, 44.0, 80.0], &children));
    let expected = [
        (5.0, [4.0, 14.0, 38.0, 5.0]),
        (31.0, [4.0, 29.0, 38.0, 31.0]),
    ];
    assert_eq!(gaps, expected);
    // Children that touch, or lie over each other, have none.
    let children = [[4.0, 1.0, 10.0, 20.0], [14.0, 1.0, 10.0, 20.0]];
    let [_, gaps] = told(bands(&rule(true, 0.0), [0.0, 0.0, 80.0, 44.0], &children));
    assert!(gaps.is_empty());
}

/// How the engine lays out boxes of these `widths` in a stack with this `layout`.
fn laid(layout: &Value, widths: &[u32]) -> std::sync::Arc<Laid> {
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "stack",
            Some("home"),
            "frame",
            json!({"width":200,"height":160,"layout":layout}),
        ),
    ];
    nodes.extend(widths.iter().enumerate().map(|(index, width)| {
        let height = 10 + 7 * (index % 3);
        let look = json!({"width":width,"height":height,"fill":"#112233"});
        node(&format!("part-{index}"), Some("stack"), "rectangle", look)
    }));
    let mut tab = fixture::tab(json!(nodes));
    fixture::load(&mut tab);
    tab.select(Some("stack".into()));
    tab.selected_stack().unwrap()
}

#[test]
fn the_lines_of_a_wrapped_row_are_found_however_it_is_justified() {
    let widths = [60, 80, 30, 100, 40, 180, 20];
    // 200 px without 2 × 8 for the padding.
    let lines = [&[60, 80, 30][..], &[100, 40], &[180], &[20]];
    for justify in ["start", "center", "end", "space-between"] {
        for (align, gap) in [("start", 7), ("center", 7), ("end", 0), ("stretch", 1)] {
            let layout = json!({"mode":"row","wrap":true,"padding":[5,8],"gap":gap,
                "justify":justify,"align":align});
            let stack = laid(&layout, &widths);
            let what = format!("{justify} {align} {gap}");
            let side = |child: &[f64; 4]| [child[0], child[0] + child[2]];
            let found = super::lines(&stack.rule, &stack.children, side);
            let found: Vec<Vec<u32>> = found
                .iter()
                .map(|line| line.iter().map(|child| child[2] as u32).collect())
                .collect();
            assert_eq!(found, lines, "{what}");

            let bands = bands(&stack.rule, stack.bounds, &stack.children);
            let gaps = bands.iter().filter(|band| band.is_gap);
            let gaps: Vec<&Band> = gaps.collect();
            if gap > 0 {
                // Three between the lines, and three in them.
                assert_eq!(gaps.len(), 6, "{what}");
                let across = gaps.iter().filter(|band| band.rect[2] == 184.0);
                assert!(across.clone().count() == 3 && across.clone().all(|b| near(b.size, gap)));
            }
            if justify != "space-between" {
                assert!(gaps.iter().all(|band| near(band.size, gap)), "{what}");
            } else {
                // 184 px without 60 + 80 + 30, for two of them.
                assert!(near(gaps[0].size, 7) && near(gaps[1].size, 7), "{what}");
            }
            for band in &bands {
                let covers = |child: &&[f64; 4]| {
                    (0..2).all(|k| {
                        let end = (band.rect[k] + band.rect[k + 2]).min(child[k] + child[k + 2]);
                        end - band.rect[k].max(child[k]) > 0.01
                    })
                };
                let covered = stack.children.iter().find(covers);
                assert_eq!(covered, None, "{what}: {band:?}");
            }
        }
    }
}

fn near(size: f64, expected: u32) -> bool {
    (size - f64::from(expected)).abs() < 0.01
}

#[test]
fn a_child_without_a_width_ends_its_line_where_the_next_has_no_room() {
    let layout = json!({"mode":"row","wrap":true,"padding":[5,8],"gap":7});
    let stack = laid(&layout, &[0, 184]);
    let bands = bands(&stack.rule, stack.bounds, &stack.children);
    let gaps: Vec<&Band> = bands.iter().filter(|band| band.is_gap).collect();
    // One gap, across the row.
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].rect, [8.0, 15.0, 184.0, 7.0]);
}
