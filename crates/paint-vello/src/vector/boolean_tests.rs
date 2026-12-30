//! Joined shapes and tapered strokes on `vello_cpu`: what they share, the layers they take, and what
//! level of detail, culling and clips make of them.
use crate::tests::{px, render, scene};
use crate::vector::tests::vector;
use crate::{EncodeOptions, PaintScene, Prepared};
use serde_json::{json, Value};
use std::sync::Arc;
use vello_common::kurbo::Rect;

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const EIGHT: &str = "M2 2L22 22V2L2 22z";

fn sheet(looks: Vec<Value>) -> PaintScene {
    let nodes = looks.into_iter().enumerate().map(|(i, look)| {
        let at = [(i % 20 * 30) as f32, (i / 20 * 30) as f32, 24.0, 24.0];
        vector(&format!("v{i}"), at, look)
    });
    scene(nodes.collect(), 600.0, 300.0)
}

/// A disc with `EIGHT` cut out, which no fill rule does.
fn cut(op: &str, fill: Value) -> Value {
    json!({"parts":[{"d":DISC},{"d":EIGHT,"op":op}],"fill":fill})
}

fn layers(look: Value) -> usize {
    let (_, _, stats) = render(&sheet(vec![look]), EncodeOptions::default());
    stats.layers
}

#[test]
fn equal_shapes_are_kept_once() {
    let taper = |end: f64| json!({"parts":[{"d":"M2 12h20"}],"stroke":{"color":"#17324d","width":3,"taper":[1, end]}});
    let fill = |i: usize| json!(["#17324d", "#ff0000", "#00800080"][i % 3]);
    let looks: [&dyn Fn(usize) -> Value; 3] = [
        &|i| cut("subtract", fill(i)),
        // One outline by the even-odd rule.
        &|i| json!({"parts":[{"d":DISC},{"d":"M8 8h8v8h-8z","op":"subtract"}],"fill":fill(i)}),
        &|_| taper(0.2),
    ];
    for look in looks {
        let all = Prepared::new(&sheet((0..200).map(look).collect()));
        let body = |i: usize| &all.vectors.get(i).unwrap().pieces[0].body;
        assert!((1..200).all(|i| body(0).is(body(i))));
        // 199 more of them only say where they are.
        let one = Prepared::new(&sheet(vec![look(0)])).vectors.heap_bytes();
        let each = (all.vectors.heap_bytes() - one) / 199;
        assert!(each < 400, "{each}");
    }
    let two = Prepared::new(&sheet(vec![
        cut("subtract", fill(0)),
        cut("exclude", fill(0)),
        taper(0.2),
        taper(0.3),
    ]));
    let body = |i: usize| &two.vectors.get(i).unwrap().pieces[0].body;
    assert!(!body(0).is(body(1)) && !body(2).is(body(3)));
    // Their outlines are parsed once and the same.
    let outlines = |i: usize| body(i).drawn().cloned().collect::<Vec<_>>();
    assert_eq!(
        (outlines(0).len(), Arc::strong_count(&outlines(0)[0])),
        (2, 3)
    );
}

#[test]
fn only_what_no_fill_rule_does_takes_layers() {
    let solid = json!("#17324d");
    let sweep = |alpha: &str| json!({"type":"linear","stops":[[0,format!("#ff0000{alpha}")],[1,"#0000ff"]]});
    let square = json!([{"d":DISC},{"d":"M8 8h8v8h-8z","op":"subtract"}]);
    assert_eq!(layers(json!({"parts":square,"fill":sweep("80")})), 0);
    // Only added up, in a paint that hides what is under it.
    assert_eq!(layers(cut("union", solid.clone())), 0);
    assert_eq!(layers(cut("union", sweep(""))), 0);
    assert_eq!(layers(cut("union", json!("#17324d80"))), 1);
    assert_eq!(layers(cut("union", sweep("80"))), 2);
    // One for the shape, one for what is cut, and one for a paint.
    assert_eq!(layers(cut("subtract", solid.clone())), 2);
    assert_eq!(layers(cut("exclude", sweep(""))), 3);
    // What is cut one after the other is cut at once.
    let many = json!({"parts":[{"d":DISC},{"d":EIGHT,"op":"subtract"},{"d":EIGHT,"op":"subtract"},
        {"d":EIGHT,"op":"intersect"}],"fill":solid});
    assert_eq!(layers(many), 3);
}

#[test]
fn nothing_is_drawn_of_a_shape_that_is_all_taken_away() {
    let far = json!({"parts":[{"d":"M2 2h4v4h-4z"},{"d":"M12 12h4v4h-4z","op":"intersect"}],"fill":"#ff0000"});
    let all = sheet(vec![far]);
    assert!(Prepared::new(&all).vectors.get(0).is_none());
    let (data, ..) = render(&all, EncodeOptions::default());
    assert!(data.iter().all(|v| *v == 255 || *v == 0));
}

/// The extent is that of what can be left, and the stand-in as strong as the shape is large.
#[test]
fn extents_and_stand_ins_know_the_shape() {
    let part = |op: &str| json!({"parts":[{"d":"M0 0h24v24h-24z"},{"d":"M12 0h36v24h-36zM12 0h36v24h-36z","op":op}],"fill":"#ff0000"});
    for (op, right, share) in [
        ("subtract", 24.0, 0.5),
        ("intersect", 24.0, 0.5),
        ("exclude", 48.0, 0.75),
    ] {
        let prepared = Prepared::new(&sheet(vec![part(op)]));
        let extent = prepared.vectors.ink(0).unwrap();
        assert!(
            (extent.x1 - right).abs() < 0.01 && extent.x0 > -0.01,
            "{op}: {extent:?}"
        );
        // Over the box and the ink together.
        let own = share * 48.0 * 24.0;
        let own = if right < 30.0 {
            share * 24.0 * 24.0
        } else {
            own
        };
        let whole = extent.union(Rect::new(0.0, 0.0, 24.0, 24.0)).area();
        let alpha = f64::from(prepared.lod.premul(0)[3]);
        assert!(
            (alpha - own / whole).abs() < 0.03,
            "{op}: {alpha} {}",
            own / whole
        );
    }
}

/// Entries that only add up are drawn one by one, or as one path: what they have in common counts once.
#[test]
fn the_stand_in_of_a_union_is_as_strong_as_the_union_is_large() {
    let near = "M17 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
    let back = "M17 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20z";
    for more in [
        vec![near],
        vec![near, "M7 12h15v10h-15z"],
        vec![back, near],
        vec![EIGHT, near, back],
    ] {
        for alpha in ["", "fe"] {
            let parts = more.iter().map(|d| json!({"d":d,"op":"union"}));
            let parts: Vec<Value> = std::iter::once(json!({"d":DISC})).chain(parts).collect();
            let all = sheet(vec![
                json!({"parts":parts,"fill":format!("#ff0000{alpha}")}),
            ]);
            let (data, ..) = render(&all, EncodeOptions::default());
            let drawn = data
                .chunks(4)
                .map(|px| f64::from(px[3]) / 255.0)
                .sum::<f64>();
            let prepared = Prepared::new(&all);
            let vector = prepared.vectors.get(0).unwrap();
            let covered: f64 = vector.coverage().map(|(_, area)| area).sum();
            assert!(
                (covered / drawn - 1.0).abs() < 0.03,
                "{more:?} {alpha}: {covered} for {drawn}"
            );
        }
    }
}

/// Only what is too small to have a shape shows the difference.
#[test]
fn beyond_the_budget_of_a_scene_a_shape_counts_as_full() {
    let looks = (0..800).map(|i| {
        let eight = format!("M2 {}L22 22V2L2 22z", f64::from(i) * 1e-3);
        json!({"parts":[{"d":DISC},{"d":eight,"op":"subtract"}],"fill":"#ff0000"})
    });
    let prepared = Prepared::new(&sheet(looks.collect()));
    // Of the box around both, which is the view box and what reaches out of it.
    let share = |i: usize| f64::from(prepared.lod.premul(i)[3]) * 24.0 * 24.0;
    let full = 20.0 * 20.0;
    let known = share(0);
    assert!(known < 0.6 * full, "{known}");
    assert!((share(400) - known).abs() < 0.05 * full, "{}", share(400));
    assert!((share(799) - full).abs() < 0.01 * full, "{}", share(799));
    // The shape itself is the same.
    let ink = |i: usize| prepared.vectors.ink(i).unwrap().size();
    let apart = ink(0) - ink(799);
    assert!(apart.width.abs() + apart.height.abs() < 1e-6);
}

/// A clip around it is a layer as well: it may not be a path around those of the shape.
#[test]
fn a_shape_with_layers_is_cut_at_an_edge_like_any_other() {
    let shown = |parts: Value, direct: bool| {
        let mut icon = vector(
            "v",
            [18.0, 4.0, 24.0, 24.0],
            json!({"parts":parts,"fill":"#17324d"}),
        );
        icon["parentId"] = json!("f");
        let frame = crate::tests::node(
            "f",
            None,
            "frame",
            [0.0, 0.0, 30.5, 32.0],
            json!({"fill":"#ffffff","clip":true}),
        );
        let options = EncodeOptions {
            direct,
            ..EncodeOptions::default()
        };
        let (data, width, _) = render(&scene(vec![frame, icon], 60.0, 32.0), options);
        assert_eq!(px(&data, width, 40, 16)[3], 0, "it is cut at 30.5");
        data
    };
    let layered = json!([{"d":"M2 2h20v20h-20z"},{"d":"M8 8h8v8h-8zM8 8h8v8h-8z","op":"subtract"}]);
    let one = json!([{"d":"M2 2h20v20h-20zM8 8h8v8h-8z","fillRule":"evenodd"}]);
    for direct in [false, true] {
        let (a, b) = (shown(layered.clone(), direct), shown(one.clone(), direct));
        let most = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 2, "{direct}: {most}");
    }
}

#[test]
#[ignore = "prints times"]
fn time_of_a_board() {
    let sweep = json!({"type":"linear","stops":[[0,"#ff000080"],[1,"#0000ff"]]});
    let ring = |fill: Value| json!({"parts":[{"d":"M2 2h20v20h-20zM8 8h8v8h-8z","fillRule":"evenodd"}],"fill":fill});
    for (name, look) in [
        ("plain", ring(json!("#17324d"))),
        ("cut", cut("subtract", json!("#17324d"))),
        ("paint", cut("exclude", sweep.clone())),
        ("plain paint", ring(sweep)),
    ] {
        let nodes = (0..200).map(|i| {
            let at = [(i % 20 * 180) as f32, (i / 20 * 200) as f32, 96.0, 96.0];
            vector(&format!("v{i}"), at, look.clone())
        });
        let scene = scene(nodes.collect(), 3840.0, 2160.0);
        let start = std::time::Instant::now();
        let (..) = render(&scene, EncodeOptions::default());
        println!("{name}: {:?}", start.elapsed());
    }
}
