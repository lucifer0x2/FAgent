//! Flat-tree child groups: the hierarchy, byte-identical draws with LOD off (culling
//! only skips what would have been culled), group collapse in paint order, and walk
//! counts that follow the visible groups rather than the child count.
use crate::groups::GROUP;
use crate::lod_tests::{lod, near, Op, Recorder};
use crate::tests::{node, scene};
use crate::{encode_prepared, EncodeOptions, EncodeStats, PaintScene, Prepared, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

/// A parent box (fill, optional clip, a stroke drawn after its children) with `count`
/// 8 × 6 children in a wrap grid of `columns` (pitch 10 × 8), then a 400 px sibling.
fn grid(count: usize, columns: usize, clip: bool, extra: impl Fn(usize) -> Value) -> PaintScene {
    let rows = count.div_ceil(columns) as f32;
    let (w, h) = (columns as f32 * 10.0, rows * 8.0);
    let mut nodes = vec![node(
        "p",
        None,
        "frame",
        [0.0, 0.0, w, h],
        json!({"fill": "#f0f0f0", "clip": clip, "stroke": {"color": ["#123", "#123", "#123", "#123"],
            "width": [1, 1, 1, 1], "align": "inside"}}),
    )];
    for i in 0..count {
        let (x, y) = ((i % columns) as f32 * 10.0, (i / columns) as f32 * 8.0);
        let mut n = node(
            &format!("c{i}"),
            Some("p"),
            "frame",
            [x, y, 8.0, 6.0],
            json!({"fill": format!("#{:02x}40{:02x}", (i * 37) % 256, (i * 11) % 256)}),
        );
        for (k, v) in extra(i).as_object().unwrap() {
            n[k] = v.clone();
        }
        nodes.push(n);
    }
    // The sibling is 400 px wide, so it never collapses in these tests.
    nodes.push(node(
        "s",
        None,
        "frame",
        [0.0, h, 400.0, 10.0],
        json!({"fill": "#00f"}),
    ));
    scene(nodes, f64::from(w), f64::from(h + 10.0))
}

fn record(
    s: &PaintScene,
    p: &Prepared,
    camera: Affine,
    o: EncodeOptions,
) -> (Vec<Op>, EncodeStats) {
    let mut r = Recorder::default();
    let stats = encode_prepared(&mut r, s, p, &mut Resources::new(), camera, o);
    (r.ops, stats)
}

fn pixels(s: &PaintScene, p: &Prepared, camera: Affine, o: EncodeOptions) -> Vec<u8> {
    let mut ctx = RenderContext::new(120, 90);
    encode_prepared(&mut ctx, s, p, &mut Resources::new(), camera, o);
    ctx.flush();
    let mut pixmap = Pixmap::new(120, 90);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

fn view(o: EncodeOptions) -> EncodeOptions {
    EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, 120.0, 90.0)),
        ..o
    }
}

#[test]
fn many_children_form_groups_of_groups_with_at_most_64_entries_per_level() {
    let s = grid(5000, 100, false, |_| json!({}));
    let p = Prepared::new(&s);
    // 5000 children: 79 runs of ≤ 64, then 2 groups of those runs.
    assert_eq!(p.groups.len(), 79 + 2);
    let top = p.groups.top(0, 5000).unwrap();
    assert_eq!(top.len(), 2);
    let mut members = 0;
    let mut stack: Vec<usize> = top.collect();
    while let Some(g) = stack.pop() {
        let span = p.groups.span(g);
        assert!(span.range().len() <= GROUP);
        if span.leaf {
            members += span.range().len();
        } else {
            stack.extend(span.range());
        }
    }
    assert_eq!(members, 5000, "every child in exactly one run");
    // At most 64 children: no groups.
    let s = grid(GROUP, 8, false, |_| json!({}));
    assert_eq!(Prepared::new(&s).groups.len(), 0);
}

#[test]
fn with_lod_off_groups_draw_exactly_what_the_ungrouped_walk_draws() {
    // Hidden, transparent and empty children, clips, and cameras that cut the grid.
    let extra = |i: usize| match i % 23 {
        0 => json!({"hidden": true}),
        1 => json!({"opacity": 0}),
        2 => json!({"bounds": {"x": 5000, "y": 5000, "width": 0, "height": 0}}),
        3 => json!({"shadow": [{"x": 30, "y": 0, "blur": 4, "spread": 0, "color": "#0008"}]}),
        _ => json!({}),
    };
    for clip in [false, true] {
        let s = grid(3000, 60, clip, extra);
        let (grouped, plain) = (
            Prepared::new(&s),
            Prepared::from_nodes_without_lod(&s.nodes),
        );
        assert!(grouped.groups.len() > 0 && plain.groups.len() == 0);
        for (scale, tx, ty) in [
            (1.0, 0.0, 0.0),
            (1.0, -200.0, -100.0),
            (0.37, -50.0, 0.0),
            (2.5, -1000.0, -600.0),
            (0.05, 10.0, 10.0),
        ] {
            let camera = Affine::translate((tx, ty)) * Affine::scale(scale);
            let o = view(EncodeOptions::default());
            let (a, sa) = record(&s, &grouped, camera, o);
            let (b, sb) = record(&s, &plain, camera, o);
            assert_eq!(a, b, "clip {clip} scale {scale}");
            assert_eq!(sa.nodes, sb.nodes);
            assert!(sa.visited <= sb.visited + sa.groups);
            assert_eq!(
                pixels(&s, &grouped, camera, o),
                pixels(&s, &plain, camera, o),
                "clip {clip} scale {scale}"
            );
        }
    }
}

#[test]
fn culling_tests_groups_first_so_the_walk_follows_the_visible_part() {
    // 200 × 200 children; the device sees about 12 × 11 of them.
    let s = grid(40_000, 200, false, |_| json!({}));
    let p = Prepared::new(&s);
    let (_, stats) = record(&s, &p, Affine::IDENTITY, view(EncodeOptions::default()));
    assert!(stats.nodes < 400, "{stats:?}");
    assert!(stats.visited < 2_000, "{stats:?}");
    let plain = Prepared::from_nodes_without_lod(&s.nodes);
    let (_, ungrouped) = record(&s, &plain, Affine::IDENTITY, view(EncodeOptions::default()));
    assert_eq!(ungrouped.visited, 40_002);
    assert_eq!(stats.nodes, ungrouped.nodes);
}

#[test]
fn a_group_below_the_threshold_is_one_rect_in_paint_order() {
    // 128 children in 4 columns: two runs of 64, each a 40 × 128 block. At scale 0.1 a
    // run is 4 × 12.8 device px and a child 0.8 px.
    let s = grid(128, 4, false, |_| json!({}));
    let p = Prepared::new(&s);
    let camera = Affine::scale(0.1);
    let (ops, stats) = record(&s, &p, camera, view(lod(16.0, 0.1)));
    // Parent fill, the two runs as rects, the parent stroke, then the sibling.
    assert_eq!(ops.len(), 5, "{ops:?}");
    assert!(matches!(ops[0], Op::Path(_)), "{ops:?}");
    let Op::Rect(c0, r0) = ops[1] else {
        panic!("{ops:?}")
    };
    let Op::Rect(_, r1) = ops[2] else {
        panic!("{ops:?}")
    };
    assert!(
        matches!(ops[3], Op::Path(_)) && matches!(ops[4], Op::Path(_)),
        "{ops:?}"
    );
    assert!(
        (r0.y0 - 0.0).abs() < 1e-4 && (r0.y1 - 12.6).abs() < 1e-4,
        "{r0:?}"
    );
    assert!((r1.y0 - 12.8).abs() < 1e-4, "{r1:?}");
    assert_eq!((stats.collapsed, stats.groups, stats.nodes), (2, 2, 2));
    // The run's color: its children's colors by area (48 of 80 px² per cell covered).
    let colors: Vec<[f32; 4]> = (1..65)
        .map(|i| p.lod.color(i).premultiply().components)
        .collect();
    let share = 48.0 / 80.0 * (128.0 * 40.0) / (126.0 * 38.0) / 64.0;
    let mut want = [0.0f32; 4];
    for c in &colors {
        let a = c[3] * share;
        want = std::array::from_fn(|k| c[k] * share + want[k] * (1.0 - a));
    }
    let want = vello_common::peniko::Color::new([
        want[0] / want[3],
        want[1] / want[3],
        want[2] / want[3],
        want[3],
    ]);
    assert!(near(c0, want.to_rgba8().to_u8_array()), "{c0:?} {want:?}");
    // Above a run's size but below a child's, each child collapses on its own.
    let (ops, stats) = record(&s, &p, camera, view(lod(10.0, 0.1)));
    assert_eq!(stats.collapsed, 128, "{stats:?}");
    assert_eq!(ops.len(), 1 + 128 + 2);
    // Off: every child drawn in full.
    let (_, stats) = record(&s, &p, camera, view(lod(0.0, 0.1)));
    assert_eq!((stats.collapsed, stats.nodes), (0, 130));
}

#[test]
fn a_group_collapses_only_when_every_member_would() {
    // One child of each run is large: its run never collapses as a whole.
    let s = grid(128, 4, false, |i| {
        if i == 70 {
            json!({"bounds": {"x": 0, "y": 136, "width": 400, "height": 6}})
        } else {
            json!({})
        }
    });
    let p = Prepared::new(&s);
    let (_, stats) = record(&s, &p, Affine::scale(0.1), view(lod(16.0, 0.1)));
    // Run 1 collapses (1 rect); run 2 opens: 63 stand-ins and the large child drawn.
    assert_eq!(stats.collapsed, 1 + 63, "{stats:?}");
    assert_eq!(stats.nodes, 2 + 1, "{stats:?}");
}

#[test]
fn hidden_members_do_not_widen_a_group_and_nan_bounds_keep_it_tested() {
    // Run 1 (rows 0..16) has a hidden child placed in run 2's rows (16..32), the only
    // part the device sees: run 1 stays culled.
    let s = grid(128, 4, false, |i| match i {
        3 => json!({"hidden": true, "bounds": {"x": 0, "y": 200, "width": 8, "height": 6}}),
        _ => json!({}),
    });
    let p = Prepared::new(&s);
    let camera = Affine::translate((0.0, -130.0));
    let (_, stats) = record(&s, &p, camera, view(EncodeOptions::default()));
    // The parent, two runs (run 1 culled), run 2's 64 children and the sibling; run 1
    // widened by its hidden child would add its 64 children.
    assert_eq!((stats.visited, stats.groups), (68, 2), "{stats:?}");
    // A NaN coordinate: whether that child is visible depends on NaN propagation, so
    // its run is never culled and the child is tested like without groups.
    let mut s = grid(128, 4, false, |_| json!({}));
    s.nodes[4].bounds.x = f32::NAN;
    let p = Prepared::new(&s);
    let plain = Prepared::from_nodes_without_lod(&s.nodes);
    for camera in [Affine::IDENTITY, Affine::translate((0.0, -8950.0))] {
        let o = view(EncodeOptions::default());
        assert_eq!(record(&s, &p, camera, o).0, record(&s, &plain, camera, o).0);
    }
}
