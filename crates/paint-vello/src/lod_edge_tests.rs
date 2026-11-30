//! Node level of detail, edge cases: zero-area boxes, opacity ≤ 0 children, missing-
//! resource placeholders under clip elision, the full op sequence (layers included)
//! with collapsed subtrees, and the layer count in [`EncodeStats`].
use crate::lod_tests::{lod, near, own, pixels, random_nodes, record, Op, Recorder, Rng};
use crate::tests::{node, scene};
use crate::{
    encode_prepared, EncodeOptions, EncodeStats, PaintScene, Prepared, Resources, Shadows, StandIn,
};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};

fn solid_stroke(color: &str, width: f32, align: &str) -> Value {
    json!({"color": [color, color, color, color], "width": [width, width, width, width], "align": align})
}

fn rgba(c: vello_common::peniko::Color) -> [u8; 4] {
    c.to_rgba8().to_u8_array()
}

fn encode(s: &PaintScene, p: &Prepared, scale: f64, o: EncodeOptions) -> (Vec<Op>, EncodeStats) {
    let mut r = Recorder::default();
    let camera = Affine::scale(scale);
    let stats = encode_prepared(&mut r, s, p, &mut Resources::new(), camera, o);
    (r.ops, stats)
}

#[test]
fn a_zero_area_box_with_a_stroke_collapses_to_its_stroke_rect() {
    // A 1000 × 0 divider with a centred 2 px red stroke, inside a transparent group.
    let s = scene(
        vec![
            node("g", None, "frame", [0.0, 0.0, 1000.0, 100.0], json!({})),
            node(
                "d",
                Some("g"),
                "frame",
                [0.0, 50.0, 1000.0, 0.0],
                json!({"stroke": solid_stroke("#ff0000", 2.0, "center")}),
            ),
        ],
        1000.0,
        100.0,
    );
    let p = Prepared::new(&s);
    assert_eq!(
        p.lod.rect(1),
        [-1.0, 49.0, 1001.0, 51.0],
        "stroke outer rect"
    );
    assert_eq!(p.lod.longest(1), 1002.0);
    assert!(near(rgba(p.lod.color(1)), [255, 0, 0, 255]));
    assert_eq!(
        p.lod.rect(0),
        [-1.0, 0.0, 1001.0, 100.0],
        "the group keeps it"
    );
    assert!(rgba(p.lod.color(0))[3] > 0, "and its red");
    // At 0.1 the divider is 100 device px: drawn as its stroke, not collapsed.
    let (ops, stats) = encode(&s, &p, 0.1, lod(8.0, 0.1));
    assert_eq!(stats.collapsed, 0);
    assert_eq!(ops, vec![Op::Path([255, 0, 0, 255])]);
    // Below the threshold it is one red rect over the stroke's outer rect.
    let (ops, stats) = encode(&s, &p, 0.005, lod(8.0, 0.005));
    assert_eq!(stats.collapsed, 1);
    let rect = Rect::new(-0.005, 0.0, 5.005, 0.5);
    match ops.as_slice() {
        [Op::Rect(c, r)] => {
            assert!(c[3] > 0, "{c:?}");
            assert!((r.x0 - rect.x0).abs() < 1e-6 && (r.x1 - rect.x1).abs() < 1e-6);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_box_without_a_stand_in_rect_that_can_still_paint_never_collapses() {
    // A 0 × 0 box whose shadow spreads 10 px: no rect, but the encoder paints it.
    let shadow = json!([{"x": 0, "y": 0, "blur": 0, "spread": 10, "color": "#000"}]);
    let s = scene(
        vec![
            node(
                "a",
                None,
                "frame",
                [50.0, 50.0, 0.0, 0.0],
                json!({"shadow": shadow}),
            ),
            node("b", None, "frame", [5.0, 5.0, 0.0, 0.0], json!({})),
        ],
        100.0,
        100.0,
    );
    let p = Prepared::new(&s);
    assert_eq!(p.lod.longest(0), f32::INFINITY);
    assert_eq!(
        p.lod.longest(1),
        0.0,
        "paints nothing: collapses to nothing"
    );
    let (full, _) = encode(&s, &p, 0.01, EncodeOptions::default());
    let (ops, stats) = encode(&s, &p, 0.01, lod(64.0, 0.01));
    assert_eq!(stats.collapsed, 1, "only b");
    assert_eq!(ops, full);
    assert!(ops.contains(&Op::Path([0, 0, 0, 255])), "{ops:?}");
}

#[test]
fn a_never_collapsed_child_keeps_unclipped_ancestors_whole() {
    // A transparent 8 × 8 group holding a 0 × 0 box whose shadow spreads 10 px: the
    // group's rect is 8 × 8, but collapsing it would drop the shadow.
    let shadow = json!([{"x": 0, "y": 0, "blur": 0, "spread": 10, "color": "#000"}]);
    let build = |clip: bool| {
        scene(
            vec![
                node(
                    "g",
                    None,
                    "frame",
                    [0.0, 0.0, 8.0, 8.0],
                    json!({"clip": clip}),
                ),
                node(
                    "a",
                    Some("g"),
                    "frame",
                    [4.0, 4.0, 0.0, 0.0],
                    json!({"shadow": shadow}),
                ),
            ],
            100.0,
            100.0,
        )
    };
    let s = build(false);
    let p = Prepared::new(&s);
    assert_eq!(p.lod.longest(1), f32::INFINITY);
    assert_eq!(p.lod.longest(0), f32::INFINITY, "the group inherits it");
    let (full, _) = encode(&s, &p, 0.25, EncodeOptions::default());
    let (ops, stats) = encode(&s, &p, 0.25, lod(4.0, 0.25));
    assert_eq!(stats.collapsed, 0);
    assert_eq!(ops, full);
    // A clipping group bounds the shadow by its 8 × 8 box, so it may still collapse.
    let s = build(true);
    let p = Prepared::new(&s);
    assert_eq!(p.lod.longest(0), 8.0);
    let (_, stats) = encode(&s, &p, 0.25, lod(4.0, 0.25));
    assert_eq!(stats.collapsed, 1);
}

#[test]
fn children_with_opacity_zero_add_nothing_like_hidden_ones() {
    let red = json!({"fill": "#ff0000"});
    let gone = |extra: Value| {
        let mut v = json!({"fill": "#0000ff"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    // A clipping parent cuts the child anyway; a non-clipping one would grow to cover it.
    for (label, extra, clip) in [
        ("opacity 0, clipped", json!({"opacity": 0}), true),
        ("hidden, clipped", json!({"hidden": true}), true),
        ("opacity 0", json!({"opacity": 0}), false),
        ("hidden", json!({"hidden": true}), false),
    ] {
        let mut parent = red.clone();
        parent["clip"] = json!(clip);
        let s = scene(
            vec![
                node("a", None, "frame", [0.0, 0.0, 100.0, 100.0], parent),
                node(
                    "b",
                    Some("a"),
                    "frame",
                    [60.0, 0.0, 100.0, 100.0],
                    gone(extra),
                ),
            ],
            200.0,
            100.0,
        );
        let p = Prepared::new(&s);
        assert_eq!(p.lod.rect(0), [0.0, 0.0, 100.0, 100.0], "{label}");
        assert_eq!(rgba(p.lod.color(0)), [255, 0, 0, 255], "{label}");
        if clip {
            assert!(p.lod.clip_free(0), "{label}: it cannot be cut");
        }
    }
}

#[test]
fn a_missing_resource_placeholder_keeps_its_parent_clip() {
    // "MISSING IMAGE" / "MISSING FONT" run ~100 px from 4 px inside the node.
    let clip = json!({"clip": true, "fill": "#fff"});
    let s = scene(
        vec![
            node("a", None, "frame", [0.0, 0.0, 40.0, 40.0], clip.clone()),
            node(
                "a1",
                Some("a"),
                "image",
                [0.0, 0.0, 20.0, 20.0],
                json!({"assetId": "x"}),
            ),
            node("b", None, "frame", [0.0, 50.0, 40.0, 40.0], clip.clone()),
            node(
                "b1",
                Some("b"),
                "text",
                [0.0, 50.0, 20.0, 20.0],
                json!({"fill": "#000", "fontId": "f"}),
            ),
            node("c", None, "frame", [0.0, 0.0, 200.0, 150.0], clip),
            node(
                "c1",
                Some("c"),
                "image",
                [10.0, 100.0, 50.0, 40.0],
                json!({"assetId": "x"}),
            ),
        ],
        200.0,
        150.0,
    );
    let p = Prepared::new(&s);
    let free: Vec<bool> = [0, 2, 4].map(|i| p.lod.clip_free(i)).to_vec();
    assert_eq!(free, [false, false, true], "a and b keep their clip");
    // Culling extents are unchanged: still the image's bounds.
    assert_eq!(p.extents[1], Rect::new(0.0, 0.0, 20.0, 20.0));
    let elide = EncodeOptions {
        elide_clips: true,
        ..EncodeOptions::default()
    };
    let pushes = |o| {
        let ops = record(&s, &p, 1.0, o);
        ops.iter().filter(|op| **op == Op::Push).count()
    };
    assert_eq!(pushes(EncodeOptions::default()), 3);
    assert_eq!(pushes(elide), 2, "only c's clip is skipped");
    let camera = Affine::IDENTITY;
    let exact = pixels(&s, &p, camera, EncodeOptions::default());
    assert!(
        pixels(&s, &p, camera, elide) == exact,
        "no placeholder escapes"
    );
}

/// The marker both sides of [`full_sequence`]'s comparison map a stand-in to.
const STAND_IN: Op = Op::Rect([0; 4], Rect::ZERO);
/// Fill of the leaf that replaces a collapsed root in the expected scene.
const SENTINEL: &str = "#000001";

/// Collapsed roots in paint order, decided like the encoder: hidden and opacity ≤ 0
/// nodes return before the test and are never collapsed.
fn roots_below(s: &PaintScene, p: &Prepared, list: &[usize], scale: f64, px: f64) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = list.iter().rev().copied().collect();
    while let Some(i) = stack.pop() {
        let n = &s.nodes[i];
        if n.hidden || n.opacity <= 0.0 {
            continue;
        }
        if f64::from(p.lod.longest(i)) * scale < px {
            out.push(i);
        } else {
            stack.extend(p.children[i].iter().rev());
        }
    }
    out
}

fn descendants(p: &Prepared, i: usize, out: &mut Vec<bool>) {
    for &c in &p.children[i] {
        out[c] = true;
        descendants(p, c, out);
    }
}

/// `values` with each collapsed root replaced by a plain leaf painted [`SENTINEL`] and
/// its descendants removed: a full encode of it is what collapsing must record.
fn expected_scene(values: &[Value], p: &Prepared, roots: &[usize]) -> PaintScene {
    let mut gone = vec![false; values.len()];
    let mut values = values.to_vec();
    for &i in roots {
        descendants(p, i, &mut gone);
        let [x0, y0, x1, y1] = p.lod.rect(i);
        let parent = values[i]["parentId"].as_str().map(str::to_owned);
        let id = values[i]["id"].as_str().unwrap().to_owned();
        let b = [x0, y0, x1 - x0, y1 - y0];
        values[i] = node(
            &id,
            parent.as_deref(),
            "frame",
            b,
            json!({"fill": SENTINEL}),
        );
    }
    let kept = values
        .into_iter()
        .zip(gone)
        .filter(|(_, g)| !g)
        .map(|(v, _)| v)
        .collect();
    scene(kept, 400.0, 300.0)
}

#[test]
fn the_full_op_sequence_with_clips_and_opacity_is_kept_when_subtrees_collapse() {
    let (mut collapsed_total, mut kept_layers, mut dropped_layers) = (0, 0, 0);
    for stand_in in [StandIn::Coverage, StandIn::OwnFill] {
        for seed in 0..24 {
            let mut rng = Rng::new(500 + seed);
            let values = random_nodes(&mut rng, 60, false);
            let s = scene(values.clone(), 400.0, 300.0);
            let p = Prepared::new(&s);
            let scale = rng.range(0.02, 0.4);
            let px = rng.range(2.0, 40.0);
            let o = match stand_in {
                StandIn::Coverage => lod(px, scale),
                StandIn::OwnFill => own(px, scale),
            };
            let roots = roots_below(&s, &p, &p.roots, scale, px);
            let (got, stats) = encode(&s, &p, scale, o);
            assert_eq!(stats.collapsed, roots.len(), "seed {seed}");
            collapsed_total += roots.len();
            // Each stand-in: a rect over the camera-mapped stand-in rect, in the
            // stand-in's color times the inherited alpha (the sentinel's alpha below).
            let (mut k, mut alphas) = (0, Vec::new());
            let got: Vec<Op> = got
                .into_iter()
                .map(|op| match op {
                    Op::Rect(c, r) => {
                        let i = roots[k];
                        k += 1;
                        let want = match stand_in {
                            StandIn::Coverage => p.lod.color(i),
                            StandIn::OwnFill => crate::lod::own_fill(&p, i, &s.nodes[i]),
                        };
                        assert_eq!(c[..3], rgba(want)[..3], "seed {seed}: n{i}");
                        alphas.push((c[3], want.components[3]));
                        let [x0, y0, x1, y1] = p.lod.rect(i).map(f64::from);
                        let at =
                            Affine::scale(scale).transform_rect_bbox(Rect::new(x0, y0, x1, y1));
                        assert_eq!(r, at, "seed {seed}: n{i}");
                        STAND_IN
                    }
                    op => op,
                })
                .collect();
            assert_eq!(k, roots.len(), "seed {seed}: one rect per collapsed root");
            let sentinel = rgba(crate::color::parse(SENTINEL).unwrap());
            let expected = expected_scene(&values, &p, &roots);
            let prepared = Prepared::new(&expected);
            let (want, _) = encode(&expected, &prepared, scale, EncodeOptions::default());
            let mut inherited = Vec::new();
            let want: Vec<Op> = want
                .into_iter()
                .map(|op| match op {
                    Op::Path(c) if c[..3] == sentinel[..3] => {
                        inherited.push(f32::from(c[3]) / 255.0);
                        STAND_IN
                    }
                    op => op,
                })
                .collect();
            assert_eq!(got, want, "seed {seed} {stand_in:?}");
            for ((got, own), alpha) in alphas.into_iter().zip(inherited) {
                let want = own * alpha * 255.0;
                assert!(
                    (f32::from(got) - want).abs() <= 1.5,
                    "seed {seed}: {got} {want}"
                );
            }
            let (full, _) = encode(&s, &p, scale, EncodeOptions::default());
            let pushes = |ops: &[Op]| ops.iter().filter(|op| **op == Op::Push).count();
            kept_layers += pushes(&got);
            dropped_layers += pushes(&full) - pushes(&got);
        }
    }
    assert!(
        collapsed_total > 40 && kept_layers > 20 && dropped_layers > 20,
        "{collapsed_total} {kept_layers} {dropped_layers}"
    );
}

#[test]
fn every_pushed_layer_is_counted() {
    let pushes = |ops: &[Op]| ops.iter().filter(|op| **op == Op::Push).count();
    let blur = |inset: bool| json!([{"x": 2, "y": 2, "blur": 6, "spread": 0, "color": "#0008", "inset": inset}]);
    let mut dashed = solid_stroke("#000", 3.0, "inside");
    dashed["dash"] = json!([4, 2]);
    let sides = json!({"color": ["#f00", "#0f0", "#00f", "#000"], "width": [2, 2, 2, 2], "align": "inside"});
    let crafted = scene(
        vec![
            node(
                "outer",
                None,
                "frame",
                [10.0, 10.0, 40.0, 40.0],
                json!({"fill": "#fff8", "shadow": blur(false)}),
            ),
            node(
                "inset",
                None,
                "frame",
                [60.0, 10.0, 40.0, 40.0],
                json!({"fill": "#fff", "shadow": blur(true)}),
            ),
            node(
                "sharp",
                None,
                "frame",
                [110.0, 10.0, 40.0, 40.0],
                json!({"shadow": [{"x": 4, "y": 4, "blur": 0, "spread": 0, "color": "#000", "inset": true}]}),
            ),
            node(
                "dash",
                None,
                "frame",
                [10.0, 60.0, 40.0, 40.0],
                json!({"stroke": dashed}),
            ),
            node(
                "sides",
                None,
                "frame",
                [60.0, 60.0, 40.0, 40.0],
                json!({"stroke": sides}),
            ),
        ],
        200.0,
        150.0,
    );
    let mut scenes = vec![crafted];
    for seed in 0..12 {
        let mut rng = Rng::new(900 + seed);
        scenes.push(scene(random_nodes(&mut rng, 80, false), 400.0, 300.0));
    }
    for (k, s) in scenes.iter().enumerate() {
        let p = Prepared::new(s);
        for shadows in [Shadows::Filter, Shadows::Analytic] {
            let o = EncodeOptions {
                shadows,
                ..EncodeOptions::default()
            };
            let (ops, stats) = encode(s, &p, 1.0, o);
            assert_eq!(stats.layers, pushes(&ops), "scene {k} {shadows:?}");
            if k == 0 && shadows == Shadows::Filter {
                // cut + blur, clip + blur, clip, dash clip, 4 wedges.
                assert_eq!(stats.layers, 2 + 2 + 1 + 1 + 4);
            }
        }
    }
}
