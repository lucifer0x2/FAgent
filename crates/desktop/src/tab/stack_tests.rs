use super::{
    super::fixture::{self, node},
    *,
};
use crate::board::Document;
use serde_json::{json, Value};

/// Two boxes in a stack with these properties.
fn stack(id: &str, parent: &str, more: Value) -> Vec<Value> {
    let part = |name: &str, more: Value| {
        let mut look = json!({"width":20,"height":10,"fill":"#112233"});
        extend(&mut look, more);
        node(&format!("{id}-{name}"), Some(id), "rectangle", look)
    };
    let mut look = json!({"x":30,"y":40,"width":200,"height":120});
    extend(&mut look, more);
    vec![
        node(id, Some(parent), "frame", look),
        part("away", json!({"visible":false})),
        part("first", json!({})),
        part(
            "narrow",
            json!({"responsive":[{"maxWidth":400,"props":{"visible":false}}]}),
        ),
        part("second", json!({})),
    ]
}

fn extend(props: &mut Value, more: Value) {
    let Value::Object(more) = more else {
        panic!("properties");
    };
    props.as_object_mut().unwrap().extend(more);
}

fn nodes() -> Value {
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":390,"height":600,"theme":"dense"}),
        ),
        node(
            "use",
            Some("screen"),
            "instance",
            json!({"componentId":"part","x":10,"y":300,
                "overrides":{"inner":{"layout":{"padding":[3,5],"gap":9}}}}),
        ),
        node("parts", None, "page", json!({})),
        node(
            "part",
            Some("parts"),
            "frame",
            json!({"component":{"name":"Part"},"width":240,"height":200}),
        ),
    ];
    let room = json!({"tokenId":"room"});
    nodes.extend(stack(
        "narrow",
        "screen",
        json!({"layout":{"mode":"row","padding":30,"gap":20,"breakpoints":[
            {"maxWidth":400,"layout":{"mode":"column","padding":[7,8,9,10],"gap":11}}]}}),
    ));
    nodes.extend(stack(
        "token",
        "screen",
        json!({"stroke":{"color":"#000000","width":2},
            "layout":{"mode":"column","padding":[room, 12],"gap":room}}),
    ));
    nodes.extend(stack(
        "inner",
        "part",
        json!({"layout":{"mode":"row","padding":20,"gap":6}}),
    ));
    nodes.extend(stack(
        "turned",
        "screen",
        json!({"rotate":90,"layout":{"mode":"row","padding":[10,20],"gap":6}}),
    ));
    json!(nodes)
}

fn document(revision: u64) -> Arc<Document> {
    document_of(revision, nodes())
}

fn document_of(revision: u64, nodes: Value) -> Arc<Document> {
    let json = fixture::snapshot("p", "P", revision, nodes);
    let mut json: Value = serde_json::from_str(&json).unwrap();
    json["tokens"] = json!([{"id":"room","name":"Room","type":"dimension",
        "value":{"default":16,"themes":{"dense":6}}}]);
    Arc::new(Document::parse(&json.to_string()).unwrap())
}

fn tab() -> Tab {
    let mut tab = Tab::new("p".into(), "P".into());
    tab.receive(document(1));
    fixture::load(&mut tab);
    assert_eq!(tab.frame_error("screen"), None);
    tab
}

fn select(tab: &mut Tab, id: &str) -> Option<Arc<Stack>> {
    tab.select(Some(id.into()));
    tab.selected_stack()
}

/// The rule of a breakpoint, a token under a theme with a stroke around it, and an override of an
/// instance: each has the children where the scene has them.
#[test]
fn the_padding_and_the_gap_are_those_the_children_were_laid_out_by() {
    let mut tab = tab();
    for (id, padding, gap) in [
        ("narrow", [7.0, 8.0, 9.0, 10.0], 11.0),
        ("token", [6.0, 12.0, 6.0, 12.0], 6.0),
        ("use/inner", [3.0, 5.0, 3.0, 5.0], 9.0),
    ] {
        let stack = select(&mut tab, id).unwrap();
        assert_eq!((stack.rule.padding, stack.rule.gap), (padding, gap), "{id}");
        let part = |name: &str| {
            let bounds = tab.bounds(&format!("{id}-{name}")).unwrap();
            [bounds.x, bounds.y, bounds.width, bounds.height].map(f64::from)
        };
        // Hidden ones, also those that only this width hides, take no space.
        let [first, second] = ["first", "second"].map(part);
        assert_eq!(stack.children, [first, second], "{id}");
        let [top, _, _, left] = [0, 1, 2, 3].map(|k| f64::from(padding[k] + stack.rule.insets[k]));
        let start = [first[0] - stack.bounds[0], first[1] - stack.bounds[1]];
        assert_eq!(start, [left, top], "{id}");
        let along = usize::from(!stack.rule.is_row);
        let between = second[along] - first[along] - first[along + 2];
        assert_eq!(between, f64::from(gap), "{id}");
    }
}

#[test]
fn it_is_looked_up_once_and_again_for_the_next_revision() {
    let mut tab = tab();
    let before = select(&mut tab, "narrow").unwrap();
    let again = tab.selected_stack().unwrap();
    assert!(Arc::ptr_eq(&before, &again));
    assert_eq!(select(&mut tab, "narrow-first"), None);
    assert_eq!(select(&mut tab, "screen"), None);
    tab.select(None);
    assert_eq!(tab.selected_stack(), None);
    let before = select(&mut tab, "narrow").unwrap();
    let computes = tab.computes;
    tab.receive(document(2));
    fixture::load(&mut tab);
    let next = tab.selected_stack().unwrap();
    assert!(!Arc::ptr_eq(&before, &next));
    assert_eq!((before, tab.computes), (next, computes));
}

/// While an agent works on another page every frame here is taken over as it is, one after the other.
#[test]
fn it_is_back_once_its_unchanged_frame_is_at_the_new_revision() {
    let nodes = |width: u32| {
        let mut nodes = nodes();
        let look = json!({"width":width,"height":50});
        nodes.as_array_mut().unwrap().extend([
            // It comes before `screen`.
            node(
                "another",
                Some("home"),
                "frame",
                json!({"width":90,"height":90}),
            ),
            node("away", Some("parts"), "frame", look),
        ]);
        nodes
    };
    let mut tab = Tab::new("p".into(), "P".into());
    tab.receive(document_of(1, nodes(10)));
    fixture::load(&mut tab);
    let before = select(&mut tab, "narrow").unwrap();
    let [x, y, ..] = tab.shape("narrow-first").unwrap().rect;
    let (x, y) = tab.camera.canvas(x + 1.0, y + 1.0);
    let under = tab.hit_at(x, y);
    assert!(under.is_some());

    tab.receive(document_of(2, nodes(20)));
    fixture::step(&mut tab);
    let revision = |tab: &Tab, frame: &str| tab.model.frame(frame).unwrap().revision;
    assert_eq!(
        (revision(&tab, "another"), revision(&tab, "screen")),
        (2, 1)
    );
    assert_eq!(tab.selected_stack(), None, "its frame is behind");
    let (content, computes) = (tab.content, tab.computes);
    while tab.has_work() {
        // What is under the pointer is the same in every step, looked up again or not.
        assert_eq!(tab.hit_at(x, y).as_ref(), tab.layers_at(x, y, 8).first());
        fixture::step(&mut tab);
    }
    assert_eq!((revision(&tab, "screen"), tab.remaining()), (2, 0));
    assert_eq!(
        (tab.content, tab.computes),
        (content, computes),
        "nothing new is drawn"
    );
    assert_eq!(tab.selected_stack(), Some(before));
    assert_eq!(tab.hit_at(x, y), under);
}

#[test]
fn parts_of_a_turned_stack_are_turned_with_it() {
    let mut tab = tab();
    let stack = select(&mut tab, "turned").unwrap();
    assert!(stack.is_turned());
    assert_eq!(stack.bounds, [30.0, 40.0, 200.0, 120.0]);
    assert_eq!(
        stack.corners(stack.bounds),
        tab.shape("turned").unwrap().quad.unwrap()
    );
    let frame = tab.shape("screen").unwrap().rect;
    // About its middle at 130, 100: what was left is at the top, what was at the top is right.
    let left = stack.corners([30.0, 40.0, 20.0, 120.0]);
    let left = left.map(|[x, y]| [x - frame[0], y - frame[1]].map(f64::round));
    assert_eq!(
        left,
        [[190.0, 0.0], [190.0, 20.0], [70.0, 20.0], [70.0, 0.0]]
    );

    let stack = select(&mut tab, "narrow").unwrap();
    assert!(!stack.is_turned());
    let [x, y] = [frame[0] + 30.0, frame[1] + 40.0];
    let (right, bottom) = (x + 200.0, y + 7.0);
    let top = stack.corners([30.0, 40.0, 200.0, 7.0]);
    assert_eq!(top, [[x, y], [right, y], [right, bottom], [x, bottom]]);
}

/// `cargo test --release -p fagent-desktop --lib the_rule_of_the_largest -- --ignored --nocapture`,
/// on a machine that has nothing else to do.
#[test]
#[ignore = "measures time"]
fn the_rule_of_the_largest_frame_is_there_within_a_frame_of_the_screen() {
    // The most nodes a frame may have, all of them in the stack.
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":390,"height":"hug","layout":{"mode":"column","padding":8,"gap":4}}),
        ),
    ];
    for row in 0..511 {
        let id = format!("row-{row}");
        let look = json!({"layout":{"mode":"row","gap":2}});
        nodes.push(node(&id, Some("screen"), "frame", look));
        for part in 0..3 {
            let look = json!({"width":20,"height":10,"fill":"#112233"});
            nodes.push(node(&format!("{id}-{part}"), Some(&id), "rectangle", look));
        }
    }
    let mut tab = fixture::tab(json!(nodes));
    fixture::load(&mut tab);
    assert_eq!(tab.frame_error("screen"), None);
    let mut times: Vec<f64> = (0..20)
        .map(|_| {
            tab.select(Some("row-1".into()));
            assert!(tab.selected_stack().is_some());
            tab.select(Some("screen".into()));
            let start = std::time::Instant::now();
            assert_eq!(tab.selected_stack().unwrap().children.len(), 511);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("{:.1} ms, {:.1} ms at most", times[10], times[19]);
    assert!(times[10] < 16.0, "{times:?}");
}
