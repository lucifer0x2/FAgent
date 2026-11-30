//! Text level of detail (Task 53 phase 1) through the engine `draw`, over 300 device scales
//! from Fit to 100% on a board of text nodes: every "off" policy (and every policy where it
//! does not apply) records exactly the drawing calls of the default view; with `band` the
//! representation of each text node changes only at band edges and only towards detail.
use super::*;
use crate::draw::LOD_GATE_SCALE;
use crate::text_policy::TextPolicy;
use fagent_paint_vello::vello_common::filter_effects::Filter;
use fagent_paint_vello::vello_common::kurbo::{Affine, BezPath, PathEl, Rect};
use fagent_paint_vello::vello_common::paint::PaintType;
use fagent_paint_vello::vello_common::peniko::Fill;
use fagent_paint_vello::Painter;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

const FRAME: (f64, f64) = (600.0, 400.0);
const FRAMES: usize = 20;
const GAP: f64 = 200.0;
const SCREEN: (f64, f64) = (1920.0, 1080.0);
const STEPS: usize = 300;
/// Greeking crosses 4 px between Fit (~0.12) and 100% for every size but the last.
const SIZES: [f32; 12] = [
    6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 20.0, 24.0, 40.0,
];

/// Every node's unique opaque fill.
fn color(index: usize) -> [u8; 3] {
    let v = (index as u32 + 1).wrapping_mul(7_919) & 0xff_ffff;
    let [_, r, g, b] = v.to_be_bytes();
    [r, g, b]
}

fn frame_scene(id: &str, next: &mut usize) -> String {
    let mut nodes = vec![json!({
        "id": format!("{id}-root"), "parentId": null, "kind": "frame",
        "bounds": {"x": 0, "y": 0, "width": FRAME.0, "height": FRAME.1},
        "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
        "fit": "contain", "opacity": 1, "clip": false, "radius": 0, "crop": null,
        "fill": "#ffffff"
    })];
    let mut y = 8.0;
    for (k, size) in SIZES.iter().enumerate() {
        let c = color(*next);
        *next += 1;
        let lh = f64::from(*size) * 1.25;
        nodes.push(json!({
            "id": format!("{id}-t{k}"), "parentId": format!("{id}-root"), "kind": "text",
            "bounds": {"x": 8, "y": y, "width": 560, "height": 2.0 * lh},
            "lines": [
                {"text": format!("Line {k} of {id}"), "x": 0, "y": size, "width": 9.0 * size},
                {"text": "two words", "x": 0, "y": lh + f64::from(*size), "width": 6.0 * size}
            ],
            "fontId": "font", "fontSize": size, "lineHeight": lh, "assetId": null,
            "fit": "contain", "opacity": 1, "clip": false, "radius": 0, "crop": null,
            "fill": format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
        }));
        y += 2.0 * lh + 2.0;
    }
    json!({
        "schemaVersion": 3, "coordinateSpace": "css-px",
        "provenance": {"projectId": "text", "revision": 1, "frameId": id,
            "viewport": {"width": FRAME.0, "height": FRAME.1}, "theme": "default",
            "state": "default", "sceneVersion": "test", "rendererVersion": "test",
            "sourceSceneKey": id, "fontManifestHash": "", "assetManifestHash": ""},
        "nodes": nodes,
        "fonts": [{"id": "font", "family": "FAgent Noto Sans", "weight": 400,
            "style": "normal", "hash": HASH, "url": "/resources/noto.ttf"}],
        "assets": [], "diagnostics": []
    })
    .to_string()
}

fn board() -> (Model, usize) {
    let mut model = Model::new();
    model.load_font("font", HASH, FONT).unwrap();
    let (mut layout, mut count) = (Vec::new(), 0);
    for f in 0..FRAMES {
        let id = format!("f{f}");
        model.insert_scene(&frame_scene(&id, &mut count)).unwrap();
        layout.push(Placement {
            id,
            x: f as f64 * (FRAME.0 + GAP),
            y: 0.0,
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

/// The whole board in view at `scale`.
fn view(scale: f64) -> View {
    let margin = GAP * scale;
    View {
        scale,
        tx: margin,
        ty: margin,
        width: FRAMES as f64 * (FRAME.0 + GAP) * scale + 2.0 * margin,
        height: (FRAME.1 + GAP) * scale + 2.0 * margin,
        backdrop: false,
        ..View::default()
    }
}

fn scales() -> impl Iterator<Item = f64> {
    let fit = SCREEN.0 / (FRAMES as f64 * (FRAME.0 + GAP) - GAP);
    assert!(fit < 0.125, "{fit}");
    (0..STEPS).map(move |k| fit * (1.0 / fit).powf(k as f64 / (STEPS - 1) as f64))
}

/// Hashes every drawing call with its arguments.
struct Ops(DefaultHasher, usize);

impl Ops {
    fn new() -> Self {
        Self(DefaultHasher::new(), 0)
    }
    fn op(&mut self, tag: u8, values: &[f64]) {
        self.1 += 1;
        tag.hash(&mut self.0);
        for v in values {
            v.to_bits().hash(&mut self.0);
        }
    }
    fn path(&mut self, tag: u8, path: &BezPath) {
        self.op(tag, &[]);
        for el in path.elements() {
            let pts: &[_] = match el {
                PathEl::MoveTo(a) | PathEl::LineTo(a) => &[*a],
                PathEl::QuadTo(a, b) => &[*a, *b],
                PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
                PathEl::ClosePath => &[],
            };
            for p in pts {
                self.op(b'p', &[p.x, p.y]);
            }
        }
    }
}

impl Painter for Ops {
    fn set_transform(&mut self, t: Affine) {
        self.op(b't', &t.as_coeffs());
    }
    fn set_paint(&mut self, paint: PaintType) {
        let c = match paint {
            PaintType::Solid(c) => c.components.map(f64::from),
            _ => [-1.0; 4],
        };
        self.op(b'c', &c);
    }
    fn set_paint_transform(&mut self, t: Affine) {
        self.op(b'T', &t.as_coeffs());
    }
    fn reset_paint_transform(&mut self) {
        self.op(b'R', &[]);
    }
    fn set_fill_rule(&mut self, _: Fill) {
        self.op(b'f', &[]);
    }
    fn fill_path(&mut self, path: &BezPath) {
        self.path(b'P', path);
    }
    fn fill_rect(&mut self, r: &Rect) {
        self.op(b'r', &[r.x0, r.y0, r.x1, r.y1]);
    }
    fn fill_blurred_rounded_rect_in(&mut self, p: &BezPath, r: &Rect, a: f32, b: f32, i: bool) {
        self.path(b'B', p);
        self.op(
            b'b',
            &[r.x0, r.y0, r.x1, r.y1, a.into(), b.into(), i.into()],
        );
    }
    fn push_clip_layer(&mut self, path: &BezPath) {
        self.path(b'C', path);
    }
    fn push_opacity_layer(&mut self, o: f32) {
        self.op(b'o', &[o.into()]);
    }
    fn push_filter_layer(&mut self, _: Filter) {
        self.op(b'F', &[]);
    }
    fn pop_layer(&mut self) {
        self.op(b'.', &[]);
    }
}

fn ops(model: &mut Model, view: &View) -> (u64, usize) {
    let mut o = Ops::new();
    draw(&mut o, model, view);
    (o.0.finish(), o.1)
}

#[test]
fn off_policies_record_the_default_drawing_at_every_scale() {
    let (mut model, _) = board();
    let off = [
        "",
        "off",
        "{}",
        r#"{"small":"bars","large":"outlines","belowPx":4,"band":false,"whileMoving":false}"#,
        // No CPU effect: the GPU unit reads the atlas step.
        r#"{"atlasPpemStep":0.25}"#,
        // Snapped outlines without a step are outlines.
        r#"{"large":"snappedOutlines"}"#,
    ];
    let off: Vec<TextPolicy> = off.iter().map(|j| TextPolicy::parse(j).unwrap()).collect();
    // Real policies, which must not apply at rest (whileMoving) or at the gate and above.
    let idle = [
        r#"{"whileMoving":true,"belowPx":1000000000}"#,
        r#"{"whileMoving":true,"small":"words","large":"linePaths","band":true}"#,
        r#"{"large":"bandGlyphs","belowPx":8,"band":true}"#,
        r#"{"small":"words","large":"linePaths","belowPx":6}"#,
        r#"{"whileMoving":true,"large":"snappedOutlines","atlasPpemStep":0.25}"#,
    ];
    let idle: Vec<TextPolicy> = idle.iter().map(|j| TextPolicy::parse(j).unwrap()).collect();
    let (mut compared, mut drawn) = (0, 0);
    for (k, scale) in scales().enumerate() {
        let base = view(scale);
        let want = ops(&mut model, &base);
        assert!(want.1 > 0);
        let mut views = Vec::new();
        for text in off.iter().chain(&idle) {
            for moving in [false, true] {
                let v = View {
                    text: *text,
                    moving,
                    ..base
                };
                if v.text_applies() && off.iter().all(|o| o != text) {
                    continue; // a real policy that applies: not "off" here
                }
                assert_eq!(v.options(), base.options(), "{scale} {text:?}");
                compared += 1;
                if v != base && !views.contains(&v) {
                    views.push(v);
                }
            }
        }
        // Recorded calls: the atlas-step policy, and one idle policy per scale in turn.
        let idle_view = views
            .iter()
            .filter(|v| idle.contains(&v.text))
            .nth(k % idle.len());
        for v in views.first().into_iter().chain(idle_view) {
            assert_eq!(ops(&mut model, v), want, "{scale} {:?}", v.text);
            drawn += 1;
        }
    }
    assert!(compared > STEPS * 10 && drawn > STEPS, "{compared} {drawn}");
}

/// How a text node was drawn; zooming in may only move a node up this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Drawn {
    Nothing,
    Bars,
    Words,
    Glyphs,
}

/// Per text node: one rect per line (bars), more rects (words) or paths (glyphs).
#[derive(Default)]
struct Rec {
    paint: Option<[u8; 3]>,
    rects: HashMap<[u8; 3], usize>,
    paths: HashMap<[u8; 3], usize>,
}

impl Painter for Rec {
    fn set_transform(&mut self, _: Affine) {}
    fn set_paint(&mut self, paint: PaintType) {
        self.paint = match paint {
            PaintType::Solid(c) => {
                let [r, g, b, _] = c.to_rgba8().to_u8_array();
                Some([r, g, b])
            }
            _ => None,
        };
    }
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, _: &BezPath) {
        *self.paths.entry(self.paint.unwrap()).or_default() += 1;
    }
    fn fill_rect(&mut self, _: &Rect) {
        *self.rects.entry(self.paint.unwrap()).or_default() += 1;
    }
    fn fill_blurred_rounded_rect_in(&mut self, _: &BezPath, _: &Rect, _: f32, _: f32, _: bool) {}
    fn push_clip_layer(&mut self, _: &BezPath) {}
    fn push_opacity_layer(&mut self, _: f32) {}
    fn push_filter_layer(&mut self, _: Filter) {}
    fn pop_layer(&mut self) {}
}

fn drawn(model: &mut Model, count: usize, v: &View) -> Vec<Drawn> {
    let mut rec = Rec::default();
    let stats = draw(&mut rec, model, v);
    assert_eq!(stats.culled, 0, "the whole board is in view");
    (0..count)
        .map(|i| {
            let c = color(i);
            match (rec.paths.get(&c), rec.rects.get(&c)) {
                (Some(_), None) => Drawn::Glyphs,
                (None, Some(2)) => Drawn::Bars,
                (None, Some(_)) => Drawn::Words,
                (None, None) => Drawn::Nothing,
                (Some(_), Some(_)) => panic!("node {i} drawn twice at {}", v.scale),
            }
        })
        .collect()
}

/// Walks Fit → 100% (only below `limit`); returns how many times some node changed
/// inside a band. With `strict`, any such change or any step towards less detail fails.
fn walk(model: &mut Model, count: usize, text: TextPolicy, limit: f64, strict: bool) -> usize {
    let band = |s: f64| (2.0 * s.log2()).floor();
    let (mut last, mut within) = (None::<(f64, Vec<Drawn>)>, 0);
    let mut seen = Vec::new();
    for scale in scales().filter(|&s| s < limit) {
        let v = View {
            text,
            moving: true,
            ..view(scale)
        };
        let now = drawn(model, count, &v);
        seen.extend(now.iter().copied());
        if let Some((before, prev)) = &last {
            // At the gate and above the default (exact-scale) path draws by design.
            if prev != &now && band(*before) == band(scale) && scale < LOD_GATE_SCALE {
                within += 1;
                assert!(!strict, "{text:?}: changed within a band at {scale}");
            }
            for (i, (a, b)) in prev.iter().zip(&now).enumerate() {
                assert!(
                    !strict || a <= b,
                    "{text:?}: node {i} went from {a:?} to {b:?} at {scale}"
                );
            }
        }
        last = Some((scale, now));
    }
    if strict {
        assert!(seen.contains(&Drawn::Glyphs), "{text:?}");
        assert!(
            seen.contains(&Drawn::Bars) || seen.contains(&Drawn::Words),
            "{text:?}"
        );
    }
    within
}

#[test]
fn band_decisions_change_text_only_at_band_edges_and_towards_detail() {
    let (mut model, count) = board();
    for large in ["outlines", "bandGlyphs", "linePaths"] {
        for below in [4, 8] {
            let json = format!(r#"{{"large":"{large}","belowPx":{below},"band":true}}"#);
            let text = TextPolicy::parse(&json).unwrap();
            walk(&mut model, count, text, f64::INFINITY, true);
            // Gesture-only policies behave the same while the camera moves.
            let moving = TextPolicy {
                while_moving: true,
                ..text
            };
            walk(&mut model, count, moving, f64::INFINITY, true);
        }
    }
    // Word bars: monotonic below the gate. At the gate the default path takes over and
    // a node still under 4 px goes from word bars back to line bars (less detail).
    let words = TextPolicy::parse(r#"{"small":"words","belowPx":8,"band":true}"#).unwrap();
    walk(&mut model, count, words, LOD_GATE_SCALE, true);
    // The exact-scale decision (today's greeking, and policies without `band`) does change
    // inside bands: the test can see it.
    let exact = TextPolicy::parse(r#"{"belowPx":8}"#).unwrap();
    assert!(walk(&mut model, count, exact, f64::INFINITY, false) > 0);
    assert!(walk(&mut model, count, TextPolicy::default(), 0.5, false) > 0);
}

#[test]
fn a_policy_threshold_below_the_view_s_never_shows_less_detail_at_the_gate() {
    let (mut model, count) = board();
    // belowPx 2 alone would draw glyphs just below the gate (6 px × 0.49 ≥ 2) that the
    // default path greeks at 0.5 (3 px < 4); the view's threshold is the floor.
    for below in [0, 2] {
        let json = format!(r#"{{"belowPx":{below},"band":true}}"#);
        let text = TextPolicy::parse(&json).unwrap();
        walk(&mut model, count, text, f64::INFINITY, true);
        let words = TextPolicy::parse(&format!(
            r#"{{"small":"words","belowPx":{below},"band":true}}"#
        ));
        walk(&mut model, count, words.unwrap(), LOD_GATE_SCALE, true);
    }
    // The effective threshold is the larger one; the policy keeps the requested value.
    let at = |greek_below_px: f64, below_px: f64| {
        let v = View {
            greek_below_px,
            text: TextPolicy {
                below_px,
                band: true,
                ..TextPolicy::default()
            },
            ..view(0.3)
        };
        assert!(v.text_applies());
        assert_eq!(v.text.below_px, below_px);
        v.options().greek_below_px
    };
    assert_eq!(at(4.0, 2.0), 4.0);
    assert_eq!(at(4.0, 8.0), 8.0);
    assert_eq!(at(6.0, 2.0), 6.0);
    assert_eq!(at(f64::INFINITY, 8.0), f64::INFINITY);
}
