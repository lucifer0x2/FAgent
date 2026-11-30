//! `--scale` (Task 52 phase 3, AC 5 and 7): the `scale_fixture` boards at Fit and at
//! device scale 0.1 in a 2880 × 1800 device, LOD off and pinned to 20 and 32 px (what
//! `?lodPx=` pins in the viewer), plus `Prepared` build time and heap with and without
//! the level-of-detail data. Per fixture and view one line:
//! `info scale_<fixture>_<view>_lod<px> visited=… collapsed=… nodes=… layers=… culled=…
//! encode_p50_ms=… encode_p95_ms=… first_ms=…` (encode = `draw` into `vello_cpu`, strips
//! included, rasterization not), and `info scale_<fixture>_prepared …`. The flat
//! fixtures also check that child groups leave LOD-off pixels unchanged:
//! `sha256 scale_<fixture>_groups_lod_off <hex>` after asserting that every camera of
//! [`grouping_pixels`] renders the same pixels with and without the groups.
use crate::board::{self, ms, DEVICE};
use crate::hex;
use crate::scale_fixture::{self, Shape, SPECS};
use crate::split::quantiles;
use fagent_engine_wasm::{Model, View};
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect};
use fagent_paint_vello::{encode_prepared, EncodeOptions, PaintScene, Prepared, Resources};
use sha2::{Digest, Sha256};
use std::time::Instant;
use vello_cpu::RenderContext;

/// Pinned thresholds: off, about the 1920 × 1080 DPR 1 default, the 2880 × 1800 default.
const LOD_PX: [f64; 3] = [0.0, 20.0, 32.0];

pub fn run(runs: usize, only: Option<&str>) {
    let (w, h) = (f64::from(DEVICE.0), f64::from(DEVICE.1));
    for spec in SPECS.iter().filter(|s| only.is_none_or(|o| o == s.name)) {
        let t = Instant::now();
        let (mut model, nodes) = scale_fixture::build(spec, w / h);
        println!(
            "info scale_{} nodes={nodes} frames={} insert_ms={:.0}",
            spec.name,
            model.placed().count(),
            ms(t)
        );
        prepared(&model, spec.name, runs.max(3));
        if let Shape::Flat { .. } = spec.shape {
            grouping_pixels(&model, spec.name);
        }
        let fit = board::fit_in(&model, w, h);
        let mid = board::centered(&model, 0.1, w, h);
        for (view_name, view) in [("fit", fit), ("s0.1", mid)] {
            for px in LOD_PX {
                let view = View {
                    collapse_below_px: px,
                    ..view
                };
                measure(
                    &mut model,
                    &format!("{}_{view_name}_lod{px}", spec.name),
                    &view,
                    runs,
                );
            }
        }
    }
}

/// `Prepared` of every frame built afresh (no node path built yet), with and without
/// the level-of-detail data (stand-ins and child groups): build ms and heap bytes.
fn prepared(model: &Model, name: &str, runs: usize) {
    let lists: Vec<_> = model.placed().map(|f| &f.scene.nodes).collect();
    let (mut full, mut base) = (Vec::new(), Vec::new());
    let (mut heap, mut lod) = (0, 0);
    for run in 0..runs {
        let t = Instant::now();
        let built: Vec<Prepared> = lists.iter().map(|n| Prepared::from_nodes(n)).collect();
        full.push(ms(t));
        if run == 0 {
            heap = built.iter().map(Prepared::heap_bytes).sum();
            lod = built.iter().map(Prepared::lod_heap_bytes).sum();
        }
        drop(built);
        let t = Instant::now();
        let built: Vec<Prepared> = lists
            .iter()
            .map(|n| Prepared::from_nodes_without_lod(n))
            .collect();
        base.push(ms(t));
        if run == 0 {
            let without: usize = built.iter().map(Prepared::heap_bytes).sum();
            assert_eq!(without, heap - lod, "LOD heap is the only difference");
        }
    }
    let ((full_ms, _), (base_ms, _)) = (quantiles(&full), quantiles(&base));
    let nodes: usize = lists.iter().map(|n| n.len()).sum();
    let without = heap - lod;
    println!(
        "info scale_{name}_prepared nodes={nodes} build_p50_ms={full_ms:.1} \
         build_without_lod_p50_ms={base_ms:.1} build_extra_pct={:.1} heap_bytes={heap} \
         heap_without_lod_bytes={without} lod_bytes={lod} heap_extra_pct={:.1} \
         bytes_per_node={:.1} lod_bytes_per_node={:.1}",
        100.0 * (full_ms - base_ms) / base_ms,
        100.0 * lod as f64 / without as f64,
        heap as f64 / nodes as f64,
        lod as f64 / nodes as f64,
    );
}

fn measure(model: &mut Model, name: &str, view: &View, runs: usize) {
    let mut ctx = RenderContext::new(DEVICE.0, DEVICE.1);
    let (stats, first) = board::encode(&mut ctx, model, view);
    let samples: Vec<f64> = (0..runs)
        .map(|_| board::encode(&mut ctx, model, view).1)
        .collect();
    let (p50, p95) = quantiles(&samples);
    println!(
        "info scale_{name} scale={:.4} frames={} visited={} collapsed={} nodes={} layers={} \
         culled={} greeked={} encode_p50_ms={p50:.2} encode_p95_ms={p95:.2} first_ms={first:.2} \
         runs={runs}",
        view.scale,
        stats.frames,
        stats.visited,
        stats.collapsed,
        stats.nodes,
        stats.layers,
        stats.culled,
        stats.greeked,
    );
}

/// LOD off, child groups only cull (`crate::groups` in `fagent-paint-vello`): the flat
/// frame drawn with `Prepared::from_nodes` (grouped) and `from_nodes_without_lod` (no
/// groups) must give the same pixels. A 480 × 300 device keeps it fast; the cameras are
/// Fit, scale 0.1 and 1 at the middle, and 0.37 at a corner (groups cut by the edges).
fn grouping_pixels(model: &Model, name: &str) {
    const W: u16 = 480;
    const H: u16 = 300;
    let frame = model.placed().next().expect("a flat frame");
    let scene = &frame.scene;
    let (grouped, plain) = (
        Prepared::from_nodes(&scene.nodes),
        Prepared::from_nodes_without_lod(&scene.nodes),
    );
    let (w, h) = (frame.placement.width, frame.placement.height);
    let fit = (f64::from(W) / w).min(f64::from(H) / h);
    let centered = |s: f64| {
        (
            s,
            (f64::from(W) - w * s) / 2.0,
            (f64::from(H) - h * s) / 2.0,
        )
    };
    let cameras = [
        centered(fit),
        centered(0.1),
        centered(1.0),
        (0.37, -40.0, -25.0),
    ];
    let mut hash = Sha256::new();
    for (scale, tx, ty) in cameras {
        let camera = Affine::translate((tx, ty)) * Affine::scale(scale);
        let a = pixels(scene, &grouped, camera, W, H);
        let b = pixels(scene, &plain, camera, W, H);
        assert!(a == b, "{name}: grouped pixels differ at scale {scale}");
        hash.update(&a);
    }
    println!("sha256 scale_{name}_groups_lod_off {}", hex(hash));
}

fn pixels(scene: &PaintScene, prepared: &Prepared, camera: Affine, w: u16, h: u16) -> Vec<u8> {
    let mut ctx = RenderContext::new(w, h);
    let options = EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, f64::from(w), f64::from(h))),
        ..EncodeOptions::default()
    };
    encode_prepared(
        &mut ctx,
        scene,
        prepared,
        &mut Resources::new(),
        camera,
        options,
    );
    board::render(&mut ctx, &mut vello_cpu::Resources::new()).1
}
