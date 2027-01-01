//! Node level of detail: stand-in rects and colors, the collapse decision, paint order
//! with collapsed subtrees, and byte-identical pixels whenever nothing collapses.
use crate::tests::{node, scene};
use crate::{
    encode_prepared, EncodeOptions, EncodeStats, PaintScene, Prepared, Resources, StandIn,
};
use serde_json::{json, Value};
use vello_common::blurred_rounded_rect::BlurredCorners;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{BlendMode, Fill, ImageAlphaType};
use vello_cpu::{Pixmap, RenderContext};

/// One recorded painter call: a fill (path or rect) with its solid color, or a layer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Op {
    Path([u8; 4]),
    Rect([u8; 4], Rect),
    Blurred,
    Push,
    Pop,
}

/// Records fills with the solid color they were made with; everything else is ignored.
#[derive(Default)]
pub(crate) struct Recorder {
    pub ops: Vec<Op>,
    paint: [u8; 4],
    transform: Affine,
}

impl crate::Painter for Recorder {
    fn set_transform(&mut self, t: Affine) {
        self.transform = t;
    }
    fn set_paint(&mut self, paint: PaintType) {
        self.paint = match paint {
            PaintType::Solid(c) => c.to_rgba8().to_u8_array(),
            _ => [0; 4],
        };
    }
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, _: &BezPath) {
        self.ops.push(Op::Path(self.paint));
    }
    fn fill_rect(&mut self, rect: &Rect) {
        let device = self.transform.transform_rect_bbox(*rect);
        self.ops.push(Op::Rect(self.paint, device));
    }
    fn fill_blurred_rounded_rect_in(
        &mut self,
        _: &BezPath,
        _: &Rect,
        _: BlurredCorners,
        _: f32,
        _: bool,
    ) {
        self.ops.push(Op::Blurred);
    }
    fn push_clip_layer(&mut self, _: &BezPath) {
        self.ops.push(Op::Push);
    }
    fn push_opacity_layer(&mut self, _: f32) {
        self.ops.push(Op::Push);
    }
    fn push_blend_layer(&mut self, _: BlendMode, _: f32) {
        self.ops.push(Op::Push);
    }
    fn push_filter_layer(&mut self, _: Filter) {
        self.ops.push(Op::Push);
    }
    fn push_faint_filter_layer(&mut self, _: Filter, _: f32) {
        self.ops.push(Op::Push);
    }
    fn pop_layer(&mut self) {
        self.ops.push(Op::Pop);
    }
}

pub(crate) fn lod(px: f64, scale: f64) -> EncodeOptions {
    EncodeOptions {
        collapse_below_px: px,
        lod_scale: scale,
        ..EncodeOptions::default()
    }
}

/// [`lod`] with own-fill stand-ins, so each recorded color names its node.
pub(crate) fn own(px: f64, scale: f64) -> EncodeOptions {
    EncodeOptions {
        stand_in: StandIn::OwnFill,
        ..lod(px, scale)
    }
}

/// Node `i`'s coverage color as RGBA8.
fn coverage(s: &PaintScene, i: usize) -> [u8; 4] {
    Prepared::new(s).lod.color(i).to_rgba8().to_u8_array()
}

pub(crate) fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
}

#[test]
fn coverage_colors_average_paint_by_area_in_paint_order() {
    let half = [0.0, 0.0, 50.0, 100.0];
    let box_ = [0.0, 0.0, 100.0, 100.0];
    let red = json!({"fill": "#ff0000"});
    // A blue child over the left half of a red box.
    let s = scene(
        vec![
            node("a", None, "frame", box_, red.clone()),
            node("b", Some("a"), "frame", half, json!({"fill": "#0000ff"})),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [128, 0, 128, 255]),
        "{:?}",
        coverage(&s, 0)
    );
    // A transparent group: the child covers half the rect, so alpha is one half.
    let s = scene(
        vec![
            node("a", None, "frame", box_, json!({})),
            node("b", Some("a"), "frame", half, json!({"fill": "#0000ff"})),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [0, 0, 255, 128]),
        "{:?}",
        coverage(&s, 0)
    );
    // Children side by side add up: two halves cover the whole rect (alpha 1, not
    // the 0.75 of compositing each by its share), then over the own paint.
    let s = scene(
        vec![
            node("a", None, "frame", box_, json!({"fill": "#ff000080"})),
            node("b", Some("a"), "frame", half, json!({"fill": "#0000ff"})),
            node(
                "c",
                Some("a"),
                "frame",
                [50.0, 0.0, 50.0, 100.0],
                json!({"fill": "#00ff00"}),
            ),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [0, 128, 128, 255]),
        "{:?}",
        coverage(&s, 0)
    );
    // Stacked children: the later one composites over the earlier one.
    let s = scene(
        vec![
            node("a", None, "frame", box_, json!({})),
            node("b", Some("a"), "frame", box_, json!({"fill": "#0000ff"})),
            node("c", Some("a"), "frame", box_, json!({"fill": "#00ff00"})),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [0, 255, 0, 255]),
        "{:?}",
        coverage(&s, 0)
    );
    // Node opacity, a gradient as the mean of its stops, an image as the gray.
    let gradient = json!({"type": "linear", "angle": 90, "stops": [[0, "#000"], [1, "#fff"]]});
    let s = scene(
        vec![
            node(
                "a",
                None,
                "frame",
                box_,
                json!({"fill": "#00ff00", "opacity": 0.5}),
            ),
            node("b", None, "frame", box_, json!({"fill": gradient})),
            node("c", None, "image", box_, json!({"assetId": "x"})),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [0, 255, 0, 128]),
        "{:?}",
        coverage(&s, 0)
    );
    assert!(
        near(coverage(&s, 1), [128, 128, 128, 255]),
        "{:?}",
        coverage(&s, 1)
    );
    let gray = crate::lod::IMAGE_STAND_IN.to_rgba8().to_u8_array();
    assert_eq!(coverage(&s, 2), gray);
    // A box with a paint of another kind has one too, and is not empty.
    let conic = json!({"type": "conic", "stops": [[0, "#000"], [1, "#fff"]]});
    let photo = json!({"type": "image", "assetId": "x", "fit": "tile"});
    for (paint, expected) in [(conic, [128, 128, 128, 255]), (photo, gray)] {
        let look = json!({"fill": "transparent", "extraFills": [paint]});
        let s = scene(vec![node("a", None, "frame", box_, look)], 100.0, 100.0);
        assert!(near(coverage(&s, 0), expected), "{:?}", coverage(&s, 0));
        let own = crate::lod::own_fill(&Prepared::new(&s), 0, &s.nodes[0]);
        assert!(near(own.to_rgba8().to_u8_array(), expected), "{own:?}");
    }
    // Text: one bar of 100 × 0.55 · 16 px at 40% over a 100 × 20 box.
    let lines = json!([{"text": "Hi", "x": 0, "y": 16, "width": 100}]);
    let s = scene(
        vec![node(
            "t",
            None,
            "text",
            [0.0, 0.0, 100.0, 20.0],
            json!({"fill": "#000000", "lines": lines, "fontId": "f"}),
        )],
        100.0,
        20.0,
    );
    let alpha = (0.4 * 100.0 * 8.8 / 2000.0 * 255.0_f64).round() as u8;
    assert!(
        near(coverage(&s, 0), [0, 0, 0, alpha]),
        "{:?}",
        coverage(&s, 0)
    );
    // A clipped child counts only inside the clip; a hidden one not at all.
    let s = scene(
        vec![
            node("a", None, "frame", box_, json!({"clip": true})),
            node(
                "b",
                Some("a"),
                "frame",
                [50.0, 0.0, 100.0, 100.0],
                json!({"fill": "#f00"}),
            ),
            node(
                "c",
                Some("a"),
                "frame",
                box_,
                json!({"fill": "#0f0", "hidden": true}),
            ),
        ],
        100.0,
        100.0,
    );
    assert!(
        near(coverage(&s, 0), [255, 0, 0, 128]),
        "{:?}",
        coverage(&s, 0)
    );
    // A stroke ring: 100² − 80² of 100² is 36% black over the white box.
    let stroke = json!({"color": ["#000", "#000", "#000", "#000"],
        "width": [10, 10, 10, 10], "align": "inside"});
    let s = scene(
        vec![node(
            "a",
            None,
            "frame",
            box_,
            json!({"fill": "#fff", "stroke": stroke}),
        )],
        100.0,
        100.0,
    );
    let gray = (0.64f64 * 255.0).round() as u8;
    assert!(
        near(coverage(&s, 0), [gray, gray, gray, 255]),
        "{:?}",
        coverage(&s, 0)
    );
}

pub(crate) fn record(s: &PaintScene, prepared: &Prepared, scale: f64, o: EncodeOptions) -> Vec<Op> {
    let mut r = Recorder::default();
    let camera = Affine::scale(scale);
    encode_prepared(&mut r, s, prepared, &mut Resources::new(), camera, o);
    r.ops
}

#[test]
fn stand_in_rects_union_descendants_clipped_by_clipping_ancestors() {
    let s = scene(
        vec![
            node("a", None, "frame", [0.0, 0.0, 100.0, 50.0], json!({})),
            node("b", Some("a"), "frame", [80.0, 40.0, 60.0, 30.0], json!({})),
            node(
                "c",
                None,
                "frame",
                [0.0, 100.0, 50.0, 50.0],
                json!({"clip": true}),
            ),
            node(
                "d",
                Some("c"),
                "frame",
                [40.0, 140.0, 100.0, 100.0],
                json!({}),
            ),
            node(
                "e",
                Some("a"),
                "frame",
                [0.0, 0.0, 900.0, 900.0],
                json!({"hidden": true}),
            ),
            node("f", None, "frame", [5.0, 5.0, 0.0, 0.0], json!({})),
        ],
        200.0,
        300.0,
    );
    let p = Prepared::new(&s);
    assert_eq!(
        p.lod.rect(0),
        [0.0, 0.0, 140.0, 70.0],
        "own ∪ child, hidden left out"
    );
    assert_eq!(p.lod.longest(0), 140.0);
    assert_eq!(p.lod.rect(2), [0.0, 100.0, 50.0, 150.0], "clipped child");
    assert_eq!(p.lod.rect(4), [0.0; 4], "hidden");
    assert_eq!(p.lod.rect(5), [0.0; 4], "empty");
}

#[test]
fn a_subtree_below_the_threshold_is_one_rect_and_its_children_are_not_visited() {
    let s = scene(
        vec![
            node(
                "a",
                None,
                "frame",
                [0.0, 0.0, 100.0, 50.0],
                json!({"fill": "#ff0000"}),
            ),
            node(
                "b",
                Some("a"),
                "frame",
                [10.0, 10.0, 20.0, 20.0],
                json!({"fill": "#00ff00"}),
            ),
            node(
                "c",
                Some("b"),
                "frame",
                [12.0, 12.0, 5.0, 5.0],
                json!({"fill": "#0000ff"}),
            ),
        ],
        100.0,
        50.0,
    );
    let p = Prepared::new(&s);
    // 100 scene px at 0.1 = 10 device px: below 12, so everything is one rect.
    let mut r = Recorder::default();
    let stats = encode_prepared(
        &mut r,
        &s,
        &p,
        &mut Resources::new(),
        Affine::scale(0.1),
        own(12.0, 0.1),
    );
    assert_eq!(
        r.ops,
        vec![Op::Rect([255, 0, 0, 255], Rect::new(0.0, 0.0, 10.0, 5.0))]
    );
    assert_eq!((stats.visited, stats.nodes, stats.collapsed), (1, 0, 1));
    // At 8 px the root is drawn and its 2-device-px child collapses.
    let ops = record(&s, &p, 0.1, own(8.0, 0.1));
    assert_eq!(ops.len(), 2, "{ops:?}");
    assert_eq!(ops[0], Op::Path([255, 0, 0, 255]));
    assert!(matches!(ops[1], Op::Rect([0, 255, 0, 255], _)), "{ops:?}");
    // The decision reads the band scale, not the camera's.
    assert_eq!(record(&s, &p, 0.1, lod(8.0, 1.0)).len(), 3);
    // Without a band scale the camera's is used.
    assert_eq!(record(&s, &p, 0.1, lod(12.0, 0.0)).len(), 1);
    // Off: every node drawn.
    assert_eq!(record(&s, &p, 0.1, lod(0.0, 0.1)).len(), 3);
}

/// A small deterministic generator (xorshift), so property tests need no dependency.
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Uniform in `[lo, hi)`.
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.range(0.0, 1.0) < p
    }
}

/// Nested boxes with unique opaque fills (the low byte of red/green/blue is the node
/// index), random clips, radii, strokes, shadows, opacity and hidden nodes.
pub(crate) fn random_nodes(rng: &mut Rng, count: usize, unique_fills: bool) -> Vec<Value> {
    let mut nodes: Vec<Value> = Vec::new();
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for i in 0..count {
        let parent = (i > 0 && rng.chance(0.85)).then(|| rng.next() as usize % i);
        let [px, py, pw, ph] = parent.map_or([0.0, 0.0, 400.0, 300.0], |p| boxes[p]);
        let w = rng.range(0.1, 0.9) * pw + 1.0;
        let h = rng.range(0.1, 0.9) * ph + 1.0;
        // Children may stick out of their parent, so clips matter.
        let x = px + rng.range(-0.2, 1.0) * pw;
        let y = py + rng.range(-0.2, 1.0) * ph;
        boxes.push([x, y, w, h]);
        let fill = if unique_fills {
            format!(
                "#{:02x}{:02x}{:02x}",
                i % 256,
                (i * 7) % 256,
                (i * 13) % 256
            )
        } else {
            format!(
                "#{:06x}{:02x}",
                rng.next() % 0x100_0000,
                128 + rng.next() % 128
            )
        };
        let mut extra = json!({
            "fill": fill,
            "clip": !unique_fills && rng.chance(0.4),
            "radius": if rng.chance(0.3) { rng.range(0.0, 12.0) } else { 0.0 },
        });
        if !unique_fills {
            if rng.chance(0.2) {
                extra["opacity"] = json!(rng.range(0.3, 1.0));
            }
            if rng.chance(0.2) {
                extra["stroke"] = json!({"color": ["#123", "#456", "#789", "#abc"],
                    "width": [1, 2, 1, 2], "align": "inside"});
            }
            if rng.chance(0.1) {
                extra["shadow"] =
                    json!([{"x": 2, "y": 2, "blur": 4, "spread": 0, "color": "#0006"}]);
            }
            if rng.chance(0.05) {
                extra["hidden"] = json!(true);
            }
        }
        let id = format!("n{i}");
        let parent = parent.map(|p| format!("n{p}"));
        let b = [x as f32, y as f32, w as f32, h as f32];
        nodes.push(node(&id, parent.as_deref(), "frame", b, extra));
    }
    nodes
}

#[test]
fn paint_order_is_kept_when_subtrees_collapse() {
    let (mut collapsed_roots, mut skipped) = (0, 0);
    for seed in 0..20 {
        let mut rng = Rng::new(seed);
        let s = scene(random_nodes(&mut rng, 60, true), 400.0, 300.0);
        let p = Prepared::new(&s);
        let scale = rng.range(0.02, 0.4);
        let px = rng.range(2.0, 40.0);
        let full = record(&s, &p, scale, EncodeOptions::default());
        let collapsed = record(&s, &p, scale, own(px, scale));
        // Expected: the full order without the descendants of collapsed roots (each
        // node's color is unique, and a collapsed root keeps its own fill's color).
        let mut skip = vec![false; s.nodes.len()];
        let mut roots = Vec::new();
        mark(&p, &p.roots, scale, px, false, &mut skip, &mut roots);
        collapsed_roots += roots.len();
        skipped += skip.iter().filter(|&&s| s).count();
        let color = |i: usize| {
            let c = crate::color::parse(s.nodes[i].fill.as_solid()).unwrap();
            c.to_rgba8().to_u8_array()
        };
        let dropped: Vec<[u8; 4]> = (0..s.nodes.len()).filter(|&i| skip[i]).map(color).collect();
        let expected: Vec<[u8; 4]> = fills(&full)
            .into_iter()
            .filter(|c| !dropped.contains(c))
            .collect();
        assert_eq!(fills(&collapsed), expected, "seed {seed}");
        for &i in &roots {
            let rect = collapsed
                .iter()
                .any(|op| matches!(op, Op::Rect(c, _) if *c == color(i)));
            assert!(rect, "seed {seed}: stand-in of n{i} is a rect");
        }
    }
    assert!(
        collapsed_roots > 20 && skipped > 100,
        "{collapsed_roots} {skipped}"
    );
}

/// Marks nodes under a collapsed root (`skip`) and lists the collapsed roots.
fn mark(
    p: &Prepared,
    list: &[usize],
    scale: f64,
    px: f64,
    under: bool,
    skip: &mut [bool],
    roots: &mut Vec<usize>,
) {
    for &i in list {
        skip[i] = under;
        let collapse = !under && f64::from(p.lod.longest(i)) * scale < px;
        if collapse {
            roots.push(i);
        }
        mark(p, &p.children[i], scale, px, under || collapse, skip, roots);
    }
}

fn fills(ops: &[Op]) -> Vec<[u8; 4]> {
    ops.iter()
        .filter_map(|op| match op {
            Op::Path(c) | Op::Rect(c, _) => Some(*c),
            _ => None,
        })
        .collect()
}

pub(crate) fn pixels(s: &PaintScene, p: &Prepared, camera: Affine, o: EncodeOptions) -> Vec<u8> {
    let mut ctx = RenderContext::new(200, 150);
    let _: EncodeStats = encode_prepared(&mut ctx, s, p, &mut Resources::new(), camera, o);
    ctx.flush();
    let mut pixmap = Pixmap::new(200, 150);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::Alpha)
}

#[test]
fn pixels_are_byte_identical_when_nothing_is_below_the_threshold() {
    for seed in 0..12 {
        let mut rng = Rng::new(100 + seed);
        let s = scene(random_nodes(&mut rng, 80, false), 400.0, 300.0);
        let p = Prepared::new(&s);
        let scale = rng.range(0.3, 2.0);
        let camera = Affine::translate((rng.range(-40.0, 10.0), rng.range(-40.0, 10.0)))
            * Affine::scale(scale);
        // Hidden nodes have a zero longest side; they would make the threshold 0 (off).
        let smallest = (0..s.nodes.len())
            .map(|i| f64::from(p.lod.longest(i)) * scale)
            .filter(|&v| v > 0.0)
            .fold(f64::INFINITY, f64::min);
        assert!(smallest > 0.0 && smallest.is_finite(), "seed {seed}");
        let off = pixels(&s, &p, camera, EncodeOptions::default());
        // Just under the smallest on-screen stand-in: the option is on, nothing collapses.
        let o = lod(smallest * 0.999, scale);
        let mut r = Recorder::default();
        let stats = encode_prepared(&mut r, &s, &p, &mut Resources::new(), camera, o);
        assert_eq!(stats.collapsed, 0, "seed {seed}");
        let on = pixels(&s, &p, camera, o);
        assert!(off == on, "seed {seed}");
    }
}

#[test]
fn the_stand_in_rect_is_drawn_without_a_path() {
    let s = scene(
        vec![node(
            "a",
            None,
            "frame",
            [0.0, 0.0, 40.0, 40.0],
            json!({"fill": "#336699", "radius": 8}),
        )],
        40.0,
        40.0,
    );
    let p = Prepared::new(&s);
    let ops = record(&s, &p, 0.1, lod(8.0, 0.1));
    let rect = Rect::new(0.0, 0.0, 4.0, 4.0);
    assert_eq!(ops, vec![Op::Rect([0x33, 0x66, 0x99, 255], rect)]);
}

#[test]
fn a_clip_is_free_only_when_every_child_paints_inside_its_shape() {
    let clip = json!({"clip": true, "fill": "#fff"});
    let rounded = json!({"clip": true, "fill": "#fff", "radius": 10});
    let child = json!({"fill": "#f00"});
    let s = scene(
        vec![
            node("a", None, "frame", [0.0, 0.0, 100.0, 100.0], clip.clone()),
            node(
                "a1",
                Some("a"),
                "frame",
                [10.0, 10.0, 80.0, 80.0],
                child.clone(),
            ),
            node("b", None, "frame", [0.0, 0.0, 100.0, 100.0], clip.clone()),
            node(
                "b1",
                Some("b"),
                "frame",
                [50.0, 50.0, 80.0, 20.0],
                child.clone(),
            ),
            node(
                "c",
                None,
                "frame",
                [0.0, 0.0, 100.0, 100.0],
                rounded.clone(),
            ),
            node(
                "c1",
                Some("c"),
                "frame",
                [0.0, 0.0, 20.0, 20.0],
                child.clone(),
            ),
            node("d", None, "frame", [0.0, 0.0, 100.0, 100.0], rounded),
            node(
                "d1",
                Some("d"),
                "frame",
                [3.0, 3.0, 94.0, 94.0],
                child.clone(),
            ),
            node(
                "e",
                None,
                "frame",
                [0.0, 0.0, 100.0, 100.0],
                json!({"fill": "#fff"}),
            ),
            node(
                "e1",
                Some("e"),
                "frame",
                [10.0, 10.0, 10.0, 10.0],
                child.clone(),
            ),
            node("f", None, "frame", [0.0, 0.0, 100.0, 100.0], clip),
            node(
                "f1",
                Some("f"),
                "frame",
                [-50.0, 0.0, 10.0, 10.0],
                json!({"hidden": true}),
            ),
        ],
        100.0,
        100.0,
    );
    let p = Prepared::new(&s);
    let free: Vec<bool> = (0..s.nodes.len()).map(|i| p.lod.clip_free(i)).collect();
    // a: inside; b: sticks out; c: in the rounded corner; d: inside the rounded box
    // (3 px in, radius 10: the corner point is 9.9 px from the arc center); e: no clip;
    // f: only a hidden child sticks out.
    assert_eq!(
        [free[0], free[2], free[4], free[6], free[8], free[10]],
        [true, false, false, true, false, true]
    );
    let layers = |o: EncodeOptions| {
        let ops = record(&s, &p, 1.0, o);
        ops.iter().filter(|op| **op == Op::Push).count()
    };
    let elide = EncodeOptions {
        elide_clips: true,
        ..EncodeOptions::default()
    };
    assert_eq!(layers(EncodeOptions::default()), 5, "a, b, c, d, f");
    assert_eq!(layers(elide), 2, "b and c keep their clip");
}

/// Its letters are on the path, wherever the box is.
#[test]
fn the_stand_in_of_a_text_is_where_its_path_leads() {
    let bounds = json!({"x":-10,"y":30,"width":800,"height":0});
    let path = json!({"path":"M-10 30h800","offset":0,"bounds":bounds});
    let text = |more: Value| {
        let mut look = json!({"fontId":"noto","fontSize":20,"fill":"#ff0000","textPath":path,
            "lines":[{"text":"a","x":0,"y":20,"width":760}]});
        look.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        Prepared::new(&scene(
            vec![node("t", None, "text", [20.0, 20.0, 60.0, 40.0], look)],
            900.0,
            100.0,
        ))
    };
    // From 10 to 770 along it and 11 px high; the box reaches from 20 to 60.
    let prepared = text(json!({}));
    assert_eq!(prepared.lod.rect(0), [10.0, 20.0, 770.0, 60.0]);
    let [.., alpha] = prepared.lod.color(0).to_rgba8().to_u8_array();
    let expected = 255.0 * 0.4 * (760.0 * 11.0) / (760.0 * 40.0);
    assert!(
        (f64::from(alpha) - expected).abs() <= 1.0,
        "{alpha} {expected}"
    );
    // One that begins far beyond the end has nothing there.
    let mut beyond = path.clone();
    beyond["offset"] = json!(5000);
    let prepared = text(json!({"textPath":beyond}));
    assert_eq!(prepared.lod.rect(0), [20.0, 20.0, 80.0, 60.0]);
    assert_eq!(prepared.lod.premul(0), [0.0; 4]);
}

/// Bars and stand-ins show what is more to see than the letters, and nothing of a usual underline.
#[test]
fn a_marker_does_not_vanish_with_its_letters() {
    let shown = |fill: &str, decoration: Value| {
        let look = json!({"fontId":"noto","fontSize":16,"fill":fill,"decoration":decoration,
            "lines":[{"text":"a","x":0,"y":16,"width":100}]});
        scene(
            vec![node("t", None, "text", [0.0, 0.0, 100.0, 20.0], look)],
            100.0,
            20.0,
        )
    };
    let mut resources = crate::direct_random_tests::resources();
    let mut bars = |s: &PaintScene| {
        let mut recorder = Recorder::default();
        let options = EncodeOptions {
            greek_below_px: 100.0,
            ..EncodeOptions::default()
        };
        encode_prepared(
            &mut recorder,
            s,
            &Prepared::new(s),
            &mut resources,
            Affine::IDENTITY,
            options,
        );
        recorder.ops
    };
    let letters = Op::Rect([0, 0, 0, 102], Rect::new(0.0, 16.0 - 8.8, 100.0, 16.0));
    let is_near = |op: &Op, color: [u8; 4], rect: Rect| match op {
        Op::Rect(own, at) => {
            near(*own, color)
                && (at.origin() - rect.origin()).hypot() < 1e-4
                && (at.size() - rect.size()).to_vec2().hypot() < 1e-4
        }
        _ => false,
    };
    let is_letters = |op: &Op| {
        let Op::Rect(color, rect) = &letters else {
            return false;
        };
        is_near(op, *color, *rect)
    };
    for usual in [
        json!({"line":"underline","offset":1,"thickness":1}),
        json!({"line":"underline","offset":1,"thickness":3,"style":"wavy"}),
    ] {
        let s = shown("#000000", usual);
        assert!(matches!(&bars(&s)[..], [one] if is_letters(one)));
        assert_eq!(coverage(&s, 0)[..3], [0, 0, 0]);
    }
    let marker = json!({"line":"underline","offset":-13,"thickness":16,"color":"#ffd400"});
    let yellow = Rect::new(0.0, 3.0, 100.0, 19.0);
    let s = shown("#000000", marker.clone());
    let [under, over] = &bars(&s)[..] else {
        panic!("two bars")
    };
    assert!(is_near(under, [255, 212, 0, 255], yellow) && is_letters(over));
    let [r, g, b, a] = coverage(&s, 0);
    assert!(
        r > 150 && g > 120 && b == 0 && a > 190,
        "{:?}",
        [r, g, b, a]
    );
    // Of a text that is not seen itself it is all there is.
    let s = shown("transparent", marker);
    assert!(matches!(&bars(&s)[..], [one] if is_near(one, [255, 212, 0, 255], yellow)));
    assert!(
        near(coverage(&s, 0), [255, 212, 0, 204]),
        "{:?}",
        coverage(&s, 0)
    );
    // Dots cover half of their line, and a strike-through is over the letters.
    let dots =
        json!({"line":"line-through","offset":-6,"thickness":2,"style":"dotted","color":"#ff0000"});
    let s = shown("#000000", dots);
    let [letters, over] = &bars(&s)[..] else {
        panic!("two bars")
    };
    assert!(
        is_letters(letters) && is_near(over, [255, 0, 0, 128], Rect::new(0.0, 10.0, 100.0, 12.0))
    );
    // A thick line in the color of the text.
    let s = shown(
        "#000000",
        json!({"line":"underline","offset":2,"thickness":8}),
    );
    assert_eq!(bars(&s).len(), 2);
}

/// An underline may be far out of the box of its text.
#[test]
fn a_marker_under_the_box_is_in_the_stand_in() {
    let of = |decoration: Value| {
        let look = json!({"fontId":"noto","fontSize":32,"fill":"#000000","decoration":decoration,
            "lines":[{"text":"a","x":0,"y":31,"width":200}]});
        let text = node("t", None, "text", [10.0, 20.0, 220.0, 40.0], look);
        Prepared::new(&scene(vec![text], 300.0, 100.0))
    };
    let red = json!({"line":"underline","offset":10,"thickness":10,"color":"#ff0000"});
    let prepared = of(red);
    assert_eq!(prepared.lod.rect(0), [10.0, 20.0, 230.0, 71.0]);
    let [r, .., a] = prepared.lod.premul(0);
    // The bar of the letters is over the box, as it is over an underline in it.
    let share = |ink: f32| ink / (220.0 * 51.0);
    let expected = share(200.0 * 10.0) * (1.0 - share(0.4 * 200.0 * 17.6));
    assert!((r - expected).abs() < 1e-3 && a > r, "{r} {a} {expected}");
    // What bars leave out does not count here either: plain designs keep their stand-ins.
    for usual in [
        json!({"line":"underline","offset":30,"thickness":3}),
        json!({"line":"underline","offset":4,"thickness":6,"style":"wavy"}),
    ] {
        assert_eq!(of(usual).lod.rect(0), [10.0, 20.0, 230.0, 60.0]);
    }
}

/// The line around hollow letters is not around their underline, which is as little there as their fill.
#[test]
fn the_bar_of_a_dressed_underline_has_the_paint_of_the_fill() {
    let hollow = json!("#ffffff00");
    let sweep = json!({"type":"linear","stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let mut resources = crate::direct_random_tests::resources();
    let mut bars = |fill: &Value, color: Value| {
        let look = json!({"fontId":"noto","fontSize":16,"fill":fill,
            "textStroke":{"paint":"#00aa00","width":2,"align":"center"},
            "decoration":{"line":"underline","offset":2,"thickness":8,"color":color},
            "lines":[{"text":"a","x":0,"y":16,"width":100}]});
        let text = node("t", None, "text", [0.0, 0.0, 100.0, 30.0], look);
        let s = scene(vec![text], 100.0, 30.0);
        let mut recorder = Recorder::default();
        let options = EncodeOptions {
            greek_below_px: 100.0,
            ..EncodeOptions::default()
        };
        let prepared = Prepared::new(&s);
        encode_prepared(
            &mut recorder,
            &s,
            &prepared,
            &mut resources,
            Affine::IDENTITY,
            options,
        );
        let colors = recorder.ops.iter().map(|op| match op {
            Op::Rect(color, _) => *color,
            op => panic!("{op:?}"),
        });
        (colors.collect::<Vec<_>>(), coverage(&s, 0))
    };
    let (own, all) = bars(&hollow, Value::Null);
    assert!(matches!(own[..], [[0, 170, 0, 255]]), "{own:?}");
    assert!(all[1] == 170 && all[0] == 0 && all[2] == 0, "{all:?}");
    let (own, all) = bars(&hollow, json!("#ffd400"));
    assert!(
        matches!(own[..], [[255, 212, 0, 255], [0, 170, 0, 255]]),
        "{own:?}"
    );
    assert!(all[0] > 80, "{all:?}");
    let (own, _) = bars(&sweep, Value::Null);
    // The line is so wide that nothing is seen of the fill in the letters.
    let [[0, 170, 0, 255], [r, g, b, 255]] = own[..] else {
        panic!("{own:?}");
    };
    assert!(r > 100 && g < 20 && b > 100, "{own:?}");
}
