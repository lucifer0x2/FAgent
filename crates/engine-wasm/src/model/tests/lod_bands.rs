//! Flicker test for node level of detail (Task 52 phase 2): over 300 device scales from
//! Fit to 100%, through the engine `draw` (bands, ramp and gate of `View::lod`), the set of
//! collapsed subtrees changes only at a band edge, and only towards more detail: a node
//! drawn in full never collapses again and a stand-in never disappears under a collapsed
//! ancestor while zooming in.
use super::*;
use fagent_paint_vello::vello_common::blurred_rounded_rect::BlurredCorners;
use fagent_paint_vello::vello_common::filter_effects::Filter;
use fagent_paint_vello::vello_common::kurbo::{Affine, BezPath, Rect};
use fagent_paint_vello::vello_common::paint::PaintType;
use fagent_paint_vello::vello_common::peniko::{BlendMode, Fill};
use fagent_paint_vello::{Painter, StandIn};
use std::collections::HashMap;

const FRAME: (f64, f64) = (1440.0, 900.0);
const COLUMNS: usize = 32;
const FRAMES: usize = 32;
const GAP: f64 = 200.0;
/// The board is fitted into this device (DPR 1), then zoomed to 100%.
const SCREEN: (f64, f64) = (1920.0, 1080.0);
const STEPS: usize = 300;

/// How a node was drawn: under a collapsed ancestor or hidden (nothing), as its
/// stand-in, or in full. Zooming in may only move a node up this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Drawn {
    Nothing,
    StandIn,
    Full,
}

/// Records which colors were filled as paths (full nodes) and as rects (stand-ins).
#[derive(Default)]
struct Recorder {
    paint: Option<[u8; 4]>,
    paths: Vec<[u8; 4]>,
    rects: Vec<[u8; 4]>,
}

impl Painter for Recorder {
    fn set_transform(&mut self, _: Affine) {}
    fn set_paint(&mut self, paint: PaintType) {
        self.paint = match paint {
            PaintType::Solid(c) => Some(c.to_rgba8().to_u8_array()),
            _ => None,
        };
    }
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, _: &BezPath) {
        self.paths.extend(self.paint);
    }
    fn fill_rect(&mut self, _: &Rect) {
        self.rects.extend(self.paint);
    }
    fn fill_blurred_rounded_rect_in(
        &mut self,
        _: &BezPath,
        _: &Rect,
        _: BlurredCorners,
        _: f32,
        _: bool,
    ) {
        panic!("the fixture has no shadows");
    }
    fn push_clip_layer(&mut self, _: &BezPath) {}
    fn push_opacity_layer(&mut self, _: f32) {}
    fn push_blend_layer(&mut self, _: BlendMode, _: f32) {}
    fn push_filter_layer(&mut self, _: Filter) {}
    fn push_faint_filter_layer(&mut self, _: Filter, _: f32) {}
    fn pop_layer(&mut self) {}
}

/// xorshift: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Every node's unique opaque fill: `index` through an odd multiplier mod 2^24.
fn color(index: usize) -> [u8; 4] {
    let v = (index as u32 + 1).wrapping_mul(7_919) & 0xff_ffff;
    let [_, r, g, b] = v.to_be_bytes();
    [r, g, b, 255]
}

/// One frame of nested boxes whose sizes shrink geometrically from 1440 px to about
/// 1 px (so subtrees cross the threshold in many bands); clips, radii and hidden nodes,
/// only solid opaque fills (no strokes, shadows, text or opacity: each fill identifies
/// its node). Returns the scene JSON; `next` numbers the nodes across frames.
fn frame_scene(rng: &mut Rng, id: &str, next: &mut usize) -> String {
    let hex = |c: [u8; 4]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let base = json!({"lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24,
        "assetId": null, "fit": "contain", "opacity": 1, "crop": null});
    let mut nodes = Vec::new();
    // (scene id, x, y, w, h, depth)
    let mut stack = vec![(
        format!("{id}-root"),
        None::<String>,
        0.0,
        0.0,
        FRAME.0,
        FRAME.1,
        0,
    )];
    while let Some((node, parent, x, y, w, h, depth)) = stack.pop() {
        let mut n = base.clone();
        n["id"] = json!(node);
        n["parentId"] = json!(parent);
        n["kind"] = json!("frame");
        n["bounds"] = json!({"x": x, "y": y, "width": w, "height": h});
        n["clip"] = json!(depth == 0 || rng.range(0.0, 1.0) < 0.4);
        n["radius"] = json!(if rng.range(0.0, 1.0) < 0.3 {
            w.min(h) * 0.1
        } else {
            0.0
        });
        n["fill"] = json!(hex(color(*next)));
        if depth > 0 && rng.range(0.0, 1.0) < 0.04 {
            n["hidden"] = json!(true);
        }
        *next += 1;
        nodes.push(n);
        if depth < 7 && w > 2.0 {
            for c in 0..(1 + rng.next() % 3) {
                let f = rng.range(0.2, 0.45);
                let (cw, ch) = (w * f, h * rng.range(0.2, 0.45));
                let cx = x + rng.range(-0.05, 1.0 - f) * w;
                let cy = y + rng.range(-0.05, 0.6) * h;
                stack.push((
                    format!("{node}.{c}"),
                    Some(node.clone()),
                    cx,
                    cy,
                    cw,
                    ch,
                    depth + 1,
                ));
            }
        }
    }
    json!({
        "schemaVersion": 3, "coordinateSpace": "css-px",
        "provenance": {"projectId": "bands", "revision": 1, "frameId": id,
            "viewport": {"width": FRAME.0, "height": FRAME.1}, "theme": "default",
            "state": "default", "sceneVersion": "test", "rendererVersion": "test",
            "sourceSceneKey": id, "fontManifestHash": "", "assetManifestHash": ""},
        "nodes": nodes, "fonts": [], "assets": [], "diagnostics": []
    })
    .to_string()
}

/// The board and the number of nodes (colors `0..count`).
fn board() -> (Model, usize) {
    let mut rng = Rng(0x5eed_1a2b_3c4d_5e6f);
    let (mut model, mut layout, mut count) = (Model::new(), Vec::new(), 0);
    for f in 0..FRAMES {
        let id = format!("f{f}");
        model
            .insert_scene(&frame_scene(&mut rng, &id, &mut count))
            .unwrap();
        layout.push(Placement {
            id,
            x: (f % COLUMNS) as f64 * (FRAME.0 + GAP),
            y: (f / COLUMNS) as f64 * (FRAME.1 + GAP),
            width: FRAME.0,
            height: FRAME.1,
        });
    }
    model.set_layout(layout.clone());
    for p in &layout {
        assert!(model.commit(&p.id));
    }
    model.set_layout(layout);
    (model, count)
}

/// Per node how it was drawn at `scale` with threshold `px`; the whole board is in view.
fn drawn(
    model: &mut Model,
    index: &HashMap<[u8; 4], usize>,
    count: usize,
    scale: f64,
    px: f64,
) -> Vec<Drawn> {
    let cols = COLUMNS.min(FRAMES) as f64;
    let rows = FRAMES.div_ceil(COLUMNS) as f64;
    // Children may stick out of their parents (and frames) a little: a margin all round.
    let margin = 2.0 * GAP * scale;
    let view = View {
        scale,
        tx: margin,
        ty: margin,
        width: cols * (FRAME.0 + GAP) * scale + 2.0 * margin,
        height: rows * (FRAME.1 + GAP) * scale + 2.0 * margin,
        backdrop: Backdrop::None,
        collapse_below_px: px,
        stand_in: StandIn::OwnFill,
        ..View::default()
    };
    let mut rec = Recorder::default();
    let stats = draw(&mut rec, model, &view);
    assert_eq!(stats.culled, 0, "the whole board is in view");
    let mut out = vec![Drawn::Nothing; count];
    for (colors, state) in [(&rec.rects, Drawn::StandIn), (&rec.paths, Drawn::Full)] {
        for c in colors {
            let i = index[c];
            assert_eq!(out[i], Drawn::Nothing, "node {i} drawn twice at {scale}");
            out[i] = state;
        }
    }
    assert_eq!(
        rec.rects.len(),
        stats.collapsed,
        "every stand-in is one rect"
    );
    out
}

#[test]
fn collapsed_set_changes_only_at_band_edges_and_only_towards_detail() {
    let (mut model, count) = board();
    let index: HashMap<[u8; 4], usize> = (0..count).map(|i| (color(i), i)).collect();
    assert_eq!(index.len(), count, "unique fills");
    let cols = COLUMNS.min(FRAMES) as f64;
    let rows = FRAMES.div_ceil(COLUMNS) as f64;
    let fit =
        (SCREEN.0 / (cols * (FRAME.0 + GAP) - GAP)).min(SCREEN.1 / (rows * (FRAME.1 + GAP) - GAP));
    let band = |scale: f64| (2.0 * scale.log2()).floor();
    for px in [8.0, 32.0, 64.0, 128.0] {
        let mut last: Option<(f64, Vec<Drawn>)> = None;
        let (mut sets, mut collapsed_at_fit) = (1, 0);
        for k in 0..STEPS {
            let scale = fit * (1.0 / fit).powf(k as f64 / (STEPS - 1) as f64);
            let now = drawn(&mut model, &index, count, scale, px);
            let stand_ins = now.iter().filter(|&&d| d == Drawn::StandIn).count();
            if k == 0 {
                collapsed_at_fit = stand_ins;
            }
            if scale >= 0.5 {
                assert_eq!(
                    stand_ins, 0,
                    "{px} px at {scale}: nothing collapses at the gate"
                );
            }
            if let Some((before, prev)) = &last {
                if band(*before) == band(scale) {
                    assert!(
                        prev == &now,
                        "{px} px: set changed within a band at {scale}"
                    );
                } else if prev != &now {
                    sets += 1;
                }
                for (i, (a, b)) in prev.iter().zip(&now).enumerate() {
                    assert!(
                        a <= b,
                        "{px} px: node {i} went from {a:?} to {b:?} at {scale}"
                    );
                }
            }
            last = Some((scale, now));
        }
        assert!(collapsed_at_fit > 0, "{px} px collapses at Fit");
        assert!(sets >= 4, "{px} px: only {sets} distinct sets");
    }
}
