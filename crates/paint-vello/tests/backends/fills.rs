//! `extraFills`: several fills on one node.
use crate::support::{both, cpu, node, Drawn, PARITY};
use serde_json::{json, Value};

const SIZE: (u16, u16) = (120, 100);
const BOX: [f64; 4] = [10.0, 10.0, 100.0, 80.0];

fn drawn(look: Value) -> Drawn {
    Drawn::new(vec![node("a", None, "rectangle", BOX, look)])
}

#[test]
fn fills_are_painted_bottom_first() {
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#00a35c"],[1,"#00a35c00"]]});
    let look = json!({"radius":12,"fill":"#ffcc00","extraFills":[fade.clone(),"#0000ff33"],
        "shadow":[{"y":4,"blur":12,"color":"#13182a80"}]});
    let shown = both("fills", &drawn(look), SIZE, PARITY);
    // Green over yellow at the left, yellow at the right, all of it under a fifth of blue.
    let [left, right] = [14, 106].map(|x| shown.at(x, 50));
    assert!(left[0] < 25 && left[1] > 120, "{left:?}");
    assert!(right[0] > 185 && right[1] > 150, "{right:?}");
    assert!(left[2] > 90 && right[2] > 45, "{left:?} {right:?}");

    // The same as three boxes on one another.
    let shadow = json!([{"y":4,"blur":12,"color":"#13182a80"}]);
    let boxes = [json!("#ffcc00"), fade, json!("#0000ff33")].into_iter();
    let boxes = boxes.enumerate().map(|(i, fill)| {
        let shadow = if i == 0 { shadow.clone() } else { json!([]) };
        let look = json!({"radius":12,"fill":fill,"shadow":shadow});
        node(&i.to_string(), None, "rectangle", BOX, look)
    });
    let apart = shown.apart(&cpu(&Drawn::new(boxes.collect()), SIZE));
    assert_eq!(apart.most, 0, "{apart:?}");
}

#[test]
fn opacity_takes_all_fills_as_one() {
    let fills = |opacity: f64| {
        let look = json!({"fill":"#ff0000","extraFills":["#0000ff"],"opacity":opacity});
        cpu(&drawn(look), SIZE).at(60, 50)
    };
    assert_eq!(fills(1.0), [0, 0, 255, 255]);
    // No red comes through.
    let [red, _, blue, alpha] = fills(0.5);
    assert!(red == 0 && blue.abs_diff(128) <= 1 && alpha.abs_diff(128) <= 1);
}

#[test]
fn a_node_without_more_fills_is_drawn_as_before() {
    let plain = json!({"fill":"#3d6bd9","radius":8});
    let empty = json!({"fill":"#3d6bd9","radius":8,"extraFills":[]});
    let [plain, empty] = [plain, empty].map(|look| cpu(&drawn(look), SIZE));
    assert_eq!(plain.rgba, empty.rgba);
}
