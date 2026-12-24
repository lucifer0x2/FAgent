//! Node level of detail through the engine `draw` (`vello_cpu`, random boards): with LOD
//! off every device scale draws byte-identical pixels to the plain encoder; with LOD on
//! nothing collapses at or above the 0.5 gate, where the only change is clip elision;
//! below the gate subtrees do collapse.
use super::*;
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect};
use fagent_paint_vello::vello_common::pixmap::Pixmap;
use fagent_paint_vello::{encode, EncodeOptions};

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
    fn chance(&mut self, p: f64) -> bool {
        self.range(0.0, 1.0) < p
    }
}

/// A computed scene-3 frame of random nested boxes: clips, radii, strokes, shadows,
/// gradients, group opacity and hidden nodes.
fn frame_scene(rng: &mut Rng, id: &str, count: usize) -> String {
    let (fw, fh) = (300.0, 200.0);
    let mut nodes = vec![json!({
        "id": format!("{id}-root"), "parentId": null, "kind": "frame",
        "bounds": {"x": 0, "y": 0, "width": fw, "height": fh},
        "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
        "fit": "contain", "opacity": 1, "clip": true, "radius": 0, "crop": null,
        "fill": "#f4f4f5"
    })];
    let mut boxes = vec![[0.0, 0.0, fw, fh]];
    for i in 1..count {
        let parent = rng.next() as usize % i;
        let [px, py, pw, ph] = boxes[parent];
        let (w, h) = (
            rng.range(0.1, 0.8) * pw + 1.0,
            rng.range(0.1, 0.8) * ph + 1.0,
        );
        let (x, y) = (
            px + rng.range(-0.1, 0.9) * pw,
            py + rng.range(-0.1, 0.9) * ph,
        );
        boxes.push([x, y, w, h]);
        let fill = if rng.chance(0.15) {
            json!({"type": "linear", "angle": 30, "stops": [[0, "#336699"], [1, "#ffcc0080"]]})
        } else {
            json!(format!(
                "#{:06x}{:02x}",
                rng.next() % 0x100_0000,
                96 + rng.next() % 160
            ))
        };
        let mut n = json!({
            "id": format!("{id}-n{i}"), "parentId": format!("{id}-{}", if parent == 0 {
                "root".to_owned()
            } else {
                format!("n{parent}")
            }),
            "kind": "frame", "bounds": {"x": x, "y": y, "width": w, "height": h},
            "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
            "fit": "contain", "opacity": if rng.chance(0.2) { rng.range(0.3, 1.0) } else { 1.0 },
            "clip": rng.chance(0.4), "radius": if rng.chance(0.3) { rng.range(0.0, 10.0) } else { 0.0 },
            "crop": null, "fill": fill
        });
        if rng.chance(0.2) {
            n["stroke"] = json!({"color": ["#123", "#456", "#789", "#abc"],
                "width": [1, 2, 1, 2], "align": "inside"});
        }
        if rng.chance(0.1) {
            n["shadow"] = json!([{"x": 2, "y": 2, "blur": 6, "spread": 0, "color": "#0006"}]);
        }
        if rng.chance(0.05) {
            n["hidden"] = json!(true);
        }
        nodes.push(n);
    }
    json!({
        "schemaVersion": 3, "coordinateSpace": "css-px",
        "provenance": {"projectId": "lod", "revision": 1, "frameId": id,
            "viewport": {"width": fw, "height": fh}, "theme": "default", "state": "default",
            "sceneVersion": "test", "rendererVersion": "test", "sourceSceneKey": id,
            "fontManifestHash": "", "assetManifestHash": ""},
        "nodes": nodes, "fonts": [], "assets": [], "diagnostics": []
    })
    .to_string()
}

fn board(seed: u64) -> Model {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut model = Model::new();
    let mut layout = Vec::new();
    for f in 0..6 {
        let id = format!("f{f}");
        model.insert_scene(&frame_scene(&mut rng, &id, 40)).unwrap();
        layout.push(Placement {
            id: id.clone(),
            x: f64::from(f % 3) * 340.0,
            y: f64::from(f / 3) * 240.0,
            width: 300.0,
            height: 200.0,
        });
    }
    model.set_layout(layout.clone());
    for p in &layout {
        assert!(model.commit(&p.id));
    }
    model.set_layout(layout);
    model
}

fn render(ctx: &mut vello_cpu::RenderContext, w: u16, h: u16) -> Vec<u8> {
    ctx.flush();
    let mut pixmap = Pixmap::new(w, h);
    ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.data_as_u8_slice().to_vec()
}

fn pixels(model: &mut Model, view: &View) -> (Vec<u8>, crate::DrawStats) {
    let (w, h) = (view.width as u16, view.height as u16);
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    let stats = draw(&mut ctx, model, view);
    (render(&mut ctx, w, h), stats)
}

/// Every placed frame through the plain encoder, with no level-of-detail option set
/// (what export and the parity captures use), for a view without the backdrop.
fn plain(model: &mut Model, view: &View) -> Vec<u8> {
    let (w, h) = (view.width as u16, view.height as u16);
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    let options = EncodeOptions {
        shadows: view.shadows(),
        viewport: Some(Rect::new(0.0, 0.0, view.width, view.height)),
        greek_below_px: view.greek_below_px,
        ..EncodeOptions::default()
    };
    let (frames, paint) = model.frames_and_paint();
    for frame in frames {
        let at = view.camera() * Affine::translate((frame.placement.x, frame.placement.y));
        encode(&mut ctx, &frame.scene, paint, at, options);
    }
    render(&mut ctx, w, h)
}

fn random_view(rng: &mut Rng, lo: f64, hi: f64) -> View {
    let scale = rng.range(lo, hi);
    View {
        scale,
        tx: rng.range(-400.0, 20.0) * scale,
        ty: rng.range(-200.0, 20.0) * scale,
        width: 240.0,
        height: 160.0,
        ..View::default()
    }
}

#[test]
fn lod_off_draws_byte_identical_pixels_at_every_scale() {
    for seed in 0..8 {
        let mut model = board(seed);
        let mut rng = Rng(seed + 31);
        for _ in 0..4 {
            let view = View {
                backdrop: Backdrop::None,
                ..random_view(&mut rng, 0.02, 3.0)
            };
            let (off, stats) = pixels(&mut model, &view);
            assert_eq!(stats.collapsed, 0, "seed {seed} scale {}", view.scale);
            assert!(
                off == plain(&mut model, &view),
                "seed {seed} scale {}",
                view.scale
            );
        }
    }
}

#[test]
fn lod_on_collapses_nothing_at_the_gate_and_above_and_only_elides_clips() {
    let mut elided = 0;
    for seed in 0..8 {
        let mut model = board(seed);
        let mut rng = Rng(seed + 77);
        for _ in 0..3 {
            let view = random_view(&mut rng, 0.5, 3.0);
            let (_, off_stats) = pixels(&mut model, &view);
            // LOD off with clip elision forced: what LOD on must draw at these scales.
            let elide = View {
                elide_clips_always: true,
                ..view
            };
            let (expected, _) = pixels(&mut model, &elide);
            for px in [8.0, 64.0, 1e6] {
                let lod = View {
                    collapse_below_px: px,
                    ..view
                };
                let (on, stats) = pixels(&mut model, &lod);
                assert_eq!(stats.collapsed, 0, "seed {seed} scale {}", view.scale);
                assert_eq!(stats.visited, off_stats.visited, "seed {seed}");
                assert!(on == expected, "seed {seed} scale {} px {px}", view.scale);
                elided += off_stats.layers - stats.layers;
            }
        }
        // Exactly at the gate, too.
        let view = View {
            scale: 0.5,
            width: 520.0,
            height: 220.0,
            ..View::default()
        };
        let lod = View {
            collapse_below_px: 64.0,
            ..view
        };
        let (on, stats) = pixels(&mut model, &lod);
        assert_eq!(stats.collapsed, 0, "seed {seed}");
        let elide = View {
            elide_clips_always: true,
            ..view
        };
        assert!(on == pixels(&mut model, &elide).0, "seed {seed}");
        // Below the gate the same boards do collapse.
        let small = View { scale: 0.1, ..lod };
        assert!(pixels(&mut model, &small).1.collapsed > 0, "seed {seed}");
    }
    assert!(elided > 0, "the random boards have clips that cannot cut");
}
